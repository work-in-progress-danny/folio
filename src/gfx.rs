//! 8-bit grayscale canvas, font family and glyph cache.

use fontdue::{Font, FontSettings, Metrics};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    Regular,
    Italic,
    Bold,
    BoldItalic,
    /// Regular face of catalog family `n`, loaded only for the font list (see `Fonts::load_samples`).
    Sample(u8),
}

/// Font slots: 0..4 the active family, 4 the built-in Regular (glyph fallback), 5+ list samples.
const BUILTIN_SLOT: usize = 4;
const SAMPLE_SLOT: usize = 5;

impl Face {
    pub fn of(italic: bool, bold: bool) -> Face {
        match (italic, bold) {
            (false, false) => Face::Regular,
            (true, false) => Face::Italic,
            (false, true) => Face::Bold,
            (true, true) => Face::BoldItalic,
        }
    }

    fn idx(self) -> usize {
        match self {
            Face::Regular => 0,
            Face::Italic => 1,
            Face::Bold => 2,
            Face::BoldItalic => 3,
            Face::Sample(n) => SAMPLE_SLOT + n as usize,
        }
    }
}

pub const BUILTIN_NAME: &str = "Libertinus Serif";
const STYLES: [&str; 4] = ["Regular", "Italic", "Bold", "BoldItalic"];

/// Where a family's faces come from.
#[derive(Clone, Debug)]
pub enum Src {
    Builtin,
    Dir(PathBuf),
}

#[derive(Clone, Debug)]
pub struct FamilySpec {
    pub name: String,
    pub src: Src,
}

/// Path of `style` (`Regular`, ...) in `dir` with a .ttf or .otf extension, if present.
fn style_file(dir: &Path, style: &str) -> Option<PathBuf> {
    ["ttf", "otf", "TTF", "OTF"].iter().map(|e| dir.join(format!("{style}.{e}"))).find(|p| p.is_file())
}

fn load_file(p: &Path) -> Result<Font, String> {
    let bytes = std::fs::read(p).map_err(|e| format!("read {}: {e}", p.display()))?;
    Font::from_bytes(bytes, FontSettings::default()).map_err(|e| format!("{}: {e}", p.display()))
}

fn builtin_font(style: usize) -> Result<Font, String> {
    let bytes: &[u8] = match style {
        0 => include_bytes!("../assets/fonts/libertinus/Regular.ttf"),
        1 => include_bytes!("../assets/fonts/libertinus/Italic.ttf"),
        2 => include_bytes!("../assets/fonts/libertinus/Bold.ttf"),
        _ => include_bytes!("../assets/fonts/libertinus/BoldItalic.ttf"),
    };
    Font::from_bytes(bytes, FontSettings::default()).map_err(|e| e.to_string())
}

/// The built-in family plus every subdirectory of `dir` that has all four style files.
pub fn discover(dir: &Path) -> Vec<FamilySpec> {
    let mut found: Vec<FamilySpec> = Vec::new();
    match std::fs::read_dir(dir) {
        Ok(rd) => {
            for e in rd.flatten() {
                let p = e.path();
                let Some(name) = p.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
                if p.is_dir() && STYLES.iter().all(|s| style_file(&p, s).is_some()) {
                    found.push(FamilySpec { name, src: Src::Dir(p) });
                }
            }
        }
        Err(e) => log!("fonts dir {}: {e}", dir.display()),
    }
    found.sort_by_key(|f| f.name.to_lowercase());
    let mut all = vec![FamilySpec { name: BUILTIN_NAME.into(), src: Src::Builtin }];
    all.extend(found);
    all
}

/// The four faces of one family. The same family is used for book text and UI.
pub struct FontFamily {
    fonts: [Font; 4],
}

impl FontFamily {
    pub fn load(src: &Src) -> Result<FontFamily, String> {
        let one = |i: usize| -> Result<Font, String> {
            match src {
                Src::Builtin => builtin_font(i),
                Src::Dir(d) => {
                    let p = style_file(d, STYLES[i]).ok_or_else(|| format!("{}: no {} font file", d.display(), STYLES[i]))?;
                    load_file(&p)
                }
            }
        };
        Ok(FontFamily { fonts: [one(0)?, one(1)?, one(2)?, one(3)?] })
    }
}

