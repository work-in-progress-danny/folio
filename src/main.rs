//! Folio: a small e-reader for the Kobo Clara BW.

#[macro_use]
mod log;
mod app;
mod ascii_cover;
mod contents_view;
mod cover_view;
mod covers;
mod display;
mod doc;
mod epub;
mod gfx;
mod hw;
mod icons;
mod input;
mod library;
mod library_view;
mod marks;
mod menu;
mod power;
mod reader_view;
mod screensaver;
mod settings;
mod settings_view;
mod state;
mod text;
mod ui;
mod usb;
mod usb_flow;
mod usb_view;
mod wifi;
mod wifi_flow;
mod wifi_server;
mod wifi_view;

use display::Display;
use hw::Hw;
use input::Input;
use std::path::PathBuf;

struct Args {
    root: PathBuf,
    state_dir: Option<PathBuf>,
    font_dir: Option<PathBuf>,
    fonts_dir: Option<PathBuf>,
    book: Option<PathBuf>,
    png: Option<PathBuf>,
    no_png: bool,
    script: Option<String>,
    dump_toc: Option<PathBuf>,
    fake_usb_fail: bool,
    fake_wifi_fail: bool,
    no_wifi: bool,
    serve: bool,
    boot: bool,
    reloaded: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        root: "/mnt/onboard".into(),
        state_dir: None,
        font_dir: None,
        fonts_dir: None,
        book: None,
        png: None,
        no_png: false,
        script: None,
        dump_toc: None,
        fake_usb_fail: false,
        fake_wifi_fail: false,
        no_wifi: false,
        serve: false,
        boot: false,
        reloaded: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut val = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--root" => a.root = val("--root")?.into(),
            "--state-dir" => a.state_dir = Some(val("--state-dir")?.into()),
            "--font-dir" => a.font_dir = Some(val("--font-dir")?.into()),
            "--fonts-dir" => a.fonts_dir = Some(val("--fonts-dir")?.into()),
            "--book" => a.book = Some(val("--book")?.into()),
            "--png" => a.png = Some(val("--png")?.into()),
            "--no-png" => a.no_png = true,
            "--fake-usb-fail" => a.fake_usb_fail = true,
            "--fake-wifi-fail" => a.fake_wifi_fail = true,
            "--no-wifi" => a.no_wifi = true,
            "--serve" => a.serve = true,
            "--boot" => a.boot = true,
            // Restarted by the launcher after a new build arrived over USB: nobody is booting, so
            // skip the finger-hold check.
            "--reloaded" => a.reloaded = true,
            "--script" => a.script = Some(val("--script")?),
            "--dump-toc" => a.dump_toc = Some(val("--dump-toc")?.into()),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(a)
}

fn fail(msg: String) -> ! {
    // Not `log!`: the one line a production build still writes, so a device that cannot
    // start says why.
    eprintln!("[{:>8}ms] fatal: {msg}", log::ms());
    std::process::exit(1)
}

/// The device display and touch input.
type Backends = (Box<dyn Display>, Box<dyn Input>);

#[cfg(target_os = "linux")]
fn device_backends() -> Result<Backends, String> {
    let d = display::kobo::KoboDisplay::open()?;
    let size = d.size();
    let i = input::kobo::KoboInput::open(size)?;
    Ok((Box::new(d), Box::new(i)))
}

#[cfg(not(target_os = "linux"))]
fn device_backends() -> Result<Backends, String> {
    Err("no device backend on this OS; use --png <dir> (or --no-png) --script <events>".into())
}

#[cfg(target_os = "linux")]
fn device_usb(exe_dir: &std::path::Path) -> Box<dyn usb::Usb> {
    Box::new(usb::DeviceUsb::new(exe_dir.to_path_buf()))
}

#[cfg(not(target_os = "linux"))]
fn device_usb(_exe_dir: &std::path::Path) -> Box<dyn usb::Usb> {
    unreachable!("device_backends already failed on this OS")
}

#[cfg(target_os = "linux")]
fn device_wifi(exe_dir: &std::path::Path) -> Box<dyn wifi::Wifi> {
    Box::new(wifi::DeviceWifi::new(exe_dir.to_path_buf()))
}

#[cfg(not(target_os = "linux"))]
fn device_wifi(_exe_dir: &std::path::Path) -> Box<dyn wifi::Wifi> {
    unreachable!("device_backends already failed on this OS")
}

#[cfg(target_os = "linux")]
fn device_hw(fast_suspend: bool) -> Box<dyn Hw> {
    let mut hw = hw::kobo::KoboHw::new();
    if fast_suspend {
        hw.set_fast_suspend();
    }
    Box::new(hw)
}

#[cfg(not(target_os = "linux"))]
fn device_hw(_fast_suspend: bool) -> Box<dyn Hw> {
    Box::new(hw::fake::FakeHw::new())
}

/// Exit status for "a finger was held at boot": the launcher starts Kobo's software, like
/// after any other exit.
const EXIT_BOOT_HELD: i32 = 42;
/// How long boot mode watches the touch screen before drawing anything.
#[cfg(target_os = "linux")]
const BOOT_HOLD_WINDOW_MS: u64 = 1500;

/// Host stand-in for the touch wait: a script whose first token is `hold` simulates a held finger.
fn script_holds(script: Option<&str>) -> bool {
    script.and_then(|s| s.split(';').next()).is_some_and(|t| t.trim().eq_ignore_ascii_case("hold"))
}

