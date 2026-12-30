//! Sign in, restart, silent re-login, store, /val connect, upload, phone, disconnect: the real services over real HTTP,
//! against SexyVal 3.0.1's own mock Riot server and a fake /val Worker.
//!
//! Needs the reference build: a clone of SexyVal at `v3.0.1` in `.ref/sexyval-3.0.1` with `npm ci` and
//! `npm run build:main` done, and Node.

use fake_val::FakeVal;
use futures::future::{BoxFuture, FutureExt};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use sv_core::accounts::{AccountEvent, Accounts, AccountsOptions, SignIn};
use sv_core::http::{Http, Net, Request};
use sv_core::jar::{Jars, merge_answer};
use sv_core::riot::{AccountMode, Session, SessionOptions};
use sv_core::shop;
use sv_core::time::{SystemTimes, Time};
use sv_core::val_web_sync::{ValWebHost, ValWebOptions, ValWebSync};
use sv_shared::authorize::{AuthorizeVerdict, BROWSER_HEADERS, classify_authorize};
use sv_shared::connection::{AuthRedirect, AuthUrls, TokenSource};
use sv_shared::types::{AccountStatus, Catalog, ShopView};
use sv_shared::val_web::ValCookie;

struct Mock {
    child: Child,
    base: String,
    dir: PathBuf,
}

impl Mock {
    fn start(name: &str) -> Self {
        // SexyVal 4 is tested from a copy of this folder, without the reference in it (tools/edition.mjs).
        let root = std::env::var_os("SEXYVAL_REF").map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.ref/sexyval-3.0.1"), PathBuf::from);
        let script = root.join("dist-electron/mock/standalone.js");
        assert!(script.exists(), "no reference build at {}: see the top of this file", script.display());
        let dir = std::env::temp_dir().join(format!("awesome-valorant-e2e-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Its own temp folder, so its lockfile never meets another mock's.
        let mut child =
            Command::new("node").arg(script).arg("0").current_dir(root).env("TEMP", &dir).env("TMP", &dir).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("Node runs the mock server");
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let base =
            lines.by_ref().map_while(Result::ok).find_map(|l| l.split_once("control: ").and_then(|(_, u)| u.split_once("/__mock")).map(|(b, _)| b.to_owned())).expect("the mock says where it listens");
        std::thread::spawn(move || lines.for_each(drop));
        Self { child, base, dir }
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Host {
    accounts: Arc<Accounts>,
    enabled: AtomicBool,
    shop: Mutex<Option<ShopView>>,
}

impl ValWebHost for Host {
    fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }
    fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::SeqCst);
    }
    fn active_sign_in(&self) -> Option<SignIn> {
        self.accounts.active_sign_in()
    }
    fn sign_in_by_puuid(&self, puuid: &str) -> Option<SignIn> {
        self.accounts.sign_in_by_puuid(puuid)
    }
    fn sso_cookies(&self, id: &str) -> Vec<ValCookie> {
        self.accounts.sso_cookies(id)
    }
    fn current_shop(&self) -> Option<ShopView> {
        self.shop.lock().unwrap().clone()
    }
    fn changed(&self) {}
    fn verify_art(&self, view: ShopView) -> BoxFuture<'_, ShopView> {
        futures::future::ready(view).boxed()
    }
}

/// One run of the app on a data folder.
struct App {
    accounts: Arc<Accounts>,
    session: Session,
    host: Arc<Host>,
    val: Arc<ValWebSync>,
    http: Arc<dyn Http>,
    time: Arc<dyn Time>,
}

