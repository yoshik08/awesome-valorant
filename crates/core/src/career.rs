//! Career's side of Riot (`core/services/{profiles,performance,lifetime,encounters,matchArchive}.ts`): one player's rank,
//! matches, form and lifetime, each shown as it arrives and kept for next time.

use crate::disk_cache::DiskCache;
use crate::files;
use crate::players::{Lines, Players, priority};
use crate::riot::RiotError;
use crate::saved::SavedViews;
use crate::time::Time;
use futures::StreamExt;
use futures::future::join_all;
use futures::stream::FuturesUnordered;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use sv_shared::career::*;
use sv_shared::live::{Rank, Ranks};
use sv_shared::matches::{Details, Outcome, Summary};
use sv_shared::plain_error::{NETWORK, riot_status_text};
use sv_shared::rounds::{Form, MatchAnalysis, PRIOR, PlayerMatch, Reason, RoundState, WinModel, analyze_match, fit_win_model, match_samples, summarize_form, win_prob};
use sv_shared::types::Catalog;

const FIRST_PAGE: usize = 15;
const PAGE: usize = 20;
const FORM_MATCHES: usize = 25;
const MAX_PAGES: usize = 50;
const ENCOUNTERS_FOR: i64 = 5 * 60_000;

pub fn plain(e: &RiotError) -> String {
    match e {
        RiotError::Http(s) | RiotError::Refused(s, _) => riot_status_text(*s),
        RiotError::NoAnswer(_) => NETWORK.into(),
        RiotError::Garbled => "Riot’s answer couldn’t be read. Try again in a minute.".into(),
        RiotError::Waiting(w) => w.clone(),
        RiotError::AccountChanged => "Account changed. Open it again.".into(),
    }
}

/// One older page.
#[derive(Clone, Debug, Default)]
pub struct Older {
    pub rows: Vec<CareerRow>,
    pub next: usize,
    pub done: bool,
    pub archived: bool,
    pub updates_read: usize,
}

/// A teammate you met in two or more of these matches.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mate {
    pub puuid: String,
    pub name: Option<(String, String)>,
    pub games: usize,
    pub wins: usize,
    pub rating: f64,
    pub swing: f64,
    pub trs: f64,
    pub praise: Vec<Reason>,
    pub blame: Vec<Reason>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FormMatch {
    pub row: CareerRow,
    pub rating: f64,
    pub swing: f64,
    pub trs: f64,
    pub top: Option<String>,
    pub worst: Option<String>,
}

/// The last 25 matches, round by round.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FormView {
    pub form: Form,
    pub mates: Vec<Mate>,
    pub matches: Vec<FormMatch>,
    /// How often these lobbies win after a first kill, after a plant, and with a full buy against an eco.
    pub model: [f64; 3],
}

/// What a teammate's round impact over shared games amounts to.
pub fn verdict(rating: f64) -> &'static str {
    match rating {
        1.15.. => "Carries you",
        1.05.. => "Pulls their weight",
        0.95.. => "Even",
        0.85.. => "Weak link",
        _ => "Costs you rounds",
    }
}

/// One match, for the scoreboard and its rounds.
#[derive(Clone, Debug)]
pub struct MatchView {
    pub d: Arc<Details>,
    pub map: String,
    pub analysis: Option<Arc<MatchAnalysis>>,
    /// In the order of the match.
    pub names: Vec<Option<(String, String)>>,
    pub agents: Vec<Option<(String, Option<String>)>>,
    pub ranks: Vec<Option<Rank>>,
    pub me: Option<usize>,
}

#[derive(Default)]
struct State {
    archive: HashMap<String, Vec<Kept>>,
    /// "name#tag" in lower case.
    seen: HashMap<String, String>,
    encounters: Option<(String, i64, Arc<HashMap<String, Encounter>>)>,
    model: Option<WinModel>,
}

pub struct CareerService {
    pub(crate) players: Arc<Players>,
    views: SavedViews,
    pub(crate) data: PathBuf,
    pub(crate) time: Arc<dyn Time>,
    catalog: Mutex<Arc<Catalog>>,
    s: Mutex<State>,
}

