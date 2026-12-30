//! What was spent (`core/services/spending.ts`): Riot's own purchase history, read on its support page with the account's
//! sign-in, pasted and hand-added rows, exchange rates, and how many Battle Passes were bought.

use crate::catalog::CatalogService;
use crate::files::{self, Saved};
use crate::http::{Http, Request};
use crate::riot::{Session, item_types};
use crate::time::{Time, random_hex};
use futures::future::BoxFuture;
use jiff::{Timestamp, civil, tz::TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use sv_shared::spending::{Purchase, Rates, Source, Zone, merge, parse_purchases, riot_history};

const FX_URL: &str = "https://api.frankfurter.dev/v1/latest?base=USD";
const FX_MS: i64 = 12 * 3_600_000;
pub const SUPPORT: &str = "https://support.riotgames.com";
const SUPPORT_API: &str = "https://skye-production.sgp.riotgames.com";

/// Days as this PC's calendar has them.
pub const ZONE: Zone = Zone {
    midnight: |y, m, d| {
        let first = civil::Date::new(y.clamp(1970, 9000) as i16, m.clamp(1, 12) as i8, 1).unwrap_or(civil::Date::constant(1970, 1, 1));
        first.saturating_add(jiff::Span::new().days(d.clamp(1, 31) - 1)).to_zoned(TimeZone::system()).map_or(0, |z| z.timestamp().as_millisecond())
    },
    date: |t| {
        let z = Timestamp::from_millisecond(t).unwrap_or_default().to_zoned(TimeZone::system());
        (i64::from(z.year()), i64::from(z.month()), i64::from(z.day()))
    },
};

/// The support page's own way to the list: Riot's cross-site sign-in settles, is swapped for a support token, and the
/// token reads the VALORANT history. Runs inside the page, so Riot's cookies and rules apply; its answer goes to `done`.
pub fn page_script(api: &str) -> String {
    include_str!("purchase-history.js").replace("$API", api)
}

/// What the page said.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct PageResult {
    pub ok: bool,
    pub puuid: Option<String>,
    pub body: Value,
    /// signin, email, http, timeout, unavailable
    pub code: String,
    pub status: Option<u16>,
    pub why: Option<String>,
}

impl PageResult {
    pub fn failed(code: &str) -> Self {
        Self { code: code.into(), ..Default::default() }
    }
}

/// Whose cookies the page gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageJar {
    /// A saved sign-in.
    Account(String),
    /// The page's own, where a sign-in done on it is remembered.
    Support,
}

pub struct PageJob {
    pub url: String,
    pub script: String,
    pub jar: PageJar,
    /// A window you can sign in with. Otherwise nothing is ever shown.
    pub visible: bool,
}

pub type Page = Box<dyn Fn(PageJob) -> BoxFuture<'static, PageResult> + Send + Sync>;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Stored {
    purchases: Vec<Purchase>,
    /// When Riot's list was last read, per account.
    riot_fetched_at: BTreeMap<String, i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    battle_pass_override: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct SpendingView {
    pub purchases: Vec<Purchase>,
    pub fetched_at: Option<i64>,
    pub fetching: bool,
    pub error: Option<String>,
    pub needs_sign_in: bool,
    pub fx: Rates,
    /// What is counted: yours, else what the account says.
    pub battle_passes: Option<i64>,
    pub detected: Option<i64>,
    pub by_you: bool,
    pub battle_pass_error: Option<String>,
    pub signed_in: bool,
}

#[derive(Deserialize, Serialize)]
struct SavedRates {
    at: i64,
    fx: Rates,
}

#[derive(Default)]
struct State {
    stored: Option<Stored>,
    /// The file is there and can't be read: nothing is written over it.
    unread: bool,
    fx: Option<(i64, Rates)>,
    passes: Option<(i64, String, Result<i64, String>)>,
    error: Option<(String, String, String)>,
}