fn open(mock: &Mock, val_base: &str, linked: bool) -> App {
    let data = mock.dir.join("data");
    // Valorant's own log names the version, so the only machine these tests ask is this one.
    let log = mock.dir.join("ShooterGame.log");
    std::fs::write(&log, "CI server version: release-12.00-shipping-1-1234567").unwrap();
    let http: Arc<dyn Http> = Arc::new(Net::new().unwrap());
    let time: Arc<dyn Time> = SystemTimes::new();
    let val: Arc<OnceLock<Arc<ValWebSync>>> = Arc::default();
    let to_val = val.clone();
    let accounts = Accounts::load(AccountsOptions {
        file: data.join("accounts.json"),
        jars: Jars::new(data.join("sign-in")),
        urls: AuthUrls::mock(&mock.base),
        http: http.clone(),
        time: time.clone(),
        on_event: Box::new(move |e| {
            if let (AccountEvent::SignedIn { puuid, .. }, Some(v)) = (e, to_val.get()) {
                v.on_reauth(&puuid);
            }
        }),
    });
    let host = Arc::new(Host { accounts: accounts.clone(), enabled: AtomicBool::new(linked), shop: Mutex::default() });
    let svc = ValWebSync::load(ValWebOptions { file: data.join("val-web.json"), base: val_base.into(), page: "https://page.test".into(), http: http.clone(), time: time.clone(), host: host.clone() });
    let _ = val.set(svc.clone());
    let session = Session::new(SessionOptions {
        lockfile: mock.dir.join("no-riot-client"),
        shooter_log: log,
        cache: data.join("connection-cache.json"),
        override_pd: Some(format!("{}/pd", mock.base)),

        override_glz: None,
        http: http.clone(),
        store_http: http.clone(),
        time: time.clone(),
        accounts: Some(accounts.clone()),
        mode: Box::new(|| AccountMode::Follow),
        platform: Box::new(|| "PC".into()),
    });
    App { accounts, session, host, val: svc, http, time }
}

impl App {
    /// What the sign-in window hands over once Riot's page redirects: tokens, and the cookies Riot set.
    async fn riot_page(&self, mock: &Mock) -> (AuthRedirect, Vec<ValCookie>) {
        let r = self.http.send(Request::get(AuthUrls::mock(&mock.base).authorize).headers(BROWSER_HEADERS).no_redirects()).await.unwrap();
        let v = classify_authorize(r.status, r.header("location"));
        let cookies = merge_answer(&[], &r, &v, self.time.wall_ms());
        let AuthorizeVerdict::Ok(redirect) = v else { panic!("the mock signs in: {v:?}") };
        (redirect, cookies)
    }

    async fn store(&self) -> ShopView {
        self.session.ensure().await.expect("a saved sign-in is enough");
        let me = self.session.snapshot().puuid.unwrap();
        let (sf, source) = self.session.storefront(&me).await.unwrap();
        let wallet = self.session.wallet(&me).await.unwrap();
        let empty = Catalog::default();
        let now = self.time.wall_ms();
        shop::view_of(shop::parse_storefront(&sf, &shop::SkinLookup::new(&empty, &Default::default()), now), shop::parse_wallet(&wallet), source, &me, now)
    }
}

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..200 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never happened: {what}");
}

