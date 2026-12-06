//! Hardware services: battery, frontlight, suspend-to-RAM and the clock.
//!
//! Every method fails soft: an unreadable sysfs file is logged once and the
//! value degrades (`None`, or a no-op) instead of aborting the app.

pub mod fake;
#[cfg(target_os = "linux")]
pub mod kobo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// 0-100, or `None` when the fuel gauge cannot be read.
    pub percent: Option<u32>,
    /// True while a charger is connected (also when full).
    pub charging: bool,
}

/// How a successful `Hw::suspend` ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suspend {
    /// The device suspended and has been woken again.
    Slept,
    /// The abort check fired before the device suspended.
    Aborted,
}

pub trait Hw {
    fn battery(&mut self) -> Battery;
    /// Whether the frontlight has a warm/cold mixer.
    fn has_warmth(&self) -> bool;
    /// Frontlight brightness 0-100, applied immediately.
    fn set_brightness(&mut self, percent: u32);
    /// Frontlight warmth 0 (cold) - 100 (warm), applied immediately.
    fn set_warmth(&mut self, percent: u32);
    /// Suspend to RAM. Blocks until the device wakes; `Err` if the kernel
    /// (or a precondition such as a connected charger) refused. `abort` is polled while
    /// entering suspend (it can take seconds); when it returns true the suspend is given up
    /// and `Suspend::Aborted` returned without having slept.
    fn suspend(&mut self, abort: &mut dyn FnMut() -> bool) -> Result<Suspend, String>;
    /// Local wall-clock time as (hour, minute); `None` if unavailable.
    fn local_time(&mut self) -> Option<(u32, u32)>;
    /// One-line battery summary for the log (capacity, status, charge, current, voltage).
    fn battery_summary(&mut self) -> String;
    /// Wall-clock seconds since the Unix epoch (keeps counting across suspend).
    fn now_secs(&mut self) -> u64;
    /// Arm the RTC wake alarm to fire `secs_from_now` seconds from now, replacing any earlier one.
    fn set_wake_alarm(&mut self, secs_from_now: u64) -> Result<(), String>;
    /// Disarm the RTC wake alarm (failures are logged, never fatal).
    fn clear_wake_alarm(&mut self);
    /// Wait `ms` milliseconds (the fake implementation only records it). Unused by `power::sleep`
    /// since failures now back off by counting input ticks.
    #[allow(dead_code)]
    fn pause(&mut self, ms: u64);
}
