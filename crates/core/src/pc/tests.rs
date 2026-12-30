//! `tests/boost.test.ts` and `tests/stretchService.test.ts`, against the pretend Windows.

use super::pretend::{BALANCED, MADE, Sys};
use super::*;
use crate::testing::TempDir;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use sv_shared::boost::{DEFAULT_EXE, GPU_KEY, IFEO_KEY, PRESET_SECTION, TWEAKS, ULTIMATE};
use sv_shared::stretch::{Phase, SECTION, read_ini};

const ORIGINAL: &str =
    "[/Script/ShooterGame.ShooterGameUserSettings]\r\nResolutionSizeX=1920\r\nResolutionSizeY=1080\r\nbShouldLetterbox=True\r\nFullscreenMode=0\r\n\r\n[ScalabilityGroups]\r\nsg.ShadowQuality=3\r\n";
const NATIVE: &str = r"show \\.\DISPLAY1 1920×1080@240 0";
const STRETCHED: &str = r"show \\.\DISPLAY1 1440×1080@240 1";

/// The pretend Windows, shared with the test.
struct Shared(Arc<Pretend>);
impl Windows for Shared {
    fn monitors(&self) -> Vec<Monitor> {
        self.0.monitors()
    }
    fn show(&self, device: &str, mode: Mode) -> Result<Option<bool>, String> {
        self.0.show(device, mode)
    }
    fn guard(&self, state: &Path) {
        self.0.guard(state);
    }
    fn front(&self) -> Option<String> {
        self.0.front()
    }
    fn is_game_running(&self) -> bool {
        self.0.is_game_running()
    }
    fn run(&self, cmds: &[Cmd]) -> Vec<Answer> {
        self.0.run(cmds)
    }
    fn game_file(&self) -> String {
        self.0.game_file()
    }
}

struct Bench {
    dir: TempDir,
    pc: Arc<Pretend>,
    wanted: Arc<Mutex<Wanted>>,
    quiet: Arc<AtomicBool>,
}

impl Bench {
    fn new() -> Self {
        let dir = TempDir::new("pc");
        for f in Self::files(&dir) {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, ORIGINAL).unwrap();
        }
        // Not an account, and not Valorant's.
        std::fs::create_dir_all(dir.path().join("Config/CrashReportClient/Windows")).unwrap();
        std::fs::write(dir.path().join("Config/CrashReportClient/Windows/GameUserSettings.ini"), ORIGINAL).unwrap();
        Self { dir, pc: Arc::default(), wanted: Arc::default(), quiet: Arc::default() }
    }
    fn files(dir: &TempDir) -> Vec<PathBuf> {
        let folders = ["WindowsClient", "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee-ap/WindowsClient", "ffffffff-bbbb-cccc-dddd-eeeeeeeeeeee-eu/Windows"];
        folders.map(|f| dir.path().join("Config").join(f).join("GameUserSettings.ini")).into()
    }
    fn work(&self) -> Work {
        let (wanted, quiet) = (self.wanted.clone(), self.quiet.clone());
        let o = Options {
            data: self.dir.path().to_owned(),
            valorant: Some(self.dir.path().join("Config")),
            windows: Box::new(Shared(self.pc.clone())),
            wanted: Box::new(move || wanted.lock().unwrap().clone()),
            quiet: Box::new(move |on| quiet.store(on, SeqCst)),
            changed: Box::new(|| {}),
        };
        Work::new(o, Arc::default())
    }
    fn sys(&self) -> std::sync::MutexGuard<'_, Sys> {
        self.pc.0.lock().unwrap()
    }
    fn want(&self, w: &mut Work, set: impl FnOnce(&mut Wanted)) -> Status {
        set(&mut self.wanted.lock().unwrap());
        w.settings();
        w.status.lock().unwrap().clone()
    }
    fn game(&self, w: &mut Work, runs: bool) -> Status {
        self.sys().game = runs;
        w.watch();
        w.status.lock().unwrap().clone()
    }
    /// Windows as it is now, without the record of what was asked of it.
    fn now(&self) -> Sys {
        let mut s = self.sys().clone();
        s.log.clear();
        // The extra power plan stays; nobody misses the space.
        s.plans.retain(|p| p.0 != MADE);
        s
    }
    fn width(&self) -> u32 {
        self.sys().mode.res.w
    }
    fn plan(&self) -> String {
        self.sys().plan.clone()
    }
    fn is_on(&self, service: &str) -> bool {
        self.sys().services[service]
    }
    fn shown(&self) -> Vec<String> {
        self.sys().log.iter().filter(|l| l.starts_with("show") || *l == "guard").cloned().collect()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        for f in Self::files(&self.dir) {
            _ = set_read_only(&f, false);
        }
    }
}

