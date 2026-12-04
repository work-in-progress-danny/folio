//! Host backend: events from a `--script` string such as
//! `tap:800,700;hold:500,600;swipeleft;swiperight;swipeup;swipedown;power;tick;coverclose;coveropen;next:5` (`next:N` = N next-page taps,
//! `hold:X,Y` = a long press).
//! Fake sleep length: the script and `FakeHw` share nothing, so set env `FOLIO_FAKE_SLEEP_SECS`
//! (seconds added to the fake clock on every suspend) instead of a script token.
//! `usbplug`, `usbunplug` and `usbeject` change the fake USB state (see `crate::usb`) and then
//! yield a `Tick`, so the app polls it.

use super::{Event, Input};
use crate::usb::FakeShared;
use std::collections::VecDeque;

#[derive(Clone)]
enum Item {
    Ev(Event),
    Plug(bool),
    Eject,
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
                "power" => Item::Ev(Event::Power),
                "coverclose" => Item::Ev(Event::CoverClosed),
                "coveropen" => Item::Ev(Event::CoverOpened),
                "tick" => Item::Ev(Event::Tick),
                "quit" => Item::Ev(Event::Quit),
                "usbplug" => Item::Plug(true),
                "usbunplug" => Item::Plug(false),
                "usbeject" => Item::Eject,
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
                    if !on {
                        u.ejected = false;
                    }
                }
                Event::Tick
            }
            Some(Item::Eject) => {
                if let Some(u) = &self.usb {
                    u.borrow_mut().ejected = true;
                }
                Event::Tick
            }
        }
    }
}