#[derive(Default)]
struct Builder {
    p: Profile,
    page: Option<Page>,
    ranked: Vec<Update>,
    /// `None`: not in it, or Riot doesn't have it.
    lines: HashMap<String, Option<Summary>>,
    failed: HashSet<String>,
    saved: Option<Profile>,
}

impl CareerService {
    pub fn new(players: Arc<Players>, data: PathBuf, index: Arc<DiskCache>, time: Arc<dyn Time>) -> Arc<Self> {
        Arc::new(Self { views: SavedViews::new(&data, index), players, data, time, catalog: Mutex::default(), s: Mutex::default() })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.s.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_catalog(&self, c: Arc<Catalog>) {
        *self.catalog.lock().unwrap_or_else(|e| e.into_inner()) = c;
    }

    pub(crate) fn catalog(&self) -> Arc<Catalog> {
        self.catalog.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn me(&self) -> Option<String> {
        self.players.session.snapshot().puuid
    }

    pub(crate) async fn saved<T: serde::de::DeserializeOwned + Send + 'static>(self: &Arc<Self>, group: &'static str, key: String) -> Option<T> {
        let s = self.clone();
        tokio::task::spawn_blocking(move || s.views.get(group, &key)).await.ok().flatten()
    }

    pub(crate) fn keep<T: Serialize + Send + 'static>(self: &Arc<Self>, group: &'static str, key: String, v: T) {
        let s = self.clone();
        tokio::task::spawn_blocking(move || s.views.keep(group, &key, &v));
    }

    // ---------- finding a player ----------

    fn remember(&self, puuid: &str, name: &(String, String)) {
        self.state().seen.insert(format!("{}#{}", name.0, name.1).to_lowercase(), puuid.into());
    }

