//! Shared UI context, view trait and drawing helpers.

use crate::display::{Display, Rect, Refresh};
use crate::gfx::{Canvas, Face, Fonts};
use crate::hw::Hw;
use crate::input::Event;
use crate::settings::Settings;
use crate::state::State;
use std::path::PathBuf;

pub const BLACK: u8 = 0;
pub const WHITE: u8 = 255;

/// Calibration aid: draw a small black square at each tap (Fast refresh).
pub const DEBUG_TAPS: bool = false;

/// Every `FULL_EVERY`th page turn is a full (flashing) refresh.
pub const FULL_EVERY: u32 = 8;

pub const EXIT_W: i32 = 220;
pub const EXIT_H: i32 = 100;
pub const EXIT_Y: i32 = 15;
pub const MARGIN: i32 = 80;

/// Button label size: starts here and shrinks in 2px steps to the floor to fit.
const BUTTON_PX: f32 = 40.0;
const BUTTON_MIN_PX: f32 = 28.0;
/// Button box: outline thickness and padding around the label.
const BOX_LINE: i32 = 3;
const BOX_PAD_H: i32 = 18;
const BOX_PAD_V: i32 = 10;
/// Edge of the square holding a drawn icon (about the cap height of 40px text).
const ICON: i32 = 28;
/// Corner radius of boxes, cards, checkboxes and plates.
pub const RADIUS: i32 = 6;
/// Room kept down and to the left of a button box, in pixels. Buttons are flat (no shadow) but
/// the layout still leaves this gap, where the hard shadow used to be.
pub const SHADOW: i32 = 6;
/// Cards (panels): room kept left of and below a card (it used to hold a shadow), and the
/// outline thickness. Cards are flat.
pub const CARD_SHADOW: i32 = 12;
pub const CARD_LINE: i32 = 4;
/// Icon-and-label buttons (`symbol_button`): gap between icon and label, and the "Aa" symbol size.
const SYMBOL_GAP: i32 = 12;
const AA_PX: f32 = 38.0;
/// The compact button (`compact_button`): label size, side padding, vertical padding, and the gap
/// between glyph and label.
const COMPACT_PX: f32 = 30.0;
const COMPACT_PAD_H: i32 = 16;
const COMPACT_PAD_V: i32 = 10;
const COMPACT_GAP: i32 = 10;
/// Grey of a disabled button's outline, glyph and label.
pub const DISABLED_GREY: u8 = 153;
/// Edge of the glyph drawn in a `symbol_button`.
const SYMBOL_ICON: i32 = 40;
/// Level cells: gap between neighbours (3 px each side of a cell) and cell height.
const CELL_GAP: i32 = 6;
const CELL_H: i32 = 40;
const LEVEL_BARS: i32 = 20;
/// Edge of a square icon key (backlight, light and warmth controls).
pub const KEY: i32 = 72;
/// Hit boxes of the - / + controls.
pub const CTRL_W: i32 = 130;
pub const CTRL_H: i32 = 84;

/// What a `symbol_button` shows before its label: a drawn glyph (40 px) or the text "Aa".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Symbol {
    Glyph(crate::icons::Glyph),
    Aa,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Menu,
    Close,
}

pub struct Ctx<'a> {
    pub display: &'a mut dyn Display,
    pub canvas: Canvas,
    pub fonts: Fonts,
    pub state: State,
    pub covers: crate::covers::Covers,
    pub marks: crate::marks::Marks,
    pub settings: Settings,
    pub root: PathBuf,
    pub state_dir: PathBuf,
    pub hw: &'a mut dyn Hw,
    /// Wi-Fi transfer is installed: the library menu shows its button.
    pub wifi_available: bool,
    /// The next `present_screen` is a full (flashing) refresh instead of a partial one: set
    /// for the first screen at launch and for the redraw after waking, which replace a screen
    /// (Kobo's, or the dark sleep poster) that a partial update would leave ghosts of.
    pub flash_next: bool,
}

/// What the status line shows: "HH:MM \u{b7} NN%", with a charging marker before the percentage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub charging: bool,
}

pub const STATUS_PX: f32 = 28.0;
/// Charging marker: Greek koppa.
const BOLT: &str = "\u{3df}";
const BOLT_GAP: i32 = 6;

