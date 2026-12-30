//! `main/overlay.ts` and `main/rosterOverlay.ts`: the agent-select panel with the map and your starting side, and the
//! ranks beside Valorant's own cards and scoreboard.
//!
//! An ordinary layered window: no injection, no hooks, no memory reading, no screen capture. It never takes focus, lets
//! every click through and has no taskbar entry. Windows can draw it over Valorant in Windowed or Windowed Fullscreen,
//! not over exclusive Fullscreen.
//!
//! One thread owns the window and sleeps in `GetMessage` whenever nothing changes, so a hidden panel costs nothing.

mod draw;
mod window;

pub use window::{Overlay, State, monitors};

use std::sync::Arc;
use sv_media::Bitmap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Attack,
    Defense,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    pub map: Option<String>,
    /// The map's list picture, twice as wide as high.
    pub icon: Option<Arc<Bitmap>>,
    pub side: Option<Side>,
    /// The queue just popped.
    pub found: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    Small,
    #[default]
    Medium,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Position {
    #[default]
    TopCenter,
    TopLeft,
    TopRight,
    /// Tests: exactly here, in screen pixels.
    At(i32, i32),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub size: Size,
    pub position: Position,
    /// `\\.\DISPLAY1`; none = the primary display.
    pub monitor: Option<String>,
}

/// Everyone's ranks, placed on Valorant's 1920x1080 menu canvas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ranks {
    /// left, top, width on the canvas.
    pub place: (f32, f32, f32),
    pub row_height: f32,
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub title: String,
    /// On the right of the title: the team's average rank.
    pub note: String,
    /// The other team, in red.
    pub enemy: bool,
    /// Where its first row starts on the canvas; without one the groups follow each other.
    pub top: Option<f32>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub name: String,
    /// Small, under the name.
    pub facts: String,
    /// How the last matches went, newest first: won, lost, or neither.
    pub form: Vec<Option<bool>>,
    /// Riot's number for the rank: its colour.
    pub tier: i64,
    pub me: bool,
    pub party: Option<char>,
    pub agent: Option<Arc<Bitmap>>,
    pub rank: Rank,
    /// "40 RR"
    pub rr: Option<String>,
    pub peak: Rank,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Rank {
    /// Not known yet: nothing is said.
    #[default]
    Blank,
    /// "Unrated", "None", "Loading"
    Words(String),
    Is(String, Option<Arc<Bitmap>>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Scene {
    Map(Panel),
    Ranks(Ranks),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub device: String,
    pub primary: bool,
    /// left, top, right, bottom in screen pixels, the taskbar included: borderless Valorant covers it too.
    pub bounds: (i32, i32, i32, i32),
    /// 1.0 at 96 DPI.
    pub scale: f32,
}
