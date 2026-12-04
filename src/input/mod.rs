//! Input abstraction.

pub mod script;
#[cfg(target_os = "linux")]
pub mod kobo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Tap { x: i32, y: i32 },
    /// A press held for at least half a second without moving, decided on lift. Only the
    /// reader sees it; `App::run` turns it into a `Tap` for every other view.
    LongPress { x: i32, y: i32 },
    SwipeLeft,
    SwipeRight,
    SwipeUp,
    SwipeDown,
    Power,
    /// Sleep cover closed / hall sensor active.
    CoverClosed,
    CoverOpened,
    /// Roughly once a second while nothing else happens (device only; the
    /// host script emits it for the token `tick`). Views ignore it unless
    /// they need time-based behaviour.
    Tick,
    Quit,
}

pub trait Input {
    /// Block until the next event.
    fn next_event(&mut self) -> Event;
    /// Throw away everything that arrives (or is already queued) during the
    /// next `ms` milliseconds. Used after waking so the waking press is not
    /// acted on twice. Scripted input has nothing to discard.
    fn discard_for(&mut self, _ms: u64) {}
}
