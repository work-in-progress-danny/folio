//! Host backend that discards every frame (dry runs).

use super::{Display, Rect, Refresh};
use crate::gfx::Canvas;

pub struct NullDisplay {
    size: (u32, u32),
    pub presents: u64,
}

impl NullDisplay {
    pub fn new(size: (u32, u32)) -> NullDisplay {
        NullDisplay { size, presents: 0 }
    }
}

impl Display for NullDisplay {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn present(&mut self, _canvas: &Canvas, _rect: Rect, _mode: Refresh) {
        self.presents += 1;
    }
}
