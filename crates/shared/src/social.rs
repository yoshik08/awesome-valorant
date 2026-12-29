//! The party, friends and the leaderboard as Riot answers them (`shared/party.ts`, `core/services/party.ts`,
//! `core/services/hub.ts`). Pure.

use crate::format::locale_compare;
use crate::live::queue_name;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn number(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite()).unwrap_or(0.0)
}
fn positive(v: &Value) -> Option<i64> {
    Some(number(v) as i64).filter(|n| *n > 0)
}

// ---------- party ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub puuid: String,
    pub card: String,
    pub level: Option<i64>,
    pub tier: i64,
    pub is_owner: bool,
    pub is_ready: bool,
    pub is_me: bool,
    /// (server, ms)
    pub pings: Vec<(String, i64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Party {
    pub party_id: String,
    pub state: Option<String>,
    pub queue_id: Option<String>,
    pub eligible_queues: Vec<String>,
    /// OPEN or CLOSED
    pub accessibility: Option<String>,
    pub invite_code: Option<String>,
    pub preferred_pods: Vec<String>,
    /// How much less RR everyone earns and loses, 0 to 1.
    pub rr_penalty: Option<f64>,
    pub is_owner: bool,
    pub members: Vec<Member>,
    /// (request, how many players)
    pub requests: Vec<(String, usize)>,
}

impl Party {
    pub fn read(id: &str, j: &Value, me: &str) -> Self {
        let m = &j["MatchmakingData"];
        let texts = |v: &Value| list(v).iter().filter_map(text).collect::<Vec<_>>();
        let members: Vec<Member> = list(&j["Members"])
            .iter()
            .map(|p| {
                let puuid = text(&p["Subject"]).unwrap_or_default();
                Member {
                    is_me: puuid == me,
                    card: text(&p["PlayerIdentity"]["PlayerCardID"]).unwrap_or_default().to_lowercase(),
                    level: positive(&p["PlayerIdentity"]["AccountLevel"]),
                    tier: number(&p["CompetitiveTier"]) as i64,
                    is_owner: p["IsOwner"] == true,
                    is_ready: p["IsReady"] == true,
                    pings: list(&p["Pings"]).iter().map(|x| (text(&x["GamePodID"]).unwrap_or_default(), number(&x["Ping"]) as i64)).collect(),
                    puuid,
                }
            })
            .collect();
        Self {
            party_id: id.into(),
            state: text(&j["State"]),
            queue_id: m["QueueID"].as_str().map(str::to_owned),
            eligible_queues: texts(&j["EligibleQueues"]),
            accessibility: text(&j["Accessibility"]).filter(|a| a == "OPEN" || a == "CLOSED"),
            invite_code: text(&j["InviteCode"]),
            preferred_pods: texts(&m["PreferredGamePods"]),
            // Riot's scale isn't documented: above 1 it is read as a percentage.
            rr_penalty: m["SkillDisparityRRPenalty"].as_f64().map(|v| if v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 1.0)).filter(|v| *v > 0.0),
            is_owner: members.iter().any(|m| m.is_me && m.is_owner),
            requests: list(&j["Requests"]).iter().map(|r| (text(&r["ID"]).unwrap_or_default(), list(&r["Subjects"]).len())).collect(),
            members,
        }
    }
    pub fn is_queueing(&self) -> bool {
        self.state.as_deref() == Some("MATCHMAKING")
    }
}

/// "Name#TAG" in its two halves.
pub fn split_riot_id(s: &str) -> Option<(&str, &str)> {
    s.trim().rsplit_once('#').filter(|(n, t)| !n.is_empty() && !t.is_empty())
}

/// What a button in the party does, as the documented request for it. Nothing here is guessed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartyAction {
    Queue(String),
    Start,
    Stop,
    Open(bool),
    MakeCode,
    DropCode,
    JoinCode(String),
    Invite(String),
    Decline(String),
    Kick(String),
    Leave,
    Ready(bool),
    RefreshPings,
}

