//! `shared/rosterOverlay.ts` with the decisions of `main/overlay.ts` and `main/rosterOverlay.ts`: which panel is over the
//! game right now, where it goes and what each row says. Drawing it is `sv-overlay`'s job.

pub use crate::live::Phase;
use crate::live::{Live, Rank, Ranks, Row, StartSide, form};
use crate::matches::Outcome;
use serde_json::Value;

/// Valorant lays its menus out on this canvas; the positions below were measured there.
pub const CANVAS: (f32, f32) = (1920.0, 1080.0);
/// How long "Match found" shows after the queue pops.
pub const FOUND_MS: i64 = 3500;
/// The longest the loading-screen panel stays up without word from the presence, and in any case.
pub const LOADING_FALLBACK_MS: i64 = 30_000;
pub const LOADING_MAX_MS: i64 = 90_000;

/// Where the canvas lands on a display: scaled to fit and centred. Measured on 16:9 only; other shapes assume that
/// Valorant letterboxes its menus the same way.
pub fn fit_canvas(width: f32, height: f32) -> (f32, f32, f32) {
    let scale = (width / CANVAS.0).min(height / CANVAS.1);
    (((width - CANVAS.0 * scale) / 2.0).round(), ((height - CANVAS.1 * scale) / 2.0).round(), scale)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// Right of your team's cards, left of "Enemy team locked in".
    AgentSelect,
    /// Under "VS", between the two teams' cards.
    Loading,
    /// Left of the scoreboard, level with its two team blocks.
    Scoreboard,
}

