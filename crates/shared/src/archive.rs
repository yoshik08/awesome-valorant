//! The store archive (`shared/storeArchive.ts`): every featured bundle and every daily store and Night Market seen,
//! merged and kept for good. Pure.

use crate::dates::{shop_date_key, utc_date};
use crate::types::CatalogSkin;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

const VP: &str = "85ad13f7-3d1b-5128-9eb2-7cd8ee0b5741";
pub const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;

fn kind_of(item_type: &str) -> &'static str {
    match item_type {
        "e7c63390-eda7-46e0-bb7a-a6abdacd2433" => "skin",
        "dd3bf334-87f3-40bd-b043-682a57a8dc3a" => "buddy",
        "3f296c07-64c3-494c-923b-fe692a4fa1bd" => "card",
        "d5f120f8-ff8c-4aac-92ea-f2b5acbe9475" => "spray",
        "de7caa6b-adf7-4588-bbd1-143831e786c6" => "title",
        _ => "other",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchItem {
    pub kind: String,
    pub item_type_id: String,
    /// Skin level, buddy level, card, spray or title.
    pub item_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_price: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discounted_price: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchivedBundle {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub items: Vec<ArchItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_base: Option<i64>,
    /// 0 to 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discount_percent: Option<i64>,
    pub first_seen: i64,
    pub last_seen: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<i64>,
    /// Riot IDs of the accounts that saw it.
    pub seen_by: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DayItem {
    pub level_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin_id: Option<String>,
    pub vp: i64,
    /// Night Market only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_vp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discount_percent: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopDay {
    pub account: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// YYYY-MM-DD: the store's own day, whatever this PC's time zone.
    pub date: String,
    pub daily: Vec<DayItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub night: Option<Vec<DayItem>>,
    pub first_seen: i64,
    pub last_seen: i64,
}

impl ShopDay {
    pub fn total(&self) -> i64 {
        self.daily.iter().map(|i| i.vp).sum()
    }
    fn all(&self) -> impl Iterator<Item = &DayItem> {
        self.daily.iter().chain(self.night.iter().flatten())
    }
    pub fn has_any(&self, skins: &HashSet<String>) -> bool {
        self.all().any(|i| i.skin_id.as_ref().is_some_and(|s| skins.contains(s)))
    }
    pub fn has_night(&self) -> bool {
        self.night.as_ref().is_some_and(|n| !n.is_empty())
    }
}

/// `bundles.json`
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundleFile {
    pub v: u8,
    pub bundles: BTreeMap<String, ArchivedBundle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_fetch_at: Option<i64>,
}

/// `shop-history.json`, by `account|date`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HistoryFile {
    pub v: u8,
    pub days: BTreeMap<String, ShopDay>,
}

fn num(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite()).unwrap_or(0.0)
}
fn positive(n: f64) -> Option<i64> {
    (n > 0.0).then_some(n.round() as i64)
}
fn lower(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_lowercase()
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn first<'a>(options: &[&'a Value]) -> &'a Value {
    options.iter().find(|v| !v.is_null()).copied().unwrap_or(&Value::Null)
}
fn cost(c: &Value) -> f64 {
    c[VP].as_f64().or_else(|| c.as_object()?.values().find_map(Value::as_f64)).unwrap_or(0.0)
}

/// Riot sends a fraction (0.33) or a percentage (33).
fn percent(v: &Value) -> Option<i64> {
    let n = num(v);
    (n != 0.0).then(|| (if n <= 1.0 { n * 100.0 } else { n }).round() as i64)
}

fn ends(now: i64, seconds: f64) -> i64 {
    ((now as f64 + seconds * 1000.0) / 60_000.0).round() as i64 * 60_000
}

