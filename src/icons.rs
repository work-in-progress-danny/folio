//! Small vector icons (light, warmth, backlight, menu symbols, battery) rasterised with 4x4 supersampling: a subpixel
//! is ink when it lies within half a stroke width of a segment (round caps and joins) or inside a
//! filled shape.

use crate::gfx::Canvas;
use std::f32::consts::PI;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    BulbOff,
    BulbOn,
    /// Clockwise circular arrow: refresh the e-ink screen.
    Refresh,
    Sun,
    Moon,
    Power,
    /// Bookshelf: back to the library.
    Shelf,
    /// Bulleted list: the index.
    List,
    /// Closed book: the cover.
    Book,
    /// Bookmark ribbon: go to the marked word.
    Bookmark,
    /// `Bookmark` drawn 30 px, for the reader menu's compact button.
    BookmarkSmall,
    /// Empty battery outline (44x24 view box), drawn 33x18; drawable in white on a dark box.
    BatteryEmpty,
    /// USB trident: the USB transfer screens' title symbol (drawn 60 px).
    Usb,
    /// Wi-Fi waves: the Wi-Fi transfer screens' title symbol (drawn 60 px).
    Wifi,
    /// `Usb` drawn 40 px, for the library menu's button.
    UsbSmall,
    /// `Wifi` drawn 40 px, for the library menu's button.
    WifiSmall,
}

impl Glyph {
    /// Every glyph, in cache order.
    pub const ALL: [Glyph; 16] = [
        Glyph::BulbOff,
        Glyph::BulbOn,
        Glyph::Refresh,
        Glyph::Sun,
        Glyph::Moon,
        Glyph::Power,
        Glyph::Shelf,
        Glyph::List,
        Glyph::Book,
        Glyph::Bookmark,
        Glyph::BookmarkSmall,
        Glyph::BatteryEmpty,
        Glyph::Usb,
        Glyph::Wifi,
        Glyph::UsbSmall,
        Glyph::WifiSmall,
    ];

    /// Width in pixels of the box the icon is drawn in (the side, for the square icons).
    pub fn size(self) -> i32 {
        match self {
            Glyph::Power => 36,
            Glyph::Shelf | Glyph::List | Glyph::Book | Glyph::Bookmark | Glyph::UsbSmall | Glyph::WifiSmall => 40,
            Glyph::BookmarkSmall => 30,
            Glyph::BatteryEmpty => 33,
            Glyph::Usb | Glyph::Wifi => 60,
            _ => 46,
        }
    }

    /// Height in pixels of the box the icon is drawn in.
    pub fn height(self) -> i32 {
        match self {
            Glyph::BatteryEmpty => 18,
            _ => self.size(),
        }
    }
}

type Pt = (f32, f32);
/// A disk: centre x, centre y, radius.
type Disk = (f32, f32, f32);

/// Curve flattening: segments per curve.
const STEPS: usize = 24;

/// What an icon is made of, in icon units.
struct Shape {
    /// Origin and width of the view box (its height follows from the icon's pixel aspect).
    view: (f32, f32, f32),
    stroke: f32,
    /// Polylines, stroked.
    lines: Vec<Vec<Pt>>,
    /// Closed polygons, filled (even-odd).
    fills: Vec<Vec<Pt>>,
    /// Crescent: inside disk A (centre, r) and outside disk B, both grown by half the stroke.
    crescent: Option<(Disk, Disk)>,
}

fn cubic(p0: Pt, p1: Pt, p2: Pt, p3: Pt) -> Vec<Pt> {
    (0..=STEPS)
        .map(|i| {
            let t = i as f32 / STEPS as f32;
            let u = 1.0 - t;
            let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
            (f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1))
        })
        .collect()
}

