//! Kobo Clara BW (spaBW, MediaTek) hardware access via sysfs.

use super::{Battery, Hw, Suspend};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// Fuel gauge (KOReader device.lua `KoboSpaBW.battery_sysfs`).
const BATTERY_DIR: &str = "/sys/class/power_supply/bd71827_bat";
/// White LED brightness 0-100 (`frontlight_settings.frontlight_white`).
const LIGHT_WHITE: &str = "/sys/class/backlight/mxc_msp430.0/brightness";
/// Warm/cold mixer (`frontlight_settings.frontlight_mixer`), native range 0..=NL_MAX.
const LIGHT_MIXER: &str = "/sys/class/backlight/lm3630a_led/color";
/// `nl_max = 10`, `nl_inverted = true`: cold is 10, warm is 0.
const NL_MAX: u32 = 10;
const STATE_EXTENDED: &str = "/sys/power/state-extended";
const STATE: &str = "/sys/power/state";
const WAKE_ALARM: &str = "/sys/class/rtc/rtc0/wakealarm";
/// `mem` writes are refused (EPERM) until the e-ink driver's pipeline has gone idle.
const SUSPEND_TRIES: u32 = 15;
const SUSPEND_RETRY_MS: u64 = 400;
/// Fixed wait between writing state-extended=1 and the first "mem" write (Plato and KOReader
/// both use 2 s), or the shortened one of the `fast-suspend` experiment.
const SUSPEND_WAIT_MS: u64 = 2000;
const SUSPEND_WAIT_FAST_MS: u64 = 300;
/// Longest stretch of suspend entry without polling the abort check.
const ABORT_SLICE_MS: u64 = 100;

pub struct KoboHw {
    warned: HashSet<&'static str>,
    warmth: bool,
    /// The fixed wait before the first "mem" write.
    suspend_wait_ms: u64,
}

impl KoboHw {
    pub fn new() -> KoboHw {
        // One-off survey of the status light, to learn what drives it (dev builds only).
        let leds = if cfg!(feature = "dev") { std::fs::read_dir("/sys/class/leds").ok() } else { None };
        for e in leds.into_iter().flatten().flatten() {
            let rd = |n: &str| std::fs::read_to_string(e.path().join(n)).map(|s| s.trim().to_string()).unwrap_or_default();
            log!("hw: led {:?} brightness={} max={} trigger={}", e.file_name(), rd("brightness"), rd("max_brightness"), rd("trigger"));
        }
        // Take charge of the status light: stop whatever boot left it doing, then let the
        // kernel show it steadily while charging or full and keep it off otherwise.
        let led = "/sys/class/leds/LED";
        for (file, value) in [("trigger", "none"), ("brightness", "0"), ("trigger", "bd71827_bat-charging-or-full")] {
            if let Err(e) = std::fs::write(format!("{led}/{file}"), value) {
                log!("hw: led: write {value:?} to {file}: {e}");
            }
        }
        let mut hw = KoboHw { warned: HashSet::new(), warmth: Path::new(LIGHT_MIXER).exists(), suspend_wait_ms: SUSPEND_WAIT_MS };
        // A stale alarm from an earlier run must not wake or power anything unexpectedly.
        hw.clear_wake_alarm();
        hw
    }

    /// The `fast-suspend` experiment: wait `SUSPEND_WAIT_FAST_MS` instead of 2 s before the first "mem" write.
    pub fn set_fast_suspend(&mut self) {
        self.suspend_wait_ms = SUSPEND_WAIT_FAST_MS;
        log!("hw: fast-suspend flag present, fixed wait {SUSPEND_WAIT_FAST_MS} ms");
    }

    /// Log a failure once per `key`.
    fn warn(&mut self, key: &'static str, msg: String) {
        if self.warned.insert(key) {
            log!("hw: {key}: {msg}");
        }
    }