/// (POST or DELETE, path, body)
pub fn request_for(a: &PartyAction, party: &str, me: &str, enc: &dyn Fn(&str) -> String) -> Result<(bool, String, Value), String> {
    use serde_json::json;
    let p = |rest: String| format!("/parties/v1/parties/{party}{rest}");
    let none = json!({});
    Ok(match a {
        PartyAction::Queue(q) => (true, p("/queue".into()), json!({ "queueId": q })),
        PartyAction::Start => (true, p("/matchmaking/join".into()), none),
        PartyAction::Stop => (true, p("/matchmaking/leave".into()), none),
        PartyAction::Open(on) => (true, p("/accessibility".into()), json!({ "accessibility": if *on { "OPEN" } else { "CLOSED" } })),
        PartyAction::MakeCode => (true, p("/invitecode".into()), none),
        PartyAction::DropCode => (false, p("/invitecode".into()), none),
        PartyAction::JoinCode(c) => (true, format!("/parties/v1/players/joinbycode/{}", enc(c.trim())), none),
        PartyAction::Invite(who) => {
            let (n, t) = split_riot_id(who).ok_or("Use Name#Tag")?;
            (true, p(format!("/invites/name/{}/tag/{}", enc(n), enc(t))), none)
        }
        PartyAction::Decline(id) => (true, p(format!("/request/{}/decline", enc(id))), none),
        PartyAction::Kick(who) => (false, format!("/parties/v1/players/{}", enc(who)), none),
        PartyAction::Leave => (false, format!("/parties/v1/players/{}", enc(me)), none),
        PartyAction::Ready(on) => (true, p(format!("/members/{me}/setReady")), json!({ "ready": on })),
        PartyAction::RefreshPings => (true, p(format!("/members/{me}/refreshPings")), none),
    })
}

/// Riot's refusal as a sentence.
pub fn party_refusal(a: &PartyAction, status: u16, said: &str) -> String {
    match (a, status) {
        (PartyAction::JoinCode(c), 400 | 404) => format!("No party uses the code {}. Codes stop working when the owner disables them.", c.trim().to_uppercase()),
        (PartyAction::Invite(who), 404) => format!("Couldn’t invite {}: no online player with that Name#Tag.", who.trim()),
        (PartyAction::Start, 400) if said.is_empty() => "Can’t start the queue. Check that everyone is ready and the queue is open to this party.".into(),
        (PartyAction::Start, 400) => format!("Can’t start the queue: {said}"),
        _ if said.is_empty() => format!("Riot refused that (HTTP {status})."),
        _ => format!("Riot refused that ({status}): {said}"),
    }
}