/// Everything in the folder at one moment. A file being saved right then is renamed between the listing and the reading:
/// then it looks again, so nothing is left out.
fn every_file(dir: &Path) -> Vec<Vec<u8>> {
    fn look(dir: &Path) -> std::io::Result<Vec<Vec<u8>>> {
        let mut all = Vec::new();
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() { all.extend(look(&p)?) } else { all.push(std::fs::read(&p)?) }
        }
        Ok(all)
    }
    for _ in 0..50 {
        if let Ok(all) = look(dir) {
            return all;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    look(dir).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn sign_in_survives_a_restart_and_feeds_the_web_store() {
    let mock = Mock::start("val");
    let worker = FakeVal::start(0).await.unwrap();

    // First run: sign in, read the store with Valorant and the Riot Client closed, turn /val on.
    let app = open(&mock, &worker.base, false);
    let (redirect, cookies) = app.riot_page(&mock).await;
    let me = app.accounts.add(&redirect, &cookies).await.unwrap();
    assert_eq!((me.status, me.region.as_deref(), me.name.as_deref()), (AccountStatus::Ok, Some("eu"), Some("Vibe")));
    let store = app.store().await;
    assert_eq!((store.daily.len(), store.source.as_deref(), app.session.snapshot().source), (4, Some("v3 POST"), TokenSource::SignIn));
    let puuid = me.puuid.clone().unwrap();
    *app.host.shop.lock().unwrap() = Some(store);
    assert!(app.val.connect(true).await.unwrap().linked);
    until("the first key and store upload", || worker.held(&puuid).is_some_and(|h| h.uploads == 1 && h.snapshot.is_some())).await;
    let held = worker.held(&puuid).unwrap();
    assert_eq!(held.cookies, ["ssid", "tdid"]);
    assert_eq!(held.snapshot.unwrap()["daily"].as_array().map(Vec::len), Some(4));

    // Nothing secret on disk in the clear: no token, no cookie.
    let ssid = app.accounts.sso_cookies(&me.id).into_iter().find(|c| c.name == "ssid").unwrap().value;
    for secret in [ssid.as_bytes(), redirect.access_token.as_bytes()] {
        assert!(!every_file(&mock.dir.join("data")).iter().any(|f| f.windows(secret.len()).any(|w| w == secret)), "a secret reached the disk");
    }
    app.accounts.stop();
    app.val.stop();
    drop(app);

    // Restart: no page, no password. The saved cookies sign in again, and the fresh ones go to the Worker.
    let app = open(&mock, &worker.base, true);
    assert_eq!(app.accounts.list()[0].status, AccountStatus::Pending);
    assert!(app.accounts.silent_reauth(&me.id).await);
    assert_eq!(app.accounts.list()[0].status, AccountStatus::Ok);
    let fresh = app.accounts.sso_cookies(&me.id).into_iter().find(|c| c.name == "ssid").unwrap().value;
    assert_ne!(fresh, ssid, "Riot rotates ssid on every visit");
    assert_eq!(app.store().await.daily.len(), 4);
    until("the upload after the re-login", || worker.held(&puuid).is_some_and(|h| h.uploads == 2)).await;

    // A phone gets in with the Riot ID and the PIN.
    app.val.add_device("4207").await.unwrap();
    let claim = |pin: &str| app.http.send(Request::post(format!("{}/api/claim", worker.base), serde_json::json!({ "riotId": "vibe #0001", "pin": pin })));
    assert_eq!(claim("0000").await.ok().map(|r| r.status), Some(401));
    assert_eq!(claim("4207").await.ok().map(|r| r.status), Some(200));
    until("phone added", || app.val.status().device.is_some_and(|d| d.claimed_at.is_some())).await;

    // The Worker down: nothing is forgotten. Back up: disconnect deletes its copy and the link here.
    worker.fail_with(Some(503));
    assert!(app.val.disconnect().await.is_err());
    assert!(app.val.status().linked);
    worker.fail_with(None);
    assert!(!app.val.disconnect().await.unwrap().linked);
    assert_eq!(worker.held(&puuid), None);
    assert_eq!(std::fs::read_to_string(mock.dir.join("data/val-web.json")).unwrap(), "null");
    assert!(!app.host.is_enabled());
}

#[tokio::test(flavor = "multi_thread")]
async fn riot_trouble_keeps_the_account_and_its_cookies() {
    let mock = Mock::start("trouble");
    let app = open(&mock, "http://127.0.0.1:9", false);
    let (redirect, cookies) = app.riot_page(&mock).await;
    let me = app.accounts.add(&redirect, &cookies).await.unwrap();
    let fault = async |q: &str| {
        let r = app.http.send(Request::get(format!("{}/__mock/fault?{q}", mock.base))).await.unwrap();
        assert_ne!(r.json(), Value::Null);
    };
    for (q, want) in [
        ("match=GET%20/__auth/authorize&status=503", AccountStatus::Offline),
        ("match=GET%20/__auth/authorize&status=403", AccountStatus::Error),
        ("match=GET%20/__auth/authorize&kind=reset", AccountStatus::Offline),
        ("match=/__auth/entitlements&status=500", AccountStatus::Error),
        ("match=/__auth/userinfo&kind=reset", AccountStatus::Offline),
    ] {
        fault(q).await;
        assert!(!app.accounts.retry(&me.id).await, "{q}");
        let a = app.accounts.list().remove(0);
        assert_eq!((a.status, a.suggest_sign_in), (want, false), "{q}");
        assert!(app.accounts.sso_cookies(&me.id).iter().any(|c| c.name == "ssid"), "{q}");
        assert!(app.accounts.retry(&me.id).await, "back after {q}");
    }
    // An expired token in the middle of the day: replaced once, and the store still answers.
    app.store().await;
    fault("match=/pd/store/v3/storefront&status=401").await;
    assert_eq!(app.store().await.daily.len(), 4);
}
