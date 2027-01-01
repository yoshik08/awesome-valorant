//! Your own kills, read from the kill list in the top right corner of the recorded picture.
//!
//! Valorant tells no program about kills while you play. But it draws a yellow frame around every row of the list that is
//! yours: around the left portrait when you got the kill, around the right one when you died. So neither your name nor a
//! language is needed. Only this corner of the clip recorder's own picture is looked at, four times a second.
//!
//! Rows stand in fixed places, measured from the right edge in parts of the picture's height. A row stays for about five
//! seconds and moves up when an older one goes.

/// The corner at 1080 lines: this far from the right edge, and from here to there.
const WIDTH: f32 = 720.0;
const TOP: f32 = 88.0;
const BOTTOM: f32 = 296.0;
/// The first row's upper line, the distance to the next one's, and from a row's upper to its lower line.
const ROW_TOP: f32 = 96.0;
const PITCH: f32 = 39.0;
const TALL: f32 = 32.0;
pub const ROWS: usize = 5;
/// A row may be this far from its place: sizes are rounded, and a row that slides up is let be until it stands.
const SLACK: i32 = 3;

/// left, top, width and height of the corner in a picture of this size.
pub fn corner(width: u32, height: u32) -> (u32, u32, u32, u32) {
    let s = height as f32 / 1080.0;
    let (w, top, bottom) = (((WIDTH * s) as u32).min(width), (TOP * s) as u32, ((BOTTOM * s) as u32).min(height));
    (width - w, top, w, bottom.saturating_sub(top))
}

/// The corner's pixels, as they come from the graphics card.
pub struct Corner<'a> {
    pub bgra: &'a [u8],
    /// Bytes from one line to the next.
    pub pitch: usize,
    pub width: usize,
    pub lines: usize,
    /// Of the whole picture.
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mine {
    /// How far the row's left end is from the right edge, at 1080 lines. Names and the weapon decide it, so it tells rows
    /// apart.
    Kill(u32),
    Death,
}

/// Which rows are yours. `None`: something yellow covers the whole corner, and nothing can be said.
pub type Seen = Option<[Option<Mine>; ROWS]>;

type Rgb = (i32, i32, i32);
type Span = (usize, usize);

