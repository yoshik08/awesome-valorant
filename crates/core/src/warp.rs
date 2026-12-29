//! `main/services/warp.ts`: Cloudflare WARP on and off through its own `warp-cli`. No tunnel of our own and no guessing:
//! every state shown is one the tool reports, and its errors are passed on in its words.

use crate::clips::Cdn;
use crate::http::{Http, Request};
use futures::StreamExt;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sv_shared::boost::Answer;
use sv_shared::warp::*;

/// What is run, and where. The real PC, or a pretend one.
pub trait Machine: Send + Sync {
    /// `warp-cli`, if it is installed.
    fn find(&self) -> Option<PathBuf>;
    /// `None`: the program couldn't be started.
    fn cli(&self, exe: &Path, args: &[&str], longest: Duration) -> Option<Answer>;
    /// `sc query` for WARP's service.
    fn service(&self) -> String;
    fn sleep(&self, d: Duration);
    /// Is this installer signed by Cloudflare?
    fn check(&self, installer: &Path) -> Result<(), BadInstaller>;
    /// Opens it and waits until it closes.
    fn open(&self, installer: &Path) -> std::io::Result<i32>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadInstaller {
    pub why: String,
    /// Damaged on its way, not signed by someone else: worth another download.
    pub damaged: bool,
}

pub struct Warp {
    machine: Box<dyn Machine>,
    http: Arc<dyn Http>,
    cdn: Arc<dyn Cdn>,
    temp: PathBuf,
    changed: Box<dyn Fn() + Send + Sync>,
    /// Whether anything but reading is allowed.
    allowed: bool,
    cli: Mutex<Option<PathBuf>>,
    state: Mutex<Status>,
    /// One look at a time.
    looking: Mutex<()>,
}

const LONG: Duration = Duration::from_secs(15);
const DOWNLOADS: u32 = 3;

fn failed(a: &Answer) -> bool {
    a.code != 0 || a.out.lines().any(|l| l.trim_start().to_lowercase().starts_with("error"))
}

impl Warp {
    pub fn new(machine: Box<dyn Machine>, http: Arc<dyn Http>, cdn: Arc<dyn Cdn>, temp: PathBuf, allowed: bool, changed: Box<dyn Fn() + Send + Sync>) -> Self {
        Self { machine, http, cdn, temp, changed, allowed, cli: Mutex::default(), state: Mutex::default(), looking: Mutex::default() }
    }

    pub fn status(&self) -> Status {
        self.state.lock().unwrap().clone()
    }

    /// False: this version only shows WARP's state.
    pub fn may_change(&self) -> bool {
        self.allowed
    }

    fn put(&self, change: impl FnOnce(&mut Status)) {
        let mut s = self.state.lock().unwrap();
        let before = s.clone();
        change(&mut s);
        let news = *s != before;
        drop(s);
        if news {
            (self.changed)();
        }
    }

    fn cli(&self) -> Option<PathBuf> {
        let mut c = self.cli.lock().unwrap();
        if c.is_none() {
            *c = self.machine.find();
        }
        c.clone()
    }

    /// WARP's mode and proxy port, only read. The app never changes the mode: that would redo the whole PC's network.
    pub fn mode(&self) -> Option<(Option<String>, Option<u16>)> {
        let a = self.machine.cli(&self.cli()?, &["settings"], Duration::from_secs(8));
        Some(a.map_or((None, None), |a| read_settings(&a.out)))
    }

    /// Reads the real state again. Takes a moment: not for the window's thread.
    pub fn look(&self) -> Phase {
        self.look_with(None)
    }

    fn look_with(&self, action_error: Option<String>) -> Phase {
        let _one = self.looking.lock().unwrap();
        let (phase, error) = self.read();
        self.put(|s| (s.phase, s.error) = (phase, error.or(action_error)));
        phase
    }

    fn read(&self) -> (Phase, Option<String>) {
        let Some(cli) = self.cli() else { return (Phase::NotInstalled, None) };
        let Some(a) = self.machine.cli(&cli, &["status"], LONG) else {
            // Uninstalled meanwhile, or it can't start: look for it again next time.
            *self.cli.lock().unwrap() = None;
            return if self.machine.find().is_none() { (Phase::NotInstalled, None) } else { (Phase::Error, Some("warp-cli couldn’t be started".into())) };
        };
        let mut phase = read_status(&a.out);
        if (phase == Phase::Error || a.code != 0) && is_service_running(&self.machine.service()) == Some(false) {
            phase = Phase::ServiceDown;
        }
        let error = match phase {
            Phase::ServiceDown => Some(said(&a.out, "warp-svc isn’t running.")),
            Phase::Error => Some(said(&a.out, &format!("warp-cli status ended with code {} and printed nothing.", a.code))),
            _ => None,
        };
        (phase, error)
    }