/// Every featured bundle in Riot's raw answer, with everything in it, not just the skins.
pub fn bundles_in(sf: &Value, now: i64) -> Vec<ArchivedBundle> {
    let f = &sf["FeaturedBundle"];
    let raw = if f["Bundles"].is_array() { list(&f["Bundles"]) } else { std::slice::from_ref(&f["Bundle"]) };
    let item = |of: &Value, base: f64, off: f64| {
        let t = lower(&of["ItemTypeID"]);
        ArchItem { kind: kind_of(&t).into(), item_type_id: t, item_id: lower(&of["ItemID"]), base_price: positive(base), discounted_price: positive(off), skin_id: None }
    };
    raw.iter()
        .filter(|b| !first(&[&b["DataAssetID"], &b["ID"]]).is_null())
        .map(|b| {
            let items: Vec<ArchItem> = match list(&b["Items"]) {
                [] => list(&b["ItemOffers"]).iter().map(|x| item(&x["Offer"]["Rewards"][0], cost(&x["Offer"]["Cost"]), cost(&x["DiscountedCost"]))).collect(),
                l => l.iter().map(|x| item(&x["Item"], num(&x["BasePrice"]), num(&x["DiscountedPrice"]))).collect(),
            };
            let seconds = num(&b["DurationRemainingInSeconds"]);
            ArchivedBundle {
                id: lower(first(&[&b["DataAssetID"], &b["ID"]])),
                items: items.into_iter().filter(|i| !i.item_id.is_empty()).collect(),
                total: positive(cost(&b["TotalDiscountedCost"])),
                total_base: positive(cost(&b["TotalBaseCost"])),
                discount_percent: percent(first(&[&b["TotalDiscountPercent"], &b["DiscountPercent"]])),
                ends_at: (seconds > 0.0).then(|| ends(now, seconds)),
                ..Default::default()
            }
        })
        .collect()
}

pub const UNNAMED: &str = "Featured bundle";

/// Known values win; a new sighting only fills what was missing.
pub fn merge_bundle(prev: Option<ArchivedBundle>, seen: ArchivedBundle, account: &str, now: i64) -> ArchivedBundle {
    let who = || (!account.is_empty()).then(|| account.to_owned());
    let Some(mut p) = prev else { return ArchivedBundle { first_seen: now, last_seen: now, seen_by: who().into_iter().collect(), ..seen } };
    for it in seen.items {
        match p.items.iter_mut().find(|x| x.item_id == it.item_id) {
            None => p.items.push(it),
            Some(x) => {
                x.skin_id = x.skin_id.take().or(it.skin_id);
                x.base_price = x.base_price.or(it.base_price);
                x.discounted_price = x.discounted_price.or(it.discounted_price);
            }
        }
    }
    if p.name.as_deref().is_none_or(|n| n.is_empty() || n == UNNAMED) {
        p.name = seen.name.or(p.name);
    }
    p.icon = p.icon.or(seen.icon);
    p.total = p.total.or(seen.total);
    p.total_base = p.total_base.or(seen.total_base);
    p.discount_percent = p.discount_percent.or(seen.discount_percent);
    p.first_seen = p.first_seen.min(now);
    p.last_seen = p.last_seen.max(now);
    p.ends_at = seen.ends_at.or(p.ends_at);
    if let Some(a) = who().filter(|a| !p.seen_by.contains(a)) {
        p.seen_by.push(a);
    }
    p
}

/// The daily store and Night Market in Riot's raw answer.
pub fn day_in(sf: &Value, account: &str, now: i64, skin_of: &dyn Fn(&str) -> Option<String>) -> Option<ShopDay> {
    let panel = &sf["SkinsPanelLayout"];
    let seconds = num(&panel["SingleItemOffersRemainingDurationInSeconds"]);
    if seconds <= 0.0 {
        return None;
    }
    let offers = list(&panel["SingleItemStoreOffers"]);
    let mut ids: Vec<&Value> = list(&panel["SingleItemOffers"]).iter().collect();
    if ids.is_empty() {
        ids = offers.iter().map(|o| &o["OfferID"]).collect();
    }
    let daily = ids
        .into_iter()
        .filter(|id| id.as_str().is_some_and(|s| !s.is_empty()))
        .map(|id| {
            let o = offers.iter().find(|x| x["OfferID"] == *id).unwrap_or(&Value::Null);
            let level_id = lower(first(&[&o["Rewards"][0]["ItemID"], id]));
            DayItem { skin_id: skin_of(&level_id), vp: cost(&o["Cost"]).round() as i64, level_id, ..Default::default() }
        })
        .collect();
    let night: Vec<DayItem> = list(&sf["BonusStore"]["BonusStoreOffers"])
        .iter()
        .map(|b| {
            let level_id = lower(first(&[&b["Offer"]["Rewards"][0]["ItemID"], &b["Offer"]["OfferID"]]));
            let base = positive(cost(&b["Offer"]["Cost"]));
            DayItem { skin_id: skin_of(&level_id), vp: positive(cost(&b["DiscountCosts"])).or(base).unwrap_or(0), base_vp: base, discount_percent: percent(&b["DiscountPercent"]), level_id }
        })
        .collect();
    Some(ShopDay { account: account.into(), date: shop_date_key(ends(now, seconds)), daily, night: Some(night).filter(|n| !n.is_empty()), ..Default::default() })
}

