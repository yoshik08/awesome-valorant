//! `core/services/valWebSync.ts`: the yoshik.xyz/val hand-off.
//!
//! Turned on from the consent screen, it registers an upload secret with the Worker, then uploads fresh Riot sign-in
//! cookies (on open, on every silent re-login, at least daily, tray included) and the store on screen. Transient
//! failures retry quietly with backoff. `val-web.json` holds the upload secret, a credential for this account's own
//! copy: it is never logged, shown or put in a status. The Add device PIN lives in memory only.

use crate::accounts::SignIn;
use crate::files::{self, Saved};
use crate::http::{Http, NoAnswer, Request, Response};
use crate::time::{Time, local_date_time, random_bytes};
use base64::Engine;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;
use sv_shared::types::{AccountStatus, ShopStatus, ShopView};
use sv_shared::val_web::{ValCookie, ValSnapshot, is_valid_pin, normalize_riot_id, to_snapshot};
use tokio::task::JoinHandle;

pub const REAL_BASE: &str = "https://sexyval-val.weirdaxf.workers.dev";
pub const REAL_PAGE: &str = "https://yoshik.xyz/val";

const MIN: Duration = Duration::from_secs(60);
/// How often the open Add device window is checked for "phone added".
const DEVICE_POLL: Duration = Duration::from_millis(2500);
/// Repeated account-switch events don't upload more often than this.
const KEY_MIN_INTERVAL_MS: i64 = 5 * 60_000;
/// The first upload after the app opens, once the start-up re-login has had its chance.
pub const OPEN_DELAY: Duration = Duration::from_secs(45);
/// While running (tray included): check hourly, upload when the last good one is this old.
pub const DAILY_CHECK: Duration = Duration::from_secs(3600);
pub const DAILY_EVERY_MS: i64 = 20 * 3_600_000;
/// After a transient failure: 1, 5, 15 min, 1 h, then every 3 h until an upload works.
pub const KEY_RETRY: [Duration; 5] = [MIN, Duration::from_secs(300), Duration::from_secs(900), Duration::from_secs(3600), Duration::from_secs(3 * 3600)];
/// Transient trouble stays quiet; only after this long without a good upload does Settings say so.
pub const QUIET_FOR_MS: i64 = 24 * 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushReason {
    Open,
    Reauth,
    Daily,
    Account,
    Manual,
    Connect,
    Retry,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyFailure {
    /// No answer, a 5xx, 429, 408, or a 404 (the Worker mid-deploy): retried quietly.
    Transient,
    /// Only the user can fix it.
    Fatal(String),
}

pub fn key_failure(res: Option<&Response>) -> KeyFailure {
    let Some(res) = res else {
        return KeyFailure::Transient;
    };
    match res.status {
        500.. | 429 | 408 | 404 => KeyFailure::Transient,
        401 => KeyFailure::Fatal("The web store no longer knows this PC’s link. Turn the web store off and on again.".into()),
        _ if res.json()["error"] == "no session cookie" => KeyFailure::Fatal("Your saved Riot sign-in has no session right now. Settings → Accounts → Sign in again, then Sync now.".into()),
        _ => KeyFailure::Fatal(http_message("Key upload failed", res)),
    }
}

fn http_message(prefix: &str, res: &Response) -> String {
    let detail = res.json()["error"].as_str().map(|e| format!(": {e}")).unwrap_or_default();
    format!("{prefix} (HTTP {}{detail})", res.status)
}

/// `val-web.json`. No `Debug`: it holds the upload secret.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LocalState {
    linked: bool,
    puuid: String,
    region: String,
    label: String,
    upload_secret: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_key_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_snapshot_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    key_valid_until: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
    /// First failed upload since the last good one.
    #[serde(skip_serializing_if = "Option::is_none")]
    failing_since: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    server_refresh: Option<ServerRefresh>,
    #[serde(skip_serializing_if = "Option::is_none")]
    phones_cleared_at: Option<i64>,
}

/// The Worker's own last refresh of this account, as it reported it on the last upload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerRefresh {
    pub at: i64,
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The open Add device window. The PIN is shown on screen and never written or logged.
#[derive(Clone, PartialEq)]
pub struct ValDevice {
    pub riot_id: String,
    pub pin: String,
    pub expires_at: i64,
    /// When a phone got in; the window closes then.
    pub claimed_at: Option<i64>,
    /// Why it closed without a phone.
    pub ended: Option<String>,
}

/// What Settings shows. Never the upload secret or a cookie.
#[derive(Clone, PartialEq)]
pub struct ValWebStatus {
    pub enabled: bool,
    pub linked: bool,
    pub label: Option<String>,
    pub puuid: Option<String>,
    pub device: Option<ValDevice>,
    pub last_key_at: Option<i64>,
    pub last_snapshot_at: Option<i64>,
    pub key_valid_until: Option<String>,
    pub last_error: Option<String>,
    pub server_refresh: Option<ServerRefresh>,
    pub phones_cleared_at: Option<i64>,
    pub url: String,
}

/// What the service needs from the rest of the app.
pub trait ValWebHost: Send + Sync {
    /// The saved setting, so it survives restarts.
    fn is_enabled(&self) -> bool;
    fn set_enabled(&self, on: bool);
    fn active_sign_in(&self) -> Option<SignIn>;
    fn sign_in_by_puuid(&self, puuid: &str) -> Option<SignIn>;
    fn sso_cookies(&self, id: &str) -> Vec<ValCookie>;
    /// The store on screen, whoever's it is.
    fn current_shop(&self) -> Option<ShopView>;
    fn changed(&self);
    /// Swaps Riot's placeholder art for the skin's next real picture before anything is uploaded.
    fn verify_art(&self, view: ShopView) -> BoxFuture<'_, ShopView>;
}

/// Shown to the user as it is.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ValError(pub String);

fn fail<T>(message: impl Into<String>) -> Result<T, ValError> {
    Err(ValError(message.into()))
}

