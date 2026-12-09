//! Full-screen views of the USB transfer flow (the flow itself lives in `usb_flow`).

use crate::display::Refresh;
use crate::gfx::Face;
use crate::icons::Glyph;
use crate::input::Event;
use crate::ui::*;

/// Full-width button of the text screens: face x 80..992, 130 tall.
const BTN_H: i32 = 130;
const BTN_GAP: i32 = 36;
/// Bottom edge of the lowest button's face, above the screen bottom.
const BTN_BOTTOM: i32 = 140;
/// Text screens: top of the title block, its line height, the gap below it and the body line height.
const HEAD_Y: i32 = 300;
const TITLE_PX: f32 = 56.0;
const TITLE_LINE: i32 = 64;
/// Gap between the title symbol and the title.
const TITLE_ICON_GAP: i32 = 22;
const HEAD_GAP: i32 = 34;
const BODY_PX: f32 = 36.0;
const BODY_LINE: i32 = 52;
const LABEL_PX: f32 = 40.0;
const FACE_LINE: i32 = 3;

/// Face rect of button `i` of `n` stacked at the bottom (0 = top one), 36 px apart.
pub(crate) fn stack_rect(w: i32, h: i32, i: usize, n: usize) -> (i32, i32, i32, i32) {
    let from_bottom = (n - 1 - i) as i32;
    (MARGIN, h - BTN_BOTTOM - BTN_H - from_bottom * (BTN_H + BTN_GAP), w - 2 * MARGIN, BTN_H)
}

/// Flat box: a white face with a 3px outline (no shadow).
pub(crate) fn raised_box(ctx: &mut Ctx, (x, y, w, h): (i32, i32, i32, i32)) {
    ctx.canvas.round_rect_fill(x, y, w, h, RADIUS, WHITE);
    ctx.canvas.round_rect_outline(x, y, w, h, FACE_LINE, RADIUS, BLACK);
}

/// Baseline that centres a line of `px` text vertically on `cy`.
pub(crate) fn centre_base(ctx: &Ctx, face: Face, px: f32, cy: i32) -> i32 {
    cy + ((ctx.fonts.ascent(face, px) - px * 0.25) / 2.0).round() as i32
}

/// Raised box with a centred Regular label (40px, shrinking to fit).
pub(crate) fn raised_label(ctx: &mut Ctx, r: (i32, i32, i32, i32), px: f32, label: &str) {
    raised_box(ctx, r);
    let mut px = px;
    while px > 28.0 && ctx.fonts.text_width(Face::Regular, px, label) > (r.2 - 36) as f32 {
        px -= 2.0;
    }
    let base = centre_base(ctx, Face::Regular, px, r.1 + r.3 / 2);
    ctx.text_centered(Face::Regular, px, r.0, r.2, base, label);
}

/// Raised button of the text screens.
fn full_button(ctx: &mut Ctx, r: (i32, i32, i32, i32), label: &str) {
    raised_label(ctx, r, LABEL_PX, label);
}

/// Greedy word wrap of `text` (honouring '\n') to `max_w` pixels.
fn wrap(ctx: &Ctx, face: Face, px: f32, text: &str, max_w: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.lines() {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if ctx.fonts.text_width(face, px, &cand) > max_w && !line.is_empty() {
                out.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = cand;
            }
        }
        out.push(line);
    }
    out
}

/// Left-aligned Regular 36 text wrapped to the side margins from `top`, at most down to `max_y`.
/// Returns the bottom of the block.
fn draw_body(ctx: &mut Ctx, text: &str, top: i32, max_y: i32) -> i32 {
    let w = ctx.w();
    let mut y = top;
    for l in wrap(ctx, Face::Regular, BODY_PX, text, (w - 2 * MARGIN) as f32) {
        if y + BODY_LINE > max_y {
            break;
        }
        let base = centre_base(ctx, Face::Regular, BODY_PX, y + BODY_LINE / 2);
        ctx.text(Face::Regular, BODY_PX, MARGIN as f32, base, &l);
        y += BODY_LINE;
    }
    y
}

/// Text screen: a 60px symbol and the Bold 56 title (shrinking to fit) from y=300, then `body` 34 px below it.
/// Returns the bottom of the body block (`max_y` caps it).
pub(crate) fn text_screen(ctx: &mut Ctx, glyph: crate::icons::Glyph, title: &str, body: &str, max_y: i32) -> i32 {
    let w = ctx.w();
    let size = glyph.size();
    let tx = MARGIN + size + TITLE_ICON_GAP;
    let mut px = TITLE_PX;
    while px > 40.0 && ctx.fonts.text_width(Face::Bold, px, title) > (w - MARGIN - tx) as f32 {
        px -= 2.0;
    }
    crate::icons::draw(&mut ctx.canvas, glyph, MARGIN, HEAD_Y + TITLE_LINE / 2 - size / 2, BLACK);
    let base = centre_base(ctx, Face::Bold, px, HEAD_Y + TITLE_LINE / 2);
    ctx.text(Face::Bold, px, tx as f32, base, title);
    draw_body(ctx, body, HEAD_Y + TITLE_LINE + HEAD_GAP, max_y)
}

/// Bottom of the body `text_screen` would draw (no drawing, no cap).
pub(crate) fn body_bottom(ctx: &Ctx, body: &str) -> i32 {
    let w = ctx.w();
    HEAD_Y + TITLE_LINE + HEAD_GAP + wrap(ctx, Face::Regular, BODY_PX, body, (w - 2 * MARGIN) as f32).len() as i32 * BODY_LINE
}

