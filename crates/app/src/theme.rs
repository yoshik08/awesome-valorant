//! SexyVal's design tokens (`config/tailwind.config.cjs`, `styles.css`): true black, Apple's dark label greys, colour
//! only where it means something.

use gpui_kit::{FontFeatures, FontWeight, Hsla, Pixels, Rgba, SharedString, Styled, px, rgba};
use std::sync::{Arc, LazyLock};

const fn token(v: u32) -> Rgba {
    Rgba { r: (v >> 24) as f32 / 255.0, g: (v >> 16 & 255) as f32 / 255.0, b: (v >> 8 & 255) as f32 / 255.0, a: (v & 255) as f32 / 255.0 }
}

pub const BG: Rgba = token(0x000000ff);
pub const SIDEBAR: Rgba = token(0x060607ff);
pub const SURFACE: Rgba = token(0x0b0b0dff);
pub const SHEET: Rgba = token(0x09090aff);
pub const STAGE: Rgba = token(0x050506ff);
/// Menus and toasts. SexyVal blurs what is behind them; GPUI can't, so this is its own fallback for that case.
pub const MENU: Rgba = token(0x121214ff);
pub const INK: Rgba = token(0xf5f5f7ff);
pub const MUTED: Rgba = token(0xa1a1a6ff);
pub const FAINT: Rgba = token(0x76767bff);
pub const WIN: Rgba = token(0x32d74bff);
pub const LOSS: Rgba = token(0xff453aff);
pub const WARN: Rgba = token(0xffd60aff);
pub const DEF: Rgba = token(0x5ad8c6ff);
pub const WHITE: Rgba = token(0xffffffff);
pub const BLACK: Rgba = token(0x000000ff);
pub const CLEAR: Rgba = token(0x00000000);

/// White at `a`: every fill, hairline and hover in the app.
pub fn white(a: f32) -> Rgba {
    Rgba { a, ..WHITE }
}
pub fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a, ..c }
}
/// "#d1548d" from the game's data.
pub fn hex(c: Option<&str>) -> Rgba {
    let v = c.and_then(|c| u32::from_str_radix(c.trim_start_matches('#').get(..6)?, 16).ok()).unwrap_or(0xa1a1a6);
    rgba(v << 8 | 0xff)
}
pub fn bytes(c: Rgba) -> [u8; 3] {
    [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)
}
pub fn hsla(c: Rgba) -> Hsla {
    c.into()
}

// DirectWrite only kerns when it is asked to; Chrome always does. The window's root sets `KERNED` for everything.
pub static KERNED: LazyLock<FontFeatures> = LazyLock::new(|| FontFeatures(Arc::new(vec![("kern".into(), 1)])));
static TABULAR: LazyLock<FontFeatures> = LazyLock::new(|| FontFeatures(Arc::new(vec![("kern".into(), 1), ("tnum".into(), 1)])));

/// Room every scrolling page keeps on its right for the scrollbar.
pub const GUTTER: f32 = 12.0;
/// Paths, addresses and Riot's answers.
pub const MONO: &str = "Consolas";

/// How far a small label beside a large number is lifted so both stand on one line, in a row aligned to its end.
/// (GPUI's `items_baseline` lines up the boxes' bottoms, not the letters.) From the fonts' own ascent and descent.
pub fn beside(number: f32, size: f32, line: f32) -> Pixels {
    px((((number * 1.2).round() / 2.0 - 0.334 * number) - (line / 2.0 - 0.355 * size)).max(0.0).round())
}

/// The type styles of `styles.css`.
pub trait Type: Styled + Sized {
    fn face(self, family: &'static str, size: f32, line: f32) -> Self {
        self.font_family(SharedString::new_static(family)).text_size(px(size)).line_height(px(line))
    }
    /// `.t-title` with `text-page`: page titles.
    fn t_page(self, window_width: Pixels) -> Self {
        let s = (f32::from(window_width) * 0.0125 + 13.0).clamp(27.0, 34.0);
        self.face("SV Title", s, (s * 1.08).round())
    }
    fn t_title(self, size: f32) -> Self {
        self.face("SV Title", size, (size * 1.08).round())
    }
    fn t_head(self, size: f32) -> Self {
        self.face("SV Head", size, (size * 1.2).round())
    }
    /// Numbers that line up.
    fn t_num(self, size: f32) -> Self {
        self.face("SV Num", size, (size * 1.2).round()).font_features(TABULAR.clone())
    }
    fn tabular(self) -> Self {
        self.font_features(TABULAR.clone())
    }
    fn body(self, size: f32, line: f32) -> Self {
        self.face("SV Sans", size, line)
    }
    fn t_2xs(self) -> Self {
        self.body(11.0, 14.0)
    }
    fn t_xs(self) -> Self {
        self.body(12.0, 16.0)
    }
    fn t_sm(self) -> Self {
        self.body(13.0, 18.0)
    }
    fn t_base(self) -> Self {
        self.body(14.0, 20.0)
    }
    fn medium(self) -> Self {
        self.font_weight(FontWeight::MEDIUM)
    }
    fn semibold(self) -> Self {
        self.font_weight(FontWeight::SEMIBOLD)
    }
}
impl<T: Styled> Type for T {}