#[derive(Default)]
struct Timers {
    background: Vec<JoinHandle<()>>,
    retry: Option<JoinHandle<()>>,
    retries: usize,
    device_poll: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct State {
    link: Option<LocalState>,
    device: Option<ValDevice>,
    pushing: bool,
    /// A push asked for while one was running: newer cookies must not be dropped.
    again: Option<PushReason>,
    uploaded_this_run: bool,
    timers: Timers,
}

pub struct ValWebOptions {
    /// `val-web.json`
    pub file: PathBuf,
    /// The Worker. A fake one in tests and mock mode.
    pub base: String,
    pub page: String,
    pub http: Arc<dyn Http>,
    pub time: Arc<dyn Time>,
    pub host: Arc<dyn ValWebHost>,
}

pub struct ValWebSync {
    me: Weak<Self>,
    o: ValWebOptions,
    state: Mutex<State>,
}

impl ValWebSync {
    pub fn load(o: ValWebOptions) -> Arc<Self> {
        let link = match files::read_json::<Option<LocalState>>(&o.file) {
            Saved::Ok(l) => l,
            Saved::Missing => None,
            Saved::Unreadable(e) => {
                log::warn!("val-web.json unreadable: {e}");
                None
            }
        };
        // Setting on but no link (reinstall, cleared data): treat as off, don't claim to be linked.
        if o.host.is_enabled() && !link.as_ref().is_some_and(|l| l.linked) {
            o.host.set_enabled(false);
        }
        Arc::new_cyclic(|me| Self { me: me.clone(), o, state: Mutex::new(State { link, ..Default::default() }) })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn linked(&self) -> Option<LocalState> {
        self.state().link.clone().filter(|l| l.linked)
    }

    fn save(&self) {
        let s = self.state();
        if let Some(l) = &s.link
            && let Err(e) = files::write_json(&self.o.file, l)
        {
            log::warn!("saving the web store link failed: {e}");
        }
    }

    /// Changes the link if it is still the one for `puuid`.
    fn edit(&self, puuid: &str, f: impl FnOnce(&mut LocalState)) {
        if let Some(l) = self.state().link.as_mut().filter(|l| l.puuid == puuid) {
            f(l);
        }
    }

    /// Runs `job` on its own: uploads never hold up whoever asked.
    fn spawn<F>(&self, job: impl FnOnce(Arc<Self>) -> F) -> Option<JoinHandle<()>>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.me.upgrade().map(|me| tokio::spawn(job(me)))
    }

    fn push_soon(&self, reason: PushReason) {
        self.spawn(move |me| async move {
            me.push_key(reason).await;
        });
    }

    /// One upload shortly after the app opens, then an hourly check for the daily one.
    pub fn start(&self) {
        let weak = self.me.clone();
        let open = tokio::spawn({
            let weak = weak.clone();
            async move {
                tokio::time::sleep(OPEN_DELAY).await;
                if let Some(me) = weak.upgrade() {
                    me.push_soon(PushReason::Open);
                }
            }
        });
        let daily = tokio::spawn(async move {
            loop {
                tokio::time::sleep(DAILY_CHECK).await;
                let Some(me) = weak.upgrade() else { return };
                me.push_soon(PushReason::Daily);
            }
        });
        let old = std::mem::replace(&mut self.state().timers.background, vec![open, daily]);
        old.iter().for_each(JoinHandle::abort);
    }

    pub fn stop(&self) {
        let mut s = self.state();
        s.timers.background.drain(..).for_each(|t| t.abort());
        Self::clear_retry(&mut s);
        Self::stop_device_poll(&mut s);
    }

    fn clear_retry(s: &mut State) {
        if let Some(t) = s.timers.retry.take() {
            t.abort();
        }
        s.timers.retries = 0;
    }

    fn stop_device_poll(s: &mut State) {
        if let Some(t) = s.timers.device_poll.take() {
            t.abort();
        }
    }

