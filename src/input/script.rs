//! Host backend: events from a `--script` string such as
//! `tap:800,700;swipeleft;swiperight;swipeup;swipedown;power;tick;coverclose;coveropen;next:5` (`next:N` = N next-page taps).

use super::{Event, Input};
use std::collections::VecDeque;

pub struct ScriptInput {
    events: VecDeque<Event>,
}

impl ScriptInput {
    pub fn parse(script: &str) -> Result<ScriptInput, String> {
        let mut events = VecDeque::new();
        for tok in script.split(';').map(str::trim).filter(|t| !t.is_empty()) {
            if let Some(n) = tok.to_ascii_lowercase().strip_prefix("next:") {
                let n: usize = n.trim().parse().map_err(|_| format!("bad next count {tok:?}"))?;
                events.extend(std::iter::repeat(Event::Tap { x: 800, y: 700 }).take(n));
                continue;
            }
            let ev = match tok.to_ascii_lowercase().as_str() {
                "swipeleft" => Event::SwipeLeft,
                "swiperight" => Event::SwipeRight,
                "swipeup" => Event::SwipeUp,
                "swipedown" => Event::SwipeDown,
                "power" => Event::Power,
                "coverclose" => Event::CoverClosed,
                "coveropen" => Event::CoverOpened,
                "tick" => Event::Tick,
                "quit" => Event::Quit,
                t => {
                    let xy = t.strip_prefix("tap:").ok_or_else(|| format!("bad script token {tok:?}"))?;
                    let (x, y) = xy.split_once(',').ok_or_else(|| format!("bad tap {tok:?}"))?;
                    let num = |s: &str| s.trim().parse::<i32>().map_err(|_| format!("bad tap {tok:?}"));
                    Event::Tap { x: num(x)?, y: num(y)? }
                }
            };
            events.push_back(ev);
        }
        Ok(ScriptInput { events })
    }
}

impl Input for ScriptInput {
    fn next_event(&mut self) -> Event {
        self.events.pop_front().unwrap_or(Event::Quit)
    }
}