impl Panel {
    /// left, top, width on the canvas: room Valorant leaves empty. Its own rows can't be matched to players (the scoreboard
    /// sorts by combat score), so every panel carries names and never claims to line up with a row.
    pub fn place(self) -> (f32, f32, f32) {
        match self {
            Self::AgentSelect => (1296.0, 822.0, 376.0),
            Self::Loading => (730.0, 640.0, 460.0),
            Self::Scoreboard => (150.0, 310.0, 410.0),
        }
    }
    pub fn row_height(self) -> f32 {
        match self {
            // Valorant's own rows beside it.
            Self::Scoreboard => 34.0,
            Self::AgentSelect => 36.0,
            Self::Loading => 40.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub who: String,
    pub name: String,
    pub me: bool,
    pub agent: Option<String>,
    pub rank: Option<Rank>,
    /// Once Riot gave the current act.
    pub rr: Option<i64>,
    pub peak: Option<Rank>,
    /// Rank and peak are still on their way.
    pub loading: bool,
    /// Riot answered: no rank this act.
    pub unrated: bool,
    pub party: Option<char>,
    pub level: Option<i64>,
    /// Kills per death over the last matches known.
    pub kd: Option<f64>,
    /// How the last five went, newest first.
    pub form: Vec<Outcome>,
}

/// A name to show, never one to copy.
pub fn display_name(r: &Row) -> String {
    match (&r.name, &r.agent) {
        (Some((n, _)), _) => n.clone(),
        (None, Some((a, _))) if a != "Unknown" => a.clone(),
        _ if r.number > 0 => format!("Player {}", r.number),
        _ => "Player".into(),
    }
}

pub fn line(r: &Row) -> Line {
    let (rr, peak, unrated) = match &r.ranks {
        Ranks::Done { current, rr, peak, .. } => (current.as_ref().map(|_| *rr), peak.clone().filter(|p| p.tier > 2), current.is_none()),
        _ => (None, None, false),
    };
    Line {
        who: r.puuid.clone(),
        level: r.level.filter(|l| *l > 0),
        kd: (r.past.len() >= 3).then(|| form(&r.past).2),
        form: r.past.iter().take(5).map(|p| p.line.result).collect(),
        name: display_name(r),
        me: r.is_me,
        agent: r.agent.as_ref().and_then(|a| a.1.clone()),
        rank: r.rank().cloned(),
        rr,
        peak,
        loading: r.ranks == Ranks::Loading,
        unrated,
        party: r.party.map(|p| char::from(b'A' + (p.0 % 26) as u8)),
    }
}

/// The strongest first, and who queued together stays together.
fn ordered(mut l: Vec<Line>) -> Vec<Line> {
    let tier = |l: &Line| l.rank.as_ref().map_or(0, |r| r.tier);
    let mut best = std::collections::HashMap::new();
    for x in l.iter().filter(|x| x.party.is_some()) {
        let b: &mut i64 = best.entry(x.party).or_default();
        *b = (*b).max(tier(x));
    }
    l.sort_by_key(|x| (std::cmp::Reverse(best.get(&x.party).copied().unwrap_or(tier(x))), x.party.map_or(255, |p| p as u8), std::cmp::Reverse(tier(x))));
    l
}

/// The middle of a team's ranks, once most of them are known.
pub fn average(lines: &[Line]) -> Option<String> {
    let tiers: Vec<i64> = lines.iter().filter_map(|l| l.rank.as_ref()).map(|r| r.tier).filter(|t| (3..=27).contains(t)).collect();
    if tiers.len() * 2 <= lines.len() {
        return None;
    }
    const NAMES: [&str; 8] = ["Iron", "Bronze", "Silver", "Gold", "Platinum", "Diamond", "Ascendant", "Immortal"];
    let mean = (tiers.iter().sum::<i64>() as f64 / tiers.len() as f64).round() as i64;
    Some(NAMES.get((mean / 3 - 1) as usize).map_or("Radiant".into(), |n| format!("{n} {}", mean % 3 + 1)))
}

/// What stands small under a name.
pub fn facts(l: &Line, met: Option<&str>) -> String {
    [l.level.map(|n| format!("Lv {n}")), l.kd.map(|k| format!("{k:.2} K/D")), met.map(str::to_owned)].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Riot's tier names come in capitals.
pub fn tier_name(n: &str) -> String {
    n.split(' ').map(|w| w.chars().enumerate().map(|(i, c)| if i == 0 { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }).collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// Peaks are shortened so names keep their room; the rank itself stays in full.
pub fn short_tier(n: &str) -> String {
    let n = tier_name(n);
    for (long, short) in [("Ascendant", "Asc"), ("Immortal", "Imm"), ("Diamond", "Dia"), ("Platinum", "Plat"), ("Radiant", "Rad")] {
        if let Some(rest) = n.strip_prefix(long) {
            return format!("{short}{rest}");
        }
    }
    n
}

/// Is this player on the loading screen, from their own decoded presence? Community notes say the field is an empty string
/// while the party owner still loads. Not confirmed against the live game: `None` when it is missing, and a timer decides.
pub fn presence_loading(p: &Value) -> Option<bool> {
    const KEY: &str = "partyOwnerMatchCurrentTeam";
    let v = [&p["partyPresenceData"][KEY], &p["matchPresenceData"][KEY], &p[KEY]].into_iter().find(|v| !v.is_null())?;
    v.as_str().map(str::is_empty)
}

/// Only in the first moments of a match: while the presence says loading, or for a short while when it says nothing.
pub fn show_loading(since: i64, loading: Option<bool>, rounds: i64) -> bool {
    (0..=LOADING_MAX_MS).contains(&since) && rounds == 0 && loading.unwrap_or(since <= LOADING_FALLBACK_MS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    /// Exclusive: Windows can't draw anything over it.
    Fullscreen,
    Borderless,
    Windowed,
}

/// From Valorant's own GameUserSettings.ini. The current value wins; the last confirmed one is the fallback.
pub fn display_mode(ini: &str) -> Option<DisplayMode> {
    let key = |k: &str| {
        ini.lines().filter_map(|l| l.split_once('=')).find(|(n, v)| n.trim().eq_ignore_ascii_case(k) && !v.trim().is_empty() && v.trim().bytes().all(|b| b.is_ascii_digit())).map(|(_, v)| v.trim())
    };
    match key("FullscreenMode").or_else(|| key("LastConfirmedFullscreenMode"))? {
        "0" => Some(DisplayMode::Fullscreen),
        "1" => Some(DisplayMode::Borderless),
        "2" => Some(DisplayMode::Windowed),
        _ => None,
    }
}

/// The switches in Settings › Overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub map: bool,
    pub found: bool,
    pub ranks: bool,
    pub tab: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapPanel {
    pub map: Option<String>,
    pub icon: Option<String>,
    pub side: Option<StartSide>,
    pub found: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub title: &'static str,
    /// Where its first row starts on the canvas; without one the groups follow each other.
    pub top: Option<f32>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RanksPanel {
    pub panel: Panel,
    pub groups: Vec<Group>,
}

/// What should be over the game now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Showing {
    pub map: Option<MapPanel>,
    pub ranks: Option<RanksPanel>,
    /// Read the Tab key: only during a match with two teams.
    pub watch_tab: bool,
    /// Look again after this many ms even if nothing else happens: a timer runs out.
    pub again: Option<i64>,
}

struct Match {
    id: String,
    at: i64,
    finished: bool,
}

/// Remembers what the panels need from one look to the next.
#[derive(Default)]
pub struct Director {
    before: Option<Phase>,
    found_until: i64,
    game: Option<Match>,
}

impl Director {
    /// `connected`: the account answers; `tab`: held right now; `now` in ms.
    pub fn look(&mut self, live: &Live, connected: bool, want: Wanted, tab: bool, now: i64) -> Showing {
        let mut out = Showing::default();
        let phase = connected.then(|| live.phase());
        if self.before == Some(Phase::Queue) && phase == Some(Phase::AgentSelect) && want.found {
            self.found_until = now + FOUND_MS;
        }
        if phase != Some(Phase::AgentSelect) {
            self.found_until = 0;
        }
        self.before = phase;
        // A short outage hides the panel but doesn't start the match's clock again.
        if !matches!(live, Live::InGame(_) | Live::Closed) {
            self.game = None;
        }
        match live {
            Live::AgentSelect(a) if connected => {
                let found = now < self.found_until;
                let map = a.map.as_ref().filter(|m| m.name != "Unknown");
                if want.map && (map.is_some() || a.side.is_some() || found) {
                    out.map = Some(MapPanel { map: map.map(|m| m.name.clone()), icon: a.map.as_ref().and_then(|m| m.list_icon.clone()), side: a.side, found });
                    out.again = found.then(|| self.found_until - now);
                }
                if want.ranks && !a.allies.is_empty() {
                    out.ranks = Some(RanksPanel { panel: Panel::AgentSelect, groups: vec![Group { title: "Your team", top: None, lines: a.allies.iter().map(line).collect() }] });
                }
            }
            Live::InGame(g) if !g.id.is_empty() => {
                if self.game.as_ref().is_none_or(|m| m.id != g.id) {
                    self.game = Some(Match { id: g.id.clone(), at: now, finished: false });
                }
                let m = self.game.as_mut().expect("just made");
                if g.loading == Some(false) || g.rounds > 0 {
                    m.finished = true;
                }
                if !connected || g.ffa {
                    return out;
                }
                out.watch_tab = want.tab;
                let team = |title, top, rows: &[Row]| Group { title, top, lines: ordered(rows.iter().map(line).collect()) };
                if tab && want.tab {
                    out.ranks = Some(RanksPanel { panel: Panel::Scoreboard, groups: vec![team("Your team", Some(340.0), &g.mine), team("Enemy team", Some(570.0), &g.theirs)] });
                } else if want.ranks && !m.finished && show_loading(now - m.at, g.loading, g.rounds) {
                    out.again = Some(if g.loading == Some(true) { LOADING_MAX_MS } else { LOADING_FALLBACK_MS } - (now - m.at) + 1);
                    if !g.theirs.is_empty() {
                        out.ranks = Some(RanksPanel { panel: Panel::Loading, groups: vec![team("Enemy team", None, &g.theirs)] });
                    }
                }
            }
            _ => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{AgentSelect, Game, MapInfo, Queue};
    use serde_json::json;

    const ALL: Wanted = Wanted { map: true, found: true, ranks: true, tab: true };

    fn rank(tier: i64, name: &str) -> Rank {
        Rank { tier, name: name.into(), icon: None }
    }
    fn game(id: &str) -> Game {
        Game { id: id.into(), theirs: vec![Row { puuid: "p".into(), name: Some(("Mint".into(), "1".into())), ..Default::default() }], ..Default::default() }
    }
    fn live(g: Game) -> Live {
        Live::InGame(Box::new(g))
    }
    fn panel(s: &Showing) -> Option<Panel> {
        s.ranks.as_ref().map(|r| r.panel)
    }

    #[test]
    fn the_canvas_is_centred_on_other_shapes() {
        assert_eq!(fit_canvas(1920.0, 1080.0), (0.0, 0.0, 1.0));
        assert_eq!(fit_canvas(2560.0, 1080.0), (320.0, 0.0, 1.0));
        assert_eq!(fit_canvas(1280.0, 1024.0), (0.0, 152.0, 1280.0 / 1920.0));
    }

    #[test]
    fn a_row_says_what_riot_said_and_nothing_more() {
        let mut r = Row { name: Some(("Mint".into(), "1".into())), tier: Some(rank(18, "DIAMOND 1")), party: Some((1, 2)), ..Default::default() };
        let l = line(&r);
        assert_eq!((l.loading, l.rank.as_ref().unwrap().tier, l.rr, l.party, l.unrated), (true, 18, None, Some('B'), false));
        r.ranks = Ranks::Done { current: Some(rank(21, "ASCENDANT 1")), rr: 40, peak: Some(rank(2, "UNUSED")), act: None };
        let l = line(&r);
        assert_eq!((l.loading, l.rank.unwrap().tier, l.rr, l.peak), (false, 21, Some(40), None));
        r.ranks = Ranks::Done { current: None, rr: 0, peak: Some(rank(24, "IMMORTAL 1")), act: None };
        let l = line(&r);
        assert_eq!((l.unrated, l.rank, l.rr, l.peak.unwrap().tier), (true, None, None, 24));
        (r.name, r.number, r.agent) = (None, 4, None);
        assert_eq!(display_name(&r), "Player 4");
        r.agent = Some(("Jett".into(), None));
        assert_eq!(display_name(&r), "Jett");
        assert_eq!((tier_name("ASCENDANT 1"), short_tier("ASCENDANT 1"), short_tier("GOLD 2")), ("Ascendant 1".into(), "Asc 1".into(), "Gold 2".into()));
    }

    #[test]
    fn the_strongest_come_first_and_parties_stay_together() {
        let of = |n: &str, t: i64, party| Line { name: n.into(), rank: Some(rank(t, "X")), party, ..Default::default() };
        let l = ordered(vec![of("a", 12, None), of("b", 14, Some('A')), of("c", 20, None), of("d", 21, Some('A')), of("e", 21, None)]);
        assert_eq!(l.iter().map(|l| l.name.as_str()).collect::<String>(), "dbeca");
    }

    #[test]
    fn a_team_has_an_average_and_a_player_a_few_facts() {
        let of = |t: &[i64]| t.iter().map(|t| Line { rank: (*t > 0).then(|| rank(*t, "X")), ..Default::default() }).collect::<Vec<_>>();
        assert_eq!(
            [average(&of(&[18, 19, 21, 0, 0])), average(&of(&[27, 27])), average(&of(&[3])), average(&of(&[18, 18, 0, 0]))],
            [Some("Diamond 2".into()), Some("Radiant".into()), Some("Iron 1".into()), None]
        );
        let l = Line { level: Some(132), kd: Some(1.236), ..Default::default() };
        assert_eq!((facts(&l, Some("Met 2×")), facts(&Line::default(), None)), ("Lv 132 · 1.24 K/D · Met 2×".into(), String::new()));
    }

    #[test]
    fn loading_is_read_in_both_layouts_and_else_timed() {
        assert_eq!(presence_loading(&json!({ "partyPresenceData": { "partyOwnerMatchCurrentTeam": "" } })), Some(true));
        assert_eq!(presence_loading(&json!({ "partyOwnerMatchCurrentTeam": "Red" })), Some(false));
        assert_eq!([presence_loading(&json!({})), presence_loading(&json!({ "partyOwnerMatchCurrentTeam": 1 })), presence_loading(&json!(null))], [None; 3]);
        assert!(show_loading(80_000, Some(true), 0) && !show_loading(90_001, Some(true), 0));
        assert!(show_loading(30_000, None, 0) && !show_loading(30_001, None, 0));
        assert!(!show_loading(1, Some(true), 1) && !show_loading(1, Some(false), 0) && !show_loading(-1, None, 0));
    }

    #[test]
    fn match_found_shows_at_once_and_only_after_a_queue() {
        let select = |map: Option<&str>| Live::AgentSelect(Box::new(AgentSelect { map: map.map(|m| MapInfo { name: m.into(), ..Default::default() }), side: None, ..Default::default() }));
        let mut d = Director::default();
        assert_eq!(d.look(&Live::Queue(Queue::default()), true, ALL, false, 0), Showing::default());
        let s = d.look(&select(None), true, ALL, false, 100);
        assert_eq!((s.map, s.again), (Some(MapPanel { found: true, ..Default::default() }), Some(FOUND_MS)));
        assert_eq!(d.look(&select(None), true, ALL, false, 100 + FOUND_MS).map, None);
        assert!(!d.look(&select(Some("Split")), true, ALL, false, 5000).map.unwrap().found);
        assert_eq!(d.look(&select(Some("Split")), false, ALL, false, 5001).map, None);
        assert_eq!(d.look(&select(Some("Split")), true, Wanted { map: false, ..ALL }, false, 5002).map, None);
        // Opened during agent select: nothing just popped.
        assert_eq!(Director::default().look(&select(None), true, ALL, false, 0).map, None);
    }

    #[test]
    fn the_loading_clock_survives_an_outage_and_tab_works_after_it() {
        let mut d = Director::default();
        let s = d.look(&live(game("M1")), true, ALL, false, 0);
        assert_eq!((panel(&s), s.watch_tab, s.again), (Some(Panel::Loading), true, Some(LOADING_FALLBACK_MS + 1)));
        let s = d.look(&live(game("M1")), false, ALL, false, LOADING_FALLBACK_MS - 1);
        assert_eq!((panel(&s), s.watch_tab), (None, false));
        d.look(&Live::Closed, false, ALL, false, LOADING_FALLBACK_MS);
        assert_eq!(panel(&d.look(&live(game("M1")), true, ALL, false, LOADING_FALLBACK_MS + 1)), None);
        assert_eq!(panel(&d.look(&live(game("M1")), true, ALL, true, LOADING_FALLBACK_MS + 2)), Some(Panel::Scoreboard));
        assert_eq!(panel(&d.look(&live(game("M1")), true, Wanted { tab: false, ..ALL }, true, LOADING_FALLBACK_MS + 3)), None);
    }

    #[test]
    fn a_finished_panel_stays_closed_until_the_next_match_and_deathmatch_has_none() {
        let mut d = Director::default();
        assert_eq!(panel(&d.look(&live(Game { rounds: 1, ..game("M1") }), true, ALL, false, 0)), None);
        assert_eq!(panel(&d.look(&live(Game { loading: Some(true), ..game("M1") }), true, ALL, false, 1)), None);
        assert_eq!(panel(&d.look(&live(game("M2")), true, ALL, false, 2)), Some(Panel::Loading));
        let s = d.look(&live(Game { ffa: true, ..game("M3") }), true, ALL, true, 3);
        assert_eq!((panel(&s), s.watch_tab), (None, false));
    }

    #[test]
    fn the_display_mode_is_the_current_one() {
        assert_eq!(display_mode("[x]\r\nLastConfirmedFullscreenMode=0\r\n fullscreenmode = 1 \r\n"), Some(DisplayMode::Borderless));
        assert_eq!(display_mode("LastConfirmedFullscreenMode=0"), Some(DisplayMode::Fullscreen));
        assert_eq!([display_mode("FullscreenMode=7"), display_mode("PreferredFullscreenMode=1"), display_mode("")], [None; 3]);
    }
}
