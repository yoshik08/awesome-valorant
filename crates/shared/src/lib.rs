//! Pure logic from SexyVal 3.0.1's `shared/`, one module per TypeScript file so the two can be read side by side.
//!
//! Nothing here reads a clock, a file or the network: times come in as arguments, which is also what makes the
//! recorded TypeScript answers comparable.

pub mod archive;
pub mod authorize;
pub mod boost;
pub mod cache;
pub mod career;
pub mod catalog_build;
pub mod collection;
pub mod connection;
pub mod content_names;
pub mod dates;
pub mod format;
pub mod health;
pub mod highlights;
pub mod insights;
pub mod killfeed;
pub mod live;
pub mod loadout;
pub mod mastery;
pub mod matches;
pub mod mmr;
pub mod net_route;
pub mod offers;
pub mod overlay;
pub mod phase_events;
pub mod plain_error;
pub mod pricing;
pub mod progression;
pub mod reauth_policy;
pub mod redact;
pub mod replay;
pub mod rounds;
pub mod skin_art;
pub mod social;
pub mod spending;
pub mod stretch;
pub mod team;
pub mod types;
pub mod update;
pub mod val_web;
pub mod vrf;
pub mod warp;
pub mod wiki_prices;
pub mod wishlist;