/// Points of the circle (c, r) from angle `a0` to `a1` (radians, y down).
fn arc(c: Pt, r: f32, a0: f32, a1: f32) -> Vec<Pt> {
    let n = STEPS * 2;
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

fn bulb_outline() -> Vec<Pt> {
    let mut p = cubic((11.0, 21.0), (8.0, 18.0), (7.0, 16.0), (7.0, 13.0));
    p.extend(arc((16.0, 13.0), 9.0, PI, 2.0 * PI));
    p.extend(cubic((25.0, 13.0), (25.0, 16.0), (24.0, 18.0), (21.0, 21.0)));
    p.push((11.0, 21.0));
    p
}

fn seg(a: Pt, b: Pt) -> Vec<Pt> {
    vec![a, b]
}

/// Closed polygon through `pts` (the first point repeated at the end).
fn closed(pts: &[Pt]) -> Vec<Pt> {
    let mut v = pts.to_vec();
    v.push(pts[0]);
    v
}

/// Small clockwise (y down) arc of radius r from p to q, like the SVG "A r r 0 0 1 q".
fn arc_to(p: Pt, q: Pt, r: f32) -> Vec<Pt> {
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let len = (dx * dx + dy * dy).sqrt();
    let h = (r * r - len * len / 4.0).sqrt();
    let c = ((p.0 + q.0) / 2.0 - dy / len * h, (p.1 + q.1) / 2.0 + dx / len * h);
    let a0 = (p.1 - c.1).atan2(p.0 - c.0);
    let mut a1 = (q.1 - c.1).atan2(q.0 - c.0);
    if a1 < a0 {
        a1 += 2.0 * PI;
    }
    arc(c, r, a0, a1)
}

/// Outline of the rounded rectangle (x, y, w, h) with corner radius r, clockwise from the top
/// edge's left end.
fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Pt> {
    let mut p = arc((x + r, y + r), r, PI, 1.5 * PI);
    p.extend(arc((x + w - r, y + r), r, 1.5 * PI, 2.0 * PI));
    p.extend(arc((x + w - r, y + h - r), r, 0.0, 0.5 * PI));
    p.extend(arc((x + r, y + h - r), r, 0.5 * PI, PI));
    p.push(p[0]);
    p
}

fn shape(g: Glyph) -> Shape {
    let light_view = (-4.0, -4.0, 40.0);
    let base = |lines: &mut Vec<Vec<Pt>>| {
        lines.push(seg((12.0, 25.0), (20.0, 25.0)));
        lines.push(seg((13.5, 29.0), (18.5, 29.0)));
    };
    let mut s = Shape { view: light_view, stroke: 2.6, lines: Vec::new(), fills: Vec::new(), crescent: None };
    match g {
        Glyph::BulbOff | Glyph::BulbOn => {
            s.lines.push(bulb_outline());
            base(&mut s.lines);
            if g == Glyph::BulbOn {
                s.fills.push(bulb_outline());
                for (a, b) in [((16.0, -3.0), (16.0, 0.0)), ((3.0, 13.0), (0.0, 13.0)), ((29.0, 13.0), (32.0, 13.0)), ((6.5, 3.5), (4.5, 1.5)), ((25.5, 3.5), (27.5, 1.5))] {
                    s.lines.push(seg(a, b));
                }
            }
        }
        Glyph::Refresh => {
            // About 270 degrees clockwise (y down: increasing angle) from the right of the top
            // gap round to its left end, which carries the arrowhead.
            let (c, r) = ((16.0f32, 16.0f32), 11.0f32);
            let (a0, a1) = (-15f32.to_radians(), 255f32.to_radians());
            s.lines.push(arc(c, r, a0, a1));
            let p = (c.0 + r * a1.cos(), c.1 + r * a1.sin());
            let n = (a1.cos(), a1.sin());
            let t = (-a1.sin(), a1.cos());
            let at = |along: f32, out: f32| (p.0 + along * t.0 + out * n.0, p.1 + along * t.1 + out * n.1);
            s.fills.push(vec![at(6.0, 0.0), at(-1.0, 5.5), at(-1.0, -5.5), at(6.0, 0.0)]);
        }
        Glyph::Sun => {
            s.lines.push(arc((16.0, 16.0), 6.0, 0.0, 2.0 * PI));
            for (a, b) in [
                ((16.0, 1.0), (16.0, 5.0)),
                ((16.0, 27.0), (16.0, 31.0)),
                ((1.0, 16.0), (5.0, 16.0)),
                ((27.0, 16.0), (31.0, 16.0)),
                ((5.4, 5.4), (8.2, 8.2)),
                ((23.8, 23.8), (26.6, 26.6)),
                ((5.4, 26.6), (8.2, 23.8)),
                ((23.8, 8.2), (26.6, 5.4)),
            ] {
                s.lines.push(seg(a, b));
            }
        }
        Glyph::Moon => {
            s.crescent = Some(((16.770, 15.592, 13.0), (26.920, 10.219, 10.0)));
        }
        Glyph::Power => {
            s.view = (0.0, 0.0, 30.0);
            s.stroke = 3.5;
            let c = (15.0, 15.1);
            let a0 = (7.5f32 - c.1).atan2(8.5 - c.0) + 2.0 * PI;
            let a1 = (7.5f32 - c.1).atan2(21.5 - c.0);
            // From the upper left, down round the bottom (decreasing angle), to the upper right.
            s.lines.push(arc(c, 10.0, a0, a1));
            s.lines.push(seg((15.0, 3.0), (15.0, 14.0)));
        }
        Glyph::Shelf => {
            s.view = (0.0, 0.0, 32.0);
            s.stroke = 3.0;
            s.lines.push(closed(&[(4.0, 5.0), (10.0, 5.0), (10.0, 27.0), (4.0, 27.0)]));
            s.lines.push(closed(&[(12.0, 9.0), (18.0, 9.0), (18.0, 27.0), (12.0, 27.0)]));
            s.lines.push(closed(&[(20.6, 11.0), (26.2, 9.5), (30.6, 26.5), (25.0, 28.0)]));
        }
        Glyph::List => {
            s.view = (0.0, 0.0, 32.0);
            s.stroke = 3.0;
            for y in [8.0, 16.0, 24.0] {
                s.lines.push(seg((5.0, y), (6.0, y)));
                s.lines.push(seg((12.0, y), (27.0, y)));
            }
        }
        Glyph::Book => {
            s.view = (0.0, 0.0, 32.0);
            s.stroke = 3.0;
            s.lines.push(closed(&[(7.0, 4.0), (25.0, 4.0), (25.0, 28.0), (7.0, 28.0)]));
            s.lines.push(seg((11.0, 4.0), (11.0, 28.0)));
            s.lines.push(closed(&[(15.0, 10.0), (21.0, 10.0), (21.0, 16.0), (15.0, 16.0)]));
        }
        Glyph::Bookmark | Glyph::BookmarkSmall => {
            s.view = (0.0, 0.0, 32.0);
            s.stroke = 3.0;
            s.lines.push(closed(&[(9.0, 4.0), (23.0, 4.0), (23.0, 28.0), (16.0, 22.0), (9.0, 28.0)]));
        }
        Glyph::Usb | Glyph::UsbSmall => {
            s.view = (0.0, 0.0, 32.0);
            s.stroke = 3.0;
            s.lines.push(seg((16.0, 25.0), (16.0, 7.0)));
            s.lines.push(vec![(16.0, 20.5), (9.5, 16.0), (9.5, 12.5)]);
            s.lines.push(vec![(16.0, 17.0), (22.5, 13.0), (22.5, 11.0)]);
            s.fills.push(closed(&[(16.0, 2.0), (20.5, 8.5), (11.5, 8.5)]));
            s.fills.push(closed(&[(7.5, 8.5), (11.5, 8.5), (11.5, 12.5), (7.5, 12.5)]));
            s.fills.push(arc((22.5, 9.0), 2.6, 0.0, 2.0 * PI));
            s.fills.push(arc((16.0, 27.0), 3.2, 0.0, 2.0 * PI));
        }
        Glyph::Wifi | Glyph::WifiSmall => {
            s.view = (0.0, 0.0, 32.0);
            s.stroke = 3.0;
            s.lines.push(arc_to((3.0, 12.5), (29.0, 12.5), 19.0));
            s.lines.push(arc_to((7.5, 17.0), (24.5, 17.0), 12.5));
            s.lines.push(arc_to((12.0, 21.5), (20.0, 21.5), 6.0));
            s.lines.push(seg((16.0, 26.5), (16.0, 26.5)));
        }
        Glyph::BatteryEmpty => {
            s.view = (0.0, 0.0, 44.0);
            s.stroke = 3.0;
            s.lines.push(rounded_rect(1.5, 1.5, 36.0, 21.0, 4.0));
            s.lines.push(seg((41.0, 8.0), (41.0, 16.0)));
        }
    }
    s
}

fn dist2_to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) };
    let (qx, qy) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    qx * qx + qy * qy
}

