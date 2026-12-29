//! `core/riot/session.ts`: tokens from the Riot Client (Valorant may be closed) or from a saved sign-in, then region,
//! shard and client version. Tokens live only in memory here.

use super::RiotError;
use super::local::{Lockfile, parse_lockfile, parse_shooter_log, parse_valorant_session};
use crate::accounts::Accounts;
use crate::files;
use crate::http::{Http, Method, NoAnswer, Request, Response};
use crate::limiter::{Limiter, LimiterOptions};
use crate::time::Time;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use sv_shared::connection::{RegionCandidate, RegionSource, TokenSource, VersionSource, choose_region, pick_token_source, resolve_version};

const USER_AGENT: &str = "ShooterGame/13 Windows/10.0.19043.1.256.64bit";
const TOKEN_TTL_MS: i64 = 30 * 60_000;
/// Switching accounts inside the Riot Client keeps its lockfile, so who is signed in is read again this often.
const ACCOUNT_CHECK_MS: i64 = 4000;

/// No usable tokens yet: nothing is wrong, something has to start or sign in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting(pub String);

fn waiting<T>(m: &str) -> Result<T, Waiting> {
    Err(Waiting(m.into()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountMode {
    /// Whoever is signed in to the Riot Client; a saved sign-in only while the client is closed.
    #[default]
    Follow,
    /// The active saved sign-in, even while the Riot Client runs another account.
    Pinned,
}

/// `connection-cache.json`
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct ConnectionCache {
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<i64>,
    /// Verified region per puuid.
    accounts: BTreeMap<String, CachedRegion>,
}

#[derive(Clone, Serialize, Deserialize)]
struct CachedRegion {
    region: String,
    shard: String,
}

pub struct SessionOptions {
    pub lockfile: PathBuf,
    pub shooter_log: PathBuf,
    /// `connection-cache.json`
    pub cache: PathBuf,
    /// Mock mode: the mock server's `/pd`.
    pub override_pd: Option<String>,
    /// And its `/glz`.
    pub override_glz: Option<String>,
    pub http: Arc<dyn Http>,
    /// For the store and the wallet only (`net_route`).
    pub store_http: Arc<dyn Http>,
    pub time: Arc<dyn Time>,
    pub accounts: Option<Arc<Accounts>>,
    pub mode: Box<dyn Fn() -> AccountMode + Send + Sync>,
    /// "PC", or what Settings say instead: only a header.
    pub platform: Box<dyn Fn() -> String + Send + Sync>,
}

#[derive(Clone)]
struct Auth {
    access_token: String,
    entitlement: String,
    subject: String,
    at: i64,
}

#[derive(Default)]
struct State {
    lock: Option<Lockfile>,
    local: Option<Auth>,
    active: Option<Auth>,
    source: Option<TokenSource>,
    label: Option<String>,
    sign_in_region: Option<String>,
    client_up: bool,
    game: Option<super::local::SessionInfo>,
    checked_at: i64,
    region: Option<(String, String, String)>,
    version: Option<(String, VersionSource)>,
    resolved_for: String,
    generation: u64,
    generation_subject: Option<String>,
}

/// What screens may know about the connection. No tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionState {
    pub puuid: Option<String>,
    /// Whoever is signed in to the Riot Client, on screen or not.
    pub client: Option<String>,
    /// A saved sign-in's Riot ID; none for the Riot Client's account.
    pub label: Option<String>,
    pub source: TokenSource,
    pub riot_client_up: bool,
    pub valorant_running: bool,
    pub region: Option<String>,
    pub shard: Option<String>,
    /// The game's version, as Riot is told.
    pub version: Option<String>,
    pub generation: u64,
}

pub struct Session {
    o: SessionOptions,
    state: Mutex<State>,
    /// One `ensure` or refresh at a time.
    busy: tokio::sync::Mutex<()>,
    /// Whose turn it is at Riot.
    pub(super) pd: Arc<Limiter>,
    pub(super) glz: Arc<Limiter>,
}

impl Session {
    pub fn new(o: SessionOptions) -> Self {
        Self {
            o,
            state: Mutex::default(),
            busy: tokio::sync::Mutex::default(),
            pd: Limiter::new(LimiterOptions { concurrency: 4, adaptive: true, background: 2, stuck: Some(Duration::from_secs(3)) }),
            glz: Limiter::new(LimiterOptions { concurrency: 2, adaptive: false, background: 2, stuck: None }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn now(&self) -> i64 {
        self.o.time.wall_ms()
    }

    pub(super) fn http(&self) -> &Arc<dyn Http> {
        &self.o.http
    }

    pub(super) fn store_http(&self) -> &Arc<dyn Http> {
        &self.o.store_http
    }

    /// The Riot Client's lockfile: there while it runs.
    pub fn client_file(&self) -> &std::path::Path {
        &self.o.lockfile
    }

    pub fn snapshot(&self) -> SessionState {
        let s = self.state();
        SessionState {
            puuid: s.active.as_ref().map(|a| a.subject.clone()),
            client: s.local.as_ref().map(|a| a.subject.clone()),
            label: s.label.clone(),
            source: s.source.unwrap_or(TokenSource::None),
            riot_client_up: s.client_up,
            valorant_running: s.game.is_some(),
            region: s.region.as_ref().map(|r| r.0.clone()),
            shard: s.region.as_ref().map(|r| r.1.clone()),
            version: s.version.as_ref().map(|v| v.0.clone()),
            generation: s.generation,
        }
    }

    /// Goes up whenever the account this app acts for changes. Work started under one generation must not write its
    /// result under another.
    pub fn generation(&self) -> u64 {
        self.state().generation
    }

    /// The Riot Client's local API (Basic riot:password).
    async fn local(&self, lock: &Lockfile, path: &str) -> Result<Response, NoAnswer> {
        self.local_send(lock, path, Request::get).await
    }

    async fn local_send(&self, lock: &Lockfile, path: &str, make: impl FnOnce(String) -> Request) -> Result<Response, NoAnswer> {
        let basic = base64::engine::general_purpose::STANDARD.encode(format!("riot:{}", lock.password));
        let url = format!("{}://127.0.0.1:{}{path}", if lock.https { "https" } else { "http" }, lock.port);
        self.o.http.send(make(url).header("Authorization", format!("Basic {basic}")).timeout(Duration::from_secs(5))).await
    }

    /// Lockfile, running game, local tokens. Trouble here means "client down", never an error.
    async fn probe_local(&self) {
        let lock = files::read_bytes(&self.o.lockfile).ok().and_then(|b| parse_lockfile(&String::from_utf8_lossy(&b)));
        let Some(lock) = lock else {
            return self.client_gone(None);
        };
        if self.state().lock.as_ref() != Some(&lock) {
            self.client_gone(Some(lock.clone()));
        }
        let Some(sessions) = self.local(&lock, "/product-session/v1/external-sessions").await.ok().filter(|r| r.status == 200) else {
            return self.client_gone(Some(lock));
        };
        let now = self.o.time.wall_ms();
        let (stale, check) = {
            let mut s = self.state();
            s.game = parse_valorant_session(&sessions.json());
            (s.local.as_ref().is_none_or(|a| now - a.at > TOKEN_TTL_MS), now - s.checked_at > ACCOUNT_CHECK_MS)
        };
        if stale || check {
            self.read_client_account(&lock).await;
        }
        let mut s = self.state();
        s.client_up = s.local.is_some();
        if s.local.is_none() {
            s.game = None;
        }
    }

    fn client_gone(&self, lock: Option<Lockfile>) {
        let mut s = self.state();
        s.lock = lock;
        s.local = None;
        s.client_up = false;
        s.game = None;
    }

    async fn read_client_account(&self, lock: &Lockfile) {
        let res = self.local(lock, "/entitlements/v1/token").await.ok().filter(|r| r.status == 200);
        let now = self.o.time.wall_ms();
        let j = res.map(|r| r.json()).unwrap_or_default();
        let text = |k: &str| j[k].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        let auth = (|| Some(Auth { access_token: text("accessToken")?, entitlement: text("token")?, subject: text("subject")?, at: now }))();
        let mut s = self.state();
        s.checked_at = now;
        s.local = auth;
    }

    async fn pick_tokens(&self) {
        let pinned = (self.o.mode)() == AccountMode::Pinned;
        let local = self.state().local.clone();
        let signed = match &self.o.accounts {
            Some(a) if (local.is_none() || pinned) && a.has_account() => a.active_tokens().await,
            _ => None,
        };
        let source = if pinned && signed.is_some() { TokenSource::SignIn } else { pick_token_source(local.is_some(), signed.is_some()) };
        let mut s = self.state();
        s.source = Some(source);
        s.label = None;
        s.sign_in_region = None;
        s.active = match (source, signed) {
            (TokenSource::RiotClient, _) => local,
            (TokenSource::SignIn, Some(t)) => {
                s.label = Some(t.label);
                s.sign_in_region = t.region;
                Some(Auth { access_token: t.access_token, entitlement: t.entitlement, subject: t.subject, at: self.o.time.wall_ms() })
            }
            _ => None,
        };
        let subject = s.active.as_ref().map(|a| a.subject.clone());
        // Compared with the account of this generation, so new tokens for the same account are not a switch.
        if subject != s.generation_subject {
            s.generation_subject = subject;
            s.generation += 1;
            log::info!("account generation {}{}", s.generation, if s.active.is_some() { "" } else { " (signed out)" });
        }
    }

    /// `ensure`, and the Riot Client is asked now who is signed in.
    pub async fn recheck(&self) -> Result<(), Waiting> {
        self.state().checked_at = 0;
        self.ensure().await
    }

    /// Tokens, region, shard and version. Valorant itself doesn't have to run.
    pub async fn ensure(&self) -> Result<(), Waiting> {
        let _one = self.busy.lock().await;
        self.probe_local().await;
        self.pick_tokens().await;
        let key = {
            let s = self.state();
            let Some(a) = &s.active else {
                return waiting(if self.o.accounts.as_ref().is_some_and(|a| a.has_account()) {
                    "Riot Client closed and signed-in session expired"
                } else {
                    "Riot Client not running and not signed in"
                });
            };
            let key = format!("{:?}:{}:{}:{:?}", s.source, a.subject, s.game.is_some(), s.lock.as_ref().map(|l| (l.pid, l.port)));
            if key == s.resolved_for && s.region.is_some() && s.version.is_some() {
                return Ok(());
            }
            key
        };
        self.resolve().await?;
        self.state().resolved_for = key;
        Ok(())
    }

    /// After a 400 or 401: new tokens from wherever the current ones came from.
    pub(super) async fn refresh_tokens(&self) {
        let _one = self.busy.lock().await;
        let (source, lock) = {
            let s = self.state();
            (s.source, s.lock.clone())
        };
        match (source, lock, &self.o.accounts) {
            (Some(TokenSource::SignIn), _, Some(a)) => {
                a.reauth().await;
            }
            (_, Some(lock), _) => self.read_client_account(&lock).await,
            _ => {}
        }
        self.pick_tokens().await;
    }

    async fn resolve(&self) -> Result<(), Waiting> {
        let (puuid, game, sign_in_region, lock) = {
            let s = self.state();
            let Some(a) = &s.active else {
                return waiting("Not authenticated");
            };
            (a.subject.clone(), s.game.clone(), s.sign_in_region.clone(), s.lock.clone().filter(|_| s.client_up))
        };
        let mut cache: ConnectionCache = files::read_json(&self.o.cache).ok().unwrap_or_default();
        let log = files::read_bytes(&self.o.shooter_log).ok().map(|b| parse_shooter_log(&String::from_utf8_lossy(&b))).unwrap_or_default();

        // Version first: the shard check below needs the full headers.
        let mut version = resolve_version(&[
            (VersionSource::ValorantSession, game.as_ref().and_then(|g| g.version.as_deref())),
            (VersionSource::DiskCache, cache.version.as_deref()),
            (VersionSource::ShooterLog, log.version.as_deref()),
        ]);
        if version.is_none() {
            let r = self.o.http.send(Request::get("https://valorant-api.com/v1/version").timeout(Duration::from_secs(8))).await;
            let live = r.map(|r| r.json()).unwrap_or_default();
            version = resolve_version(&[(VersionSource::ValorantApi, live["data"]["riotClientVersion"].as_str())]);
        }
        let Some(version) = version else {
            return waiting("Could not determine client version");
        };
        self.state().version = Some(version.clone());

        let mut candidates = Vec::new();
        if let Some(g) = &game {
            candidates.push(RegionCandidate::new(RegionSource::ValorantSession, g.region.as_deref(), g.shard.as_deref()));
        }
        if let Some(r) = &sign_in_region {
            candidates.push(RegionCandidate::new(RegionSource::RiotGeo, Some(r), None));
        }
        if let Some(c) = cache.accounts.get(&puuid) {
            candidates.push(RegionCandidate::new(RegionSource::DiskCache, Some(&c.region), Some(&c.shard)));
        }
        if log.region.is_some() {
            candidates.push(RegionCandidate::new(RegionSource::ShooterLog, log.region.as_deref(), log.shard.as_deref()));
        }
        if let Some(lock) = &lock
            && let Ok(r) = self.local(lock, "/riotclient/region-locale").await
            && r.status == 200
        {
            let j = r.json();
            candidates.push(RegionCandidate::new(RegionSource::RegionLocale, j["region"].as_str(), None));
            candidates.push(RegionCandidate::new(RegionSource::RegionLocale, j["webRegion"].as_str(), None));
        }
        let Some((r, verified)) = choose_region(&candidates, |shard| self.has_agents_on(shard)).await else {
            return waiting("Could not determine region (start Valorant once so it can be detected)");
        };
        log::info!("region {}/{} ({}{}), version {} ({:?})", r.region, r.shard, r.source.as_str(), if verified { "" } else { ", unverified" }, version.0, version.1);
        // Only regions we trust are remembered.
        if verified {
            cache.accounts.insert(puuid, CachedRegion { region: r.region.clone(), shard: r.shard.clone() });
        }
        cache.version = Some(version.0);
        cache.at = Some(self.o.time.wall_ms());
        self.state().region = Some((r.region, r.shard, r.source.as_str().into()));
        if let Err(e) = files::write_json(&self.o.cache, &cache) {
            log::warn!("saving the connection cache failed: {e}");
        }
        Ok(())
    }

    /// An account's data only exists on its own shard: does it own agents there?
    async fn has_agents_on(&self, shard: String) -> bool {
        let (headers, puuid) = {
            let s = self.state();
            match (headers(&s, &(self.o.platform)()), &s.active) {
                (Some(h), Some(a)) => (h, a.subject.clone()),
                _ => return false,
            }
        };
        let url = format!("{}/store/v1/entitlements/{puuid}/{}", self.pd_base(&shard), super::item_types::AGENTS);
        let r = headers.into_iter().fold(Request::get(url), |r, (k, v)| r.header(k, v)).timeout(Duration::from_secs(8));
        match self.o.http.send(r).await {
            Ok(res) if res.status == 200 => !sv_shared::collection::parse_owned_items(&res.json(), super::item_types::AGENTS).0.is_empty(),
            _ => false,
        }
    }

    pub(super) fn glz_base(&self) -> Result<String, RiotError> {
        let s = self.state();
        let real = || s.region.as_ref().map(|(region, shard, _)| format!("https://glz-{region}-1.{shard}.a.pvp.net"));
        self.o.override_glz.clone().or_else(real).ok_or_else(|| RiotError::Waiting("Region not resolved".into()))
    }

    /// An answer of the Riot Client on this PC; `None` when it isn't running.
    pub async fn client_get(&self, path: &str) -> Option<Value> {
        let lock = self.state().lock.clone()?;
        self.local(&lock, path).await.ok().filter(|r| r.status == 200).map(|r| r.json())
    }

    /// Something for the Riot Client to do; the status when it didn't (0: no answer).
    pub async fn client_send(&self, method: Method, path: &str, body: Value) -> Result<(), u16> {
        let lock = self.state().lock.clone().ok_or(0u16)?;
        let r = self.local_send(&lock, path, |u| Request::with(method, u, body)).await.map_err(|_| 0u16)?;
        if r.is_success() { Ok(()) } else { Err(r.status) }
    }

    /// Everyone in the Riot Client's friends list who is online, you included.
    pub async fn presences(&self) -> Option<Value> {
        self.client_get("/chat/v4/presences").await
    }

    fn pd_base(&self, shard: &str) -> String {
        self.o.override_pd.clone().unwrap_or_else(|| format!("https://pd.{shard}.a.pvp.net"))
    }

    /// Headers and the pd base for a call about `owner`. Refused once another account is active: Riot would answer 403,
    /// or worse, take a write meant for someone else.
    pub(super) fn request_parts(&self, owner: &str) -> Result<(Headers, String), RiotError> {
        let s = self.state();
        match &s.active {
            None => {
                return Err(RiotError::Waiting("Not signed in: start the Riot Client or sign in (Settings > Accounts)".into()));
            }
            Some(a) if a.subject != owner => return Err(RiotError::AccountChanged),
            _ => {}
        }
        let (Some(h), Some(r)) = (headers(&s, &(self.o.platform)()), &s.region) else {
            return Err(RiotError::Waiting("Region not resolved".into()));
        };
        Ok((h, self.pd_base(&r.1)))
    }
}

impl Session {
    /// The same for a saved account that isn't the active one.
    pub(super) fn parts_for(&self, t: &crate::accounts::Tokens, region: &str) -> Result<(Headers, String), RiotError> {
        let s = self.state();
        let (Some((version, _)), Some(shard)) = (&s.version, sv_shared::connection::shard_for(region)) else {
            return Err(RiotError::Waiting("Region not resolved".into()));
        };
        Ok((headers_with(&t.access_token, &t.entitlement, version, &(self.o.platform)()), self.pd_base(shard)))
    }
}

type Headers = Vec<(&'static str, String)>;

fn headers(s: &State, platform: &str) -> Option<Headers> {
    let (a, (version, _)) = (s.active.as_ref()?, s.version.as_ref()?);
    Some(headers_with(&a.access_token, &a.entitlement, version, platform))
}

fn headers_with(access_token: &str, entitlement: &str, version: &str, platform: &str) -> Headers {
    let platform: Value = json!({ "platformType": platform, "platformOS": "Windows", "platformOSVersion": "10.0.19042.1.256.64bit", "platformChipset": "Unknown" });
    vec![
        ("Authorization", format!("Bearer {access_token}")),
        ("X-Riot-Entitlements-JWT", entitlement.to_owned()),
        ("X-Riot-ClientVersion", version.to_owned()),
        ("X-Riot-ClientPlatform", base64::engine::general_purpose::STANDARD.encode(platform.to_string())),
        ("User-Agent", USER_AGENT.into()),
    ]
}
