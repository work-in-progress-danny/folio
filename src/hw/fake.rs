//! Host implementation: values live in memory and every call is logged.

use super::{Battery, Hw, Suspend};
use std::collections::VecDeque;

pub struct FakeHw {
    pub battery: Battery,
    /// Number of `battery` calls so far.
    pub battery_reads: u32,
    /// Tests: once `battery_reads` has reached `.0`, `battery` becomes `.1` (a scripted drop).
    pub battery_drop: Option<(u32, Battery)>,
    /// Tests: the battery reading right after the next `suspend` returns.
    pub battery_after_suspend: Option<Battery>,
    pub warmth_supported: bool,
    pub time: Option<(u32, u32)>,
    pub brightness: u32,
    pub warmth: u32,
    /// Results for upcoming `suspend` calls; an empty queue means `Ok`.
    pub suspend_results: VecDeque<Result<(), String>>,
    /// Number of `suspend` calls so far.
    pub suspends: u32,
    /// Fake clock, seconds. Advanced by `suspend_advance_secs` on every `suspend`.
    pub now: u64,
    /// Added to `now` on each `suspend` (host runs: env `FOLIO_FAKE_SLEEP_SECS`).
    pub suspend_advance_secs: u64,
    /// Armed wake alarm as an absolute deadline in fake-clock seconds.
    pub alarm: Option<u64>,
    /// Every call, in order, for tests.
    pub calls: Vec<String>,
}

impl FakeHw {
    pub fn new() -> FakeHw {
        FakeHw {
            battery: Battery { percent: Some(87), charging: false },
            battery_reads: 0,
            battery_drop: None,
            battery_after_suspend: None,
            warmth_supported: true,
            time: Some((9, 41)),
            brightness: 0,
            warmth: 0,
            suspend_results: VecDeque::new(),
            suspends: 0,
            now: 1_000_000,
            suspend_advance_secs: 0,
            alarm: None,
            calls: Vec::new(),
        }
    }

    /// Host runs: `FOLIO_FAKE_BATTERY=NN` or `NNc` (charging) or `--` (unreadable) sets the battery.
    pub fn from_env() -> FakeHw {
        let mut hw = FakeHw::new();
        if let Ok(v) = std::env::var("FOLIO_FAKE_BATTERY") {
            let charging = v.ends_with('c');
            hw.battery = Battery { percent: v.trim_end_matches('c').parse().ok(), charging };
        }
        if let Some(n) = std::env::var("FOLIO_FAKE_SLEEP_SECS").ok().and_then(|v| v.trim().parse().ok()) {
            hw.suspend_advance_secs = n;
        }
        hw
    }

    fn note(&mut self, s: String) {
        log!("hw: {s}");
        self.calls.push(s);
    }
}

impl Hw for FakeHw {
    fn battery(&mut self) -> Battery {
        if let Some((after, b)) = self.battery_drop {
            if self.battery_reads >= after {
                self.battery = b;
                self.battery_drop = None;
            }
        }
        self.battery_reads += 1;
        self.battery
    }

    fn has_warmth(&self) -> bool {
        self.warmth_supported
    }

    fn set_brightness(&mut self, percent: u32) {
        self.brightness = percent;
        self.note(format!("brightness {percent}"));
    }

    fn set_warmth(&mut self, percent: u32) {
        self.warmth = percent;
        self.note(format!("warmth {percent}"));
    }

    fn suspend(&mut self, abort: &mut dyn FnMut() -> bool) -> Result<Suspend, String> {
        if abort() {
            self.note("suspend aborted".to_string());
            return Ok(Suspend::Aborted);
        }
        self.suspends += 1;
        self.now += self.suspend_advance_secs;
        if let Some(b) = self.battery_after_suspend.take() {
            self.battery = b;
        }
        self.note("suspend".to_string());
        self.suspend_results.pop_front().unwrap_or(Ok(())).map(|()| Suspend::Slept)
    }

    fn local_time(&mut self) -> Option<(u32, u32)> {
        self.time
    }

    fn battery_summary(&mut self) -> String {
        "capacity=87 status=Discharging charge_now=? current_now=? voltage_now=?".to_string()
    }

    fn now_secs(&mut self) -> u64 {
        self.now
    }

    fn set_wake_alarm(&mut self, secs_from_now: u64) -> Result<(), String> {
        self.alarm = Some(self.now + secs_from_now);
        self.note(format!("alarm {secs_from_now}"));
        Ok(())
    }

    fn clear_wake_alarm(&mut self) {
        self.alarm = None;
        self.note("alarm clear".to_string());
    }

    fn pause(&mut self, ms: u64) {
        self.note(format!("pause {ms}"));
    }
}
