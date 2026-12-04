//! Tiny stderr logger with millisecond timestamps (since first use).

use std::sync::OnceLock;
use std::time::Instant;

pub fn ms() -> u128 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis()
}

macro_rules! log {
    ($($arg:tt)*) => {
        eprintln!("[{:>8}ms] {}", $crate::log::ms(), format!($($arg)*))
    };
}