    fn schedule_retry(&self) -> Duration {
        let weak = self.me.clone();
        let mut s = self.state();
        let wait = KEY_RETRY[s.timers.retries.min(KEY_RETRY.len() - 1)];
        s.timers.retries += 1;
        let timer = tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            if let Some(me) = weak.upgrade() {
                me.push_soon(PushReason::Retry);
            }
        });
        if let Some(old) = s.timers.retry.replace(timer) {
            old.abort();
        }
        wait
    }

    pub fn status(&self) -> ValWebStatus {
        let enabled = self.o.host.is_enabled();
        let s = self.state();
        let l = s.link.as_ref();
        ValWebStatus {
            enabled,
            linked: l.is_some_and(|l| l.linked),
            label: l.map(|l| l.label.clone()),
            puuid: l.map(|l| l.puuid.clone()),
            device: s.device.clone(),
            last_key_at: l.and_then(|l| l.last_key_at),
            last_snapshot_at: l.and_then(|l| l.last_snapshot_at),
            key_valid_until: l.and_then(|l| l.key_valid_until.clone()),
            last_error: l.and_then(|l| l.last_error.clone()),
            server_refresh: l.and_then(|l| l.server_refresh.clone()),
            phones_cleared_at: l.and_then(|l| l.phones_cleared_at),
            url: self.o.page.clone(),
        }
    }

    /// Straight to the Worker over HTTPS: never through the store proxy, never logged.
    async fn post(&self, path: &str, body: Value, secret: &str) -> Result<Response, NoAnswer> {
        self.o.http.send(Request::post(format!("{}{path}", self.o.base), body).bearer(secret)).await
    }

    /// Links the active signed-in account and uploads its first key and store. `consented` comes only from the consent
    /// screen.
    pub async fn connect(&self, consented: bool) -> Result<ValWebStatus, ValError> {
        if !consented {
            return fail("Consent is required to turn on /val sync.");
        }
        let Some(acct) = self.o.host.active_sign_in() else {
            return fail("Sign in with Riot first (Settings > Accounts). /val needs a saved Riot sign-in, not the Riot Client token.");
        };
        let previous = self.state().link.clone();
        // Another account: delete the old one's key first, or it would stay on the Worker with no secret left to revoke it.
        if let Some(old) = previous.as_ref().filter(|p| p.linked && p.puuid != acct.puuid) {
            self.revoke_remote(old).await?;
        }
        let same = previous.filter(|p| p.puuid == acct.puuid);
        let secret = match &same {
            Some(p) if !p.upload_secret.is_empty() => p.upload_secret.clone(),
            _ => base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes::<32>()),
        };
        let body = json!({ "puuid": acct.puuid, "region": acct.region, "label": acct.label, "uploadSecret": secret });
        // The bearer lets an account we already own be linked again.
        match self.post("/api/link", body, &secret).await {
            Ok(r) if r.status == 200 => {}
            Ok(r) => return fail(http_message("Couldn’t reach the /val service", &r)),
            Err(_) => {
                return fail("Couldn’t reach the /val service. Check your connection and try again.");
            }
        }
        self.state().link = Some(LocalState {
            linked: true,
            puuid: acct.puuid,
            region: acct.region,
            label: acct.label,
            upload_secret: secret,
            last_key_at: same.as_ref().and_then(|p| p.last_key_at),
            last_snapshot_at: same.as_ref().and_then(|p| p.last_snapshot_at),
            ..Default::default()
        });
        self.o.host.set_enabled(true);
        self.save();
        self.o.host.changed();
        // The first hand-off right away, so the page works the moment a phone gets in.
        self.push_soon(PushReason::Connect);
        self.push_current_shop();
        Ok(self.status())
    }

    /// "Add device": a 10-minute window in which one phone gets in with this account's Riot ID and the PIN the user picked.
    pub async fn add_device(&self, pin: &str) -> Result<ValWebStatus, ValError> {
        let Some(l) = self.linked() else {
            return fail("Turn on the web store first.");
        };
        if !is_valid_pin(pin) {
            return fail("The PIN must be 4 digits.");
        }
        let riot_id = self.o.host.sign_in_by_puuid(&l.puuid).map_or_else(|| l.label.clone(), |a| a.label);
        if normalize_riot_id(&riot_id).is_none() || riot_id.contains('?') {
            return fail("Awesome Valorant doesn’t know this account’s Riot ID yet. Settings → Accounts → Sign in again, then try Add device.");
        }
        let res = match self.post("/api/device", json!({ "puuid": l.puuid, "riotId": riot_id, "pin": pin }), &l.upload_secret).await {
            Ok(r) if r.status == 200 => r,
            Ok(r) => return fail(http_message("Couldn’t start Add device", &r)),
            Err(_) => {
                return fail("Couldn’t reach the web store. Check your connection and try again.");
            }
        };
        let expires_at = res.json()["expiresAt"].as_i64().unwrap_or_else(|| self.o.time.wall_ms() + 10 * 60_000);
        self.state().device = Some(ValDevice { riot_id: riot_id.clone(), pin: pin.into(), expires_at, claimed_at: None, ended: None });
        if l.label != riot_id {
            self.edit(&l.puuid, |l| l.label = riot_id);
            self.save();
        }
        self.start_device_poll();
        self.o.host.changed();
        Ok(self.status())
    }

    /// Every phone and widget stops working at once; the link to this PC stays.
    pub async fn clear_devices(&self) -> Result<ValWebStatus, ValError> {
        let Some(l) = self.linked() else {
            return fail("Turn on the web store first.");
        };
        match self.post("/api/devices/clear", json!({ "puuid": l.puuid }), &l.upload_secret).await {
            Ok(r) if r.status == 200 => {}
            Ok(r) => return fail(http_message("The web store didn’t sign the phones out", &r)),
            Err(_) => {
                return fail("Couldn’t reach the web store, so no phone was signed out. Check your connection and try again.");
            }
        }
        let now = self.o.time.wall_ms();
        {
            let mut s = self.state();
            Self::stop_device_poll(&mut s);
            s.device = None;
        }
        self.edit(&l.puuid, |l| l.phones_cleared_at = Some(now));
        self.save();
        self.o.host.changed();
        log::info!("val: all phones signed out");
        Ok(self.status())
    }

    /// Close the Add device window (Cancel or Done). Best effort on the Worker; always cleared here.
    pub async fn cancel_device(&self) -> ValWebStatus {
        let device = {
            let mut s = self.state();
            Self::stop_device_poll(&mut s);
            s.device.take()
        };
        if let (Some(l), Some(d)) = (self.linked(), device.filter(|d| d.claimed_at.is_none() && d.ended.is_none()))
            && let Err(e) = self.post("/api/device/cancel", json!({ "puuid": l.puuid, "riotId": d.riot_id }), &l.upload_secret).await
        {
            log::warn!("val: device cancel failed: {e}");
        }
        self.o.host.changed();
        self.status()
    }

    fn start_device_poll(&self) {
        let weak = self.me.clone();
        let mut s = self.state();
        Self::stop_device_poll(&mut s);
        s.timers.device_poll = Some(tokio::spawn(async move {
            loop {
                tokio::time::sleep(DEVICE_POLL).await;
                let Some(me) = weak.upgrade() else { return };
                if me.check_device().await {
                    return;
                }
            }
        }));
    }

    /// One poll of the Add device window. True when there is nothing left to poll for.
    async fn check_device(&self) -> bool {
        let (Some(l), Some(open)) = (self.linked(), self.state().device.clone().filter(|d| d.claimed_at.is_none() && d.ended.is_none())) else {
            return true;
        };
        // The window may have been replaced or closed while we asked.
        let settle = |f: &dyn Fn(&mut ValDevice)| {
            if let Some(d) = self.state().device.as_mut().filter(|d| d.pin == open.pin && d.expires_at == open.expires_at) {
                f(d);
            }
            self.o.host.changed();
            true
        };
        if self.o.time.wall_ms() > open.expires_at {
            return settle(&|d| d.ended = Some("The 10 minutes ran out before a phone got in.".into()));
        }
        let q = url::form_urlencoded::Serializer::new(String::new()).append_pair("puuid", &l.puuid).append_pair("riotId", &open.riot_id).finish();
        let ask = Request::get(format!("{}/api/device?{q}", self.o.base)).bearer(&l.upload_secret).timeout(Duration::from_secs(8));
        let Ok(res) = self.o.http.send(ask).await else {
            return false;
        };
        if res.status != 200 {
            return false;
        }
        let w = res.json();
        if let Some(at) = w["claimedAt"].as_i64().filter(|t| *t > 0) {
            log::info!("val: a phone was added");
            return settle(&|d| d.claimed_at = Some(at));
        }
        if w["pending"] != true {
            return settle(&|d| d.ended = Some("It was cancelled after 5 wrong PINs.".into()));
        }
        false
    }

    /// The Worker deletes the key and store, then the link is forgotten. Out of reach: nothing local is forgotten, since
    /// the upload secret is the only way to revoke the server's copy.
    pub async fn disconnect(&self) -> Result<ValWebStatus, ValError> {
        if let Some(l) = self.linked()
            && let Err(e) = self.revoke_remote(&l).await
        {
            self.edit(&l.puuid, |l| l.last_error = Some(e.0.clone()));
            self.save();
            self.o.host.changed();
            return Err(e);
        }
        {
            let mut s = self.state();
            Self::stop_device_poll(&mut s);
            Self::clear_retry(&mut s);
            s.link = None;
            s.device = None;
        }
        self.o.host.set_enabled(false);
        if let Err(e) = files::write_json(&self.o.file, &Value::Null) {
            log::warn!("clearing the web store link failed: {e}");
        }
        self.o.host.changed();
        Ok(self.status())
    }

    /// 200: deleted. 401: the Worker holds nothing under this secret.
    async fn revoke_remote(&self, l: &LocalState) -> Result<(), ValError> {
        match self.post("/api/revoke", json!({ "puuid": l.puuid }), &l.upload_secret).await {
            Ok(r) if matches!(r.status, 200 | 401) => Ok(()),
            Ok(r) => fail(http_message("The /val service didn’t confirm the delete", &r) + ". Nothing was removed; try again."),
            Err(e) => {
                log::warn!("val: revoke request failed: {e}");
                fail("Couldn’t reach the /val service, so your key wasn’t deleted from it yet. Check your connection and try again.")
            }
        }
    }

    fn is_mine(&self, puuid: &str) -> bool {
        self.o.host.is_enabled() && self.linked().is_some_and(|l| l.puuid == puuid)
    }

    /// The active account changed.
    pub fn on_account_active(&self, puuid: &str) {
        if self.is_mine(puuid) {
            self.push_soon(PushReason::Account);
        }
    }

    /// A silent re-login (or a sign-in) worked: its cookies were just refreshed, send them.
    pub fn on_reauth(&self, puuid: &str) {
        if self.is_mine(puuid) {
            self.push_soon(PushReason::Reauth);
        }
    }

    /// A store was refreshed: upload it if it belongs to the linked account.
    pub fn on_shop(&self, view: ShopView, puuid: &str) {
        if view.status == ShopStatus::Done && self.is_mine(puuid) {
            self.spawn(|me| async move { me.push_snapshot(view).await });
        }
    }

    /// "Sync now".
    pub async fn push_now(&self) -> ValWebStatus {
        self.push_key(PushReason::Manual).await;
        self.push_current_shop();
        self.status()
    }

    fn push_current_shop(&self) {
        if let Some(v) = self.o.host.current_shop()
            && let Some(p) = v.puuid.clone()
        {
            self.on_shop(v, &p);
        }
    }

    /// Uploads the linked account's sign-in cookies, and again right after if something newer arrived meanwhile.
    async fn push_key(&self, reason: PushReason) {
        let mut next = Some(reason);
        while let Some(reason) = next {
            if !self.push_key_once(reason).await {
                return;
            }
            next = {
                let mut s = self.state();
                s.pushing = false;
                s.again.take()
            };
            self.save();
            self.o.host.changed();
        }
    }

    /// False when nothing was tried.
    async fn push_key_once(&self, reason: PushReason) -> bool {
        let Some(l) = self.linked().filter(|_| self.o.host.is_enabled()) else {
            return false;
        };
        let now = self.o.time.wall_ms();
        let recent = |ms: i64| l.last_key_at.is_some_and(|t| crate::time::age(now, t) < ms);
        {
            let mut s = self.state();
            if s.pushing {
                s.again = Some(reason);
                return false;
            }
            let skip = match reason {
                PushReason::Account => recent(KEY_MIN_INTERVAL_MS),
                PushReason::Daily => recent(DAILY_EVERY_MS),
                PushReason::Open => s.uploaded_this_run,
                _ => false,
            };
            if skip {
                return false;
            }
            s.pushing = true;
        }
        let problem = |text: &str| self.edit(&l.puuid, |l| l.last_error = Some(text.into()));
        let acct = match self.o.host.sign_in_by_puuid(&l.puuid) {
            None => {
                problem("The linked account is no longer signed in.");
                return true;
            }
            Some(a) if a.status == AccountStatus::Expired => {
                // Riot turned this sign-in down three times, hours apart: those cookies can't help the server's copy.
                problem("Awesome Valorant’s Riot sign-in for this account needs a new login (Settings → Accounts → Sign in again). Until then the web store uses its own copy.");
                return true;
            }
            Some(a) => a,
        };
        let cookies = self.o.host.sso_cookies(&acct.id);
        if !cookies.iter().any(|c| c.name.eq_ignore_ascii_case("ssid")) {
            problem("Your saved Riot sign-in has no session right now. Settings → Accounts → Sign in again (it stays signed in from now on), then Sync now.");
            return true;
        }
        let body = json!({ "puuid": l.puuid, "region": acct.region, "label": acct.label, "cookies": cookies });
        let res = self.post("/api/key", body, &l.upload_secret).await.ok();
        let now = self.o.time.wall_ms();
        if let Some(r) = res.as_ref().filter(|r| r.status == 200) {
            let j = r.json();
            self.edit(&l.puuid, |l| {
                l.last_key_at = Some(now);
                l.last_error = None;
                l.failing_since = None;
                if let Some(until) = j["keyValidUntil"].as_str() {
                    l.key_valid_until = Some(until.into());
                }
                if let Ok(server) = serde_json::from_value(j["server"].clone()) {
                    l.server_refresh = Some(server);
                }
            });
            let mut s = self.state();
            s.uploaded_this_run = true;
            Self::clear_retry(&mut s);
            log::info!("val: session key uploaded ({reason:?}{})", if j["kept"] == "server" { "; the server’s copy was fresher and was kept" } else { "" });
            return true;
        }
        match key_failure(res.as_ref()) {
            KeyFailure::Fatal(message) => {
                problem(&message);
                Self::clear_retry(&mut self.state());
                log::warn!("val: key upload refused (HTTP {})", res.map_or(0, |r| r.status));
            }
            KeyFailure::Transient => {
                self.edit(&l.puuid, |l| {
                    let since = *l.failing_since.get_or_insert(now);
                    if reason == PushReason::Manual {
                        l.last_error = Some("Couldn’t reach the web store just now. Awesome Valorant keeps trying by itself.".into());
                    } else if now - since >= QUIET_FOR_MS {
                        l.last_error = Some(format!("Couldn’t reach the web store since {}. Still trying by itself.", local_date_time(since)));
                    }
                });
                let wait = self.schedule_retry();
                log::warn!("val: key upload failed ({}), retry in {} min", res.map_or("no answer".into(), |r| format!("HTTP {}", r.status)), wait.as_secs() / 60);
            }
        }
        true
    }

    async fn push_snapshot(&self, view: ShopView) {
        let Some(l) = self.linked() else { return };
        let view = self.o.host.verify_art(view).await;
        let Some(snapshot): Option<ValSnapshot> = to_snapshot(&view, &l.puuid, self.o.time.wall_ms()) else {
            return;
        };
        match self.post("/api/snapshot", json!({ "puuid": l.puuid, "snapshot": snapshot }), &l.upload_secret).await {
            Ok(r) if r.status == 200 => {
                let now = self.o.time.wall_ms();
                self.edit(&l.puuid, |l| l.last_snapshot_at = Some(now));
                self.save();
                self.o.host.changed();
            }
            Ok(r) => log::warn!("val: snapshot upload HTTP {}", r.status),
            Err(e) => log::warn!("val: snapshot upload failed: {e}"),
        }
    }
}

