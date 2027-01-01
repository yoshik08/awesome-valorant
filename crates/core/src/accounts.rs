//! `main/auth/accounts.ts`: saved Riot sign-ins.
//!
//! The password is typed into Riot's own page and never seen here. Tokens stay in memory; the cookies that sign in
//! again silently stay in the account's encrypted jar. An account is never signed out on its own
//! (`sv_shared::reauth_policy`): only Riot's sign-in form, three times in a row and hours apart, says "Sign in again".

use crate::files::{self, Saved};
use crate::http::{Http, NoAnswer, Request};
use crate::jar::{Jars, RIOT_AUTH_HOST, for_authorize, merge_answer};
use crate::time::{Time, random_hex};
use futures::FutureExt;
use futures::future::{BoxFuture, Shared};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;
use sv_shared::authorize::{AuthorizeVerdict, BROWSER_HEADERS, classify_authorize};
use sv_shared::connection::{AuthRedirect, AuthUrls, normalize_region};
use sv_shared::reauth_policy::{LoginStreak, ReauthOutcome, TokenLife, offline_backoff, on_login_form, outcome_of, read_streak, tokens_fresh};
use sv_shared::types::{AccountInfo, AccountStatus};
use sv_shared::val_web::{ValCookie, cookie_header};
use tokio::task::JoinHandle;

const REAUTH_EVERY: Duration = Duration::from_secs(50 * 60);
/// After start, the active account is checked once this soon (instead of waiting the first 50 minutes).
const STARTUP_CHECK: Duration = Duration::from_secs(15);
const LOGIN_AGAIN: &str = "Riot asked to log in again. Your account and its data are kept.";

/// One account in `accounts.json`. Fields this version doesn't know are kept.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct StoredAccount {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    puuid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<String>,
    added_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_ok_at: Option<i64>,
    /// Riot's sign-in form since the last success. Survives restarts.
    #[serde(skip_serializing_if = "Option::is_none")]
    login_streak: Option<Value>,
    #[serde(flatten)]
    other: serde_json::Map<String, Value>,
}

impl StoredAccount {
    fn label(&self) -> String {
        format!("{}#{}", self.name.as_deref().unwrap_or("?"), self.tag.as_deref().unwrap_or("?"))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AccountsFile {
    accounts: Vec<StoredAccount>,
    active_id: Option<String>,
}

/// Memory only; no `Debug`, no `Serialize`.
#[derive(Clone)]
pub struct Tokens {
    pub access_token: String,
    pub entitlement: String,
    life: TokenLife,
}

/// The active account's tokens and who they are for.
#[derive(Clone)]
pub struct ActiveTokens {
    pub access_token: String,
    pub entitlement: String,
    pub subject: String,
    pub region: Option<String>,
    pub label: String,
}

/// A signed-in account without its tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    pub id: String,
    pub puuid: String,
    pub region: String,
    pub label: String,
    pub status: AccountStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountEvent {
    Changed,
    /// "Sign in again" was just decided for this account (said once).
    Expired {
        label: String,
    },
    /// A sign-in or re-login worked: its cookies are fresh.
    SignedIn {
        id: String,
        puuid: String,
    },
}

/// One silent re-login try: what Riot said, and the cookies to keep if it worked.
pub struct Attempt {
    pub outcome: ReauthOutcome,
    pub redirect: Option<AuthRedirect>,
    pub cookies: Vec<ValCookie>,
}

/// Sign-in cookies go to Riot's sign-in host over HTTPS, or to the mock server on this PC. Nowhere else, ever.
fn may_receive_cookies(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| match u.host() {
        Some(url::Host::Domain(h)) => u.scheme() == "https" && h == RIOT_AUTH_HOST,
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        _ => false,
    })
}

/// How a silent re-login is tried. The app asks Riot; tests script the answers.
pub trait Reauth: Send + Sync {
    fn attempt(&self, id: String) -> BoxFuture<'static, Attempt>;
}

/// The direct way: GET the authorize URL with the saved cookies, redirects not followed.
pub struct DirectReauth {
    pub http: Arc<dyn Http>,
    pub jars: Jars,
    pub urls: AuthUrls,
    pub time: Arc<dyn Time>,
}

impl Reauth for DirectReauth {
    fn attempt(&self, id: String) -> BoxFuture<'static, Attempt> {
        let (http, jars, url, time) = (self.http.clone(), self.jars.clone(), self.urls.authorize.clone(), self.time.clone());
        async move {
            let saved = match jars.load(&id) {
                Saved::Ok(c) => c,
                // No session: still Riot's call, not ours. It answers with its sign-in form.
                Saved::Missing => Vec::new(),
                // Damage on this PC says nothing about Riot's session: no strike, try again later.
                Saved::Unreadable(e) => {
                    log::warn!("sign-in jar unreadable: {e}");
                    return Attempt { outcome: ReauthOutcome::Network, redirect: None, cookies: Vec::new() };
                }
            };
            let mut r = Request::get(url).headers(BROWSER_HEADERS).no_redirects().timeout(Duration::from_secs(20));
            let send = for_authorize(&saved, time.wall_ms());
            if !send.is_empty() && may_receive_cookies(&r.url) {
                r = r.header("Cookie", cookie_header(&send));
            }
            let (verdict, cookies) = match http.send(r).await {
                Ok(res) => {
                    let v = classify_authorize(res.status, res.header("location"));
                    let merged = merge_answer(&saved, &res, &v, time.wall_ms());
                    (v, merged)
                }
                Err(e) => (AuthorizeVerdict::Network(format!("authorize: {e}")), saved),
            };
            if let AuthorizeVerdict::Session(d) | AuthorizeVerdict::Network(d) | AuthorizeVerdict::Refused(d) = &verdict {
                log::info!("silent re-login: {d}");
            }
            let outcome = outcome_of(&verdict);
            let redirect = if let AuthorizeVerdict::Ok(r) = verdict { Some(r) } else { None };
            Attempt { outcome, redirect, cookies }
        }
        .boxed()
    }
}

