//! App-level tests: boot-count healthy marker and the boot-mode exit button label.

use super::*;
use crate::display::{Display, Rect, Refresh};
use crate::gfx::{self, Canvas};
use crate::hw::fake::FakeHw;
use crate::input::script::ScriptInput;

/// Keeps a copy of the last canvas drawn.
struct Snap {
    last: Option<Vec<u8>>,
}

impl Display for Snap {
    fn size(&self) -> (u32, u32) {
        (1072, 1448)
    }
    fn present(&mut self, c: &Canvas, _r: Rect, _m: Refresh) {
        self.last = Some(c.data.clone());
    }
}

struct Run {
    /// The canvas at the last present.
    last: Vec<u8>,
    /// Contents of `boot-count` afterwards (None = file absent).
    count: Option<String>,
    /// Contents of `covers.tsv` afterwards.
    covers: Option<String>,
    /// Contents of `marks.tsv` afterwards.
    marks: Option<String>,
}

/// Runs the app on a script, starting with `boot-count` = `initial` (None = absent). With
/// `book` a tiny EPUB is put in the library and opened directly (the reader).
fn run_with(tag: &str, script: &str, boot: bool, initial: Option<&str>, book: bool) -> Run {
    let dir = std::env::temp_dir().join(format!("folio-app-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("root")).unwrap();
    std::fs::create_dir_all(dir.join("state")).unwrap();
    let epub = dir.join("root/tiny.epub");
    if book {
        std::fs::write(&epub, tiny_epub()).unwrap();
    }
    if let Some(v) = initial {
        std::fs::write(dir.join("state/boot-count"), v).unwrap();
    }
    let mut display = Snap { last: None };
    let mut input = ScriptInput::parse(script, None).unwrap();
    let fonts = gfx::Fonts::new(gfx::discover(&dir.join("nofonts")), gfx::BUILTIN_NAME).unwrap();
    let mut hw = FakeHw::new();
    let usb = Box::new(crate::usb::FakeUsb { shared: Default::default() });
    let mut app = App::new(&mut display, &mut input, fonts, dir.join("root"), dir.join("state"), usb, &mut hw);
    app.set_boot(boot);
    app.run(book.then_some(epub));
    let count = std::fs::read_to_string(dir.join("state/boot-count")).ok();
    let covers = std::fs::read_to_string(dir.join("state/covers.tsv")).ok();
    let marks = std::fs::read_to_string(dir.join("state/marks.tsv")).ok();
    let _ = std::fs::remove_dir_all(&dir);
    Run { last: display.last.unwrap(), count, covers, marks }
}

fn run(tag: &str, script: &str, boot: bool, initial: Option<&str>) -> Run {
    run_with(tag, script, boot, initial, false)
}

/// A tiny valid EPUB with one chapter of text.
fn tiny_epub() -> Vec<u8> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut add = |name: &str, body: &str| {
        z.start_file(name, stored).unwrap();
        z.write_all(body.as_bytes()).unwrap();
    };
    add("mimetype", "application/epub+zip");
    add("META-INF/container.xml", r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#);
    add("content.opf", r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Tiny</dc:title><dc:creator>A. Writer</dc:creator></metadata><manifest><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c"/></spine></package>"#);
    add("c.xhtml", &format!("<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><h1>One</h1>{}</body></html>", "<p>Some words to read here and there.</p>".repeat(30)));
    z.finish().unwrap().into_inner()
}

/// Tap on the library's menu button.
const OPEN_MENU: &str = "tap:942,65";

/// Centre of library-menu button `i` (the test hardware has warmth).
fn library_button(i: usize) -> String {
    let (x, y, w, h) = crate::menu::Layout::with_warmth(true, crate::menu::Kind::Library).button(1072, i);
    format!("tap:{},{}", x + w / 2, y + h / 2)
}

#[test]
fn twenty_ticks_clear_boot_count() {
    let c = run("t19", &"tick;".repeat(19), true, Some("1")).count;
    assert_eq!(c.as_deref(), Some("1"), "19 ticks is not enough");
    let c = run("t20", &"tick;".repeat(20), true, Some("1")).count;
    assert_eq!(c.as_deref().map(str::trim), Some("0"));
}

#[test]
fn three_inputs_clear_boot_count() {
    let c = run("i2", "tap:5,5;tap:5,5", true, Some("1")).count;
    assert_eq!(c.as_deref(), Some("1"), "2 inputs is not enough");
    let c = run("i3", "tap:5,5;swipeleft;tap:5,5", true, Some("1")).count;
    assert_eq!(c.as_deref().map(str::trim), Some("0"));
}

#[test]
fn non_boot_run_also_clears_boot_count() {
    let c = run("nb", &"tick;".repeat(20), false, Some("2")).count;
    assert_eq!(c.as_deref().map(str::trim), Some("0"));
}

#[test]
fn exit_button_says_kobo_only_in_boot_mode() {
    // The library menu is open in the last frame; only the third button differs.
    let stock = run("w0", OPEN_MENU, false, None).last;
    let boot = run("w1", OPEN_MENU, true, None).last;
    let (x, y, w, h) = crate::menu::Layout::with_warmth(true, crate::menu::Kind::Library).button(1072, 2);
    let mut inside = false;
    for row in 0..1448usize {
        for col in 0..1072usize {
            let i = row * 1072 + col;
            let (cx, cy) = (col as i32, row as i32);
            if cx >= x && cx < x + w && cy >= y && cy < y + h {
                inside |= stock[i] != boot[i];
            } else {
                assert_eq!(stock[i], boot[i], "pixel outside the exit button differs at ({col},{row})");
            }
        }
    }
    assert!(inside, "label inside the exit button did not change");
}

#[test]
fn library_menu_exit_button_exits() {
    // Two taps (< 3 inputs) leave boot-count alone; the ticks after them only count if the app
    // is still running.
    let ticks = "tick;".repeat(20);
    let exited = run("e0", &format!("{OPEN_MENU};{};{ticks}", library_button(2)), true, Some("1")).count;
    assert_eq!(exited.as_deref(), Some("1"), "the Kobo button should have exited");
    // Control: closing the menu again keeps the app running.
    let kept = run("e1", &format!("{OPEN_MENU};{OPEN_MENU};{ticks}"), true, Some("1")).count;
    assert_eq!(kept.as_deref().map(str::trim), Some("0"));
}

#[test]
fn reader_menu_has_no_exit() {
    // Open the menu in the reader, then tap where the old Exit button was (top right) and
    // check the app keeps running.
    let ticks = "tick;".repeat(20);
    let c = run_with("r0", &format!("tap:500,60;tap:880,80;{ticks}"), true, Some("1"), true).count;
    assert_eq!(c.as_deref().map(str::trim), Some("0"), "the app exited from the reader menu");
}

/// Centre of the cover picker's bar buttons (see `cover_view`): next, done.
const PICKER_NEXT: &str = "tap:595,1383";
const PICKER_DONE: &str = "tap:967,1383";
/// The reader menu's fourth button, Cover.
const READER_COVER: &str = "tap:909,180";

#[test]
fn cover_picker_saves_the_chosen_style() {
    let open = format!("tap:500,60;{READER_COVER}");
    let plain = run_with("cv0", &format!("{open};{PICKER_DONE}"), true, Some("1"), true).covers.unwrap();
    let stepped = run_with("cv1", &format!("{open};{PICKER_NEXT};{PICKER_DONE}"), true, Some("1"), true).covers.unwrap();
    let parse = |t: &str| {
        let f: Vec<&str> = t.trim_end().split('\t').collect();
        assert_eq!(f.len(), 3, "{t:?}");
        assert!(f[0].ends_with("tiny.epub"));
        (crate::ascii_cover::Style::from_key(f[1]).unwrap(), f[2].to_string())
    };
    let (a, va) = parse(&plain);
    let (b, vb) = parse(&stepped);
    assert_eq!(va, "0");
    assert_eq!(vb, "0");
    assert_eq!(crate::ascii_cover::Style::ALL[(a.index() + 1) % crate::ascii_cover::Style::ALL.len()], b);
    // Without Done nothing is saved.
    let none = run_with("cv2", &format!("{open};{PICKER_NEXT}"), true, Some("1"), true).covers;
    assert!(none.is_none());
}

/// A point on a word of the tiny book's first page (second line of text).
const WORD_HOLD: &str = "hold:200,400";

fn gray_count(canvas: &[u8], v: u8) -> usize {
    canvas.iter().filter(|&&p| p == v).count()
}

#[test]
fn long_press_marks_a_word_and_a_second_one_clears_it() {
    let plain = run_with("m0", "tick", true, Some("1"), true);
    assert!(plain.marks.is_none());
    let marked = run_with("m1", WORD_HOLD, true, Some("1"), true);
    let line = marked.marks.expect("marks.tsv written");
    let f: Vec<&str> = line.trim_end().split('\t').collect();
    assert_eq!(f.len(), 4, "{line:?}");
    assert!(f[0].ends_with("tiny.epub"));
    assert_eq!(f[1], "0");
    assert!(f[2].parse::<usize>().unwrap() >= 1, "a paragraph block (the heading is block 0): {line:?}");
    // The gray box: a filled rect of 184, far more than anti-aliased glyph edges give.
    let boxed = gray_count(&marked.last, 184).saturating_sub(gray_count(&plain.last, 184));
    assert!(boxed > 500, "no gray box drawn ({boxed} extra 184 pixels)");
    assert_ne!(marked.last, plain.last);
    // Holding the same word again removes the mark and the box.
    let cleared = run_with("m2", &format!("{WORD_HOLD};{WORD_HOLD}"), true, Some("1"), true);
    assert_eq!(cleared.marks.as_deref(), Some(""));
    assert_eq!(cleared.last, plain.last);
    // A hold on another word moves the mark.
    let moved = run_with("m3", &format!("{WORD_HOLD};hold:600,400"), true, Some("1"), true);
    assert_ne!(moved.marks, Some(line));
    assert_eq!(moved.marks.as_deref().unwrap().lines().count(), 1);
}

#[test]
fn long_press_off_the_text_acts_as_a_tap() {
    // Below the last line of text, or in the top zone's blank margin: no word, so like a tap.
    let hold = run_with("h0", "hold:900,1380", true, Some("1"), true);
    let tap = run_with("h1", "tap:900,1380", true, Some("1"), true);
    assert_eq!(hold.last, tap.last);
    assert!(hold.marks.is_none());
    // With the menu open a hold is a tap too, even on a word.
    let hold = run_with("h2", "tap:500,60;hold:200,400", true, Some("1"), true);
    let tap = run_with("h3", "tap:500,60;tap:200,400", true, Some("1"), true);
    assert_eq!(hold.last, tap.last);
    assert!(hold.marks.is_none());
}

#[test]
fn long_press_in_the_library_acts_as_a_tap() {
    let hold = run("l0", &"hold:942,65", false, None);
    let tap = run("l1", "tap:942,65", false, None);
    assert_eq!(hold.last, tap.last);
    // The menu really opened (differs from the plain library).
    assert_ne!(hold.last, run("l2", "tick", false, None).last);
}
