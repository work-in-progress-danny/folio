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
pub const GRAY: u8 = 150;

/// Calibration aid: draw a small black square at each tap (Fast refresh).
pub const DEBUG_TAPS: bool = false;

/// Every `FULL_EVERY`th page turn is a full (flashing) refresh.
pub const FULL_EVERY: u32 = 8;

pub const EXIT_W: i32 = 220;
pub const EXIT_H: i32 = 100;
pub const EXIT_Y: i32 = 15;
pub const MARGIN: i32 = 80;

pub struct Ctx<'a> {
    pub display: &'a mut dyn Display,
    pub canvas: Canvas,
    pub fonts: Fonts,
    pub state: State,
    pub settings: Settings,
    pub root: PathBuf,
    pub state_dir: PathBuf,
    pub hw: &'a mut dyn Hw,
    /// Started at boot by the boot gate (`--boot`): "Exit" really means "back to Kobo".
    pub boot: bool,
}

/// What the status line shows: "HH:MM \u{b7} NN%" plus a charging marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub charging: bool,
}

pub const STATUS_PX: f32 = 28.0;
const BOLT_W: i32 = 16;
const BOLT_GAP: i32 = 10;

impl Ctx<'_> {
    /// Label of the button that quits Folio (and so starts Kobo's own software).
    pub fn exit_label(&self) -> &'static str {
        if self.boot {
            "Kobo"
        } else {
            "Exit"
        }
    }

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

    /// Outlined button with a centred label.
    pub fn button(&mut self, (x, y, w, h): (i32, i32, i32, i32), label: &str) {
        self.canvas.fill_rect(x, y, w, h, WHITE);
        self.canvas.rect_outline(x, y, w, h, 4, BLACK);
        let px = 40.0;
        let base = y + h / 2 + (self.fonts.ascent(Face::Regular, px) * 0.35) as i32;
        self.text_centered(Face::Regular, px, x, w, base, label);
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
            w + BOLT_GAP + BOLT_W
        } else {
            w
        }
    }

    /// Draw the status line with its left edge at `x`: text, then a small lightning bolt
    /// made of three rectangles when charging.
    pub fn draw_status(&mut self, st: &Status, x: i32, baseline: i32) {
        let tw = self.text(Face::Regular, STATUS_PX, x as f32, baseline, &st.text).ceil() as i32;
        if st.charging {
            let bx = x + tw + BOLT_GAP;
            let top = baseline - 24;
            self.canvas.fill_rect(bx + 7, top, 9, 10, BLACK);
            self.canvas.fill_rect(bx + 2, top + 10, 14, 5, BLACK);
            self.canvas.fill_rect(bx, top + 15, 9, 10, BLACK);
        }
    }

    /// Small black square at a tap (calibration).
    pub fn debug_tap(&mut self, x: i32, y: i32) {
        const S: i32 = 12;
        self.canvas.fill_rect(x - S / 2, y - S / 2, S, S, BLACK);
        let r = Rect { x: (x - S / 2).max(0) as u32, y: (y - S / 2).max(0) as u32, w: S as u32, h: S as u32 };
        self.present(r, Refresh::Fast);
    }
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
    /// Close the contents; `Some(i)` jumps to entry `i` in the view underneath.
    CloseContents(Option<usize>),
    /// USB flow (handled centrally in `App`): open the prompt, start the transfer, leave
    /// a prompt or failure screen, leave transfer mode, retry a failed disable.
    OpenUsb,
    UsbTransfer,
    UsbDismiss,
    UsbDisconnect,
    UsbRetry,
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
    /// (title, author) of the book this view shows, for the sleep screen.
    fn sleep_info(&self) -> Option<(String, String)> {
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
    /// Jump to table-of-contents entry `entry` (only the reader implements this).
    fn goto(&mut self, ctx: &mut Ctx, _entry: usize) {
        self.resume(ctx);
    }
}

/// Geometry of the "Aa" button: just left of the Exit button of `y`/`h`.
pub fn aa_rect(w: i32, y: i32, h: i32) -> (i32, i32, i32, i32) {
    (w - MARGIN - EXIT_W - 20 - AA_W, y, AA_W, h)
}

pub const AA_W: i32 = 140;

/// Geometry of the "USB" button: just left of the "Aa" button.
pub fn usb_rect(w: i32, y: i32, h: i32) -> (i32, i32, i32, i32) {
    (aa_rect(w, y, h).0 - 20 - AA_W, y, AA_W, h)
}