impl Corner<'_> {
    fn at(&self, x: usize, y: usize) -> Rgb {
        let i = y * self.pitch + x * 4;
        (self.bgra[i + 2].into(), self.bgra[i + 1].into(), self.bgra[i].into())
    }

    /// A length at 1080 lines, in this picture's pixels.
    fn px(&self, v: f32) -> i32 {
        (v * self.height as f32 / 1080.0).round() as i32
    }

    /// `to` up to `from` pixels from the right edge, at 1080 lines.
    fn off_right(&self, from: f32, to: f32) -> Span {
        let x = |v| self.width.saturating_sub(self.px(v) as usize);
        (x(from), x(to))
    }

    /// The mean of `f` in a box. Nothing outside the corner.
    fn mean(&self, (top, bottom): (i32, i32), (from, to): Span, step: usize, f: impl Fn(Rgb) -> i32) -> f32 {
        let (mut sum, mut n) = (0, 0);
        for y in (top.max(0)..bottom.min(self.lines as i32)).step_by(step) {
            for x in from..to.min(self.width) {
                sum += f(self.at(x, y as usize));
                n += 1;
            }
        }
        if n == 0 { 0.0 } else { sum as f32 / n as f32 }
    }

    fn share(&self, lines: (i32, i32), xs: Span, fits: impl Fn(Rgb) -> bool) -> f32 {
        self.mean(lines, xs, 3, |p| fits(p).into())
    }

    /// How much yellower a line is than what is above and below it. Scenery can be yellow too, but not in such a line.
    fn stands_out(&self, y: i32, xs: Span) -> f32 {
        let line = |y: i32| self.mean((y, y + 1), xs, 1, yellowness);
        let out = self.px(4.0).max(2);
        (-1..=1).map(|d| line(y + d) - line(y + d - out).max(line(y + d + out))).fold(f32::MIN, f32::max)
    }

    pub fn look(&self) -> Seen {
        let mut rows = [None; ROWS];
        if self.width < 200 || self.lines < 60 || self.bgra.len() < self.pitch * self.lines {
            return Some(rows);
        }
        // As yellow as the frames themselves. A sandy wall is half of that, and rows are easy to see in front of it.
        if self.mean((0, self.lines as i32), (0, self.width), 8, |p| (yellowness(p) > 75).into()) > 0.25 {
            return None;
        }
        for (n, row) in rows.iter_mut().enumerate() {
            let place = self.px(ROW_TOP - TOP + PITCH * n as f32);
            let inside = |top: i32| (top + self.px(7.0), top + self.px(TALL - 6.0));
            let Some((kill, meet)) = self.colours(inside(place)) else { continue };
            *row = (0..=SLACK).flat_map(|d| [place - d, place + d]).find_map(|top| {
                let (bottom, inside) = (top + self.px(TALL), inside(top));
                if kill { self.kill(top, bottom, inside, meet) } else { self.death(top, bottom, inside) }
            });
        }
        Some(rows)
    }

    /// Whether a row shows a kill by your team, and where the two teams' colours meet. They are see-through and fade away
    /// from there, so that is where they are looked for. Without a row this is all that is done.
    fn colours(&self, inside: (i32, i32)) -> Option<(bool, usize)> {
        let (from, to) = self.off_right(345.0, 70.0);
        let wide = self.px(32.0) as usize;
        let part = |x: usize, f: fn(Rgb) -> bool| self.share(inside, (x, x + 1), f);
        let columns: Vec<(f32, f32)> = (from..to).map(|x| (part(x, teal), part(x, red))).collect();
        let mean = |c: &[(f32, f32)]| {
            let sum = c.iter().fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            (sum.0 / c.len() as f32, sum.1 / c.len() as f32)
        };
        let mut best = (0.0, false, 0);
        for x in (wide..columns.len().saturating_sub(wide)).step_by(2) {
            let (left, right) = (mean(&columns[x - wide..x]), mean(&columns[x..x + wide]));
            for (kill, one, other) in [(true, left.0, right.1), (false, left.1, right.0)] {
                if one.min(other) > 0.4 && one + other > best.0 {
                    best = (one + other, kill, from + x);
                }
            }
        }
        // The spike or a teammate killed you: your team's colour on both sides, and no place where two meet.
        let mate = || self.share(inside, self.off_right(132.0, 88.0), teal) > 0.3;
        if best.0 > 0.0 { Some((best.1, best.2)) } else { mate().then_some((false, 0)) }
    }

    fn framed(&self, top: i32, bottom: i32, xs: Span) -> bool {
        let (upper, lower) = (self.stands_out(top, xs), self.stands_out(bottom, xs));
        // One of them can drown in a yellow wall or in video compression, both never by chance.
        upper.min(lower) > 3.0 && upper + lower > 18.0
    }

    /// How yellow a column is, in the paler of its halves: hair and jackets in portraits are yellow only in places.
    fn column(&self, x: usize, (top, bottom): (i32, i32)) -> f32 {
        let middle = (top + bottom) / 2;
        let half = |lines| self.mean(lines, (x, x + 1), 2, yellowness);
        half((top, middle)).min(half((middle, bottom)))
    }

    /// The killer's portrait is further left the longer the names are. In front of it is the scenery.
    fn kill(&self, top: i32, bottom: i32, inside: (i32, i32), meet: usize) -> Option<Mine> {
        let (beside, portrait) = (self.px(4.0).max(3) as usize, self.px(54.0) as usize);
        let nearest = meet.checked_sub(portrait + self.px(40.0) as usize)?;
        let upright = |x: usize| {
            let c = self.column(x, inside);
            c > 20.0 && c > self.column(x - beside, inside) + 10.0
        };
        let x = (beside..nearest).find(|&x| upright(x) && self.framed(top, bottom, (x + 2, x + portrait + portrait / 2)))?;
        Some(Mine::Kill((1080.0 * (self.width - x) as f32 / self.height as f32).round() as u32))
    }

    fn death(&self, top: i32, bottom: i32, inside: (i32, i32)) -> Option<Mine> {
        let beside = self.px(4.0).max(3) as usize;
        let (face, end) = self.off_right(78.0, 20.0);
        let ends = (end.saturating_sub(beside)..(end + beside).min(self.width)).any(|x| self.column(x, inside) > 20.0);
        (ends && self.framed(top, bottom, (face, end))).then_some(Mine::Death)
    }
}

/// 0 for anything that isn't yellow. The frame's is pale: some 90 on the graphics card, less after video compression.
fn yellowness((r, g, b): Rgb) -> i32 {
    if (r - g).abs() > 55 { 0 } else { (r.min(g) - b).max(0) }
}

fn teal((r, g, b): Rgb) -> bool {
    g > 85 && g - r > 18 && b > r && g >= b
}