struct Backoff {
    attempts: u32,
    next: i64,
    timer: Option<JoinHandle<()>>,
}

impl Drop for Backoff {
    fn drop(&mut self) {
        if let Some(t) = &self.timer {
            t.abort();
        }
    }
}

type Inflight = Shared<BoxFuture<'static, bool>>;

#[derive(Default)]
struct State {
    accounts: Vec<StoredAccount>,
    active: Option<String>,
    tokens: HashMap<String, Tokens>,
    status: HashMap<String, AccountStatus>,
    errors: HashMap<String, String>,
    inflight: HashMap<String, Inflight>,
    /// Network and Riot-error backoff.
    offline: HashMap<String, Backoff>,
    /// The pending retry after a login form.
    login_retry: HashMap<String, Backoff>,
    /// accounts.json was there but unreadable at start: never overwrite it with what we have in memory.
    read_only: bool,
}

impl State {
    fn find(&self, id: &str) -> Option<&StoredAccount> {
        self.accounts.iter().find(|a| a.id == id)
    }
    fn find_mut(&mut self, id: &str) -> Option<&mut StoredAccount> {
        self.accounts.iter_mut().find(|a| a.id == id)
    }
    fn status_of(&self, id: &str) -> AccountStatus {
        self.status.get(id).copied().unwrap_or_default()
    }
}

pub struct Accounts {
    me: Weak<Accounts>,
    file: PathBuf,
    jars: Jars,
    urls: AuthUrls,
    http: Arc<dyn Http>,
    time: Arc<dyn Time>,
    reauth: Box<dyn Reauth>,
    on_event: Box<dyn Fn(AccountEvent) + Send + Sync>,
    state: Mutex<State>,
    background: Mutex<Vec<JoinHandle<()>>>,
}

pub struct AccountsOptions {
    /// `accounts.json`
    pub file: PathBuf,
    pub jars: Jars,
    pub urls: AuthUrls,
    pub http: Arc<dyn Http>,
    pub time: Arc<dyn Time>,
    pub on_event: Box<dyn Fn(AccountEvent) + Send + Sync>,
}

impl Accounts {
    pub fn load(o: AccountsOptions) -> Arc<Self> {
        let direct = DirectReauth { http: o.http.clone(), jars: o.jars.clone(), urls: o.urls.clone(), time: o.time.clone() };
        Self::load_with(o, Box::new(direct))
    }

    pub fn load_with(o: AccountsOptions, reauth: Box<dyn Reauth>) -> Arc<Self> {
        let mut read_only = false;
        let saved = match files::read_json::<AccountsFile>(&o.file) {
            Saved::Ok(f) => f,
            Saved::Missing => AccountsFile::default(),
            Saved::Unreadable(e) => {
                log::error!("accounts.json unreadable ({e}); trying the backup");
                files::read_json(&files::backup_of(&o.file)).ok().unwrap_or_else(|| {
                    // Nothing readable: keep the file untouched so a later run can still read it.
                    read_only = true;
                    AccountsFile::default()
                })
            }
        };
        let mut s = State { accounts: saved.accounts, read_only, ..Default::default() };
        s.active = saved.active_id.filter(|id| s.find(id).is_some()).or_else(|| s.accounts.first().map(|a| a.id.clone()));
        for a in &mut s.accounts {
            // A restart continues the count; it never resets it to "signed out" or to "fine".
            let streak = read_streak(a.login_streak.as_ref());
            if streak.is_none() {
                a.login_streak = None;
            }
            if streak.is_some_and(|k| k.strikes >= 3) {
                s.status.insert(a.id.clone(), AccountStatus::Expired);
                s.errors.insert(a.id.clone(), LOGIN_AGAIN.into());
            }
        }
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            file: o.file,
            jars: o.jars,
            urls: o.urls,
            http: o.http,
            time: o.time,
            reauth,
            on_event: o.on_event,
            state: Mutex::new(s),
            background: Mutex::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, e: AccountEvent) {
        (self.on_event)(e);
    }

    /// The start-up check, then one every 50 minutes.
    pub fn start(&self) {
        let me = self.me.clone();
        let job = tokio::spawn(async move {
            tokio::time::sleep(STARTUP_CHECK).await;
            if let Some(a) = me.upgrade() {
                let id = a.state().active.clone();
                if let Some(id) = id.filter(|id| !a.state().tokens.contains_key(id)) {
                    a.silent_reauth(&id).await;
                }
            }
            loop {
                tokio::time::sleep(REAUTH_EVERY).await;
                let Some(a) = me.upgrade() else { return };
                a.reauth().await;
            }
        });
        self.background.lock().unwrap_or_else(|e| e.into_inner()).push(job);
    }