    /// Switches WARP on or off, and registers this PC first if it never was. Waits until it settles.
    pub fn set(&self, on: bool) {
        if !self.allowed || self.status().busy.is_some() {
            return;
        }
        self.put(|s| (s.busy, s.error) = (Some(on), None));
        let error = self.switch(on).err();
        self.look_with(error);
        self.put(|s| s.busy = None);
    }

    fn switch(&self, on: bool) -> Result<(), String> {
        let before = self.look();
        let Some(cli) = self.cli().filter(|_| !matches!(before, Phase::NotInstalled | Phase::ServiceDown)) else { return Ok(()) };
        if on && before == Phase::RegistrationMissing {
            self.register(&cli)?;
        }
        let verb = if on { "connect" } else { "disconnect" };
        let ask = || self.machine.cli(&cli, &[verb], LONG).unwrap_or(Answer { code: -1, out: "warp-cli couldn’t be started".into() });
        let mut a = ask();
        if on && a.code != 0 && is_unregistered(&a.out) {
            self.register(&cli)?;
            a = ask();
        }
        if failed(&a) {
            log::warn!("warp-cli {verb} failed");
            // The daemon being down is said by the state itself.
            return if is_daemon_down(&a.out) { Ok(()) } else { Err(said(&a.out, &format!("warp-cli {verb} ended with code {}.", a.code))) };
        }
        // It answers at once; the tunnel follows about a second later.
        let target = if on { Phase::Connected } else { Phase::Disconnected };
        let old = if on { Phase::Disconnected } else { Phase::Connected };
        let mut now = self.look();
        for _ in 0..24 {
            if now == target || !(now == Phase::Connecting || now == old) {
                break;
            }
            self.machine.sleep(Duration::from_millis(500));
            now = self.look();
        }
        if now == target || self.status().error.is_some() {
            Ok(())
        } else {
            Err(format!("WARP didn’t {} ({}). Check the Cloudflare WARP app.", if on { "finish connecting" } else { "disconnect" }, now.text()))
        }
    }

    fn register(&self, cli: &Path) -> Result<(), String> {
        let a = self.machine.cli(cli, &["--accept-tos", "registration", "new"], Duration::from_secs(30));
        match a {
            Some(a) if !failed(&a) => Ok(()),
            a => Err(format!("Registering this device with WARP failed: {}", a.map_or("it couldn’t be started".into(), |a| said(&a.out, &format!("code {}", a.code))))),
        }
    }

    /// Downloads Cloudflare's own installer, checks that Cloudflare signed it, opens it, and looks again once it closed.
    pub fn install(&self, rt: &tokio::runtime::Handle) {
        if !self.allowed || matches!(self.status().install, Install::Downloading { .. } | Install::Installing) {
            return;
        }
        self.put(|s| s.install = Install::Downloading { attempt: 1, received: 0, total: 0 });
        let dir = self.temp.join(format!("awesome-valorant-warp-{}", crate::time::random_hex(6)));
        let done = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|()| self.fetch_and_open(&dir, rt));
        _ = std::fs::remove_dir_all(&dir);
        *self.cli.lock().unwrap() = None;
        if let Err(e) = done {
            log::warn!("installing WARP: {e}");
            return self.put(|s| s.install = Install::Failed(e));
        }
        self.put(|s| s.install = Install::Idle);
        // Its service takes a few seconds to come up.
        for _ in 0..10 {
            if self.look() != Phase::ServiceDown {
                break;
            }
            self.machine.sleep(Duration::from_secs(1));
        }
    }

