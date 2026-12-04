//! Host backend: every present() writes the whole canvas as frame-NNN.png.

use super::{Display, Rect, Refresh};
use crate::gfx::Canvas;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;

pub struct PngDisplay {
    dir: PathBuf,
    size: (u32, u32),
    n: u32,
}

impl PngDisplay {
    pub fn new(dir: PathBuf, size: (u32, u32)) -> Result<PngDisplay, String> {
        std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        Ok(PngDisplay { dir, size, n: 0 })
    }

    fn write(&self, path: &PathBuf, canvas: &Canvas) -> Result<(), Box<dyn std::error::Error>> {
        let file = BufWriter::new(File::create(path)?);
        let mut enc = png::Encoder::new(file, canvas.w, canvas.h);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&canvas.data)?;
        Ok(())
    }
}

impl Display for PngDisplay {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn present(&mut self, canvas: &Canvas, rect: Rect, mode: Refresh) {
        let rect = rect.clamp(canvas.w, canvas.h);
        self.n += 1;
        let name = format!("frame-{:03}.png", self.n);
        let path = self.dir.join(&name);
        match self.write(&path, canvas) {
            Ok(()) => println!("{name} rect={}x{}+{}+{} mode={mode:?}", rect.w, rect.h, rect.x, rect.y),
            Err(e) => log!("png write {} failed: {e}", path.display()),
        }
    }
}
