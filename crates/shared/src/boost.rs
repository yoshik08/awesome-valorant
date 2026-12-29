//! `shared/boost.ts`: a few real Windows settings, each with its way back. Nothing here opens, reads or changes Valorant's
//! process. This file knows what to change and how to read Windows' answers; running it is `sv-core`'s job.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Id {
    Quiet,
    Power,
    SearchPause,
    DoPause,
    CpuPriority,
    GpuPref,
    GameMode,
    GameDvrOff,
    WindowedOpt,
    Hags,
}

#[derive(Clone, Copy, Debug)]
pub struct Tweak {
    pub id: Id,
    /// Its name in `settings.json` and the journal.
    pub key: &'static str,
    pub label: &'static str,
    /// On when Valorant starts, back when it ends; the others stay while switched on.
    pub session: bool,
    pub admin: bool,
    /// When Boost is first switched on.
    pub on: bool,
}

const fn t(id: Id, key: &'static str, label: &'static str, session: bool, admin: bool, on: bool) -> Tweak {
    Tweak { id, key, label, session, admin, on }
}

pub const TWEAKS: [Tweak; 10] = [
    t(Id::Quiet, "quiet", "Awesome Valorant gets out of the way", true, false, true),
    t(Id::Power, "power", "High performance power plan", true, false, true),
    t(Id::SearchPause, "searchPause", "Pause Windows Search indexing", true, true, false),
    t(Id::DoPause, "doPause", "Pause update delivery optimization", true, true, false),
    t(Id::CpuPriority, "cpuPriority", "High CPU priority for Valorant", false, true, true),
    t(Id::GpuPref, "gpuPref", "Use the high-performance GPU", false, false, true),
    t(Id::GameMode, "gameMode", "Windows Game Mode", false, false, true),
    t(Id::GameDvrOff, "gameDvrOff", "Game Bar background recording off", false, false, true),
    t(Id::WindowedOpt, "windowedOpt", "Optimizations for windowed games", false, false, true),
    t(Id::Hags, "hags", "Hardware-accelerated GPU scheduling", false, true, false),
];

pub fn tweak(id: Id) -> &'static Tweak {
    &TWEAKS[id as usize]
}

pub const DEFAULT_EXE: &str = r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe";
pub const IFEO_KEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\VALORANT-Win64-Shipping.exe\PerfOptions";
pub const HAGS_KEY: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
pub const GPU_KEY: &str = r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences";
pub const ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";
pub const HIGH: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmd {
    /// reg.exe, powercfg.exe or sc.exe
    pub exe: &'static str,
    pub args: Vec<String>,
    pub admin: bool,
}

pub fn cmd(exe: &'static str, args: &[&str], admin: bool) -> Cmd {
    Cmd { exe, args: args.iter().map(|a| (*a).to_owned()).collect(), admin }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub code: i32,
    pub out: String,
}

/// A registry value; no data: it doesn't exist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reg {
    pub key: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub data: Option<String>,
}

/// What a setting was before, written down before it is changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Original {
    Reg { values: Vec<Reg> },
    Power { scheme: String },
    Service { name: String, was_running: bool },
    Internal,
}

/// `boost-journal.json`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    pub v: u32,
    pub applied: BTreeMap<Id, Original>,
}

impl Default for Journal {
    fn default() -> Self {
        Self { v: 1, applied: BTreeMap::new() }
    }
}

fn is_admin(key: &str) -> bool {
    key.starts_with("HKLM")
}

pub fn reg_query(key: &str, name: &str) -> Cmd {
    cmd("reg.exe", &["query", key, "/v", name], is_admin(key))
}

/// `reg query`'s answer: the value's data, numbers in decimal.
pub fn read_reg(out: &str, name: &str) -> Option<String> {
    out.lines().find_map(|l| {
        let l = l.trim_end_matches('\r');
        let (before, rest) = l.strip_prefix("    ")?.split_once("    REG_")?;
        let (kind, data) = rest.split_once("    ").unwrap_or((rest, ""));
        if !before.trim().eq_ignore_ascii_case(name) {
            return None;
        }
        Some(if kind == "DWORD" { i64::from_str_radix(data.trim().trim_start_matches("0x"), 16).ok()?.to_string() } else { data.to_owned() })
    })
}

pub fn reg_set(v: &Reg) -> Cmd {
    match &v.data {
        None => cmd("reg.exe", &["delete", &v.key, "/v", &v.name, "/f"], is_admin(&v.key)),
        Some(d) => cmd("reg.exe", &["add", &v.key, "/v", &v.name, "/t", &v.kind, "/d", d, "/f"], is_admin(&v.key)),
    }
}

/// "SwapEffectUpgradeEnable=1;VRROptimizeEnable=0;" with one key set and the others kept.
pub fn set_dx(current: Option<&str>, key: &str, value: &str) -> String {
    let kept = current.unwrap_or_default().split(';').map(str::trim).filter(|p| !p.is_empty() && p.split('=').next() != Some(key));
    kept.map(|p| format!("{p};")).collect::<String>() + &format!("{key}={value};")
}