    fn fetch_and_open(&self, dir: &Path, rt: &tokio::runtime::Handle) -> Result<(), String> {
        let mut attempt = 1;
        let file = loop {
            let file = rt.block_on(self.download(dir, attempt))?;
            match self.machine.check(&file) {
                Ok(()) => break file,
                Err(bad) => {
                    _ = std::fs::remove_file(&file);
                    if !bad.damaged {
                        return Err(format!("{} It was not opened.", bad.why));
                    }
                    if attempt == DOWNLOADS {
                        return Err(format!("The installer kept arriving damaged ({attempt} tries; last: {}). It was not opened. Check your connection and try again.", bad.why));
                    }
                    attempt += 1;
                }
            }
        };
        self.put(|s| s.install = Install::Installing);
        match self.machine.open(&file).map_err(|e| e.to_string())? {
            0 | 3010 | 1641 => Ok(()),
            1602 => Err("The WARP install was cancelled.".into()),
            n => Err(format!("The WARP installer closed with code {n}.")),
        }
    }

    async fn download(&self, dir: &Path, attempt: u32) -> Result<PathBuf, String> {
        // Cloudflare sends a versioned address on the same server. Anywhere else is refused.
        let host = |u: &str| url::Url::parse(u).ok().filter(|u| u.scheme() == "https").and_then(|u| u.host_str().map(str::to_owned));
        let mut at = DOWNLOAD.to_owned();
        for _ in 0..5 {
            let r = self.http.send(Request { method: crate::http::Method::Head, ..Request::get(&at).no_redirects() }).await.map_err(|e| format!("Cloudflare’s download server: {e}"))?;
            if !(300..400).contains(&r.status) {
                break;
            }
            let next = r.header("location").and_then(|l| url::Url::parse(&at).ok()?.join(l).ok()).map(String::from).ok_or("Cloudflare’s download server sent an empty address.")?;
            if host(&next) != host(DOWNLOAD) {
                return Err(format!("The download was redirected to {}, not Cloudflare. Stopped.", host(&next).unwrap_or("an unsafe address".into())));
            }
            at = next;
        }
        let a = self.cdn.get(&at, None).await?;
        if a.status != 200 {
            return Err(format!("Cloudflare’s download server answered HTTP {}.", a.status));
        }
        let total = a.length.unwrap_or(0);
        let (mut bytes, mut hash, mut body, mut shown) = (Vec::with_capacity(total.min(1 << 28) as usize), Sha256::new(), a.body, Instant::now());
        while let Some(chunk) = body.next().await {
            let chunk = chunk?;
            hash.update(&chunk);
            bytes.extend_from_slice(&chunk);
            if bytes.len() > 1 << 30 {
                return Err("The download is far too large. Stopped.".into());
            }
            if shown.elapsed() > Duration::from_millis(150) {
                shown = Instant::now();
                self.put(|s| s.install = Install::Downloading { attempt, received: bytes.len() as u64, total });
            }
        }
        if total > 0 && bytes.len() as u64 != total {
            return Err(format!("The download stopped early ({} of {total} bytes).", bytes.len()));
        }
        self.put(|s| s.install = Install::Downloading { attempt, received: bytes.len() as u64, total: bytes.len() as u64 });
        let kind = if bytes.starts_with(b"MZ") { "exe" } else { "msi" };
        let file = dir.join(format!("Cloudflare_WARP.{kind}"));
        crate::files::write_atomic(&file, &bytes).map_err(|e| e.to_string())?;
        // A disk or an antivirus that changed it shows here, before Windows complains about the signature.
        let kept = std::fs::read(&file).map_err(|e| e.to_string())?;
        if Sha256::digest(&kept) != hash.finalize() {
            return Err("The download was damaged on its way to disk. Try again.".into());
        }
        Ok(file)
    }
}

/// This PC.
pub struct ThisPc;

fn system(exe: &str) -> PathBuf {
    crate::pc::system_file(exe)
}

