//! The data shapes of `shared/types.ts` and `shared/features.ts` that are ported so far, with the same JSON.
//! No tokens ever appear here.

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// JavaScript wrote these files, so a whole number may arrive as `1775.0`. Read either, write a plain integer.
fn int<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(f64::deserialize(d)?.round() as i64)
}
fn opt_int<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.map(|n| n.round() as i64))
}

// ---------- catalog ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogLevel {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogChroma {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub render: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swatch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Battlepass,
    Event,
    Agent,
}

/// How a skin is obtained when it is a contract reward rather than a store item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkinSource {
    pub kind: SourceKind,
    pub name: String,
    /// Reward position inside the contract (1-based).
    pub level: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogSkin {
    pub id: String,
    pub name: String,
    pub weapon_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<String>,
    pub order: i64,
    #[serde(deserialize_with = "int")]
    pub first_seen: i64,
    pub levels: Vec<CatalogLevel>,
    pub chromas: Vec<CatalogChroma>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<SkinSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Hash, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtraKind {
    Buddy,
    Spray,
    Card,
    Title,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogExtra {
    pub kind: ExtraKind,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Animated version (sprays: animationGif).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wide: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme_id: Option<String>,
    /// Ids an entitlement may reference (item uuid + level uuids).
    #[serde(default)]
    pub own_ids: Vec<String>,
    /// For buddies: the level id used when equipping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DefaultSkin {
    pub id: String,
    pub level_id: String,
    pub chroma_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogWeapon {
    pub id: String,
    pub name: String,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_skin_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_skin: Option<DefaultSkin>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogTier {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub rank: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CatalogStatus {
    #[default]
    Loading,
    Ready,
    Error,
}

/// `catalog/catalog.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Catalog {
    pub status: CatalogStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_int")]
    pub fetched_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<i64>,
    pub skins: Vec<CatalogSkin>,
    pub weapons: Vec<CatalogWeapon>,
    pub tiers: Vec<CatalogTier>,
    pub themes: BTreeMap<String, String>,
    pub buddies: Vec<CatalogExtra>,
    pub sprays: Vec<CatalogExtra>,
    pub cards: Vec<CatalogExtra>,
    pub titles: Vec<CatalogExtra>,
}

// ---------- store ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemTier {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopItem {
    pub offer_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watched: Option<bool>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Fallback pictures when `icon` fails or is Riot's placeholder. Kept on the PC: never uploaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_alts: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<ItemTier>,
    #[serde(deserialize_with = "int")]
    pub cost: i64,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_int")]
    pub base_cost: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_int")]
    pub discount_percent: Option<i64>,
    /// Newer than valorant-api.com's index: no name or picture yet. The shop re-checks on its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NightMarket {
    pub items: Vec<ShopItem>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_int")]
    pub ends_at: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopBundle {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_int")]
    pub ends_at: Option<i64>,
    pub items: Vec<ShopItem>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_int")]
    pub total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_int")]
    pub total_base: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wallet {
    #[serde(deserialize_with = "int")]
    pub vp: i64,
    #[serde(deserialize_with = "int")]
    pub rad: i64,
    #[serde(deserialize_with = "int")]
    pub kc: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShopStatus {
    #[default]
    Idle,
    Loading,
    Done,
    Error,
}

/// One account's store; `store-cache.json` maps puuid to this.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShopView {
    pub status: ShopStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub daily: Vec<ShopItem>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_int")]
    pub daily_ends_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub night: Option<NightMarket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundles: Option<Vec<ShopBundle>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v2_status: Option<i64>,
    pub wallet: Option<Wallet>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "opt_int")]
    pub fetched_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub puuid: Option<String>,
    /// The last good store from disk; `fetched_at` says when it's from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached: Option<bool>,
}

impl ShopView {
    /// Something in it is newer than the catalog and has no name yet.
    pub fn is_pending(&self) -> bool {
        let night = self.night.iter().flat_map(|n| &n.items);
        let bundles = self.bundles.iter().flatten().flat_map(|b| &b.items);
        self.daily.iter().chain(night).chain(bundles).any(|i| i.pending == Some(true))
    }
}

// ---------- accounts ----------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountStatus {
    Ok,
    #[default]
    Pending,
    Recovering,
    Offline,
    Error,
    Expired,
}

/// A saved sign-in as the screens see it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub id: String,
    pub name: Option<String>,
    pub tag: Option<String>,
    pub puuid: Option<String>,
    pub region: Option<String>,
    pub status: AccountStatus,
    pub retry_at: Option<i64>,
    pub active: bool,
    pub last_ok_at: Option<i64>,
    pub error: Option<String>,
    pub suggest_sign_in: bool,
}
