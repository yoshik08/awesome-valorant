//! `core/riot/`: the Riot Client on this PC, whose tokens to use, and the calls the ported screens need.

mod events;
mod local;
mod session;

pub use events::RiotEvents;
pub use local::{Lockfile, SessionInfo, parse_lockfile, parse_shooter_log, parse_valorant_session};
pub use session::{AccountMode, Session, SessionOptions, SessionState, Waiting};

use crate::http::{Method, NoAnswer, Request, Response};
use crate::limiter::retry_after;
use serde_json::{Value, json};
use std::time::Duration;
use sv_shared::types::ShopView;

pub mod item_types {
    pub const SKINS: &str = "e7c63390-eda7-46e0-bb7a-a6abdacd2433";
    pub const CHROMAS: &str = "3ad1b2b2-acdb-4524-852f-954a76ddae0a";
    pub const BUDDIES: &str = "dd3bf334-87f3-40bd-b043-682a57a8dc3a";
    pub const SPRAYS: &str = "d5f120f8-ff8c-4aac-92ea-f2b5acbe9475";
    pub const CARDS: &str = "3f296c07-64c3-494c-923b-fe692a4fa1bd";
    pub const TITLES: &str = "de7caa6b-adf7-4588-bbd1-143831e786c6";
    pub const CONTRACTS: &str = "f85cb6f7-33e5-4dc8-b609-ec7212301948";
    pub const AGENTS: &str = "01bb38e1-da47-4e6a-9b3d-945fe4655707";
}