#[cfg(target_os = "linux")]
fn finger_held() -> bool {
    input::kobo::finger_down_within(BOOT_HOLD_WINDOW_MS)
}

#[cfg(not(target_os = "linux"))]
fn finger_held() -> bool {
    false
}

/// `--serve`: run the web server for `--root` / `--state-dir` until killed.
fn serve_only(args: &Args) -> ! {
    let state_dir = args.state_dir.clone().unwrap_or_else(|| ".".into());
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], 8080));
    let server = wifi_server::Server::start(args.root.clone(), state_dir, &[addr]).unwrap_or_else(|e| fail(format!("serve: {e}")));
    println!("http://{}", server.addr);
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

fn main() {
    log::ms();
    let args = parse_args().unwrap_or_else(|e| fail(e));
    if let Some(path) = &args.dump_toc {
        // Debug aid: print the table of contents and heading classification, then exit.
        epub::dump(path).unwrap_or_else(|e| fail(e));
        return;
    }
    if args.serve {
        // Dev aid: the Wi-Fi transfer web server alone, on loopback.
        serve_only(&args);
    }
    log!("folio {} starting (dev build)", env!("CARGO_PKG_VERSION"));

    let state_dir = args.state_dir.clone().unwrap_or_else(|| {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| ".".into())
    });
    if let Err(e) = std::fs::create_dir_all(&state_dir) {
        log!("state dir {}: {e}", state_dir.display());
    }

    if args.boot && !args.reloaded {
        // Before anything is drawn: hold a finger on the screen while booting to get Kobo.
        let host = args.png.is_some() || args.no_png;
        let held = if host { script_holds(args.script.as_deref()) } else { finger_held() };
        if held {
            log!("boot: finger held, exiting {EXIT_BOOT_HELD} so Kobo starts");
            std::process::exit(EXIT_BOOT_HELD);
        }
        log!("boot: no finger held");
    }

    let fake_usb: usb::FakeShared = Default::default();
    fake_usb.borrow_mut().fail = args.fake_usb_fail;
    let host_input = |script: Option<&str>| {
        input::script::ScriptInput::parse(script.unwrap_or(""), Some(fake_usb.clone())).unwrap_or_else(|e| fail(e))
    };
    let (mut display, mut input): (Box<dyn Display>, Box<dyn Input>) = match (&args.png, args.no_png) {
        (Some(dir), _) => {
            let d = display::png::PngDisplay::new(dir.clone(), (1072, 1448)).unwrap_or_else(|e| fail(e));
            (Box::new(d), Box::new(host_input(args.script.as_deref())))
        }
        (None, true) => (Box::new(display::null::NullDisplay::new((1072, 1448))), Box::new(host_input(args.script.as_deref()))),
        (None, false) => device_backends().unwrap_or_else(|e| fail(e)),
    };

    let (w, h) = display.size();
    log!("display geometry: {w}x{h}");
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| ".".into());
    let fonts_dir = args.fonts_dir.clone().unwrap_or_else(|| exe_dir.join("fonts"));
    let mut catalog = gfx::discover(&fonts_dir);
    log!("font families: {}", catalog.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", "));
    let saved = settings::Settings::load(&state_dir);
    // `--font-dir` (a single family) wins over the saved choice.
    let want = match &args.font_dir {
        Some(d) => {
            let name = format!("{} (--font-dir)", d.file_name().and_then(|n| n.to_str()).unwrap_or("custom"));
            catalog.push(gfx::FamilySpec { name: name.clone(), src: gfx::Src::Dir(d.clone()) });
            name
        }
        None if saved.font.is_empty() => gfx::BUILTIN_NAME.to_string(),
        None => saved.font.clone(),
    };
    let fonts = gfx::Fonts::new(catalog, &want).unwrap_or_else(|e| fail(format!("fonts: {e}")));
    let book = args.book.map(|p| p.canonicalize().unwrap_or(p));
    let usb: Box<dyn usb::Usb> = if args.png.is_some() || args.no_png {
        Box::new(usb::FakeUsb { shared: fake_usb })
    } else {
        device_usb(&exe_dir)
    };
    let wifi: Box<dyn wifi::Wifi> = if args.png.is_some() || args.no_png {
        let mut w = wifi::FakeWifi::new(args.fake_wifi_fail);
        w.available = !args.no_wifi;
        Box::new(w)
    } else {
        device_wifi(&exe_dir)
    };
    let mut hw: Box<dyn Hw> = if args.png.is_some() || args.no_png { Box::new(hw::fake::FakeHw::from_env()) } else { device_hw(state_dir.join("fast-suspend").exists()) };
    // Rasterise the menu icons off the main thread, so the first menu opens without the wait.
    std::thread::spawn(icons::warm_up);
    let mut app = app::App::new(display.as_mut(), input.as_mut(), fonts, args.root, state_dir, usb, wifi, hw.as_mut());
    let code = app.run(book);
    log!("exiting with {code}");
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::script_holds;

    #[test]
    fn hold_is_first_token_only() {
        assert!(script_holds(Some("hold")));
        assert!(script_holds(Some(" HOLD ;tick")));
        assert!(!script_holds(Some("tick;hold")));
        assert!(!script_holds(None));
    }
}