impl Ctx<'_> {
    pub fn w(&self) -> i32 {
        self.canvas.w as i32
    }

    pub fn h(&self) -> i32 {
        self.canvas.h as i32
    }

    pub fn present(&mut self, rect: Rect, mode: Refresh) {
        log!("present {rect:?} {mode:?}");
        self.display.present(&self.canvas, rect, mode);
    }

    pub fn present_all(&mut self, mode: Refresh) {
        let r = Rect { x: 0, y: 0, w: self.canvas.w, h: self.canvas.h };
        self.present(r, mode);
    }

    /// Present a whole new screen (a view opening, closing or being redrawn): a partial
    /// update with no flash, or a full refresh when `flash_next` is set.
    pub fn present_screen(&mut self) {
        let mode = if std::mem::take(&mut self.flash_next) { Refresh::Full } else { Refresh::Page };
        self.present_all(mode);
    }

    pub fn clear(&mut self) {
        let (w, h) = (self.w(), self.h());
        self.canvas.fill_rect(0, 0, w, h, WHITE);
    }

    /// Draw text with its baseline at `baseline`, left edge at `x`.
    pub fn text(&mut self, face: Face, px: f32, x: f32, baseline: i32, s: &str) -> f32 {
        self.canvas.draw_text(&self.fonts, face, px, x, baseline, s, BLACK)
    }

    /// `text` in grey `v` instead of black.
    pub fn text_grey(&mut self, face: Face, px: f32, x: f32, baseline: i32, s: &str, v: u8) -> f32 {
        self.canvas.draw_text(&self.fonts, face, px, x, baseline, s, v)
    }

    /// Draw text horizontally centred in [x, x+w), baseline given.
    pub fn text_centered(&mut self, face: Face, px: f32, x: i32, w: i32, baseline: i32, s: &str) {
        let tw = self.fonts.text_width(face, px, s);
        self.text(face, px, x as f32 + (w as f32 - tw) / 2.0, baseline, s);
    }

    /// Descent used for button boxes: a fixed fraction of the size, so box heights never depend
    /// on a label's glyphs.
    fn descent(px: f32) -> f32 {
        px * 0.25
    }

    /// Height of every button box: set by the 40px text size only.
    fn box_h(&self) -> i32 {
        box_height(&self.fonts)
    }

    /// Flat box at (x, y, w, h): a `fill` rounded face and a `BOX_LINE` outline in `ink` (no
    /// shadow; a pressed box is shown by its fill, e.g. black). Clears the area the old shadow
    /// used (x - SHADOW .. x + w, y .. y + h + SHADOW) first, so redrawing is clean.
    fn raised(&mut self, (x, y, w, h): (i32, i32, i32, i32), _pressed: bool, fill: u8, ink: u8) {
        self.canvas.fill_rect(x - SHADOW, y, w + SHADOW, h + SHADOW, WHITE);
        self.canvas.round_rect_fill(x, y, w, h, RADIUS, fill);
        if fill != BLACK {
            self.canvas.round_rect_outline(x, y, w, h, BOX_LINE, RADIUS, ink);
        }
    }

    /// Raised box of `bw` x `box_h()` centred in the rect (or flush right), after clearing the
    /// whole rect. The unpressed box is moved up/right just enough that its shadow stays inside the
    /// rect; the pressed one occupies the shadow's place. Returns the (x, y, w, h) where the box
    /// is drawn (content goes inside it).
    fn draw_box(&mut self, r: (i32, i32, i32, i32), bw: i32, flush_right: bool, pressed: bool) -> (i32, i32, i32, i32) {
        let (x, y, w, h) = r;
        self.canvas.fill_rect(x, y, w, h, WHITE);
        let bh = self.box_h();
        let mut bx = if flush_right { x + w - bw } else { x + (w - bw) / 2 };
        let mut by = y + (h - bh) / 2;
        // Keep the shadow (SHADOW left of and below the box) inside the rect when there is room.
        bx = bx.max(x + SHADOW).min(x + w - bw).max(x);
        by = by.min(y + h - bh - SHADOW).max(y);
        self.raised((bx, by, bw, bh), pressed, WHITE, BLACK);
        (bx, by, bw, bh)
    }

    /// Boxed button: the label in a thin outline that hugs it. The text shrinks (40px down to
    /// 28px) until the box fits the rect; the box height depends only on the 40px metrics.
    pub fn button(&mut self, r: (i32, i32, i32, i32), label: &str) {
        self.draw_button(r, label, false, false);
    }

    /// `button` in its pressed state (no shadow, shifted down-left): flash it on tap.
    #[allow(dead_code)] // used by the screen restyle that follows
    pub fn button_pressed(&mut self, r: (i32, i32, i32, i32), label: &str) {
        self.draw_button(r, label, false, true);
    }

    /// Like `button`, with the box flush with the right edge of the rect (header buttons).
    pub fn button_right(&mut self, r: (i32, i32, i32, i32), label: &str) {
        self.draw_button(r, label, true, false);
    }

    /// `button_right` in its pressed state.
    #[allow(dead_code)] // used by the screen restyle that follows
    pub fn button_right_pressed(&mut self, r: (i32, i32, i32, i32), label: &str) {
        self.draw_button(r, label, true, true);
    }

    fn draw_button(&mut self, r: (i32, i32, i32, i32), label: &str, flush_right: bool, pressed: bool) {
        let mut px = BUTTON_PX;
        while px > BUTTON_MIN_PX && self.fonts.text_width(Face::Regular, px, label) + (2 * BOX_PAD_H) as f32 > (r.2 - 8) as f32 {
            px -= 2.0;
        }
        let tw = self.fonts.text_width(Face::Regular, px, label);
        let bw = (tw.ceil() as i32 + 2 * BOX_PAD_H).min(r.2);
        let (bx, by, bw, bh) = self.draw_box(r, bw, flush_right, pressed);
        let base = by + bh / 2 + ((self.fonts.ascent(Face::Regular, px) - Self::descent(px)) / 2.0).round() as i32;
        self.text_centered(Face::Regular, px, bx, bw, base, label);
    }

    /// Width of the box `icon_button` draws for the header icons.
    pub fn icon_button_width(&self) -> f32 {
        (ICON + 2 * BOX_PAD_H) as f32
    }

    /// Boxed button whose icon is drawn from rectangles, so it looks the same with every font.
    /// Drawn flush with the right edge of the rect.
    pub fn icon_button(&mut self, r: (i32, i32, i32, i32), icon: Icon) {
        self.draw_icon_button(r, icon, true, false);
    }

    /// `icon_button` in its pressed state.
    #[allow(dead_code)] // used by the screen restyle that follows
    pub fn icon_button_pressed(&mut self, r: (i32, i32, i32, i32), icon: Icon) {
        self.draw_icon_button(r, icon, true, true);
    }

    fn draw_icon_button(&mut self, r: (i32, i32, i32, i32), icon: Icon, flush_right: bool, pressed: bool) {
        let iw = match icon {
            Icon::Menu | Icon::Close => ICON,
        };
        let (bx, by, bw, bh) = self.draw_box(r, iw + 2 * BOX_PAD_H, flush_right, pressed);
        let ix = bx + (bw - iw) / 2;
        let iy = by + (bh - ICON) / 2;
        match icon {
            Icon::Menu => {
                for k in 0..3 {
                    self.canvas.fill_rect(ix, iy + 2 + k * 11, ICON, 5, BLACK);
                }
            }
            Icon::Close => {
                // Two diagonals with a 5px square pen.
                let n = ICON - 6;
                for t in 0..=n {
                    for (px_, py_) in [(ix + 1 + t, iy + 1 + t), (ix + 1 + t, iy + 1 + n - t)] {
                        self.canvas.fill_rect(px_, py_, 5, 5, BLACK);
                    }
                }
            }
        }
    }

    /// Natural width of the box `symbol_button` draws: padding, symbol, gap, label, padding.
    #[allow(dead_code)] // used by the screen restyle that follows
    pub fn symbol_button_width(&self, sym: Symbol, label: &str) -> i32 {
        symbol_width(&self.fonts, sym, label)
    }

    /// Raised box hugging a symbol (a 40 px glyph or "Aa" in Bold 38 px) and a Regular 40 px label,
    /// centred in the rect `r`; same height as `button`. `pressed`: no shadow, shifted down-left.
    pub fn symbol_button(&mut self, r: (i32, i32, i32, i32), sym: Symbol, label: &str, pressed: bool) {
        let bw = self.symbol_button_width(sym, label);
        let (bx, by, _, bh) = self.draw_box(r, bw, false, pressed);
        let base = by + bh / 2 + ((self.fonts.ascent(Face::Regular, BUTTON_PX) - Self::descent(BUTTON_PX)) / 2.0).round() as i32;
        let x = (bx + BOX_PAD_H) as f32;
        let sw = match sym {
            Symbol::Glyph(g) => {
                crate::icons::draw(&mut self.canvas, g, bx + BOX_PAD_H, by + (bh - SYMBOL_ICON) / 2, BLACK);
                SYMBOL_ICON as f32
            }
            Symbol::Aa => self.text(Face::Bold, AA_PX, x, base, "Aa"),
        };
        self.text(Face::Regular, BUTTON_PX, x + sw + SYMBOL_GAP as f32, base, label);
    }

    /// The smaller icon-and-label button ("Go to mark"): a 30 px glyph and a Regular 30 px label in
    /// a box sized to them (see `compact_width` / `compact_height`), centred in the rect `r` like
    /// `symbol_button`. Disabled (`enabled` false): grey outline, glyph and label on a white face,
    /// no shadow, in the same place.
    pub fn compact_button(&mut self, r: (i32, i32, i32, i32), glyph: crate::icons::Glyph, label: &str, enabled: bool) {
        let (bw, bh) = (compact_width(&self.fonts, label), compact_height(&self.fonts));
        let (x, y, w, h) = r;
        self.canvas.fill_rect(x, y, w, h, WHITE);
        let bx = (x + (w - bw) / 2).max(x + SHADOW).min(x + w - bw).max(x);
        let by = (y + (h - bh) / 2).min(y + h - bh - SHADOW).max(y);
        let ink = if enabled { BLACK } else { DISABLED_GREY };
        if enabled {
            self.raised((bx, by, bw, bh), false, WHITE, BLACK);
        } else {
            self.canvas.round_rect_outline(bx, by, bw, bh, BOX_LINE, RADIUS, ink);
        }
        let base = by + bh / 2 + ((self.fonts.ascent(Face::Regular, COMPACT_PX) - Self::descent(COMPACT_PX)) / 2.0).round() as i32;
        let gx = bx + COMPACT_PAD_H;
        crate::icons::draw(&mut self.canvas, glyph, gx, by + (bh - glyph.height()) / 2, ink);
        self.canvas.draw_text(&self.fonts, Face::Regular, COMPACT_PX, (gx + glyph.size() + COMPACT_GAP) as f32, base, label, ink);
    }

    /// Card: flat white face with a `CARD_LINE` outline (no shadow). Also whitens the `CARD_SHADOW`
    /// margin left of and below it, as the old shadow covered that.
    pub fn card(&mut self, x: i32, y: i32, w: i32, h: i32) {
        // Clear the margin kept left of and below the card (where its shadow used to be), so no
        // sliver of the page shows along its edges.
        self.canvas.fill_rect(x - CARD_SHADOW, y, CARD_SHADOW, h + CARD_SHADOW, WHITE);
        self.canvas.fill_rect(x, y + h, w, CARD_SHADOW, WHITE);
        self.canvas.round_rect_fill(x, y, w, h, RADIUS, WHITE);
        self.canvas.round_rect_outline(x, y, w, h, CARD_LINE, RADIUS, BLACK);
    }

    /// Row of 20 tappable level cells across `w`, in a `KEY`-tall row at `y`: each cell is its slot
    /// minus 6 px (3 per side), `CELL_H` tall, vertically centred, 3 px outline. The first `level`
    /// (0..=20) are solid black, the rest white. (They look the same with the backlight off: only
    /// the backlight key shows on/off.)
    pub fn level_cells(&mut self, x: i32, y: i32, w: i32, level: u32) {
        let cy = y + (KEY - CELL_H) / 2;
        for i in 0..LEVEL_BARS {
            let x0 = x + i * w / LEVEL_BARS + CELL_GAP / 2;
            let x1 = x + (i + 1) * w / LEVEL_BARS - CELL_GAP / 2;
            let cw = x1 - x0;
            self.canvas.fill_rect(x0 - CELL_GAP / 2, y, cw + CELL_GAP, KEY, WHITE);
            if (i as u32) < level {
                self.canvas.round_rect_fill(x0, cy, cw, CELL_H, RADIUS, BLACK);
            } else {
                self.canvas.round_rect_outline(x0, cy, cw, CELL_H, BOX_LINE, RADIUS, BLACK);
            }
        }
    }

    /// 72px raised key with an outline and a drawn icon. The box is `KEY` square and drawn
    /// `SHADOW` px right of `x` (so the shadow, which reaches `SHADOW` left of the box, lands on
    /// `x`); the shadow and the box clear (x, y, KEY + SHADOW, KEY + SHADOW). `filled` = pressed:
    /// a black box shifted into the shadow's place, no shadow, white icon.
    pub fn icon_key(&mut self, x: i32, y: i32, glyph: crate::icons::Glyph, filled: bool) {
        let bx = x + SHADOW;
        self.raised((bx, y, KEY, KEY), filled, if filled { BLACK } else { WHITE }, BLACK);
        let (kx, ky) = (bx, y);
        let s = glyph.size();
        crate::icons::draw(&mut self.canvas, glyph, kx + (KEY - s) / 2, ky + (KEY - glyph.height()) / 2, if filled { WHITE } else { BLACK });
    }

    /// Progress strip: the done part solid black, the rest a regular pattern of small dots.
    pub fn progress_bar(&mut self, x: i32, y: i32, w: i32, h: i32, percent: u32) {
        let done = (w as i64 * percent.min(100) as i64 / 100) as i32;
        self.canvas.fill_rect(x, y, done, h, BLACK);
        let mut gy = y + 2;
        while gy + 4 <= y + h {
            let mut gx = x + 4;
            while gx + 4 <= x + w {
                if gx >= x + done {
                    self.canvas.fill_rect(gx, gy, 4, 4, BLACK);
                }
                gx += 12;
            }
            gy += 12;
        }
    }

    /// Dashed horizontal rule: 2px thick, 12px dashes with 8px gaps.
    pub fn dashed_rule(&mut self, x: i32, y: i32, len: i32) {
        let mut dx = 0;
        while dx < len {
            self.canvas.fill_rect(x + dx, y, 12.min(len - dx), 2, BLACK);
            dx += 20;
        }
    }

    /// Cut `s` with an ellipsis so it fits in `max_w` pixels.
    pub fn truncate(&self, face: Face, px: f32, s: &str, max_w: f32) -> String {
        if self.fonts.text_width(face, px, s) <= max_w {
            return s.to_string();
        }
        let ell = "\u{2026}";
        let mut out = String::new();
        let mut w = self.fonts.text_width(face, px, ell);
        for c in s.chars() {
            let cw = self.fonts.advance(face, px, c);
            if w + cw > max_w {
                break;
            }
            w += cw;
            out.push(c);
        }
        let out = out.trim_end().to_string();
        out + ell
    }

    /// Current clock as "HH:MM" ("--:--" when unavailable).
    pub fn clock_text(&mut self) -> String {
        match self.hw.local_time() {
            Some((h, m)) => format!("{h:02}:{m:02}"),
            None => "--:--".to_string(),
        }
    }

    pub fn status(&mut self) -> Status {
        let b = self.hw.battery();
        let pct = b.percent.map_or("--".to_string(), |p| format!("{p}%"));
        Status { text: format!("{} \u{b7} {pct}", self.clock_text()), charging: b.charging }
    }

    /// Width of `st` as drawn by `draw_status`.
    pub fn status_width(&self, st: &Status) -> i32 {
        let w = self.fonts.text_width(Face::Regular, STATUS_PX, &st.text).ceil() as i32;
        if st.charging {
            w + BOLT_GAP + self.fonts.text_width(Face::Regular, STATUS_PX, BOLT).ceil() as i32
        } else {
            w
        }
    }

    /// Draw the status line with its left edge at `x`. When charging, a koppa (a bolt-shaped
    /// glyph, taken from the built-in font when the active family lacks it) goes just before
    /// the battery percentage, the last word of the text.
    pub fn draw_status(&mut self, st: &Status, x: i32, baseline: i32) {
        if !st.charging {
            self.text(Face::Regular, STATUS_PX, x as f32, baseline, &st.text);
            return;
        }
        let (head, pct) = st.text.split_at(st.text.rfind(' ').map_or(0, |i| i + 1));
        let mut cx = x as f32 + self.text(Face::Regular, STATUS_PX, x as f32, baseline, head);
        cx += self.text(Face::Regular, STATUS_PX, cx, baseline, BOLT) + BOLT_GAP as f32;
        self.text(Face::Regular, STATUS_PX, cx, baseline, pct);
    }

    /// Small black square at a tap (calibration).
    pub fn debug_tap(&mut self, x: i32, y: i32) {
        const S: i32 = 12;
        self.canvas.fill_rect(x - S / 2, y - S / 2, S, S, BLACK);
        let r = Rect { x: (x - S / 2).max(0) as u32, y: (y - S / 2).max(0) as u32, w: S as u32, h: S as u32 };
        self.present(r, Refresh::Fast);
    }
}

