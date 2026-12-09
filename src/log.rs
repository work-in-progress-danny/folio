//! Tiny stderr logger with millisecond timestamps (since first use).
//!
//! Logging is a development aid: only a build with the `dev` feature
//! (`cargo build --features dev`, `deploy.sh --dev`) writes anything. In the default
//! (production) build `log!` compiles to nothing and its arguments are never evaluated, so
//! work done inside them (sysfs reads, formatting) costs nothing either.

use std::sync::OnceLock;
use std::time::Instant;

pub fn ms() -> u128 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis()
}

macro_rules! log {
    ($($arg:tt)*) => {
        if cfg!(feature = "dev") {
            eprintln!("[{:>8}ms] {}", $crate::log::ms(), format!($($arg)*))
        }
    };
}
