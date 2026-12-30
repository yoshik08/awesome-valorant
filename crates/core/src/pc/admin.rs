//! The few Boost steps that need an administrator go through one scheduled task, made once: that is the only time
//! Windows asks. From then on commands are written to a file and the task runs a second copy of this app, which does
//! nothing but a short list of them. The same second copy also guards the display.

use super::is_real;
use super::windows::{exec, show, system_file};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::path::{Path, PathBuf};
use std::time::Duration;
use sv_shared::boost::{Answer, Cmd, HAGS_KEY, IFEO_KEY};
use sv_shared::stretch::{read_watchdog, watchdog_state};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, w};

const TASK: &str = r"Awesome Valorant\Helper";
pub(super) const GUARD: &str = "--guard-display";
const RUN: &str = "--run-for-boost";
const SHORT: Duration = Duration::from_secs(20);

pub struct Admin {
    dir: PathBuf,
}

fn is_there() -> bool {
    exec(&system_file("schtasks.exe"), &["/Query", "/TN", TASK], SHORT).code == 0
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The task: this user, highest rights, never by itself, two minutes at most.
fn task(user: &str, exe: &Path, commands: &Path, results: &Path) -> String {
    let args = format!(r#"{RUN} "{}" "{}""#, commands.display(), results.display());
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Awesome Valorant: applies and reverts Boost settings that need an administrator.</Description></RegistrationInfo>
  <Principals><Principal id="Author"><UserId>{}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings><MultipleInstancesPolicy>Queue</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT2M</ExecutionTimeLimit><Hidden>true</Hidden></Settings>
  <Actions Context="Author"><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions>
</Task>"#,
        escaped(user),
        escaped(&exe.display().to_string()),
        escaped(&args)
    )
}

impl Admin {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn files(&self) -> (PathBuf, PathBuf) {
        (self.dir.join("elevated-commands.txt"), self.dir.join("elevated-result.txt"))
    }

    /// Makes the task if it isn't there: Windows asks once. False when the user said no.
    fn ensure(&self) -> std::io::Result<bool> {
        if is_there() {
            return Ok(true);
        }
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        let (commands, results) = self.files();
        let xml = task(&format!(r"{}\{}", var("USERDOMAIN"), var("USERNAME")), &std::env::current_exe()?, &commands, &results);
        let file = self.dir.join("task.xml");
        let bytes: Vec<u8> = std::iter::once(0xfeff).chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        crate::files::write_atomic(&file, &bytes)?;
        let program = HSTRING::from(system_file("schtasks.exe").as_os_str());
        let args = HSTRING::from(format!(r#"/Create /TN "{TASK}" /XML "{}" /F"#, file.display()));
        let mut ask = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(program.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        unsafe {
            if ShellExecuteExW(&mut ask).is_ok() && !ask.hProcess.is_invalid() {
                WaitForSingleObject(ask.hProcess, 120_000);
                _ = CloseHandle(ask.hProcess);
            }
        }
        _ = std::fs::remove_file(&file);
        Ok(is_there())
    }

    pub fn run(&self, cmds: &[Cmd]) -> Vec<Answer> {
        if cmds.is_empty() {
            return Vec::new();
        }
        let all = |code: i32, out: &str| vec![Answer { code, out: out.to_owned() }; cmds.len()];
        match self.ensure() {
            Ok(true) => {}
            Ok(false) => return all(5, "Admin permission was not granted"),
            Err(e) => return all(-1, &e.to_string()),
        }
        let (commands, results) = self.files();
        let lines: Vec<String> = cmds.iter().map(|c| std::iter::once(c.exe).chain(c.args.iter().map(String::as_str)).collect::<Vec<_>>().join("\t")).collect();
        _ = std::fs::remove_file(&results);
        if let Err(e) = crate::files::write_atomic(&commands, lines.join("\r\n").as_bytes()) {
            return all(-1, &e.to_string());
        }
        exec(&system_file("schtasks.exe"), &["/Run", "/TN", TASK], SHORT);
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(200));
            if let Ok(t) = std::fs::read_to_string(&results) {
                _ = std::fs::remove_file(&commands);
                return read_results(&t);
            }
        }
        all(-1, "The elevated helper did not answer")
    }
}

fn read_results(text: &str) -> Vec<Answer> {
    let one = |l: &str| {
        let (code, out) = l.split_once('\t').unwrap_or((l, ""));
        Answer { code: code.parse().unwrap_or(-1), out: STANDARD.decode(out).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default() }
    };
    text.lines().filter(|l| !l.is_empty()).map(one).collect()
}

/// What the second copy may do as administrator. Anyone can write the file it reads, so every line has to be exactly one
/// of the commands Boost needs.
fn is_allowed(exe: &str, args: &[&str]) -> Result<(), &'static str> {
    match (exe.to_ascii_lowercase().as_str(), args) {
        ("reg.exe", [verb, key, rest @ ..]) => {
            if !["query", "add", "delete"].contains(verb) {
                return Err("reg verb");
            }
            let name = match *key {
                IFEO_KEY => "CpuPriorityClass",
                HAGS_KEY => "HwSchMode",
                _ => return Err("reg key"),
            };
            match rest {
                ["/v", n, ..] if *n != name => Err("reg value"),
                ["/v", _] if *verb == "query" => Ok(()),
                ["/v", _, "/f"] if *verb == "delete" => Ok(()),
                ["/v", _, "/t", "REG_DWORD", "/d", d, "/f"] if *verb == "add" => {
                    if (1..=2).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()) {
                        Ok(())
                    } else {
                        Err("reg data")
                    }
                }
                _ => Err("reg options"),
            }
        }
        ("sc.exe", ["query" | "stop" | "start", "WSearch" | "DoSvc"]) => Ok(()),
        ("schtasks.exe", ["/Delete", "/TN", TASK, "/F"]) => Ok(()),
        ("reg.exe" | "sc.exe" | "schtasks.exe", _) => Err("arguments"),
        _ => Err("program"),
    }
}