    fn write(&mut self, key: &'static str, path: &str, value: &str) -> Result<(), String> {
        let r = std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|mut f| f.write_all(value.as_bytes()))
            .map_err(|e| format!("write {value:?} to {path}: {e}"));
        if let Err(e) = &r {
            self.warn(key, e.clone());
        }
        r
    }

    fn read(&mut self, key: &'static str, name: &str) -> Option<String> {
        let path = format!("{BATTERY_DIR}/{name}");
        match std::fs::read_to_string(&path) {
            Ok(s) => Some(s.trim().to_string()),
            Err(e) => {
                self.warn(key, format!("read {path}: {e}"));
                None
            }
        }
    }
}

/// Sleep `ms` in slices of at most `ABORT_SLICE_MS`; true as soon as `abort` says so.
fn sleep_abortable(ms: u64, abort: &mut dyn FnMut() -> bool) -> bool {
    let mut left = ms;
    while left > 0 {
        let slice = left.min(ABORT_SLICE_MS);
        std::thread::sleep(Duration::from_millis(slice));
        left -= slice;
        if abort() {
            return true;
        }
    }
    false
}

impl Hw for KoboHw {
    fn battery(&mut self) -> Battery {
        let percent = self.read("battery capacity", "capacity").and_then(|s| s.parse::<u32>().ok()).map(|p| p.min(100));
        // KOReader powerd.lua isChargingHW: anything but "Discharging" counts as charging
        // (an unreadable status is treated as not charging).
        let charging = self.read("battery status", "status").is_some_and(|s| s != "Discharging");
        Battery { percent, charging }
    }

    fn has_warmth(&self) -> bool {
        self.warmth
    }

    fn set_brightness(&mut self, percent: u32) {
        let _ = self.write("frontlight brightness", LIGHT_WHITE, &percent.min(100).to_string());
    }

    fn set_warmth(&mut self, percent: u32) {
        if !self.warmth {
            return;
        }
        // Percent -> native scale (0..=NL_MAX), then inverted for the mixer.
        let native = (percent.min(100) * NL_MAX + 50) / 100;
        let _ = self.write("frontlight warmth", LIGHT_MIXER, &(NL_MAX - native).to_string());
    }

