//! Kobo (MediaTek hwtcon) framebuffer backend.

use super::{Display, Rect, Refresh};
use crate::gfx::Canvas;
use memmap2::{MmapMut, MmapOptions};
use std::fs::{File, OpenOptions};
use std::os::unix::io::AsRawFd;

const FBIOGET_VSCREENINFO: u32 = 0x4600;
const FBIOGET_FSCREENINFO: u32 = 0x4602;
const HWTCON_SEND_UPDATE: u32 = 0x4024_462E;
const HWTCON_WAIT_FOR_UPDATE_COMPLETE: u32 = 0xC008_462F;

const WAVEFORM_DU: u32 = 1;
const WAVEFORM_GC16: u32 = 2;
const WAVEFORM_AUTO: u32 = 257;
const UPDATE_PARTIAL: u32 = 0;
const UPDATE_FULL: u32 = 1;

#[repr(C)]
struct UpdateData {
    top: u32,
    left: u32,
    width: u32,
    height: u32,
    waveform_mode: u32,
    update_mode: u32,
    update_marker: u32,
    flags: u32,
    dither_mode: i32,
}

pub struct KoboDisplay {
    file: File,
    map: MmapMut,
    w: u32,
    h: u32,
    stride: usize,
    marker: u32,
}

fn ioctl(fd: i32, req: u32, arg: *mut libc::c_void) -> Result<(), std::io::Error> {
    // SAFETY: callers pass a pointer to a buffer at least as large as the
    // kernel expects for `req`.
    let r = unsafe { libc::ioctl(fd, req as _, arg) };
    if r < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl KoboDisplay {
    pub fn open() -> Result<KoboDisplay, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/fb0")
            .map_err(|e| format!("open /dev/fb0: {e}"))?;
        let fd = file.as_raw_fd();

        let mut var = [0u32; 40];
        ioctl(fd, FBIOGET_VSCREENINFO, var.as_mut_ptr().cast()).map_err(|e| format!("FBIOGET_VSCREENINFO: {e}"))?;
        let mut fix = [0u32; 32];
        ioctl(fd, FBIOGET_FSCREENINFO, fix.as_mut_ptr().cast()).map_err(|e| format!("FBIOGET_FSCREENINFO: {e}"))?;

        let (w, h, bpp) = (var[0], var[1], var[6]);
        let smem_len = fix[5] as usize; // byte offset 20
        let stride = fix[11] as usize; // line_length, byte offset 44
        log!("fb: {w}x{h} bpp={bpp} line_length={stride} smem_len={smem_len}");
        if bpp != 32 {
            return Err(format!("unsupported bpp {bpp} (need 32)"));
        }
        if stride < w as usize * 4 {
            return Err(format!("implausible line_length {stride}"));
        }
        let len = if smem_len >= stride * h as usize { smem_len } else { stride * h as usize };
        // SAFETY: mapping the framebuffer device; nothing else resizes it.
        let map = unsafe { MmapOptions::new().len(len).map_mut(&file) }.map_err(|e| format!("mmap fb0: {e}"))?;
        Ok(KoboDisplay { file, map, w, h, stride, marker: 0 })
    }
}

impl Display for KoboDisplay {
    fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }

    fn present(&mut self, canvas: &Canvas, rect: Rect, mode: Refresh) {
        let r = rect.clamp(self.w.min(canvas.w), self.h.min(canvas.h));
        if r.w == 0 || r.h == 0 {
            return;
        }
        let t = std::time::Instant::now();
        for y in r.y..r.y + r.h {
            let src = &canvas.data[(y * canvas.w + r.x) as usize..][..r.w as usize];
            let dst = &mut self.map[y as usize * self.stride + r.x as usize * 4..][..r.w as usize * 4];
            // One 32-bit store per pixel (BGRA, alpha 0xFF). The map is page-aligned and every
            // row starts at a multiple of 4, so the slice is u32-aligned; fall back if not.
            // SAFETY: any bit pattern is a valid u32.
            let (pre, words, _) = unsafe { dst.align_to_mut::<u32>() };
            if pre.is_empty() && words.len() == src.len() {
                for (px, &g) in words.iter_mut().zip(src) {
                    *px = u32::from_le_bytes([g, g, g, 0xFF]);
                }
            } else {
                for (px, &g) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src) {
                    px.copy_from_slice(&[g, g, g, 0xFF]);
                }
            }
        }
        let copy_us = t.elapsed().as_micros();
        self.marker = self.marker.wrapping_add(1).max(1);
        let (waveform_mode, update_mode) = match mode {
            Refresh::Full => (WAVEFORM_GC16, UPDATE_FULL),
            Refresh::Page => (WAVEFORM_AUTO, UPDATE_PARTIAL),
            Refresh::Fast => (WAVEFORM_DU, UPDATE_PARTIAL),
        };
        let mut upd = UpdateData {
            top: r.y,
            left: r.x,
            width: r.w,
            height: r.h,
            waveform_mode,
            update_mode,
            update_marker: self.marker,
            flags: 0,
            dither_mode: 0,
        };
        let fd = self.file.as_raw_fd();
        if let Err(e) = ioctl(fd, HWTCON_SEND_UPDATE, (&mut upd as *mut UpdateData).cast()) {
            log!("HWTCON_SEND_UPDATE failed: {e}");
            return;
        }
        let mut wait_ms = 0;
        if mode == Refresh::Full {
            let t = std::time::Instant::now();
            let mut marker = self.marker;
            if let Err(e) = ioctl(fd, HWTCON_WAIT_FOR_UPDATE_COMPLETE, (&mut marker as *mut u32).cast()) {
                log!("HWTCON_WAIT_FOR_UPDATE_COMPLETE failed: {e}");
            }
            wait_ms = t.elapsed().as_millis();
        }
        log!("fb: copy {} px in {:.1} ms, wait {wait_ms} ms", r.w * r.h, copy_us as f64 / 1000.0);
    }
}
