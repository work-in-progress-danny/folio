//! Application shell: owns the shared context and switches between views.

use crate::display::Display;
use crate::gfx::{Canvas, Face, Fonts};
use crate::hw::Hw;
use crate::input::{Event, Input};
use crate::library_view::LibraryView;
use crate::power::{self, Intercept};
use crate::reader_view::ReaderView;
use crate::settings::Settings;
use crate::settings_view::SettingsView;
use crate::state::State;
use crate::ui::*;
use crate::usb::Usb;
use crate::usb_flow::{Mode, UsbFlow};
use crate::wifi::Wifi;
use crate::wifi_flow::{WifiFlow, WifiMode};
use std::path::PathBuf;

/// Shown when a book cannot be opened; any tap goes back to the library.
struct ErrorView {
    msg: String,
}

impl View for ErrorView {
    fn enter(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let (w, h) = (ctx.w(), ctx.h());
        ctx.text_centered(Face::Bold, 48.0, 0, w, h / 2 - 120, "Could not open book");
        // Word-wrap the message.
        let max = (w - 2 * MARGIN) as f32;
        let mut line = String::new();
        let mut y = h / 2 - 40;
        for word in self.msg.split_whitespace() {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if ctx.fonts.text_width(Face::Regular, 32.0, &cand) > max && !line.is_empty() {
                ctx.text(Face::Regular, 32.0, MARGIN as f32, y, &line);
                y += 46;
                line = word.to_string();
            } else {
                line = cand;
            }
        }
        ctx.text(Face::Regular, 32.0, MARGIN as f32, y, &line);
        ctx.text_centered(Face::Regular, 36.0, 0, w, h - 160, "Tap anywhere to go back");
        ctx.present_screen();
    }

    fn event(&mut self, ev: Event, _ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tick | Event::PowerDown | Event::Power | Event::PowerHold | Event::CoverClosed | Event::CoverOpened => Action::None,
            Event::Tap { .. } | Event::LongPress { .. } | Event::SwipeLeft | Event::SwipeRight => Action::ToLibrary,
            Event::SwipeUp | Event::SwipeDown => Action::None,
        }
    }
}

pub struct App<'a> {
    pub(crate) ctx: Ctx<'a>,
    input: &'a mut dyn Input,
    pub(crate) usb: Box<dyn Usb>,
    pub(crate) uf: UsbFlow,
    pub(crate) wifi: Box<dyn Wifi>,
    pub(crate) wf: WifiFlow,
    /// Set when a new build was found on the partition after USB transfer: leave with
    /// EXIT_RELOAD so the launcher starts the new one.
    pub(crate) reload: bool,
    #[cfg(test)]
    pub trace: Vec<&'static str>,
}

#[cfg(test)]
mod tests;

/// Seconds / counted ticks of running, or user input events handled, before a run is
/// called healthy.
const HEALTHY_SECS: u64 = 20;
const HEALTHY_TICKS: u32 = 20;
const HEALTHY_INPUTS: u32 = 3;

/// Decides when this run has proved the build works, and then clears the crash counter
/// `<state-dir>/boot-count` (read by device/boot/boot-gate.sh) exactly once.
/// Exit status that asks the launcher (device/folio.sh) to start Folio again from the files on
/// the partition.
pub const EXIT_RELOAD: i32 = 43;
/// Exit status that asks the launcher to power the device off (slept past `power_off_min`).
pub const EXIT_POWER_OFF: i32 = 44;

/// True if a file of the running install (next to the executable, in tmpfs on the device)
/// differs from the copy in `state_dir`, i.e. a new build was copied over USB.
pub fn new_build_present(state_dir: &std::path::Path) -> bool {
    let Some(run_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) else {
        return false;
    };
    if run_dir == state_dir {
        return false;
    }
    ["folio", "folio.sh", "usb-enable.sh", "usb-disable.sh", "wifi-enable.sh", "wifi-disable.sh"].iter().any(|n| {
        match (std::fs::read(run_dir.join(n)), std::fs::read(state_dir.join(n))) {
            (Ok(a), Ok(b)) => a != b,
            _ => false,
        }
    })
}

struct Health {
    start: std::time::Instant,
    ticks: u32,
    inputs: u32,
    done: bool,
}

impl Health {
    fn new() -> Health {
        Health { start: std::time::Instant::now(), ticks: 0, inputs: 0, done: false }
    }

