//! Host backend: events from a `--script` string such as
//! `tap:800,700;hold:500,600;swipeleft;swiperight;swipeup;swipedown;power;powerhold;tick;coverclose;coveropen;next:5` (`next:N` = N next-page taps,
//! `hold:X,Y` = a long press). `power` is a short press (PowerDown then Power) and `powerhold` a
//! two-second hold (PowerDown then PowerHold).
//! Fake sleep length: the script and `FakeHw` share nothing, so set env `FOLIO_FAKE_SLEEP_SECS`
//! (seconds added to the fake clock on every suspend) instead of a script token.
//! `wakeearly` makes the next `Input::wake_pending` call return true once (a power press during
//! suspend entry); put it right after the `power` that sleeps. The release of that press (a
//! `Power` event) is queued right behind it, as on the device.
//! `usbplug` (a computer), `usbcharger` (power only), `usbunplug` and `usbeject` change the fake USB state (see `crate::usb`) and then
//! yield a `Tick`, so the app polls it.

use super::{Event, Input};
use crate::usb::FakeShared;
use std::collections::VecDeque;

#[derive(Clone)]
enum Item {
    Ev(Event),
    Plug(bool),
    /// A plain charger: power, no computer.
    Charger,
    Eject,
    /// Arms `wake_pending`; consumed from the queue by `wake_pending` itself.
    WakeEarly,
}

pub struct ScriptInput {
    events: VecDeque<Item>,
    usb: Option<FakeShared>,
}

impl ScriptInput {
    pub fn parse(script: &str, usb: Option<FakeShared>) -> Result<ScriptInput, String> {
        let mut events = VecDeque::new();
        for tok in script.split(';').map(str::trim).filter(|t| !t.is_empty()) {
            if let Some(n) = tok.to_ascii_lowercase().strip_prefix("next:") {
                let n: usize = n.trim().parse().map_err(|_| format!("bad next count {tok:?}"))?;
                events.extend(std::iter::repeat(Item::Ev(Event::Tap { x: 800, y: 700 })).take(n));
                continue;
            }
            let ev = match tok.to_ascii_lowercase().as_str() {
                "swipeleft" => Item::Ev(Event::SwipeLeft),
                "swiperight" => Item::Ev(Event::SwipeRight),
                "swipeup" => Item::Ev(Event::SwipeUp),
                "swipedown" => Item::Ev(Event::SwipeDown),
                "power" => {
                    events.push_back(Item::Ev(Event::PowerDown));
                    Item::Ev(Event::Power)
                }
                "powerhold" => {
                    events.push_back(Item::Ev(Event::PowerDown));
                    Item::Ev(Event::PowerHold)
                }
                "coverclose" => Item::Ev(Event::CoverClosed),
                "coveropen" => Item::Ev(Event::CoverOpened),
                "tick" => Item::Ev(Event::Tick),
                "quit" => Item::Ev(Event::Quit),
                "usbplug" => Item::Plug(true),
                "usbunplug" => Item::Plug(false),
                "usbcharger" => Item::Charger,
                "usbeject" => Item::Eject,
                "wakeearly" => {
                    events.push_back(Item::WakeEarly);
                    Item::Ev(Event::Power)
                }
                t => {
                    let (long, xy) = match (t.strip_prefix("tap:"), t.strip_prefix("hold:")) {
                        (Some(xy), _) => (false, xy),
                        (_, Some(xy)) => (true, xy),
                        _ => return Err(format!("bad script token {tok:?}")),
                    };
                    let (x, y) = xy.split_once(',').ok_or_else(|| format!("bad tap {tok:?}"))?;
                    let num = |s: &str| s.trim().parse::<i32>().map_err(|_| format!("bad tap {tok:?}"));
                    let (x, y) = (num(x)?, num(y)?);
                    Item::Ev(if long { Event::LongPress { x, y } } else { Event::Tap { x, y } })
                }
            };
            events.push_back(ev);
        }
        Ok(ScriptInput { events, usb })
    }
}

impl Input for ScriptInput {
    fn next_event(&mut self) -> Event {
        match self.events.pop_front() {
            None => Event::Quit,
            Some(Item::Ev(e)) => e,
            Some(Item::Plug(on)) => {
                if let Some(u) = &self.usb {
                    let mut u = u.borrow_mut();
                    u.plugged = on;
                    u.charger = false;
                    if !on {
                        u.ejected = false;
                    }
                }
                Event::Tick
            }
            Some(Item::Charger) => {
                if let Some(u) = &self.usb {
                    let mut u = u.borrow_mut();
                    u.plugged = false;
                    u.charger = true;
                }
                Event::Tick
            }
            Some(Item::Eject) => {
                if let Some(u) = &self.usb {
                    u.borrow_mut().ejected = true;
                }
                Event::Tick
            }
            // Not armed by a `wake_pending` call: nothing to do, move on.
            Some(Item::WakeEarly) => self.next_event(),
        }
    }

    fn wake_pending(&mut self) -> bool {
        if matches!(self.events.front(), Some(Item::WakeEarly)) {
            self.events.pop_front();
            return true;
        }
        false
    }
}
