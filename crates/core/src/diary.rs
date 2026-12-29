//! `main/log.ts` and `core/services/debug.ts`: the last log lines and Riot's last answers, for Settings › Diagnostics.
//! In memory only, and with everything secret taken out before it is kept.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Mutex;
use sv_shared::redact;

const LINES: usize = 400;
/// Pictures of larger answers: enough to see their shape.
const LONGEST: usize = 200_000;

/// Fields the app reads, or knows and leaves. A new one Riot adds stands out.
const KNOWN: [(&str, &[&str]); 2] = [
    (
        "pregameMatch",
        &[
            "ID",
            "Version",
            "Teams",
            "AllyTeam",
            "EnemyTeam",
            "ObserverSubjects",
            "MatchCoaches",
            "EnemyTeamSize",
            "EnemyTeamLockCount",
            "PregameState",
            "LastUpdated",
            "MapID",
            "MapSelectPool",
            "BannedMapIDs",
            "CastedVotes",
            "MapSelectSteps",
            "MapSelectStep",
            "Team1",
            "GamePodID",
            "Mode",
            "VoiceSessionID",
            "MUCName",
            "TeamMatchToken",
            "QueueID",
            "ProvisioningFlowID",
            "IsRanked",
            "PhaseTimeRemainingNS",
            "StepTimeRemainingNS",
        ],
    ),
    (
        "coreGameMatch",
        &[
            "MatchID",
            "Version",
            "State",
            "MapID",
            "ModeID",
            "ProvisioningFlow",
            "GamePodID",
            "AllMUCName",
            "TeamMUCName",
            "TeamVoiceID",
            "TeamMatchToken",
            "IsReconnectable",
            "ConnectionDetails",
            "PostGameDetails",
            "Players",
            "MatchmakingData",
            "QueueID",
        ],
    ),
];

#[derive(Default)]
struct State {
    lines: VecDeque<String>,
    answers: BTreeMap<&'static str, (i64, String)>,
    unknown: BTreeSet<(&'static str, String)>,
}

static STATE: Mutex<State> = Mutex::new(State { lines: VecDeque::new(), answers: BTreeMap::new(), unknown: BTreeSet::new() });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps a line and gives it back as it may be shown.
pub fn line(when: &str, level: &str, text: &str) -> String {
    let l = redact::text(&format!("{when} {level} {text}"));
    let mut s = state();
    if s.lines.len() == LINES {
        s.lines.pop_front();
    }
    s.lines.push_back(l.clone());
    l
}

/// The newest lines, oldest first.
pub fn tail(n: usize) -> Vec<String> {
    let s = state();
    s.lines.iter().skip(s.lines.len().saturating_sub(n)).cloned().collect()
}

/// What an answer is called, from its address.
fn name_of(path: &str) -> Option<&'static str> {
    const NAMES: [(&str, &str); 17] = [
        ("/pregame/v1/players/", "pregamePlayer"),
        ("/pregame/v1/matches/", "pregameMatch"),
        ("/core-game/v1/players/", "coreGamePlayer"),
        ("/core-game/v1/matches/", "coreGameMatch"),
        ("/parties/v1/players/", "partyPlayer"),
        ("/parties/v1/parties/", "party"),
        ("/store/v3/storefront/", "storefrontV3"),
        ("/store/v2/storefront/", "storefrontV2"),
        ("/store/v1/wallet/", "wallet"),
        ("/account-xp/v1/", "accountXp"),
        ("/mmr/v1/leaderboards/", "leaderboard"),
        ("/mmr/v1/players/", "mmr"),
        ("/personalization/", "loadout"),
        ("/daily-ticket/v1/", "dailyTicket"),
        ("/contracts/v1/", "contracts"),
        ("/bloomline/v0/players/", "bloomlinePlayer"),
        ("/bloomline/v0/config/", "bloomlineQueues"),
    ];
    if path.contains("/competitiveupdates") {
        return Some("competitiveUpdates");
    }
    NAMES.iter().find(|(p, _)| path.starts_with(p)).map(|n| n.1)
}

/// Riot answered. `body` is only looked at when the answer is one worth keeping.
pub fn answer(path: &str, status: u16, at: i64, body: &[u8]) {
    let Some(name) = name_of(path) else { return };
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return };
    let known = KNOWN.iter().find(|k| k.0 == name).map(|k| k.1);
    let new: Vec<String> = known.iter().flat_map(|k| v.as_object().into_iter().flatten().filter(|(f, _)| !k.contains(&f.as_str())).map(|(f, _)| f.clone())).collect();
    let text = shown(&v);
    let mut s = state();
    s.answers.insert(name, (at, format!("HTTP {status}\n{text}")));
    for f in new {
        if s.unknown.insert((name, f.clone())) {
            drop(s);
            log::info!("diagnostics: a new field, {name}.{f}");
            s = state();
        }
    }
}

/// Something else worth looking at beside Riot's answers.
pub fn keep(name: &'static str, at: i64, v: &Value) {
    let text = shown(v);
    state().answers.insert(name, (at, text));
}

fn shown(v: &Value) -> String {
    let mut text = serde_json::to_string_pretty(&redact::json(v)).unwrap_or_default();
    if text.len() > LONGEST {
        let end = (0..=LONGEST).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
        text.truncate(end);
        text.push_str("\n… (cut)");
    }
    text
}

/// The names of the answers held, and when each came.
pub fn answers() -> Vec<(&'static str, i64)> {
    state().answers.iter().map(|(k, v)| (*k, v.0)).collect()
}

pub fn text_of(name: &str) -> Option<String> {
    state().answers.get(name).map(|a| a.1.clone())
}

/// Fields nobody reads yet.
pub fn unknown() -> Vec<String> {
    state().unknown.iter().map(|(k, f)| format!("{k}.{f}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_lines_without_secrets() {
        let said = line("12:00:00.000", "INFO", "with Bearer abc.def");
        assert_eq!(said, "12:00:00.000 INFO with Bearer [REDACTED]");
        (0..LINES + 5).for_each(|i| _ = line("t", "INFO", &format!("line {i}")));
        assert_eq!((tail(9999).len(), tail(2)), (LINES, vec![format!("t INFO line {}", LINES + 3), format!("t INFO line {}", LINES + 4)]));
    }

    #[test]
    fn answers_are_kept_by_name_and_new_fields_stand_out() {
        answer("/pregame/v1/matches/abc", 200, 7, br#"{"ID":"x","TeamMatchToken":"secret","NewThing":1}"#);
        answer("/match-details/v1/matches/abc", 200, 7, b"{}");
        answer("/store/v1/wallet/abc", 200, 8, b"not json");
        let t = text_of("pregameMatch").unwrap();
        assert!(t.starts_with("HTTP 200\n") && !t.contains("secret") && t.contains("[REDACTED]"));
        assert!(answers().contains(&("pregameMatch", 7)) && text_of("wallet").is_none());
        assert_eq!(unknown(), ["pregameMatch.NewThing"]);
        answer("/mmr/v1/players/abc/competitiveupdates?startIndex=0", 200, 9, b"{}");
        assert!(text_of("competitiveUpdates").is_some());
    }

    #[test]
    fn a_huge_answer_is_cut() {
        answer("/contracts/v1/contracts/x", 200, 1, format!("{{\"a\":\"{}\"}}", "é".repeat(LONGEST)).as_bytes());
        let t = text_of("contracts").unwrap();
        assert!(t.len() < LONGEST + 50 && t.ends_with("(cut)"));
    }
}
