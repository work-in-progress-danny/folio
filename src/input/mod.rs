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
    /// Power key pressed (the down edge). Wakes the device; ignored while awake.
    PowerDown,
    /// Power key released before the hold threshold: a short press, which sleeps.
    Power,
    /// Power key held for the hold threshold, reported while it is still down: power off.
    PowerHold,
    /// Sleep cover closed / hall sensor active.
    CoverClosed,
    CoverOpened,
    /// Roughly once a second while nothing else happens (device only; the
    /// host script emits it for the token `tick`). Views ignore it unless
    /// they need time-based behaviour.
    Tick,
    Quit,
}

/// How long the power key must stay down to count as a hold (power off) instead of a short press.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // only the Kobo backend uses it
pub const POWER_HOLD: std::time::Duration = std::time::Duration::from_secs(2);

/// Turns raw power-key edges into `PowerDown`, `Power` and `PowerHold`. Pure (takes the instant),
/// so it is testable without the device files.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // only the Kobo backend uses it
#[derive(Default)]
pub struct PowerKey {
    /// When the key in its current press went down; `None` = no press pending.
    down_at: Option<std::time::Instant>,
    /// `PowerHold` already reported for the current press.
    held_sent: bool,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // only the Kobo backend uses it
impl PowerKey {
    /// A raw key value: 1 = down, 0 = up; auto-repeat (2) and anything else is ignored.
    pub fn key(&mut self, value: i32, now: std::time::Instant) -> Option<Event> {
        match value {
            1 => {
                self.down_at = Some(now);
                self.held_sent = false;
                Some(Event::PowerDown)
            }
            0 => {
                let was_short = self.down_at.is_some() && !self.held_sent;
                self.clear();
                was_short.then_some(Event::Power)
            }
            _ => None,
        }
    }

    /// `PowerHold`, once per press, when the key has been down for `POWER_HOLD`.
    pub fn check_hold(&mut self, now: std::time::Instant) -> Option<Event> {
        let at = self.down_at?;
        if self.held_sent || now.saturating_duration_since(at) < POWER_HOLD {
            return None;
        }
        self.held_sent = true;
        Some(Event::PowerHold)
    }

    /// Time left until the hold is due, while a press is pending and not yet reported.
    pub fn until_hold(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        let at = self.down_at.filter(|_| !self.held_sent)?;
        Some(POWER_HOLD.saturating_sub(now.saturating_duration_since(at)))
    }

    /// Forget a pending press (events were thrown away).
    pub fn clear(&mut self) {
        self.down_at = None;
        self.held_sent = false;
    }
}

pub trait Input {
    /// Block until the next event.
    fn next_event(&mut self) -> Event;
    /// Throw away everything that arrives (or is already queued) during the
    /// next `ms` milliseconds. Used after waking so the waking press is not
    /// acted on twice. Scripted input has nothing to discard.
    fn discard_for(&mut self, _ms: u64) {}
    /// Non-blocking: has a wake press (`PowerDown`) or `CoverOpened` arrived? Polled while the
    /// device is still entering suspend, when nothing else reads input. A wake seen here is
    /// consumed (not delivered again); the release of the same press is swallowed afterwards by
    /// `Pm::woke`. Touch is left alone.
    fn wake_pending(&mut self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn short_press_is_down_then_power() {
        let (mut k, t) = (PowerKey::default(), Instant::now());
        assert_eq!(k.key(1, t), Some(Event::PowerDown));
        assert_eq!(k.check_hold(t + Duration::from_millis(1999)), None);
        assert_eq!(k.key(0, t + Duration::from_millis(1999)), Some(Event::Power));
        // The release is consumed: a second one reports nothing.
        assert_eq!(k.key(0, t + Duration::from_secs(3)), None);
    }

    #[test]
    fn long_press_is_down_then_one_hold_and_no_power() {
        let (mut k, t) = (PowerKey::default(), Instant::now());
        assert_eq!(k.key(1, t), Some(Event::PowerDown));
        assert_eq!(k.until_hold(t + Duration::from_millis(500)), Some(Duration::from_millis(1500)));
        assert_eq!(k.check_hold(t + POWER_HOLD), Some(Event::PowerHold));
        assert_eq!(k.check_hold(t + POWER_HOLD * 2), None, "hold is reported once");
        assert_eq!(k.until_hold(t + POWER_HOLD * 2), None);
        assert_eq!(k.key(0, t + POWER_HOLD * 2), None, "no Power on release after a hold");
    }

    #[test]
    fn auto_repeat_and_stray_release_are_ignored() {
        let (mut k, t) = (PowerKey::default(), Instant::now());
        assert_eq!(k.key(0, t), None);
        assert_eq!(k.key(1, t), Some(Event::PowerDown));
        assert_eq!(k.key(2, t + Duration::from_millis(500)), None);
        assert_eq!(k.key(2, t + Duration::from_millis(1000)), None);
        // Repeats do not restart the timer.
        assert_eq!(k.check_hold(t + POWER_HOLD), Some(Event::PowerHold));
    }

    #[test]
    fn a_new_press_after_a_hold_can_hold_again_and_clear_forgets() {
        let (mut k, t) = (PowerKey::default(), Instant::now());
        k.key(1, t);
        assert_eq!(k.check_hold(t + POWER_HOLD), Some(Event::PowerHold));
        k.key(0, t + POWER_HOLD);
        let t2 = t + Duration::from_secs(10);
        k.key(1, t2);
        assert_eq!(k.check_hold(t2 + POWER_HOLD), Some(Event::PowerHold));
        let t3 = t2 + Duration::from_secs(10);
        k.key(1, t3);
        k.clear();
        assert_eq!(k.check_hold(t3 + POWER_HOLD), None);
        assert_eq!(k.key(0, t3 + POWER_HOLD), None);
    }
}