    /// Sequence from Plato's suspend.sh / resume.sh and KOReader's `Kobo:suspend`, `_doSuspend`, `resume`.
    fn suspend(&mut self, abort: &mut dyn FnMut() -> bool) -> Result<Suspend, String> {
        // KOReader: on MTK any suspend while plugged in hangs the kernel; never try it.
        if self.battery().charging {
            return Err("charger connected (suspend would hang the kernel on MTK)".into());
        }
        let began = std::time::Instant::now();
        // Entering suspend takes seconds with nothing reading input: `abort` (a wake press) is
        // polled in slices of at most ABORT_SLICE_MS. Give up, undoing the flag if it was set.
        let aborted = |this: &mut Self, flagged: bool| {
            if flagged {
                let _ = this.write("state-extended", STATE_EXTENDED, "0");
            }
            log!("hw: suspend aborted by a wake press after {} ms", began.elapsed().as_millis());
            Ok(Suspend::Aborted)
        };
        if abort() {
            return aborted(self, false);
        }
        // Flag subsystems (touch panel etc.) for suspend.
        self.write("state-extended", STATE_EXTENDED, "1")?;
        // Both reference sequences sleep 2 s between the two writes ("because of reasons").
        if sleep_abortable(self.suspend_wait_ms, abort) {
            return aborted(self, true);
        }
        // SAFETY: sync() takes no arguments and has no failure mode.
        unsafe { libc::sync() };
        // The first writes after the screen was drawn usually fail with EPERM until the e-ink
        // driver is idle; retry (state-extended stays 1) and log how long it took.
        let first = std::time::Instant::now();
        let mut tries = 0;
        let (r, wall, waited_ms) = loop {
            if abort() {
                return aborted(self, true);
            }
            tries += 1;
            let waited_ms = first.elapsed().as_millis();
            let wall = std::time::SystemTime::now();
            let e = match std::fs::OpenOptions::new().write(true).open(STATE).and_then(|mut f| f.write_all(b"mem")) {
                Ok(()) => break (Ok(()), wall, waited_ms),
                Err(e) => e,
            };
            if e.raw_os_error() == Some(1) && tries < SUSPEND_TRIES {
                if sleep_abortable(SUSPEND_RETRY_MS, abort) {
                    return aborted(self, true);
                }
                continue;
            }
            let msg = format!("write \"mem\" to {STATE}: {e}");
            self.warn("state", msg.clone());
            break (Err(msg), wall, waited_ms);
        };
        log!("hw: suspend: mem write ok={} after {tries} tries, final try began {waited_ms} ms after the first", r.is_ok());
        // Diagnostics for wake-ups nobody asked for: how long the device was really down
        // (the log's own clock stops during suspend) and what the kernel says woke it.
        let slept = wall.elapsed().map(|d| d.as_secs()).unwrap_or(0);
        let rd = |p: &str| std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_else(|e| format!("<{e}>"));
        let active: Vec<String> = std::fs::read_to_string("/sys/kernel/debug/wakeup_sources")
            .unwrap_or_default()
            .lines()
            .skip(1)
            .filter_map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                // name active_count event_count wakeup_count expire_count active_since ...
                (f.len() > 5 && f[5] != "0").then(|| format!("{}({})", f[0], f[2]))
            })
            .collect();
        let irq = rd("/sys/power/pm_wakeup_irq");
        let irq_line = std::fs::read_to_string("/proc/interrupts")
            .unwrap_or_default()
            .lines()
            .find(|l| l.trim_start().starts_with(&format!("{irq}:")))
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        log!("hw: wakeup irq line: {irq_line}");
        log!(
            "hw: suspend returned ok={} after {slept}s wall; wakeup_irq={} wakeup_count={} battery={} ac_online={} active={:?}",
            r.is_ok(),
            rd("/sys/power/pm_wakeup_irq"),
            rd("/sys/power/wakeup_count"),
            rd("/sys/class/power_supply/bd71827_bat/status"),
            rd("/sys/class/power_supply/bd71827_ac/online"),
            active
        );
        // Blocks until wake. Whether or not it succeeded, unflag the subsystems
        // (KOReader does this on refusal too, mimicking nickel's 1 -> mem -> 0 loop).
        let _ = self.write("state-extended", STATE_EXTENDED, "0");
        // KOReader's resume(): "wait a bit (0.1 sec) for the kernel to catch up".
        std::thread::sleep(Duration::from_millis(100));
        r.map(|()| Suspend::Slept)
    }

    fn local_time(&mut self) -> Option<(u32, u32)> {
        // SAFETY: time() with a null pointer is always valid; localtime_r fills
        // the zero-initialised `tm` we own and does not retain the pointers.
        let tm = unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&now, &mut tm).is_null() {
                None
            } else {
                Some(tm)
            }
        };
        match tm {
            Some(tm) => Some((tm.tm_hour as u32 % 24, tm.tm_min as u32 % 60)),
            None => {
                self.warn("localtime", "localtime_r failed".into());
                None
            }
        }
    }

    fn battery_summary(&mut self) -> String {
        let rd = |n: &str| std::fs::read_to_string(format!("{BATTERY_DIR}/{n}")).map(|s| s.trim().to_string()).unwrap_or_else(|_| "?".into());
        format!(
            "capacity={} status={} charge_now={} current_now={} voltage_now={}",
            rd("capacity"),
            rd("status"),
            rd("charge_now"),
            rd("current_now"),
            rd("voltage_now")
        )
    }

    fn now_secs(&mut self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    }

    fn set_wake_alarm(&mut self, secs_from_now: u64) -> Result<(), String> {
        // The alarm file only takes a new value once the old one is cleared.
        self.write("wake alarm", WAKE_ALARM, "0")?;
        self.write("wake alarm", WAKE_ALARM, &format!("+{secs_from_now}"))
    }

    fn clear_wake_alarm(&mut self) {
        let _ = self.write("wake alarm", WAKE_ALARM, "0");
    }

    fn pause(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}
