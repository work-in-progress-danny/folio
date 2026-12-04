//! Generated ASCII-art covers for the sleep screen and the cover picker: a deterministic picture per
//! book, from a seed. Only +, -, *, /, sqrt, sin, cos and floor are used on floats (plus abs, min,
//! max and comparisons), so host and device agree in practice.

const TAU: f32 = 6.2831855;
const PI: f32 = 3.1415927;
/// Width of the virtual canvas the style constants are written for: x runs 0..60 across the picture,
/// y the same units downwards (so shapes are round whatever the cell aspect).
const VW: f32 = 60.0;

/// Where the title plate sits on the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    Top,
    Middle,
    Bottom,
}

/// A grid of printable ASCII, row-major, plus where the title plate goes.
pub struct Art {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<u8>,
    pub plate: Plate,
}

/// Stable seed for a book: FNV-1a 64 over title bytes, 0x1F, author bytes, 0x1F, `length` little-endian.
pub fn seed(title: &str, author: &str, length: u64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let parts = [title.as_bytes(), &[0x1F], author.as_bytes(), &[0x1F], &length.to_le_bytes()];
    for b in parts.iter().flat_map(|p| p.iter()) {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// splitmix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / 16_777_216.0
    }

    /// Uniform in [lo, hi).
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }

    /// Uniform integer in [lo, hi].
    fn int(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }

    fn coin(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Waves,
    Rings,
    Contours,
    Maze,
    Noise,
    WarpedNoise,
    RidgedNoise,
    Flow,
    FlowVoids,
    Plasma,
    Chladni,
    Quasicrystal,
    ZonePlate,
    StandingWaves,
    Spectrum,
    Voronoi,
    SlashField,
    OrderDisorder,
    Strokes,
    Carpet,
    Dither,
    WarpedSquares,
    Julia,
}

impl Style {
    /// Every style, in the order the picker steps through them.
    pub const ALL: [Style; 23] = [
        Style::Waves,
        Style::Rings,
        Style::Contours,
        Style::Maze,
        Style::Noise,
        Style::WarpedNoise,
        Style::RidgedNoise,
        Style::Flow,
        Style::FlowVoids,
        Style::Plasma,
        Style::Chladni,
        Style::Quasicrystal,
        Style::ZonePlate,
        Style::StandingWaves,
        Style::Spectrum,
        Style::Voronoi,
        Style::SlashField,
        Style::OrderDisorder,
        Style::Strokes,
        Style::Carpet,
        Style::Dither,
        Style::WarpedSquares,
        Style::Julia,
    ];

    /// Stable short name for storage (lowercase ASCII).
    pub fn key(self) -> &'static str {
        match self {
            Style::Waves => "waves",
            Style::Rings => "rings",
            Style::Contours => "contours",
            Style::Maze => "maze",
            Style::Noise => "noise",
            Style::WarpedNoise => "warped-noise",
            Style::RidgedNoise => "ridged-noise",
            Style::Flow => "flow",
            Style::FlowVoids => "flow-voids",
            Style::Plasma => "plasma",
            Style::Chladni => "chladni",
            Style::Quasicrystal => "quasicrystal",
            Style::ZonePlate => "zone-plate",
            Style::StandingWaves => "standing-waves",
            Style::Spectrum => "spectrum",
            Style::Voronoi => "voronoi",
            Style::SlashField => "slash-field",
            Style::OrderDisorder => "order-disorder",
            Style::Strokes => "strokes",
            Style::Carpet => "carpet",
            Style::Dither => "dither",
            Style::WarpedSquares => "warped-squares",
            Style::Julia => "julia",
        }
    }

    pub fn from_key(key: &str) -> Option<Style> {
        Style::ALL.iter().copied().find(|s| s.key() == key)
    }

    /// Name shown in the picker.
    pub fn name(self) -> &'static str {
        match self {
            Style::Waves => "Waves",
            Style::Rings => "Rings",
            Style::Contours => "Contours",
            Style::Maze => "Maze",
            Style::Noise => "Noise",
            Style::WarpedNoise => "Warped noise",
            Style::RidgedNoise => "Ridged noise",
            Style::Flow => "Flow",
            Style::FlowVoids => "Flow with voids",
            Style::Plasma => "Plasma",
            Style::Chladni => "Chladni",
            Style::Quasicrystal => "Quasicrystal",
            Style::ZonePlate => "Zone plate",
            Style::StandingWaves => "Standing waves",
            Style::Spectrum => "Spectrum",
            Style::Voronoi => "Voronoi",
            Style::SlashField => "Slash field",
            Style::OrderDisorder => "Order to disorder",
            Style::Strokes => "Strokes",
            Style::Carpet => "Carpet",
            Style::Dither => "Dither",
            Style::WarpedSquares => "Warped squares",
            Style::Julia => "Julia",
        }
    }

    /// Position in `ALL`.
    pub fn index(self) -> usize {
        Style::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }
}