fn red((r, g, b): Rgb) -> bool {
    r > 140 && r - g > 55 && r - b > 40
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEAL: [u8; 3] = [94, 184, 160];
    const RED: [u8; 3] = [240, 84, 84];
    const YELLOW: [u8; 3] = [234, 231, 130];

    /// A drawn picture: real ones show other players' names, and this repository is public. What is drawn here was first
    /// measured on 157 real frames.
    struct Screen {
        bgra: Vec<u8>,
        size: (usize, usize),
    }

    impl Screen {
        fn new(width: usize, height: usize, wall: [u8; 3]) -> Self {
            Self { bgra: [wall[2], wall[1], wall[0], 255].repeat(width * height), size: (width, height) }
        }
        /// A box at 1080 lines: from the right edge, and from the top.
        fn fill(&mut self, (from, to): (f32, f32), (top, bottom): (f32, f32), [r, g, b]: [u8; 3]) {
            let (w, h) = self.size;
            let s = h as f32 / 1080.0;
            let x = |v: f32| w - (v * s).round() as usize;
            for y in (top * s).round() as usize..((bottom * s).round() as usize).max((top * s).round() as usize + 1) {
                for x in x(from)..x(to).max(x(from) + 1) {
                    self.bgra[(y * w + x) * 4..][..3].copy_from_slice(&[b, g, r]);
                }
            }
        }
        /// Whoever killed at the left end `wide`, who died at the right, and a frame around one of them.
        fn row(mut self, n: f32, wide: f32, killer: [u8; 3], victim: [u8; 3], frame: Option<(f32, f32)>) -> Self {
            let top = ROW_TOP + n * PITCH;
            let row = (top, top + 33.0);
            self.fill((wide, 190.0), row, killer);
            self.fill((190.0, 20.0), row, victim);
            self.fill((wide, wide - 54.0), row, [60, 50, 60]);
            self.fill((74.0, 20.0), row, [60, 50, 60]);
            if let Some((from, to)) = frame {
                self.fill((from, to), (top, top + 2.0), YELLOW);
                self.fill((from, to), (top + 31.0, top + 33.0), YELLOW);
                let end = if from > 200.0 { (from, from - 2.0) } else { (to + 2.0, to) };
                self.fill(end, row, YELLOW);
            }
            self
        }
        fn look(&self) -> Seen {
            let (w, h) = self.size;
            let (x, y, cw, ch) = corner(w as u32, h as u32);
            let from = (y as usize * w + x as usize) * 4;
            Corner { bgra: &self.bgra[from..], pitch: w * 4, width: cw as usize, lines: ch as usize, height: h as u32 }.look()
        }
    }

    fn kills(s: &Screen) -> Vec<usize> {
        let rows = s.look().expect("not covered");
        (0..ROWS).filter(|i| matches!(rows[*i], Some(Mine::Kill(_)))).collect()
    }

    const WALL: [u8; 3] = [110, 92, 70];

    #[test]
    fn only_your_rows_count_at_every_size() {
        for (w, h) in [(1280, 720), (1280, 960), (1568, 1080), (1920, 1080), (2560, 1440), (3440, 1440), (3840, 2160)] {
            let screen = || Screen::new(w, h, WALL);
            let mine = Some((455.0, 360.0));
            assert_eq!(kills(&screen()), [] as [usize; 0], "{w}x{h}");
            assert_eq!(kills(&screen().row(0.0, 455.0, TEAL, RED, None)), [] as [usize; 0], "a teammate's, {w}x{h}");
            assert_eq!(kills(&screen().row(0.0, 455.0, TEAL, RED, mine)), [0], "{w}x{h}");
            let three = screen().row(0.0, 455.0, TEAL, RED, mine).row(1.0, 500.0, RED, TEAL, None).row(2.0, 455.0, TEAL, RED, mine);
            assert_eq!(kills(&three), [0, 2], "{w}x{h}");
            let died = screen().row(1.0, 420.0, RED, TEAL, Some((78.0, 20.0)));
            assert_eq!(died.look().unwrap()[1], Some(Mine::Death), "{w}x{h}");
            let spike = screen().row(0.0, 420.0, TEAL, TEAL, Some((78.0, 20.0)));
            assert_eq!(spike.look().unwrap()[0], Some(Mine::Death), "{w}x{h}");
        }
    }

    #[test]
    fn the_rows_width_tells_rows_apart() {
        let at = |wide: f32| Screen::new(1920, 1080, WALL).row(0.0, wide, TEAL, RED, Some((wide, wide - 95.0))).look().unwrap()[0];
        assert_eq!((at(455.0), at(390.0)), (Some(Mine::Kill(455)), Some(Mine::Kill(390))));
    }

    #[test]
    fn a_yellow_wall_and_a_yellow_jacket_are_no_kills() {
        let mut wall = Screen::new(1920, 1080, WALL).row(0.0, 455.0, TEAL, RED, None);
        wall.fill((600.0, 455.0), (60.0, 300.0), YELLOW);
        assert_eq!(kills(&wall), [] as [usize; 0]);
        let mut jacket = Screen::new(1920, 1080, WALL).row(0.0, 455.0, TEAL, RED, None);
        jacket.fill((455.0, 410.0), (106.0, 120.0), YELLOW);
        assert_eq!(kills(&jacket), [] as [usize; 0]);
        // A flash over everything says nothing at all.
        assert_eq!(Screen::new(1920, 1080, YELLOW).look(), None);
    }

    #[test]
    fn small_and_broken_pictures_are_nothing() {
        assert_eq!(Corner { bgra: &[], pitch: 2880, width: 720, lines: 208, height: 1080 }.look(), Some([None; ROWS]));
        let (x, y, w, h) = corner(640, 480);
        assert!(x + w == 640 && y + h <= 480);
        assert_eq!(Screen::new(320, 180, WALL).look(), Some([None; ROWS]));
    }
}
