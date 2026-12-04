//! Display abstraction: present a canvas region with a refresh quality.

use crate::gfx::Canvas;

pub mod null;
pub mod png;
#[cfg(target_os = "linux")]
pub mod kobo;

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    /// Clamp to a `w` x `h` surface.
    pub fn clamp(self, w: u32, h: u32) -> Rect {
        let x = self.x.min(w);
        let y = self.y.min(h);
        Rect { x, y, w: self.w.min(w - x), h: self.h.min(h - y) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// Full-quality flashing refresh (GC16 + FULL, waits for completion).
    Full,
    /// Normal page turn (AUTO, partial).
    Page,
    /// Fast black/white (DU, partial).
    Fast,
}

pub trait Display {
    fn size(&self) -> (u32, u32);
    fn present(&mut self, canvas: &Canvas, rect: Rect, mode: Refresh);
}
