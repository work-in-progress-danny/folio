//! Full-screen views of the USB transfer flow (the flow itself lives in `usb_flow`).

use crate::display::Refresh;
use crate::gfx::Face;
use crate::input::Event;
use crate::ui::*;

const BTN_W: i32 = 912;
const BTN_H: i32 = 150;

pub(crate) fn btn_rect(w: i32, y: i32) -> (i32, i32, i32, i32) {
    ((w - BTN_W) / 2, y, BTN_W, BTN_H)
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

pub(crate) fn draw_wrapped(ctx: &mut Ctx, px: f32, text: &str, mut y: i32, line_h: i32, centered: bool) -> i32 {
    let w = ctx.w();
    for l in wrap(ctx, Face::Regular, px, text, (w - 2 * MARGIN) as f32) {
        if centered {
            ctx.text_centered(Face::Regular, px, 0, w, y, &l);
        } else {
            ctx.text(Face::Regular, px, MARGIN as f32, y, &l);
        }
        y += line_h;
    }
    y
}

/// (x, y, w, h)
type Rect4 = (i32, i32, i32, i32);

/// Opened from the Library with no computer connected: says so and offers "Try anyway" /
/// "Back". (A connected computer starts the transfer without asking.)
pub struct PromptView;

impl PromptView {
    fn rects(&self, w: i32) -> (Rect4, Rect4) {
        (btn_rect(w, 640), btn_rect(w, 640 + BTN_H + 50))
    }
}

impl View for PromptView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let w = ctx.w();
        let (a, b) = self.rects(w);
        ctx.text_centered(Face::Bold, 56.0, 0, w, 400, "USB transfer");
        draw_wrapped(ctx, 34.0, "No USB cable detected.", 480, 48, true);
        ctx.button(a, "Try anyway");
        ctx.button(b, "Back");
        ctx.present_all(Refresh::Full);
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tap { x, y } => {
                let (a, b) = self.rects(ctx.w());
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

fn disconnect_rect(w: i32) -> (i32, i32, i32, i32) {
    btn_rect(w, 800)
}

impl View for TransferView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let w = ctx.w();
        ctx.text_centered(Face::Bold, 56.0, 0, w, 400, "USB transfer mode");
        draw_wrapped(ctx, 34.0, "Eject the Kobo on your computer and Folio returns to the library by itself.", 490, 50, true);
        ctx.button(disconnect_rect(w), "Disconnect");
        ctx.present_all(Refresh::Full);
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            // Quit means the input is gone; leave transfer mode properly before exiting.
            Event::Quit => Action::UsbDisconnect,
            Event::Tap { x, y } if hit(disconnect_rect(ctx.w()), x, y) => Action::UsbAskDisconnect,
            _ => Action::None,
        }
    }
}

/// "Disconnect" tapped before the computer ejected the drive: ask before tearing the storage away.
pub struct ConfirmView;

fn keep_rect(w: i32) -> (i32, i32, i32, i32) {
    btn_rect(w, 800)
}

fn anyway_rect(w: i32) -> (i32, i32, i32, i32) {
    btn_rect(w, 800 + BTN_H + 50)
}

impl View for ConfirmView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let w = ctx.w();
        ctx.text_centered(Face::Bold, 52.0, 0, w, 400, "Disconnect without ejecting?");
        draw_wrapped(
            ctx,
            34.0,
            "The computer has not ejected the Kobo. Disconnecting now can damage files that are still being copied.",
            490,
            50,
            true,
        );
        ctx.button(keep_rect(w), "Back");
        ctx.button(anyway_rect(w), "Disconnect anyway");
        ctx.present_all(Refresh::Full);
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::UsbDisconnect,
            Event::Tap { x, y } if hit(keep_rect(ctx.w()), x, y) => Action::UsbKeep,
            Event::Tap { x, y } if hit(anyway_rect(ctx.w()), x, y) => Action::UsbDisconnect,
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
    fn button(&self, w: i32) -> (i32, i32, i32, i32) {
        btn_rect(w, 1100)
    }
}

impl View for FailView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let w = ctx.w();
        ctx.text_centered(Face::Bold, 48.0, 0, w, 260, self.title);
        let msg = self.msg.clone();
        draw_wrapped(ctx, 28.0, &msg, 360, 40, false);
        ctx.button(self.button(w), if self.kind == FailKind::UsbRetry { "Retry" } else { "Back" });
        ctx.present_all(Refresh::Full);
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tap { x, y } if hit(self.button(ctx.w()), x, y) => {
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
