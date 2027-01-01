//! Everything behind the screens: accounts, Riot, the yoshik.xyz/val link and saved data.
//!
//! Tokens and cookies are secrets here. They live in memory (tokens) or in a DPAPI-encrypted jar (Riot's sign-in
//! cookies), have no `Debug` output, and never reach a log line.

pub mod accounts;
pub mod archive;
pub mod career;
pub mod catalog;
pub mod clips;
pub mod diary;
pub mod disk_cache;
pub mod display_mode;
pub mod files;
mod game_log;
pub mod henrik;
pub mod highlights;
mod hotkey;
pub mod http;
pub mod images;
pub mod jar;
pub mod limiter;
pub mod lineups;
pub mod live;
pub mod loadout;
pub mod mastery;
pub mod mmr;
pub mod moving;
pub mod net_route;
pub mod pc;
mod player_cache;
pub mod players;
pub mod progression;
pub mod replays;
pub mod riot;
pub mod saved;
pub mod shop;
pub mod social;
pub mod spending;
pub mod time;
pub mod update;
pub mod val_web_sync;
pub mod vault;
pub mod warp;
pub mod wiki;

/// Test-only temp folders, removed when dropped.
#[cfg(test)]
pub(crate) mod testing {
    use std::path::{Path, PathBuf};

    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            let mut id = [0u8; 6];
            getrandom::fill(&mut id).expect("random bytes");
            let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
            let dir = std::env::temp_dir().join(format!("awesome-valorant-test-{name}-{hex}"));
            std::fs::create_dir_all(&dir).expect("a temp folder");
            Self(dir)
        }
        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
