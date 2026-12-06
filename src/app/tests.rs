//! App-level tests: boot-count healthy marker, menus and reader gestures.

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
    /// The trace notes (see `App::note`).
    trace: Vec<&'static str>,
    /// The exit code of `App::run`.
    code: i32,
    /// Contents of `state.tsv` afterwards (reading positions).
    state: Option<String>,
    /// Contents of `settings.tsv` afterwards.
    settings: Option<String>,
}

/// Runs the app on a script, starting with `boot-count` = `initial` (None = absent). With
/// `book` a tiny EPUB is put in the library and opened directly (the reader).
fn run_with(tag: &str, script: &str, initial: Option<&str>, book: bool) -> Run {
    run_full(tag, script, initial, book, true)
}

/// Like `run_with`, with Wi-Fi transfer installed (or not).
fn run_full(tag: &str, script: &str, initial: Option<&str>, book: bool, wifi_available: bool) -> Run {
    run_full_hw(tag, script, initial, book, wifi_available, &mut FakeHw::new())
}

/// Like `run_full`, on the given fake hardware.
fn run_full_hw(tag: &str, script: &str, initial: Option<&str>, book: bool, wifi_available: bool, hw: &mut FakeHw) -> Run {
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
    let usb = Box::new(crate::usb::FakeUsb { shared: Default::default() });
    let mut wifi = crate::wifi::FakeWifi::new(false);
    wifi.available = wifi_available;
    let wifi = Box::new(wifi);
    let mut app = App::new(&mut display, &mut input, fonts, dir.join("root"), dir.join("state"), usb, wifi, hw);
    let code = app.run(book.then_some(epub));
    let trace = std::mem::take(&mut app.trace);
    let count = std::fs::read_to_string(dir.join("state/boot-count")).ok();
    let covers = std::fs::read_to_string(dir.join("state/covers.tsv")).ok();
    let marks = std::fs::read_to_string(dir.join("state/marks.tsv")).ok();
    let state = std::fs::read_to_string(dir.join("state/state.tsv")).ok();
    let settings = std::fs::read_to_string(dir.join("state/settings.tsv")).ok();
    let _ = std::fs::remove_dir_all(&dir);
    Run { last: display.last.unwrap(), count, covers, marks, trace, code, state, settings }
}