impl Machine for ThisPc {
    fn find(&self) -> Option<PathBuf> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path).map(|d| d.join("warp-cli.exe")).chain([DEFAULT_CLI.into()]).find(|f| f.is_absolute() && f.is_file())
    }
    fn cli(&self, exe: &Path, args: &[&str], longest: Duration) -> Option<Answer> {
        exe.is_file().then(|| crate::pc::exec(exe, args, longest))
    }
    fn service(&self) -> String {
        crate::pc::exec(&system("sc.exe"), &["query", SERVICE], Duration::from_secs(5)).out
    }
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }

    fn check(&self, installer: &Path) -> Result<(), BadInstaller> {
        // The path goes in as an argument of the script block, never as part of the command.
        const SCRIPT: &str = "& { param($f) $s = Get-AuthenticodeSignature -LiteralPath $f; \"$($s.Status)|$($s.SignerCertificate.Subject)\" }";
        let ps = system(r"WindowsPowerShell\v1.0\powershell.exe");
        let file = format!("'{}'", installer.display().to_string().replace('\'', "''"));
        let a = crate::pc::exec(&ps, &["-NoProfile", "-NonInteractive", "-Command", SCRIPT, &file], Duration::from_secs(60));
        let (status, subject) = a.out.trim().split_once('|').unwrap_or((a.out.trim(), ""));
        judge(status, subject)
    }

    fn open(&self, installer: &Path) -> std::io::Result<i32> {
        // Cloudflare's own window, which asks for the administrator itself.
        let msi = installer.extension().is_some_and(|e| e == "msi");
        let mut c = if msi { Command::new(system("msiexec.exe")) } else { Command::new(installer) };
        if msi {
            c.arg("/i").arg(installer);
        }
        Ok(c.status()?.code().unwrap_or(-1))
    }
}

fn judge(status: &str, subject: &str) -> Result<(), BadInstaller> {
    let by_cloudflare = subject.contains("O=\"Cloudflare, Inc.") || subject.contains("O=Cloudflare, Inc.");
    match status {
        "Valid" if by_cloudflare => Ok(()),
        "Valid" => Err(BadInstaller { why: format!("The installer is signed by someone other than Cloudflare ({subject})."), damaged: false }),
        s => Err(BadInstaller {
            why: format!("Windows couldn’t verify the installer’s signature ({}).", if s.is_empty() { "no answer" } else { s }),
            damaged: matches!(s, "HashMismatch" | "NotSigned" | "UnknownError"),
        }),
    }
}

/// A made-up PC with WARP on it, for the mock and the tests.
pub struct Pretend(pub Mutex<PretendPc>);

#[derive(Clone, Debug)]
pub struct PretendPc {
    pub installed: bool,
    pub registered: bool,
    pub service: bool,
    pub connected: bool,
    /// Looks that still say "Connecting".
    pub settling: u32,
    pub refuses: Option<String>,
    pub says: Option<String>,
    /// What the signature check and the installer say, in turn.
    pub checks: Vec<Result<(), BadInstaller>>,
    pub closes_with: i32,
    pub log: Vec<String>,
}

impl Default for Pretend {
    fn default() -> Self {
        Self(Mutex::new(PretendPc { installed: true, registered: true, service: true, connected: false, settling: 0, refuses: None, says: None, checks: Vec::new(), closes_with: 0, log: Vec::new() }))
    }
}

