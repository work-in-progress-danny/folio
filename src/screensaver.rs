//! Default screensaver: ten embedded pixel-art posters, shown by the sleep screen when no book is
//! open. One image pixel is one 4x4 px cell on screen; the cell's right column and bottom row are a
//! dim "gap" line, which gives the lit/dark cells their LED-matrix look.
//!
//! Every poster has the FOLIO wordmark at the same place (`title.png`, a cell mask of the same
//! size as the posters). It is drawn over the poster in the shade picked for that poster
//! (`TITLES`), straight onto the poster with no border: light letters as solid white cells, dark
//! letters as ordinary dark cells with their gap lines, which reads as grey.

use crate::gfx::Canvas;

/// Size of the posters in cells, and of one cell in screen pixels.
const IMG_W: u32 = 268;
const IMG_H: u32 = 362;
pub const CELL: i32 = 4;

/// Grey values: lit cell, lit cell's gap, dark cell, dark cell's gap.
const LIT: u8 = 255;
const LIT_GAP: u8 = 0xDD;
const DARK: u8 = 0;
const DARK_GAP: u8 = 0x50;

const TITLE: &[u8] = include_bytes!("../assets/screensavers/title.png");

/// Shade of the wordmark on a poster.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shade {
    /// Solid white letters.
    Light,
    /// Dark letters, drawn like the poster's dark cells (gap lines included), so they read grey.
    Dark,
}

/// Wordmark shade per poster, in the order of `IMAGES`.
const TITLES: [Shade; 10] = [
    Shade::Light, // plato
    Shade::Light, // plato-aristotle
    Shade::Light, // heraclitus
    Shade::Light, // socrates
    Shade::Dark,  // diogenes
    Shade::Dark,  // pythagoras
    Shade::Light, // jeremiah
    Shade::Light, // creation-of-adam
    Shade::Light, // jerome
    Shade::Light, // aristotle-homer
];

const IMAGES: [&[u8]; 10] = [
    include_bytes!("../assets/screensavers/plato.png"),
    include_bytes!("../assets/screensavers/plato-aristotle.png"),
    include_bytes!("../assets/screensavers/heraclitus.png"),
    include_bytes!("../assets/screensavers/socrates.png"),
    include_bytes!("../assets/screensavers/diogenes.png"),
    include_bytes!("../assets/screensavers/pythagoras.png"),
    include_bytes!("../assets/screensavers/jeremiah.png"),
    include_bytes!("../assets/screensavers/creation-of-adam.png"),
    include_bytes!("../assets/screensavers/jerome.png"),
    include_bytes!("../assets/screensavers/aristotle-homer.png"),
];

pub fn count() -> usize {
    IMAGES.len()
}

/// Offset of the centred cell grid on `canvas` (negative when the canvas is smaller: clipped).
pub fn origin(canvas: &Canvas) -> (i32, i32) {
    ((canvas.w as i32 - IMG_W as i32 * CELL) / 2, (canvas.h as i32 - IMG_H as i32 * CELL) / 2)
}

/// Decode image `index` into one `bool` per cell (true = lit), row-major, 268 x 362.
fn decode(index: usize) -> Option<Vec<bool>> {
    decode_png(IMAGES[index % IMAGES.len()])
}

/// One `bool` per cell (true = lit or set), row-major, 268 x 362, from a 1-bit grey PNG.
fn decode_png(bytes: &[u8]) -> Option<Vec<bool>> {
    let mut dec = png::Decoder::new(bytes);
    // Unpack 1-bit rows to one byte per pixel (0 or 255).
    dec.set_transformations(png::Transformations::EXPAND);
    let mut reader = dec.read_info().ok()?;
    let info = reader.info();
    if info.width != IMG_W || info.height != IMG_H || info.color_type != png::ColorType::Grayscale {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let out = reader.next_frame(&mut buf).ok()?;
    if out.bit_depth != png::BitDepth::Eight || out.line_size != IMG_W as usize || buf.len() < (IMG_W * IMG_H) as usize {
        return None;
    }
    Some(buf[..(IMG_W * IMG_H) as usize].iter().map(|&v| v >= 128).collect())
}

/// What each cell shows once the wordmark is laid over the poster.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cell {
    Lit,
    Dark,
    /// Wordmark cell in the poster's title shade.
    Title(Shade),
}

/// The poster's cells with the wordmark laid over them. Without a usable mask the poster is
/// returned as it is.
fn compose(poster: &[bool], title: Option<&[bool]>, shade: Shade) -> Vec<Cell> {
    let mut out: Vec<Cell> = poster.iter().map(|&lit| if lit { Cell::Lit } else { Cell::Dark }).collect();
    let Some(title) = title.filter(|t| t.len() == out.len()) else { return out };
    for (cell, &set) in out.iter_mut().zip(title) {
        if set {
            *cell = Cell::Title(shade);
        }
    }
    out
}

