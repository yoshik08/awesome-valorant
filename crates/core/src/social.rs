//! The party (`core/services/party.ts`) and the hub's friends and leaderboard (`core/services/hub.ts`). Every change is a
//! button someone pressed, sent once.

use crate::career::plain;
use crate::catalog::CatalogService;
use crate::files;
use crate::http::Method;
use crate::players::Players;
use crate::riot::{RiotError, Session};
use base64::Engine;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sv_shared::dates::parse_time;
use sv_shared::social::*;

fn encoded(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { out.push(b as char) } else { out += &format!("%{b:02X}") }
    }
    out
}

pub struct SocialService {
    session: Arc<Session>,
    players: Arc<Players>,
    catalogs: Arc<CatalogService>,
    watch_file: PathBuf,
    watched: Mutex<Option<HashSet<String>>>,
    seen: Mutex<HashMap<String, Option<String>>>,
}

/// One page of the leaderboard.
#[derive(Clone, Debug, Default)]
pub struct LeaderPage {
    pub act: String,
    pub region: String,
    pub total: Option<i64>,
    pub players: Vec<Ranked>,
}

impl SocialService {
    pub fn new(session: Arc<Session>, players: Arc<Players>, catalogs: Arc<CatalogService>, watch_file: PathBuf) -> Self {
        Self { session, players, catalogs, watch_file, watched: Mutex::default(), seen: Mutex::default() }
    }

    fn me(&self) -> Result<String, String> {
        self.session.snapshot().puuid.ok_or_else(|| "Start the Riot Client or sign in first".into())
    }

    /// `None`: no party, which is also what a closed game looks like.
    pub async fn party(&self) -> Result<Option<Party>, String> {
        let me = self.me()?;
        let Some(p) = self.session.glz(&me, format!("/parties/v1/players/{me}")).await.map_err(|e| plain(&e))? else { return Ok(None) };
        let Some(id) = p["CurrentPartyID"].as_str().filter(|i| !i.is_empty()) else { return Ok(None) };
        let Some(j) = self.session.glz(&me, format!("/parties/v1/parties/{id}")).await.map_err(|e| plain(&e))? else { return Ok(None) };
        let party = Party::read(id, &j, &me);
        let who: Vec<String> = party.members.iter().map(|m| m.puuid.clone()).collect();
        self.players.want_names(who.iter().map(String::as_str));
        self.players.wait_names(&who, Duration::from_millis(2500)).await;
        Ok(Some(party))
    }

    pub async fn act(&self, party: &str, a: &PartyAction) -> Result<(), String> {
        let me = self.me()?;
        let (post, path, body) = request_for(a, party, &me, &encoded)?;
        match self.session.glz_send(&me, if post { Method::Post } else { Method::Delete }, &path, body).await {
            Ok(_) => Ok(()),
            Err(RiotError::Refused(s, said)) => Err(party_refusal(a, s, &said)),
            Err(RiotError::Http(s)) => Err(party_refusal(a, s, "")),
            Err(e) => Err(plain(&e)),
        }
    }

    // ---------- friends ----------

    /// From the Riot Client on this PC; only it knows.
    pub async fn friends(&self) -> Result<Friends, String> {
        let (f, p, r) = tokio::join!(self.session.client_get("/chat/v4/friends"), self.session.client_get("/chat/v4/presences"), self.session.client_get("/chat/v4/friendrequests"));
        let decode = |s: &str| base64::engine::general_purpose::STANDARD.decode(s).ok();
        read_friends(&f.unwrap_or_default(), &p.unwrap_or_default(), &r.unwrap_or_default(), decode).ok_or_else(|| "The friends list didn’t load. Try again in a moment.".into())
    }

    pub async fn send_request(&self, who: &str) -> Result<(), String> {
        let (name, tag) = split_riot_id(who).ok_or("Use Name#Tag")?;
        self.session
            .client_send(Method::Post, "/chat/v4/friendrequests", json!({ "game_name": name, "game_tag": tag }))
            .await
            .map_err(|s| if s == 404 { format!("Nobody is called {name}#{tag}.") } else { "The Riot Client didn’t take that request. Try again in a moment.".into() })
    }

    pub async fn cancel_request(&self, who: &str) -> Result<(), String> {
        self.session.client_send(Method::Delete, "/chat/v4/friendrequests", json!({ "puuid": who })).await.map_err(|_| "The Riot Client didn’t take that back. Try again in a moment.".into())
    }

    /// Friends you get a notification for (`friend-watch.json`).
    pub fn watched(&self) -> HashSet<String> {
        let mut w = self.watched.lock().unwrap_or_else(|e| e.into_inner());
        w.get_or_insert_with(|| files::read_json(&self.watch_file).ok().unwrap_or_default()).clone()
    }

    pub fn set_watched(&self, who: &str, on: bool) -> Result<HashSet<String>, String> {
        let mut now = self.watched();
        if on {
            now.insert(who.into())
        } else {
            now.remove(who)
        };
        let mut list: Vec<&String> = now.iter().collect();
        list.sort();
        files::write_json(&self.watch_file, &list).map_err(|e| format!("Not saved: {e}"))?;
        *self.watched.lock().unwrap_or_else(|e| e.into_inner()) = Some(now.clone());
        Ok(now)
    }

    /// One look at the friends you watch: what is worth a notification.
    pub async fn news(&self) -> Vec<String> {
        let watched = self.watched();
        if watched.is_empty() || !self.session.snapshot().riot_client_up {
            return Vec::new();
        }
        let Ok(f) = self.friends().await else { return Vec::new() };
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let out = friend_news(&seen, &f.friends, &watched);
        *seen = f.friends.into_iter().map(|f| (f.puuid, f.status.filter(|_| f.online))).collect();
        out
    }

    // ---------- leaderboard and the game's own lists ----------

    pub async fn browse(&self) -> Value {
        let c = self.catalogs.clone();
        tokio::task::spawn_blocking(move || c.browse()).await.unwrap_or_default()
    }

    /// Acts that have begun, newest first: (id, name, start).
    pub fn acts(browse: &Value, now: i64) -> Vec<(String, String, i64)> {
        let one = |s: &Value| Some((s["id"].as_str()?.to_owned(), s["title"].as_str().filter(|t| !t.is_empty()).or(s["name"].as_str())?.to_owned(), parse_time(s["start"].as_str()?)?));
        let mut l: Vec<_> = browse["seasons"].as_array().into_iter().flatten().filter(|s| s["type"] == "Act").filter_map(one).filter(|a| a.2 <= now).collect();
        l.sort_by_key(|a| std::cmp::Reverse(a.2));
        l
    }

    pub async fn leaderboard(&self, act: &str, start: usize, search: &str) -> Result<LeaderPage, String> {
        let me = self.me()?;
        let region = self.session.snapshot().region.unwrap_or("na".into());
        let query = if search.is_empty() { String::new() } else { format!("&query={}", encoded(search)) };
        let start = if search.is_empty() { start } else { 0 };
        let j = self.session.pd_get(&me, &format!("/mmr/v1/leaderboards/affinity/{region}/queue/competitive/season/{act}?startIndex={start}&size=50{query}"), 0.0).await.map_err(|e| plain(&e))?;
        let (total, players) = read_leaderboard(&j);
        Ok(LeaderPage { act: act.into(), region, total, players })
    }
}