/// The level (0..=20) a tap at `px` gives on `level_cells(x, _, w, ..)` with `current` lit cells:
/// cell i (0-based) gives i + 1, except the last lit cell (current == i + 1), which steps down to
/// i. Taps outside the row clamp to the nearest cell.
pub fn cell_tap_level(x: i32, w: i32, px: i32, current: u32) -> u32 {
    let n = LEVEL_BARS;
    let i = ((px - x) * n / w.max(1)).clamp(0, n - 1) as u32;
    if current == i + 1 {
        i
    } else {
        i + 1
    }
}

/// Height of every button box (`Ctx::button` and friends), from the fonts alone.
pub fn box_height(fonts: &Fonts) -> i32 {
    (fonts.ascent(Face::Regular, BUTTON_PX) + Ctx::descent(BUTTON_PX)).round() as i32 + 2 * BOX_PAD_V
}

/// Width of the box `Ctx::symbol_button` draws, from the fonts alone.
pub fn symbol_width(fonts: &Fonts, sym: Symbol, label: &str) -> i32 {
    let sw = match sym {
        Symbol::Glyph(_) => SYMBOL_ICON as f32,
        Symbol::Aa => fonts.text_width(Face::Bold, AA_PX, "Aa"),
    };
    let tw = fonts.text_width(Face::Regular, BUTTON_PX, label);
    (sw + tw).ceil() as i32 + SYMBOL_GAP + 2 * BOX_PAD_H
}

