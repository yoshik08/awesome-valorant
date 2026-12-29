//! `core/riot/`: the Riot Client on this PC, whose tokens to use, and the calls the ported screens need.

mod local;
mod session;

pub use local::{Lockfile, SessionInfo, parse_lockfile, parse_shooter_log, parse_valorant_session};
pub use session::{AccountMode, Session, SessionOptions, SessionState, Waiting};

use crate::http::{NoAnswer, Response};
use serde_json::{Value, json};
use sv_shared::types::ShopView;

pub mod item_types {
    pub const SKINS: &str = "e7c63390-eda7-46e0-bb7a-a6abdacd2433";
    pub const CHROMAS: &str = "3ad1b2b2-acdb-4524-852f-954a76ddae0a";
    pub const BUDDIES: &str = "dd3bf334-87f3-40bd-b043-682a57a8dc3a";
    pub const SPRAYS: &str = "d5f120f8-ff8c-4aac-92ea-f2b5acbe9475";
    pub const CARDS: &str = "3f296c07-64c3-494c-923b-fe692a4fa1bd";
    pub const TITLES: &str = "de7caa6b-adf7-4588-bbd1-143831e786c6";
    pub const AGENTS: &str = "01bb38e1-da47-4e6a-9b3d-945fe4655707";
}

/// Why a Riot call gave nothing. Holds the status, never a body or a URL.
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum RiotError {
    #[error("{0}")]
    Waiting(String),
    #[error("Riot answered HTTP {0}")]
    Http(u16),
    #[error("Riot can’t be reached ({0})")]
    NoAnswer(#[from] NoAnswer),
    /// The account changed while the call was on its way: its answer belongs to nobody on screen.
    #[error("the account changed")]
    AccountChanged,
}

impl From<Waiting> for RiotError {
    fn from(w: Waiting) -> Self {
        Self::Waiting(w.0)
    }
}

impl Session {
    /// A pd call for the active account. Tokens Riot turns down are replaced once.
    async fn pd(&self, owner: &str, make: impl Fn(&str) -> (Option<Value>, String)) -> Result<Response, RiotError> {
        for attempt in 0..2 {
            let (headers, base) = self.request_parts(owner)?;
            let (body, path) = make(owner);
            let url = format!("{base}{path}");
            let r = match body {
                Some(b) => crate::http::Request::post(url, b),
                None => crate::http::Request::get(url),
            };
            let r = headers.iter().fold(r, |r, (k, v)| r.header(k, v.clone()));
            let res = self.http().send(r).await?;
            if attempt == 0 && matches!(res.status, 400 | 401) {
                self.refresh_tokens().await;
                continue;
            }
            return if res.is_success() { Ok(res) } else { Err(RiotError::Http(res.status)) };
        }
        unreachable!("the second attempt always returns")
    }

    /// `POST /store/v3/storefront` (what the game calls), then the older GET.
    pub async fn storefront(&self, puuid: &str) -> Result<(Value, &'static str), RiotError> {
        match self.pd(puuid, |p| (Some(json!({})), format!("/store/v3/storefront/{p}"))).await {
            Ok(r) => Ok((r.json(), "v3 POST")),
            Err(RiotError::Http(_)) => Ok((self.pd(puuid, |p| (None, format!("/store/v2/storefront/{p}"))).await?.json(), "v2 GET")),
            Err(e) => Err(e),
        }
    }

    pub async fn wallet(&self, puuid: &str) -> Result<Value, RiotError> {
        Ok(self.pd(puuid, |p| (None, format!("/store/v1/wallet/{p}"))).await?.json())
    }

    pub async fn owned_items(&self, puuid: &str, item_type: &str) -> Result<Value, RiotError> {
        Ok(self.pd(puuid, |p| (None, format!("/store/v1/entitlements/{p}/{item_type}"))).await?.json())
    }
}

/// Whether `view` still belongs on screen for `puuid`.
pub fn is_store_of(view: &ShopView, puuid: &str) -> bool {
    view.puuid.as_deref() == Some(puuid)
}