// ---------- friends ----------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Valorant,
    /// Riot's phone app.
    Mobile,
    /// The Riot Client, or another Riot game.
    Client,
    #[default]
    Offline,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Friend {
    pub puuid: String,
    pub name: String,
    pub tag: String,
    pub online: bool,
    pub away: bool,
    pub status: Option<String>,
    pub platform: Platform,
    pub party_size: Option<i64>,
    pub level: Option<i64>,
    pub tier: Option<i64>,
    pub note: Option<String>,
    pub last_online: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FriendRequest {
    pub puuid: String,
    pub name: String,
    pub tag: String,
    pub incoming: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Friends {
    pub friends: Vec<Friend>,
    pub requests: Vec<FriendRequest>,
}

/// What is read from a Valorant presence: Riot's nested form, or the old flat one.
struct Presence {
    state: String,
    queue: String,
    party_state: Option<String>,
    size: Option<i64>,
    score: (i64, i64),
    level: Option<i64>,
    tier: Option<i64>,
    idle: bool,
}

impl Presence {
    fn read(p: &Value) -> Self {
        let (m, pa, pl) = (&p["matchPresenceData"], &p["partyPresenceData"], &p["playerPresenceData"]);
        let word = |l: &[&Value]| l.iter().find_map(|v| v.as_str()).unwrap_or_default().to_owned();
        let some = |l: [&Value; 2]| l.into_iter().map(|v| number(v) as i64).find(|n| *n != 0);
        let first = |k: &str| number(if pa[k].is_null() { &p[k] } else { &pa[k] }) as i64;
        Self {
            state: word(&[&m["sessionLoopState"], &pa["partyOwnerSessionLoopState"], &p["sessionLoopState"]]),
            queue: word(&[&m["queueId"], &p["queueId"]]),
            party_state: [&pa["partyState"], &p["partyState"]].into_iter().find_map(text),
            size: some([&pa["partySize"], &p["partySize"]]),
            score: (first("partyOwnerMatchScoreAllyTeam"), first("partyOwnerMatchScoreEnemyTeam")),
            level: some([&pl["accountLevel"], &p["accountLevel"]]),
            tier: some([&pl["competitiveTier"], &p["competitiveTier"]]),
            idle: p["isIdle"] == true,
        }
    }

    fn status(&self) -> Option<String> {
        let queue = if self.queue.is_empty() { String::new() } else { format!(" · {}", queue_name(&self.queue)) };
        Some(match self.state.as_str() {
            "INGAME" => format!("In game{queue} {}–{}", self.score.0, self.score.1),
            "PREGAME" => format!("Agent select{queue}"),
            _ if self.party_state.as_deref() == Some("MATCHMAKING") => format!("In queue{queue}"),
            "MENUS" => if self.idle { "Away" } else { "In menus" }.into(),
            "" => return None,
            s => s.into(),
        })
    }
}

fn is_mobile(x: &Value) -> bool {
    let has = |k: &str, test: &dyn Fn(&str) -> bool| x[k].as_str().is_some_and(|s| test(&s.to_lowercase()));
    x["state"] == "mobile"
        || has("product", &|s| s.contains("mobile"))
        || has("platform", &|s| ["ios", "android", "mobile"].iter().any(|p| s.starts_with(p)))
        || has("resource", &|s| s.contains("mobile"))
}

/// The Riot Client's friends list, everyone's presences and the open requests. `decode` is base64.
///
/// A friend can be online in several places; Valorant wins, then the PC. Nothing but Valorant says what they are doing:
/// the client names games people don't play.
pub fn read_friends(friends: &Value, presences: &Value, requests: &Value, decode: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Friends> {
    let all = friends["friends"].as_array()?;
    let mut by: HashMap<&str, Vec<&Value>> = HashMap::new();
    for p in list(&presences["presences"]).iter().filter(|p| p["state"] != "offline") {
        if let Some(who) = p["puuid"].as_str() {
            by.entry(who).or_default().push(p);
        }
    }
    let one = |f: &Value| {
        let puuid = text(&f["puuid"])?;
        let live = by.get(puuid.as_str()).cloned().unwrap_or_default();
        let base = Friend {
            name: text(&f["game_name"]).unwrap_or_default(),
            tag: text(&f["game_tag"]).unwrap_or_default(),
            note: text(&f["note"]),
            last_online: positive(&f["last_online_ts"]),
            puuid,
            ..Default::default()
        };
        let valorant = live.iter().find(|x| x["product"] == "valorant" && !is_mobile(x));
        let Some(pick) = valorant.or_else(|| live.iter().find(|x| !is_mobile(x))).or(live.first()) else { return Some(base) };
        let mobile = valorant.is_none() && is_mobile(pick);
        let p: Option<Presence> = valorant.and_then(|v| serde_json::from_slice::<Value>(&decode(v["private"].as_str()?)?).ok()).filter(Value::is_object).as_ref().map(Presence::read);
        let status = match &p {
            Some(p) => p.status(),
            None if mobile => Some("On Riot Mobile".into()),
            None if valorant.is_none() && pick["state"] == "away" => Some("Away".into()),
            None => None,
        };
        Some(Friend {
            online: true,
            away: pick["state"] == "away",
            status: Some(status.unwrap_or("Online".into())),
            platform: if valorant.is_some() {
                Platform::Valorant
            } else if mobile {
                Platform::Mobile
            } else {
                Platform::Client
            },
            party_size: p.as_ref().and_then(|p| p.size),
            level: p.as_ref().and_then(|p| p.level),
            tier: p.as_ref().and_then(|p| p.tier),
            ..base
        })
    };
    let mut out: Vec<Friend> = all.iter().filter_map(one).collect();
    out.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| locale_compare(&a.name, &b.name)));
    let ask = |r: &Value| {
        Some(FriendRequest { puuid: text(&r["puuid"])?, name: text(&r["game_name"]).unwrap_or_default(), tag: text(&r["game_tag"]).unwrap_or_default(), incoming: r["subscription"] == "pending_in" })
    };
    Some(Friends { friends: out, requests: list(&requests["requests"]).iter().filter_map(ask).collect() })
}

/// What changed with the friends you watch since `before` (their status then; none: offline). The first look says
/// nothing.
pub fn friend_news(before: &HashMap<String, Option<String>>, now: &[Friend], watched: &HashSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    for f in now.iter().filter(|f| watched.contains(&f.puuid)) {
        let Some(was) = before.get(&f.puuid) else { continue };
        match (was, f.status.as_deref().filter(|_| f.online)) {
            (None, Some(s)) => out.push(format!("{} is online{}", f.name, if s == "Online" { String::new() } else { format!(" ({s})") })),
            (Some(w), Some(s)) if w.starts_with("In game") && !s.starts_with("In game") => out.push(format!(
                "{} finished a match{}",
                f.name,
                w.get("In game ".len()..).map(|r| r.trim_start_matches("· ").trim()).filter(|r| !r.is_empty()).map(|r| format!(" ({r})")).unwrap_or_default()
            )),
            _ => {}
        }
    }
    out
}

// ---------- the leaderboard ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ranked {
    pub rank: i64,
    pub name: String,
    pub tag: String,
    pub rr: i64,
    pub wins: i64,
    pub tier: i64,
    pub anonymized: bool,
    pub card: String,
}

pub fn read_leaderboard(j: &Value) -> (Option<i64>, Vec<Ranked>) {
    let one = |p: &Value| {
        let hidden = p["IsAnonymized"] == true;
        let shown = |k: &str| text(&p[k]).filter(|_| !hidden).unwrap_or_default();
        Ranked {
            rank: number(&p["leaderboardRank"]) as i64,
            name: if hidden { "Secret Agent".into() } else { shown("gameName") },
            tag: shown("tagLine"),
            rr: number(&p["rankedRating"]) as i64,
            wins: number(&p["numberOfWins"]) as i64,
            tier: number(&p["competitiveTier"]) as i64,
            anonymized: hidden,
            card: text(&p["PlayerCardID"]).unwrap_or_default().to_lowercase(),
        }
    };
    (positive(&j["totalPlayers"]), list(&j["Players"]).iter().map(one).collect())
}