    /// Name#Tag to a player. Riot has no lookup for it, so this goes through everyone seen, your friends, and the
    /// leaderboard's own search.
    pub async fn resolve(&self, query: &str) -> Result<String, String> {
        let q = query.trim();
        if q.len() == 36 && q.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Ok(q.to_lowercase());
        }
        let Some((name, tag)) = q.rsplit_once('#').filter(|(n, t)| !n.is_empty() && !t.is_empty()) else { return Err("Use Name#Tag".into()) };
        let key = q.to_lowercase();
        for (p, n) in self.players.known_names() {
            self.remember(&p, &n);
        }
        if let Some(p) = self.state().seen.get(&key) {
            return Ok(p.clone());
        }
        let session = &self.players.session;
        if let Some(f) = session.client_get("/chat/v4/friends").await {
            for x in f["friends"].as_array().into_iter().flatten() {
                if let (Some(p), Some(n), Some(t)) = (x["puuid"].as_str(), x["game_name"].as_str(), x["game_tag"].as_str()) {
                    self.remember(p, &(n.into(), t.into()));
                }
            }
            if let Some(p) = self.state().seen.get(&key) {
                return Ok(p.clone());
            }
        }
        let content = self.players.content();
        if let Some((act, _)) = content.act(self.time.wall_ms()) {
            let region = session.snapshot().region.unwrap_or("na".into());
            let find: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
            let path = format!("/mmr/v1/leaderboards/affinity/{region}/queue/competitive/season/{act}?startIndex=0&size=10&query={find}");
            let same = |a: &serde_json::Value, b: &str| a.as_str().is_some_and(|x| x.to_lowercase() == b.to_lowercase());
            if let Ok(j) = self.players.read(path, priority::LIST).await
                && let Some(p) =
                    j["Players"].as_array().into_iter().flatten().find(|x| same(&x["gameName"], name) && same(&x["tagLine"], tag)).and_then(|x| x["puuid"].as_str()).filter(|p| !p.is_empty())
            {
                return Ok(p.into());
            }
        }
        Err(format!("Can’t find {q}. Riot has no documented Name#Tag lookup; Awesome Valorant finds players you’ve played with, friends, and everyone on the leaderboard."))
    }

    // ---------- profile ----------

    /// One player and queue. Every request starts at once and shows as it answers: first what was saved, then the rank,
    /// the list, ranked matches from the updates alone, and each match when its details are in.
    pub async fn open(self: &Arc<Self>, who: &str, queue: &str, show: impl Fn(Profile) + Send + Sync) -> Result<(), String> {
        let players = &self.players;
        let generation = players.session.generation();
        let me = self.me();
        let is_me = me.as_deref() == Some(who);
        let key = format!("career|{}|{who}|{queue}", me.as_deref().unwrap_or_default());
        let saved: Option<Profile> = self.saved("Players", key.clone()).await;
        let b = Mutex::new(Builder { p: Profile { puuid: who.into(), is_me, ..Default::default() }, saved, ..Default::default() });
        let edit = |f: &mut dyn FnMut(&mut Builder)| {
            let p = {
                let mut b = b.lock().unwrap_or_else(|e| e.into_inner());
                f(&mut b);
                b.p.name = players.name(who).or(b.p.name.take());
                self.compose(&b, queue)
            };
            if players.session.generation() == generation {
                show(p);
            }
        };
        if b.lock().unwrap_or_else(|e| e.into_inner()).saved.is_some() {
            edit(&mut |_| {});
        }
        let line = async |id: String, prio: f64| {
            let got = players.lines(&id, prio).await;
            edit(&mut |b| match &got {
                Ok(l) => {
                    b.failed.remove(&id);
                    b.lines.insert(id.clone(), l.as_ref().and_then(|l| l.iter().find(|x| x.0 == who)).map(|x| x.1.clone()));
                }
                Err(_) => _ = b.failed.insert(id.clone()),
            });
        };
        let ranked_here = queue.is_empty() || queue == "competitive";
        let rank = async {
            let r = players.mmr(who, priority::RANK).await;
            if let Ok(j) = &r {
                let content = players.content();
                let act = content.act(self.time.wall_ms()).map(|a| a.0);
                let (tier, rr, place) = season_rank(j, act);
                let peak = if let Ranks::Done { peak, .. } = content.ranks(j, self.time.wall_ms()) { peak } else { None };
                edit(&mut |b| {
                    b.p.rank = Some(content.rank(tier).unwrap_or(Rank { tier: 0, name: "Unranked".into(), icon: None }));
                    (b.p.rr, b.p.peak, b.p.leaderboard) = (rr, peak.clone(), place);
                });
            }
            r.err()
        };
        let updates = async {
            let r = players.updates(who, 0, PAGE, priority::LIST).await;
            if let Ok(j) = &r {
                let l = parse_updates(j);
                edit(&mut |b| {
                    b.p.updates = l.clone();
                    b.p.updates_read = l.len();
                    if ranked_here {
                        b.ranked = l.clone();
                    }
                });
                // Riot's list decides the page; until it is here, the newest ranked ones can already be read.
                if ranked_here {
                    join_all(l.iter().take(5).enumerate().map(|(i, u)| line(u.match_id.clone(), priority::FIRST - i as f64 / 1000.0))).await;
                }
            }
            r.err()
        };
        let history = async {
            let r = players.history(who, 0, FIRST_PAGE, queue, priority::LIST).await;
            let Ok(j) = &r else { return r.err() };
            let page = history_page(j, 0, FIRST_PAGE);
            self.archive(who, j).await;
            edit(&mut |b| b.page = Some(page.clone()));
            let ids: Vec<String> = {
                let b = b.lock().unwrap_or_else(|e| e.into_inner());
                merge_sources(Some(&page), &b.ranked)
            };
            let dress = async {
                // How they looked in their newest match.
                if let Some(id) = ids.first().filter(|_| !is_me)
                    && let Ok(Some(d)) = players.details(id, priority::FIRST).await
                    && let Some(p) = d.players.iter().find(|p| p.subject == who)
                {
                    let (card, title) = self.look(p.card_id.as_deref(), p.title_id.as_deref());
                    edit(&mut |b| {
                        b.p.level = p.level.map(|l| l as i64);
                        (b.p.card, b.p.title) = (card.clone(), title.clone());
                        if let (None, Some(n)) = (&b.p.name, p.game_name.clone().filter(|n| !n.is_empty())) {
                            b.p.name = Some((n, p.tag_line.clone().unwrap_or_default()));
                        }
                    });
                }
            };
            let rows = join_all(ids.iter().enumerate().map(|(i, id)| line(id.clone(), if i < 5 { priority::FIRST } else { priority::ROW } - i as f64 / 1000.0)));
            tokio::join!(rows, dress);
            None
        };
        let name = async {
            players.wait_names(&[who.to_owned()], Duration::from_secs(5)).await;
            edit(&mut |_| {});
        };
        let own = async {
            if is_me && let Ok((j, _)) = players.session.loadout(who).await {
                let i = &j["Identity"];
                let (card, title) = self.look(i["PlayerCardID"].as_str(), i["PlayerTitleID"].as_str());
                edit(&mut |b| {
                    b.p.level = i["AccountLevel"].as_i64().filter(|l| *l > 0);
                    (b.p.card, b.p.title) = (card.clone(), title.clone());
                });
            }
        };
        let (rank, updates, history, (), ()) = tokio::join!(rank, updates, history, name, own);
        if players.session.generation() != generation {
            return Err(plain(&RiotError::AccountChanged));
        }
        let b = b.into_inner().unwrap_or_else(|e| e.into_inner());
        if b.page.is_none() && (updates.is_some() || !ranked_here) {
            return Err(history.or(rank).as_ref().map_or(NETWORK.into(), plain));
        }
        let mut p = self.compose(&b, queue);
        p.waiting = 0;
        p.missing = b.failed.len();
        p.saved_at = 0;
        // Riot's list may be short while this PC kept older ones.
        if p.done && p.next.is_some() {
            let oldest = p.rows.last().map_or(i64::MAX, |r| r.start);
            p.archived = !older_kept(&self.kept(who).await, oldest, queue, 1).is_empty();
            p.done = !p.archived;
        }
        show(p.clone());
        if history.is_none() {
            p.saved_at = self.time.wall_ms();
            self.keep("Players", key, p);
        }
        match history {
            Some(e) if b.page.is_none() => Err(plain(&e)),
            _ => Ok(()),
        }
    }

    /// The wide card and the title these ids stand for.
    fn look(&self, card: Option<&str>, title: Option<&str>) -> (Option<String>, Option<String>) {
        let c = self.catalog();
        let same = |id: &str, want: Option<&str>| want.is_some_and(|w| w.eq_ignore_ascii_case(id));
        (c.cards.iter().find(|x| same(&x.id, card)).and_then(|x| x.wide.clone()), c.titles.iter().find(|x| same(&x.id, title)).and_then(|x| x.text.clone()))
    }

    fn compose(&self, b: &Builder, queue: &str) -> Profile {
        let content = self.players.content();
        let mut p = b.p.clone();
        let ids = merge_sources(b.page.as_ref(), &b.ranked);
        let of = |id: &String| CareerRow::new(b.lines.get(id).and_then(Option::as_ref), b.ranked.iter().find(|u| u.match_id == *id), &content);
        p.rows = ids.iter().filter_map(of).collect();
        p.waiting = ids.iter().filter(|i| !b.lines.contains_key(*i) && !b.failed.contains(*i)).count();
        if let Some(page) = &b.page {
            (p.next, p.done) = (Some(page.next), page.done);
        }
        let Some(old) = &b.saved else { return p };
        // What was known fills the gaps until Riot has answered.
        p.name = p.name.or(old.name.clone());
        p.level = p.level.or(old.level);
        p.card = p.card.or(old.card.clone());
        p.title = p.title.or(old.title.clone());
        if p.rank.is_none() {
            (p.rank, p.rr, p.peak, p.leaderboard) = (old.rank.clone(), old.rr, old.peak.clone(), old.leaderboard);
        }
        if p.updates.is_empty() {
            (p.updates, p.updates_read) = (old.updates.clone(), old.updates_read);
        }
        let on = |r: &&CareerRow| ids.contains(&r.id);
        match &b.page {
            None => merge_rows(&mut p.rows, &old.rows),
            // The saved list joins up with Riot's: what lies below stays. Otherwise there could be others in between.
            Some(page) if old.rows.iter().any(|r| on(&r)) => {
                let end = page.ids.last().map_or(0, |x| x.1);
                let below: Vec<CareerRow> = old.rows.iter().filter(|r| on(r) || r.start < end).cloned().collect();
                merge_rows(&mut p.rows, &below);
                if old.next > p.next {
                    (p.next, p.done, p.archived) = (old.next, old.done, old.archived);
                }
            }
            Some(_) => {}
        }
        _ = queue;
        p.saved_at = old.saved_at;
        p
    }

    /// The matches below what is shown. What did arrive is kept, so asking again costs only the rest. `show` gets them as
    /// they come, from the top without a gap: a row that is there never moves for one above it.
    pub async fn more(self: &Arc<Self>, p: &Profile, queue: &str, show: impl Fn(Vec<CareerRow>) + Send + Sync) -> Result<Older, String> {
        let (who, generation) = (p.puuid.as_str(), self.players.session.generation());
        let oldest = p.rows.last().map_or(i64::MAX, |r| r.start);
        let start = p.next.unwrap_or(0);
        let mut out = Older { next: start, archived: p.archived, updates_read: p.updates_read, ..Default::default() };
        let ids = if p.archived {
            let l = older_kept(&self.kept(who).await, oldest, queue, PAGE + 1);
            out.done = l.len() <= PAGE;
            l.into_iter().take(PAGE).collect()
        } else {
            let j = self.players.history(who, start, PAGE, queue, priority::PAGE).await.map_err(|e| plain(&e))?;
            self.archive(who, &j).await;
            let page = history_page(&j, start, PAGE);
            out.next = page.next;
            if page.done {
                let end = page.ids.last().map_or(oldest, |x| x.1);
                out.archived = !older_kept(&self.kept(who).await, end, queue, 1).is_empty();
                out.done = !out.archived;
            }
            page.ids.into_iter().map(|x| x.0).collect::<Vec<_>>()
        };
        let content = self.players.content();
        let row = |id: &String, l: &Lines, updates: &[Update]| CareerRow::new(l.iter().find(|x| x.0 == who).map(|x| &x.1), updates.iter().find(|u| u.match_id == *id), &content);
        let here: Mutex<Vec<Option<Option<CareerRow>>>> = Mutex::new(vec![None; ids.len()]);
        let lines = join_all(ids.iter().enumerate().map(|(i, id)| {
            let (here, row, show) = (&here, &row, &show);
            async move {
                let l = self.players.lines(id, priority::PAGE - i as f64 / 10_000.0).await;
                let top = {
                    let mut h = here.lock().unwrap_or_else(|e| e.into_inner());
                    // One that failed leaves a gap: what is below it waits for the next try.
                    if let Ok(l) = &l {
                        h[i] = Some(l.as_ref().and_then(|l| row(id, l, &p.updates)));
                    }
                    h.iter().map_while(Option::as_ref).flatten().cloned().collect::<Vec<_>>()
                };
                if !top.is_empty() && self.players.session.generation() == generation {
                    show(top);
                }
                (id, l)
            }
        }))
        .await;
        let mut updates = p.updates.clone();
        let ranked: Vec<&String> = lines.iter().filter(|(_, l)| matches!(l, Ok(Some(l)) if l.first().is_some_and(|x| x.1.queue_id.as_deref() == Some("competitive")))).map(|x| x.0).collect();
        // RR has a list of its own: read further only while a match on this page has none.
        for _ in 0..3 {
            if ranked.iter().all(|id| updates.iter().any(|u| u.match_id == **id)) {
                break;
            }
            let Ok(j) = self.players.updates(who, out.updates_read, PAGE, priority::PAGE).await else { break };
            let l = parse_updates(&j);
            let n = l.len();
            out.updates_read += n;
            updates.extend(l);
            if n < PAGE {
                break;
            }
        }
        if self.players.session.generation() != generation {
            return Err(plain(&RiotError::AccountChanged));
        }
        if lines.iter().any(|(_, l)| l.is_err()) {
            return Err("Riot is busy. Trying again shortly.".into());
        }
        out.rows = lines.iter().filter_map(|(id, l)| row(id, l.as_ref().ok()?.as_ref()?, &updates)).collect();
        Ok(out)
    }

    // ---------- kept match ids ----------

    fn archive_file(&self, who: &str) -> PathBuf {
        let safe: String = who.to_lowercase().chars().filter(|c| c.is_ascii_hexdigit() || *c == '-').collect();
        self.data.join("match-archive").join(safe + ".json")
    }

    async fn kept(&self, who: &str) -> Vec<Kept> {
        if let Some(k) = self.state().archive.get(who) {
            return k.clone();
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct File {
            matches: Vec<Kept>,
        }
        let f = self.archive_file(who);
        let l = tokio::task::spawn_blocking(move || files::read_json::<File>(&f).ok().unwrap_or_default().matches).await.unwrap_or_default();
        self.state().archive.entry(who.into()).or_insert(l).clone()
    }

    /// Every match id Riot ever listed is kept: its own window is short.
    async fn archive(&self, who: &str, j: &serde_json::Value) {
        self.kept(who).await;
        let copy = {
            let mut s = self.state();
            let k = s.archive.entry(who.into()).or_default();
            if !keep_history(k, j) {
                return;
            }
            serde_json::json!({ "version": 1, "matches": k })
        };
        let f = self.archive_file(who);
        _ = tokio::task::spawn_blocking(move || {
            if let Err(e) = files::write_json(&f, &copy) {
                log::warn!("match list not kept: {e}");
            }
        })
        .await;
    }

    // ---------- one match ----------

    pub async fn match_view(&self, id: &str) -> Result<MatchView, String> {
        let d = self.players.details(id, priority::OPEN).await.map_err(|e| plain(&e))?.ok_or("Riot doesn’t have this match’s details.")?;
        let ids: Vec<String> = d.players.iter().map(|p| p.subject.clone()).collect();
        self.players.wait_names(&ids, Duration::from_secs(3)).await;
        let model = self.state().model.unwrap_or(PRIOR);
        let copy = d.clone();
        let analysis = tokio::task::spawn_blocking(move || analyze_match(&copy, &model).map(Arc::new)).await.ok().flatten();
        let content = self.players.content();
        let name = |p: &sv_shared::matches::Player| self.players.name(&p.subject).or_else(|| Some((p.game_name.clone().filter(|n| !n.is_empty())?, p.tag_line.clone().unwrap_or_default())));
        let names: Vec<_> = d.players.iter().map(name).collect();
        for (p, n) in d.players.iter().zip(&names) {
            if let Some(n) = n {
                self.remember(&p.subject, n);
            }
        }
        let me = self.me();
        Ok(MatchView {
            map: d.map_id.as_deref().and_then(|m| content.map(m)).map_or("Unknown map".into(), |m| m.name),
            analysis,
            names,
            agents: d.players.iter().map(|p| p.character_id.as_ref().and_then(|c| content.agent(&serde_json::Value::String(c.clone())))).collect(),
            ranks: d.players.iter().map(|p| content.rank(p.tier.unwrap_or(0.0) as i64).filter(|r| r.tier > 2)).collect(),
            me: d.players.iter().position(|p| Some(&p.subject) == me.as_ref()),
            d,
        })
    }

    // ---------- form ----------

    /// The last 25 competitive matches replayed, with the round model refitted on them.
    pub async fn form(self: &Arc<Self>, who: &str, show: impl Fn(FormView)) -> Result<(), String> {
        let key = format!("form|{who}");
        if let Some(v) = self.saved("Players", key.clone()).await {
            show(v);
        }
        let list = async |queue| Ok::<_, String>(history_page(&*self.players.history(who, 0, FORM_MATCHES, queue, priority::LIST).await.map_err(|e| plain(&e))?, 0, FORM_MATCHES).ids);
        let mut ids = list("competitive").await?;
        if ids.len() < 3 {
            // Nothing ranked yet: any mode with rounds.
            ids = list("").await?;
        }
        let mut jobs: FuturesUnordered<_> = ids.iter().map(|(id, _)| self.players.details(id, priority::VIEW)).collect();
        let mut all: Vec<Arc<Details>> = Vec::new();
        let mut failed = None;
        while let Some(d) = jobs.next().await {
            match d {
                Ok(Some(d)) if d.rounds.is_some() => all.push(d),
                Ok(_) => {}
                Err(e) => failed = Some(e),
            }
        }
        if let (true, Some(e)) = (all.is_empty(), failed) {
            return Err(plain(&e));
        }
        all.sort_by_key(|d| std::cmp::Reverse(d.start_time));
        let is_me = self.me().as_deref() == Some(who);
        let (me, content) = (who.to_owned(), self.players.content());
        let (mut v, model) = tokio::task::spawn_blocking(move || replay(&all, &me, &content)).await.map_err(|e| e.to_string())?;
        if is_me {
            self.state().model = Some(model);
        }
        let mates: Vec<String> = v.mates.iter().map(|m| m.puuid.clone()).collect();
        self.players.wait_names(&mates, Duration::from_secs(3)).await;
        for m in &mut v.mates {
            m.name = self.players.name(&m.puuid).or(m.name.take());
        }
        show(v.clone());
        self.keep("Players", key, v);
        Ok(())
    }

    // ---------- lifetime ----------

    /// Everything Riot has: every competitive update, every match id, and the details of the newest `count`.
    pub async fn lifetime(self: &Arc<Self>, who: &str, count: usize, show: impl Fn(Lifetime)) -> Result<(), String> {
        let key = format!("lifetime|{who}");
        if count <= PAGE
            && let Some(v) = self.saved("Players", key.clone()).await
        {
            show(v);
        }
        let updates = async {
            let mut all = Vec::new();
            for i in 0..MAX_PAGES {
                let l = parse_updates(&*self.players.updates(who, i * PAGE, PAGE, priority::LIST).await?);
                let last = l.len() < PAGE;
                all.extend(l);
                if last {
                    break;
                }
            }
            Ok::<_, RiotError>(all)
        };
        let ids = async {
            let mut all: Vec<String> = Vec::new();
            for i in 0..MAX_PAGES {
                let j = self.players.history(who, i * PAGE, PAGE, "", priority::LIST).await?;
                self.archive(who, &j).await;
                let p = history_page(&j, i * PAGE, PAGE);
                all.extend(p.ids.into_iter().map(|x| x.0));
                if p.done {
                    break;
                }
            }
            let mut seen = HashSet::new();
            all.retain(|i| seen.insert(i.clone()));
            Ok::<_, RiotError>(all)
        };
        let (updates, ids) = tokio::join!(updates, ids);
        let (updates, ids) = (updates.map_err(|e| plain(&e))?, ids.map_err(|e| plain(&e))?);
        let got = join_all(ids.iter().take(count).map(|id| self.players.lines(id, priority::VIEW))).await;
        let content = self.players.content();
        let row = |l: &Result<Option<crate::players::Lines>, RiotError>| {
            let s = &l.as_ref().ok()?.as_ref()?.iter().find(|x| x.0 == who)?.1;
            CareerRow::new(Some(s), updates.iter().find(|u| u.match_id == s.match_id), &content)
        };
        let v = lifetime(got.iter().filter_map(row).collect(), &updates, ids.len(), count.min(ids.len()), &content, self.time.wall_ms());
        show(v.clone());
        if count <= PAGE {
            self.keep("Players", key, v);
        }
        Ok(())
    }

    // ---------- met before ----------

    /// Everyone in the matches kept on this PC. Riot isn't asked.
    pub async fn encounters(self: &Arc<Self>) -> Arc<HashMap<String, Encounter>> {
        let Some(me) = self.me() else { return Arc::default() };
        let now = self.time.wall_ms();
        if let Some((who, at, e)) = &self.state().encounters
            && *who == me
            && crate::time::age(now, *at) < ENCOUNTERS_FOR
        {
            return e.clone();
        }
        let (dir, file, owner) = (self.data.join("matches"), self.data.join("encounters-v1.json"), me.clone());
        let e = tokio::task::spawn_blocking(move || read_encounters(&dir, &file, &owner)).await.map(Arc::new).unwrap_or_default();
        self.state().encounters = Some((me, now, e.clone()));
        e
    }

    pub async fn recent_players(self: &Arc<Self>) -> Vec<(Encounter, Option<(String, String)>)> {
        let mut l: Vec<Encounter> = self.encounters().await.values().filter(|e| e.with + e.against >= 2).cloned().collect();
        l.sort_by_key(|e| std::cmp::Reverse(e.last_at));
        l.truncate(40);
        let ids: Vec<String> = l.iter().map(|e| e.puuid.clone()).collect();
        self.players.wait_names(&ids, Duration::from_secs(3)).await;
        l.into_iter().map(|e| (self.players.name(&e.puuid), e)).map(|(n, e)| (e, n)).collect()
    }
}

