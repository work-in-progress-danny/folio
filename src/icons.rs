//! Small vector icons (light, warmth, backlight) rasterised with 4x4 supersampling: a subpixel
//! is ink when it lies within half a stroke width of a segment (round caps and joins) or inside a
//! filled shape.

use crate::gfx::Canvas;
use std::f32::consts::PI;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    BulbOff,
    BulbOn,
    Sun,
    Moon,
    Power,
}

impl Glyph {
    /// Side in pixels of the square the icon is drawn in.
    pub fn size(self) -> i32 {
        match self {
            Glyph::Power => 36,
            _ => 46,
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
    /// Origin and edge of the view box.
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
    let size = g.size();
    let scale = size as f32 / s.view.2;
    let mut mask = Vec::with_capacity((size * size) as usize);
    for py in 0..size {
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
    static CACHE: [OnceLock<Vec<u8>>; 5] = [const { OnceLock::new() }; 5];
    let i = match g {
        Glyph::BulbOff => 0,
        Glyph::BulbOn => 1,
        Glyph::Sun => 2,
        Glyph::Moon => 3,
        Glyph::Power => 4,
    };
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
    for g in [Glyph::BulbOff, Glyph::BulbOn, Glyph::Sun, Glyph::Moon, Glyph::Power] {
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
        for g in [Glyph::BulbOff, Glyph::BulbOn, Glyph::Sun, Glyph::Moon, Glyph::Power] {
            let mut c = Canvas::new(60, 60, 255);
            draw(&mut c, g, 5, 5, 0);
            let n = c.data.iter().filter(|&&p| p < 128).count();
            assert!(n > 40, "{g:?} drew {n} dark pixels");
            // Nothing outside the icon's own square.
            let sz = g.size() as usize;
            for y in 0..60usize {
                for x in 0..60usize {
                    if x < 5 || y < 5 || x >= 5 + sz || y >= 5 + sz {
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