fn inside_polygon(p: Pt, poly: &[Pt]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn ink(s: &Shape, p: Pt) -> bool {
    let half2 = (s.stroke / 2.0) * (s.stroke / 2.0);
    if s.lines.iter().any(|l| l.windows(2).any(|w| dist2_to_segment(p, w[0], w[1]) <= half2)) {
        return true;
    }
    if s.fills.iter().any(|f| inside_polygon(p, f)) {
        return true;
    }
    if let Some((a, b)) = s.crescent {
        let g = s.stroke / 2.0;
        let d = |c: Disk| ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt();
        return d(a) <= a.2 + g && d(b) >= b.2 - g;
    }
    false
}

/// Coverage (0..=255) of each pixel of `g`'s square, row by row.
fn rasterise(g: Glyph) -> Vec<u8> {
    let s = shape(g);
    let (size, rows) = (g.size(), g.height());
    let scale = size as f32 / s.view.2;
    let mut mask = Vec::with_capacity((size * rows) as usize);
    for py in 0..rows {
        for px in 0..size {
            let mut n = 0;
            for j in 0..4 {
                for i in 0..4 {
                    let sx = (px as f32 + (i as f32 + 0.5) / 4.0) / scale + s.view.0;
                    let sy = (py as f32 + (j as f32 + 0.5) / 4.0) / scale + s.view.1;
                    if ink(&s, (sx, sy)) {
                        n += 1;
                    }
                }
            }
            mask.push((n * 255 / 16) as u8);
        }
    }
    mask
}

/// `g`'s coverage mask, rasterised on first use (the bulbs take tens of milliseconds on the Kobo).
fn mask(g: Glyph) -> &'static [u8] {
    static CACHE: [OnceLock<Vec<u8>>; 16] = [const { OnceLock::new() }; 16];
    let i = Glyph::ALL.iter().position(|&a| a == g).unwrap_or(0);
    CACHE[i].get_or_init(|| rasterise(g))
}