/// Fill `canvas` with poster `index % count()`, centred, black around it. False (and nothing
/// drawn) when the image cannot be decoded, so the caller can fall back.
pub fn draw(canvas: &mut Canvas, index: usize) -> bool {
    let Some(poster) = decode(index) else { return false };
    let cells = compose(&poster, decode_png(TITLE).as_deref(), TITLES[index % TITLES.len()]);
    canvas.data.fill(0);
    let (ox, oy) = origin(canvas);
    let (cw, ch) = (canvas.w as i32, canvas.h as i32);
    for cy in 0..IMG_H as i32 {
        let y0 = oy + cy * CELL;
        if y0 + CELL <= 0 || y0 >= ch {
            continue;
        }
        for cx in 0..IMG_W as i32 {
            let x0 = ox + cx * CELL;
            if x0 + CELL <= 0 || x0 >= cw {
                continue;
            }
            let (body, gap) = match cells[(cy as u32 * IMG_W + cx as u32) as usize] {
                Cell::Lit => (LIT, LIT_GAP),
                Cell::Dark => (DARK, DARK_GAP),
                Cell::Title(Shade::Dark) => (DARK, DARK_GAP),
                Cell::Title(Shade::Light) => (LIT, LIT),
            };
            for dy in 0..CELL {
                let y = y0 + dy;
                if y < 0 || y >= ch {
                    continue;
                }
                for dx in 0..CELL {
                    let x = x0 + dx;
                    if x < 0 || x >= cw {
                        continue;
                    }
                    canvas.data[(y * cw + x) as usize] = if dx == CELL - 1 || dy == CELL - 1 { gap } else { body };
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Canvas {
        Canvas { w: 1072, h: 1448, data: vec![7; 1072 * 1448] }
    }

    #[test]
    fn every_image_decodes_and_draws() {
        assert_eq!(count(), 10);
        for i in 0..count() {
            assert!(decode(i).is_some(), "image {i} decodes");
            assert!(draw(&mut canvas(), i), "image {i} draws");
        }
    }

    #[test]
    fn only_the_four_greys_are_used() {
        for i in 0..count() {
            let mut c = canvas();
            assert!(draw(&mut c, i));
            assert!(c.data.iter().all(|v| [LIT, LIT_GAP, DARK, DARK_GAP].contains(v)), "image {i}");
        }
    }

    #[test]
    fn title_is_in_its_shade_and_the_rest_is_the_poster() {
        let title = decode_png(TITLE).expect("title mask decodes");
        assert!(title.iter().any(|&v| v));
        for (i, &shade) in TITLES.iter().enumerate() {
            let poster = decode(i).unwrap();
            let cells = compose(&poster, Some(&title), shade);
            for ((cell, &lit), &set) in cells.iter().zip(&poster).zip(&title) {
                let want = if set { Cell::Title(shade) } else if lit { Cell::Lit } else { Cell::Dark };
                assert_eq!(*cell, want, "poster {i}");
            }
        }
    }

    #[test]
    fn compose_without_a_mask_keeps_the_poster() {
        let poster = decode(0).unwrap();
        let cells = compose(&poster, None, Shade::Dark);
        assert!(cells.iter().zip(&poster).all(|(c, &lit)| *c == if lit { Cell::Lit } else { Cell::Dark }));
    }

    #[test]
    fn index_wraps() {
        let (mut a, mut b) = (canvas(), canvas());
        assert!(draw(&mut a, 3));
        assert!(draw(&mut b, 3 + count() * 5));
        assert_eq!(a.data, b.data);
    }

    #[test]
    fn lit_and_dark_cells_map_to_grey_values() {
        let cells = decode(0).unwrap();
        let mut c = canvas();
        assert!(draw(&mut c, 0));
        let lit = cells.iter().position(|&v| v).expect("a lit cell");
        let dark = cells.iter().position(|&v| !v).expect("a dark cell");
        let px = |i: usize, dx: usize, dy: usize| {
            let (cx, cy) = (i % IMG_W as usize, i / IMG_W as usize);
            c.data[(cy * 4 + dy) * 1072 + cx * 4 + dx]
        };
        assert_eq!((px(lit, 0, 0), px(lit, 3, 0), px(lit, 0, 3)), (255, 0xDD, 0xDD));
        assert_eq!((px(dark, 0, 0), px(dark, 3, 0), px(dark, 0, 3)), (0, 0x50, 0x50));
    }

    #[test]
    fn smaller_canvas_is_clipped() {
        let mut c = Canvas { w: 600, h: 800, data: vec![7; 600 * 800] };
        assert!(draw(&mut c, 0));
        assert!(c.data.iter().all(|v| [LIT, LIT_GAP, DARK, DARK_GAP].contains(v)));
    }
}