/// The registry values a setting wants. `current`: what a text value holds now, so its other parts stay.
pub fn wanted(id: Id, exe: &str, current: impl Fn(&str, &str) -> Option<String>) -> Vec<Reg> {
    let reg = |key: &str, name: &str, kind: &str, data: String| Reg { key: key.into(), name: name.into(), kind: kind.into(), data: Some(data) };
    let number = |key: &str, name: &str, n: u32| reg(key, name, "REG_DWORD", n.to_string());
    let dx = |name: &str, k: &str, v: &str| reg(GPU_KEY, name, "REG_SZ", set_dx(current(GPU_KEY, name).as_deref(), k, v));
    match id {
        Id::CpuPriority => vec![number(IFEO_KEY, "CpuPriorityClass", 3)],
        Id::GpuPref => vec![dx(exe, "GpuPreference", "2")],
        Id::GameMode => ["AutoGameModeEnabled", "AllowAutoGameMode"].map(|n| number(r"HKCU\Software\Microsoft\GameBar", n, 1)).into(),
        Id::GameDvrOff => vec![number(r"HKCU\System\GameConfigStore", "GameDVR_Enabled", 0), number(r"HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", 0)],
        Id::WindowedOpt => vec![dx("DirectXUserGlobalSettings", "SwapEffectUpgradeEnable", "1")],
        Id::Hags => vec![number(HAGS_KEY, "HwSchMode", 2)],
        Id::Quiet | Id::Power | Id::SearchPause | Id::DoPause => vec![],
    }
}

pub fn service(id: Id) -> Option<&'static str> {
    match id {
        Id::SearchPause => Some("WSearch"),
        Id::DoPause => Some("DoSvc"),
        _ => None,
    }
}

fn is_guid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

/// Every power plan in `powercfg`'s answer, with the name in brackets if there is one.
pub fn schemes(out: &str) -> Vec<(String, String)> {
    let one = |l: &str| {
        let id = l.split_whitespace().find(|w| is_guid(w))?;
        let name = l.split_once('(').and_then(|x| x.1.split_once(')')).map_or("", |x| x.0);
        Some((id.to_lowercase(), name.to_owned()))
    };
    out.lines().filter_map(one).collect()
}

pub fn is_running(sc: &str) -> bool {
    sc.lines().any(|l| {
        let l = l.trim().to_uppercase();
        l.starts_with("STATE") && l.split_whitespace().any(|w| w == "RUNNING")
    })
}

pub const PRESET_SECTION: &str = "[ScalabilityGroups]";
/// 0 = Low or off. Seen in a real file. Resolution, stretch and Reflex are other keys and never touched.
pub const PRESET: [&str; 10] = [
    "sg.ViewDistanceQuality",
    "sg.AntiAliasingQuality",
    "sg.ShadowQuality",
    "sg.GlobalIlluminationQuality",
    "sg.ReflectionQuality",
    "sg.PostProcessQuality",
    "sg.TextureQuality",
    "sg.EffectsQuality",
    "sg.FoliageQuality",
    "sg.ShadingQuality",
];

/// Valorant's program, from the Riot Client's product settings.
pub fn exe_from_yaml(text: &str) -> Option<String> {
    let v = text.lines().find_map(|l| l.trim().strip_prefix("product_install_full_path:"))?.trim().trim_matches('"').replace('/', "\\");
    (!v.is_empty()).then(|| format!(r"{}\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe", v.trim_end_matches('\\')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_is_found_by_its_id() {
        assert!(TWEAKS.iter().all(|t| tweak(t.id).key == t.key && serde_json::to_value(t.id).unwrap() == t.key));
    }

    #[test]
    fn windows_answers_are_read() {
        let out = "\r\nHKEY_CURRENT_USER\\X\r\n    HwSchMode    REG_DWORD    0x2\r\n    C:\\a b\\v.exe    REG_SZ    GpuPreference=1;\r\n";
        assert_eq!((read_reg(out, "hwschmode").as_deref(), read_reg(out, "C:\\a b\\v.exe").as_deref(), read_reg(out, "x")), (Some("2"), Some("GpuPreference=1;"), None));
        let plans = schemes("Power Scheme GUID: 381B4222-f694-41f0-9685-ff5bb260df2e  (Balanced) *\r\nnothing\r\nPower Scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c");
        assert_eq!(plans, [("381b4222-f694-41f0-9685-ff5bb260df2e".into(), "Balanced".into()), (HIGH.into(), String::new())]);
        assert!(is_running("        STATE              : 4  RUNNING \r\n") && !is_running("        STATE              : 1  STOPPED"));
        assert_eq!(
            exe_from_yaml("a: 1\nproduct_install_full_path: \"D:/Riot Games/VALORANT/live\"\n").as_deref(),
            Some(r"D:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe")
        );
        assert_eq!(exe_from_yaml("nothing"), None);
    }

    #[test]
    fn other_parts_of_a_text_value_stay() {
        assert_eq!(set_dx(Some("VRROptimizeEnable=0;SwapEffectUpgradeEnable=0;"), "SwapEffectUpgradeEnable", "1"), "VRROptimizeEnable=0;SwapEffectUpgradeEnable=1;");
        assert_eq!(set_dx(None, "GpuPreference", "2"), "GpuPreference=2;");
        let l = wanted(Id::WindowedOpt, "x", |_, _| Some("A=1;".into()));
        assert_eq!(l[0].data.as_deref(), Some("A=1;SwapEffectUpgradeEnable=1;"));
        assert_eq!(reg_set(&Reg { data: None, ..l[0].clone() }).args[0], "delete");
        assert!(reg_query(IFEO_KEY, "x").admin && !reg_query(GPU_KEY, "x").admin);
    }

    #[test]
    fn the_journal_is_the_one_sexyval_writes() {
        let text = r#"{"v":1,"applied":{"power":{"kind":"power","scheme":"s"},"quiet":{"kind":"internal"},"searchPause":{"kind":"service","name":"WSearch","wasRunning":true},"hags":{"kind":"reg","values":[{"key":"k","name":"n","type":"REG_DWORD","data":null}]}}}"#;
        let j: Journal = serde_json::from_str(text).unwrap();
        assert_eq!(j.applied[&Id::SearchPause], Original::Service { name: "WSearch".into(), was_running: true });
        assert_eq!(serde_json::from_str::<Journal>(&serde_json::to_string(&j).unwrap()).unwrap(), j);
    }
}
