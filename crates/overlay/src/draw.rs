//! The panels themselves. Map: solid black, a 1 px hairline, the map picture and two lines of text per half.

use crate::{Panel, Rank, Ranks, Side, Size};
use sv_media::Bitmap;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

/// The CSS of the original, in DIPs.
struct Metrics {
    height: f32,
    radius: f32,
    icon_radius: f32,
    gap: f32,
    pad: f32,
    big: f32,
    small: f32,
    icon: f32,
    separator_margin: f32,
}

fn metrics(s: Size) -> Metrics {
    match s {
        Size::Small => Metrics { height: 50.0, radius: 8.0, icon_radius: 4.0, gap: 12.0, pad: 16.0, big: 15.0, small: 10.5, icon: 36.0, separator_margin: 11.0 },
        Size::Medium => Metrics { height: 62.0, radius: 10.0, icon_radius: 5.0, gap: 14.0, pad: 20.0, big: 18.0, small: 11.5, icon: 46.0, separator_margin: 14.0 },
    }
}

const fn rgba(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: (rgb >> 16 & 255) as f32 / 255.0, g: (rgb >> 8 & 255) as f32 / 255.0, b: (rgb & 255) as f32 / 255.0, a }
}

/// A drawn panel: a 32-bit GDI bitmap, premultiplied, ready for `UpdateLayeredWindow`.
pub struct Drawn {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *const u8,
    pub width: i32,
    pub height: i32,
}

impl Drawn {
    /// A straight-alpha copy, for screenshots and tests.
    pub fn pixels(&self) -> sv_media::Bitmap {
        // SAFETY: a top-down 32-bit DIB of exactly this size, owned by `self`; GdiFlush ends any pending drawing.
        let raw = unsafe {
            _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.width * self.height * 4) as usize)
        };
        let mut bgra = raw.to_vec();
        for p in bgra.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[3] > 0) {
            for c in 0..3 {
                p[c] = (u32::from(p[c]) * 255 / u32::from(p[3])).min(255) as u8;
            }
        }
        sv_media::Bitmap { width: self.width as u32, height: self.height as u32, bgra }
    }
}

impl Drop for Drawn {
    fn drop(&mut self) {
        // SAFETY: created together in `Artist::draw`, freed once.
        unsafe {
            SelectObject(self.dc, self.old);
            _ = DeleteObject(self.bitmap.into());
            _ = DeleteDC(self.dc);
        }
    }
}

#[derive(Clone, Copy)]
enum Face {
    Display,
    Text,
}

pub struct Artist {
    d2d: ID2D1Factory,
    text: IDWriteFactory,
}

impl Artist {
    pub fn new() -> Result<Self> {
        unsafe { Ok(Self { d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?, text: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? }) }
    }