fn ini(f: &Path, section: &str, key: &str) -> Option<String> {
    read_ini(&std::fs::read_to_string(f).unwrap(), section).into_iter().find(|k| k.0 == key).map(|k| k.1)
}

#[test]
fn stretch_edits_every_file_keeps_the_first_copy_and_puts_it_back() {
    let b = Bench::new();
    let files = Bench::files(&b.dir);
    assert_eq!(game_settings(Some(&b.dir.path().join("Config"))), files);
    assert!(game_settings(None).is_empty());
    let mut w = b.work();
    assert!(b.want(&mut w, |s| s.stretch = true).stretch.error.is_none());
    for f in &files {
        for (k, v) in [("ResolutionSizeX", "1440"), ("ResolutionSizeY", "1080"), ("bShouldLetterbox", "False"), ("FullscreenMode", "1")] {
            assert_eq!(ini(f, SECTION, k).as_deref(), Some(v), "{k}");
        }
        assert_eq!(ini(f, PRESET_SECTION, "sg.ShadowQuality").as_deref(), Some("3"));
        assert!(is_read_only(f));
        assert_eq!(std::fs::read_to_string(f.with_file_name(super::stretch::BACKUP)).unwrap(), ORIGINAL);
    }
    // A second size keeps the first copy: that one is the original.
    b.want(&mut w, |s| s.res = Res { w: 1280, h: 960 });
    assert_eq!(ini(&files[1], SECTION, "ResolutionSizeX").as_deref(), Some("1280"));
    assert_eq!(std::fs::read_to_string(files[1].with_file_name(super::stretch::BACKUP)).unwrap(), ORIGINAL);
    b.want(&mut w, |s| s.stretch = false);
    for f in &files {
        assert_eq!(std::fs::read_to_string(f).unwrap(), ORIGINAL);
        assert!(!is_read_only(f) && !f.with_file_name(super::stretch::BACKUP).exists());
    }
    assert!(b.shown().is_empty(), "no game: the display is left alone");
}

#[test]
fn while_the_game_runs_the_display_stretches_and_the_file_waits() {
    let b = Bench::new();
    let file = Bench::files(&b.dir).remove(0);
    let mut w = b.work();
    b.game(&mut w, true);
    let s = b.want(&mut w, |s| s.stretch = true);
    assert_eq!((s.stretch.line.as_str(), s.stretch.phase), ("Stretched to 1440×1080 @ 240 Hz", Phase::Stretched));
    assert_eq!(b.shown(), [STRETCHED, "guard"], "the fastest mode of that size, and someone watches over it");
    assert!(std::fs::read_to_string(b.dir.path().join("stretch-state.txt")).unwrap().contains("stretched=1"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), ORIGINAL);
    let s = b.game(&mut w, false);
    assert_eq!(s.stretch.line, "Native");
    assert_eq!(b.shown().last().unwrap(), NATIVE);
    assert_eq!(ini(&file, SECTION, "ResolutionSizeX").as_deref(), Some("1440"));
    assert_eq!(std::fs::read_to_string(b.dir.path().join("stretch-state.txt")).unwrap(), "stretched=0\r\n");
}

#[test]
fn alt_tab_goes_back_and_forth_and_the_end_is_still_native() {
    let b = Bench::new();
    let mut w = b.work();
    b.want(&mut w, |s| (s.stretch, s.native_on_alt_tab) = (true, true));
    b.sys().front = "VALORANT-Win64-Shipping.exe".into();
    b.game(&mut w, true);
    b.sys().front = "Discord.exe".into();
    w.watch();
    assert_eq!((b.width(), w.stretch.watches_front(&w.now)), (1920, true));
    b.sys().front = "VALORANT-Win64-Shipping.exe".into();
    w.watch();
    assert_eq!(b.width(), 1440);
    b.game(&mut w, false);
    assert_eq!((b.width(), w.stretch.watches_front(&w.now)), (1920, false));
    assert_eq!(b.shown(), [STRETCHED, "guard", NATIVE, STRETCHED, NATIVE]);
}

