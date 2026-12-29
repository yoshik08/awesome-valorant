//! Skin renders with their soft shadow, and the light a tile stands on. Both were CSS in SexyVal (`drop-shadow`,
//! `radial-gradient`); GPUI has neither, so they are part of the picture.

use crate::Bitmap;
use fast_image_resize::images::Image;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use std::io::Cursor;

#[derive(Debug, thiserror::Error)]
pub enum ArtError {
    #[error("not a picture: {0}")]
    Decode(#[from] image::ImageError),
    #[error("couldn’t scale the picture")]
    Scale,
    #[error("not a drawing: {0}")]
    Drawing(#[from] resvg::usvg::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fit {
    /// All of the picture inside the box.
    Contain,
    /// The box filled, edges cut off.
    Cover,
}

/// CSS `drop-shadow(0 dy blur rgba(0, 0, 0, alpha))`, in the bitmap's own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub dy: f32,
    pub blur: f32,
    pub alpha: f32,
}

/// A bitmap and where its corner goes relative to the box it was made for (negative when a shadow reaches past it).
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub bitmap: Bitmap,
    pub x: i32,
    pub y: i32,
}

/// Decodes `bytes` for a box of `width` x `height` device pixels.
pub fn art(bytes: &[u8], width: u32, height: u32, fit: Fit, shadow: Option<Shadow>) -> Result<Placed, ArtError> {
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<') {
        return drawing(bytes, width.max(1), height.max(1));
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(image::ImageError::IoError)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader.decode()?.into_rgba8();
    let (sw, sh) = rgba.dimensions();
    let (width, height) = (width.max(1), height.max(1));
    let (rx, ry) = (width as f64 / f64::from(sw), height as f64 / f64::from(sh));
    let (w, h, options) = match fit {
        Fit::Contain => {
            let r = rx.min(ry);
            let size = |n: u32| ((f64::from(n) * r).round() as u32).max(1);
            (size(sw), size(sh), ResizeOptions::new())
        }
        Fit::Cover => (width, height, ResizeOptions::new().fit_into_destination(None)),
    };
    let src = Image::from_vec_u8(sw, sh, rgba.into_raw(), PixelType::U8x4).map_err(|_| ArtError::Scale)?;
    let mut dst = Image::new(w, h, PixelType::U8x4);
    // Scales with premultiplied alpha, so transparent edges don't pick up a dark or bright fringe.
    Resizer::new().resize(&src, &mut dst, &options.resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3))).map_err(|_| ArtError::Scale)?;
    drop(src);
    let mut bgra = dst.into_vec();
    bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
    let picture = Bitmap { width: w, height: h, bgra };
    let (x, y) = ((width as i32 - w as i32) / 2, (height as i32 - h as i32) / 2);
    Ok(match shadow {
        None => Placed { bitmap: picture, x, y },
        Some(s) => with_shadow(&picture, x, y, s),
    })
}

/// An SVG, whole inside the box. (GPUI would draw it at twice its size and keep that: 15 MB for a lineup map.)
fn drawing(bytes: &[u8], width: u32, height: u32) -> Result<Placed, ArtError> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default())?;
    let r = (width as f32 / tree.size().width()).min(height as f32 / tree.size().height());
    let side = |n: f32| ((n * r).round() as u32).max(1);
    let (w, h) = (side(tree.size().width()), side(tree.size().height()));
    let mut canvas = tiny_skia::Pixmap::new(w, h).ok_or(ArtError::Scale)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(r, r), &mut canvas.as_mut());
    let bgra = canvas.pixels().iter().map(|p| p.demultiply()).flat_map(|p| [p.blue(), p.green(), p.red(), p.alpha()]).collect();
    Ok(Placed { bitmap: Bitmap { width: w, height: h, bgra }, x: (width as i32 - w as i32) / 2, y: (height as i32 - h as i32) / 2 })
}

fn with_shadow(p: &Bitmap, x: i32, y: i32, s: Shadow) -> Placed {
    // CSS blurs with a standard deviation of half the radius; three box blurs are visually the same thing.
    let sigma = s.blur / 2.0;
    let radius = ((sigma * 1.88 + 0.5) / 2.0).round().max(1.0) as usize;
    let reach = radius * 3;
    let dy = s.dy.round().max(0.0) as usize;
    let (w, h) = (p.width as usize + reach * 2, p.height as usize + reach * 2 + dy);
    let mut alpha = vec![0u8; w * h];
    for row in 0..p.height as usize {
        for col in 0..p.width as usize {
            alpha[(row + reach + dy) * w + col + reach] = p.bgra[(row * p.width as usize + col) * 4 + 3];
        }
    }
    let mut scratch = vec![0u8; w * h];
    for _ in 0..3 {
        box_blur(&alpha, &mut scratch, w, h, radius, false);
        box_blur(&scratch, &mut alpha, w, h, radius, true);
    }
    let mut out = vec![0u8; w * h * 4];
    for (o, a) in out.as_chunks_mut::<4>().0.iter_mut().zip(&alpha) {
        o[3] = (f32::from(*a) * s.alpha).round() as u8;
    }
    for row in 0..p.height as usize {
        for col in 0..p.width as usize {
            let i = (row * p.width as usize + col) * 4;
            let src = &p.bgra[i..i + 4];
            let o = &mut out[((row + reach) * w + col + reach) * 4..][..4];
            let (sa, da) = (f32::from(src[3]) / 255.0, f32::from(o[3]) / 255.0);
            let a = sa + da * (1.0 - sa);
            if a > 0.0 {
                // The shadow is black, so only the picture adds colour.
                for c in 0..3 {
                    o[c] = (f32::from(src[c]) * sa / a).round() as u8;
                }
                o[3] = (a * 255.0).round() as u8;
            }
        }
    }
    Placed { bitmap: Bitmap { width: w as u32, height: h as u32, bgra: out }, x: x - reach as i32, y: y - reach as i32 }
}

