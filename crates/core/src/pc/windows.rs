//! This PC (`helper/stretch.cs` and `main/services/system.ts`). It only reads where `is_real` says no.

use super::admin::Admin;
use super::{GAME, Monitor, Pretend, Windows, is_real, programs};
use std::collections::HashSet;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use sv_shared::boost::{Answer, Cmd, DEFAULT_EXE, exe_from_yaml};
use sv_shared::stretch::{Mode, Res};
use windows::Win32::Graphics::Gdi::*;
use windows::core::PCWSTR;

const NO_WINDOW: u32 = 0x0800_0000;
const OWN_GROUP: u32 = 0x0000_0200;

/// A program that comes with Windows, by its full path.
pub fn system_file(exe: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(exe)
}

/// Runs a console program without a window and waits for it.
pub fn exec(file: &Path, args: &[impl AsRef<std::ffi::OsStr>], longest: Duration) -> Answer {
    let failed = |e: String| Answer { code: -1, out: e };
    let mut child = match Command::new(file).args(args).creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return failed(e.to_string()),
    };
    let from = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.code().unwrap_or(-1),
            Ok(None) if from.elapsed() < longest => std::thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                _ = child.kill();
                return failed("took too long".into());
            }
            Err(e) => return failed(e.to_string()),
        }
    };
    let mut out = Vec::new();
    if let Some(mut s) = child.stdout.take() {
        _ = s.read_to_end(&mut out);
    }
    if let Some(mut s) = child.stderr.take() {
        _ = s.read_to_end(&mut out);
    }
    Answer { code, out: String::from_utf8_lossy(&out).into_owned() }
}

pub struct ThisPc {
    /// Mock runs: the mock's word instead of the list of programs.
    game: Option<Box<dyn Fn() -> bool + Send>>,
    /// Boost's commands go here instead of to Windows.
    pretend: Option<Pretend>,
    admin: Admin,
}

impl ThisPc {
    /// `dry`: read the display, change nothing.
    pub fn new(data: &Path, dry: bool, game: Option<Box<dyn Fn() -> bool + Send>>) -> Self {
        Self { game, pretend: (dry || !is_real()).then(Pretend::default), admin: Admin::new(data.join("helper")) }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn text(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

fn devices(of: PCWSTR) -> impl Iterator<Item = DISPLAY_DEVICEW> {
    (0..).map_while(move |i| {
        let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        unsafe { EnumDisplayDevicesW(of, i, &mut d, 0) }.as_bool().then_some(d)
    })
}

fn settings(device: PCWSTR, which: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
    let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe { EnumDisplaySettingsW(device, which, &mut m) }.as_bool().then_some(m)
}

fn mode_of(m: &DEVMODEW) -> Mode {
    // SAFETY: for a display it is this part of the union that Windows fills in.
    let fixed = unsafe { m.Anonymous1.Anonymous2.dmDisplayFixedOutput }.0;
    Mode { res: Res { w: m.dmPelsWidth, h: m.dmPelsHeight }, hz: m.dmDisplayFrequency, fixed }
}

fn monitors() -> Vec<Monitor> {
    let mut out = Vec::new();
    for d in devices(PCWSTR::null()).filter(|d| d.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP)) {
        let at = PCWSTR(d.DeviceName.as_ptr());
        let Some(current) = settings(at, ENUM_CURRENT_SETTINGS) else { continue };
        let mut seen = HashSet::new();
        let modes = (0..).map_while(|i| settings(at, ENUM_DISPLAY_SETTINGS_MODE(i))).filter(|m| m.dmBitsPerPel == 32).map(|m| Mode { fixed: 0, ..mode_of(&m) });
        let modes = modes.filter(|m| seen.insert((m.res.w, m.res.h, m.hz))).collect();
        let name = devices(at).next().map_or_else(|| text(&d.DeviceString), |m| text(&m.DeviceString));
        out.push(Monitor { device: text(&d.DeviceName), name, primary: d.StateFlags.contains(DISPLAY_DEVICE_PRIMARY_DEVICE), current: mode_of(&current), modes });
    }
    out
}

/// Changes one display. Not saved: a restart of Windows always comes back native.
pub(super) fn show(device: &str, m: Mode) -> Result<Option<bool>, String> {
    let name = wide(device);
    let at = PCWSTR(name.as_ptr());
    let mut d = settings(at, ENUM_CURRENT_SETTINGS).ok_or_else(|| format!("unknown display {device}"))?;
    (d.dmPelsWidth, d.dmPelsHeight, d.dmDisplayFrequency) = (m.res.w, m.res.h, m.hz);
    d.Anonymous1.Anonymous2.dmDisplayFixedOutput = DEVMODE_DISPLAY_FIXED_OUTPUT(m.fixed);
    d.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_DISPLAYFIXEDOUTPUT;
    let change = |d: &DEVMODEW| unsafe { ChangeDisplaySettingsExW(at, Some(d), None, CDS_TYPE(0), None) };
    let mut r = change(&d);
    if r != DISP_CHANGE_SUCCESSFUL && m.fixed != 0 {
        // Some drivers refuse the wish to fill the screen outright.
        d.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
        r = change(&d);
    }
    let now = settings(at, ENUM_CURRENT_SETTINGS).map(|n| mode_of(&n));
    match now {
        Some(n) if r == DISP_CHANGE_SUCCESSFUL && n.res == m.res => Ok(Some(n.fixed == DMDFO_STRETCH.0)),
        _ => Err(format!("Couldn’t switch to {} (Windows says {})", m.res, r.0)),
    }
}

impl Windows for ThisPc {
    fn monitors(&self) -> Vec<Monitor> {
        monitors()
    }

    fn show(&self, device: &str, m: Mode) -> Result<Option<bool>, String> {
        if self.pretend.is_some() {
            log::info!("dry run: {device} would become {} @ {} Hz", m.res, m.hz);
            return Ok(None);
        }
        show(device, m)
    }

    fn guard(&self, state: &Path) {
        if self.pretend.is_some() {
            return;
        }
        let start = || {
            let exe = std::env::current_exe()?;
            Command::new(exe)
                .arg(super::admin::GUARD)
                .arg(std::process::id().to_string())
                .arg(state)
                .creation_flags(NO_WINDOW | OWN_GROUP)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        };
        if let Err(e) = start() {
            log::warn!("nobody watches over the display: {e}");
        }
    }

    fn front(&self) -> Option<String> {
        programs::name_of(programs::foreground())
    }

    fn is_game_running(&self) -> bool {
        self.game.as_ref().map_or_else(|| programs::is_running(GAME), |g| g())
    }

    fn run(&self, cmds: &[Cmd]) -> Vec<Answer> {
        if let Some(p) = &self.pretend {
            return p.run(cmds);
        }
        let mut admin = self.admin.run(&cmds.iter().filter(|c| c.admin).cloned().collect::<Vec<_>>()).into_iter();
        let missing = || Answer { code: -1, out: "no result".into() };
        cmds.iter().map(|c| if c.admin { admin.next().unwrap_or_else(missing) } else { exec(&system_file(c.exe), &c.args, Duration::from_secs(20)) }).collect()
    }

    fn game_file(&self) -> String {
        let data = PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into()));
        let file = data.join(r"Riot Games\Metadata\valorant.live\valorant.live.product_settings.yaml");
        std::fs::read_to_string(file).ok().and_then(|t| exe_from_yaml(&t)).unwrap_or_else(|| DEFAULT_EXE.into())
    }
}
