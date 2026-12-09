//! The Wi-Fi transfer screen (the flow itself lives in `wifi_flow`).

use crate::display::{Rect, Refresh};
use crate::gfx::Face;
use crate::input::Event;
use crate::ui::*;
use crate::usb_view::{body_bottom, centre_base, stack_rect, text_screen, raised_label};
use crate::wifi_server::Shared;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Seconds without an HTTP request after which the session ends by itself.
pub const IDLE_LIMIT_SECS: u64 = 600;

const INTRO: &str = "On a phone or computer on the same Wi-Fi network, open:";
const NOTE: &str = "Wi-Fi turns off after 10 minutes without activity.";
/// Address block: padding above and below the 60px line, and the rule thickness.
const URL_PAD: i32 = 30;
const URL_LINE: i32 = 69;
const RULE: i32 = 2;
const GAP: i32 = 34;
const STATUS_PX: f32 = 36.0;
const STATUS_LINE: i32 = 42;
const NOTE_PX: f32 = 28.0;

/// "No books received yet" or "3 books received \u{b7} 1 removed".
pub fn status_text(received: u32, removed: u32) -> String {
    let mut s = match received {
        0 => "No books received yet".to_string(),
        1 => "1 book received".to_string(),
        n => format!("{n} books received"),
    };
    if removed > 0 {
        s.push_str(&format!(" \u{b7} {removed} removed"));
    }
    s
}

/// The address to show: the port only when it is not 80.
pub fn url_text(ip: &str, port: u16) -> String {
    if port == 80 {
        format!("http://{ip}")
    } else {
        format!("http://{ip}:{port}")
    }
}

pub struct WifiView {
    url: String,
    shared: Arc<Shared>,
    /// Counters as last drawn.
    shown: (u32, u32),
    /// Top of the received-count line (set when the screen is drawn).
    status_top: i32,
}

impl WifiView {
    pub fn new(url: String, shared: Arc<Shared>) -> WifiView {
        WifiView { url, shared, shown: (0, 0), status_top: 0 }
    }

    fn counters(&self) -> (u32, u32) {
        (self.shared.received.load(Ordering::Relaxed), self.shared.removed.load(Ordering::Relaxed))
    }

    fn done_rect(w: i32, h: i32) -> (i32, i32, i32, i32) {
        stack_rect(w, h, 0, 1)
    }

    /// Clear and draw the status line; returns its area.
    fn draw_status_line(&mut self, ctx: &mut Ctx) -> Rect {
        let w = ctx.w();
        self.shown = self.counters();
        let top = self.status_top;
        ctx.canvas.fill_rect(0, top - 4, w, STATUS_LINE + 8, WHITE);
        let base = centre_base(ctx, Face::Regular, STATUS_PX, top + STATUS_LINE / 2);
        ctx.text(Face::Regular, STATUS_PX, MARGIN as f32, base, &status_text(self.shown.0, self.shown.1));
        Rect { x: 0, y: (top - 4) as u32, w: w as u32, h: (STATUS_LINE + 8) as u32 }
    }
}

impl View for WifiView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let (w, h) = (ctx.w(), ctx.h());
        let done = Self::done_rect(w, h);
        text_screen(ctx, crate::icons::Glyph::Wifi, "Wi-Fi transfer", INTRO, done.1 - 30);
        // The address between two rules, centred, shrinking to fit.
        let top = body_bottom(ctx, INTRO) + GAP;
        let mut px = 60.0;
        while px > 30.0 && ctx.fonts.text_width(Face::Bold, px, &self.url) > (w - 2 * MARGIN) as f32 {
            px -= 2.0;
        }
        let block = RULE + URL_PAD + URL_LINE + URL_PAD + RULE;
        ctx.canvas.fill_rect(MARGIN, top, w - 2 * MARGIN, RULE, BLACK);
        ctx.canvas.fill_rect(MARGIN, top + block - RULE, w - 2 * MARGIN, RULE, BLACK);
        let base = centre_base(ctx, Face::Bold, px, top + block / 2);
        ctx.text_centered(Face::Bold, px, 0, w, base, &self.url);
        self.status_top = top + block + GAP;
        self.draw_status_line(ctx);
        let note_top = self.status_top + STATUS_LINE + GAP;
        let base = centre_base(ctx, Face::Regular, NOTE_PX, note_top + 20);
        ctx.text(Face::Regular, NOTE_PX, MARGIN as f32, base, NOTE);
        raised_label(ctx, done, 40.0, "Done");
        ctx.present_screen();
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            // Quit means the input is gone; stop the session properly before exiting.
            Event::Quit => Action::WifiDone,
            Event::Tap { x, y } if hit(Self::done_rect(ctx.w(), ctx.h()), x, y) => Action::WifiDone,
            Event::Tick => {
                if self.shared.idle_secs() >= IDLE_LIMIT_SECS {
                    return Action::WifiDone;
                }
                if self.counters() != self.shown {
                    let r = self.draw_status_line(ctx);
                    ctx.present(r, Refresh::Page);
                }
                Action::None
            }
            _ => Action::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_wording() {
        assert_eq!(status_text(0, 0), "No books received yet");
        assert_eq!(status_text(1, 0), "1 book received");
        assert_eq!(status_text(3, 0), "3 books received");
        assert_eq!(status_text(3, 1), "3 books received \u{b7} 1 removed");
        assert_eq!(status_text(0, 2), "No books received yet \u{b7} 2 removed");
    }

    #[test]
    fn url_hides_port_80() {
        assert_eq!(url_text("192.168.1.23", 80), "http://192.168.1.23");
        assert_eq!(url_text("192.168.1.23", 8080), "http://192.168.1.23:8080");
    }
}