const RAMPS: [&[u8]; 4] = [
    b" .:-=+*#%@",
    b" .,:;ox%#@",
    b" `.,:;~+=*oxX#%&@",
    b" -~=+<>",
];

/// Seed actually used for variation `variation` of a book (variation 0 is the book's own seed).
fn mix(seed: u64, variation: u32) -> u64 {
    if variation == 0 {
        seed
    } else {
        seed ^ (variation as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }
}

/// The style the seed picks when nothing is chosen (variation 0).
pub fn auto_style(seed: u64) -> Style {
    Style::ALL[(Rng(seed).next() % Style::ALL.len() as u64) as usize]
}

/// Style, ramp (dark to light or the reverse), plate and the generator state for the rest, all from the seed.
fn pick(seed: u64) -> (Style, Vec<u8>, Plate, Rng) {
    let mut r = Rng(seed);
    let style = Style::ALL[(r.next() % Style::ALL.len() as u64) as usize];
    let mut ramp = RAMPS[(r.next() % RAMPS.len() as u64) as usize].to_vec();
    if r.next() & 1 == 1 {
        ramp.reverse();
    }
    let plate = match r.next() % 3 {
        0 => Plate::Top,
        1 => Plate::Middle,
        _ => Plate::Bottom,
    };
    (style, ramp, plate, r)
}

fn ramp_char(ramp: &[u8], t: f32) -> u8 {
    let n = ramp.len();
    let i = (t.max(0.0).min(0.999) * n as f32) as usize;
    ramp.get(i).copied().unwrap_or(b' ')
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Lattice value in [0, 1) at integer point (x, y).
fn lattice(seed: u64, x: i32, y: i32) -> f32 {
    let mut r = Rng(seed ^ (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    r.next();
    r.f()
}

/// Smooth 2D value noise in [0, 1).
fn noise2(seed: u64, x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (smooth(x - x0), smooth(y - y0));
    let (ix, iy) = (x0 as i32, y0 as i32);
    let a = lattice(seed, ix, iy);
    let b = lattice(seed, ix + 1, iy);
    let c = lattice(seed, ix, iy + 1);
    let d = lattice(seed, ix + 1, iy + 1);
    let top = a + (b - a) * fx;
    let bot = c + (d - c) * fx;
    top + (bot - top) * fy
}

/// Fractal noise: `oct` octaves, halving amplitude, in [0, 1).
fn fbm(seed: u64, x: f32, y: f32, oct: u32) -> f32 {
    let (mut x, mut y, mut a, mut v, mut t) = (x, y, 0.5f32, 0.0f32, 0.0f32);
    for i in 0..oct {
        v += a * noise2(seed.wrapping_add(i as u64), x, y);
        t += a;
        x *= 2.0;
        y *= 2.0;
        a *= 0.5;
    }
    v / t
}

/// The grid and its mapping to the virtual canvas.
struct G {
    cols: usize,
    rows: usize,
    /// Cell height / cell width.
    aspect: f32,
}

impl G {
    /// Virtual (x, y) of the centre of cell (col, row): x in 0..60, y in the same units downwards.
    fn xy(&self, x: usize, y: usize) -> (f32, f32) {
        let cf = self.cols as f32;
        ((x as f32 + 0.5) / cf * VW, (y as f32 + 0.5) * self.aspect / cf * VW)
    }

    /// Virtual height of the picture.
    fn ymax(&self) -> f32 {
        self.rows as f32 * self.aspect / self.cols as f32 * VW
    }

    /// Field `f` at every cell, equalised to 0..1 (each value becomes its rank).
    fn field(&self, f: impl Fn(f32, f32) -> f32) -> Vec<f32> {
        let mut v = Vec::with_capacity(self.cols * self.rows);
        for y in 0..self.rows {
            for x in 0..self.cols {
                let (px, py) = self.xy(x, y);
                v.push(f(px, py));
            }
        }
        // Histogram equalisation: every tone of a ramp gets about the same share of cells.
        let mut sorted = v.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = sorted.len() as f32;
        for t in v.iter_mut() {
            let lo = sorted.partition_point(|&q| q < *t);
            let hi = sorted.partition_point(|&q| q <= *t);
            *t = (lo + hi) as f32 * 0.5 / n;
        }
        v
    }

    /// Shade the normalised field with `ramp`.
    fn shade(&self, out: &mut [u8], ramp: &[u8], f: impl Fn(f32, f32) -> f32) {
        for (o, t) in out.iter_mut().zip(self.field(f)) {
            *o = ramp_char(ramp, t);
        }
    }

    /// `levels` flat bands of the normalised field, cycling through `glyphs`.
    fn bands(&self, out: &mut [u8], levels: usize, glyphs: &[u8], f: impl Fn(f32, f32) -> f32) {
        for (o, t) in out.iter_mut().zip(self.field(f)) {
            *o = glyphs[((t * levels as f32) as usize) % glyphs.len()];
        }
    }
}

/// Direction character for the direction (tx, ty), y pointing down.
fn dirch(tx: f32, ty: f32) -> u8 {
    let (ax, ay) = (tx.abs(), ty.abs());
    if ay < 0.41 * ax {
        b'-'
    } else if ax < 0.41 * ay {
        b'|'
    } else if tx * ty > 0.0 {
        b'\\'
    } else {
        b'/'
    }
}

fn noise_style(r: &mut Rng, g: &G, out: &mut [u8], ramp: &[u8]) {
    let ns = r.next();
    let s = r.range(9.0, 18.0);
    let oct = 3 + r.int(0, 1) as u32;
    g.shade(out, ramp, |x, y| fbm(ns, x / s, y / s, oct));
}

fn warped_noise(r: &mut Rng, g: &G, out: &mut [u8], ramp: &[u8]) {
    let (s1, s2, s3) = (r.next(), r.next(), r.next());
    let s = r.range(12.0, 20.0);
    let k = r.range(2.5, 4.0);
    let three = r.coin();
    let f = |x: f32, y: f32| {
        let (px, py) = (x / s, y / s);
        let qx = fbm(s1, px, py, 4);
        let qy = fbm(s2, px + 5.2, py + 1.3, 4);
        fbm(s3, px + k * qx, py + k * qy, 4)
    };
    if three {
        g.bands(out, 3, b" .#", f);
    } else {
        g.shade(out, ramp, f);
    }
}

fn ridged_noise(r: &mut Rng, g: &G, out: &mut [u8], ramp: &[u8]) {
    let ns = r.next();
    let s = r.range(12.0, 22.0);
    g.shade(out, ramp, |x, y| {
        let (mut v, mut a, mut px, mut py) = (0.0f32, 0.5f32, x / s, y / s);
        for i in 0..4u64 {
            let q = 1.0 - (2.0 * noise2(ns.wrapping_add(i), px, py) - 1.0).abs();
            v += a * q * q;
            px *= 2.0;
            py *= 2.0;
            a *= 0.5;
        }
        v
    });
}

fn flow(r: &mut Rng, g: &G, out: &mut [u8], voids: bool) {
    let ns = r.next();
    let s = r.range(14.0, 26.0);
    let turns = r.range(1.5, 3.0);
    let (ms, s2) = (r.next(), r.range(7.0, 13.0));
    // Plain flow keeps a few small gaps so it never fills the grid solid.
    let gap = if voids { r.range(0.4, 0.55) } else { 0.06 };
    let mask = g.field(|x, y| fbm(ms, x / s2, y / s2, 2));
    for y in 0..g.rows {
        for x in 0..g.cols {
            if mask[y * g.cols + x] < gap {
                continue;
            }
            let (px, py) = g.xy(x, y);
            let a = fbm(ns, px / s, py / s, 3) * TAU * turns;
            out[y * g.cols + x] = dirch(a.cos(), a.sin());
        }
    }
}

fn plasma(r: &mut Rng, g: &G, out: &mut [u8], ramp: &[u8]) {
    let (kx, ky, kd, kr) = (r.range(4.0, 8.0), r.range(3.0, 7.0), r.range(5.0, 10.0), r.range(2.5, 5.0));
    let (cx, cy) = (r.range(0.3, 0.7) * VW, r.range(0.3, 0.7) * g.ymax());
    let ph = r.range(0.0, TAU);
    g.shade(out, ramp, |x, y| {
        (x / kx + ph).sin() + (y / ky).sin() + ((x + y) / kd).sin() + (((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt() / kr).sin()
    });
}

fn chladni(r: &mut Rng, g: &G, out: &mut [u8]) {
    let n = r.int(1, 7) as f32;
    let mut m = r.int(1, 7) as f32;
    if m == n {
        m = if n >= 7.0 { 1.0 } else { n + 1.0 };
    }
    let w = r.range(0.8, 1.5);
    let ym = g.ymax();
    for y in 0..g.rows {
        for x in 0..g.cols {
            let (px, py) = g.xy(x, y);
            let (u, v) = (px / VW * PI, py / ym * PI);
            let d = ((n * u).cos() * (m * v).cos() - (m * u).cos() * (n * v).cos()).abs() / w;
            out[y * g.cols + x] = if d < 0.12 {
                b'#'
            } else if d < 0.25 {
                b'*'
            } else if d < 0.4 {
                b':'
            } else if d < 0.55 {
                b'.'
            } else {
                b' '
            };
        }
    }
}

fn quasicrystal(r: &mut Rng, g: &G, out: &mut [u8], ramp: &[u8]) {
    let k = 5 + r.int(0, 2) as usize;
    let f = r.range(0.4, 0.65);
    let ph = r.range(0.0, TAU);
    let a0 = r.range(0.0, PI);
    let (cx, cy) = (VW / 2.0, g.ymax() / 2.0);
    let thresholded = r.coin();
    let val = |x: f32, y: f32| -> f32 {
        let mut s = 0.0;
        for i in 0..k {
            let a = a0 + PI * i as f32 / k as f32;
            s += ((x - cx) * a.cos() * f + (y - cy) * a.sin() * f + ph).cos();
        }
        s
    };
    if thresholded {
        g.shade(out, b"   .+#", val);
    } else {
        g.shade(out, ramp, val);
    }
}

fn zone_plate(r: &mut Rng, g: &G, out: &mut [u8], ramp: &[u8]) {
    let k = r.range(12.0, 30.0);
    let (cx, cy) = (r.range(0.3, 0.7) * VW, r.range(0.3, 0.7) * g.ymax());
    g.shade(out, ramp, |x, y| (((x - cx) * (x - cx) + (y - cy) * (y - cy)) / k).sin());
}

fn standing_waves(r: &mut Rng, g: &G, out: &mut [u8], ramp: &[u8]) {
    let (a, b, c, d) = (r.int(2, 6) as f32, r.int(2, 8) as f32, r.int(3, 8) as f32, r.int(2, 8) as f32);
    let w = r.range(0.4, 0.9);
    let ym = g.ymax();
    g.shade(out, ramp, |x, y| {
        let (u, v) = (x / VW * PI, y / ym * PI);
        (a * u).sin() * (b * v).sin() + w * (c * u).sin() * (d * v).sin()
    });
}

fn spectrum(r: &mut Rng, g: &G, out: &mut [u8]) {
    let ns = r.next();
    let f = r.range(2.0, 4.0);
    let w = r.range(0.2, 0.4);
    let sf = r.range(0.7, 1.4);
    let gain = r.range(0.75, 1.0);
    for x in 0..g.cols {
        if x % 3 == 2 {
            continue;
        }
        let band = (x / 3) as f32;
        let v = fbm(ns, band / f, 0.5, 3) * (1.0 - w) + w * (band * sf).sin().abs();
        let h = ((v * gain * g.rows as f32) as usize).min(g.rows);
        for k in 0..h {
            out[(g.rows - 1 - k) * g.cols + x] = if k + 1 < h { b'|' } else { b'.' };
        }
    }
}

fn voronoi(r: &mut Rng, g: &G, out: &mut [u8]) {
    let n = r.int(10, 18) as usize;
    let ym = g.ymax();
    let pts: Vec<(f32, f32)> = (0..n).map(|_| (r.range(0.0, VW), r.range(0.0, ym))).collect();
    let w = r.range(0.8, 1.4);
    for y in 0..g.rows {
        for x in 0..g.cols {
            let (px, py) = g.xy(x, y);
            let (mut d1, mut d2) = (f32::MAX, f32::MAX);
            for &(sx, sy) in &pts {
                let d = ((px - sx) * (px - sx) + (py - sy) * (py - sy)).sqrt();
                if d < d1 {
                    d2 = d1;
                    d1 = d;
                } else if d < d2 {
                    d2 = d;
                }
            }
            let e = (d2 - d1) / w;
            out[y * g.cols + x] = if e < 1.0 {
                b'#'
            } else if e < 2.2 {
                b'.'
            } else {
                b' '
            };
        }
    }
}

fn slash_field(r: &mut Rng, g: &G, out: &mut [u8]) {
    let ns = r.next();
    let a = r.range(0.0, TAU);
    let (ca, sa) = (a.cos(), a.sin());
    let floor = r.range(0.03, 0.1);
    let t = g.field(|x, y| x * ca + y * sa);
    for y in 0..g.rows {
        for x in 0..g.cols {
            let tt = t[y * g.cols + x];
            let p = tt * tt.sqrt().sqrt() * (1.0 - floor) + floor;
            if lattice(ns, x as i32, y as i32) < p {
                out[y * g.cols + x] = if lattice(ns ^ 0xA5, x as i32, y as i32) < 0.5 { b'/' } else { b'\\' };
            }
        }
    }
}

fn order_disorder(r: &mut Rng, g: &G, out: &mut [u8]) {
    let ns = r.next();
    let sharp = r.coin();
    for y in 0..g.rows {
        let ft = (y as f32 + 0.5) / g.rows as f32;
        let p = if sharp { ft * ft } else { ft * ft.sqrt() };
        for x in 0..g.cols {
            let rnd = lattice(ns, x as i32, y as i32) < p;
            out[y * g.cols + x] = if rnd {
                b"/\\-|"[(lattice(ns ^ 0x77, x as i32, y as i32) * 4.0) as usize & 3]
            } else if x % 2 == 0 {
                b'|'
            } else {
                b' '
            };
        }
    }
}

fn strokes(r: &mut Rng, g: &G, out: &mut [u8]) {
    let ns = r.next();
    let s = r.range(8.0, 14.0);
    let thr = r.range(0.55, 0.66);
    for y in 0..g.rows {
        for x in (0..g.cols).step_by(2) {
            let (px, py) = g.xy(x, y);
            if fbm(ns, px / s, py / s, 2) > thr {
                continue;
            }
            out[y * g.cols + x] = b"/\\|-"[(lattice(ns ^ 0x81, x as i32, y as i32) * 4.0) as usize & 3];
        }
    }
}

fn carpet_cell(mut x: u32, mut y: u32) -> bool {
    while x > 0 || y > 0 {
        if x % 3 == 1 && y % 3 == 1 {
            return false;
        }
        x /= 3;
        y /= 3;
    }
    true
}

fn carpet(r: &mut Rng, g: &G, out: &mut [u8]) {
    let invert = r.coin();
    let (ox, oy) = (r.int(0, 45) as u32, r.int(0, 25) as u32);
    for y in 0..g.rows {
        for x in 0..g.cols {
            let on = carpet_cell(x as u32 / 2 + ox, y as u32 + oy) != invert;
            if on {
                out[y * g.cols + x] = b'#';
            }
        }
    }
}

fn dither(r: &mut Rng, g: &G, out: &mut [u8]) {
    const BAYER: [[f32; 4]; 4] = [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];
    let a = r.int(0, 7) as f32 * TAU / 8.0 + 0.2;
    let (ca, sa) = (a.cos(), a.sin());
    let t = g.field(|x, y| x * ca + y * sa);
    for y in 0..g.rows {
        for x in 0..g.cols {
            if t[y * g.cols + x] > (BAYER[y % 4][x % 4] + 0.5) / 16.0 {
                out[y * g.cols + x] = b'#';
            }
        }
    }
}

/// Band width for `nb` filled bands out to distance `dmax`, at least 3 cells wide.
fn band_width(g: &G, dmax: f32, nb: u64) -> f32 {
    (dmax / (2.0 * nb as f32)).max(3.0 * VW / g.cols as f32)
}

fn warped_squares(r: &mut Rng, g: &G, out: &mut [u8]) {
    let ym = g.ymax();
    let (cx, cy) = (r.range(0.4, 0.6) * VW, r.range(0.4, 0.6) * ym);
    let nb = r.int(5, 9);
    let glyph = b"#*+%"[r.int(0, 3) as usize];
    let dmax = cx.max(VW - cx);
    let bw = band_width(g, dmax, nb);
    let edge = 2.0 * nb as f32 * bw;
    let (a, b) = (r.range(0.5, 0.8) * bw, r.range(0.5, 0.8) * bw);
    let (p, q) = (r.range(16.0, 26.0), r.range(16.0, 26.0));
    for y in 0..g.rows {
        for x in 0..g.cols {
            let (px, py) = g.xy(x, y);
            let dx = (px - cx + a * (py / p).sin()).abs();
            let dy = (py - cy + b * (px / q).sin()).abs();
            let d = dx.max(dy);
            if d < edge && (d / bw).floor() as i64 % 2 == 0 {
                out[y * g.cols + x] = glyph;
            }
        }
    }
}

/// Escape iteration (0..=40) of z under z^2 + c.
fn escape(mut zr: f32, mut zi: f32, cr: f32, ci: f32) -> u32 {
    for i in 0..40 {
        let t = zr * zr - zi * zi + cr;
        zi = 2.0 * zr * zi + ci;
        zr = t;
        if zr * zr + zi * zi > 4.0 {
            return i;
        }
    }
    40
}

fn julia(r: &mut Rng, g: &G, out: &mut [u8]) {
    // Connected sets with a substantial interior.
    const C: [(f32, f32); 4] = [(0.285, 0.01), (-0.123, 0.745), (-0.1, 0.651), (-0.4, 0.6)];
    let (cr, ci) = C[r.int(0, C.len() as u64 - 1) as usize];
    // A little jitter keeps shuffled variations apart without changing the shape class.
    let (cr, ci) = (cr + r.range(-0.012, 0.012), ci + r.range(-0.012, 0.012));
    // Bounding box of the set on a coarse grid.
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for j in 0..80 {
        for i in 0..80 {
            let (zr, zi) = (-2.0 + 4.0 * (i as f32 + 0.5) / 80.0, -2.0 + 4.0 * (j as f32 + 0.5) / 80.0);
            if escape(zr, zi, cr, ci) >= 14 {
                x0 = x0.min(zr);
                x1 = x1.max(zr);
                y0 = y0.min(zi);
                y1 = y1.max(zi);
            }
        }
    }
    if x1 < x0 {
        (x0, x1, y0, y1) = (-1.5, 1.5, -1.5, 1.5);
    }
    let (wc, hc) = ((x1 - x0).max(0.1), (y1 - y0).max(0.1));
    let ym = g.ymax();
    // Fit upright or turned a quarter, whichever fills the screen better.
    let upright = (VW * 0.92 / wc).min(ym * 0.92 / hc);
    let turned = (VW * 0.92 / hc).min(ym * 0.92 / wc);
    let rot = turned > upright;
    let s = upright.max(turned);
    let (mr, mi) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    const RAMP: &[u8] = b" .:-=+*";
    for y in 0..g.rows {
        for x in 0..g.cols {
            let (px, py) = g.xy(x, y);
            let (u, v) = ((px - VW / 2.0) / s, (py - ym / 2.0) / s);
            let (zr, zi) = if rot { (mr + v, mi - u) } else { (mr + u, mi + v) };
            let n = escape(zr, zi, cr, ci);
            out[y * g.cols + x] = if n >= 40 { b'#' } else { RAMP[((n as f32 / 12.0).min(0.999) * RAMP.len() as f32) as usize] };
        }
    }
}

/// Generate a `cols` x `rows` picture. `seed` is the book's seed, `style` overrides the style the
/// seed would pick (everything else still comes from the seeded generator), `variation` 0 is the
/// automatic cover and any other number a different picture of the same style. `aspect` = cell
/// height / cell width, so shapes come out round.
pub fn generate(seed: u64, style: Option<Style>, variation: u32, cols: usize, rows: usize, aspect: f32) -> Art {
    let (auto, ramp, plate, mut r) = pick(mix(seed, variation));
    let style = style.unwrap_or(auto);
    if cols == 0 || rows == 0 {
        return Art { cols: 0, rows: 0, cells: Vec::new(), plate };
    }
    let aspect = if aspect > 0.1 { aspect } else { 1.0 };
    let g = G { cols, rows, aspect };
    // Picture coordinates for the original four styles: u across 0..1, v down 0..vmax.
    let (cf, rf) = (cols as f32, rows as f32);
    let u_of = |x: usize| (x as f32 + 0.5) / cf;
    let v_of = |y: usize| (y as f32 + 0.5) * aspect / cf;
    let vmax = rf * aspect / cf;
    let mut cells = vec![b' '; cols * rows];
    let out = &mut cells[..];
    match style {
        Style::Waves => {
            let mut w = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); 3];
            for k in w.iter_mut() {
                let a = r.range(0.0, TAU);
                *k = (a.cos(), a.sin(), r.range(1.5, 5.0) * TAU, r.range(0.0, TAU));
            }
            g.shade(out, &ramp, |x, y| {
                let (u, v) = (x / VW, y / VW);
                w.iter().map(|&(cx, cy, f, ph)| (f * (u * cx + v * cy) + ph).sin()).sum::<f32>()
            });
        }
        Style::Rings => {
            let n = 1 + (r.next() % 3) as usize;
            let mut c = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); 3];
            for k in c.iter_mut().take(n) {
                *k = (r.range(0.0, 1.0), r.range(0.0, vmax), r.range(18.0, 42.0), r.range(0.0, TAU));
            }
            g.shade(out, &ramp, |x, y| {
                let (u, v) = (x / VW, y / VW);
                c.iter().take(n).map(|&(cx, cy, k, ph)| (((u - cx) * (u - cx) + (v - cy) * (v - cy)).sqrt() * k + ph).sin()).sum::<f32>()
            });
        }
        Style::Contours => {
            let ns = r.next();
            let f = r.range(2.5, 4.5);
            let bands = r.range(3.0, 7.0).floor();
            for y in 0..rows {
                for x in 0..cols {
                    let (u, v) = (u_of(x) * f, v_of(y) * f);
                    let n = (noise2(ns, u, v) + 0.5 * noise2(ns ^ 0x55, u * 2.0, v * 2.0)) / 1.5;
                    out[y * cols + x] = ramp_char(&ramp, fract(n * bands));
                }
            }
        }
        Style::Maze => {
            let ns = r.next();
            let f = r.range(2.0, 4.0);
            let bias = r.range(0.2, 0.4);
            let pockets = g.field(|x, y| noise2(ns ^ 0x33, x / VW * f * 1.3, y / VW * f * 1.3));
            for y in 0..rows {
                for x in 0..cols {
                    let n = noise2(ns, u_of(x) * f, v_of(y) * f);
                    let h = lattice(ns ^ 0x5A, x as i32, y as i32);
                    if pockets[y * cols + x] < 0.18 {
                        continue;
                    }
                    out[y * cols + x] = if n > 0.68 {
                        if h < 0.5 {
                            b'|'
                        } else {
                            b'-'
                        }
                    } else {
                        let p = if n < 0.32 { bias } else { 0.5 };
                        if h < p {
                            b'/'
                        } else {
                            b'\\'
                        }
                    };
                }
            }
        }
        Style::Noise => noise_style(&mut r, &g, out, &ramp),
        Style::WarpedNoise => warped_noise(&mut r, &g, out, &ramp),
        Style::RidgedNoise => ridged_noise(&mut r, &g, out, &ramp),
        Style::Flow => flow(&mut r, &g, out, false),
        Style::FlowVoids => flow(&mut r, &g, out, true),
        Style::Plasma => plasma(&mut r, &g, out, &ramp),
        Style::Chladni => chladni(&mut r, &g, out),
        Style::Quasicrystal => quasicrystal(&mut r, &g, out, &ramp),
        Style::ZonePlate => zone_plate(&mut r, &g, out, &ramp),
        Style::StandingWaves => standing_waves(&mut r, &g, out, &ramp),
        Style::Spectrum => spectrum(&mut r, &g, out),
        Style::Voronoi => voronoi(&mut r, &g, out),
        Style::SlashField => slash_field(&mut r, &g, out),
        Style::OrderDisorder => order_disorder(&mut r, &g, out),
        Style::Strokes => strokes(&mut r, &g, out),
        Style::Carpet => carpet(&mut r, &g, out),
        Style::Dither => dither(&mut r, &g, out),
        Style::WarpedSquares => warped_squares(&mut r, &g, out),
        Style::Julia => julia(&mut r, &g, out),
    }
    Art { cols, rows, cells, plate }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_is_stable_and_sensitive() {
        assert_eq!(seed("T", "A", 5), 0x56ca_f01f_7209_c975);
        let s = seed("Title", "Author", 1000);
        assert_ne!(s, seed("Title2", "Author", 1000));
        assert_ne!(s, seed("Title", "Author2", 1000));
        assert_ne!(s, seed("Title", "Author", 1001));
        // The separator keeps ("ab", "c") apart from ("a", "bc").
        assert_ne!(seed("ab", "c", 1), seed("a", "bc", 1));
    }

    #[test]
    fn keys_round_trip() {
        let mut seen = std::collections::HashSet::new();
        for s in Style::ALL {
            assert_eq!(Style::from_key(s.key()), Some(s));
            assert!(s.key().bytes().all(|b| b.is_ascii_lowercase() || b == b'-' || b.is_ascii_digit()));
            assert!(seen.insert(s.key()), "duplicate key {}", s.key());
            assert_eq!(Style::ALL[s.index()], s);
            assert!(!s.name().is_empty());
        }
        assert_eq!(Style::from_key("landscape"), None);
        assert_eq!(Style::from_key(""), None);
    }

    #[test]
    fn auto_style_matches_generate() {
        for sd in 0..40u64 {
            let a = generate(sd, None, 0, 40, 30, 1.7);
            let b = generate(sd, Some(auto_style(sd)), 0, 40, 30, 1.7);
            assert_eq!(a.cells, b.cells);
        }
    }

    #[test]
    fn every_style_is_well_formed_deterministic_and_not_blank() {
        for st in Style::ALL {
            for sd in 0..12u64 {
                for var in 0..3u32 {
                    let a = generate(sd * 7919 + 13, Some(st), var, 72, 56, 1.733);
                    let b = generate(sd * 7919 + 13, Some(st), var, 72, 56, 1.733);
                    assert_eq!((a.cols, a.rows, a.cells.len()), (72, 56, 72 * 56));
                    assert_eq!(a.cells, b.cells, "{st:?} not deterministic");
                    assert!(a.cells.iter().all(|c| (0x20..=0x7E).contains(c)), "{st:?} seed {sd} var {var}");
                    let ink = a.cells.iter().filter(|&&c| c != b' ').count() as f32 / a.cells.len() as f32;
                    assert!((0.03..=0.97).contains(&ink), "{st:?} seed {sd} var {var}: {:.1}% ink", ink * 100.0);
                }
            }
        }
    }

    #[test]
    fn variations_and_seeds_differ() {
        for st in Style::ALL {
            let a = generate(5, Some(st), 0, 72, 56, 1.733).cells;
            assert_ne!(a, generate(5, Some(st), 1, 72, 56, 1.733).cells, "{st:?} variation");
            assert_ne!(a, generate(6, Some(st), 0, 72, 56, 1.733).cells, "{st:?} seed");
        }
    }

    #[test]
    fn other_sizes_are_well_formed() {
        for st in Style::ALL {
            for sd in 0..4u64 {
                for (c, r) in [(60usize, 13usize), (1, 1), (1, 7), (9, 1), (3, 2)] {
                    let a = generate(sd, Some(st), sd as u32, c, r, 1.7);
                    assert_eq!(a.cells.len(), c * r, "{st:?} {c}x{r}");
                    assert!(a.cells.iter().all(|b| (0x20..=0x7E).contains(b)), "{st:?} {c}x{r}");
                }
                assert!(generate(sd, Some(st), 0, 0, 10, 1.5).cells.is_empty());
                assert!(generate(sd, Some(st), 0, 10, 0, 1.5).cells.is_empty());
                let _ = generate(sd, Some(st), 0, 3, 2, 0.0);
            }
        }
    }

    #[test]
    fn automatic_covers_use_many_styles_and_all_plates() {
        let mut styles = std::collections::HashSet::new();
        let mut plates = std::collections::HashSet::new();
        for s in 0..400u64 {
            let (st, _, pl, _) = pick(s);
            styles.insert(st);
            plates.insert(format!("{pl:?}"));
        }
        assert_eq!(styles.len(), Style::ALL.len());
        assert_eq!(plates.len(), 3);
    }

    /// Timing of `generate` at 72x56: `cargo test --release timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn timing() {
        for st in Style::ALL {
            let t = std::time::Instant::now();
            for sd in 0..10u64 {
                std::hint::black_box(generate(sd, Some(st), 0, 72, 56, 1.733));
            }
            println!("{:<16} {:8.3} ms", st.name(), t.elapsed().as_secs_f64() * 100.0);
        }
    }
}