struct Glyph {
    m: Metrics,
    bitmap: Vec<u8>,
}

type Key = (usize, char, u32);

/// Active font family, the catalog of installable families, and caches of rasterised
/// glyphs and advance widths. Only the active family's four faces, the built-in Regular
/// (fallback for missing glyphs) and, while the font list is open, one Regular per family
/// are held in memory.
pub struct Fonts {
    family: FontFamily,
    active: String,
    builtin: Font,
    catalog: Vec<FamilySpec>,
    samples: Vec<Option<Font>>,
    glyphs: RefCell<HashMap<Key, Rc<Glyph>>>,
    advances: RefCell<HashMap<Key, f32>>,
}

/// Characters that the fonts render poorly are mapped to simple ones.
fn normalise(c: char) -> char {
    match c {
        '\u{a0}' | '\u{2002}' | '\u{2003}' | '\u{2009}' | '\u{202f}' => ' ',
        c => c,
    }
}

impl Fonts {
    /// `catalog` should start with the built-in family; `want` is tried first and the
    /// built-in family is the fallback.
    pub fn new(catalog: Vec<FamilySpec>, want: &str) -> Result<Fonts, String> {
        let builtin = builtin_font(0)?;
        let fallback = FontFamily::load(&Src::Builtin)?;
        let mut f = Fonts {
            family: fallback,
            active: BUILTIN_NAME.to_string(),
            builtin,
            catalog,
            samples: Vec::new(),
            glyphs: RefCell::new(HashMap::new()),
            advances: RefCell::new(HashMap::new()),
        };
        if want != BUILTIN_NAME && !f.set_family(want) {
            log!("font {want:?} unavailable; using {BUILTIN_NAME}");
        }
        Ok(f)
    }

    pub fn catalog(&self) -> &[FamilySpec] {
        &self.catalog
    }

    pub fn active_name(&self) -> &str {
        &self.active
    }

    /// Switch the active family. On failure the current family stays. Invalidates caches.
    pub fn set_family(&mut self, name: &str) -> bool {
        if name == self.active {
            return true;
        }
        let Some(spec) = self.catalog.iter().find(|s| s.name == name).cloned() else { return false };
        let t = std::time::Instant::now();
        match FontFamily::load(&spec.src) {
            Ok(fam) => {
                self.family = fam;
                self.active = spec.name;
                self.glyphs.borrow_mut().clear();
                self.advances.borrow_mut().clear();
                log!("loaded family {name:?} in {} ms", t.elapsed().as_millis());
                true
            }
            Err(e) => {
                log!("font family {name:?}: {e}");
                false
            }
        }
    }

    /// Load every catalog family's Regular face for the font list.
    pub fn load_samples(&mut self) {
        let t = std::time::Instant::now();
        let mut ok = 0;
        self.samples = self
            .catalog
            .iter()
            .map(|s| {
                let f = match &s.src {
                    Src::Builtin => builtin_font(0),
                    Src::Dir(d) => style_file(d, "Regular").ok_or_else(|| "missing".to_string()).and_then(|p| load_file(&p)),
                };
                match f {
                    Ok(f) => {
                        ok += 1;
                        Some(f)
                    }
                    Err(e) => {
                        log!("sample {}: {e}", s.name);
                        None
                    }
                }
            })
            .collect();
        log!("loaded {ok}/{} sample faces in {} ms", self.catalog.len(), t.elapsed().as_millis());
    }

    /// Free the sample faces and their cached glyphs.
    pub fn drop_samples(&mut self) {
        self.samples = Vec::new();
        self.glyphs.borrow_mut().retain(|k, _| k.0 < SAMPLE_SLOT);
        self.advances.borrow_mut().retain(|k, _| k.0 < SAMPLE_SLOT);
    }

    /// Face for drawing catalog entry `i` in its own font (Regular if its sample is not loaded).
    pub fn sample_face(&self, i: usize) -> Face {
        match self.samples.get(i) {
            Some(Some(_)) if i < 250 => Face::Sample(i as u8),
            _ => Face::Regular,
        }
    }