impl Machine for Pretend {
    fn find(&self) -> Option<PathBuf> {
        self.0.lock().unwrap().installed.then(|| DEFAULT_CLI.into())
    }
    fn cli(&self, _: &Path, args: &[&str], _: Duration) -> Option<Answer> {
        let mut m = self.0.lock().unwrap();
        m.log.push(args.join(" "));
        let say = |code: i32, out: &str| Some(Answer { code, out: out.to_owned() });
        if !m.installed {
            return None;
        }
        if !m.service {
            return say(1, "Error: Unable to connect to the CloudflareWARP daemon: The system cannot find the file specified. (os error 2)");
        }
        match args.last().copied() {
            Some("status") if m.says.is_some() => say(0, m.says.as_deref().unwrap_or_default()),
            Some("status") if !m.registered => say(0, "Status update: Unable\nReason: Registration Missing"),
            Some("status") if m.settling > 0 => {
                m.settling -= 1;
                say(0, "Status update: Connecting\nReason: Checking")
            }
            Some("status") => say(0, if m.connected { "Status update: Connected\nNetwork: healthy" } else { "Status update: Disconnected\nReason: Manual Disconnection" }),
            Some("settings") => say(0, "Mode: Warp"),
            Some("new") => {
                m.registered = true;
                say(0, "Success")
            }
            Some("connect") => {
                if let Some(e) = &m.refuses {
                    return say(1, e);
                }
                if !m.registered {
                    return say(1, "Error: Registration Missing");
                }
                (m.connected, m.settling) = (true, 2);
                say(0, "Success")
            }
            Some("disconnect") => {
                m.connected = false;
                say(0, "Success")
            }
            _ => say(1, "error: unrecognized subcommand"),
        }
    }
    fn service(&self) -> String {
        format!("STATE : {}", if self.0.lock().unwrap().service { "4  RUNNING" } else { "1  STOPPED" })
    }
    fn sleep(&self, _: Duration) {}
    fn check(&self, _: &Path) -> Result<(), BadInstaller> {
        let mut m = self.0.lock().unwrap();
        if m.checks.is_empty() { Ok(()) } else { m.checks.remove(0) }
    }
    fn open(&self, installer: &Path) -> std::io::Result<i32> {
        let size = std::fs::metadata(installer)?.len();
        let mut m = self.0.lock().unwrap();
        m.log.push(format!("open {} {size}", installer.file_name().unwrap_or_default().to_string_lossy()));
        m.installed |= m.closes_with == 0;
        Ok(m.closes_with)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::Answer as Clip;
    use crate::http::{NoAnswer, Response};
    use crate::testing::TempDir;
    use futures::future::{BoxFuture, FutureExt};
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    struct Shared(Arc<Pretend>);
    impl Machine for Shared {
        fn find(&self) -> Option<PathBuf> {
            self.0.find()
        }
        fn cli(&self, e: &Path, a: &[&str], l: Duration) -> Option<Answer> {
            self.0.cli(e, a, l)
        }
        fn service(&self) -> String {
            self.0.service()
        }
        fn sleep(&self, _: Duration) {}
        fn check(&self, f: &Path) -> Result<(), BadInstaller> {
            self.0.check(f)
        }
        fn open(&self, f: &Path) -> std::io::Result<i32> {
            self.0.open(f)
        }
    }

    /// Cloudflare's download server: one redirect, then the file in small pieces.
    struct Server {
        to: &'static str,
        fetched: AtomicUsize,
    }
    impl Http for Server {
        fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            let headers = if r.url == DOWNLOAD { vec![("location".into(), self.to.into())] } else { Vec::new() };
            async move { Ok(Response { status: if headers.is_empty() { 200 } else { 302 }, headers, body: Vec::new() }) }.boxed()
        }
    }
    impl Cdn for Server {
        fn get(&self, url: &str, _: Option<String>) -> BoxFuture<'static, Result<Clip, String>> {
            assert!(url.starts_with("https://downloads.cloudflareclient.com/"), "{url}");
            self.fetched.fetch_add(1, SeqCst);
            let data: Vec<u8> = (0..200_003u32).map(|i| (i * 31 + 7) as u8).collect();
            let body = futures::stream::iter(data.chunks(4096).map(|c| Ok(c.to_vec())).collect::<Vec<_>>());
            async move { Ok(Clip { status: 200, length: Some(200_003), content_range: None, body: Box::pin(body) }) }.boxed()
        }
    }

    struct Bench {
        pc: Arc<Pretend>,
        server: Arc<Server>,
        warp: Warp,
        _dir: TempDir,
    }

    fn bench(to: &'static str, set: impl FnOnce(&mut PretendPc)) -> Bench {
        let (dir, pc, server) = (TempDir::new("warp"), Arc::new(Pretend::default()), Arc::new(Server { to, fetched: AtomicUsize::new(0) }));
        set(&mut pc.0.lock().unwrap());
        let warp = Warp::new(Box::new(Shared(pc.clone())), server.clone(), server.clone(), dir.path().to_owned(), true, Box::new(|| {}));
        Bench { pc, server, warp, _dir: dir }
    }

    const HERE: &str = "/v1/download/windows/version/2026.8.2115.0";

    #[test]
    fn on_and_off_wait_until_the_tunnel_settles() {
        let b = bench(HERE, |_| {});
        assert_eq!((b.warp.status().phase, b.warp.look()), (Phase::Unknown, Phase::Disconnected));
        b.warp.set(true);
        assert_eq!(b.warp.status(), Status { phase: Phase::Connected, ..Default::default() });
        b.warp.set(false);
        assert_eq!(b.warp.status().phase, Phase::Disconnected);
    }

    #[test]
    fn a_new_pc_is_registered_once() {
        let b = bench(HERE, |m| m.registered = false);
        assert_eq!(b.warp.look(), Phase::RegistrationMissing);
        [true, false, true].into_iter().for_each(|on| b.warp.set(on));
        assert_eq!(b.warp.status().phase, Phase::Connected);
        assert_eq!(b.pc.0.lock().unwrap().log.iter().filter(|l| l.contains("registration new")).count(), 1);
    }

    #[test]
    fn what_goes_wrong_is_said_in_warps_own_words() {
        let b = bench(HERE, |m| m.service = false);
        b.warp.look();
        b.warp.set(true);
        let s = b.warp.status();
        assert!(s.phase == Phase::ServiceDown && s.error.unwrap().contains("daemon"));
        assert!(!b.pc.0.lock().unwrap().log.iter().any(|l| l == "connect"));

        let b = bench(HERE, |m| m.refuses = Some("Error: Settings are locked by your organization".into()));
        b.warp.set(true);
        assert_eq!(b.warp.status(), Status { phase: Phase::Disconnected, error: Some("Error: Settings are locked by your organization".into()), ..Default::default() });

        let b = bench(HERE, |m| m.says = Some("Status update: Sleeping".into()));
        assert_eq!(b.warp.look(), Phase::Error);
        assert_eq!(b.warp.status().error.as_deref(), Some("Status update: Sleeping"));
        assert_eq!(bench(HERE, |m| m.installed = false).warp.look(), Phase::NotInstalled);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_installer_is_fetched_checked_and_opened() {
        let rt = tokio::runtime::Handle::current();
        let run = async |b: Bench| {
            let rt = rt.clone();
            tokio::task::spawn_blocking(move || {
                b.warp.install(&rt);
                b
            })
            .await
            .unwrap()
        };
        let bad = |damaged: bool| Err(BadInstaller { why: "Signed by Mallory.".into(), damaged });
        let b = run(bench(HERE, |m| m.installed = false)).await;
        assert_eq!((b.warp.status().phase, b.warp.status().install), (Phase::Disconnected, Install::Idle));
        assert!(b.pc.0.lock().unwrap().log.contains(&"open Cloudflare_WARP.msi 200003".into()));

        let b = run(bench("https://mirror.example.com/warp.msi", |m| m.installed = false)).await;
        assert_eq!((b.warp.status().install, b.server.fetched.load(SeqCst)), (Install::Failed("The download was redirected to mirror.example.com, not Cloudflare. Stopped.".into()), 0));

        let b = run(bench(HERE, |m| (m.installed, m.checks) = (false, vec![bad(false)]))).await;
        assert_eq!((b.warp.status().install, b.server.fetched.load(SeqCst)), (Install::Failed("Signed by Mallory. It was not opened.".into()), 1));

        let b = run(bench(HERE, |m| (m.installed, m.checks) = (false, vec![bad(true)]))).await;
        assert_eq!((b.warp.status().install, b.server.fetched.load(SeqCst)), (Install::Idle, 2));

        let b = run(bench(HERE, |m| (m.installed, m.checks) = (false, vec![bad(true); 3]))).await;
        assert!(matches!(b.warp.status().install, Install::Failed(e) if e.contains("kept arriving damaged (3 tries")));
        assert!(!b.pc.0.lock().unwrap().log.iter().any(|l| l.starts_with("open")));

        let b = run(bench(HERE, |m| (m.installed, m.closes_with) = (false, 1602))).await;
        assert_eq!(b.warp.status().install, Install::Failed("The WARP install was cancelled.".into()));
    }

    #[test]
    fn only_cloudflares_signature_counts() {
        let cf = r#"CN="Cloudflare, Inc.", O="Cloudflare, Inc.", L=San Francisco, S=California, C=US"#;
        assert_eq!(judge("Valid", cf), Ok(()));
        assert!(!judge("Valid", r#"CN="Cloudflare, Inc.", O=Mallory"#).unwrap_err().damaged);
        assert!(judge("HashMismatch", cf).unwrap_err().damaged && !judge("NotTrusted", cf).unwrap_err().damaged && !judge("", "").unwrap_err().damaged);
    }

    #[test]
    fn a_trial_version_only_reads() {
        let pc = Arc::new(Pretend::default());
        let server = Arc::new(Server { to: HERE, fetched: AtomicUsize::new(0) });
        let w = Warp::new(Box::new(Shared(pc.clone())), server.clone(), server, std::env::temp_dir(), false, Box::new(|| {}));
        w.set(true);
        assert_eq!((w.look(), pc.0.lock().unwrap().log.clone()), (Phase::Disconnected, vec!["status".to_owned()]));
        assert_eq!(w.mode(), Some((Some("Warp".into()), None)));
    }
}