#[test]
fn after_a_crash_the_next_start_puts_the_display_back() {
    let b = Bench::new();
    let mut w = b.work();
    b.game(&mut w, true);
    b.want(&mut w, |s| s.stretch = true);
    drop(w);
    b.sys().game = false;
    let w = b.work();
    assert_eq!((b.width(), w.stretch.status(&w.now).phase), (1920, Phase::Idle));
    // Switched off meanwhile, and the game still on: back as soon as it ends.
    drop(w);
    let mut w = b.work();
    b.game(&mut w, true);
    drop(w);
    b.wanted.lock().unwrap().stretch = false;
    let mut w = b.work();
    assert_eq!(b.width(), 1440);
    b.game(&mut w, false);
    assert_eq!(b.width(), 1920);
}

#[test]
fn a_file_still_waiting_when_the_app_closed_is_written_at_the_next_start() {
    let b = Bench::new();
    let file = Bench::files(&b.dir).remove(1);
    let mut w = b.work();
    b.game(&mut w, true);
    b.want(&mut w, |s| s.stretch = true);
    w.stop();
    drop(w);
    b.sys().game = false;
    drop(b.work());
    assert_eq!(ini(&file, SECTION, "ResolutionSizeX").as_deref(), Some("1440"));
    let written = std::fs::metadata(&file).unwrap().modified().unwrap();
    drop(b.work());
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), written, "once is enough");
}

#[test]
fn quitting_with_the_game_on_leaves_a_native_desktop() {
    let b = Bench::new();
    let mut w = b.work();
    b.want(&mut w, |s| (s.stretch, s.boost) = (true, true));
    b.game(&mut w, true);
    assert_ne!(b.plan(), BALANCED);
    w.stop();
    assert_eq!((b.width(), b.plan().as_str()), (1920, BALANCED));
}

#[test]
fn a_size_the_monitor_lacks_and_black_bars_are_said() {
    let b = Bench::new();
    let mut w = b.work();
    b.game(&mut w, true);
    let s = b.want(&mut w, |s| (s.stretch, s.res) = (true, Res { w: 1000, h: 1000 }));
    assert_eq!((s.stretch.line.as_str(), s.stretch.error.as_deref()), ("Native", Some("1000×1000 isn’t available on this monitor")));
    b.sys().fills = false;
    let s = b.want(&mut w, |s| s.res = Res { w: 1440, h: 1080 });
    assert_eq!(s.stretch.error.as_deref(), Some("The graphics driver kept black bars: set its scaling to Full-screen"));
}

#[test]
fn boost_goes_on_with_the_game_and_everything_goes_back() {
    let b = Bench::new();
    let before = b.now();
    let mut w = b.work();
    let every = |on: bool| TWEAKS.iter().map(|t| (t.id, on)).collect::<BTreeMap<_, _>>();
    let s = b.want(&mut w, |s| (s.boost, s.tweaks) = (true, every(true)));
    assert_eq!(s.boost.tweaks.iter().filter(|t| t.1.applied).count(), 6, "what is meant for the game waits for it");
    let s = b.game(&mut w, true);
    assert!(s.boost.tweaks.values().all(|t| t.applied && t.error.is_none()) && b.quiet.load(SeqCst));
    {
        let sys = b.sys();
        let reg = |k: &str, n: &str| sys.reg.get(&format!("{k}|{n}")).map(|v| v.1.clone());
        assert_eq!(reg(IFEO_KEY, "CpuPriorityClass").as_deref(), Some("3"));
        assert_eq!(reg(GPU_KEY, DEFAULT_EXE).as_deref(), Some("GpuPreference=2;"));
        assert_eq!(reg(GPU_KEY, "DirectXUserGlobalSettings").as_deref(), Some("VRROptimizeEnable=0;SwapEffectUpgradeEnable=1;"));
        assert_eq!(reg(r"HKCU\System\GameConfigStore", "GameDVR_Enabled").as_deref(), Some("0"));
        assert_eq!((sys.services["WSearch"], sys.plan.as_str()), (false, MADE));
        // DoSvc wasn't running: it isn't stopped, and later not started either.
        assert_eq!(sys.log.iter().filter(|l| l.starts_with("sc.exe stop")).collect::<Vec<_>>(), ["sc.exe stop WSearch"]);
    }
    let s = b.game(&mut w, false);
    assert_eq!((s.boost.tweaks.iter().filter(|t| t.1.applied).count(), b.quiet.load(SeqCst)), (6, false));
    assert_eq!((b.plan().as_str(), b.is_on("WSearch"), b.is_on("DoSvc")), (BALANCED, true, false));
    b.want(&mut w, |s| s.boost = false);
    assert_eq!(b.now(), before);
}

