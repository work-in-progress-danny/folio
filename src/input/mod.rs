//! Input abstraction.

pub mod script;
#[cfg(target_os = "linux")]
pub mod kobo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Tap { x: i32, y: i32 },
    SwipeLeft,
    SwipeRight,
    SwipeUp,
    SwipeDown,
    Power,
    /// Roughly once a second while nothing else happens (device only; the
    /// host script emits it for the token `tick`). Views ignore it unless
    /// they need time-based behaviour.
    Tick,
    Quit,
}

pub trait Input {
    /// Block until the next event.
    fn next_event(&mut self) -> Event;
}