    fn font(&self, slot: usize) -> &Font {
        match slot {
            0..=3 => &self.family.fonts[slot],
            BUILTIN_SLOT => &self.builtin,
            n => self.samples.get(n - SAMPLE_SLOT).and_then(|o| o.as_ref()).unwrap_or(&self.builtin),
        }
    }

    /// Pick the font that actually has a glyph for `c`: the face itself, the family's
    /// Regular, then the built-in Regular; else a space or '?'.
    fn resolve(&self, face: Face, c: char) -> (usize, char) {
        let has = |i: usize, c: char| self.font(i).lookup_glyph_index(c) != 0;
        let slot = face.idx();
        if has(slot, c) {
            (slot, c)
        } else if slot < 4 && has(0, c) {
            (0, c)
        } else if has(BUILTIN_SLOT, c) {
            (BUILTIN_SLOT, c)
        } else if c.is_whitespace() || c.is_control() {
            (slot, ' ')
        } else if has(slot, '?') {
            (slot, '?')
        } else {
            (BUILTIN_SLOT, '?')
        }
    }

    pub fn advance(&self, face: Face, px: f32, c: char) -> f32 {
        let c = normalise(c);
        let key = (face.idx(), c, px.to_bits());
        if let Some(a) = self.advances.borrow().get(&key) {
            return *a;
        }
        let (fi, rc) = self.resolve(face, c);
        let a = self.font(fi).metrics(rc, px).advance_width;
        self.advances.borrow_mut().insert(key, a);
        a
    }

    pub fn text_width(&self, face: Face, px: f32, text: &str) -> f32 {
        text.chars().map(|c| self.advance(face, px, c)).sum()
    }

    fn glyph(&self, face: Face, px: f32, c: char) -> Rc<Glyph> {
        let c = normalise(c);
        let key = (face.idx(), c, px.to_bits());
        if let Some(g) = self.glyphs.borrow().get(&key) {
            return g.clone();
        }
        let (fi, rc) = self.resolve(face, c);
        let (m, bitmap) = self.font(fi).rasterize(rc, px);
        let g = Rc::new(Glyph { m, bitmap });
        self.glyphs.borrow_mut().insert(key, g.clone());
        g
    }

    pub fn ascent(&self, face: Face, px: f32) -> f32 {
        self.font(face.idx()).horizontal_line_metrics(px).map(|m| m.ascent).unwrap_or(px * 0.8)
    }
}

impl crate::text::Measure for Fonts {
    fn width(&self, face: Face, px: f32, s: &str) -> f32 {
        self.text_width(face, px, s)
    }
}

pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

