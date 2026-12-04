//! The USB transfer state machine, handled centrally in `App` (not per view).
//!
//! Normal -> Prompt -> (Transfer | back to Normal) ; Transfer -> Normal (or Fail on a
//! failed disable); a failed enable shows Fail and returns to Normal on Back.

use crate::app::App;
use crate::library_view::LibraryView;
use crate::settings::Settings;
use crate::state::State;
use crate::ui::*;
use crate::usb_view::{FailView, PromptView, StatusView, TransferView};

/// Consecutive Ticks without power before transfer mode is left (debounce).
const UNPLUG_TICKS: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Prompt { cable: bool },
    Transfer,
    /// A failed enable (`disable == false`) or disable.
    Fail { disable: bool },
}

pub struct UsbFlow {
    pub mode: Mode,
    /// The view the prompt was opened over, resumed on "Just charge" / "Back".
    ret: Option<Box<dyn View>>,
    last_present: bool,
    /// "Just charge" (or a finished session): no new prompt until the cable goes away.
    suppressed: bool,
    absent_ticks: u32,
}

impl UsbFlow {
    pub fn new() -> UsbFlow {
        UsbFlow { mode: Mode::Normal, ret: None, last_present: false, suppressed: false, absent_ticks: 0 }
    }
}

type Slot = Option<Box<dyn View>>;