/// (x, y, w, h)
type Rect4 = (i32, i32, i32, i32);

/// Opened from the Library with no computer connected: says so and offers "Try anyway" /
/// "Back". (A connected computer starts the transfer without asking.)
pub struct PromptView;

impl PromptView {
    fn rects(&self, w: i32, h: i32) -> (Rect4, Rect4) {
        (stack_rect(w, h, 0, 2), stack_rect(w, h, 1, 2))
    }
}

impl View for PromptView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let (a, b) = self.rects(ctx.w(), ctx.h());
        text_screen(ctx, Glyph::Usb, "USB transfer", "No USB cable detected.", a.1 - 30);
        full_button(ctx, a, "Try anyway");
        full_button(ctx, b, "Back");
        ctx.present_screen();
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tap { x, y } => {
                let (a, b) = self.rects(ctx.w(), ctx.h());
                if hit(a, x, y) {
                    Action::UsbTransfer
                } else if hit(b, x, y) {
                    Action::UsbDismiss
                } else {
                    Action::None
                }
            }
            _ => Action::None,
        }
    }
}

/// A title and one line of explanation, no controls ("Preparing...", "Finishing up...").
pub struct StatusView {
    pub title: &'static str,
    pub sub: &'static str,
}

impl View for StatusView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let (w, h) = (ctx.w(), ctx.h());
        ctx.text_centered(Face::Bold, 52.0, 0, w, h / 2 - 20, self.title);
        ctx.text_centered(Face::Regular, 32.0, 0, w, h / 2 + 40, self.sub);
        ctx.present_all(Refresh::Page);
    }

    fn event(&mut self, ev: Event, _ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            _ => Action::None,
        }
    }
}

/// Static screen while the partition is exported. Only "Disconnect" does anything.
pub struct TransferView;

fn disconnect_rect(w: i32, h: i32) -> (i32, i32, i32, i32) {
    stack_rect(w, h, 0, 1)
}

impl View for TransferView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let r = disconnect_rect(ctx.w(), ctx.h());
        text_screen(ctx, Glyph::Usb, "USB transfer mode", "Eject the Kobo on your computer and Folio returns to the library by itself.", r.1 - 30);
        full_button(ctx, r, "Disconnect");
        ctx.present_screen();
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            // Quit means the input is gone; leave transfer mode properly before exiting.
            Event::Quit => Action::UsbDisconnect,
            Event::Tap { x, y } if hit(disconnect_rect(ctx.w(), ctx.h()), x, y) => Action::UsbAskDisconnect,
            _ => Action::None,
        }
    }
}

/// "Disconnect" tapped before the computer ejected the drive: ask before tearing the storage away.
pub struct ConfirmView;

fn keep_rect(w: i32, h: i32) -> (i32, i32, i32, i32) {
    stack_rect(w, h, 0, 2)
}

fn anyway_rect(w: i32, h: i32) -> (i32, i32, i32, i32) {
    stack_rect(w, h, 1, 2)
}

impl View for ConfirmView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let (keep, anyway) = (keep_rect(ctx.w(), ctx.h()), anyway_rect(ctx.w(), ctx.h()));
        text_screen(
            ctx,
            Glyph::Usb,
            "Disconnect without ejecting?",
            "The computer has not ejected the Kobo. Disconnecting now can damage files that are still being copied.",
            keep.1 - 30,
        );
        full_button(ctx, keep, "Back");
        full_button(ctx, anyway, "Disconnect anyway");
        ctx.present_screen();
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::UsbDisconnect,
            Event::Tap { x, y } if hit(keep_rect(ctx.w(), ctx.h()), x, y) => Action::UsbKeep,
            Event::Tap { x, y } if hit(anyway_rect(ctx.w(), ctx.h()), x, y) => Action::UsbDisconnect,
            _ => Action::None,
        }
    }
}

/// What the failure screen's button says and does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    /// USB: "Back" after a failed enable.
    UsbBack,
    /// USB: "Retry" after a failed disable.
    UsbRetry,
    /// Wi-Fi: "Back" after a failure to start or finish.
    WifiBack,
}

/// A failed enable (button "Back") or disable (button "Retry") with the script's last lines.
pub struct FailView {
    pub title: &'static str,
    pub msg: String,
    pub kind: FailKind,
}

impl FailView {
    fn button(&self, w: i32, h: i32) -> (i32, i32, i32, i32) {
        stack_rect(w, h, 0, 1)
    }
}

impl View for FailView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let r = self.button(ctx.w(), ctx.h());
        let msg = self.msg.clone();
        text_screen(ctx, if self.kind == FailKind::WifiBack { Glyph::Wifi } else { Glyph::Usb }, self.title, &msg, r.1 - 30);
        full_button(ctx, r, if self.kind == FailKind::UsbRetry { "Retry" } else { "Back" });
        ctx.present_screen();
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tap { x, y } if hit(self.button(ctx.w(), ctx.h()), x, y) => {
                match self.kind {
                    FailKind::UsbRetry => Action::UsbRetry,
                    FailKind::UsbBack => Action::UsbDismiss,
                    FailKind::WifiBack => Action::WifiDismiss,
                }
            }
            _ => Action::None,
        }
    }
}

/// Script token that taps the centre of button `i` of `n` stacked at the bottom (1072x1448).
#[cfg(test)]
pub(crate) fn tap_stack(i: usize, n: usize) -> String {
    let (x, y, w, h) = stack_rect(1072, 1448, i, n);
    format!("tap:{},{}", x + w / 2, y + h / 2)
}
