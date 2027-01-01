//! The clip recorder: Valorant's picture and sound go through the graphics card's own encoder into a short memory, and
//! what belongs to a kill or was asked for goes from there into an MP4 file. Nothing is injected into the game, and nothing
//! of it is read: Windows hands out the window's picture and the program's sound, as it does for OBS or Discord.
//!
//! `mp4` and `plan` and `mix` are plain logic. The rest talks to Windows.

#[cfg(windows)]
mod encoder;
#[cfg(windows)]
mod gpu;
pub mod mix;
pub mod mp4;
#[cfg(windows)]
mod nvidia;
pub mod plan;
#[cfg(windows)]
mod recorder;
#[cfg(windows)]
mod sound;

#[cfg(windows)]
pub use recorder::*;
#[cfg(windows)]
pub use sound::microphones;

/// The size of a clip: as the game looks on the monitor, at most `lines` high (0: as high as the game draws).
///
/// A game at 4:3 that fills a wide monitor looks stretched to whoever plays it, so it does in the clip too. Nothing is made
/// larger than it was drawn.
pub fn video_size(game: (u32, u32), panel: Option<(u32, u32)>, lines: u32) -> (u32, u32) {
    let shape = |(w, h): (u32, u32)| f64::from(w.max(1)) / f64::from(h.max(1));
    let shape = match panel {
        Some(p) if shape(game) < 1.7 && shape(p) > 1.7 => shape(p),
        _ => shape(game),
    };
    let mut height = if lines == 0 { game.1 } else { game.1.min(lines) };
    // The widest that H.264 encoders on graphics cards take.
    if f64::from(height) * shape > 4096.0 {
        height = (4096.0 / shape) as u32;
    }
    let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
    (even(f64::from(height) * shape), even(f64::from(height)))
}

/// Bits a second that look clean for a picture of this size. Twice the pixels don't need twice the bits.
pub fn bitrate((width, height): (u32, u32), fps: u32, quality: Quality) -> u32 {
    let pixels = f64::from(width) * f64::from(height) * f64::from(fps) / (1920.0 * 1080.0 * 60.0);
    let at_1080 = match quality {
        Quality::Light => 10e6,
        Quality::High => 20e6,
        Quality::Best => 35e6,
    };
    (at_1080 * pixels.powf(0.8)).clamp(3e6, 100e6) as u32
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// For weak PCs.
    Light,
    #[default]
    High,
    Best,
}

#[derive(Debug)]
pub enum Error {
    #[cfg(windows)]
    Windows(windows::core::Error),
    File(std::io::Error),
    Other(&'static str),
    /// What was being done when it happened: Windows only says why, and "Access is denied" alone can be anything.
    Step(&'static str, Box<Error>),
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(windows)]
fn step<T>(what: &'static str, r: Result<T>) -> Result<T> {
    r.map_err(|e| Error::Step(what, Box::new(e)))
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // Windows has no words for many of its graphics and sound errors.
            #[cfg(windows)]
            Self::Windows(e) => write!(f, "{} {:#010x}", e.message(), e.code().0),
            Self::File(e) => e.fmt(f),
            Self::Other(t) => f.write_str(t),
            Self::Step(what, e) => write!(f, "{what}: {e}"),
        }
    }
}

#[cfg(windows)]
impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Self {
        Self::Windows(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::File(e)
    }
}

/// Windows' performance counter in 100 ns: the clock that pictures and sound are stamped with.
#[cfg(windows)]
pub fn now() -> i64 {
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut n, mut each) = (0, 0);
    // SAFETY: both only write one number, and can't fail on any Windows this runs on.
    unsafe {
        _ = QueryPerformanceCounter(&mut n);
        _ = QueryPerformanceFrequency(&mut each);
    }
    (i128::from(n) * i128::from(mp4::SECOND) / i128::from(each.max(1))) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_looks_like_the_game_did() {
        assert_eq!(video_size((1920, 1080), Some((1920, 1080)), 1080), (1920, 1080));
        assert_eq!(video_size((2560, 1440), Some((2560, 1440)), 1080), (1920, 1080));
        assert_eq!(video_size((2560, 1440), None, 0), (2560, 1440));
        // Stretched, as it was seen, and not made larger.
        assert_eq!(video_size((1280, 960), Some((1920, 1080)), 1080), (1706, 960));
        assert_eq!(video_size((1280, 960), Some((1280, 1024)), 1080), (1280, 960));
        assert_eq!(video_size((3440, 1440), Some((3440, 1440)), 1080), (2580, 1080));
        assert_eq!(video_size((5120, 1440), None, 0), (4096, 1152));
        assert_eq!(video_size((1367, 769), None, 0), (1368, 770));
    }

    #[test]
    fn more_pixels_get_more_bits_but_not_as_many_more() {
        let b = |w, h, fps| bitrate((w, h), fps, Quality::High);
        assert_eq!(b(1920, 1080, 60), 20_000_000);
        assert!((32_000_000..40_000_000).contains(&b(2560, 1440, 60)) || (30_000_000..33_000_000).contains(&b(2560, 1440, 60)));
        assert!(b(1280, 720, 60) > 9_000_000 && b(1280, 720, 30) < 7_000_000);
        assert!(bitrate((640, 360), 30, Quality::Light) >= 3_000_000 && bitrate((4096, 2304), 120, Quality::Best) <= 100_000_000);
    }
}