/// Game text carries tags like `<whitebold>Wingman</>`: only the words.
pub fn plain_text(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tag = rest[i + 1..].trim_start_matches('/');
        match tag.find('>').filter(|e| tag[..*e].bytes().all(|c| c.is_ascii_alphabetic())) {
            Some(e) => rest = &tag[e + 1..],
            None => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(presences: Value) -> Friend {
        let plain = |s: &str| Some(s.as_bytes().to_vec());
        read_friends(&json!({ "friends": [{ "puuid": "a", "game_name": "A", "game_tag": "1", "last_online_ts": 5 }] }), &json!({ "presences": presences }), &Value::Null, plain).unwrap().friends[0]
            .clone()
    }

    #[test]
    fn valorant_wins_over_the_client_and_the_client_over_the_phone() {
        let private = json!({ "matchPresenceData": { "sessionLoopState": "INGAME", "queueId": "competitive" }, "partyPresenceData": { "partySize": 3, "partyOwnerMatchScoreAllyTeam": 7 }, "partyOwnerMatchScoreEnemyTeam": 4, "competitiveTier": 21 }).to_string();
        let f = read(json!([{ "puuid": "a", "state": "chat", "product": "riot_client" }, { "puuid": "a", "state": "dnd", "product": "valorant", "private": private }]));
        assert_eq!((f.platform, f.status.as_deref(), f.party_size, f.tier), (Platform::Valorant, Some("In game · Competitive 7–4"), Some(3), Some(21)));
        let f = read(json!([{ "puuid": "a", "state": "mobile" }, { "puuid": "a", "state": "away", "product": "league_of_legends" }]));
        assert_eq!((f.platform, f.status.as_deref()), (Platform::Client, Some("Away")));
        assert_eq!(read(json!([{ "puuid": "a", "state": "chat", "platform": "iOS" }])).status.as_deref(), Some("On Riot Mobile"));
        assert_eq!((read(json!([{ "puuid": "a", "state": "offline" }])).online, read(json!([])).last_online), (false, Some(5)));
        assert_eq!(read(json!([{ "puuid": "a", "state": "chat", "product": "valorant", "private": "{" }])).status.as_deref(), Some("Online"));
    }

    #[test]
    fn a_list_that_isn_t_one_is_not_no_friends() {
        assert!(read_friends(&json!({ "error": 1 }), &Value::Null, &Value::Null, |_| None).is_none());
        assert_eq!(read_friends(&json!({ "friends": [] }), &Value::Null, &Value::Null, |_| None), Some(Friends::default()));
    }

    #[test]
    fn news_of_watched_friends_only_and_never_at_the_first_look() {
        let f = |p: &str, s: Option<&str>| Friend { puuid: p.into(), name: p.to_uppercase(), online: s.is_some(), status: s.map(str::to_owned), ..Default::default() };
        let watched = HashSet::from(["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        let before = HashMap::from([("a".to_owned(), None), ("b".to_owned(), Some("In game · Competitive 13–4".to_owned())), ("d".to_owned(), None)]);
        let now = [f("a", Some("In menus")), f("b", Some("In menus")), f("c", Some("Online")), f("d", Some("Online"))];
        assert_eq!(friend_news(&before, &now, &watched), ["A is online (In menus)", "B finished a match (Competitive 13–4)"]);
    }

    #[test]
    fn party_buttons_are_the_documented_requests() {
        let enc = |s: &str| s.replace(' ', "%20");
        let to = |a: PartyAction| request_for(&a, "P", "me", &enc).map(|(post, path, _)| format!("{} {path}", if post { "POST" } else { "DELETE" }));
        assert_eq!(to(PartyAction::Invite("A b#C#1".into())).unwrap(), "POST /parties/v1/parties/P/invites/name/A%20b#C/tag/1");
        assert_eq!(to(PartyAction::Leave).unwrap(), "DELETE /parties/v1/players/me");
        assert_eq!(to(PartyAction::Ready(true)).unwrap(), "POST /parties/v1/parties/P/members/me/setReady");
        assert!(to(PartyAction::Invite("nobody".into())).is_err());
        assert!(party_refusal(&PartyAction::JoinCode("ab".into()), 404, "").contains("code AB"));
    }

    #[test]
    fn game_text_loses_its_tags() {
        assert_eq!(plain_text("EQUIP <whitebold>Wingman</>. a < b"), "EQUIP Wingman. a < b");
    }
}