pub struct SpendingService {
    session: Arc<Session>,
    http: Arc<dyn Http>,
    time: Arc<dyn Time>,
    catalogs: Arc<CatalogService>,
    file: PathBuf,
    fx_file: PathBuf,
    /// Riot's page and its API; the checks' own server in mock runs. `None`: only pasting and adding by hand.
    support: Option<(String, String)>,
    page: Page,
    /// The saved sign-in of an account, if there is one.
    sign_in: Box<dyn Fn(&str) -> Option<String> + Send + Sync>,
    changed: Box<dyn Fn() + Send + Sync>,
    state: Mutex<State>,
    fetching: AtomicBool,
}

pub struct SpendingOptions {
    pub data: PathBuf,
    pub support: Option<String>,
    pub page: Page,
    pub sign_in: Box<dyn Fn(&str) -> Option<String> + Send + Sync>,
    pub changed: Box<dyn Fn() + Send + Sync>,
}

impl SpendingService {
    pub fn new(session: Arc<Session>, http: Arc<dyn Http>, time: Arc<dyn Time>, catalogs: Arc<CatalogService>, o: SpendingOptions) -> Arc<Self> {
        let support = o.support.map(|s| if s == SUPPORT { (s, SUPPORT_API.to_owned()) } else { (s.clone(), s) });
        Arc::new(Self {
            session,
            http,
            time,
            catalogs,
            file: o.data.join("spending.json"),
            fx_file: o.data.join("fx.json"),
            support,
            page: o.page,
            sign_in: o.sign_in,
            changed: o.changed,
            state: Mutex::default(),
            fetching: AtomicBool::new(false),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn stored(&self) -> Stored {
        let mut s = self.state();
        if s.stored.is_none() {
            let (v, unread) = match files::read_json::<Stored>(&self.file) {
                Saved::Ok(v) => (v, false),
                Saved::Missing => (Stored::default(), false),
                Saved::Unreadable(e) => {
                    log::error!("purchases can’t be read: {e}");
                    (Stored::default(), true)
                }
            };
            s.unread = unread;
            s.stored = Some(v);
        }
        s.stored.clone().unwrap_or_default()
    }

    fn save(&self, change: impl FnOnce(&mut Stored)) -> Result<(), String> {
        let mut now = self.stored();
        change(&mut now);
        if self.state().unread {
            return Err("The saved purchases can’t be read right now, so nothing was changed.".into());
        }
        files::write_json(&self.file, &now).map_err(|e| format!("Not saved: {e}"))?;
        self.state().stored = Some(now);
        (self.changed)();
        Ok(())
    }

    /// The European Central Bank's, twice a day.
    async fn rates(&self) -> Rates {
        let now = self.time.wall_ms();
        if let Some((at, fx)) = self.state().fx.clone()
            && crate::time::age(now, at) < FX_MS
        {
            return fx;
        }
        let saved: Option<SavedRates> = files::read_json(&self.fx_file).ok();
        if let Some(s) = saved.as_ref().filter(|s| crate::time::age(now, s.at) < FX_MS) {
            self.state().fx = Some((s.at, s.fx.clone()));
            return s.fx.clone();
        }
        let got = self.http.send(Request::get(FX_URL).timeout(Duration::from_secs(10))).await.ok().filter(|r| r.status == 200).map(|r| r.json());
        let rates: BTreeMap<String, f64> =
            got.as_ref().and_then(|j| j["rates"].as_object()).into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).chain([("USD".to_owned(), 1.0)]).collect();
        let (at, fx) = if rates.contains_key("INR") {
            let fx = Rates { date: got.as_ref().and_then(|j| j["date"].as_str()).unwrap_or_default().into(), rates, fallback: None };
            _ = files::write_json(&self.fx_file, &SavedRates { at: now, fx: fx.clone() });
            (now, fx)
        } else {
            log::warn!("no exchange rates");
            // Again in ten minutes.
            (now - FX_MS + 600_000, saved.map(|s| s.fx).unwrap_or_default())
        };
        self.state().fx = Some((at, fx.clone()));
        fx
    }

    /// Premium passes on the account: owned contracts that belong to an act.
    async fn battle_passes(&self) -> Result<i64, String> {
        let Some(me) = self.session.snapshot().puuid else { return Err("Needs the Riot Client or a sign-in".into()) };
        let now = self.time.wall_ms();
        if let Some((at, who, r)) = &self.state().passes
            && *who == me
            && crate::time::age(now, *at) < 600_000
        {
            return r.clone();
        }
        let r = match self.session.owned_items(&me, item_types::CONTRACTS).await {
            Ok(j) => {
                let own: std::collections::HashSet<String> = sv_shared::collection::parse_owned_items(&j, item_types::CONTRACTS).0.into_iter().map(|i| i.item_id).collect();
                let browse = self.catalogs.browse();
                Ok(browse["contracts"].as_array().into_iter().flatten().filter(|c| c["relationType"] == "Season" && c["id"].as_str().is_some_and(|i| own.contains(i))).count() as i64)
            }
            Err(e) => Err(crate::career::plain(&e)),
        };
        self.state().passes = Some((now, me, r.clone()));
        r
    }

    pub async fn view(&self) -> SpendingView {
        let (fx, passes) = tokio::join!(self.rates(), self.battle_passes());
        let s = self.stored();
        let me = self.session.snapshot().puuid;
        let error = self.state().error.clone().filter(|e| Some(&e.0) == me.as_ref());
        SpendingView {
            // Riot's rows belong to one account; the others show everywhere.
            purchases: s.purchases.into_iter().filter(|p| p.puuid.is_none() || p.puuid == me).collect(),
            fetched_at: me.as_ref().and_then(|p| s.riot_fetched_at.get(p)).copied(),
            fetching: self.fetching.load(Ordering::Relaxed),
            needs_sign_in: error.as_ref().is_some_and(|e| e.1 == "signin"),
            error: error.map(|e| e.2),
            fx,
            battle_passes: s.battle_pass_override.or(passes.as_ref().ok().copied()),
            by_you: s.battle_pass_override.is_some(),
            battle_pass_error: passes.as_ref().err().cloned(),
            detected: passes.ok(),
            signed_in: me.is_some(),
        }
    }

    pub fn add(&self, at: i64, vp: i64, amount: Option<f64>, currency: &str) -> Result<(), String> {
        if !(1..1_000_000).contains(&vp) || at <= 0 {
            return Err("Needs a date and a VP amount".into());
        }
        if amount.is_some_and(|a| !(0.0..10_000_000.0).contains(&a)) {
            return Err("That amount can’t be right".into());
        }
        let p = Purchase { id: format!("manual-{}", random_hex(6)), at, vp, amount, currency: amount.map(|_| currency.to_owned()), ..Default::default() };
        self.save(|s| {
            s.purchases.insert(0, p);
            s.purchases.sort_by_key(|p| std::cmp::Reverse(p.at));
        })
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.save(|s| s.purchases.retain(|p| p.id != id))
    }

    pub fn set_refunded(&self, id: &str, on: bool) -> Result<(), String> {
        self.save(|s| s.purchases.iter_mut().filter(|p| p.id == id).for_each(|p| p.refunded = on.then_some(true)))
    }

    pub fn clear(&self) -> Result<(), String> {
        self.save(|s| s.purchases.clear())
    }

    /// `None`: what the account says.
    pub fn set_battle_passes(&self, n: Option<i64>) -> Result<(), String> {
        self.save(|s| s.battle_pass_override = n.map(|n| n.clamp(0, 200)))
    }

    pub fn read_text(text: &str, day_first: bool) -> Vec<Purchase> {
        parse_purchases(text, Source::Paste, day_first, &ZONE)
    }

    /// How many were new.
    pub fn commit(&self, rows: Vec<Purchase>) -> Result<usize, String> {
        let mut added = 0;
        self.save(|s| added = merge(&mut s.purchases, rows, &random_hex(4), &ZONE))?;
        Ok(added)
    }

    /// Riot's list for the account on screen. `visible`: its page opens so you can sign in there; otherwise the saved
    /// sign-in is used, then whoever last signed in on that page, unseen.
    pub async fn fetch(&self, visible: bool) -> Result<(), String> {
        let me = self.session.snapshot().puuid.ok_or("Needs the Riot Client or a sign-in")?;
        if self.fetching.swap(true, Ordering::Relaxed) {
            return Ok(());
        }
        struct Done<'a>(&'a SpendingService);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.fetching.store(false, Ordering::Relaxed);
                (self.0.changed)();
            }
        }
        let _done = Done(self);
        (self.changed)();
        let r = match &self.support {
            None => PageResult::failed("unavailable"),
            Some((site, api)) => {
                let job = |jar| PageJob { url: format!("{site}/en-us/valorant/billing/checking-your-purchase-history"), script: page_script(api), jar, visible };
                match (self.sign_in)(&me).filter(|_| !visible) {
                    Some(id) => match (self.page)(job(PageJar::Account(id))).await {
                        r if !r.ok && r.code == "signin" => (self.page)(job(PageJar::Support)).await,
                        r => r,
                    },
                    None => (self.page)(job(PageJar::Support)).await,
                }
            }
        };
        if visible && r.code == "closed" {
            return Ok(());
        }
        let other = r.ok && r.puuid.as_ref().is_some_and(|p| *p != me);
        let (code, text) = match r.code.as_str() {
            _ if other => ("signin", "Riot’s page is signed in to a different Riot account than the one on screen".to_owned()),
            _ if r.ok => ("", String::new()),
            "signin" => ("signin", "Riot didn’t accept the saved sign-in. Sign in on Riot’s page (the list is fetched as soon as you’re in)".into()),
            "email" => ("email", "Riot only shows purchase history once your account email is verified".into()),
            "timeout" => ("timeout", "Riot’s sign-in didn’t answer. Try again in a minute".into()),
            "unavailable" => ("unavailable", "Riot’s purchase history isn’t connected in this version yet. Paste the history or add purchases by hand".into()),
            _ => ("http", format!("Riot’s purchase history didn’t load{}. Try again in a few minutes", r.status.map(|s| format!(" ({s})")).unwrap_or_default())),
        };
        let read = if code.is_empty() { riot_history(&r.body, &me).map_err(|e| ("http", e)) } else { Err((code, text)) };
        let (mut rows, gifts) = match read {
            Ok(v) => v,
            Err((code, text)) => {
                log::warn!("riot purchase history: {code} {:?} {}", r.status, r.why.as_deref().unwrap_or_default());
                self.state().error = Some((me, code.into(), text.clone()));
                return Err(text);
            }
        };
        self.state().error = None;
        log::info!("riot purchase history: {} payments, {gifts} credits without one", rows.len());
        let now = self.time.wall_ms();
        self.save(|s| {
            // What you marked as refunded stays so.
            for p in &mut rows {
                p.refunded = s.purchases.iter().find(|o| o.id == p.id).and_then(|o| o.refunded);
            }
            s.purchases.retain(|p| p.source != Source::Riot || p.puuid.as_ref().is_some_and(|o| *o != me));
            s.purchases.append(&mut rows);
            s.purchases.sort_by_key(|p| std::cmp::Reverse(p.at));
            s.riot_fetched_at.insert(me, now);
        })
    }
}

/// For the page's message.
pub fn page_result(text: &str) -> PageResult {
    let v: Value = serde_json::from_str(text).unwrap_or(json!({ "code": "http" }));
    serde_json::from_value(v).unwrap_or_else(|_| PageResult::failed("http"))
}
