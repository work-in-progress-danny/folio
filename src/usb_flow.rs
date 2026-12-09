//! The USB transfer state machine, handled centrally in `App` (not per view).
//!
//! Normal -> Transfer only from the USB menu button, and straight away when a computer is
//! attached (a cable plugged in never starts anything by itself); Transfer -> Normal (Disconnect asks first, via Confirm; or Fail
//! on a failed disable); a failed enable shows Fail and returns to Normal on Back. The button
//! without a computer shows the no-cable Prompt: Try anyway -> Transfer, Back -> Normal.

use crate::app::App;
use crate::library_view::LibraryView;
use crate::settings::Settings;
use crate::state::State;
use crate::ui::*;
use crate::usb_view::{ConfirmView, FailKind, FailView, PromptView, StatusView, TransferView};

/// Consecutive Ticks without power before transfer mode is left (debounce).
const UNPLUG_TICKS: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    /// The no-cable prompt opened from the Library menu.
    Prompt,
    Transfer,
    /// "Disconnect without ejecting?" over the transfer: the storage is still exported.
    Confirm,
    /// A failed enable (`disable == false`) or disable.
    Fail { disable: bool },
}

pub struct UsbFlow {
    pub mode: Mode,
    /// The view the prompt was opened over, resumed on "Back".
    ret: Option<Box<dyn View>>,
    absent_ticks: u32,
}

impl UsbFlow {
    pub fn new() -> UsbFlow {
        UsbFlow { mode: Mode::Normal, ret: None, absent_ticks: 0 }
    }
}

type Slot = Option<Box<dyn View>>;