impl Canvas {
    pub fn new(w: u32, h: u32, fill: u8) -> Canvas {
        Canvas { w, h, data: vec![fill; (w * h) as usize] }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, v: u8) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w as i32);
        let y1 = (y + h).min(self.h as i32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        for yy in y0..y1 {
            let row = (yy as u32 * self.w) as usize;
            self.data[row + x0 as usize..row + x1 as usize].fill(v);
        }
    }

    pub fn hline(&mut self, x: i32, y: i32, len: i32, thick: i32, v: u8) {
        self.fill_rect(x, y, len, thick, v);
    }

    pub fn rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, thick: i32, v: u8) {
        self.fill_rect(x, y, w, thick, v);
        self.fill_rect(x, y + h - thick, w, thick, v);
        self.fill_rect(x, y, thick, h, v);
        self.fill_rect(x + w - thick, y, thick, h, v);
    }

    /// Blend `v` into pixel (x, y) with coverage `a` (0..=255), as `draw_text` does.
    pub fn blend(&mut self, x: i32, y: i32, v: u8, a: i32) {
        if a == 0 || x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let d = &mut self.data[(y as u32 * self.w + x as u32) as usize];
        let dv = *d as i32;
        *d = (dv + (v as i32 - dv) * a / 255) as u8;
    }

    /// Anti-aliased corner square of a rounded rectangle: the `r` x `r` pixels at (sx, sy), whose
    /// corner circle has its centre at (cx, cy). Covered = inside the circle of radius `r` and,
    /// when `inner` is given, outside the circle of that radius (4x4 supersampling).
    #[allow(clippy::too_many_arguments)]
    fn corner(&mut self, sx: i32, sy: i32, r: i32, cx: f32, cy: f32, inner: Option<f32>, v: u8) {
        let (ro, ri) = (r as f32, inner.unwrap_or(-1.0));
        for py in sy..sy + r {
            for px in sx..sx + r {
                let mut n = 0;
                for j in 0..4 {
                    for i in 0..4 {
                        let (dx, dy) = (px as f32 + (i as f32 + 0.5) / 4.0 - cx, py as f32 + (j as f32 + 0.5) / 4.0 - cy);
                        let d2 = dx * dx + dy * dy;
                        if d2 <= ro * ro && (inner.is_none() || d2 > ri * ri) {
                            n += 1;
                        }
                    }
                }
                self.blend(px, py, v, n * 255 / 16);
            }
        }
    }

    /// Rounded rectangle outline: straight edges are plain rectangles, the four corners are
    /// anti-aliased (inner radius = `r - thick`, at least 0).
    #[allow(clippy::too_many_arguments)]
    pub fn round_rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, thick: i32, r: i32, v: u8) {
        let r = r.min(w / 2).min(h / 2).max(0);
        if r == 0 {
            return self.rect_outline(x, y, w, h, thick, v);
        }
        let ri = (r - thick).max(0) as f32;
        self.fill_rect(x + r, y, w - 2 * r, thick, v);
        self.fill_rect(x + r, y + h - thick, w - 2 * r, thick, v);
        self.fill_rect(x, y + r, thick, h - 2 * r, v);
        self.fill_rect(x + w - thick, y + r, thick, h - 2 * r, v);
        let rf = r as f32;
        self.corner(x, y, r, x as f32 + rf, y as f32 + rf, Some(ri), v);
        self.corner(x + w - r, y, r, (x + w) as f32 - rf, y as f32 + rf, Some(ri), v);
        self.corner(x, y + h - r, r, x as f32 + rf, (y + h) as f32 - rf, Some(ri), v);
        self.corner(x + w - r, y + h - r, r, (x + w) as f32 - rf, (y + h) as f32 - rf, Some(ri), v);
    }

    /// Filled rounded rectangle with anti-aliased corners.
    pub fn round_rect_fill(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, v: u8) {
        let r = r.min(w / 2).min(h / 2).max(0);
        self.fill_rect(x + r, y, w - 2 * r, h, v);
        self.fill_rect(x, y + r, r, h - 2 * r, v);
        self.fill_rect(x + w - r, y + r, r, h - 2 * r, v);
        if r == 0 {
            return;
        }
        let rf = r as f32;
        self.corner(x, y, r, x as f32 + rf, y as f32 + rf, None, v);
        self.corner(x + w - r, y, r, (x + w) as f32 - rf, y as f32 + rf, None, v);
        self.corner(x, y + h - r, r, x as f32 + rf, (y + h) as f32 - rf, None, v);
        self.corner(x + w - r, y + h - r, r, (x + w) as f32 - rf, (y + h) as f32 - rf, None, v);
    }

    /// Draw `text` with its left edge at `x` and baseline at `baseline`.
    /// Returns the advance width.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(&mut self, fonts: &Fonts, face: Face, px: f32, x: f32, baseline: i32, text: &str, v: u8) -> f32 {
        let mut pen = x;
        for c in text.chars() {
            let g = fonts.glyph(face, px, c);
            let m = &g.m;
            let gx = pen.round() as i32 + m.xmin;
            let gy = baseline - m.height as i32 - m.ymin;
            for row in 0..m.height {
                let yy = gy + row as i32;
                if yy < 0 || yy >= self.h as i32 {
                    continue;
                }
                for col in 0..m.width {
                    let xx = gx + col as i32;
                    if xx < 0 || xx >= self.w as i32 {
                        continue;
                    }
                    let a = g.bitmap[row * m.width + col] as i32;
                    if a == 0 {
                        continue;
                    }
                    self.blend(xx, yy, v, a);
                }
            }
            pen += fonts.advance(face, px, c);
        }
        pen - x
    }
}
