//! The Wi-Fi transfer screen (the flow itself lives in `wifi_flow`).

use crate::display::{Rect, Refresh};
use crate::gfx::Face;
use crate::input::Event;
use crate::ui::*;
use crate::usb_view::{btn_rect, draw_wrapped};
use crate::wifi_server::Shared;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Seconds without an HTTP request after which the session ends by itself.
pub const IDLE_LIMIT_SECS: u64 = 600;

const URL_Y: i32 = 560;
const STATUS_Y: i32 = 670;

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
}

impl WifiView {
    pub fn new(url: String, shared: Arc<Shared>) -> WifiView {
        WifiView { url, shared, shown: (0, 0) }
    }

    fn counters(&self) -> (u32, u32) {
        (self.shared.received.load(Ordering::Relaxed), self.shared.removed.load(Ordering::Relaxed))
    }

    fn done_rect(w: i32) -> (i32, i32, i32, i32) {
        btn_rect(w, 1100)
    }

    /// Clear and draw the status line; returns its area.
    fn draw_status_line(&mut self, ctx: &mut Ctx) -> Rect {
        let w = ctx.w();
        self.shown = self.counters();
        ctx.canvas.fill_rect(0, STATUS_Y - 44, w, 64, WHITE);
        ctx.text_centered(Face::Regular, 34.0, 0, w, STATUS_Y, &status_text(self.shown.0, self.shown.1));
        Rect { x: 0, y: (STATUS_Y - 44) as u32, w: w as u32, h: 64 }
    }
}

impl View for WifiView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let w = ctx.w();
        ctx.text_centered(Face::Bold, 56.0, 0, w, 300, "Wi-Fi transfer");
        draw_wrapped(ctx, 34.0, "On a phone or computer on the same Wi-Fi network, open:", 400, 48, true);
        let mut px = 60.0;
        while px > 30.0 && ctx.fonts.text_width(Face::Bold, px, &self.url) > (w - 2 * MARGIN) as f32 {
            px -= 2.0;
        }
        ctx.text_centered(Face::Bold, px, 0, w, URL_Y, &self.url);
        self.draw_status_line(ctx);
        draw_wrapped(ctx, 28.0, "Wi-Fi turns off after 10 minutes without activity.", 760, 40, true);
        ctx.button(Self::done_rect(w), "Done");
        ctx.present_all(Refresh::Full);
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            // Quit means the input is gone; stop the session properly before exiting.
            Event::Quit => Action::WifiDone,
            Event::Tap { x, y } if hit(Self::done_rect(ctx.w()), x, y) => Action::WifiDone,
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