/// Width of the box `Ctx::compact_button` draws (a 30 px glyph, the label), from the fonts alone.
pub fn compact_width(fonts: &Fonts, label: &str) -> i32 {
    fonts.text_width(Face::Regular, COMPACT_PX, label).ceil() as i32 + crate::icons::Glyph::BookmarkSmall.size() + COMPACT_GAP + 2 * COMPACT_PAD_H
}

/// Height of the box `Ctx::compact_button` draws.
pub fn compact_height(fonts: &Fonts) -> i32 {
    (fonts.ascent(Face::Regular, COMPACT_PX) + Ctx::descent(COMPACT_PX)).round() as i32 + 2 * COMPACT_PAD_V
}

/// Natural width of the box `Ctx::button` draws for `label` at full size.
pub fn button_width(fonts: &Fonts, label: &str) -> i32 {
    fonts.text_width(Face::Regular, BUTTON_PX, label).ceil() as i32 + 2 * BOX_PAD_H
}

/// Bar level (0..=20) for a light or warmth value 0..=100.
pub fn level_for(value: u32) -> u32 {
    ((value + 2) / 5).min(20)
}

pub fn hit((x, y, w, h): (i32, i32, i32, i32), px: i32, py: i32) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

pub fn exit_rect(w: i32) -> (i32, i32, i32, i32) {
    (w - MARGIN - EXIT_W, EXIT_Y, EXIT_W, EXIT_H)
}

