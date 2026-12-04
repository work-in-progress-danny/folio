//! Host implementation: values live in memory and every call is logged.

use super::{Battery, Hw};
use std::collections::VecDeque;

pub struct FakeHw {
    pub battery: Battery,
    pub warmth_supported: bool,
    pub time: Option<(u32, u32)>,
    pub brightness: u32,
    pub warmth: u32,
    /// Results for upcoming `suspend` calls; an empty queue means `Ok`.
    pub suspend_results: VecDeque<Result<(), String>>,
    /// Number of `suspend` calls so far.
    pub suspends: u32,
    /// Every call, in order, for tests.
    pub calls: Vec<String>,
}

impl FakeHw {
    pub fn new() -> FakeHw {
        FakeHw {
            battery: Battery { percent: Some(87), charging: false },
            warmth_supported: true,
            time: Some((9, 41)),
            brightness: 0,
            warmth: 0,
            suspend_results: VecDeque::new(),
            suspends: 0,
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
        hw
    }

    fn note(&mut self, s: String) {
        log!("hw: {s}");
        self.calls.push(s);
    }
}

impl Hw for FakeHw {
    fn battery(&mut self) -> Battery {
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

    fn suspend(&mut self) -> Result<(), String> {
        self.suspends += 1;
        self.note("suspend".to_string());
        self.suspend_results.pop_front().unwrap_or(Ok(()))
    }

    fn local_time(&mut self) -> Option<(u32, u32)> {
        self.time
    }

    fn pause(&mut self, ms: u64) {
        self.note(format!("pause {ms}"));
    }
}
