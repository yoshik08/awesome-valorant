//! Reading and changing what you have equipped (`core/services/loadout.ts`). Only Apply writes: it reads the loadout
//! again first, puts the changes into it and sends that.

use crate::files::{self, Saved};
use crate::riot::{RiotError, Session};
use crate::time::random_hex;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use sv_shared::loadout::{Loadout, Preset};

pub struct LoadoutService {
    session: Arc<Session>,
    presets: PathBuf,
}

fn explain(e: &RiotError) -> String {
    match e {
        RiotError::Refused(s, said) => format!("Riot refused the change (HTTP {s}: {said})."),
        RiotError::Http(404) => "Riot does not know this loadout endpoint for your account (HTTP 404).".into(),
        RiotError::Http(s @ (400 | 403 | 409 | 422)) => format!("Riot refused the change (HTTP {s})."),
        e => crate::career::plain(e),
    }
}

impl LoadoutService {
    pub fn new(session: Arc<Session>, presets: PathBuf) -> Self {
        Self { session, presets }
    }

    fn me(&self) -> Result<String, String> {
        self.session.snapshot().puuid.ok_or_else(|| "Start the Riot Client or sign in first".into())
    }

    /// Whose it is, and what they have on.
    pub async fn read(&self) -> Result<(String, Loadout), String> {
        let me = self.me()?;
        let (j, _) = self.session.loadout(&me).await.map_err(|e| crate::career::plain(&e))?;
        Ok((me, Loadout::read(&j)))
    }

    pub async fn apply(&self, who: &str, next: &Loadout) -> Result<Loadout, String> {
        // Every call names its account: Riot is never asked to change another one's loadout.
        let (live, api) = self.session.loadout(who).await.map_err(|e| explain(&e))?;
        let path = format!("/personalization/{api}/players/{who}/playerloadout");
        let body = next.merge_into(&live);
        let sent = match self.session.pd_send(who, true, &path, body.clone()).await {
            // Some places want it without the fields only Riot sets.
            Err(RiotError::Http(400 | 422) | RiotError::Refused(400 | 422, _)) => {
                let mut lean = body;
                if let Some(o) = lean.as_object_mut() {
                    o.remove("Subject");
                    o.remove("Version");
                }
                self.session.pd_send(who, true, &path, lean).await
            }
            r => r,
        };
        let after = sent.map_err(|e| explain(&e))?;
        let after = if after["Guns"].is_array() { after } else { self.session.loadout(who).await.map_err(|e| explain(&e))?.0 };
        Ok(Loadout::read(&after))
    }

    /// Blocking, like the rest: a small file.
    pub fn presets(&self) -> Result<Vec<Preset>, String> {
        match files::read_json::<Vec<Value>>(&self.presets) {
            Saved::Ok(l) => Ok(l.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()),
            Saved::Missing => Ok(Vec::new()),
            Saved::Unreadable(e) => Err(format!("The presets can’t be read: {e}")),
        }
    }

    fn write(&self, list: Vec<Preset>) -> Result<Vec<Preset>, String> {
        files::write_json_with_backup(&self.presets, &list).map_err(|e| format!("Not saved: {e}"))?;
        Ok(list)
    }

    pub fn save_preset(&self, name: &str, loadout: &Loadout, now: i64) -> Result<Vec<Preset>, String> {
        let mut list = self.presets()?;
        let name = Some(name.trim()).filter(|n| !n.is_empty()).map_or_else(|| format!("Preset {}", list.len() + 1), str::to_owned);
        list.push(Preset { id: random_hex(16), name, created_at: now, loadout: loadout.clone() });
        self.write(list)
    }

    pub fn delete_preset(&self, id: &str) -> Result<Vec<Preset>, String> {
        let mut list = self.presets()?;
        list.retain(|p| p.id != id);
        self.write(list)
    }
}
