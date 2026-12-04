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

pub trait Hw {
    fn battery(&mut self) -> Battery;
    /// Whether the frontlight has a warm/cold mixer.
    fn has_warmth(&self) -> bool;
    /// Frontlight brightness 0-100, applied immediately.
    fn set_brightness(&mut self, percent: u32);
    /// Frontlight warmth 0 (cold) - 100 (warm), applied immediately.
    fn set_warmth(&mut self, percent: u32);
    /// Suspend to RAM. Blocks until the device wakes; `Err` if the kernel
    /// (or a precondition such as a connected charger) refused.
    fn suspend(&mut self) -> Result<(), String>;
    /// Local wall-clock time as (hour, minute); `None` if unavailable.
    fn local_time(&mut self) -> Option<(u32, u32)>;
    /// Wait `ms` milliseconds (the fake implementation only records it).
    fn pause(&mut self, ms: u64);
}
