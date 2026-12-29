//! Pictures and videos as plain pixels. Everything is made at the size it is shown: a decoded full-size skin render is
//! up to 40 times larger than the tile it lands on.

mod art;
mod video;

pub use art::{ArtError, Fit, Light, Placed, Shadow, art, light};
pub use video::{Player, PlayerOptions, Status, VideoState, live_players, release_device};

/// Straight-alpha BGRA, top row first.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Bitmap {
    pub fn bytes(&self) -> usize {
        self.bgra.len()
    }
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bitmap({}x{})", self.width, self.height)
    }
}
