//! Missions and passes (`core/services/progression.ts`). Setting an agent's contract active is the only write.

use crate::career::plain;
use crate::catalog::CatalogService;
use crate::players::Players;
use crate::riot::Session;
use crate::time::Time;
use serde_json::{Value, json};
use std::sync::Arc;
use sv_shared::progression::{Mission, Progression, read, weeklies_of};

pub struct ProgressionService {
    session: Arc<Session>,
    catalogs: Arc<CatalogService>,
    players: Arc<Players>,
    time: Arc<dyn Time>,
}

impl ProgressionService {
    pub fn new(session: Arc<Session>, catalogs: Arc<CatalogService>, players: Arc<Players>, time: Arc<dyn Time>) -> Self {
        Self { session, catalogs, players, time }
    }

    async fn browse(&self) -> Value {
        let c = self.catalogs.clone();
        tokio::task::spawn_blocking(move || c.browse()).await.unwrap_or_default()
    }

    /// Whose it is, and where they stand.
    pub async fn read(&self) -> Result<(String, Progression), String> {
        let me = self.session.snapshot().puuid.ok_or("Start the Riot Client or sign in first")?;
        let paths = [format!("/contracts/v1/contracts/{me}"), format!("/account-xp/v1/players/{me}"), format!("/daily-ticket/v1/{me}")];
        let (contracts, xp, ticket, browse) =
            tokio::join!(self.session.pd_get(&me, &paths[0], 0.0), self.session.pd_get(&me, &paths[1], 0.0), self.session.pd_find(&me, &paths[2], 0.0), self.browse());
        let contracts = contracts.map_err(|e| plain(&e))?;
        let xp = xp.inspect_err(|e| log::warn!("account level: {e}")).ok();
        let ticket = ticket.inspect_err(|e| log::warn!("daily checkpoints: {e}")).ok().flatten();
        let content = self.players.content();
        let agent = |id: &str| content.agent(&json!(id)).map(|a| a.0);
        Ok((me, read(&contracts, xp.as_ref(), ticket.as_ref(), &browse, self.time.wall_ms(), &agent)))
    }

    pub async fn future(&self, at: i64) -> Vec<Mission> {
        weeklies_of(&self.browse().await, at)
    }

    pub async fn activate(&self, who: &str, contract: &str) -> Result<(), String> {
        self.session.pd_send(who, false, &format!("/contracts/v1/contracts/{who}/special/{contract}"), json!({})).await.map(|_| ()).map_err(|e| plain(&e))
    }
}
