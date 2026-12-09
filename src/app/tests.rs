//! App-level tests: boot-count healthy marker, menus and reader gestures.

use super::*;
use crate::display::{Display, Rect, Refresh};
use crate::gfx::{self, Canvas};
use crate::hw::fake::FakeHw;
use crate::input::script::ScriptInput;

/// Keeps a copy of the last canvas drawn, and the refresh kind of every present.
struct Snap {
    last: Option<Vec<u8>>,
    modes: Vec<Refresh>,
}

impl Display for Snap {
    fn size(&self) -> (u32, u32) {
        (1072, 1448)
    }
    fn present(&mut self, c: &Canvas, _r: Rect, m: Refresh) {
        self.modes.push(m);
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
    /// Refresh kind of every present, in order.
    modes: Vec<Refresh>,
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
    let mut display = Snap { last: None, modes: Vec::new() };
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
    Run { last: display.last.unwrap(), count, covers, marks, trace, code, state, settings, modes: display.modes }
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

#[test]
fn open_menu_taps_the_middle_of_the_menu_button() {
    let (x, y, w, h) = crate::menu::icon_rect(1072);
    assert_eq!(OPEN_MENU, format!("tap:{},{}", x + w / 2, y + h / 2));
}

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
fn picker_next() -> String {
    crate::cover_view::tap_bar(false)
}
fn picker_done() -> String {
    crate::cover_view::tap_bar(true)
}
/// The reader menu's fourth button, Cover.
fn reader_cover() -> String {
    crate::menu::tap_reader_button(3)
}

#[test]
fn cover_picker_saves_the_chosen_style() {
    let open = format!("tap:500,60;{}", reader_cover());
    let plain = run_with("cv0", &format!("{open};{}", picker_done()), Some("1"), true).covers.unwrap();
    let stepped = run_with("cv1", &format!("{open};{};{}", picker_next(), picker_done()), Some("1"), true).covers.unwrap();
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
    let none = run_with("cv2", &format!("{open};{}", picker_next()), Some("1"), true).covers;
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
    // The raised tag: an outline and a shadow in black, far more than anti-aliased glyph edges add.
    let boxed = gray_count(&marked.last, 0).saturating_sub(gray_count(&plain.last, 0));
    assert!(boxed > 300, "no tag drawn ({boxed} extra black pixels)");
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
fn go_to_mark_returns_to_the_marked_page_and_keeps_the_mark() {
    let go = crate::menu::tap_go_to_mark();
    // (The files name the book by path, which differs per run: compare the fields after it.)
    let fields = |t: &Option<String>| t.as_deref().unwrap().split('\t').skip(1).take(3).map(String::from).collect::<Vec<_>>();
    let at_mark = run_with("g0", WORD_HOLD, Some("1"), true);
    // Two pages on, with the menu open: not the marked page.
    let away = run_with("g1", &format!("{WORD_HOLD};next:2;tap:500,60"), Some("1"), true);
    assert_ne!(away.last, at_mark.last);
    assert_ne!(fields(&away.state), fields(&at_mark.state));
    // Go to mark: the same page as when the word was marked, menu closed, mark and position kept.
    let back = run_with("g2", &format!("{WORD_HOLD};next:2;tap:500,60;{go}"), Some("1"), true);
    assert_eq!(back.last, at_mark.last);
    assert_eq!(fields(&back.marks), fields(&at_mark.marks));
    assert_eq!(fields(&back.state), fields(&at_mark.state));
    // The row reflects the mark: the menu looks different with and without one.
    let with = run_with("g3", &format!("{WORD_HOLD};tap:500,60"), Some("1"), true);
    let without = run_with("g4", "tap:500,60", Some("1"), true);
    assert_ne!(with.last, without.last);
    // Without a mark the button is disabled: a tap on it changes nothing.
    let tapped = run_with("g5", &format!("tap:500,60;{go}"), Some("1"), true);
    assert_eq!(tapped.last, without.last);
    // Unmarking (hold again) and reopening the menu shows the disabled row again.
    let cleared = run_with("g6", &format!("{WORD_HOLD};{WORD_HOLD};tap:500,60"), Some("1"), true);
    assert_eq!(cleared.last, without.last);
}

#[test]
fn tapping_the_marked_word_unmarks_it_without_turning_the_page() {
    let marked = run_with("t0", WORD_HOLD, Some("1"), true);
    let plain = run_with("t1", "tick", Some("1"), true);
    // A tap on the marked word clears the mark and leaves the page as it was.
    let tapped = run_with("t2", &format!("{WORD_HOLD};{}", WORD_HOLD.replace("hold", "tap")), Some("1"), true);
    assert_eq!(tapped.marks.as_deref(), Some(""));
    assert_eq!(tapped.last, plain.last);
    assert_ne!(tapped.last, marked.last);
    // A tap elsewhere still turns the page and keeps the mark.
    let elsewhere = run_with("t3", &format!("{WORD_HOLD};tap:900,1000"), Some("1"), true);
    assert!(elsewhere.marks.as_deref().is_some_and(|m| m.ends_with("\t0\t3\t1\n")), "{:?}", elsewhere.marks);
    assert_ne!(elsewhere.last, marked.last);
    assert_ne!(elsewhere.last, plain.last);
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
    let hold = run("l0", "hold:942,65", None);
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
    // The final frame is the power-off screen, not the library.
    let plain = run_with("ph-lib0", "quit", None, false);
    assert_ne!(lib.last, plain.last);
    assert!(gray_count(&lib.last, 0) > 0, "text on the power-off screen");

    // In a book, after turning a page: the position of the second page is saved.
    let book = run_with("ph-book", "next:1;powerhold", None, true);
    assert_eq!(book.code, 44);
    let state = book.state.unwrap_or_default();
    assert!(state.contains("tiny.epub\t0\t21\t0\t"), "position saved: {state:?}");
    assert!(book.settings.is_some());
    // From a book the power-off screen shows the book's cover, like sleep, so it differs from the
    // library's.
    assert_ne!(book.last, lib.last);
    assert!(gray_count(&book.last, 0) > 0, "text on the power-off screen");
}

#[test]
fn power_hold_from_settings_or_the_picker_over_a_book_shows_the_cover() {
    let lib = run_with("ph-lib2", "powerhold", None, false);
    let book = run_with("ph-book2", "powerhold", None, true);
    // Text settings (reader menu button 2) and the cover picker (button 3) open over the book.
    let text = run_with("ph-text", &format!("tap:500,60;{};powerhold", crate::menu::tap_reader_button(2)), None, true);
    assert_eq!(text.code, 44);
    assert_ne!(text.last, lib.last, "the poster is shown instead of the book's cover");
    assert_eq!(text.last, book.last, "same screen as powering off from the book itself");
    let picker = run_with("ph-picker", &format!("tap:500,60;{};powerhold", crate::menu::tap_reader_button(3)), None, true);
    assert_eq!(picker.code, 44);
    assert_ne!(picker.last, lib.last);
}

#[test]
fn only_the_first_screen_flashes_when_changing_screens() {
    // Launch into the book (flash), open the menu, open Text settings, then back to the
    // library through the reader menu: no screen change after the first one flashes.
    let to_settings = format!("tap:500,60;{}", crate::menu::tap_reader_button(2));
    let r = run_with("flash-settings", &to_settings, None, true);
    assert_eq!(r.modes.first(), Some(&Refresh::Full), "the first screen replaces Kobo's");
    assert!(r.modes[1..].iter().all(|m| *m == Refresh::Page), "{:?}", r.modes);
    let to_library = format!("tap:500,60;{}", crate::menu::tap_reader_button(0));
    let r = run_with("flash-library", &to_library, None, true);
    assert!(r.modes[1..].iter().all(|m| *m == Refresh::Page), "{:?}", r.modes);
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

/// Value of `key` in the saved settings.
fn setting(r: &Run, key: &str) -> Option<String> {
    r.settings.as_ref()?.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('\t').map(str::to_string))
}

#[test]
fn reader_light_cells_set_the_level_and_the_last_lit_one_steps_down() {
    use crate::menu::{tap_reader_cell as cell, tap_reader_power as power};
    let open = "tap:500,60";
    let r = run_with("lc0", &format!("{open};{}", cell(false, 10)), None, true);
    assert_eq!(setting(&r, "light").as_deref(), Some("50"));
    let r = run_with("lc1", &format!("{open};{};{}", cell(false, 10), cell(false, 10)), None, true);
    assert_eq!(setting(&r, "light").as_deref(), Some("45"));
    let r = run_with("lc2", &format!("{open};{}", cell(true, 4)), None, true);
    assert_eq!(setting(&r, "warmth").as_deref(), Some("20"));
    // With the backlight off, a light cell switches it on at that level; warmth leaves it off.
    let r = run_with("lc3", &format!("{open};{};{}", power(), cell(false, 20)), None, true);
    assert_eq!(setting(&r, "backlight").as_deref(), Some("1"));
    assert_eq!(setting(&r, "light").as_deref(), Some("100"));
    let r = run_with("lc4", &format!("{open};{};{}", power(), cell(true, 8)), None, true);
    assert_eq!(setting(&r, "backlight").as_deref(), Some("0"));
    assert_eq!(setting(&r, "warmth").as_deref(), Some("40"));
}

#[test]
fn reader_menu_closes_off_the_cards_but_not_on_them() {
    let closed = run_with("cl0", "tap:500,60;tap:500,700", None, true);
    let plain = run_with("cl1", "tick", None, true);
    assert_eq!(closed.last, plain.last, "closing restores the page");
    // A tap on a card's blank spot keeps the menu open.
    let inside = run_with("cl2", "tap:500,60;tap:500,58", None, true);
    assert_ne!(inside.last, plain.last);
}

#[test]
fn the_flush_key_does_a_full_refresh_and_leaves_the_menu_open() {
    use crate::menu::{tap_library_flush, tap_reader_flush};
    for (tag, open, flush, book) in [("fl0", "tap:500,60".to_string(), tap_reader_flush(), true), ("fl1", String::new(), tap_library_flush(), false)] {
        let (open, flush) = (if open.is_empty() { flush.split(';').next().unwrap().to_string() } else { open }, flush.rsplit(';').next().unwrap().to_string());
        let before = run_with(&format!("{tag}a"), &open, None, book);
        let after = run_with(&format!("{tag}b"), &format!("{open};{flush}"), None, book);
        assert_eq!(after.last, before.last, "{tag}: the menu stays as it was");
        assert_eq!(after.modes.len(), before.modes.len() + 1, "{tag}: one more present");
        assert_eq!(after.modes.last(), Some(&Refresh::Full), "{tag}");
        assert_ne!(before.modes.last(), Some(&Refresh::Full), "{tag}");
    }
}
