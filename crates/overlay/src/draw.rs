//! The panel itself: solid black, a 1 px hairline, the map picture and two lines of text per half.

use crate::{Panel, Side, Size};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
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

pub struct Artist {
    d2d: ID2D1Factory,
    text: IDWriteFactory,
}

impl Artist {
    pub fn new() -> Result<Self> {
        unsafe { Ok(Self { d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?, text: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? }) }
    }

    fn layout(&self, s: &str, size: f32, weight: DWRITE_FONT_WEIGHT, tracking: f32) -> Result<(IDWriteTextLayout, f32)> {
        unsafe {
            let mut fonts = None;
            self.text.GetSystemFontCollection(&mut fonts, false)?;
            let has = |name| {
                let (mut i, mut found) = (0, false.into());
                fonts.as_ref().is_some_and(|f| f.FindFamilyName(name, &mut i, &mut found).is_ok()) && found.as_bool()
            };
            // Windows 10 has no Segoe UI Variable.
            let family = if has(w!("Segoe UI Variable Display")) { w!("Segoe UI Variable Display") } else { w!("Segoe UI") };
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
            let (b, bw) = self.layout(big, m.big, DWRITE_FONT_WEIGHT_SEMI_BOLD, -0.01)?;
            let (s, sw) = self.layout(small, m.small, DWRITE_FONT_WEIGHT_MEDIUM, 0.0)?;
            text.push((b, s, bw.max(sw), color));
        }
        let left = if icon.is_some() { 8.0 } else { m.pad };
        let icon_width = icon.map_or(0.0, |_| m.icon * 2.0 + m.gap);
        let words: f32 = text.iter().map(|t| t.2).sum();
        let between = text.len().saturating_sub(1) as f32 * (m.gap * 2.0 + 1.0);
        let width = left + icon_width + words + between + m.pad;

        let px = |v: f32| (v * scale).ceil() as i32;
        let (w, h) = (px(width), px(m.height));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).inspect_err(|_| _ = DeleteDC(dc))?;
            let out = Drawn { dc, bitmap, old: SelectObject(dc, bitmap.into()), bits: bits.cast(), width: w, height: h };

            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            // Software: one small still picture isn't worth waking the GPU for while a game runs.
            let t = self.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, pixelFormat: format, ..Default::default() })?;
            t.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
            t.BeginDraw();
            t.Clear(None);
            t.SetTransform(&Matrix3x2::scale(scale, scale));
            t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = |c: D2D1_COLOR_F| t.CreateSolidColorBrush(&c, None);
            let rounded = |l: f32, top: f32, r: f32, b: f32, radius: f32| D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: l, top, right: r, bottom: b }, radiusX: radius, radiusY: radius };
            let full = w as f32 / scale;
            t.FillRoundedRectangle(&rounded(0.0, 0.0, full, m.height, m.radius), &brush(rgba(0, 1.0))?);
            t.DrawRoundedRectangle(&rounded(0.5, 0.5, full - 0.5, m.height - 0.5, m.radius - 0.5), &brush(rgba(0xffffff, 0.12))?, 1.0, None);
            let mut x = left;
            if let Some(i) = icon {
                let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { alphaMode: D2D1_ALPHA_MODE_IGNORE, ..format }, dpiX: 96.0, dpiY: 96.0 };
                let picture = t.CreateBitmap(D2D_SIZE_U { width: i.width, height: i.height }, Some(i.bgra.as_ptr().cast()), i.width * 4, &props)?;
                let fill = t.CreateBitmapBrush(
                    &picture,
                    Some(&D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR }),
                    None,
                )?;
                let top = (m.height - m.icon) / 2.0;
                let (iw, ih) = (m.icon * 2.0, m.icon);
                fill.SetTransform(&Matrix3x2 { M11: iw / i.width as f32, M12: 0.0, M21: 0.0, M22: ih / i.height as f32, M31: x, M32: top });
                t.FillRoundedRectangle(&rounded(x, top, x + iw, top + ih, m.icon_radius), &fill);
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
            t.EndDraw(None, None)?;
            Ok(out)
        }
    }
}
