//! App-level tests: boot-count healthy marker and the boot-mode exit button label.

use super::*;
use crate::display::{Display, Rect, Refresh};
use crate::gfx::{self, Canvas};
use crate::hw::fake::FakeHw;
use crate::input::script::ScriptInput;

/// Keeps a copy of the canvas from the first frame drawn.
struct Snap {
    first: Option<Vec<u8>>,
}

impl Display for Snap {
    fn size(&self) -> (u32, u32) {
        (1072, 1448)
    }
    fn present(&mut self, c: &Canvas, _r: Rect, _m: Refresh) {
        self.first.get_or_insert_with(|| c.data.clone());
    }
}

/// Runs the app on a script; returns the first frame and the contents of `boot-count`
/// afterwards (None = file absent), starting from `initial` (None = absent).
fn run(tag: &str, script: &str, boot: bool, initial: Option<&str>) -> (Vec<u8>, Option<String>) {
    let dir = std::env::temp_dir().join(format!("folio-app-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("root")).unwrap();
    std::fs::create_dir_all(dir.join("state")).unwrap();
    if let Some(v) = initial {
        std::fs::write(dir.join("state/boot-count"), v).unwrap();
    }
    let mut display = Snap { first: None };
    let mut input = ScriptInput::parse(script, None).unwrap();
    let fonts = gfx::Fonts::new(gfx::discover(&dir.join("nofonts")), gfx::BUILTIN_NAME).unwrap();
    let mut hw = FakeHw::new();
    let usb = Box::new(crate::usb::FakeUsb { shared: Default::default() });
    let mut app = App::new(&mut display, &mut input, fonts, dir.join("root"), dir.join("state"), usb, &mut hw);
    app.set_boot(boot);
    app.run(None);
    let count = std::fs::read_to_string(dir.join("state/boot-count")).ok();
    let _ = std::fs::remove_dir_all(&dir);
    (display.first.unwrap(), count)
}

#[test]
fn twenty_ticks_clear_boot_count() {
    let (_, c) = run("t19", &"tick;".repeat(19), true, Some("1"));
    assert_eq!(c.as_deref(), Some("1"), "19 ticks is not enough");
    let (_, c) = run("t20", &"tick;".repeat(20), true, Some("1"));
    assert_eq!(c.as_deref().map(str::trim), Some("0"));
}

#[test]
fn three_inputs_clear_boot_count() {
    let (_, c) = run("i2", "tap:5,5;tap:5,5", true, Some("1"));
    assert_eq!(c.as_deref(), Some("1"), "2 inputs is not enough");
    let (_, c) = run("i3", "tap:5,5;swipeleft;tap:5,5", true, Some("1"));
    assert_eq!(c.as_deref().map(str::trim), Some("0"));
}

#[test]
fn non_boot_run_also_clears_boot_count() {
    let (_, c) = run("nb", &"tick;".repeat(20), false, Some("2"));
    assert_eq!(c.as_deref().map(str::trim), Some("0"));
}

#[test]
fn exit_button_says_kobo_only_in_boot_mode() {
    let (stock, _) = run("w0", "", false, None);
    let (boot, _) = run("w1", "", true, None);
    let (x, y, w, h) = crate::ui::exit_rect(1072);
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