impl App<'_> {
    fn note(&mut self, _what: &'static str) {
        #[cfg(test)]
        self.trace.push(_what);
    }

    /// Handle a Tick centrally. Returns true if it was consumed (the view changed).
    pub(crate) fn usb_tick(&mut self, view: &mut Box<dyn View>, parent: &mut Slot) -> bool {
        match self.uf.mode {
            Mode::Transfer => {
                if self.usb.power_present() {
                    self.uf.absent_ticks = 0;
                } else {
                    self.uf.absent_ticks += 1;
                }
                if self.uf.absent_ticks >= UNPLUG_TICKS {
                    log!("usb: cable unplugged during transfer");
                    self.leave_transfer(view);
                    return true;
                }
                if self.usb.ejected() {
                    log!("usb: host ejected the drive");
                    self.leave_transfer(view);
                    return true;
                }
                true
            }
            Mode::Normal => {
                let present = self.usb.host_connected();
                let edge = present && !self.uf.last_present;
                self.uf.last_present = present;
                if !present {
                    self.uf.suppressed = false;
                }
                if edge && !self.uf.suppressed {
                    log!("usb: host connected, prompting");
                    self.show_prompt(view, true);
                    return true;
                }
                false
            }
            Mode::Prompt { cable: true } => {
                if !self.usb.host_connected() {
                    log!("usb: unplugged while prompting");
                    self.uf.last_present = false;
                    self.uf.suppressed = false;
                    self.dismiss(view, parent);
                    return true;
                }
                false
            }
            Mode::Prompt { cable: false } => false,
            Mode::Fail { .. } => false,
        }
    }

    /// Run one of the `Action::Usb*` actions.
    pub(crate) fn usb_action(&mut self, act: Action, view: &mut Box<dyn View>, parent: &mut Slot) {
        match act {
            Action::OpenUsb => {
                let cable = self.usb.power_present();
                self.show_prompt(view, cable);
            }
            Action::UsbTransfer => self.start_transfer(view, parent),
            Action::UsbDismiss => {
                // "Just charge": no new prompt until unplug and re-plug.
                if self.uf.mode == (Mode::Prompt { cable: true }) || matches!(self.uf.mode, Mode::Fail { .. }) {
                    self.uf.suppressed = true;
                }
                self.dismiss(view, parent);
            }
            Action::UsbDisconnect | Action::UsbRetry => self.leave_transfer(view),
            _ => {}
        }
    }

    fn show_prompt(&mut self, view: &mut Box<dyn View>, cable: bool) {
        let old = std::mem::replace(view, Box::new(PromptView { cable }));
        if self.uf.mode == Mode::Normal {
            self.uf.ret = Some(old);
        }
        self.uf.mode = Mode::Prompt { cable };
        self.note(if cable { "prompt" } else { "prompt-nocable" });
        view.enter(&mut self.ctx);
    }

    /// Leave a prompt or failure screen: back to the view underneath, else the Library.
    fn dismiss(&mut self, view: &mut Box<dyn View>, parent: &mut Slot) {
        let was_fail = matches!(self.uf.mode, Mode::Fail { .. });
        self.uf.mode = Mode::Normal;
        match self.uf.ret.take() {
            Some(v) if !was_fail => {
                *view = v;
                self.note("resume");
                view.resume(&mut self.ctx);
            }
            _ => {
                *parent = None;
                self.reopen(view);
            }
        }
    }

    fn start_transfer(&mut self, view: &mut Box<dyn View>, parent: &mut Slot) {
        // Drop every view (the open book holds its EPUB file) before the partition goes away.
        // State, settings and the library cache are written whole on change and hold no
        // handles; fonts are read fully into memory.
        self.uf.ret = None;
        *parent = None;
        *view = Box::new(StatusView { title: "Preparing\u{2026}", sub: "Closing files on the device" });
        self.uf.mode = Mode::Transfer;
        self.uf.absent_ticks = 0;
        self.note("preparing");
        view.enter(&mut self.ctx);
        match self.usb.enable() {
            Ok(()) => {
                log!("usb: transfer mode on");
                *view = Box::new(TransferView);
                self.note("transfer");
            }
            Err(msg) => {
                log!("usb: enable failed: {msg}");
                *view = Box::new(FailView { title: "Could not start USB transfer", msg, retry: false });
                self.uf.mode = Mode::Fail { disable: false };
                self.note("enable-failed");
            }
        }
        view.enter(&mut self.ctx);
    }

    /// Run usb-disable.sh, then reload state, re-scan and show the Library.
    fn leave_transfer(&mut self, view: &mut Box<dyn View>) {
        *view = Box::new(StatusView { title: "Finishing up\u{2026}", sub: "Checking and reopening the library" });
        self.note("finishing");
        view.enter(&mut self.ctx);
        match self.usb.disable() {
            Ok(()) => {
                log!("usb: transfer mode off");
                self.uf.mode = Mode::Normal;
                // The cable is probably still in: do not prompt again until it is replugged.
                self.uf.suppressed = true;
                if crate::app::new_build_present(&self.ctx.state_dir) {
                    log!("usb: new build on the partition, restarting into it");
                    *view = Box::new(StatusView { title: "Updating Folio\u{2026}", sub: "Restarting with the new version" });
                    view.enter(&mut self.ctx);
                    self.reload = true;
                    return;
                }
                self.reopen(view);
            }
            Err(msg) => {
                log!("usb: disable failed: {msg}");
                *view = Box::new(FailView { title: "Could not finish USB transfer", msg, retry: true });
                self.uf.mode = Mode::Fail { disable: true };
                self.note("disable-failed");
                view.enter(&mut self.ctx);
            }
        }
    }

    /// Re-open state and settings from disk, re-scan, show the Library.
    fn reopen(&mut self, view: &mut Box<dyn View>) {
        let dir = self.ctx.state_dir.clone();
        self.ctx.state = State::load(&dir);
        self.ctx.covers = crate::covers::Covers::load(&dir);
        self.ctx.marks = crate::marks::Marks::load(&dir);
        self.ctx.settings = Settings::load(&dir);
        *view = Box::new(LibraryView::new(&mut self.ctx));
        self.note("library");
        view.enter(&mut self.ctx);
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::display::null::NullDisplay;
    use crate::gfx;
    use crate::input::script::ScriptInput;
    use crate::usb::{FakeShared, FakeUsb};

    // Button centres (1072x1448): prompt "Transfer files" / "Just charge", Disconnect,
    // failure "Back", and the Library menu: the header menu button then "USB transfer".
    const TRANSFER: &str = "tap:536,700";
    const CHARGE: &str = "tap:536,900";
    const DISCONNECT: &str = "tap:536,850";
    const BACK: &str = "tap:536,1150";
    const USB_BTN: &str = "tap:942,65;tap:535,420";

    fn run(script: &str, fail: bool) -> (i32, Vec<&'static str>, Vec<&'static str>) {
        let dir = std::env::temp_dir().join(format!("folio-usb-test-{}-{}", std::process::id(), script.len()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("root")).unwrap();
        std::fs::create_dir_all(dir.join("state")).unwrap();
        let shared: FakeShared = Default::default();
        shared.borrow_mut().fail = fail;
        let mut display = NullDisplay::new((1072, 1448));
        let mut input = ScriptInput::parse(script, Some(shared.clone())).unwrap();
        let fonts = gfx::Fonts::new(gfx::discover(&dir.join("nofonts")), gfx::BUILTIN_NAME).unwrap();
        let mut hw = crate::hw::fake::FakeHw::new();
        let mut app = App::new(
            &mut display,
            &mut input,
            fonts,
            dir.join("root"),
            dir.join("state"),
            Box::new(FakeUsb { shared: shared.clone() }),
            &mut hw,
        );
        let code = app.run(None);
        let trace = std::mem::take(&mut app.trace);
        let calls = shared.borrow().calls.clone();
        let _ = std::fs::remove_dir_all(&dir);
        (code, trace, calls)
    }

    #[test]
    fn plug_prompt_transfer_eject_library() {
        let (code, trace, calls) = run(&format!("usbplug;{TRANSFER};usbeject;quit"), false);
        assert_eq!(code, 0);
        assert_eq!(trace, ["prompt", "preparing", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn just_charge_suppresses_until_replug() {
        let (code, trace, calls) = run(&format!("usbplug;{CHARGE};tick;tick;usbunplug;usbplug;{CHARGE};quit"), false);
        assert_eq!(code, 0);
        assert_eq!(trace, ["prompt", "resume", "prompt", "resume"]);
        assert!(calls.is_empty());
    }

    #[test]
    fn enable_failure_shows_failure_then_library() {
        let (code, trace, calls) = run(&format!("usbplug;{TRANSFER};{BACK};tick;quit"), true);
        assert_eq!(code, 0);
        assert_eq!(trace, ["prompt", "preparing", "enable-failed", "library"]);
        assert_eq!(calls, ["enable"]);
    }

    #[test]
    fn unplug_during_transfer_leaves_after_debounce() {
        // One missed Tick is a blip: still in transfer mode.
        let (_, trace, calls) = run(&format!("usbplug;{TRANSFER};usbunplug;usbplug;{DISCONNECT};quit"), false);
        assert_eq!(trace, ["prompt", "preparing", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
        // Two in a row: leave without any tap.
        let (code, trace, calls) = run(&format!("usbplug;{TRANSFER};usbunplug;tick;power;quit"), false);
        assert_eq!(trace, ["prompt", "preparing", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
        assert_eq!(code, 0);
    }

    #[test]
    fn transfer_mode_ignores_other_input() {
        let (code, trace, calls) = run(&format!("usbplug;{TRANSFER};power;swipeleft;tap:5,5;tick;{DISCONNECT};quit"), false);
        assert_eq!(code, 0);
        assert_eq!(trace, ["prompt", "preparing", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn manual_prompt_without_cable() {
        let (_, trace, calls) = run(&format!("{USB_BTN};{CHARGE};quit"), false);
        assert_eq!(trace, ["prompt-nocable", "resume"]);
        assert!(calls.is_empty());
        // "Try anyway" goes ahead.
        let (_, trace, calls) = run(&format!("{USB_BTN};{TRANSFER};{DISCONNECT};quit"), false);
        assert_eq!(trace, ["prompt-nocable", "preparing", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }
}
