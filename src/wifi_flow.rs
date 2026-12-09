//! The Wi-Fi transfer flow, handled centrally in `App` like the USB flow.
//!
//! Library -> "Connecting" -> WifiView (server running) -> "Finishing up" -> Library.
//! A failure to start, or to turn Wi-Fi off, shows a failure screen; Back returns to the
//! Library. While the mode is not `Off` the power manager is bypassed, so the device never
//! sleeps during a session, and no USB prompt can replace the screen.

use crate::app::App;
use crate::ui::*;
use crate::usb_view::{FailKind, FailView, StatusView};
use crate::wifi_server::Server;
use crate::wifi_view::{url_text, WifiView};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WifiMode {
    Off,
    On,
    Fail,
}

pub struct WifiFlow {
    pub mode: WifiMode,
    server: Option<Server>,
}

impl WifiFlow {
    pub fn new() -> WifiFlow {
        WifiFlow { mode: WifiMode::Off, server: None }
    }
}

type Slot = Option<Box<dyn View>>;

impl App<'_> {
    /// Run one of the `Action::Wifi*` actions (and `OpenWifi`).
    pub(crate) fn wifi_action(&mut self, act: Action, view: &mut Box<dyn View>, parent: &mut Slot) {
        match act {
            Action::OpenWifi => self.start_wifi(view, parent),
            Action::WifiDone => self.finish_wifi(view),
            Action::WifiDismiss => {
                self.wf.mode = WifiMode::Off;
                *parent = None;
                self.reopen(view);
            }
            _ => {}
        }
    }

    fn start_wifi(&mut self, view: &mut Box<dyn View>, parent: &mut Slot) {
        *parent = None;
        self.wf.mode = WifiMode::On;
        *view = Box::new(StatusView { title: "Connecting\u{2026}", sub: "Turning Wi-Fi on" });
        self.note("wifi-connecting");
        view.enter(&mut self.ctx);
        let failure = match self.wifi.enable() {
            Err(msg) => Some(msg),
            Ok(ip) => {
                let addrs = self.wifi.bind_addrs();
                match Server::start(self.ctx.root.clone(), self.ctx.state_dir.clone(), &addrs) {
                    Ok(server) => {
                        log!("wifi: transfer on at {ip}, listening on {}", server.addr);
                        *view = Box::new(WifiView::new(url_text(&ip, server.addr.port()), server.shared.clone()));
                        self.wf.server = Some(server);
                        self.note("wifi-on");
                        None
                    }
                    Err(e) => {
                        if let Err(e2) = self.wifi.disable() {
                            log!("wifi: disable after failed server start: {e2}");
                        }
                        Some(format!("Could not start the server: {e}"))
                    }
                }
            }
        };
        if let Some(msg) = failure {
            log!("wifi: start failed: {msg}");
            *view = Box::new(FailView { title: "Could not start Wi-Fi transfer", msg, kind: FailKind::WifiBack });
            self.wf.mode = WifiMode::Fail;
            self.note("wifi-enable-failed");
        }
        view.enter(&mut self.ctx);
    }

    fn finish_wifi(&mut self, view: &mut Box<dyn View>) {
        *view = Box::new(StatusView { title: "Finishing up\u{2026}", sub: "Turning Wi-Fi off" });
        self.note("wifi-finishing");
        view.enter(&mut self.ctx);
        if let Some(mut s) = self.wf.server.take() {
            s.stop();
        }
        match self.wifi.disable() {
            Ok(()) => {
                log!("wifi: transfer off");
                self.wf.mode = WifiMode::Off;
                self.reopen(view);
            }
            Err(msg) => {
                log!("wifi: disable failed: {msg}");
                *view = Box::new(FailView { title: "Could not turn Wi-Fi off", msg, kind: FailKind::WifiBack });
                self.wf.mode = WifiMode::Fail;
                self.note("wifi-disable-failed");
                view.enter(&mut self.ctx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::display::null::NullDisplay;
    use crate::gfx;
    use crate::hw::fake::FakeHw;
    use crate::input::script::ScriptInput;
    use crate::input::{Event, Input};
    use crate::wifi::{FakeWifi, Wifi};
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::net::SocketAddr;
    use std::rc::Rc;

    // Button centres (1072x1448): the "Done" / "Back" button of the Wi-Fi screens. The Library
    // menu's Wi-Fi button comes from the menu layout.
    fn wifi_btn() -> String {
        crate::menu::tap_button(true, crate::menu::LibButton::Wifi)
    }
    const DONE: &str = "tap:536,1243";
    const BACK: &str = "tap:536,1243";

    #[test]
    fn button_constants_are_the_centres_of_the_drawn_buttons() {
        assert_eq!(DONE, crate::usb_view::tap_stack(0, 1));
        assert_eq!(BACK, crate::usb_view::tap_stack(0, 1));
    }

    /// A `FakeWifi` that listens on a chosen address.
    struct AtWifi(FakeWifi, SocketAddr);

    impl Wifi for AtWifi {
        fn enable(&mut self) -> Result<String, String> {
            self.0.enable()
        }
        fn disable(&mut self) -> Result<(), String> {
            self.0.disable()
        }
        fn bind_addrs(&self) -> Vec<SocketAddr> {
            vec![self.1]
        }
        fn available(&self) -> bool {
            self.0.available()
        }
    }

    /// Runs `act` just before delivering the n-th event (0-based).
    struct HookInput {
        inner: ScriptInput,
        n: usize,
        at: usize,
        act: Option<Box<dyn FnOnce()>>,
    }

    impl Input for HookInput {
        fn next_event(&mut self) -> Event {
            if self.n == self.at {
                if let Some(a) = self.act.take() {
                    a();
                }
            }
            self.n += 1;
            self.inner.next_event()
        }
    }

    struct Run {
        code: i32,
        trace: Vec<&'static str>,
        calls: Vec<&'static str>,
        suspends: u32,
        dir: std::path::PathBuf,
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("folio-wifi-flow-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("root")).unwrap();
        std::fs::create_dir_all(dir.join("state")).unwrap();
        dir
    }

    fn run_with(dir: &std::path::Path, input: &mut dyn Input, wifi: Box<dyn Wifi>, calls: Rc<RefCell<Vec<&'static str>>>) -> Run {
        let mut display = NullDisplay::new((1072, 1448));
        let fonts = gfx::Fonts::new(gfx::discover(&dir.join("nofonts")), gfx::BUILTIN_NAME).unwrap();
        let mut hw = FakeHw::new();
        let mut app = App::new(
            &mut display,
            input,
            fonts,
            dir.join("root"),
            dir.join("state"),
            Box::new(crate::usb::FakeUsb { shared: Default::default() }),
            wifi,
            &mut hw,
        );
        let code = app.run(None);
        let trace = std::mem::take(&mut app.trace);
        drop(app);
        let c = calls.borrow().clone();
        Run { code, trace, calls: c, suspends: hw.suspends, dir: dir.to_path_buf() }
    }

    fn run(tag: &str, script: &str, fail: bool) -> Run {
        let dir = scratch(tag);
        let wifi = FakeWifi::new(fail);
        let calls = wifi.calls.clone();
        let mut input = ScriptInput::parse(script, None).unwrap();
        let r = run_with(&dir, &mut input, Box::new(wifi), calls);
        let _ = std::fs::remove_dir_all(&dir);
        r
    }

    #[test]
    fn open_done_returns_to_library() {
        let wifi_btn = wifi_btn();
        let r = run("done", &format!("{wifi_btn};{DONE};quit"), false);
        assert_eq!(r.code, 0);
        assert_eq!(r.trace, ["wifi-connecting", "wifi-on", "wifi-finishing", "library"]);
        assert_eq!(r.calls, ["enable", "disable"]);
    }

    #[test]
    fn quit_on_the_wifi_screen_finishes_then_exits() {
        let wifi_btn = wifi_btn();
        let r = run("quit", &format!("{wifi_btn};quit;quit"), false);
        assert_eq!(r.code, 0);
        assert_eq!(r.trace, ["wifi-connecting", "wifi-on", "wifi-finishing", "library"]);
        assert_eq!(r.calls, ["enable", "disable"]);
        // The script ending (an implicit Quit) on the Wi-Fi screen also ends cleanly.
        let r = run("quit2", &wifi_btn, false);
        assert_eq!(r.code, 0);
        assert_eq!(r.calls, ["enable", "disable"]);
    }

    #[test]
    fn enable_failure_shows_failure_then_library() {
        let wifi_btn = wifi_btn();
        let r = run("fail", &format!("{wifi_btn};{BACK};quit"), true);
        assert_eq!(r.code, 0);
        assert_eq!(r.trace, ["wifi-connecting", "wifi-enable-failed", "library"]);
        assert_eq!(r.calls, ["enable"]);
    }

    #[test]
    fn server_start_failure_turns_wifi_off_again() {
        let wifi_btn = wifi_btn();
        // Taken port: the first listener holds it.
        let holder = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dir = scratch("busy");
        let wifi = FakeWifi::new(false);
        let calls = wifi.calls.clone();
        let mut input = ScriptInput::parse(&format!("{wifi_btn};{BACK};quit"), None).unwrap();
        let r = run_with(&dir, &mut input, Box::new(AtWifi(wifi, holder.local_addr().unwrap())), calls);
        assert_eq!(r.trace, ["wifi-connecting", "wifi-enable-failed", "library"]);
        assert_eq!(r.calls, ["enable", "disable"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn power_swipes_and_usb_do_nothing_while_on() {
        let wifi_btn = wifi_btn();
        let noise = "power;swipeleft;swipeup;usbplug;tick;coverclose;coveropen;tap:5,5;usbunplug;usbplug;tick;tick";
        let r = run("noise", &format!("{wifi_btn};{noise};{DONE};quit"), false);
        assert_eq!(r.code, 0);
        assert_eq!(r.trace, ["wifi-connecting", "wifi-on", "wifi-finishing", "library"]);
        assert_eq!(r.calls, ["enable", "disable"]);
        assert_eq!(r.suspends, 0);
    }

    #[test]
    fn idle_ticks_do_not_put_the_device_to_sleep() {
        let wifi_btn = wifi_btn();
        let ticks = "tick;".repeat(400);
        let r = run("ticks", &format!("{wifi_btn};{ticks}{DONE};quit"), false);
        assert_eq!(r.suspends, 0);
        assert_eq!(r.trace, ["wifi-connecting", "wifi-on", "wifi-finishing", "library"]);
    }

    #[test]
    fn upload_during_the_session_shows_up_in_the_library() {
        let wifi_btn = wifi_btn();
        // A free port to listen on, picked up front.
        let addr = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap()
        };
        let dir = scratch("upload");
        let wifi = FakeWifi::new(false);
        let calls = wifi.calls.clone();
        let upload = move || {
            let mut s = std::net::TcpStream::connect(addr).unwrap();
            let body = b"PK\x03\x04 not really an epub";
            let req = format!("PUT /api/books/Up.epub HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            s.write_all(req.as_bytes()).unwrap();
            s.write_all(body).unwrap();
            let mut reply = String::new();
            s.read_to_string(&mut reply).unwrap();
            assert!(reply.starts_with("HTTP/1.1 201"), "{reply}");
        };
        // Events: 0 menu, 1 Wi-Fi button, 2 tick (the upload happens just before it).
        let inner = ScriptInput::parse(&format!("{wifi_btn};tick;tick;{DONE};quit"), None).unwrap();
        let mut input = HookInput { inner, n: 0, at: 2, act: Some(Box::new(upload)) };
        let r = run_with(&dir, &mut input, Box::new(AtWifi(wifi, addr)), calls);
        assert_eq!(r.trace, ["wifi-connecting", "wifi-on", "wifi-finishing", "library"]);
        assert_eq!(r.calls, ["enable", "disable"]);
        let books = crate::library::walk(&r.dir.join("root"));
        assert_eq!(books.len(), 1);
        assert!(books[0].path.ends_with("Up.epub"));
        // The server is gone after Done.
        assert!(std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(500)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