fn run(tag: &str, script: &str, initial: Option<&str>) -> Run {
    run_with(tag, script, initial, false)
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

/// Tap on library-menu button `b` with the menu already open (the test hardware has warmth).
fn library_button(wifi: bool, b: crate::menu::LibButton) -> String {
    let tokens = crate::menu::tap_button(wifi, b);
    tokens.split_once(';').unwrap().1.to_string()
}

#[test]
fn twenty_ticks_clear_boot_count() {
    let c = run("t19", &"tick;".repeat(19), Some("1")).count;
    assert_eq!(c.as_deref(), Some("1"), "19 ticks is not enough");
    let c = run("t20", &"tick;".repeat(20), Some("1")).count;
    assert_eq!(c.as_deref().map(str::trim), Some("0"));
}

#[test]
fn three_inputs_clear_boot_count() {
    let c = run("i2", "tap:5,5;tap:5,5", Some("1")).count;
    assert_eq!(c.as_deref(), Some("1"), "2 inputs is not enough");
    let c = run("i3", "tap:5,5;swipeleft;tap:5,5", Some("1")).count;
    assert_eq!(c.as_deref().map(str::trim), Some("0"));
}

#[test]
fn non_boot_run_also_clears_boot_count() {
    let c = run("nb", &"tick;".repeat(20), Some("2")).count;
    assert_eq!(c.as_deref().map(str::trim), Some("0"));
}

#[test]
fn quit_ends_the_run_before_it_is_healthy() {
    // Two taps (< 3 inputs) leave boot-count alone; the ticks after them only count if the app
    // is still running.
    let ticks = "tick;".repeat(20);
    let quit = run("e0", &format!("{OPEN_MENU};quit;{ticks}"), Some("1")).count;
    assert_eq!(quit.as_deref(), Some("1"), "quit should have ended the run");
    // Control: closing the menu again keeps the app running.
    let kept = run("e1", &format!("{OPEN_MENU};{OPEN_MENU};{ticks}"), Some("1")).count;
    assert_eq!(kept.as_deref().map(str::trim), Some("0"));
}

#[test]
fn reader_menu_has_no_exit() {
    // Open the menu in the reader, then tap at the top right and check the app keeps running.
    let ticks = "tick;".repeat(20);
    let c = run_with("r0", &format!("tap:500,60;tap:880,80;{ticks}"), Some("1"), true).count;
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
    let plain = run_with("cv0", &format!("{open};{PICKER_DONE}"), Some("1"), true).covers.unwrap();
    let stepped = run_with("cv1", &format!("{open};{PICKER_NEXT};{PICKER_DONE}"), Some("1"), true).covers.unwrap();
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
    let none = run_with("cv2", &format!("{open};{PICKER_NEXT}"), Some("1"), true).covers;
    assert!(none.is_none());
}

/// A point on a word of the tiny book's first page (second line of text).
const WORD_HOLD: &str = "hold:200,400";

fn gray_count(canvas: &[u8], v: u8) -> usize {
    canvas.iter().filter(|&&p| p == v).count()
}

#[test]
fn long_press_marks_a_word_and_a_second_one_clears_it() {
    let plain = run_with("m0", "tick", Some("1"), true);
    assert!(plain.marks.is_none());
    let marked = run_with("m1", WORD_HOLD, Some("1"), true);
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
    let cleared = run_with("m2", &format!("{WORD_HOLD};{WORD_HOLD}"), Some("1"), true);
    assert_eq!(cleared.marks.as_deref(), Some(""));
    assert_eq!(cleared.last, plain.last);
    // A hold on another word moves the mark.
    let moved = run_with("m3", &format!("{WORD_HOLD};hold:600,400"), Some("1"), true);
    assert_ne!(moved.marks, Some(line));
    assert_eq!(moved.marks.as_deref().unwrap().lines().count(), 1);
}

#[test]
fn long_press_off_the_text_acts_as_a_tap() {
    // Below the last line of text, or in the top zone's blank margin: no word, so like a tap.
    let hold = run_with("h0", "hold:900,1380", Some("1"), true);
    let tap = run_with("h1", "tap:900,1380", Some("1"), true);
    assert_eq!(hold.last, tap.last);
    assert!(hold.marks.is_none());
    // With the menu open a hold is a tap too, even on a word.
    let hold = run_with("h2", "tap:500,60;hold:200,400", Some("1"), true);
    let tap = run_with("h3", "tap:500,60;tap:200,400", Some("1"), true);
    assert_eq!(hold.last, tap.last);
    assert!(hold.marks.is_none());
}

#[test]
fn long_press_in_the_library_acts_as_a_tap() {
    let hold = run("l0", &"hold:942,65", None);
    let tap = run("l1", "tap:942,65", None);
    assert_eq!(hold.last, tap.last);
    // The menu really opened (differs from the plain library).
    assert_ne!(hold.last, run("l2", "tick", None).last);
}

#[test]
fn wifi_button_is_drawn_only_when_available() {
    let with = run_full("wb0", OPEN_MENU, None, false, true).last;
    let without = run_full("wb1", OPEN_MENU, None, false, false).last;
    assert_ne!(with, without);
    // Tapping the third position starts Wi-Fi when it is there, and does not when it is not.
    let wifi_at = library_button(true, crate::menu::LibButton::Wifi);
    let yes = run_full("wb2", &format!("{OPEN_MENU};{wifi_at};quit"), None, false, true);
    assert!(yes.trace.contains(&"wifi-connecting"));
    let no = run_full("wb3", &format!("{OPEN_MENU};{wifi_at};quit"), None, false, false);
    assert!(!no.trace.contains(&"wifi-connecting"));
}

#[test]
fn each_library_button_runs_its_action_in_both_layouts() {
    use crate::menu::LibButton::Usb;
    for wifi in [true, false] {
        let usb = run_full("ea0", &format!("{OPEN_MENU};{};quit", library_button(wifi, Usb)), None, false, wifi);
        assert_eq!(usb.trace, ["prompt-nocable"]);
    }
}

#[test]
fn power_hold_powers_off_from_the_library_and_a_book() {
    let lib = run_with("ph-lib", "powerhold", None, false);
    assert_eq!(lib.code, EXIT_POWER_OFF);
    assert_eq!(lib.code, 44);
    assert!(lib.settings.is_some(), "settings are saved before powering off");
    // The final frame is the power-off screen, not the library, and is the same for both.
    let plain = run_with("ph-lib0", "quit", None, false);
    assert_ne!(lib.last, plain.last);
    assert!(gray_count(&lib.last, 0) > 0, "text on the power-off screen");

    // In a book, after turning a page: the position of the second page is saved.
    let book = run_with("ph-book", "next:1;powerhold", None, true);
    assert_eq!(book.code, 44);
    let state = book.state.unwrap_or_default();
    assert!(state.contains("tiny.epub\t0\t21\t0\t"), "position saved: {state:?}");
    assert!(book.settings.is_some());
    // Same screen as from the library.
    assert_eq!(book.last, lib.last);
}

#[test]
fn power_hold_in_the_menu_still_powers_off() {
    let r = run("ph-menu", &format!("{OPEN_MENU};powerhold"), None);
    assert_eq!(r.code, 44);
}

// Empty battery.

fn battery(percent: Option<u32>, charging: bool) -> crate::hw::Battery {
    crate::hw::Battery { percent, charging }
}

#[test]
fn empty_battery_at_startup_powers_off_with_the_battery_screen() {
    let mut hw = FakeHw::new();
    hw.battery = battery(Some(3), false);
    let r = run_full_hw("bat-start", "tick;tick", None, false, true, &mut hw);
    assert_eq!(r.code, EXIT_POWER_OFF);
    assert!(r.settings.is_some(), "state is saved first");
    // Not the "Powered off" screen of a power-key hold.
    let held = run_with("bat-held", "powerhold", None, false);
    assert_ne!(r.last, held.last);
    assert!(gray_count(&r.last, 0) > 0);
    assert!(hw.alarm.is_none());
}

#[test]
fn battery_levels_that_do_not_power_off() {
    for b in [battery(Some(3), true), battery(Some(4), false), battery(None, false), battery(Some(0), true)] {
        let mut hw = FakeHw::new();
        hw.battery = b;
        let r = run_full_hw("bat-ok", &"tick;".repeat(130), None, false, true, &mut hw);
        assert_eq!(r.code, 0, "{b:?}");
    }
}

#[test]
fn battery_dropping_while_reading_powers_off_within_a_minute_and_saves_the_position() {
    // How many reads the start-up takes, so the drop comes right after it.
    let mut probe = FakeHw::new();
    run_full_hw("bat-probe", "next:1", None, true, true, &mut probe);
    let startup = probe.battery_reads;
    let mut hw = FakeHw::new();
    hw.battery_drop = Some((startup, battery(Some(3), false)));
    let script = format!("next:1;{}", "tick;".repeat(59));
    // 59 ticks: not due yet.
    let early = run_full_hw("bat-early", &script, None, true, true, &mut hw);
    assert_eq!(early.code, 0);
    // The 60th tick reads it and powers off; the later events are never read.
    let mut hw = FakeHw::new();
    hw.battery_drop = Some((startup, battery(Some(3), false)));
    let r = run_full_hw("bat-drop", &format!("{script}tick;tap:5,5;tap:5,5;next:1"), None, true, true, &mut hw);
    assert_eq!(r.code, EXIT_POWER_OFF);
    let state = r.state.unwrap_or_default();
    assert!(state.contains("tiny.epub\t0\t21\t0\t"), "position saved: {state:?}");
}