#[test]
fn the_ultimate_power_plan_is_used_when_it_is_there() {
    let b = Bench::new();
    b.sys().plans.push((ULTIMATE.into(), "Ultimate Performance".into()));
    let mut w = b.work();
    b.want(&mut w, |s| s.boost = true);
    b.game(&mut w, true);
    assert_eq!(b.plan(), ULTIMATE);
    assert!(!b.sys().log.iter().any(|l| l.contains("-duplicatescheme")));
}

#[test]
fn boost_after_a_crash_undoes_what_was_for_the_game() {
    let b = Bench::new();
    let before = b.now();
    let mut w = b.work();
    b.want(&mut w, |s| (s.boost, s.tweaks) = (true, [(Id::SearchPause, true)].into()));
    b.game(&mut w, true);
    drop(w);
    b.sys().game = false;
    let mut w = b.work();
    assert_eq!((b.plan().as_str(), b.is_on("WSearch")), (BALANCED, true));
    assert!(w.boost.is_applied(Id::GameMode) && !w.boost.is_applied(Id::Power));
    let n = b.sys().log.len();
    w.settings();
    assert_eq!(b.sys().log.len(), n, "nothing twice");
    b.want(&mut w, |s| s.boost = false);
    assert_eq!(b.now(), before);
}

#[test]
fn a_refused_administrator_stays_an_error_and_undoes_cleanly() {
    let b = Bench::new();
    let before = b.now();
    b.sys().deny_admin = true;
    let mut w = b.work();
    let s = b.want(&mut w, |s| s.boost = true);
    let cpu = &s.boost.tweaks[&Id::CpuPriority];
    assert_eq!(cpu.error.as_deref(), Some("High CPU priority for Valorant: ERROR: Access is denied."));
    let asked = b.sys().log.iter().filter(|l| l.contains("CpuPriorityClass")).count();
    let s = b.game(&mut w, true);
    assert!(s.boost.tweaks[&Id::CpuPriority].error.is_some(), "still refused, not “Active”");
    assert_eq!(b.sys().log.iter().filter(|l| l.contains("CpuPriorityClass")).count(), asked, "Windows asks once, not at every game");
    b.game(&mut w, false);
    b.sys().deny_admin = false;
    b.want(&mut w, |s| s.boost = false);
    assert_eq!(Sys { deny_admin: false, ..b.now() }, before);
}

#[test]
fn what_cannot_be_written_down_is_not_changed() {
    let b = Bench::new();
    std::fs::create_dir_all(b.dir.path().join("boost-journal.json")).unwrap();
    let mut w = b.work();
    let before = b.now();
    let s = b.want(&mut w, |s| s.boost = true);
    assert!(s.boost.tweaks[&Id::GameMode].error.as_deref().unwrap().starts_with("Couldn’t write down what it was"));
    assert_eq!(b.now(), before);
}