pub enum Action {
    None,
    Exit,
    OpenBook(PathBuf),
    ToLibrary,
    /// Open the text settings; the current view is kept and resumed afterwards.
    OpenSettings,
    CloseSettings,
    /// Show the table of contents; the current view is kept and resumed afterwards.
    OpenContents(crate::contents_view::ContentsView),
    /// Show the cover picker over the reader; the reader is kept and resumed afterwards.
    OpenCover(crate::cover_view::CoverView),
    CloseCover,
    /// Close the contents; `Some(i)` jumps to entry `i` in the view underneath.
    CloseContents(Option<usize>),
    /// USB flow (handled centrally in `App`): open the prompt, start the transfer, leave
    /// a prompt or failure screen, leave transfer mode, retry a failed disable.
    OpenUsb,
    UsbTransfer,
    UsbDismiss,
    UsbDisconnect,
    /// The transfer screen's Disconnect: ask first ("Disconnect anyway" is `UsbDisconnect`).
    UsbAskDisconnect,
    /// "Back" on that question: return to the transfer screen.
    UsbKeep,
    UsbRetry,
    /// Wi-Fi transfer (handled centrally in `App`): open it, finish it, leave a failure screen.
    OpenWifi,
    WifiDone,
    WifiDismiss,
}

/// What the sleep screen shows about the open book.
pub struct SleepInfo {
    pub title: String,
    pub author: String,
    /// Seed of the generated ASCII-art cover (see `ascii_cover::seed`).
    pub seed: u64,
    /// The book's chosen style; None = the style its seed picks.
    pub style: Option<crate::ascii_cover::Style>,
    /// Variation of the chosen cover (0 = the automatic picture).
    pub variation: u32,
}