fn box_blur(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, vertical: bool) {
    let (lines, len, step, stride) = if vertical { (w, h, w, 1) } else { (h, w, 1, w) };
    let n = (2 * r + 1) as u32;
    for line in 0..lines {
        let at = |i: usize| line * stride + i * step;
        let mut sum: u32 = (0..r.min(len)).map(|i| u32::from(src[at(i)])).sum();
        for i in 0..len {
            if i + r < len {
                sum += u32::from(src[at(i + r)]);
            }
            if i > r {
                sum -= u32::from(src[at(i - r - 1)]);
            }
            dst[at(i)] = ((sum + n / 2) / n) as u8;
        }
    }
}

/// `radial-gradient(ellipse rx ry at cx cy, color a0, color a1 mid, transparent end)` over a solid fill. Sizes are
/// fractions of the box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub radius: (f32, f32),
    pub center: (f32, f32),
    pub alpha: (f32, f32),
    pub mid: f32,
    pub end: f32,
}

impl Light {
    /// The skin tile (`SkinTile.tsx`).
    pub const TILE: Self = Self { radius: (0.78, 0.58), center: (0.5, 0.64), alpha: (0.3, 0.08), mid: 0.52, end: 0.74 };
    /// The stage of the skin sheet (`SkinDetail.tsx`).
    pub const STAGE: Self = Self { radius: (0.7, 0.6), center: (0.5, 0.58), alpha: (0.3, 0.07), mid: 0.55, end: 0.78 };
}

/// An opaque tile background. Dithered: at these alphas a plain 8-bit gradient shows rings on a black panel.
pub fn light(width: u32, height: u32, fill: [u8; 3], color: [u8; 3], l: Light) -> Bitmap {
    let (width, height) = (width.max(1), height.max(1));
    let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
    let mut noise = 0x9e37_79b9u32;
    for y in 0..height {
        let dy = ((y as f32 + 0.5) / height as f32 - l.center.1) / l.radius.1;
        for x in 0..width {
            let dx = ((x as f32 + 0.5) / width as f32 - l.center.0) / l.radius.0;
            let t = (dx * dx + dy * dy).sqrt();
            let a = if t < l.mid {
                l.alpha.0 + (l.alpha.1 - l.alpha.0) * t / l.mid
            } else if t < l.end {
                l.alpha.1 * (1.0 - (t - l.mid) / (l.end - l.mid))
            } else {
                0.0
            };
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let dither = if a > 0.0 { (noise >> 24) as f32 / 255.0 - 0.5 } else { 0.0 };
            for c in [2, 1, 0] {
                let v = f32::from(fill[c]) + (f32::from(color[c]) - f32::from(fill[c])) * a + dither;
                bgra.push(v.round().clamp(0.0, 255.0) as u8);
            }
            bgra.push(255);
        }
    }
    Bitmap { width, height, bgra }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, px: [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::from_pixel(w, h, image::Rgba(px)).write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn a_picture_is_decoded_at_the_size_it_is_shown() {
        let p = art(&png(512, 128, [10, 20, 30, 255]), 200, 100, Fit::Contain, None).unwrap();
        assert_eq!((p.bitmap.width, p.bitmap.height, p.x, p.y), (200, 50, 0, 25));
        assert_eq!(p.bitmap.bgra[..4], [30, 20, 10, 255]);
        let p = art(&png(512, 128, [1, 2, 3, 255]), 64, 64, Fit::Cover, None).unwrap();
        assert_eq!((p.bitmap.width, p.bitmap.height), (64, 64));
    }

    #[test]
    fn a_shadow_falls_below_the_picture_and_leaves_it_untouched() {
        let s = Shadow { dy: 16.0, blur: 24.0, alpha: 0.55 };
        let p = art(&png(100, 100, [200, 100, 50, 255]), 100, 100, Fit::Contain, Some(s)).unwrap();
        let at = |x: i32, y: i32| {
            let i = ((y - p.y) as usize * p.bitmap.width as usize + (x - p.x) as usize) * 4;
            <[u8; 4]>::try_from(&p.bitmap.bgra[i..i + 4]).unwrap()
        };
        assert_eq!(at(50, 50), [50, 100, 200, 255]);
        let below = at(50, 108);
        assert!(below[..3] == [0, 0, 0] && below[3] > 40, "{below:?}");
        assert!(at(50, -10)[3] < 8);
    }

    #[test]
    fn damaged_files_are_an_error() {
        let whole = png(64, 64, [1, 2, 3, 4]);
        for bad in [&b""[..], b"not a picture", &whole[..whole.len() / 2]] {
            assert!(art(bad, 10, 10, Fit::Contain, None).is_err());
        }
    }

    #[test]
    fn the_light_is_brightest_at_its_centre_and_gone_at_the_corners() {
        let b = light(200, 100, [11, 11, 13], [255, 90, 60], Light::TILE);
        let at = |x: usize, y: usize| b.bgra[(y * 200 + x) * 4 + 2];
        assert!(at(100, 64) > 70 && at(0, 0) == 11 && at(199, 0) == 11);
        assert!(b.bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }

    #[test]
    fn a_drawing_comes_at_the_size_of_the_box() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 500"><rect width="1000" height="500" fill="#ff8000"/></svg>"##;
        let p = art(svg, 100, 100, Fit::Contain, None).unwrap();
        assert_eq!((p.bitmap.width, p.bitmap.height, p.x, p.y, &p.bitmap.bgra[..4]), (100, 50, 0, 25, &[0, 128, 255, 255][..]));
        assert!(art(b"<svg", 10, 10, Fit::Contain, None).is_err());
    }
}