/// Why a Riot call gave nothing. Holds the status, never a body or a URL.
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum RiotError {
    #[error("{0}")]
    Waiting(String),
    #[error("Riot answered HTTP {0}")]
    Http(u16),
    /// A change Riot turned down, with its own words for it.
    #[error("Riot answered HTTP {0}: {1}")]
    Refused(u16, String),
    #[error("Riot can’t be reached ({0})")]
    NoAnswer(#[from] NoAnswer),
    /// "200 OK" with a body that is cut off or no JSON at all. It says nothing about the account.
    #[error("Riot’s answer couldn’t be read")]
    Garbled,
    /// The account changed while the call was on its way: its answer belongs to nobody on screen.
    #[error("the account changed")]
    AccountChanged,
}

impl From<Waiting> for RiotError {
    fn from(w: Waiting) -> Self {
        Self::Waiting(w.0)
    }
}

/// Whether a good answer can be read. "204 No Content" has nothing to read and says so.
fn reads_as_json(r: &Response) -> bool {
    r.status == 204 || serde_json::from_slice::<serde::de::IgnoredAny>(&r.body).is_ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    /// Players, stores, matches.
    Pd,
    /// The same servers, by the way chosen for the store in Settings › Network.
    Store,
    /// The running game and the party.
    Glz,
}

/// Where a request goes in the queue, and how often it is tried again.
#[derive(Clone, Copy)]
struct Turn {
    priority: f64,
    retries: u32,
}

impl Session {
    /// A call for the active account, `make` giving it from the base address. It waits its turn; a 429 holds everyone for
    /// as long as Riot asks, a 5xx is tried again, and tokens Riot turns down are replaced once.
    async fn call(&self, owner: &str, host: Host, turn: Turn, path: &str, make: impl Fn(&str) -> Request) -> Result<Response, RiotError> {
        let limiter = if host == Host::Glz { &self.glz } else { &self.pd };
        let http = if host == Host::Store { self.store_http() } else { self.http() };
        let (mut refreshed, mut tries) = (false, 0);
        loop {
            let backoff = Duration::from_millis(500 << tries);
            // Who is signed in is checked when it is really sent: it may have waited for minutes.
            let send = async {
                let (headers, pd) = self.request_parts(owner)?;
                let base = if host == Host::Glz { self.glz_base()? } else { pd };
                let r = headers.iter().fold(make(&format!("{base}{path}")), |r, (k, v)| r.header(k, v.clone()));
                let res = http.send(r).await?;
                crate::diary::answer(path, res.status, self.now(), &res.body);
                if res.status == 429 {
                    limiter.pause(retry_after(res.header("retry-after"), self.now()).unwrap_or(backoff));
                }
                Ok::<_, RiotError>(res)
            };
            let res = limiter.run(turn.priority, path, send).await?;
            let wrong_player = res.status == 403 && res.json()["errorCode"] == "NONSELF_OPERATION";
            match res.status {
                // Only for something that was read: a change is often answered with nothing.
                200..300 if turn.retries > 0 && !reads_as_json(&res) => {
                    if tries >= turn.retries {
                        return Err(RiotError::Garbled);
                    }
                    tokio::time::sleep(backoff).await;
                    tries += 1;
                }
                200..300 => return Ok(res),
                _ if !refreshed && (matches!(res.status, 400 | 401) || wrong_player) => {
                    refreshed = true;
                    self.refresh_tokens().await;
                }
                429 if tries < turn.retries => tries += 1,
                500..600 if tries < turn.retries => {
                    tokio::time::sleep(backoff).await;
                    tries += 1;
                }
                s => {
                    let said = res.json()["message"].as_str().map(|m| m.chars().take(160).collect::<String>()).filter(|m| !m.is_empty() && turn.retries == 0);
                    return Err(said.map_or(RiotError::Http(s), |m| RiotError::Refused(s, m)));
                }
            }
        }
    }

    /// Someone looks at this now: a request still waiting moves up.
    pub fn raise(&self, path: &str, priority: f64) {
        self.pd.raise(path, priority);
    }

    pub async fn pd_get(&self, owner: &str, path: &str, priority: f64) -> Result<Value, RiotError> {
        Ok(self.call(owner, Host::Pd, Turn { priority, retries: 3 }, path, |u| Request::get(u)).await?.json())
    }

    /// `None`: Riot has nothing there.
    pub async fn pd_find(&self, owner: &str, path: &str, priority: f64) -> Result<Option<Value>, RiotError> {
        found(self.pd_get(owner, path, priority).await)
    }

    /// A change the user asked for with a button. Never tried twice.
    pub async fn pd_send(&self, owner: &str, put: bool, path: &str, body: Value) -> Result<Value, RiotError> {
        Ok(self.call(owner, Host::Pd, Turn { priority: 0.0, retries: 0 }, path, |u| if put { Request::put(u, body.clone()) } else { Request::post(u, body.clone()) }).await?.json())
    }

    /// A read about the running game; `None`: not in one.
    pub async fn glz(&self, owner: &str, path: String) -> Result<Option<Value>, RiotError> {
        found(self.call(owner, Host::Glz, Turn { priority: 0.0, retries: 1 }, &path, |u| Request::get(u)).await.map(|r| r.json()))
    }

    /// A change to the party or the game, asked for with a button. Never tried twice.
    pub async fn glz_send(&self, owner: &str, method: Method, path: &str, body: Value) -> Result<Value, RiotError> {
        Ok(self.call(owner, Host::Glz, Turn { priority: 0.0, retries: 0 }, path, |u| Request::with(method, u, body.clone())).await?.json())
    }

    pub async fn names(&self, owner: &str, who: &[String]) -> Result<Value, RiotError> {
        Ok(self.call(owner, Host::Pd, Turn { priority: crate::players::priority::LIVE_RANK, retries: 3 }, "/name-service/v2/players", |u| Request::put(u, json!(who))).await?.json())
    }

    /// `None`: Riot no longer has it, or not yet.
    pub async fn match_details(&self, owner: &str, id: &str, priority: f64) -> Result<Option<Value>, RiotError> {
        Ok(self.pd_find(owner, &format!("/match-details/v1/matches/{id}"), priority).await?.filter(|j| j["players"].is_array()))
    }

    /// What you have equipped. Riot moved it to v3; some places still answer v2.
    pub async fn loadout(&self, puuid: &str) -> Result<(Value, &'static str), RiotError> {
        for v in ["v3", "v2"] {
            if let Some(j) = self.pd_find(puuid, &format!("/personalization/{v}/players/{puuid}/playerloadout"), 0.0).await? {
                return Ok((j, v));
            }
        }
        Err(RiotError::Http(404))
    }

    /// `POST /store/v3/storefront` (what the game calls), then the older GET.
    pub async fn storefront(&self, puuid: &str) -> Result<(Value, &'static str), RiotError> {
        let turn = Turn { priority: 0.0, retries: 3 };
        match self.call(puuid, Host::Store, turn, &format!("/store/v3/storefront/{puuid}"), |u| Request::post(u, json!({}))).await {
            Ok(r) => Ok((r.json(), "v3 POST")),
            Err(RiotError::Http(_) | RiotError::Garbled) => Ok((self.store_get(puuid, &format!("/store/v2/storefront/{puuid}")).await?, "v2 GET")),
            Err(e) => Err(e),
        }
    }

    async fn store_get(&self, owner: &str, path: &str) -> Result<Value, RiotError> {
        Ok(self.call(owner, Host::Store, Turn { priority: 0.0, retries: 3 }, path, |u| Request::get(u)).await?.json())
    }

    /// The store of an account that isn't the active one, with its own tokens.
    pub async fn storefront_for(&self, who: &crate::accounts::SignIn, tokens: &crate::accounts::Tokens) -> Result<Value, RiotError> {
        let (headers, pd) = self.parts_for(tokens, &who.region)?;
        let send = |path: String, post: bool| {
            let r = if post { Request::post(format!("{pd}{path}"), json!({})) } else { Request::get(format!("{pd}{path}")) };
            let r = headers.iter().fold(r, |r, (k, v)| r.header(k, v.clone()));
            async move {
                let res = self.pd.run(0.0, &path, async { Ok::<_, RiotError>(self.store_http().send(r).await?) }).await?;
                if res.status == 429 {
                    self.pd.pause(retry_after(res.header("retry-after"), self.now()).unwrap_or(Duration::from_secs(5)));
                }
                if res.status != 200 {
                    Err(RiotError::Http(res.status))
                } else if reads_as_json(&res) {
                    Ok(res.json())
                } else {
                    Err(RiotError::Garbled)
                }
            }
        };
        match send(format!("/store/v3/storefront/{}", who.puuid), true).await {
            Err(RiotError::Http(_) | RiotError::Garbled) => send(format!("/store/v2/storefront/{}", who.puuid), false).await,
            r => r,
        }
    }

    pub async fn wallet(&self, puuid: &str) -> Result<Value, RiotError> {
        self.store_get(puuid, &format!("/store/v1/wallet/{puuid}")).await
    }

    pub async fn owned_items(&self, puuid: &str, item_type: &str) -> Result<Value, RiotError> {
        self.pd_get(puuid, &format!("/store/v1/entitlements/{puuid}/{item_type}"), 0.0).await
    }
}

fn found(r: Result<Value, RiotError>) -> Result<Option<Value>, RiotError> {
    match r {
        Ok(j) => Ok(Some(j).filter(|j| !j.is_null())),
        Err(RiotError::Http(404)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Whether `view` still belongs on screen for `puuid`.
pub fn is_store_of(view: &ShopView, puuid: &str) -> bool {
    view.puuid.as_deref() == Some(puuid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_off_answer_is_not_an_empty_account() {
        let r = |status: u16, body: &str| Response { status, headers: Vec::new(), body: body.as_bytes().to_vec() };
        assert!(["{}", "[]", r#"{"Matches": []}"#, "null"].iter().all(|b| reads_as_json(&r(200, b))));
        assert!(["", r#"{"Balances": {"#, "<html>Sorry</html>", "{} {}"].iter().all(|b| !reads_as_json(&r(200, b))));
        assert!(reads_as_json(&r(204, "")));
    }
}