/// Draw `g` with its square's top-left corner at (x0, y0), in colour `v`, blended by coverage.
pub fn draw(canvas: &mut Canvas, g: Glyph, x0: i32, y0: i32, v: u8) {
    let size = g.size();
    for (k, &a) in mask(g).iter().enumerate() {
        if a > 0 {
            let k = k as i32;
            canvas.blend(x0 + k % size, y0 + k / size, v, a as i32);
        }
    }
}

/// Rasterise every icon now, so the first menu opens as fast as later ones.
pub fn warm_up() {
    for g in Glyph::ALL {
        mask(g);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dark(g: Glyph) -> usize {
        let mut c = Canvas::new(60, 60, 255);
        draw(&mut c, g, 5, 5, 0);
        c.data.iter().filter(|&&p| p < 128).count()
    }

    #[test]
    fn every_icon_draws_something_inside_its_box() {
        for g in Glyph::ALL {
            let mut c = Canvas::new(60, 60, 255);
            draw(&mut c, g, 5, 5, 0);
            let n = c.data.iter().filter(|&&p| p < 128).count();
            assert!(n > 40, "{g:?} drew {n} dark pixels");
            // Nothing outside the icon's own square.
            let (sz, sh) = (g.size() as usize, g.height() as usize);
            for y in 0..60usize {
                for x in 0..60usize {
                    if x < 5 || y < 5 || x >= 5 + sz || y >= 5 + sh {
                        assert_eq!(c.data[y * 60 + x], 255, "{g:?} at {x},{y}");
                    }
                }
            }
        }
    }

    #[test]
    fn lit_bulb_has_more_ink_than_the_outline() {
        assert!(dark(Glyph::BulbOn) > dark(Glyph::BulbOff));
    }
}