pub trait View {
    /// Draw and present the first frame (`Ctx::present_screen`).
    fn enter(&mut self, ctx: &mut Ctx);
    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action;
    /// Roughly once a minute while idle: if the visible status text changed, redraw
    /// just that area (partial refresh) and return true.
    fn tick(&mut self, _ctx: &mut Ctx) -> bool {
        false
    }
    /// About to sleep: persist anything that must survive.
    fn on_sleep(&mut self, _ctx: &mut Ctx) {}
    /// Title, author and cover choice of the book this view shows, for the sleep screen.
    fn sleep_info(&mut self) -> Option<SleepInfo> {
        None
    }
    /// Draw the current state again after waking (`sleep` sets `flash_next` first).
    fn redraw(&mut self, ctx: &mut Ctx) {
        self.enter(ctx);
    }
    /// Called when returning from the settings view (fonts or sizes may have changed).
    fn resume(&mut self, ctx: &mut Ctx) {
        self.enter(ctx);
    }
    /// True if this view handles `Event::LongPress` itself; otherwise `App::run` delivers a
    /// long press as a `Tap`.
    fn wants_long_press(&self) -> bool {
        false
    }
    /// Jump to table-of-contents entry `entry` (only the reader implements this).
    fn goto(&mut self, ctx: &mut Ctx, _entry: usize) {
        self.resume(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{FamilySpec, Src, BUILTIN_NAME};
    use crate::icons::Glyph;

    #[test]
    fn cell_taps_step_up_and_down() {
        // 20 cells across x = 100..1100 (50 px each).
        assert_eq!(cell_tap_level(100, 1000, 110, 0), 1);
        assert_eq!(cell_tap_level(100, 1000, 110, 5), 1);
        assert_eq!(cell_tap_level(100, 1000, 110, 1), 0, "last lit cell steps down");
        assert_eq!(cell_tap_level(100, 1000, 1090, 3), 20);
        assert_eq!(cell_tap_level(100, 1000, 1090, 20), 19);
        assert_eq!(cell_tap_level(100, 1000, 600, 11), 10, "cell 10 is at 600..650, current 11 means it is lit last");
        assert_eq!(cell_tap_level(100, 1000, 600, 10), 11);
        // Outside the row clamps.
        assert_eq!(cell_tap_level(100, 1000, 0, 0), 1);
        assert_eq!(cell_tap_level(100, 1000, 2000, 0), 20);
    }

    /// Draws every shared primitive onto a canvas, checks the pixels the design promises, and
    /// writes it to `$FOLIO_UI_PNG` (when set) for a look.
    #[test]
    fn primitives_render() {
        let dir = std::env::temp_dir().join(format!("folio-ui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut display = NullDisplay;
        let mut hw = crate::hw::fake::FakeHw::new();
        let fonts = Fonts::new(vec![FamilySpec { name: BUILTIN_NAME.to_string(), src: Src::Builtin }], BUILTIN_NAME).unwrap();
        let mut ctx = Ctx {
            display: &mut display,
            canvas: Canvas::new(1072, 900, WHITE),
            fonts,
            state: State::load(&dir),
            covers: crate::covers::Covers::load(&dir),
            marks: crate::marks::Marks::load(&dir),
            settings: Settings::load(&dir),
            root: dir.clone(),
            state_dir: dir.clone(),
            hw: &mut hw,
            wifi_available: false,
            flash_next: true,
        };
        let px = |ctx: &Ctx, x: i32, y: i32| ctx.canvas.data[(y as u32 * ctx.canvas.w + x as u32) as usize];

        // Label button: shadow below-left of the box, pressed state has none.
        ctx.button((60, 40, 300, 100), "Done");
        let (mut bx, mut by) = (0, 0);
        'f: for y in 40..140 {
            for x in 60..360 {
                if px(&ctx, x, y) == BLACK {
                    (bx, by) = (x, y);
                    break 'f;
                }
            }
        }
        assert!(bx >= 60 + SHADOW && by >= 40, "box starts at {bx},{by}");
        let bh = ctx.box_h();
        // Flat: nothing below the box's bottom outline, pressed or not.
        assert_eq!(px(&ctx, bx + 20, by + bh + SHADOW - 2), WHITE, "no shadow below the box");
        ctx.button_pressed((60, 40, 300, 100), "Done");
        assert_eq!(px(&ctx, bx + 20, by + bh + SHADOW - 2), WHITE, "pressed box stays in place");
        ctx.button((60, 40, 300, 100), "Done");

        ctx.symbol_button((420, 40, 400, 100), Symbol::Aa, "Text", false);
        ctx.symbol_button((420, 160, 400, 100), Symbol::Glyph(Glyph::Shelf), "Library", false);
        ctx.symbol_button((420, 280, 400, 100), Symbol::Glyph(Glyph::List), "Index", true);
        ctx.symbol_button((420, 400, 400, 100), Symbol::Glyph(Glyph::Book), "Cover", false);
        assert!(ctx.symbol_button_width(Symbol::Glyph(Glyph::Book), "Cover") < 400);

        ctx.card(60, 200, 300, 260);
        assert_eq!(px(&ctx, 60 - CARD_SHADOW + 30, 200 + 260 + CARD_SHADOW - 2), WHITE, "no card shadow");
        assert_eq!(px(&ctx, 200, 300), WHITE);

        ctx.icon_key(60, 560, Glyph::BulbOff, false);
        ctx.icon_key(200, 560, Glyph::BulbOn, true);
        ctx.icon_button((340, 560, 120, 90), Icon::Close);
        ctx.icon_button((500, 560, 120, 90), Icon::Menu);

        ctx.level_cells(60, 700, 950, 8);
        // Cell 0 lit is solid, cell 19 is empty (white inside).
        assert_eq!(px(&ctx, 60 + 20, 700 + KEY / 2), BLACK);
        assert_eq!(px(&ctx, 60 + 950 - 25, 700 + KEY / 2), WHITE);

        // Glyphs, black and white on black.
        let mut x = 650;
        for g in Glyph::ALL {
            crate::icons::draw(&mut ctx.canvas, g, x, 40, BLACK);
            x += 55;
        }
        ctx.canvas.fill_rect(650, 120, 100, 50, BLACK);
        crate::icons::draw(&mut ctx.canvas, Glyph::BatteryEmpty, 660, 136, WHITE);

        if let Ok(out) = std::env::var("FOLIO_UI_PNG") {
            let f = std::fs::File::create(out).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), ctx.canvas.w, ctx.canvas.h);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&ctx.canvas.data).unwrap();
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    struct NullDisplay;
    impl Display for NullDisplay {
        fn size(&self) -> (u32, u32) {
            (1072, 1448)
        }
        fn present(&mut self, _c: &Canvas, _r: Rect, _m: Refresh) {}
    }
}