/// Finished matches never change, so only new files are read.
fn read_encounters(dir: &std::path::Path, file: &std::path::Path, me: &str) -> HashMap<String, Encounter> {
    #[derive(Default, Serialize, Deserialize)]
    #[serde(default)]
    struct Snapshot {
        owner: String,
        files: HashSet<String>,
        entries: Vec<Encounter>,
    }
    let present: HashSet<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".v2.json")).collect();
    let mut old: Snapshot = files::read_json(file).ok().unwrap_or_default();
    if old.owner != me || !old.files.is_subset(&present) {
        old = Snapshot::default();
    }
    let mut all: HashMap<String, Encounter> = old.entries.into_iter().map(|e| (e.puuid.clone(), e)).collect();
    let new: Vec<&String> = present.difference(&old.files).collect();
    let mut read = old.files.clone();
    for f in &new {
        if let Some(d) = files::read_json::<Details>(&dir.join(f)).ok() {
            add_encounters(&mut all, &d, me);
            read.insert((*f).clone());
        }
    }
    if !new.is_empty() {
        _ = files::write_json(file, &Snapshot { owner: me.into(), files: read, entries: all.values().cloned().collect() }).inspect_err(|e| log::warn!("met-before list not saved: {e}"));
    }
    all
}

fn replay(all: &[Arc<Details>], me: &str, content: &sv_shared::live::Names) -> (FormView, WinModel) {
    let samples: Vec<_> = all.iter().flat_map(|d| match_samples(d, &PRIOR)).collect();
    let model = fit_win_model(&samples, &PRIOR, 25.0);
    let mut mine: Vec<PlayerMatch> = Vec::new();
    let mut mates: Vec<(String, Option<(String, String)>, Vec<PlayerMatch>, usize)> = Vec::new();
    let mut matches = Vec::new();
    for d in all {
        let Some(a) = analyze_match(d, &model) else { continue };
        let Some(i) = d.players.iter().position(|p| p.subject == me) else { continue };
        let own = a.players[i].clone();
        if let Some(row) = d.summary(me).and_then(|s| CareerRow::new(Some(&s), None, content)) {
            matches.push(FormMatch { rating: own.rating, swing: own.swing, trs: own.trs, top: own.praise.first().map(|r| r.text.clone()), worst: own.blame.first().map(|r| r.text.clone()), row });
        }
        let won = d.teams.iter().any(|t| t.team_id == own.team && t.won);
        for m in a.players.into_iter().filter(|m| m.p != i && m.team == own.team) {
            let p = &d.players[m.p];
            match mates.iter_mut().find(|x| x.0 == p.subject) {
                Some(x) => {
                    x.2.push(m);
                    x.3 += usize::from(won);
                }
                None => mates.push((p.subject.clone(), p.game_name.clone().filter(|n| !n.is_empty()).map(|n| (n, p.tag_line.clone().unwrap_or_default())), vec![m], usize::from(won))),
            }
        }
        mine.push(own);
    }
    let mut mates: Vec<Mate> = mates
        .into_iter()
        .filter(|m| m.2.len() >= 2)
        .filter_map(|(puuid, name, lines, wins)| {
            let f = summarize_form(&lines)?;
            Some(Mate {
                puuid,
                name,
                games: lines.len(),
                wins,
                rating: f.rating,
                swing: f.swing,
                trs: f.trs,
                praise: f.strengths.into_iter().take(3).collect(),
                blame: f.weaknesses.into_iter().take(3).collect(),
            })
        })
        .collect();
    mates.sort_by(|a, b| b.swing.total_cmp(&a.swing));
    let p = |att, def, planted, econ| win_prob(&RoundState { att, def, planted, econ }, &model);
    let mut form = summarize_form(&mine).unwrap_or_default();
    form.strengths.truncate(6);
    form.weaknesses.truncate(6);
    (FormView { form, mates, matches, model: [f64::midpoint(p(5, 4, false, 0.0), 1.0 - p(4, 5, false, 0.0)), p(5, 5, true, 0.0), p(5, 5, false, 3.9f64.ln())] }, model)
}

/// Won or lost, for colouring.
pub fn is_win(r: &CareerRow) -> Option<bool> {
    match r.result()? {
        Outcome::Won => Some(true),
        Outcome::Lost => Some(false),
        _ => None,
    }
}
