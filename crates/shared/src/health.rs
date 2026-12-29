//! `shared/health.ts`: every part of the connection as one state each, an overall verdict, and what helps.

use crate::connection::TokenSource;
use crate::types::AccountStatus;

/// Worse further down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    #[default]
    Healthy,
    Connecting,
    Degraded,
    Offline,
    AuthRequired,
    Error,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            Self::Healthy => "Healthy",
            Self::Connecting => "Connecting",
            Self::Degraded => "Degraded",
            Self::Offline => "Offline",
            Self::AuthRequired => "Sign-in needed",
            Self::Error => "Error",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    RiotClient,
    Auth,
    Events,
    Accounts,
    Storage,
    Vault,
    Store,
    Proxy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Reconnect,
    SignIn,
    RetryAccounts,
    StartRiotClient,
    OpenVault,
    OpenNetwork,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub part: Part,
    pub label: &'static str,
    pub state: State,
    pub detail: String,
    pub action: Option<Action>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Conn {
    Waiting,
    #[default]
    Connecting,
    Connected,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Events {
    Off,
    Connecting,
    Connected,
}

#[derive(Clone, Debug, Default)]
pub struct Vault {
    pub last: Option<i64>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoreState {
    #[default]
    Idle,
    Loading,
    Done,
    Error,
}

#[derive(Clone, Debug, Default)]
pub struct StoreInput {
    pub state: StoreState,
    pub cached: bool,
    pub fetched_at: Option<i64>,
    pub error: Option<String>,
    /// Riot's store servers can't be reached from this network.
    pub blocked: bool,
}

#[derive(Clone, Debug)]
pub struct Proxy {
    /// Only used when the direct way fails.
    pub fallback: bool,
    /// `None`: not used yet.
    pub worked: Option<bool>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    pub now: i64,
    pub client_up: bool,
    /// The Riot Client runs, whether or not it answered.
    pub lockfile: bool,
    pub source: Option<TokenSource>,
    pub conn: Conn,
    pub message: Option<String>,
    pub events: Option<Events>,
    pub accounts: Vec<(String, AccountStatus)>,
    pub accounts_read_only: bool,
    /// The account on screen is a pinned saved sign-in.
    pub pinned: bool,
    pub vault: Option<Vault>,
    pub store: StoreInput,
    pub proxy: Option<Proxy>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub overall: State,
    pub summary: String,
    pub items: Vec<Item>,
}

fn minutes(ms: i64) -> i64 {
    ((ms as f64 / 60_000.0).round() as i64).max(1)
}

pub fn compute(h: &Input) -> Report {
    let mut items = Vec::new();
    let mut add = |part, label, state, detail: String, action| items.push(Item { part, label, state, detail, action });
    let source = h.source.unwrap_or(TokenSource::None);

    if h.client_up {
        add(Part::RiotClient, "Riot Client", State::Healthy, "Running and answering".into(), None);
    } else if h.lockfile {
        add(Part::RiotClient, "Riot Client", State::Connecting, "Running but not answering yet (starting, or not signed in)".into(), Some(Action::Reconnect));
    } else {
        add(
            Part::RiotClient,
            "Riot Client",
            if source == TokenSource::SignIn { State::Degraded } else { State::Offline },
            "Not running. Live, friends and party need it.".into(),
            Some(Action::StartRiotClient),
        );
    }

    let ok = h.accounts.iter().any(|a| a.1 == AccountStatus::Ok);
    let expired = h.accounts.iter().any(|a| a.1 == AccountStatus::Expired);
    let said = |other: &str| h.message.clone().filter(|m| !m.is_empty()).unwrap_or(other.into());
    if source != TokenSource::None && h.conn == Conn::Connected {
        let how = if source == TokenSource::RiotClient { "Using the Riot Client’s account".into() } else { format!("Using a saved sign-in{}", if h.pinned { " (pinned)" } else { "" }) };
        add(Part::Auth, "Riot sign-in", State::Healthy, how, None);
    } else if h.conn == Conn::Error {
        add(Part::Auth, "Riot sign-in", State::Error, said("Riot answered with an error"), Some(Action::Reconnect));
    } else if expired && !ok && !h.client_up {
        add(Part::Auth, "Riot sign-in", State::AuthRequired, "Your saved sign-in needs a new login. Your data is kept.".into(), Some(Action::SignIn));
    } else {
        add(Part::Auth, "Riot sign-in", if h.conn == Conn::Connecting { State::Connecting } else { State::Offline }, said("No Riot tokens yet"), Some(Action::Reconnect));
    }

    if let Some(e) = h.events.filter(|e| h.client_up || *e != Events::Off) {
        match e {
            Events::Connected => add(Part::Events, "Instant updates", State::Healthy, "Riot Client event socket connected".into(), None),
            e => add(
                Part::Events,
                "Instant updates",
                if e == Events::Connecting { State::Connecting } else { State::Degraded },
                "Event socket down: polling instead (a second or two slower)".into(),
                Some(Action::Reconnect),
            ),
        }
    }

    if !h.accounts.is_empty() {
        // Pending = not needed yet this run: nothing wrong.
        let fine = |s: AccountStatus| matches!(s, AccountStatus::Ok | AccountStatus::Pending);
        let worst = h
            .accounts
            .iter()
            .map(|a| match a.1 {
                s if fine(s) => State::Healthy,
                AccountStatus::Expired => State::AuthRequired,
                AccountStatus::Offline => State::Offline,
                AccountStatus::Error => State::Degraded,
                _ => State::Connecting,
            })
            .max()
            .unwrap_or_default();
        let bad: Vec<_> = h.accounts.iter().filter(|a| !fine(a.1)).collect();
        // One that can't log in only matters as much as the app depends on it.
        let state = if source == TokenSource::RiotClient && !h.pinned { worst.min(State::Degraded) } else { worst };
        let detail = if bad.is_empty() {
            format!("{} saved{}", h.accounts.len(), if h.accounts.iter().any(|a| a.1 == AccountStatus::Pending) { ", used when the Riot Client is closed" } else { "" })
        } else {
            let why = |s| match s {
                AccountStatus::Expired => "needs a new login",
                AccountStatus::Offline => "Riot unreachable, retrying",
                AccountStatus::Recovering => "reconnecting",
                _ => "Riot returned an error",
            };
            bad.iter().map(|a| format!("{}: {}", a.0, why(a.1))).collect::<Vec<_>>().join(" · ")
        };
        let action = if expired { Some(Action::SignIn) } else { (!bad.is_empty()).then_some(Action::RetryAccounts) };
        add(Part::Accounts, "Saved sign-ins", state, detail, action);
    }

    if h.accounts_read_only {
        add(
            Part::Storage,
            "Account storage",
            State::Error,
            "accounts.json couldn’t be read, so Awesome Valorant won’t overwrite it. Restart Awesome Valorant; if it persists, restore a backup.".into(),
            None,
        );
    } else {
        add(Part::Storage, "Account storage", State::Healthy, "Saved".into(), None);
    }

    if let Some(v) = &h.vault {
        match (&v.error, v.last) {
            (Some(e), _) => add(Part::Vault, "Data vault", State::Degraded, format!("Last snapshot failed: {e}. Your previous snapshot is kept."), Some(Action::OpenVault)),
            (None, None) => add(Part::Vault, "Data vault", State::Connecting, "First snapshot is taken shortly after start".into(), None),
            (None, Some(t)) => {
                let age = h.now - t;
                let words = if minutes(age) < 120 { format!("{} min", minutes(age)) } else { format!("{} h", (age as f64 / 3_600_000.0).round()) };
                add(Part::Vault, "Data vault", if age > 3 * 86_400_000 { State::Degraded } else { State::Healthy }, format!("Last snapshot {words} ago"), None);
            }
        }
    }

    let s = &h.store;
    match s.state {
        StoreState::Idle => {}
        StoreState::Error => {
            let when = s.fetched_at.map_or("earlier".into(), |t| format!("{} min ago", minutes(h.now - t)));
            let shown = if s.cached { format!("Showing the store from {when}. ") } else { String::new() };
            let why =
                if s.blocked { "Riot’s store servers can’t be reached from this network.".into() } else { s.error.as_deref().unwrap_or("Refresh failed").chars().take(140).collect::<String>() };
            add(Part::Store, "Store sync", if s.blocked { State::Offline } else { State::Degraded }, shown + &why, Some(if s.blocked { Action::OpenNetwork } else { Action::Reconnect }));
        }
        StoreState::Loading => add(Part::Store, "Store sync", State::Connecting, "Refreshing".into(), None),
        StoreState::Done => add(Part::Store, "Store sync", State::Healthy, "Up to date".into(), None),
    }

    if let Some(p) = &h.proxy {
        match p.worked {
            Some(false) => {
                add(Part::Proxy, "Store proxy", if p.fallback { State::Degraded } else { State::Error }, p.error.clone().unwrap_or("The proxy didn’t answer".into()), Some(Action::OpenNetwork))
            }
            worked => add(
                Part::Proxy,
                "Store proxy",
                State::Healthy,
                if worked.is_some() {
                    "Working"
                } else if p.fallback {
                    "Standing by (used only if the direct route fails)"
                } else {
                    "Ready"
                }
                .into(),
                None,
            ),
        }
    }

    // Overall: what you are actually blocked by.
    let mut overall = items.iter().filter(|i| matches!(i.part, Part::Auth | Part::Storage)).map(|i| i.state).max().unwrap_or_default();
    // Something on its way (the first snapshot, a store being read) is no trouble; SexyVal turns yellow for it.
    if overall == State::Healthy && items.iter().any(|i| i.state > State::Connecting) {
        overall = State::Degraded;
    }
    // The first of the worst ones.
    let top = items.iter().rev().max_by_key(|i| i.state);
    let summary = top.filter(|_| overall != State::Healthy).map_or("Everything is connected".into(), |t| format!("{}: {}", t.label, t.detail));
    Report { overall, summary, items }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Input {
        Input {
            now: 10 * 60_000,
            client_up: true,
            lockfile: true,
            source: Some(TokenSource::RiotClient),
            conn: Conn::Connected,
            store: StoreInput { state: StoreState::Done, ..Default::default() },
            ..Default::default()
        }
    }
    fn state(r: &Report, p: Part) -> Option<(State, Option<Action>)> {
        r.items.iter().find(|i| i.part == p).map(|i| (i.state, i.action))
    }

    #[test]
    fn everything_connected_says_so() {
        let r = compute(&good());
        assert_eq!((r.overall, r.summary.as_str(), r.items.len()), (State::Healthy, "Everything is connected", 4));
        assert_eq!(state(&r, Part::Events), None);
    }

    #[test]
    fn a_saved_sign_in_works_without_the_client_but_says_what_is_missing() {
        let r = compute(&Input { client_up: false, lockfile: false, source: Some(TokenSource::SignIn), accounts: vec![("A#1".into(), AccountStatus::Ok)], ..good() });
        assert_eq!((r.overall, state(&r, Part::RiotClient)), (State::Degraded, Some((State::Degraded, Some(Action::StartRiotClient)))));
        assert_eq!(r.summary, "Riot Client: Not running. Live, friends and party need it.");
    }

    #[test]
    fn an_expired_sign_in_blocks_only_when_it_is_needed() {
        let accounts = vec![("A#1".to_owned(), AccountStatus::Expired), ("B#2".to_owned(), AccountStatus::Pending)];
        let r = compute(&Input { accounts: accounts.clone(), ..good() });
        assert_eq!((r.overall, state(&r, Part::Accounts)), (State::Degraded, Some((State::Degraded, Some(Action::SignIn)))));
        let r = compute(&Input { accounts, client_up: false, lockfile: false, source: None, conn: Conn::Waiting, ..good() });
        assert_eq!((r.overall, state(&r, Part::Auth)), (State::AuthRequired, Some((State::AuthRequired, Some(Action::SignIn)))));
        assert!(r.summary.starts_with("Riot sign-in: Your saved sign-in needs a new login"), "{}", r.summary);
    }

    #[test]
    fn a_blocked_store_points_to_the_network() {
        let store = StoreInput { state: StoreState::Error, cached: true, fetched_at: Some(0), blocked: true, ..Default::default() };
        let r =
            compute(&Input { store, proxy: Some(Proxy { fallback: false, worked: Some(false), error: None }), events: Some(Events::Off), vault: Some(Vault { last: Some(0), error: None }), ..good() });
        assert_eq!(state(&r, Part::Store), Some((State::Offline, Some(Action::OpenNetwork))));
        assert_eq!((state(&r, Part::Proxy).unwrap().0, state(&r, Part::Events).unwrap().0, state(&r, Part::Vault).unwrap().0), (State::Error, State::Degraded, State::Healthy));
        assert!(r.items.iter().any(|i| i.detail == "Showing the store from 10 min ago. Riot’s store servers can’t be reached from this network."));
        assert_eq!(r.overall, State::Degraded);
    }

    #[test]
    fn what_is_only_on_its_way_is_no_trouble() {
        let r = compute(&Input { vault: Some(Vault { last: None, error: None }), store: StoreInput { state: StoreState::Loading, ..Default::default() }, ..good() });
        assert_eq!((r.overall, r.summary.as_str()), (State::Healthy, "Everything is connected"));
    }
}