    fn observe(&mut self, ev: Event, state_dir: &std::path::Path) {
        if self.done {
            return;
        }
        match ev {
            Event::Tick => self.ticks += 1,
            Event::Tap { .. } | Event::LongPress { .. } | Event::SwipeLeft | Event::SwipeRight | Event::SwipeUp | Event::SwipeDown => self.inputs += 1,
            _ => {}
        }
        if self.ticks >= HEALTHY_TICKS || self.start.elapsed().as_secs() >= HEALTHY_SECS || self.inputs >= HEALTHY_INPUTS {
            // Temp file + rename so the gate never reads a half-written number. A failed write
            // (the partition is unmounted during USB transfer) is retried on the next event.
            let tmp = state_dir.join("boot-count.tmp");
            if std::fs::write(&tmp, "0\n").and_then(|_| std::fs::rename(&tmp, state_dir.join("boot-count"))).is_ok() {
                self.done = true;
                log!("healthy: boot-count cleared");
            }
        }
    }
}

impl<'a> App<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        display: &'a mut dyn Display,
        input: &'a mut dyn Input,
        fonts: Fonts,
        root: PathBuf,
        state_dir: PathBuf,
        usb: Box<dyn Usb>,
        wifi: Box<dyn Wifi>,
        hw: &'a mut dyn Hw,
    ) -> App<'a> {
        let (w, h) = display.size();
        let state = State::load(&state_dir);
        let settings = Settings::load(&state_dir);
        let covers = crate::covers::Covers::load(&state_dir);
        let marks = crate::marks::Marks::load(&state_dir);
        let ctx = Ctx { display, canvas: Canvas::new(w, h, WHITE), fonts, state, covers, marks, settings, root, state_dir, hw, wifi_available: wifi.available(), flash_next: true };
        ctx.hw.set_brightness(ctx.settings.effective_light());
        if ctx.hw.has_warmth() {
            ctx.hw.set_warmth(ctx.settings.warmth);
        }
        App {
            ctx,
            input,
            usb,
            uf: UsbFlow::new(),
            wifi,
            wf: WifiFlow::new(),
            reload: false,
            #[cfg(test)]
            trace: Vec::new(),
        }
    }

    fn open_book(&mut self, path: &std::path::Path) -> Box<dyn View> {
        match ReaderView::open(path, &mut self.ctx) {
            Ok(v) => Box::new(v),
            Err(e) => {
                log!("open {}: {e}", path.display());
                Box::new(ErrorView { msg: format!("{}: {e}", path.display()) })
            }
        }
    }

    /// Run until exit; returns the process exit code. `book` skips the library.
    pub fn run(&mut self, book: Option<PathBuf>) -> i32 {
        let mut view: Box<dyn View> = match book {
            Some(p) => self.open_book(&p),
            None => Box::new(LibraryView::new(&mut self.ctx)),
        };
        view.enter(&mut self.ctx);
        if power::battery_empty(&mut self.ctx) {
            let info = view.sleep_info();
            power::power_off_now(&mut self.ctx, view.as_mut(), power::OffScreen::BatteryEmpty, info);
            return EXIT_POWER_OFF;
        }
        // The view that opened the settings, resumed when they close.
        let mut parent: Option<Box<dyn View>> = None;
        let mut pm = power::Pm::new();
        let mut health = Health::new();
        // Ticks since the battery was last read.
        let mut battery_ticks = 0u32;
        loop {
            if self.reload {
                view.on_sleep(&mut self.ctx);
                return EXIT_RELOAD;
            }
            // The storage is exported during USB and Wi-Fi transfers: no battery check then, and
            // one due as soon as they end.
            if self.uf.mode != Mode::Normal || self.wf.mode != WifiMode::Off {
                battery_ticks = power::BATTERY_CHECK_TICKS;
            }
            let mut ev = self.input.next_event();
            // Only the reader tells a long press from a tap; everything else (and the power
            // manager and USB flow, which look at the event first) sees a Tap.
            if let Event::LongPress { x, y } = ev {
                if !view.wants_long_press() {
                    ev = Event::Tap { x, y };
                }
            }
            health.observe(ev, &self.ctx.state_dir);
            if ev != Event::Tick {
                log!("event {ev:?}");
            }
            if ev == Event::Tick && self.wf.mode == WifiMode::Off && self.usb_tick(&mut view) {
                pm.reset_idle();
                continue;
            }
            if ev == Event::Tick && self.uf.mode == Mode::Normal && self.wf.mode == WifiMode::Off {
                battery_ticks += 1;
                if battery_ticks >= power::BATTERY_CHECK_TICKS {
                    battery_ticks = 0;
                    if power::battery_empty(&mut self.ctx) {
                        let info = view.sleep_info().or_else(|| parent.as_mut().and_then(|p| p.sleep_info()));
                        power::power_off_now(&mut self.ctx, view.as_mut(), power::OffScreen::BatteryEmpty, info);
                        return EXIT_POWER_OFF;
                    }
                }
            }
            if self.uf.mode != Mode::Normal || self.wf.mode != WifiMode::Off {
                // USB prompt / transfer screens: never sleep here (the storage may be
                // unmounted), and the power button and cover do nothing. The same on the
                // Wi-Fi screens: the radio and the server stay up for the whole session.
                pm.reset_idle();
                if matches!(ev, Event::PowerDown | Event::Power | Event::PowerHold | Event::CoverClosed | Event::CoverOpened) {
                    continue;
                }
            } else {
                match pm.filter(ev, &mut self.ctx, view.as_mut()) {
                    Intercept::Swallow => continue,
                    Intercept::PowerOff => {
                        let info = view.sleep_info().or_else(|| parent.as_mut().and_then(|p| p.sleep_info()));
                        power::power_off_now(&mut self.ctx, view.as_mut(), power::OffScreen::Powered, info);
                        return EXIT_POWER_OFF;
                    }
                    Intercept::Sleep => {
                        let info = view.sleep_info().or_else(|| parent.as_mut().and_then(|p| p.sleep_info()));
                        let end = power::sleep(&mut self.ctx, &mut *self.input, view.as_mut(), info);
                        match end {
                            power::SleepEnd::Quit => return 0,
                            power::SleepEnd::PowerOff => return EXIT_POWER_OFF,
                            power::SleepEnd::Woke => pm.woke(),
                        }
                        pm.reset_idle();
                        continue;
                    }
                    Intercept::Forward => {}
                }
            }
            let next: Box<dyn View> = match view.event(ev, &mut self.ctx) {
                Action::None => continue,
                Action::Exit => return 0,
                Action::OpenBook(p) => self.open_book(&p),
                Action::ToLibrary => Box::new(LibraryView::new(&mut self.ctx)),
                Action::OpenSettings => {
                    let sv: Box<dyn View> = Box::new(SettingsView::new());
                    parent = Some(std::mem::replace(&mut view, sv));
                    view.enter(&mut self.ctx);
                    continue;
                }
                Action::CloseSettings => {
                    if let Some(p) = parent.take() {
                        view = p;
                        view.resume(&mut self.ctx);
                    }
                    continue;
                }
                a @ (Action::OpenUsb | Action::UsbTransfer | Action::UsbDismiss | Action::UsbDisconnect | Action::UsbAskDisconnect | Action::UsbKeep | Action::UsbRetry) => {
                    self.usb_action(a, &mut view, &mut parent);
                    continue;
                }
                a @ (Action::OpenWifi | Action::WifiDone | Action::WifiDismiss) => {
                    self.wifi_action(a, &mut view, &mut parent);
                    continue;
                }
                Action::OpenContents(cv) => {
                    let cv: Box<dyn View> = Box::new(cv);
                    parent = Some(std::mem::replace(&mut view, cv));
                    view.enter(&mut self.ctx);
                    continue;
                }
                Action::OpenCover(cv) => {
                    let cv: Box<dyn View> = Box::new(cv);
                    parent = Some(std::mem::replace(&mut view, cv));
                    view.enter(&mut self.ctx);
                    continue;
                }
                Action::CloseCover => {
                    if let Some(p) = parent.take() {
                        view = p;
                        view.resume(&mut self.ctx);
                    }
                    continue;
                }
                Action::CloseContents(target) => {
                    if let Some(p) = parent.take() {
                        view = p;
                        match target {
                            Some(i) => view.goto(&mut self.ctx, i),
                            None => view.resume(&mut self.ctx),
                        }
                    }
                    continue;
                }
            };
            parent = None;
            view = next;
            view.enter(&mut self.ctx);
        }
    }
}