    pub fn stop(&self) {
        for t in self.background.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            t.abort();
        }
        let mut s = self.state();
        s.offline.clear();
        s.login_retry.clear();
    }

    fn save(&self) {
        let s = self.state();
        if s.read_only {
            log::warn!("accounts.json was unreadable at start: not overwriting it");
            return;
        }
        let f = AccountsFile { accounts: s.accounts.clone(), active_id: s.active.clone() };
        // Written while the state is locked, so an older copy can never land on top of a newer one.
        if let Err(e) = files::write_json_with_backup(&self.file, &f) {
            log::warn!("saving accounts failed: {e}");
        }
    }

    pub fn storage_read_only(&self) -> bool {
        self.state().read_only
    }

    pub fn list(&self) -> Vec<AccountInfo> {
        let s = self.state();
        let info = |a: &StoredAccount| {
            let status = s.status_of(&a.id);
            let settled = matches!(status, AccountStatus::Ok | AccountStatus::Pending);
            AccountInfo {
                id: a.id.clone(),
                name: a.name.clone(),
                tag: a.tag.clone(),
                puuid: a.puuid.clone(),
                region: a.region.clone(),
                status,
                retry_at: s.offline.get(&a.id).or_else(|| s.login_retry.get(&a.id)).map(|b| b.next).filter(|_| !settled),
                active: s.active.as_deref() == Some(&a.id),
                last_ok_at: a.last_ok_at,
                error: s.errors.get(&a.id).cloned(),
                suggest_sign_in: status != AccountStatus::Ok && a.login_streak.is_some(),
            }
        };
        s.accounts.iter().map(info).collect()
    }

    pub fn has_account(&self) -> bool {
        self.state().active.is_some()
    }

    /// Entitlement, who it is and the region, for tokens Riot just handed back.
    async fn complete(&self, acct: &mut StoredAccount, r: &AuthRedirect) -> Result<Tokens, CompleteError> {
        let ent = self.http.send(Request::post(&self.urls.entitlements, json!({})).bearer(&r.access_token)).await?;
        let entitlement = ent.json()["entitlements_token"].as_str().map(str::to_owned);
        let Some(entitlement) = entitlement.filter(|_| ent.status == 200) else {
            return Err(CompleteError::Riot(ent.status, "Entitlement request"));
        };
        let info = self.http.send(Request::get(&self.urls.userinfo).bearer(&r.access_token)).await?;
        let who = info.json();
        let Some(sub) = who["sub"].as_str().filter(|_| info.status == 200) else {
            return Err(CompleteError::Riot(info.status, "userinfo"));
        };
        acct.puuid = Some(sub.to_owned());
        for (field, key) in [(&mut acct.name, "game_name"), (&mut acct.tag, "tag_line")] {
            if let Some(v) = who["acct"][key].as_str() {
                *field = Some(v.to_owned());
            }
        }
        match self.http.send(Request::put(&self.urls.geo, json!({ "id_token": r.id_token })).bearer(&r.access_token)).await {
            Ok(geo) => {
                if let Some(live) = geo.json()["affinities"]["live"].as_str().and_then(normalize_region) {
                    acct.region = Some(live.to_owned());
                }
            }
            Err(e) => log::warn!("riot-geo failed ({e}); the region falls back to the saved one"),
        }
        let c = self.time.clock();
        acct.last_ok_at = Some(self.time.wall_ms());
        let ttl_ms = r.expires_in as f64 * 1000.0;
        Ok(Tokens { access_token: r.access_token.clone(), entitlement, life: TokenLife { expires_at: c.wall + ttl_ms, minted_mono: c.mono, ttl_ms, boot: c.boot } })
    }

    /// A sign-in worked: store it, forget any login-form streak, and tell the web store about the fresh cookies.
    fn signed_in(&self, mut acct: StoredAccount, tokens: Tokens, cookies: &[ValCookie], activate: bool) {
        let id = acct.id.clone();
        acct.login_streak = None;
        if let Err(e) = self.jars.save(&id, cookies, self.time.wall_ms()) {
            log::warn!("saving the sign-in cookies failed: {e}");
        }
        let puuid = acct.puuid.clone();
        {
            let mut s = self.state();
            s.offline.remove(&id);
            s.login_retry.remove(&id);
            s.tokens.insert(id.clone(), tokens);
            s.status.insert(id.clone(), AccountStatus::Ok);
            s.errors.remove(&id);
            if activate {
                // The same Riot account added twice: keep the newest sign-in.
                let old: Vec<String> = s.accounts.iter().filter(|a| a.puuid.is_some() && a.puuid == puuid && a.id != id).map(|a| a.id.clone()).collect();
                for o in &old {
                    self.forget(&mut s, o);
                }
                s.active = Some(id.clone());
            }
            match s.find_mut(&id) {
                Some(a) => *a = acct,
                None if activate => s.accounts.push(acct),
                // Removed while this re-login was on its way: it stays removed.
                None => {
                    self.forget(&mut s, &id);
                    return;
                }
            }
        }
        self.save();
        self.emit(AccountEvent::Changed);
        if let Some(puuid) = puuid {
            self.emit(AccountEvent::SignedIn { id, puuid });
        }
    }

    fn forget(&self, s: &mut State, id: &str) {
        s.accounts.retain(|a| a.id != id);
        s.tokens.remove(id);
        s.status.remove(id);
        s.errors.remove(id);
        s.offline.remove(id);
        s.login_retry.remove(id);
        self.jars.remove(id);
        if s.active.as_deref() == Some(id) {
            s.active = s.accounts.first().map(|a| a.id.clone());
        }
    }

    /// Riot's sign-in page ended on its redirect: a new account, or the newest sign-in of one already saved.
    pub async fn add(&self, r: &AuthRedirect, cookies: &[ValCookie]) -> Result<AccountInfo, CompleteError> {
        let mut acct = StoredAccount { id: random_hex(6), added_at: self.time.wall_ms(), ..Default::default() };
        let id = acct.id.clone();
        let tokens = self.complete(&mut acct, r).await?;
        log::info!("signed in to a new account ({})", acct.region.as_deref().unwrap_or("region unknown"));
        self.signed_in(acct, tokens, cookies, true);
        self.list().into_iter().find(|a| a.id == id).ok_or(CompleteError::Gone)
    }

    /// "Sign in again" on an account that is already saved.
    pub async fn sign_in_again(&self, id: &str, r: &AuthRedirect, cookies: &[ValCookie]) -> Result<(), CompleteError> {
        let mut acct = self.state().find(id).cloned().ok_or(CompleteError::Gone)?;
        let before = acct.puuid.clone();
        let tokens = self.complete(&mut acct, r).await?;
        let other = before.is_some() && before != acct.puuid;
        if other {
            // Somebody else signed in on Riot's page: that is another account, and this one stays as it was.
            log::info!("signed in to another account than the one that was asked for");
            acct = StoredAccount { id: random_hex(6), added_at: self.time.wall_ms(), other: Default::default(), ..acct };
        }
        self.signed_in(acct, tokens, cookies, other);
        Ok(())
    }

    /// Signs in again without asking, from the saved cookies. One try per account at a time.
    pub fn silent_reauth(&self, id: &str) -> Inflight {
        let mut s = self.state();
        if let Some(p) = s.inflight.get(id) {
            return p.clone();
        }
        let (me, id) = (self.me.clone(), id.to_owned());
        let key = id.clone();
        let p: Inflight = async move {
            let Some(a) = me.upgrade() else { return false };
            let ok = a.try_reauth(&id).await;
            a.state().inflight.remove(&id);
            ok
        }
        .boxed()
        .shared();
        s.inflight.insert(key, p.clone());
        drop(s);
        // Runs to its end even if whoever asked stops waiting.
        tokio::spawn(p.clone());
        p
    }

    async fn try_reauth(&self, id: &str) -> bool {
        let known = {
            let mut s = self.state();
            let found = s.find(id).is_some();
            if found && !matches!(s.status_of(id), AccountStatus::Ok | AccountStatus::Expired) {
                s.status.insert(id.into(), AccountStatus::Recovering);
            }
            s.find(id).map(|a| a.last_ok_at)
        };
        let Some(ok_before) = known else {
            return false;
        };
        self.emit(AccountEvent::Changed);
        let a = self.reauth.attempt(id.to_owned()).await;
        // The account's data as it is now, not from before the wait.
        let Some(mut acct) = self.state().find(id).cloned() else {
            return false;
        };
        // You signed in yourself while this was on its way: what Riot said to the old cookies counts for nothing now.
        if acct.last_ok_at != ok_before {
            return self.fresh(id).is_some();
        }
        let redirect = match (a.outcome, a.redirect) {
            (ReauthOutcome::Ok, Some(r)) => r,
            (ReauthOutcome::LoginRequired, _) => {
                self.login_form(id);
                return false;
            }
            (ReauthOutcome::Challenge, _) => {
                self.mark_offline(id, "Riot showed a “verify you’re human” check instead of signing in. Kept; retrying automatically.".into(), AccountStatus::Error);
                return false;
            }
            _ => {
                self.mark_offline(id, "Riot can’t be reached right now (network). Kept; retrying automatically.".into(), AccountStatus::Offline);
                return false;
            }
        };
        match self.complete(&mut acct, &redirect).await {
            Ok(tokens) => {
                self.signed_in(acct, tokens, &a.cookies, false);
                true
            }
            Err(e) => {
                // Riot already rotated the cookies: keep the fresh ones even though the next step failed.
                if let Err(e) = self.jars.save(id, &a.cookies, self.time.wall_ms()) {
                    log::warn!("saving the sign-in cookies failed: {e}");
                }
                // The session just worked, so an HTTP error is Riot having a moment and no answer is the network.
                match e {
                    CompleteError::Riot(status, _) => self.mark_offline(id, format!("Riot returned an error (HTTP {status}). Kept; retrying automatically."), AccountStatus::Error),
                    e => self.mark_offline(id, format!("Riot can’t be reached right now ({e}). Kept; retrying automatically."), AccountStatus::Offline),
                }
                false
            }
        }
    }

    fn retry_later(&self, id: &str, wait_ms: u64) -> Option<JoinHandle<()>> {
        let (me, id) = (self.me.clone(), id.to_owned());
        tokio::runtime::Handle::try_current().ok().map(|rt| {
            rt.spawn(async move {
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                if let Some(a) = me.upgrade() {
                    // Not awaited here: finishing the try replaces, and so aborts, this very timer.
                    drop(a.silent_reauth(&id));
                }
            })
        })
    }

    /// Riot answered with its sign-in form. Count it (hours apart), keep everything, try again later.
    fn login_form(&self, id: &str) {
        let now = self.time.clock();
        let mut expired = None;
        {
            let mut s = self.state();
            s.offline.remove(id);
            s.tokens.remove(id);
            let was_expired = s.status_of(id) == AccountStatus::Expired;
            let Some(acct) = s.find_mut(id) else { return };
            let prev: Option<LoginStreak> = read_streak(acct.login_streak.as_ref());
            let r = on_login_form(prev.as_ref(), &now);
            acct.login_streak = serde_json::to_value(&r.streak).ok();
            let label = format!("{}#{}", acct.name.as_deref().unwrap_or("Account"), acct.tag.as_deref().unwrap_or_default());
            let timer = self.retry_later(id, r.retry_in_ms);
            s.login_retry.insert(id.into(), Backoff { attempts: r.streak.attempts, next: self.time.wall_ms() + r.retry_in_ms as i64, timer });
            if r.expire {
                s.status.insert(id.into(), AccountStatus::Expired);
                s.errors.insert(id.into(), LOGIN_AGAIN.into());
                expired = (!was_expired).then_some(label);
            } else {
                s.status.insert(id.into(), AccountStatus::Recovering);
                s.errors.insert(id.into(), "Riot didn’t take the saved sign-in just now (it does that sometimes). Kept; trying again automatically, or sign in again now.".into());
            }
            log::info!("sign-in form on re-login ({} in a row, strike {}/3); retrying in {} min", r.streak.attempts, r.streak.strikes, r.retry_in_ms / 60_000);
        }
        self.save();
        if let Some(label) = expired {
            self.emit(AccountEvent::Expired { label });
        }
        self.emit(AccountEvent::Changed);
    }

    fn mark_offline(&self, id: &str, message: String, status: AccountStatus) {
        {
            let mut s = self.state();
            let attempts = s.offline.get(id).map_or(0, |o| o.attempts);
            let wait = offline_backoff(attempts);
            let timer = self.retry_later(id, wait);
            s.offline.insert(id.into(), Backoff { attempts: attempts + 1, next: self.time.wall_ms() + wait as i64, timer });
            // "Sign in again" stays that way through a network blip.
            if s.status_of(id) != AccountStatus::Expired {
                s.status.insert(id.into(), status);
            }
            s.errors.insert(id.into(), message);
            log::warn!("account {id}: {status:?}, retry {} in {} s", attempts + 1, wait / 1000);
        }
        self.emit(AccountEvent::Changed);
    }

    /// Manual "Retry now": skips the backoff wait.
    pub async fn retry(&self, id: &str) -> bool {
        {
            let mut s = self.state();
            s.offline.remove(id);
            s.login_retry.remove(id);
        }
        self.silent_reauth(id).await
    }

    fn fresh(&self, id: &str) -> Option<Tokens> {
        self.state().tokens.get(id).filter(|t| tokens_fresh(&t.life, &self.time.clock())).cloned()
    }

    /// Tokens for one account, signing in again silently when needed. `None` while it needs the user or is backing off.
    pub async fn tokens_for(&self, id: &str) -> Option<Tokens> {
        if let Some(t) = self.fresh(id) {
            return Some(t);
        }
        let hold = {
            let s = self.state();
            let backing_off = s.offline.get(id).is_some_and(|o| self.time.wall_ms() < o.next);
            s.status_of(id) == AccountStatus::Expired || s.login_retry.contains_key(id) || backing_off
        };
        if hold || !self.silent_reauth(id).await {
            return None;
        }
        self.state().tokens.get(id).cloned()
    }

    pub async fn active_tokens(&self) -> Option<ActiveTokens> {
        let id = self.state().active.clone()?;
        let t = self.tokens_for(&id).await?;
        let s = self.state();
        let a = s.find(&id)?;
        Some(ActiveTokens { access_token: t.access_token, entitlement: t.entitlement, subject: a.puuid.clone()?, region: a.region.clone(), label: a.label() })
    }

    /// A 401: force a silent re-login of the active account.
    pub async fn reauth(&self) -> bool {
        let id = self.state().active.clone();
        match id {
            Some(id) => self.silent_reauth(&id).await,
            None => false,
        }
    }

    fn sign_in_of(s: &State, a: &StoredAccount) -> Option<SignIn> {
        Some(SignIn { id: a.id.clone(), puuid: a.puuid.clone()?, region: a.region.clone()?, label: a.label(), status: s.status_of(&a.id) })
    }

    pub fn active_sign_in(&self) -> Option<SignIn> {
        let s = self.state();
        Self::sign_in_of(&s, s.find(s.active.as_deref()?)?)
    }

    pub fn sign_in_by_puuid(&self, puuid: &str) -> Option<SignIn> {
        let s = self.state();
        Self::sign_in_of(&s, s.accounts.iter().find(|a| a.puuid.as_deref() == Some(puuid))?)
    }

    /// The login session itself, for the web store the user turned on. The only way the cookies leave the jar.
    pub fn sso_cookies(&self, id: &str) -> Vec<ValCookie> {
        for_authorize(&self.jars.load(id).ok().unwrap_or_default(), self.time.wall_ms())
    }

    pub fn switch_to(&self, id: &str) {
        {
            let mut s = self.state();
            if s.find(id).is_none() {
                return;
            }
            s.active = Some(id.into());
        }
        self.save();
        self.emit(AccountEvent::Changed);
    }

    pub fn remove(&self, id: &str) {
        self.forget(&mut self.state(), id);
        self.save();
        self.emit(AccountEvent::Changed);
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CompleteError {
    #[error("{1} failed (HTTP {0})")]
    Riot(u16, &'static str),
    #[error(transparent)]
    NoAnswer(#[from] NoAnswer),
    #[error("that account is no longer saved")]
    Gone,
}

/// `tests/accountManager.test.ts` and the account cases of `tests/accountLifecycle.test.ts`: every path a saved sign-in
/// can take, with scripted answers and our own clock.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Response;
    use crate::testing::TempDir;
    use crate::time::test::TestTime;
    use std::collections::VecDeque;

    #[derive(Clone, Copy, PartialEq)]
    enum Riot {
        Fine,
        EntitlementsDown,
        NoNetwork,
    }

    struct FakeRiot(Mutex<Riot>);

    impl Http for FakeRiot {
        fn send(&self, r: Request) -> BoxFuture<'_, Result<Response, NoAnswer>> {
            let mode = *self.0.lock().unwrap();
            let answer = |status, v: Value| Ok(Response { status, headers: vec![], body: v.to_string().into_bytes() });
            let res = match mode {
                Riot::NoNetwork => Err(NoAnswer::Connect),
                Riot::EntitlementsDown if r.url.contains("entitlements") => answer(503, Value::Null),
                _ if r.url.contains("entitlements") => answer(200, json!({ "entitlements_token": "ent" })),
                _ if r.url.contains("userinfo") => answer(200, json!({ "sub": "puuid-1", "acct": { "game_name": "Mintie", "tag_line": "767" } })),
                _ => answer(200, json!({ "affinities": { "live": "ap" } })),
            };
            futures::future::ready(res).boxed()
        }
    }

    type Script = Arc<Mutex<VecDeque<ReauthOutcome>>>;

    struct Scripted(Script, Jars);

    impl Reauth for Scripted {
        fn attempt(&self, id: String) -> BoxFuture<'static, Attempt> {
            let outcome = self.0.lock().unwrap().pop_front().unwrap_or(ReauthOutcome::Ok);
            let redirect = (outcome == ReauthOutcome::Ok).then(|| AuthRedirect { access_token: "at".into(), id_token: "id".into(), expires_in: 3600 });
            let cookies = self.1.load(&id).ok().unwrap_or_default();
            futures::future::ready(Attempt { outcome, redirect, cookies }).boxed()
        }
    }

    struct Rig {
        a: Arc<Accounts>,
        riot: Arc<FakeRiot>,
        time: Arc<TestTime>,
        script: Script,
        events: Arc<Mutex<Vec<AccountEvent>>>,
        file: PathBuf,
    }

    const ID: &str = "a1a1a1";
    use ReauthOutcome::{Challenge as CAPTCHA, LoginRequired as LOGIN, Network as NO_ANSWER, Ok as OK};

    fn ssid() -> ValCookie {
        ValCookie { name: "ssid".into(), value: "S".into(), domain: RIOT_AUTH_HOST.into(), path: "/".into(), secure: true, http_only: true, expiration_date: None }
    }

    fn rig(dir: &TempDir, boot: &str, wall_h: f64) -> Rig {
        let file = dir.path().join("accounts.json");
        let time = TestTime::new(boot);
        time.advance(wall_h, 0.0);
        let jars = Jars::new(dir.path().join("sign-in"));
        if !file.exists() {
            files::write_json(&file, &json!({ "accounts": [{ "id": ID, "puuid": "puuid-1", "name": "Mintie", "tag": "767", "region": "ap", "addedAt": 1, "fromTheFuture": true }], "activeId": ID }))
                .unwrap();
            jars.save(ID, &[ssid()], time.wall_ms()).unwrap();
        }
        let (riot, script, events) = (Arc::new(FakeRiot(Mutex::new(Riot::Fine))), Script::default(), Arc::new(Mutex::new(Vec::new())));
        let sink = events.clone();
        let o = AccountsOptions { file: file.clone(), jars: jars.clone(), urls: AuthUrls::real(), http: riot.clone(), time: time.clone(), on_event: Box::new(move |e| sink.lock().unwrap().push(e)) };
        Rig { a: Accounts::load_with(o, Box::new(Scripted(script.clone(), jars))), riot, time, script, events, file }
    }

    impl Rig {
        async fn answer(&self, o: ReauthOutcome) -> bool {
            self.script.lock().unwrap().push_front(o);
            self.a.silent_reauth(ID).await
        }
        fn acct(&self) -> AccountInfo {
            self.a.list().remove(0)
        }
        fn riot_is(&self, r: Riot) {
            *self.riot.0.lock().unwrap() = r;
        }
        fn count(&self, f: impl Fn(&AccountEvent) -> bool) -> usize {
            self.events.lock().unwrap().iter().filter(|e| f(e)).count()
        }
        fn expired(&self) -> usize {
            self.count(|e| matches!(e, AccountEvent::Expired { .. }))
        }
        fn saved(&self) -> Value {
            files::read_json(&self.file).ok().unwrap()
        }
    }

    #[test]
    fn sign_in_cookies_only_ever_go_to_riot() {
        assert!(may_receive_cookies(&AuthUrls::real().authorize) && may_receive_cookies("http://127.0.0.1:5000/__auth/authorize"));
        for bad in ["http://auth.riotgames.com/authorize", "https://auth.riotgames.com.evil.example/", "https://evil.example/", "https://localhost/", "x"] {
            assert!(!may_receive_cookies(bad), "{bad}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn no_answer_is_kept_offline_and_retried() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        assert!(!t.answer(NO_ANSWER).await);
        let a = t.acct();
        assert_eq!((a.status, a.suggest_sign_in), (AccountStatus::Offline, false));
        assert_eq!(a.retry_at, Some(t.time.wall_ms() + 30_000));
        assert_eq!(t.expired(), 0);
        // The retry runs by itself, and Riot answers this time.
        tokio::time::sleep(Duration::from_secs(31)).await;
        assert_eq!(t.acct().status, AccountStatus::Ok);
    }

    #[tokio::test(start_paused = true)]
    async fn a_riot_5xx_or_a_dropped_connection_after_the_redirect_never_signs_out() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        t.riot_is(Riot::EntitlementsDown);
        assert!(!t.answer(OK).await);
        assert_eq!((t.acct().status, t.acct().suggest_sign_in), (AccountStatus::Error, false));
        assert!(t.acct().error.unwrap().contains("HTTP 503"));
        t.riot_is(Riot::NoNetwork);
        assert!(!t.answer(OK).await);
        assert_eq!(t.acct().status, AccountStatus::Offline);
        t.riot_is(Riot::Fine);
        assert!(t.answer(OK).await);
        assert_eq!((t.acct().status, t.acct().error), (AccountStatus::Ok, None));
    }

    #[tokio::test(start_paused = true)]
    async fn a_captcha_is_no_strike() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        assert!(!t.answer(CAPTCHA).await);
        assert_eq!((t.acct().status, t.acct().suggest_sign_in), (AccountStatus::Error, false));
        assert_eq!(t.saved()["accounts"][0]["loginStreak"], Value::Null);
    }

    #[tokio::test(start_paused = true)]
    async fn the_sign_in_form_within_minutes_is_offered_not_forced() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        for _ in 0..6 {
            t.answer(LOGIN).await;
            t.time.advance(0.1, 0.1);
        }
        assert_eq!((t.acct().status, t.acct().suggest_sign_in, t.expired()), (AccountStatus::Recovering, true, 0));
        assert_eq!(t.a.list().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn three_forms_hours_apart_say_sign_in_again_once() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        t.answer(LOGIN).await;
        t.time.advance(2.0, 2.0);
        t.answer(LOGIN).await;
        assert_eq!(t.acct().status, AccountStatus::Recovering);
        t.time.advance(2.0, 2.0);
        t.answer(LOGIN).await;
        assert_eq!(t.acct().status, AccountStatus::Expired);
        assert_eq!(t.count(|e| *e == AccountEvent::Expired { label: "Mintie#767".into() }), 1);
        t.time.advance(6.0, 6.0);
        t.answer(LOGIN).await;
        t.answer(NO_ANSWER).await;
        assert_eq!((t.acct().status, t.expired()), (AccountStatus::Expired, 1));
        assert!(t.a.active_tokens().await.is_none());
        // Riot takes the session back on its own: so do we.
        assert!(t.answer(OK).await);
        assert_eq!(t.acct().status, AccountStatus::Ok);
    }

    #[tokio::test(start_paused = true)]
    async fn a_success_in_between_starts_the_count_over() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        for (o, h) in [(LOGIN, 2.0), (LOGIN, 1.0), (OK, 1.0), (LOGIN, 2.0), (LOGIN, 0.0)] {
            t.answer(o).await;
            t.time.advance(h, h);
        }
        assert_eq!(t.acct().status, AccountStatus::Recovering);
        assert_eq!(t.count(|e| matches!(e, AccountEvent::SignedIn { puuid, .. } if puuid == "puuid-1")), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_wall_clock_that_jumps_cannot_fake_the_hours() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        for _ in 0..3 {
            t.answer(LOGIN).await;
            t.time.advance(3.0, 0.02);
        }
        assert_eq!((t.acct().status, t.expired()), (AccountStatus::Recovering, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_restart_continues_the_count_from_disk() {
        let d = TempDir::new("accounts");
        let a = rig(&d, "run1", 0.0);
        a.answer(LOGIN).await;
        a.time.advance(2.0, 2.0);
        a.answer(LOGIN).await;
        a.a.stop();
        assert_eq!(a.saved()["accounts"][0]["loginStreak"]["strikes"], 2);
        assert_eq!(a.saved()["accounts"][0]["fromTheFuture"], true);
        let b = rig(&d, "run2", 4.0);
        assert_eq!((b.acct().status, b.acct().suggest_sign_in), (AccountStatus::Pending, true));
        b.answer(LOGIN).await;
        assert_eq!(b.acct().status, AccountStatus::Expired);
        b.a.stop();
        assert_eq!(rig(&d, "run3", 5.0).acct().status, AccountStatus::Expired);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unreadable_file_is_never_overwritten_and_a_good_backup_is_used() {
        const BROKEN: &str = r#"{"accounts":[{"id":"a1a1a1","pu"#;
        let d = TempDir::new("accounts");
        let file = d.path().join("accounts.json");
        std::fs::write(&file, BROKEN).unwrap();
        files::write_json(&files::backup_of(&file), &json!({ "accounts": [{ "id": ID, "name": "Kept", "tag": "1", "addedAt": 1 }], "activeId": ID })).unwrap();
        let t = rig(&d, "run1", 0.0);
        assert_eq!((t.acct().name.as_deref(), t.a.storage_read_only()), (Some("Kept"), false));
        std::fs::remove_file(files::backup_of(&file)).unwrap();
        let t = rig(&d, "run1", 0.0);
        assert!(t.a.storage_read_only());
        t.a.switch_to("nothing");
        t.a.remove("none");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), BROKEN);
    }

    #[tokio::test(start_paused = true)]
    async fn one_try_at_a_time_and_every_success_reports_fresh_cookies() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        let (a, b) = tokio::join!(t.a.silent_reauth(ID), t.a.silent_reauth(ID));
        assert!(a && b);
        t.time.advance(1.0, 1.0);
        assert!(t.answer(OK).await);
        assert_eq!(t.count(|e| matches!(e, AccountEvent::SignedIn { .. })), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_removed_during_a_re_login_stays_removed() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        let p = t.a.silent_reauth(ID);
        t.a.remove(ID);
        assert!(!p.await);
        assert!(t.a.list().is_empty() && !t.a.has_account());
        assert!(t.a.sso_cookies(ID).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn another_account_on_riots_page_doesnt_replace_this_one() {
        let d = TempDir::new("accounts");
        files::write_json(&d.path().join("accounts.json"), &json!({ "accounts": [{ "id": ID, "puuid": "puuid-9", "name": "Other", "tag": "1", "region": "eu", "addedAt": 1 }], "activeId": ID }))
            .unwrap();
        let t = rig(&d, "run1", 0.0);
        let r = AuthRedirect { access_token: "at".into(), id_token: "id".into(), expires_in: 3600 };
        t.a.sign_in_again(ID, &r, &[ssid()]).await.unwrap();
        let l = t.a.list();
        assert_eq!(l.iter().map(|a| (a.puuid.as_deref().unwrap(), a.name.as_deref().unwrap(), a.active)).collect::<Vec<_>>(), [("puuid-9", "Other", false), ("puuid-1", "Mintie", true)]);
        assert_ne!(l[1].id, ID);
    }

    /// You sign in on Riot's page while the silent try is on its way; then Riot says no to the old cookies.
    struct Meanwhile(Arc<Mutex<Weak<Accounts>>>);

    impl Reauth for Meanwhile {
        fn attempt(&self, id: String) -> BoxFuture<'static, Attempt> {
            let a = self.0.lock().unwrap().upgrade().unwrap();
            async move {
                let r = AuthRedirect { access_token: "at".into(), id_token: "id".into(), expires_in: 3600 };
                a.sign_in_again(&id, &r, &[ssid()]).await.unwrap();
                Attempt { outcome: LOGIN, redirect: None, cookies: Vec::new() }
            }
            .boxed()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_late_no_doesnt_undo_your_own_sign_in() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 1.0);
        let me = Arc::new(Mutex::new(Weak::new()));
        let o = AccountsOptions { file: t.file.clone(), jars: Jars::new(d.path().join("sign-in")), urls: AuthUrls::real(), http: t.riot.clone(), time: t.time.clone(), on_event: Box::new(|_| {}) };
        let a = Accounts::load_with(o, Box::new(Meanwhile(me.clone())));
        *me.lock().unwrap() = Arc::downgrade(&a);
        assert!(a.silent_reauth(ID).await);
        assert_eq!(a.list()[0].status, AccountStatus::Ok);
        assert!(a.tokens_for(ID).await.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn adding_the_same_riot_account_again_keeps_one() {
        let d = TempDir::new("accounts");
        let t = rig(&d, "run1", 0.0);
        let r = AuthRedirect { access_token: "at".into(), id_token: "id".into(), expires_in: 3600 };
        let added = t.a.add(&r, &[ssid()]).await.unwrap();
        let list = t.a.list();
        assert_eq!((list.len(), list[0].id == added.id, list[0].active, list[0].region.as_deref()), (1, true, true, Some("ap")));
        assert_eq!(t.a.sso_cookies(&added.id).len(), 1);
        assert!(t.a.sso_cookies(ID).is_empty());
        // Tokens never reach the file.
        assert!(!t.saved().to_string().contains("\"at\"") && !t.saved().to_string().contains("ent"));
    }
}