fn run_file(commands: &Path, results: &Path, dry: bool) -> std::io::Result<()> {
    let mut out = String::new();
    for line in std::fs::read_to_string(commands)?.lines().filter(|l| !l.trim().is_empty()) {
        let parts: Vec<&str> = line.split('\t').collect();
        let (exe, args) = (parts[0], &parts[1..]);
        let a = match is_allowed(exe, args) {
            Err(why) => Answer { code: -1, out: format!("refused: {why}") },
            Ok(()) if dry => Answer { code: 0, out: format!("dry-run: {}", parts.join(" ")) },
            Ok(()) => exec(&system_file(exe), args, SHORT),
        };
        out += &format!("{}\t{}\r\n", a.code, STANDARD.encode(a.out));
    }
    crate::files::write_atomic(results, out.as_bytes())
}

/// Puts the display back once the app is gone, however it went.
fn guard(pid: u32, state: &Path) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
            _ = CloseHandle(p);
        }
    }
    // A clean quit does it itself, and says so in the file first.
    std::thread::sleep(Duration::from_millis(1500));
    let Some((device, native)) = std::fs::read_to_string(state).ok().and_then(|t| read_watchdog(&t)) else { return };
    // The app may be running again already, and knows better.
    if !is_real() || std::env::current_exe().is_ok_and(|e| e.file_name().is_some_and(|n| is_running_twice(&n.to_string_lossy()))) {
        return;
    }
    if show(&device, native).is_ok() {
        _ = std::fs::write(state, watchdog_state("", None));
    }
}

fn is_running_twice(name: &str) -> bool {
    super::programs::count(name) > 1
}

/// Started as a helper: does that one thing and says with which code to end. `None`: start as the app.
pub fn helper(args: &[String]) -> Option<i32> {
    match args {
        [verb, pid, state] if verb == GUARD => {
            guard(pid.parse().ok()?, Path::new(state));
            Some(0)
        }
        [verb, commands, results] if verb == RUN => Some(i32::from(run_file(Path::new(commands), Path::new(results), !is_real()).is_err())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn as_administrator_only_the_short_list_runs() {
        let d = TempDir::new("elevated");
        let (cmds, res) = (d.path().join("cmd.txt"), d.path().join("res.txt"));
        let lines = [
            format!("reg.exe\tadd\t{IFEO_KEY}\t/v\tCpuPriorityClass\t/t\tREG_DWORD\t/d\t3\t/f"),
            "reg.exe\tadd\tHKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run\t/v\tx\t/d\tcalc\t/f".into(),
            format!("reg.exe\tadd\t{HAGS_KEY}\t/v\tHwSchMode\t/t\tREG_SZ\t/d\t2\t/f"),
            "cmd.exe\t/c\twhoami".into(),
            "sc.exe\tstop\tWSearch".into(),
            "sc.exe\tstop\tWinDefend".into(),
            format!("schtasks.exe\t/Delete\t/TN\t{TASK}\t/F"),
            "schtasks.exe\t/Create\t/TN\tx".into(),
            // Without a value name `reg delete` would take the whole key.
            format!("reg.exe\tdelete\t{HAGS_KEY}\t/f"),
            format!("reg.exe\tdelete\t{HAGS_KEY}\t/v\tHwSchMode\t/f"),
            format!("reg.exe\tquery\t{HAGS_KEY}\t/v\tHwSchMode"),
            format!("reg.exe\tadd\t{HAGS_KEY}\t/v\tCpuPriorityClass\t/t\tREG_DWORD\t/d\t2\t/f"),
        ];
        std::fs::write(&cmds, lines.join("\r\n")).unwrap();
        run_file(&cmds, &res, true).unwrap();
        let answers = read_results(&std::fs::read_to_string(&res).unwrap());
        assert_eq!(answers.iter().map(|a| a.code).collect::<Vec<_>>(), [0, -1, -1, -1, 0, -1, 0, -1, -1, 0, 0, -1]);
        assert_eq!((answers[1].out.as_str(), answers[4].out.as_str()), ("refused: reg key", "dry-run: sc.exe stop WSearch"));
    }

    #[test]
    fn the_task_survives_odd_names() {
        let t = task(r"PC\Tom & Jerry", Path::new(r"C:\Users\O'Brien\Awesome Valorant.exe"), Path::new(r"C:\a b\c.txt"), Path::new(r"C:\a b\r.txt"));
        assert!(t.contains(r"<UserId>PC\Tom &amp; Jerry</UserId>") && t.contains(r"<Command>C:\Users\O'Brien\Awesome Valorant.exe</Command>"));
        assert!(t.contains(r"<Arguments>--run-for-boost &quot;C:\a b\c.txt&quot; &quot;C:\a b\r.txt&quot;</Arguments>"));
    }

    #[test]
    fn an_ordinary_start_is_no_helper() {
        assert_eq!(helper(&[]), None);
        assert_eq!(helper(&["--hidden".into()]), None);
    }
}