impl App<'_> {
    pub(crate) fn note(&mut self, _what: &'static str) {
        #[cfg(test)]
        self.trace.push(_what);
    }

    /// Handle a Tick centrally. Returns true if it was consumed (the view changed).
    pub(crate) fn usb_tick(&mut self, view: &mut Box<dyn View>) -> bool {
        match self.uf.mode {
            Mode::Transfer | Mode::Confirm => {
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
            Mode::Normal | Mode::Prompt | Mode::Fail { .. } => false,
        }
    }

    /// Run one of the `Action::Usb*` actions.
    pub(crate) fn usb_action(&mut self, act: Action, view: &mut Box<dyn View>, parent: &mut Slot) {
        match act {
            Action::OpenUsb => {
                // A computer is attached: share the storage. Otherwise the prompt says to plug in
                // (power without a data host, a plain charger, counts as no computer).
                if self.usb.host_connected() {
                    log!("usb: opened with a host connected, starting transfer");
                    self.start_transfer(view, parent);
                } else {
                    self.show_prompt(view);
                }
            }
            Action::UsbTransfer => self.start_transfer(view, parent),
            Action::UsbDismiss => self.dismiss(view, parent),
            Action::UsbAskDisconnect => {
                self.uf.mode = Mode::Confirm;
                *view = Box::new(ConfirmView);
                self.note("confirm");
                view.enter(&mut self.ctx);
            }
            Action::UsbKeep => {
                self.uf.mode = Mode::Transfer;
                *view = Box::new(TransferView);
                self.note("transfer");
                view.enter(&mut self.ctx);
            }
            Action::UsbDisconnect | Action::UsbRetry => self.leave_transfer(view),
            _ => {}
        }
    }

    fn show_prompt(&mut self, view: &mut Box<dyn View>) {
        let old = std::mem::replace(view, Box::new(PromptView));
        if self.uf.mode == Mode::Normal {
            self.uf.ret = Some(old);
        }
        self.uf.mode = Mode::Prompt;
        self.note("prompt-nocable");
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
                *view = Box::new(FailView { title: "Could not start USB transfer", msg, kind: FailKind::UsbBack });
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
                *view = Box::new(FailView { title: "Could not finish USB transfer", msg, kind: FailKind::UsbRetry });
                self.uf.mode = Mode::Fail { disable: true };
                self.note("disable-failed");
                view.enter(&mut self.ctx);
            }
        }
    }

    /// Re-open state and settings from disk, re-scan, show the Library.
    pub(crate) fn reopen(&mut self, view: &mut Box<dyn View>) {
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

    // Button centres (1072x1448): "Try anyway" / "Back" of the no-cable prompt, Disconnect, and
    // the failure "Back". The Library menu's USB button comes from the menu layout.
    const TRANSFER: &str = "tap:536,1077";
    const CHARGE: &str = "tap:536,1243";
    const DISCONNECT: &str = "tap:536,1243";
    const BACK: &str = "tap:536,1243";
    // On the "Disconnect without ejecting?" screen: Back and Disconnect anyway.
    const KEEP: &str = "tap:536,1077";
    const ANYWAY: &str = "tap:536,1243";

    #[test]
    fn button_constants_are_the_centres_of_the_drawn_buttons() {
        use crate::usb_view::tap_stack as at;
        assert_eq!(TRANSFER, at(0, 2));
        assert_eq!(CHARGE, at(1, 2));
        assert_eq!(DISCONNECT, at(0, 1));
        assert_eq!(BACK, at(0, 1));
        assert_eq!(KEEP, at(0, 2));
        assert_eq!(ANYWAY, at(1, 2));
    }

    fn usb_btn() -> String {
        crate::menu::tap_button(true, crate::menu::LibButton::Usb)
    }

    fn run(script: &str, fail: bool) -> (i32, Vec<&'static str>, Vec<&'static str>) {
        let mut hw = crate::hw::fake::FakeHw::new();
        run_hw(script, fail, &mut hw)
    }

    fn run_hw(script: &str, fail: bool, hw: &mut crate::hw::fake::FakeHw) -> (i32, Vec<&'static str>, Vec<&'static str>) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("folio-usb-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("root")).unwrap();
        std::fs::create_dir_all(dir.join("state")).unwrap();
        let shared: FakeShared = Default::default();
        shared.borrow_mut().fail = fail;
        let mut display = NullDisplay::new((1072, 1448));
        let mut input = ScriptInput::parse(script, Some(shared.clone())).unwrap();
        let fonts = gfx::Fonts::new(gfx::discover(&dir.join("nofonts")), gfx::BUILTIN_NAME).unwrap();
        let mut app = App::new(
            &mut display,
            &mut input,
            fonts,
            dir.join("root"),
            dir.join("state"),
            Box::new(FakeUsb { shared: shared.clone() }),
            Box::new(crate::wifi::FakeWifi::new(false)),
            hw,
        );
        let code = app.run(None);
        let trace = std::mem::take(&mut app.trace);
        let calls = shared.borrow().calls.clone();
        let _ = std::fs::remove_dir_all(&dir);
        (code, trace, calls)
    }

    #[test]
    fn usb_button_with_a_host_connected_starts_the_transfer() {
        let (code, trace, calls) = run(&format!("usbplug;{};usbeject;quit", usb_btn()), false);
        assert_eq!(code, 0);
        assert_eq!(trace, ["preparing", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn plugging_a_computer_in_does_nothing_by_itself() {
        let (code, trace, calls) = run("usbplug;tick;tick;tick;usbunplug;tick;usbplug;tick;quit", false);
        assert_eq!(code, 0);
        assert!(trace.is_empty(), "{trace:?}");
        assert!(calls.is_empty());
    }

    #[test]
    fn leaving_with_the_cable_in_does_not_reconnect() {
        let (_, trace, calls) = run(&format!("usbplug;{};usbeject;tick;tick;tick;quit", usb_btn()), false);
        assert_eq!(trace, ["preparing", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn usb_button_with_only_a_charger_shows_the_no_cable_prompt() {
        let (_, trace, calls) = run(&format!("usbcharger;{};{CHARGE};quit", usb_btn()), false);
        assert_eq!(trace, ["prompt-nocable", "resume"]);
        assert!(calls.is_empty());
    }

    #[test]
    fn usb_button_without_a_cable_shows_the_no_cable_prompt() {
        let (_, trace, calls) = run(&format!("{};{CHARGE};quit", usb_btn()), false);
        assert_eq!(trace, ["prompt-nocable", "resume"]);
        assert!(calls.is_empty());
    }

    #[test]
    fn cable_plugged_in_while_the_prompt_is_up_does_not_connect_after_back() {
        let (_, trace, calls) = run(&format!("{};usbplug;tick;{CHARGE};tick;quit", usb_btn()), false);
        assert_eq!(trace, ["prompt-nocable", "resume"]);
        assert!(calls.is_empty());
    }

    #[test]
    fn enable_failure_shows_failure_then_library() {
        let (code, trace, calls) = run(&format!("usbplug;{};{BACK};tick;quit", usb_btn()), true);
        assert_eq!(code, 0);
        assert_eq!(trace, ["preparing", "enable-failed", "library"]);
        assert_eq!(calls, ["enable"]);
        // The cable is still in, and even re-plugged nothing retries by itself.
        let (_, trace, calls) = run(&format!("usbplug;{};{BACK};tick;usbunplug;usbplug;tick;tick;quit", usb_btn()), true);
        assert_eq!(trace, ["preparing", "enable-failed", "library"]);
        assert_eq!(calls, ["enable"]);
    }

    #[test]
    fn unplug_during_transfer_leaves_after_debounce() {
        // One missed Tick is a blip: still in transfer mode.
        let (_, trace, calls) = run(&format!("usbplug;{};usbunplug;usbplug;{DISCONNECT};{ANYWAY};quit", usb_btn()), false);
        assert_eq!(trace, ["preparing", "transfer", "confirm", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
        // Two in a row: leave without any tap.
        let (code, trace, calls) = run(&format!("usbplug;{};usbunplug;tick;power;quit", usb_btn()), false);
        assert_eq!(trace, ["preparing", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
        assert_eq!(code, 0);
    }

    #[test]
    fn disconnect_asks_first_and_back_keeps_the_transfer() {
        let (code, trace, calls) = run(&format!("usbplug;{};{DISCONNECT};tick;{KEEP};tick;usbeject;quit", usb_btn()), false);
        assert_eq!(code, 0);
        assert_eq!(trace, ["preparing", "transfer", "confirm", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
        // Power, cover and stray taps do nothing while the question is up.
        let (_, trace, calls) = run(&format!("usbplug;{};{DISCONNECT};power;powerhold;coverclose;tap:5,5;tick;{KEEP};usbeject;quit", usb_btn()), false);
        assert_eq!(trace, ["preparing", "transfer", "confirm", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn disconnect_anyway_disables_and_shows_the_library() {
        let (code, trace, calls) = run(&format!("usbplug;{};{DISCONNECT};{ANYWAY};quit", usb_btn()), false);
        assert_eq!(code, 0);
        assert_eq!(trace, ["preparing", "transfer", "confirm", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn eject_while_the_question_is_up_ends_normally() {
        let (code, trace, calls) = run(&format!("usbplug;{};{DISCONNECT};usbeject;power;quit", usb_btn()), false);
        assert_eq!(code, 0);
        assert_eq!(trace, ["preparing", "transfer", "confirm", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn unplug_while_the_question_is_up_ends_after_the_debounce() {
        // One missed Tick is a blip: still asking (the Back then proves the transfer goes on).
        let (_, trace, calls) = run(&format!("usbplug;{};{DISCONNECT};usbunplug;usbplug;{KEEP};quit", usb_btn()), false);
        assert_eq!(trace, ["preparing", "transfer", "confirm", "transfer", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
        let (_, trace, calls) = run(&format!("usbplug;{};{DISCONNECT};usbunplug;tick;{KEEP}", usb_btn()), false);
        assert_eq!(trace, ["preparing", "transfer", "confirm", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn transfer_mode_ignores_other_input() {
        let (code, trace, calls) = run(&format!("usbplug;{};power;swipeleft;tap:5,5;tick;{DISCONNECT};{ANYWAY};quit", usb_btn()), false);
        assert_eq!(code, 0);
        assert_eq!(trace, ["preparing", "transfer", "confirm", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn transfer_mode_ignores_a_power_hold() {
        let (code, trace, calls) = run(&format!("usbplug;{};powerhold;power;tick;{DISCONNECT};{ANYWAY};quit", usb_btn()), false);
        assert_eq!(code, 0);
        assert_eq!(trace, ["preparing", "transfer", "confirm", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn manual_prompt_without_cable_can_try_anyway() {
        let (_, trace, calls) = run(&format!("{};{TRANSFER};{DISCONNECT};{ANYWAY};quit", usb_btn()), false);
        assert_eq!(trace, ["prompt-nocable", "preparing", "transfer", "confirm", "finishing", "library"]);
        assert_eq!(calls, ["enable", "disable"]);
    }

    #[test]
    fn plugging_in_while_asleep_does_not_wake() {
        for plug in ["usbplug", "usbcharger"] {
            for charging in [true, false] {
                let mut hw = crate::hw::fake::FakeHw::new();
                hw.battery.charging = charging;
                let (code, trace, calls) = run_hw(&format!("power;{plug};tick;tick;tick;tick;quit"), false, &mut hw);
                assert_eq!(code, 0);
                assert!(trace.is_empty(), "{trace:?}");
                assert!(calls.is_empty());
                assert_eq!(hw.brightness, 0, "still asleep");
            }
        }
    }

    #[test]
    fn an_empty_battery_waits_for_the_end_of_the_transfer() {
        let low = crate::hw::Battery { percent: Some(2), charging: false };
        // The start-up check reads the battery once; it runs dry right after.
        let mut probe = crate::hw::fake::FakeHw::new();
        run_hw("quit", false, &mut probe);
        let after_startup = probe.battery_reads;
        for confirm in [false, true] {
            let mut hw = crate::hw::fake::FakeHw::new();
            hw.battery_drop = Some((after_startup, low));
            let ask = if confirm { format!("{DISCONNECT};") } else { String::new() };
            // Plenty of ticks in transfer mode, then the eject: the library comes up first.
            let script = format!("usbplug;{};{}{ask}usbeject;tick;tick;tap:5,5", usb_btn(), "tick;".repeat(130));
            let (code, trace, calls) = run_hw(&script, false, &mut hw);
            assert_eq!(code, crate::app::EXIT_POWER_OFF, "confirm={confirm}");
            let want: &[&str] = if confirm {
                &["preparing", "transfer", "confirm", "finishing", "library"]
            } else {
                &["preparing", "transfer", "finishing", "library"]
            };
            assert_eq!(trace, want);
            assert_eq!(calls, ["enable", "disable"]);
        }
    }
}
