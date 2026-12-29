//! `main/overlay.ts`: the agent-select panel with the map and your starting side.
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

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub device: String,
    pub primary: bool,
    /// left, top, right, bottom in screen pixels, the taskbar included: borderless Valorant covers it too.
    pub bounds: (i32, i32, i32, i32),
    /// 1.0 at 96 DPI.
    pub scale: f32,
}