/// `tests/valWebSync.test.ts` and `tests/valWebUpload.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use crate::jar::RIOT_AUTH_HOST;
    use crate::testing::TempDir;
    use crate::time::test::TestTime;
    use futures::FutureExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use sv_shared::types::{ShopItem, Wallet};

    #[derive(Clone)]
    struct Call {
        path: String,
        query: String,
        body: Value,
        auth: String,
    }

    type Answer = Box<dyn FnMut(&Call) -> Option<Result<(u16, Value), ()>> + Send>;

    /// The Worker: records every call and answers what the test says. `None` never answers.
    struct Worker {
        calls: Mutex<Vec<Call>>,
        answer: Mutex<Answer>,
    }

    impl Http for Worker {
        fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            let u = url::Url::parse(&r.url).unwrap();
            let call = Call {
                path: u.path().into(),
                query: u.query().unwrap_or_default().into(),
                body: r.body.unwrap_or_default(),
                auth: r.headers.iter().find(|(k, _)| k == "Authorization").map(|(_, v)| v.clone()).unwrap_or_default(),
            };
            let a = (self.answer.lock().unwrap())(&call);
            self.calls.lock().unwrap().push(call);
            match a {
                None => futures::future::pending().boxed(),
                Some(Err(())) => futures::future::ready(Err(NoAnswer::Connect)).boxed(),
                Some(Ok((status, v))) => futures::future::ready(Ok(Response { status, headers: vec![], body: v.to_string().into_bytes() })).boxed(),
            }
        }
    }

    struct Host {
        enabled: AtomicBool,
        active: Mutex<SignIn>,
        status: Mutex<AccountStatus>,
    }

    fn sign_in(id: &str, puuid: &str, label: &str) -> SignIn {
        SignIn { id: id.into(), puuid: puuid.into(), region: "ap".into(), label: label.into(), status: AccountStatus::Ok }
    }
    fn a() -> SignIn {
        sign_in("a1", "puuid-a", "A#1")
    }
    fn b() -> SignIn {
        sign_in("b1", "puuid-b", "B#2")
    }
    fn shop_for(puuid: &str) -> ShopView {
        ShopView {
            status: ShopStatus::Done,
            puuid: Some(puuid.into()),
            daily: vec![ShopItem { offer_id: "o1".into(), name: "Reaver Vandal".into(), cost: 1775, ..Default::default() }],
            daily_ends_at: Some(1_795_960_000_000),
            wallet: Some(Wallet { vp: 1, rad: 2, kc: 3 }),
            fetched_at: Some(1),
            ..Default::default()
        }
    }

    impl ValWebHost for Host {
        fn is_enabled(&self) -> bool {
            self.enabled.load(Ordering::SeqCst)
        }
        fn set_enabled(&self, on: bool) {
            self.enabled.store(on, Ordering::SeqCst);
        }
        fn active_sign_in(&self) -> Option<SignIn> {
            Some(self.active.lock().unwrap().clone())
        }
        fn sign_in_by_puuid(&self, puuid: &str) -> Option<SignIn> {
            [a(), b()].into_iter().find(|s| s.puuid == puuid).map(|s| SignIn { status: *self.status.lock().unwrap(), ..s })
        }
        fn sso_cookies(&self, _: &str) -> Vec<ValCookie> {
            vec![ValCookie { name: "ssid".into(), value: "secret-cookie".into(), domain: RIOT_AUTH_HOST.into(), path: "/".into(), secure: true, http_only: true, expiration_date: None }]
        }
        fn current_shop(&self) -> Option<ShopView> {
            Some(shop_for(&self.active.lock().unwrap().puuid))
        }
        fn changed(&self) {}
        fn verify_art(&self, view: ShopView) -> BoxFuture<'_, ShopView> {
            futures::future::ready(view).boxed()
        }
    }

    struct Rig {
        svc: Arc<ValWebSync>,
        worker: Arc<Worker>,
        host: Arc<Host>,
        time: Arc<TestTime>,
        file: PathBuf,
        _dir: TempDir,
    }

    fn key_ok() -> Value {
        json!({ "ok": true, "kept": "desktop", "keyValidUntil": "2026-12-30", "server": { "at": 1, "outcome": "ok" } })
    }

    fn rig(link: Option<Value>) -> Rig {
        let dir = TempDir::new("val");
        let file = dir.path().join("val-web.json");
        if let Some(l) = &link {
            files::write_json(&file, l).unwrap();
        }
        let worker = Arc::new(Worker { calls: Mutex::default(), answer: Mutex::new(Box::new(|_| Some(Ok((200, key_ok()))))) });
        let host = Arc::new(Host { enabled: AtomicBool::new(link.is_some()), active: Mutex::new(a()), status: Mutex::new(AccountStatus::Ok) });
        let time = TestTime::new("run1");
        let svc = ValWebSync::load(ValWebOptions { file: file.clone(), base: "https://worker.test".into(), page: REAL_PAGE.into(), http: worker.clone(), time: time.clone(), host: host.clone() });
        Rig { svc, worker, host, time, file, _dir: dir }
    }

    /// Already linked, like a later start of the app.
    fn linked(last_key_h_ago: Option<f64>) -> Rig {
        let at = last_key_h_ago.map(|h| crate::time::test::T0 - (h * 3_600_000.0) as i64);
        rig(Some(json!({ "linked": true, "puuid": "puuid-a", "region": "ap", "label": "A#1", "uploadSecret": "sec", "lastKeyAt": at })))
    }

    impl Rig {
        fn answers(&self, f: impl FnMut(&Call) -> Option<Result<(u16, Value), ()>> + Send + 'static) {
            *self.worker.answer.lock().unwrap() = Box::new(f);
        }
        fn always(&self, status: u16, v: Value) {
            self.answers(move |_| Some(Ok((status, v.clone()))));
        }
        fn offline(&self) {
            self.answers(|_| Some(Err(())));
        }
        fn calls(&self) -> Vec<Call> {
            self.worker.calls.lock().unwrap().clone()
        }
        fn forget_calls(&self) {
            self.worker.calls.lock().unwrap().clear();
        }
        fn paths(&self) -> Vec<String> {
            self.calls().into_iter().map(|c| c.path).collect()
        }
        fn keys(&self) -> usize {
            self.paths().iter().filter(|p| *p == "/api/key").count()
        }
        async fn connected() -> Self {
            let r = rig(None);
            r.svc.connect(true).await.unwrap();
            settle().await;
            r
        }
        async fn error(&self, f: impl AsyncFnOnce(&ValWebSync) -> Result<ValWebStatus, ValError>) -> String {
            f(&self.svc).await.err().map(|e| e.0).unwrap_or_default()
        }
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // ---- connect, disconnect ----

    #[tokio::test(start_paused = true)]
    async fn connect_needs_consent_and_sends_link_key_and_store() {
        let r = rig(None);
        assert!(r.error(async |s| s.connect(false).await).await.contains("Consent"));
        assert!(r.calls().is_empty());
        let st = r.svc.connect(true).await.unwrap();
        settle().await;
        assert!(st.linked && st.device.is_none() && r.host.is_enabled());
        assert_eq!(st.url, "https://yoshik.xyz/val");
        for p in ["/api/link", "/api/key", "/api/snapshot"] {
            assert!(r.paths().contains(&p.to_owned()), "{p}");
        }
        assert_eq!(r.calls()[0].body["code"], Value::Null);
        // The secret is on disk for this link and in no status field.
        let secret = files::read_json::<Value>(&r.file).ok().unwrap()["uploadSecret"].as_str().unwrap().to_owned();
        assert_eq!(secret.len(), 43);
        assert_eq!(r.calls()[0].auth, format!("Bearer {secret}"));
    }

    #[tokio::test(start_paused = true)]
    async fn disconnect_keeps_the_link_until_the_worker_confirms() {
        let r = Rig::connected().await;
        r.offline();
        assert!(r.error(async |s| s.disconnect().await).await.contains("wasn’t deleted"));
        let st = r.svc.status();
        assert!(st.linked && st.last_error.unwrap().contains("wasn’t deleted") && r.host.is_enabled());
        assert!(files::read_json::<Value>(&r.file).ok().unwrap()["uploadSecret"].is_string());
        r.always(500, json!({ "error": "boom" }));
        assert!(r.error(async |s| s.disconnect().await).await.contains("HTTP 500: boom"));
        assert!(r.svc.status().linked);
        // Nothing of ours left on the Worker counts as deleted.
        r.always(401, json!({ "error": "unauthorized" }));
        assert!(!r.svc.disconnect().await.unwrap().linked);
        assert!(!r.host.is_enabled());
        assert_eq!(files::read_json::<Value>(&r.file).ok(), Some(Value::Null));
    }

    #[tokio::test(start_paused = true)]
    async fn linking_another_account_revokes_the_first_with_its_own_secret() {
        let r = Rig::connected().await;
        let secret_a = r.calls()[0].auth.clone();
        r.forget_calls();
        *r.host.active.lock().unwrap() = b();
        r.answers(|c| Some(if c.path == "/api/revoke" { Err(()) } else { Ok((200, key_ok())) }));
        assert!(r.svc.connect(true).await.is_err());
        assert_eq!(r.svc.status().puuid.as_deref(), Some("puuid-a"));
        r.always(200, key_ok());
        r.forget_calls();
        r.svc.connect(true).await.unwrap();
        let c = r.calls();
        assert_eq!((c[0].path.as_str(), &c[0].body, &c[0].auth), ("/api/revoke", &json!({ "puuid": "puuid-a" }), &secret_a));
        assert_eq!(c[1].body["puuid"], "puuid-b");
        assert_ne!(c[1].auth, secret_a);
    }

    #[tokio::test(start_paused = true)]
    async fn ignores_stores_and_events_of_other_accounts() {
        let r = Rig::connected().await;
        r.forget_calls();
        r.svc.on_shop(shop_for("puuid-b"), "puuid-b");
        r.svc.on_account_active("puuid-b");
        r.svc.on_reauth("puuid-b");
        settle().await;
        assert!(r.calls().is_empty());
    }

    // ---- phones ----

    #[tokio::test(start_paused = true)]
    async fn add_device_needs_the_web_store_and_a_four_digit_pin() {
        let r = rig(None);
        assert!(r.error(async |s| s.add_device("1111").await).await.contains("Turn on"));
        let r = Rig::connected().await;
        for pin in ["11", "abcd"] {
            assert!(r.error(async |s| s.add_device(pin).await).await.contains("4 digits"));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn add_device_sends_the_linked_riot_id_and_the_pin_never_reaches_disk() {
        let r = Rig::connected().await;
        r.forget_calls();
        let ends = r.time.wall_ms() + 600_000;
        r.always(200, json!({ "ok": true, "expiresAt": ends }));
        let d = r.svc.add_device("1111").await.unwrap().device.unwrap();
        assert_eq!(r.calls()[0].body, json!({ "puuid": "puuid-a", "riotId": "A#1", "pin": "1111" }));
        assert_eq!((d.riot_id.as_str(), d.pin.as_str(), d.expires_at, d.claimed_at, d.ended), ("A#1", "1111", ends, None, None));
        assert!(!std::fs::read_to_string(&r.file).unwrap().contains("1111"));
        r.forget_calls();
        assert!(r.svc.cancel_device().await.device.is_none());
        assert_eq!((r.paths(), r.calls()[0].body.clone()), (vec!["/api/device/cancel".into()], json!({ "puuid": "puuid-a", "riotId": "A#1" })));
    }

    async fn open_window(r: &Rig, poll: Value) {
        let ends = r.time.wall_ms() + 600_000;
        r.answers(move |c| Some(Ok((200, if c.query.is_empty() { json!({ "ok": true, "expiresAt": ends }) } else { poll.clone() }))));
        r.svc.add_device("4242").await.unwrap();
        tokio::time::sleep(Duration::from_millis(2600)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn says_phone_added_once_and_stops_polling() {
        let r = Rig::connected().await;
        open_window(&r, json!({ "pending": true, "claimedAt": null })).await;
        assert_eq!(r.svc.status().device.unwrap().claimed_at, None);
        r.always(200, json!({ "pending": false, "claimedAt": 1234 }));
        tokio::time::sleep(Duration::from_millis(2600)).await;
        assert_eq!(r.svc.status().device.unwrap().claimed_at, Some(1234));
        let polls = || r.calls().iter().filter(|c| !c.query.is_empty()).count();
        assert!(r.calls().iter().any(|c| c.query.contains("riotId=A%231")));
        let n = polls();
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(polls(), n);
    }

    #[tokio::test(start_paused = true)]
    async fn an_add_device_window_ends_by_wrong_pins_or_by_time() {
        let r = Rig::connected().await;
        open_window(&r, json!({ "pending": false, "claimedAt": null })).await;
        assert!(r.svc.status().device.unwrap().ended.unwrap().contains("5 wrong PINs"));
        open_window(&r, json!({ "pending": true, "claimedAt": null })).await;
        tokio::time::sleep(Duration::from_secs(601)).await;
        assert!(r.svc.status().device.unwrap().ended.unwrap().contains("ran out"));
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_when_the_riot_id_is_unknown() {
        let r = rig(None);
        *r.host.active.lock().unwrap() = sign_in("x1", "puuid-x", "?#?");
        r.svc.connect(true).await.unwrap();
        settle().await;
        assert!(r.error(async |s| s.add_device("1111").await).await.contains("Riot ID"));
    }

    #[tokio::test(start_paused = true)]
    async fn sign_out_all_phones_keeps_the_link_and_records_only_a_confirmed_one() {
        let r = rig(None);
        assert!(r.error(async |s| s.clear_devices().await).await.contains("Turn on"));
        let r = Rig::connected().await;
        r.always(401, json!({ "error": "unauthorized" }));
        assert!(r.error(async |s| s.clear_devices().await).await.contains("HTTP 401"));
        r.offline();
        assert!(r.error(async |s| s.clear_devices().await).await.contains("no phone was signed out"));
        assert_eq!(r.svc.status().phones_cleared_at, None);
        r.always(200, json!({ "ok": true, "sessionEpoch": 2 }));
        r.forget_calls();
        let st = r.svc.clear_devices().await.unwrap();
        assert!(st.linked && st.device.is_none() && st.phones_cleared_at.is_some());
        assert_eq!((r.paths(), r.calls()[0].body.clone()), (vec!["/api/devices/clear".into()], json!({ "puuid": "puuid-a" })));
    }

    // ---- when the key is uploaded ----

    #[tokio::test(start_paused = true)]
    async fn uploads_once_shortly_after_opening() {
        let r = linked(Some(0.02));
        r.svc.start();
        tokio::time::sleep(OPEN_DELAY - Duration::from_secs(1)).await;
        assert_eq!(r.keys(), 0);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(r.keys(), 1);
        // Skipped when a re-login already uploaded this run.
        let r = linked(None);
        r.svc.start();
        r.svc.on_reauth("puuid-a");
        tokio::time::sleep(OPEN_DELAY + Duration::from_secs(1)).await;
        assert_eq!(r.keys(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn uploads_on_every_re_login_and_throttles_account_switches() {
        let r = linked(None);
        r.svc.on_reauth("puuid-a");
        tokio::time::sleep(MIN).await;
        r.svc.on_reauth("puuid-a");
        settle().await;
        assert_eq!(r.keys(), 2);
        r.svc.on_account_active("puuid-a");
        settle().await;
        assert_eq!(r.keys(), 2);
        tokio::time::sleep(MIN * 6).await;
        r.svc.on_account_active("puuid-a");
        settle().await;
        assert_eq!(r.keys(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn uploads_at_least_daily_in_the_tray() {
        let r = linked(Some(2.0));
        r.svc.start();
        tokio::time::sleep(OPEN_DELAY + Duration::from_secs(1)).await;
        r.forget_calls();
        tokio::time::sleep(DAILY_CHECK * 19).await;
        assert_eq!(r.keys(), 0);
        tokio::time::sleep(DAILY_CHECK * 2).await;
        assert_eq!(r.keys(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn transient_failures_stay_quiet_and_back_off_until_one_works() {
        let r = linked(None);
        let mut fails = 3;
        r.answers(move |_| {
            fails -= 1;
            Some(if fails >= 0 { Err(()) } else { Ok((200, key_ok())) })
        });
        r.svc.on_reauth("puuid-a");
        settle().await;
        assert_eq!((r.keys(), r.svc.status().last_error), (1, None));
        tokio::time::sleep(KEY_RETRY[0]).await;
        settle().await;
        assert_eq!(r.keys(), 2);
        tokio::time::sleep(KEY_RETRY[1] - Duration::from_secs(1)).await;
        assert_eq!(r.keys(), 2);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(r.keys(), 3);
        tokio::time::sleep(KEY_RETRY[2]).await;
        settle().await;
        assert_eq!(r.keys(), 4);
        assert_eq!((r.svc.status().last_error, r.svc.status().key_valid_until.as_deref()), (None, Some("2026-12-30")));
        tokio::time::sleep(KEY_RETRY[4] * 3).await;
        assert_eq!(r.keys(), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn only_after_a_day_of_failing_does_settings_say_so() {
        let r = linked(None);
        r.always(502, Value::Null);
        r.svc.on_reauth("puuid-a");
        tokio::time::sleep(Duration::from_secs(23 * 3600)).await;
        assert_eq!(r.svc.status().last_error, None);
        tokio::time::sleep(Duration::from_secs(4 * 3600)).await;
        let e = r.svc.status().last_error.unwrap();
        assert!(e.contains("since") && e.contains("Still trying"), "{e}");
    }

    #[tokio::test(start_paused = true)]
    async fn what_only_the_user_can_fix_is_said_and_not_retried() {
        let r = linked(None);
        r.always(401, json!({ "error": "unauthorized" }));
        r.svc.on_reauth("puuid-a");
        settle().await;
        assert!(r.svc.status().last_error.unwrap().contains("off and on again"));
        tokio::time::sleep(KEY_RETRY[0] * 5).await;
        assert_eq!(r.keys(), 1);
        for s in [503, 429, 408, 404] {
            assert_eq!(key_failure(Some(&Response { status: s, ..Default::default() })), KeyFailure::Transient);
        }
        assert_eq!(key_failure(None), KeyFailure::Transient);
    }

    #[tokio::test(start_paused = true)]
    async fn an_expired_sign_in_is_not_uploaded() {
        let r = linked(None);
        *r.host.status.lock().unwrap() = AccountStatus::Expired;
        r.svc.on_reauth("puuid-a");
        settle().await;
        assert_eq!(r.keys(), 0);
        assert!(r.svc.status().last_error.unwrap().contains("Sign in again"));
    }

    #[tokio::test(start_paused = true)]
    async fn the_servers_fresher_copy_is_not_an_error() {
        let r = linked(None);
        r.always(200, json!({ "ok": true, "kept": "server", "keyValidUntil": "2026-12-31", "server": { "at": 123, "outcome": "ok", "detail": "v3 POST" } }));
        r.svc.on_reauth("puuid-a");
        settle().await;
        let st = r.svc.status();
        assert_eq!((st.last_error, st.key_valid_until.as_deref(), st.server_refresh.map(|s| s.at)), (None, Some("2026-12-31"), Some(123)));
    }

    #[tokio::test(start_paused = true)]
    async fn newer_cookies_during_an_upload_are_sent_right_after_and_nobody_waits() {
        /// Answers the first upload only when told to.
        struct Slow(tokio::sync::Notify, Mutex<usize>);
        impl Http for Slow {
            fn send(&self, _: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
                async move {
                    let n = {
                        let mut n = self.1.lock().unwrap();
                        *n += 1;
                        *n
                    };
                    if n == 1 {
                        self.0.notified().await;
                    }
                    Ok(Response { status: 200, body: key_ok().to_string().into_bytes(), ..Default::default() })
                }
                .boxed()
            }
        }
        let r = linked(None);
        let slow = Arc::new(Slow(tokio::sync::Notify::new(), Mutex::new(0)));
        let svc = ValWebSync::load(ValWebOptions { file: r.file.clone(), base: "https://worker.test".into(), page: REAL_PAGE.into(), http: slow.clone(), time: r.time.clone(), host: r.host.clone() });
        svc.on_reauth("puuid-a");
        settle().await;
        svc.on_reauth("puuid-a");
        settle().await;
        assert_eq!(*slow.1.lock().unwrap(), 1);
        slow.0.notify_one();
        settle().await;
        assert_eq!(*slow.1.lock().unwrap(), 2);
    }
}
