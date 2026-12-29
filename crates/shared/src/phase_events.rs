//! `shared/phase.ts` (`phaseEventUri`): which of the Riot Client's events are about the game.

use serde_json::Value;

const GAMES: [&str; 3] = ["ares-parties", "ares-pregame", "ares-core-game"];

/// The event's address when a `[8, "OnJsonApiEvent", { data, eventType, uri }]` message concerns the party, agent
/// select or the match. The client sends thousands of others, so they are turned away before any JSON is read.
pub fn phase_event_uri(text: &str) -> Option<String> {
    let about = |s: &str| GAMES.iter().any(|g| s.contains(g));
    if !text.starts_with('[') || !about(text) {
        return None;
    }
    let v: Value = serde_json::from_str(text).ok()?;
    if v[0] != 8 {
        return None;
    }
    v[2]["uri"].as_str().filter(|u| about(u)).map(str::to_owned)
}

/// `tests/phase.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_party_pregame_and_core_game_events_and_drops_the_rest() {
        let ev = |uri: &str| json!([8, "OnJsonApiEvent", { "data": {}, "eventType": "Update", "uri": uri }]).to_string();
        for part in ["ares-parties/parties/v1/parties/P1", "ares-pregame/pregame/v1/matches/M1", "ares-core-game/core-game/v1/matches/M1"] {
            let uri = format!("/riot-messaging-service/v1/message/{part}");
            assert_eq!(phase_event_uri(&ev(&uri)), Some(uri));
        }
        for other in [ev("/chat/v4/presences"), String::new(), "not json ares-parties".into(), "[ares-parties".into(), json!([5, "ares-parties"]).to_string()] {
            assert_eq!(phase_event_uri(&other), None, "{other}");
        }
    }
}