#[test]
fn the_preset_changes_only_graphics_and_goes_back_beside_stretch() {
    let b = Bench::new();
    let files = Bench::files(&b.dir);
    let mut w = b.work();
    b.want(&mut w, |s| s.stretch = true);
    assert!(w.boost.preset(true, true).is_err(), "not while Valorant runs");
    w.boost.preset(true, false).unwrap();
    let s = w.boost.status(&w.now, false);
    assert!(s.can_preset && s.has_backup);
    for f in &files {
        assert_eq!((ini(f, PRESET_SECTION, "sg.ShadowQuality").as_deref(), ini(f, PRESET_SECTION, "sg.TextureQuality").as_deref()), (Some("0"), Some("0")));
        assert_eq!((ini(f, SECTION, "ResolutionSizeX").as_deref(), is_read_only(f)), (Some("1440"), true));
    }
    w.boost.preset(false, false).unwrap();
    assert_eq!((ini(&files[0], PRESET_SECTION, "sg.ShadowQuality").as_deref(), ini(&files[0], SECTION, "ResolutionSizeX").as_deref()), (Some("3"), Some("1440")));
    assert!(!w.boost.status(&w.now, false).has_backup);
    assert!(Boost::new(b.dir.path().join("x.json"), String::new(), None, Box::new(|_| {})).preset(true, false).is_err());
}

#[test]
fn an_uninstall_leaves_the_pc_as_it_was_before_the_app() {
    let b = Bench::new();
    let (before, files) = (b.now(), Bench::files(&b.dir));
    let mut w = b.work();
    b.want(&mut w, |s| (s.stretch, s.boost) = (true, true));
    w.boost.preset(true, false).unwrap();
    b.game(&mut w, true);
    // The app ended by force with the game: nothing was put back.
    drop(w);
    b.sys().game = false;
    assert_ne!(b.now(), before);
    let (wanted, data) = (b.wanted.clone(), b.dir.path().to_owned());
    undo_everything(Options {
        valorant: Some(data.join("Config")),
        data,
        windows: Box::new(Shared(b.pc.clone())),
        wanted: Box::new(move || wanted.lock().unwrap().clone()),
        quiet: Box::new(|_| {}),
        changed: Box::new(|| {}),
    });
    let mut after = b.now();
    after.game = before.game;
    assert_eq!(after, before);
    for f in files {
        assert_eq!((std::fs::read_to_string(&f).unwrap().as_str(), is_read_only(&f)), (ORIGINAL, false));
    }
}

#[test]
fn the_thread_answers_and_stops() {
    let b = Bench::new();
    let (wanted, said) = (b.wanted.clone(), Arc::new(AtomicBool::new(false)));
    let tell = said.clone();
    let pc = Pc::start(Options {
        data: b.dir.path().to_owned(),
        valorant: Some(b.dir.path().join("Config")),
        windows: Box::new(Shared(b.pc.clone())),
        wanted: Box::new(move || wanted.lock().unwrap().clone()),
        quiet: Box::new(|_| {}),
        changed: Box::new(move || tell.store(true, SeqCst)),
    });
    b.wanted.lock().unwrap().boost = true;
    pc.settings_changed();
    pc.look();
    let (tx, rx) = channel();
    pc.preset(true, move |r| _ = tx.send(r));
    // Long: beside a hundred other tests that all flush files, an answer of 0.2 s took more than five.
    assert_eq!(rx.recv_timeout(Duration::from_secs(30)), Ok(Ok(())));
    let s = pc.status();
    assert!(said.load(SeqCst) && s.boost.tweaks[&Id::GameMode].applied && s.boost.hags == Some(false) && s.stretch.monitors.len() == 1);
    pc.stop();
    pc.stop();
}

#[test]
fn this_pc_is_only_read_until_the_owner_says_so() {
    let d = TempDir::new("this-pc");
    assert!(!is_real(), "a test may never change this PC");
    let pc = super::windows::ThisPc::new(d.path(), false, Some(Box::new(|| true)));
    let l = Windows::monitors(&pc);
    // A build machine may have no display at all; one that is there has modes.
    assert!(l.iter().all(|m| !m.modes.is_empty() && m.device.starts_with(r"\\.\DISPLAY")), "{l:?}");
    if let Some(m) = l.first() {
        assert_eq!(pc.show(&m.device, Mode { res: Res { w: 1280, h: 960 }, hz: m.current.hz, fixed: 1 }), Ok(None));
        assert_eq!(Windows::monitors(&pc)[0].current, m.current);
    }
    assert!(pc.run(&[sv_shared::boost::cmd("powercfg.exe", &["/setactive", "nonsense"], false)])[0].code == 1);
    assert!(pc.is_game_running(), "mock runs ask the mock");
}
