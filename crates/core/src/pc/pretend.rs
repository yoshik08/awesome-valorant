//! `mock/fakeWindows.ts`: a pretend Windows with a registry, power plans, services and one display. It answers the same
//! commands the real one does; nothing here touches the machine.

use super::{Monitor, Windows};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use sv_shared::boost::{Answer, Cmd, GPU_KEY, HAGS_KEY, HIGH};
use sv_shared::stretch::{Mode, Res};

pub const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
/// The copy of Ultimate Performance that `-duplicatescheme` makes.
pub const MADE: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

#[derive(Clone, Debug, PartialEq)]
pub struct Sys {
    /// "key|name" to type and data
    pub reg: BTreeMap<String, (String, String)>,
    pub plans: Vec<(String, String)>,
    pub plan: String,
    pub services: BTreeMap<String, bool>,
    pub deny_admin: bool,
    pub game: bool,
    pub front: String,
    pub mode: Mode,
    /// What the driver says about filling the screen.
    pub fills: bool,
    pub log: Vec<String>,
}

pub struct Pretend(pub Mutex<Sys>);

fn mode(w: u32, h: u32, hz: u32) -> Mode {
    Mode { res: Res { w, h }, hz, fixed: 0 }
}

impl Default for Pretend {
    fn default() -> Self {
        let value = |k: &str, n: &str, t: &str, d: &str| (format!("{k}|{n}"), (t.to_owned(), d.to_owned()));
        Self(Mutex::new(Sys {
            reg: [
                value(GPU_KEY, "DirectXUserGlobalSettings", "REG_SZ", "VRROptimizeEnable=0;"),
                value(r"HKCU\Software\Microsoft\GameBar", "AutoGameModeEnabled", "REG_DWORD", "0"),
                value(HAGS_KEY, "HwSchMode", "REG_DWORD", "1"),
            ]
            .into(),
            plans: vec![(BALANCED.into(), "Balanced".into()), (HIGH.into(), "High performance".into())],
            plan: BALANCED.into(),
            services: [("WSearch".into(), true), ("DoSvc".into(), false)].into(),
            deny_admin: false,
            game: false,
            front: "explorer.exe".into(),
            mode: mode(1920, 1080, 240),
            fills: true,
            log: Vec::new(),
        }))
    }
}

impl Sys {
    fn answer(&mut self, c: &Cmd) -> Answer {
        self.log.push(format!("{} {}", c.exe, c.args.join(" ")));
        let say = |code: i32, out: String| Answer { code, out };
        if c.admin && self.deny_admin {
            return say(5, "ERROR: Access is denied.".into());
        }
        let missing = || say(1, "ERROR: The system was unable to find the specified registry key or value.".into());
        let a: Vec<&str> = c.args.iter().map(String::as_str).collect();
        match (c.exe, a.as_slice()) {
            ("reg.exe", ["query", key, "/v", name]) => match self.reg.get(&format!("{key}|{name}")) {
                Some((t, d)) => {
                    let d = if t == "REG_DWORD" { format!("0x{:x}", d.parse::<u32>().unwrap_or(0)) } else { d.clone() };
                    say(0, format!("\r\n{key}\r\n    {name}    {t}    {d}\r\n"))
                }
                None => missing(),
            },
            ("reg.exe", ["add", key, "/v", name, "/t", kind, "/d", data, "/f"]) => {
                self.reg.insert(format!("{key}|{name}"), ((*kind).to_owned(), (*data).to_owned()));
                say(0, "The operation completed successfully.".into())
            }
            ("reg.exe", ["delete", key, "/v", name, "/f"]) => self.reg.remove(&format!("{key}|{name}")).map_or_else(missing, |_| say(0, String::new())),
            ("powercfg.exe", ["/getactivescheme"]) => say(0, format!("Power Scheme GUID: {}  (x)", self.plan)),
            ("powercfg.exe", ["/list"]) => say(0, self.plans.iter().map(|(id, n)| format!("Power Scheme GUID: {id}  ({n})\r\n")).collect()),
            ("powercfg.exe", ["-duplicatescheme", _]) => {
                self.plans.push((MADE.into(), "Ultimate Performance".into()));
                say(0, format!("Power Scheme GUID: {MADE}  (Ultimate Performance)"))
            }
            ("powercfg.exe", ["/setactive", id]) if self.plans.iter().any(|p| p.0 == *id) => {
                self.plan = (*id).to_owned();
                say(0, String::new())
            }
            ("sc.exe", ["query", name]) => say(0, format!("        STATE              : {}", if self.services.get(*name) == Some(&true) { "4  RUNNING" } else { "1  STOPPED" })),
            ("sc.exe", [verb @ ("stop" | "start"), name]) => {
                self.services.insert((*name).to_owned(), *verb == "start");
                say(0, String::new())
            }
            _ => say(1, "unknown".into()),
        }
    }
}

impl Windows for Pretend {
    fn monitors(&self) -> Vec<Monitor> {
        let modes = vec![mode(1920, 1080, 240), mode(1920, 1080, 60), mode(1440, 1080, 60), mode(1440, 1080, 240), mode(1280, 960, 240)];
        vec![Monitor { device: r"\\.\DISPLAY1".into(), name: "Panel".into(), primary: true, current: self.0.lock().unwrap().mode, modes }]
    }
    fn show(&self, device: &str, m: Mode) -> Result<Option<bool>, String> {
        let mut s = self.0.lock().unwrap();
        s.log.push(format!("show {device} {}@{} {}", m.res, m.hz, m.fixed));
        s.mode = m;
        Ok(Some(s.fills))
    }
    fn guard(&self, _: &Path) {
        self.0.lock().unwrap().log.push("guard".into());
    }
    fn front(&self) -> Option<String> {
        Some(self.0.lock().unwrap().front.clone())
    }
    fn is_game_running(&self) -> bool {
        self.0.lock().unwrap().game
    }
    fn run(&self, cmds: &[Cmd]) -> Vec<Answer> {
        let mut s = self.0.lock().unwrap();
        cmds.iter().map(|c| s.answer(c)).collect()
    }
    fn game_file(&self) -> String {
        sv_shared::boost::DEFAULT_EXE.into()
    }
}
