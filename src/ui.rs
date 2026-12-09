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
/// Drawn minus / plus sign: width and stroke.
const SIGN_W: i32 = 24;
const SIGN_STROKE: i32 = 4;
/// Corner radius of boxes, cards, checkboxes and plates.
pub const RADIUS: i32 = 6;
/// Height of the rising level bar's box, and the gap between its bars.
pub const LEVEL_BAR_H: i32 = 60;
const LEVEL_GAP: i32 = 6;
const LEVEL_BARS: i32 = 20;
/// Edge of a square icon key (backlight, light and warmth controls).
pub const KEY: i32 = 72;
/// Hit boxes of the - / + controls.
pub const CTRL_W: i32 = 130;
pub const CTRL_H: i32 = 84;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Menu,
    Close,
    Minus,
    Plus,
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

    pub fn clear(&mut self) {
        let (w, h) = (self.w(), self.h());
        self.canvas.fill_rect(0, 0, w, h, WHITE);
    }

    /// Draw text with its baseline at `baseline`, left edge at `x`.
    pub fn text(&mut self, face: Face, px: f32, x: f32, baseline: i32, s: &str) -> f32 {
        self.canvas.draw_text(&self.fonts, face, px, x, baseline, s, BLACK)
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
        (self.fonts.ascent(Face::Regular, BUTTON_PX) + Self::descent(BUTTON_PX)).round() as i32 + 2 * BOX_PAD_V
    }

    /// Outline box of `bw` x `box_h()` centred in the rect (or flush right); returns its
    /// (x, y, w, h) after clearing the whole rect.
    fn draw_box(&mut self, (x, y, w, h): (i32, i32, i32, i32), bw: i32, flush_right: bool) -> (i32, i32, i32, i32) {
        self.canvas.fill_rect(x, y, w, h, WHITE);
        let bh = self.box_h();
        let bx = if flush_right { x + w - bw } else { x + (w - bw) / 2 };
        let by = y + (h - bh) / 2;
        self.canvas.round_rect_outline(bx, by, bw, bh, BOX_LINE, RADIUS, BLACK);
        (bx, by, bw, bh)
    }

    /// Boxed button: the label in a thin outline that hugs it. The text shrinks (40px down to
    /// 28px) until the box fits the rect; the box height depends only on the 40px metrics.
    pub fn button(&mut self, r: (i32, i32, i32, i32), label: &str) {
        self.draw_button(r, label, false);
    }

    /// Like `button`, with the box flush with the right edge of the rect (header buttons).
    pub fn button_right(&mut self, r: (i32, i32, i32, i32), label: &str) {
        self.draw_button(r, label, true);
    }

    fn draw_button(&mut self, r: (i32, i32, i32, i32), label: &str, flush_right: bool) {
        let mut px = BUTTON_PX;
        while px > BUTTON_MIN_PX && self.fonts.text_width(Face::Regular, px, label) + (2 * BOX_PAD_H) as f32 > (r.2 - 8) as f32 {
            px -= 2.0;
        }
        let tw = self.fonts.text_width(Face::Regular, px, label);
        let bw = (tw.ceil() as i32 + 2 * BOX_PAD_H).min(r.2);
        let (bx, by, bw, bh) = self.draw_box(r, bw, flush_right);
        let base = by + bh / 2 + ((self.fonts.ascent(Face::Regular, px) - Self::descent(px)) / 2.0).round() as i32;
        self.text_centered(Face::Regular, px, bx, bw, base, label);
    }

    /// Minus or plus button with the sign drawn from rectangles (same size and stroke for both).
    pub fn sign_button(&mut self, r: (i32, i32, i32, i32), plus: bool) {
        self.draw_icon_button(r, if plus { Icon::Plus } else { Icon::Minus }, false);
    }

    /// Width of the box `icon_button` draws for the header icons.
    pub fn icon_button_width(&self) -> f32 {
        (ICON + 2 * BOX_PAD_H) as f32
    }

    /// Boxed button whose icon is drawn from rectangles, so it looks the same with every font.
    /// Drawn flush with the right edge of the rect.
    pub fn icon_button(&mut self, r: (i32, i32, i32, i32), icon: Icon) {
        self.draw_icon_button(r, icon, true);
    }

    fn draw_icon_button(&mut self, r: (i32, i32, i32, i32), icon: Icon, flush_right: bool) {
        let iw = match icon {
            Icon::Menu | Icon::Close => ICON,
            Icon::Minus | Icon::Plus => SIGN_W,
        };
        let (bx, by, bw, bh) = self.draw_box(r, iw + 2 * BOX_PAD_H, flush_right);
        let ix = bx + (bw - iw) / 2;
        let iy = by + (bh - ICON) / 2;
        match icon {
            Icon::Menu => {
                for k in 0..3 {
                    self.canvas.fill_rect(ix, iy + 2 + k * 11, ICON, 5, BLACK);
                }
            }
            Icon::Minus | Icon::Plus => {
                let cy = iy + ICON / 2;
                self.canvas.fill_rect(ix, cy - SIGN_STROKE / 2, SIGN_W, SIGN_STROKE, BLACK);
                if icon == Icon::Plus {
                    self.canvas.fill_rect(ix + (SIGN_W - SIGN_STROKE) / 2, cy - SIGN_W / 2, SIGN_STROKE, SIGN_W, BLACK);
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

    /// Rising level bar: 20 bars in a box `w` wide and `LEVEL_BAR_H` tall, bottom-aligned, the
    /// first `level` (0..=20) filled. Unlit (backlight off), the filled bars keep their outline and
    /// get the dot pattern of `progress_bar` instead of solid black.
    pub fn level_bar(&mut self, x: i32, y: i32, w: i32, level: u32, lit: bool) {
        let bottom = y + LEVEL_BAR_H;
        for i in 0..LEVEL_BARS {
            let h = 14 + (i as f32 * 46.0 / 19.0).round() as i32;
            let x0 = x + i * (w + LEVEL_GAP) / LEVEL_BARS;
            let x1 = x + (i + 1) * (w + LEVEL_GAP) / LEVEL_BARS - LEVEL_GAP;
            let (bw, by) = (x1 - x0, bottom - h);
            if (i as u32) < level && lit {
                self.canvas.round_rect_fill(x0, by, bw, h, 3, BLACK);
                continue;
            }
            self.canvas.round_rect_outline(x0, by, bw, h, 3, 3, BLACK);
            if (i as u32) < level {
                // Dots on a 12px grid shared by all bars, clipped to the inside of the outline.
                let (ix0, iy0, ix1, iy1) = (x0 + 3, by + 3, x1 - 3, bottom - 3);
                let mut gy = bottom - 6;
                while gy > iy0 - 4 {
                    let mut gx = x + 4;
                    while gx < ix1 {
                        self.canvas.fill_rect(gx.max(ix0), gy.max(iy0), (gx + 4).min(ix1) - gx.max(ix0), (gy + 4).min(iy1) - gy.max(iy0), BLACK);
                        gx += 12;
                    }
                    gy -= 12;
                }
            }
        }
    }

    /// 72px key with an outline and a drawn icon; `filled` = black with a white icon.
    pub fn icon_key(&mut self, x: i32, y: i32, glyph: crate::icons::Glyph, filled: bool) {
        self.canvas.fill_rect(x, y, KEY, KEY, WHITE);
        if filled {
            self.canvas.round_rect_fill(x, y, KEY, KEY, RADIUS, BLACK);
        } else {
            self.canvas.round_rect_outline(x, y, KEY, KEY, BOX_LINE, RADIUS, BLACK);
        }
        let s = glyph.size();
        crate::icons::draw(&mut self.canvas, glyph, x + (KEY - s) / 2, y + (KEY - s) / 2, if filled { WHITE } else { BLACK });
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
    /// Draw and present the first frame (Full refresh).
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
    /// Draw the current state again after waking (Full refresh).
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