pub fn merge_day(prev: Option<ShopDay>, seen: ShopDay, now: i64) -> ShopDay {
    let Some(p) = prev else { return ShopDay { first_seen: now, last_seen: now, ..seen } };
    let fill = |a: Vec<DayItem>, b: Vec<DayItem>| {
        if a.is_empty() {
            return b;
        }
        let same = |l: &str| b.iter().find(|y| y.level_id == l);
        a.into_iter()
            .map(|x| DayItem { skin_id: x.skin_id.clone().or_else(|| same(&x.level_id)?.skin_id.clone()), vp: if x.vp != 0 { x.vp } else { same(&x.level_id).map_or(0, |y| y.vp) }, ..x })
            .collect()
    };
    ShopDay {
        label: p.label.or(seen.label),
        daily: fill(p.daily, seen.daily),
        night: match p.night.filter(|n| !n.is_empty()) {
            Some(n) => Some(fill(n, seen.night.unwrap_or_default())),
            None => seen.night,
        },
        first_seen: p.first_seen.min(now),
        last_seen: p.last_seen.max(now),
        account: p.account,
        date: p.date,
    }
}

/// When other accounts' stores are read next: a minute after the soonest rotation, at least once an hour.
pub fn next_fetch(now: i64, ends: &[i64], last: i64) -> i64 {
    let soonest = ends.iter().map(|e| e + 60_000).filter(|t| *t > now).min();
    now.max(soonest.unwrap_or(i64::MAX).min(last + HOUR_MS))
}

/// Skin ids from the catalog for captures that only have the level.
pub fn resolve(days: impl IntoIterator<Item = ShopDay>, skins: &[CatalogSkin], at: &HashMap<String, usize>) -> Vec<ShopDay> {
    let fill = |i: &mut DayItem| {
        if i.skin_id.is_none() {
            i.skin_id = at.get(&i.level_id).map(|n| skins[*n].id.clone());
        }
    };
    days.into_iter()
        .map(|mut d| {
            d.daily.iter_mut().chain(d.night.iter_mut().flatten()).for_each(fill);
            d
        })
        .collect()
}

/// How often a skin was in the stores seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sighting {
    pub skin_id: String,
    pub count: usize,
    /// One for each date and account.
    pub daily: usize,
    /// One for each Night Market, however many days of it were seen.
    pub night: usize,
    pub last: String,
    /// The daily dates, and the first day seen of each Night Market.
    pub dates: Vec<String>,
}

