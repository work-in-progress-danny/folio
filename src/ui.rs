//! Shared UI context, view trait and drawing helpers.

use crate::display::{Display, Rect, Refresh};
use crate::gfx::{Canvas, Face, Fonts};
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
}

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