    fn layout(&self, s: &str, face: Face, size: f32, weight: DWRITE_FONT_WEIGHT, tracking: f32) -> Result<(IDWriteTextLayout, f32)> {
        unsafe {
            let mut fonts = None;
            self.text.GetSystemFontCollection(&mut fonts, false)?;
            let has = |name| {
                let (mut i, mut found) = (0, false.into());
                fonts.as_ref().is_some_and(|f| f.FindFamilyName(name, &mut i, &mut found).is_ok()) && found.as_bool()
            };
            // Windows 10 has no Segoe UI Variable.
            let name = match face {
                Face::Display => w!("Segoe UI Variable Display"),
                Face::Text => w!("Segoe UI Variable Text"),
            };
            let family = if has(name) { name } else { w!("Segoe UI") };
            let format = self.text.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let utf16: Vec<u16> = s.encode_utf16().collect();
            let layout = self.text.CreateTextLayout(&utf16, &format, 1000.0, 100.0)?;
            if tracking != 0.0 {
                layout.cast::<IDWriteTextLayout1>()?.SetCharacterSpacing(0.0, tracking * size, 0.0, DWRITE_TEXT_RANGE { startPosition: 0, length: utf16.len() as u32 })?;
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            Ok((layout, m.widthIncludingTrailingWhitespace))
        }
    }

    pub fn draw(&self, p: &Panel, size: Size, scale: f32) -> Result<Drawn> {
        let m = metrics(size);
        let mut blocks = Vec::new();
        if p.map.is_some() || p.found {
            let title = p.map.as_deref().unwrap_or("Match found");
            let note = match (&p.map, p.found) {
                (None, _) => "Loading map",
                (Some(_), true) => "Match found",
                _ => "Map",
            };
            blocks.push((title, note, rgba(0xffffff, 1.0)));
        }
        match p.side {
            Some(Side::Attack) => blocks.push(("Attack first", "Starting side", rgba(0xff4655, 1.0))),
            Some(Side::Defense) => blocks.push(("Defense first", "Starting side", rgba(0x4aa3ff, 1.0))),
            None => {}
        }
        let icon = p.icon.as_ref().filter(|_| p.map.is_some() || p.found);
        let mut text = Vec::new();
        for (big, small, color) in blocks {
            let (b, bw) = self.layout(big, Face::Display, m.big, DWRITE_FONT_WEIGHT_SEMI_BOLD, -0.01)?;
            let (s, sw) = self.layout(small, Face::Display, m.small, DWRITE_FONT_WEIGHT_MEDIUM, 0.0)?;
            text.push((b, s, bw.max(sw), color));
        }
        let left = if icon.is_some() { 8.0 } else { m.pad };
        let icon_width = icon.map_or(0.0, |_| m.icon * 2.0 + m.gap);
        let words: f32 = text.iter().map(|t| t.2).sum();
        let between = text.len().saturating_sub(1) as f32 * (m.gap * 2.0 + 1.0);
        let width = left + icon_width + words + between + m.pad;

        self.canvas(width, m.height, scale, |t| unsafe {
            let brush = |c: D2D1_COLOR_F| t.CreateSolidColorBrush(&c, None);
            let full = (width * scale).ceil() / scale;
            t.FillRoundedRectangle(&rounded(0.0, 0.0, full, m.height, m.radius), &brush(rgba(0, 1.0))?);
            t.DrawRoundedRectangle(&rounded(0.5, 0.5, full - 0.5, m.height - 0.5, m.radius - 0.5), &brush(rgba(0xffffff, 0.12))?, 1.0, None);
            let mut x = left;
            if let Some(i) = icon {
                let top = (m.height - m.icon) / 2.0;
                let (iw, ih) = (m.icon * 2.0, m.icon);
                picture(t, i, (x, top, iw, ih), m.icon_radius, 1.0)?;
                x += iw + m.gap;
            }
            // Two lines at 1.15 and 1.2 of their size with 1 px between, centred as a block.
            let (line, note_line) = (m.big * 1.15, m.small * 1.2);
            let top = (m.height - line - 1.0 - note_line) / 2.0;
            let faint = brush(rgba(0xffffff, 0.45))?;
            for (i, (big, small, width, color)) in text.iter().enumerate() {
                if i > 0 {
                    x += m.gap;
                    t.FillRectangle(&D2D_RECT_F { left: x, top: m.separator_margin, right: x + 1.0, bottom: m.height - m.separator_margin }, &brush(rgba(0xffffff, 0.12))?);
                    x += 1.0 + m.gap;
                }
                for (layout, y, height, b) in [(big, top, line, &brush(*color)?), (small, top + line + 1.0, note_line, &faint)] {
                    let mut lm = DWRITE_TEXT_METRICS::default();
                    layout.GetMetrics(&mut lm)?;
                    t.DrawTextLayout(Vector2 { X: x, Y: y + (height - lm.height) / 2.0 }, layout, b, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                x += width;
            }
            Ok(())
        })
    }

    /// Runs `paint` on a clear picture of this many DIPs.
    fn canvas(&self, width: f32, height: f32, scale: f32, paint: impl FnOnce(&ID2D1DCRenderTarget) -> Result<()>) -> Result<Drawn> {
        let (w, h) = ((width * scale).ceil() as i32, (height * scale).ceil() as i32);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).inspect_err(|_| _ = DeleteDC(dc))?;
            let out = Drawn { dc, bitmap, old: SelectObject(dc, bitmap.into()), bits: bits.cast(), width: w, height: h };
            // Software: one small still picture isn't worth waking the GPU for while a game runs.
            let t = self.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, pixelFormat: FORMAT, ..Default::default() })?;
            t.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
            t.BeginDraw();
            t.Clear(None);
            t.SetTransform(&Matrix3x2::scale(scale, scale));
            t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let painted = paint(&t);
            t.EndDraw(None, None)?;
            painted.map(|()| out)
        }
    }

    /// The ranks, and where the picture's top is on the canvas. Every column stands at the same place in every row.
    pub fn draw_ranks(&self, r: &Ranks, scale: f32) -> Result<(Drawn, f32)> {
        const HEAD: f32 = 26.0;
        const FOOT: f32 = 3.0;
        const PAD: f32 = 12.0;
        const PEAK: f32 = 58.0;
        const RANK: f32 = 118.0;
        const FORM: f32 = 5.0 * 8.0;
        let (_, top, width) = r.place;
        let row = r.row_height;
        let tiny = if row >= 40.0 { 10.5 } else { 9.5 };
        let mut boxes = Vec::new();
        let mut next = top;
        for g in &r.groups {
            let at = g.top.map_or(next, |t| t - HEAD);
            let height = HEAD + g.lines.len() as f32 * row + FOOT;
            boxes.push((at, height));
            next = at + height + 8.0;
        }
        let first = boxes.iter().map(|b| b.0).fold(f32::MAX, f32::min).min(top + 1e4);
        let last = boxes.iter().map(|b| b.0 + b.1).fold(first + 1.0, f32::max);
        let (bold, half, plain) = (DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL);
        let drawn = self.canvas(width, last - first, scale, |t| unsafe {
            let brush = |c: D2D1_COLOR_F| t.CreateSolidColorBrush(&c, None);
            let white = |a: f32| brush(rgba(0xffffff, a));
            let bar = |l: f32, y: f32, w: f32, h: f32, radius: f32, c: D2D1_COLOR_F| -> Result<()> {
                t.FillRoundedRectangle(&rounded(l, y, l + w, y + h, radius), &brush(c)?);
                Ok(())
            };
            // One line of text, centred on `mid`, cut off with dots where `room` ends. Says how wide it is.
            let say = |s: &str, size: f32, weight, tracking, x: f32, mid: f32, room: f32, c: D2D1_COLOR_F| -> Result<f32> {
                let (l, w) = self.layout(s, Face::Text, size, weight, tracking)?;
                if w > room {
                    l.SetMaxWidth(room.max(0.0))?;
                    let sign = self.text.CreateEllipsisTrimmingSign(&l)?;
                    l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &sign)?;
                }
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&mut m)?;
                t.DrawTextLayout(Vector2 { X: x, Y: mid - m.height / 2.0 }, &l, &brush(c)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                Ok(w)
            };
            let ink = |a: f32| rgba(0xffffff, a);
            for (g, (at, height)) in r.groups.iter().zip(&boxes) {
                let y = at - first;
                bar(0.0, y, width, *height, 10.0, rgba(0x08080a, 0.9))?;
                t.DrawRoundedRectangle(&rounded(0.5, y + 0.5, width - 0.5, y + height - 0.5, 9.5), &white(0.12)?, 1.0, None);
                let color = rgba(if g.enemy { 0xff4655 } else { 0x4aa3ff }, 1.0);
                bar(PAD, y + HEAD / 2.0 - 5.0, 3.0, 10.0, 1.5, color)?;
                say(&g.title.to_uppercase(), 11.0, bold, 0.08, PAD + 10.0, y + HEAD / 2.0, width, ink(0.75))?;
                if !g.note.is_empty() {
                    let (_, w) = self.layout(&g.note, Face::Text, 11.0, half, 0.0)?;
                    say(&g.note, 11.0, half, 0.0, width - PAD - w, y + HEAD / 2.0, w + 1.0, ink(0.6))?;
                }
                for (i, l) in g.lines.iter().enumerate() {
                    let y = y + HEAD + i as f32 * row;
                    let mid = y + (row + 1.0) / 2.0;
                    if l.me {
                        t.FillRectangle(&D2D_RECT_F { left: 1.0, top: y, right: width - 1.0, bottom: y + row - 1.0 }, &white(0.06)?);
                    }
                    t.FillRectangle(&D2D_RECT_F { left: PAD, top: y, right: width - PAD, bottom: y + 1.0 }, &white(0.07)?);
                    // Who queued together: one line down the edge, without a gap between neighbours.
                    if let Some(c) = l.party.and_then(party_color) {
                        let same = |n: Option<usize>| n.and_then(|n| g.lines.get(n)).is_some_and(|o| o.party == l.party);
                        let (up, down) = (if same(i.checked_sub(1)) { 0.0 } else { 6.0 }, if same(Some(i + 1)) { 0.0 } else { 6.0 });
                        t.FillRectangle(&D2D_RECT_F { left: 1.0, top: y + up, right: 4.0, bottom: y + row - down }, &brush(c)?);
                    }
                    // Two lines in one cell, or one in its middle.
                    let (upper, lower) = (mid - row * 0.18, mid + row * 0.22);
                    let mut x = PAD;
                    let face = (row - 10.0).min(28.0);
                    if let Some(a) = &l.agent {
                        bar(x, mid - face / 2.0, face, face, 6.0, ink(0.07))?;
                        picture(t, a, (x, mid - face / 2.0, face, face), 6.0, 1.0)?;
                    }
                    // Someone still choosing keeps the place free.
                    x += face + 9.0;
                    let mut right = width - PAD - PEAK;
                    let small = |s: &str, x: f32, c: D2D1_COLOR_F| say(s, tiny, half, 0.0, x, lower, 200.0, c);
                    match &l.peak {
                        Rank::Blank => {}
                        Rank::Words(w) => _ = say(w, 11.0, plain, 0.0, right + 21.0, mid, PEAK - 21.0, ink(0.4))?,
                        Rank::Is(name, icon) => {
                            if let Some(b) = icon {
                                picture(t, b, (right, mid - 8.5, 17.0, 17.0), 0.0, 0.9)?;
                            }
                            say(name, 11.0, half, 0.0, right + 21.0, upper, PEAK - 21.0, ink(0.75))?;
                            small("Peak", right + 21.0, ink(0.4))?;
                        }
                    }
                    right -= RANK;
                    match &l.rank {
                        Rank::Blank => {}
                        Rank::Words(w) => _ = say(w, 11.5, plain, 0.0, right + 31.0, mid, RANK - 35.0, ink(0.45))?,
                        Rank::Is(name, icon) => {
                            if let Some(b) = icon {
                                picture(t, b, (right, mid - 13.0, 26.0, 26.0), 0.0, 1.0)?;
                            }
                            let at = if l.rr.is_some() { upper } else { mid };
                            say(name, 12.5, bold, 0.0, right + 31.0, at, RANK - 35.0, tier_color(l.tier))?;
                            if let Some(rr) = &l.rr {
                                small(rr, right + 31.0, ink(0.55))?;
                            }
                        }
                    }
                    if r.groups.iter().any(|g| g.lines.iter().any(|l| !l.form.is_empty())) {
                        right -= FORM + 10.0;
                        for (n, w) in l.form.iter().take(5).enumerate() {
                            let c = match w {
                                Some(true) => rgba(0x3ddc84, 1.0),
                                Some(false) => rgba(0xff5a52, 1.0),
                                None => ink(0.3),
                            };
                            bar(right + n as f32 * 8.0, mid - 7.0, 4.5, 14.0, 2.2, c)?;
                        }
                    }
                    let room = right - x - 8.0;
                    let who = rgba(if l.me { 0xf5d76e } else { 0xffffff }, 1.0);
                    if l.facts.is_empty() {
                        say(&l.name, 13.0, bold, 0.0, x, mid, room, who)?;
                    } else {
                        say(&l.name, 13.0, bold, 0.0, x, upper, room, who)?;
                        say(&l.facts, tiny, half, 0.0, x, lower, room, ink(0.55))?;
                    }
                }
            }
            Ok(())
        })?;
        Ok((drawn, first))
    }
}