impl Sighting {
    fn seen(&mut self, date: &str, last: &str) {
        self.count += 1;
        if !self.dates.iter().any(|d| d == date) {
            self.dates.push(date.into());
        }
        if last > self.last.as_str() {
            self.last = last.into();
        }
    }
    /// "2 daily stores · 1 Night Market"
    pub fn text(&self) -> String {
        let n = |k: usize, one: &str| (k > 0).then(|| format!("{k} {one}{}", if k == 1 { "" } else { "s" }));
        [n(self.daily, "daily store"), n(self.night, "Night Market")].into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
}

#[derive(Clone, Debug, Default)]
struct NightEvent {
    first: String,
    last: String,
    skins: Vec<String>,
    offers: HashSet<String>,
}

fn day_number(date: &str) -> i64 {
    crate::dates::parse_time(&format!("{date}T00:00:00Z")).unwrap_or(0) / DAY_MS
}

/// Each account's Night Markets. Its six offers stay the same for the whole event, so days are one event when their
/// offers match, even with days missing in between. A day with only some of them joins as long as no seen day without a
/// market lies between. 2026's ran 13 to 25 days, and none opened within 35 days of the one before.
fn night_events(days: &[&ShopDay]) -> Vec<NightEvent> {
    let mut out: Vec<NightEvent> = Vec::new();
    let mut accounts: Vec<(&str, Vec<&ShopDay>)> = Vec::new();
    for d in days {
        match accounts.iter_mut().find(|a| a.0 == d.account) {
            Some(a) => a.1.push(d),
            None => accounts.push((&d.account, vec![d])),
        }
    }
    for (_, mut list) in accounts {
        list.sort_by(|a, b| a.date.cmp(&b.date));
        let (mut open, mut gap) = (false, false);
        for d in list {
            let night = d.night.as_deref().unwrap_or_default();
            if night.is_empty() {
                gap = true;
                continue;
            }
            let same = open
                && out.last().is_some_and(|e| {
                    let both = night.iter().filter(|i| e.offers.contains(&i.level_id)).count();
                    let distinct = night.iter().map(|i| &i.level_id).collect::<HashSet<_>>().len();
                    let identical = both >= 2 && both == e.offers.len() && both == night.len();
                    day_number(&d.date) - day_number(&e.first) < 28 && (identical || (!gap && both > 0 && both * 2 >= e.offers.len().min(distinct)))
                });
            if !same {
                out.push(NightEvent { first: d.date.clone(), ..Default::default() });
                open = true;
            }
            gap = false;
            let Some(e) = out.last_mut() else { continue };
            e.last.clone_from(&d.date);
            for i in night {
                e.offers.insert(i.level_id.clone());
                if let Some(s) = i.skin_id.as_ref().filter(|s| !e.skins.contains(s)) {
                    e.skins.push(s.clone());
                }
            }
        }
    }
    out
}

/// Every skin's sightings, each account on its own. `night`: count Night Markets too.
pub fn sightings(days: &[&ShopDay], night: bool) -> Vec<Sighting> {
    let mut all: Vec<Sighting> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut of = |all: &mut Vec<Sighting>, id: &str| {
        *at.entry(id.to_owned()).or_insert_with(|| {
            all.push(Sighting { skin_id: id.into(), ..Default::default() });
            all.len() - 1
        })
    };
    let mut counted = HashSet::new();
    for d in days {
        for id in d.daily.iter().filter_map(|i| i.skin_id.as_deref()) {
            if counted.insert((d.account.as_str(), d.date.as_str(), id)) {
                let i = of(&mut all, id);
                all[i].daily += 1;
                all[i].seen(&d.date, &d.date);
            }
        }
    }
    for e in if night { night_events(days) } else { Vec::new() } {
        for id in &e.skins {
            let i = of(&mut all, id);
            all[i].night += 1;
            all[i].seen(&e.first, &e.last);
        }
    }
    all.iter_mut().for_each(|s| s.dates.sort());
    all
}

/// One account's days in numbers.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub captured: usize,
    /// In the daily store: a Night Market stays for weeks.
    pub most_repeated: Option<Sighting>,
    pub best: Option<(String, i64)>,
    pub watch_days: usize,
    pub night_markets: usize,
}

pub fn stats(days: &[&ShopDay], watch: &HashSet<String>) -> Stats {
    let mut s = sightings(days, false);
    s.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| b.last.cmp(&a.last)));
    // The first of equal days, which `max_by_key` would not give.
    let best = days.iter().rev().max_by_key(|d| d.total()).map(|d| (d.date.clone(), d.total()));
    Stats {
        captured: days.len(),
        most_repeated: s.into_iter().next().filter(|s| s.count > 1),
        best,
        watch_days: days.iter().filter(|d| d.has_any(watch)).count(),
        night_markets: night_events(days).len(),
    }
}

// ---------- the calendar ----------

/// Today's store day.
pub fn shop_date_at(t: i64) -> String {
    utc_date(t)
}

pub fn parts(date: &str) -> (i64, i64, i64) {
    let mut p = date.split('-').map(|n| n.parse().unwrap_or(1));
    let mut n = || p.next().unwrap_or(1);
    (n(), n(), n())
}

pub fn days_in(y: i64, m: i64) -> i64 {
    match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub fn iso(y: i64, m: i64, d: i64) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn add_days(date: &str, n: i64) -> String {
    utc_date((day_number(date) + n) * DAY_MS)
}

/// The same day `n` months away, at most that month's last.
pub fn add_months(date: &str, n: i64) -> String {
    let (y, m, d) = parts(date);
    let k = y * 12 + m - 1 + n;
    let (y, m) = (k.div_euclid(12), k.rem_euclid(12) + 1);
    iso(y, m, d.min(days_in(y, m)))
}

/// 0 is Monday.
pub fn weekday(date: &str) -> i64 {
    (day_number(date) + 3).rem_euclid(7)
}