/// The colours of the ranks' own badges, light enough to read.
fn tier_color(tier: i64) -> D2D1_COLOR_F {
    rgba([0xb4b4b4, 0xc99a68, 0xd3dade, 0xf2cb62, 0x62cbd8, 0xcf9dff, 0x55dc9d, 0xff6f86, 0xfff0a0].get((tier / 3 - 1).max(-1) as usize).copied().filter(|_| tier > 2).unwrap_or(0xffffff), 1.0)
}

const FORMAT: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

fn party_color(c: char) -> Option<D2D1_COLOR_F> {
    let rgb = match c {
        'A' => 0x4aa3ff,
        'B' => 0xf5a623,
        'C' => 0xb48cff,
        'D' => 0x3ddc97,
        _ => return None,
    };
    Some(rgba(rgb, 1.0))
}

fn rounded(l: f32, top: f32, r: f32, b: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: l, top, right: r, bottom: b }, radiusX: radius, radiusY: radius }
}

/// A picture stretched over a box (x, y, width, height) with round corners.
fn picture(t: &ID2D1DCRenderTarget, i: &Bitmap, (x, y, w, h): (f32, f32, f32, f32), radius: f32, alpha: f32) -> Result<()> {
    let mut bgra = i.bgra.clone();
    for p in bgra.as_chunks_mut::<4>().0 {
        for c in 0..3 {
            p[c] = (u32::from(p[c]) * u32::from(p[3]) / 255) as u8;
        }
    }
    // SAFETY: `bgra` holds width x height x 4 bytes and outlives the call that copies it.
    unsafe {
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: FORMAT, dpiX: 96.0, dpiY: 96.0 };
        let b = t.CreateBitmap(D2D_SIZE_U { width: i.width, height: i.height }, Some(bgra.as_ptr().cast()), i.width * 4, &props)?;
        let fill = t.CreateBitmapBrush(
            &b,
            Some(&D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR }),
            None,
        )?;
        fill.SetOpacity(alpha);
        fill.SetTransform(&Matrix3x2 { M11: w / i.width as f32, M12: 0.0, M21: 0.0, M22: h / i.height as f32, M31: x, M32: y });
        t.FillRoundedRectangle(&rounded(x, y, x + w, y + h, radius), &fill);
    }
    Ok(())
}
