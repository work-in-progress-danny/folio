//! Sleep / wake handling, idle timeout and the once-a-minute status refresh.
//!
//! `App` passes every event through `Pm::filter` before the view sees it.

use crate::display::Refresh;
use crate::gfx::Face;
use crate::input::{Event, Input};
use crate::ui::*;

/// Spurious wakes (neither power key nor cover-open seen) tolerated in a row.
pub const MAX_BOUNCES: u32 = 5;
/// A wake needs a power key or cover-open within this many ticks (~1 s each).
const WAKE_WINDOW_TICKS: u32 = 2;
/// ...or this much wall time, in case noise events keep the ticks away.
const WAKE_WINDOW_MAX: std::time::Duration = std::time::Duration::from_millis(3000);
/// Events are discarded for this long after waking.
const IGNORE_MS: u64 = 500;
/// Pause before the single retry after a refused suspend.
const RETRY_MS: u64 = 2000;
/// Minimum ticks (seconds) between status refreshes.
pub const STATUS_GATE_TICKS: u32 = 60;

pub enum Intercept {
    /// Handled here.
    Swallow,
    /// Go to sleep now.
    Sleep,
    /// Not ours; give it to the view.
    Forward,
}

pub struct Pm {
    idle_ticks: u32,
    status_ticks: u32,
}

impl Pm {
    pub fn new() -> Pm {
        Pm { idle_ticks: 0, status_ticks: 0 }
    }

    /// Reset the idle clock (after waking, or after a sleep attempt that failed).
    pub fn reset_idle(&mut self) {
        self.idle_ticks = 0;
    }

    pub fn filter(&mut self, ev: Event, ctx: &mut Ctx, view: &mut dyn View) -> Intercept {
        match ev {
            Event::Power | Event::CoverClosed => Intercept::Sleep,
            // Waking is handled in `sleep`; a stray open while awake means nothing.
            Event::CoverOpened => Intercept::Swallow,
            Event::Tick => {
                self.idle_ticks += 1;
                self.status_ticks += 1;
                let limit = ctx.settings.auto_sleep_min * 60;
                if limit > 0 && self.idle_ticks >= limit {
                    return Intercept::Sleep;
                }
                if self.status_ticks >= STATUS_GATE_TICKS && view.tick(ctx) {
                    self.status_ticks = 0;
                }
                Intercept::Swallow
            }
            Event::Tap { .. } | Event::SwipeLeft | Event::SwipeRight | Event::SwipeUp | Event::SwipeDown => {
                self.idle_ticks = 0;
                Intercept::Forward
            }
            Event::Quit => Intercept::Forward,
        }
    }
}

/// Word-wrap `s` into at most `max_lines` lines; the last one is truncated with an ellipsis.
fn wrap(ctx: &Ctx, face: Face, px: f32, s: &str, max_w: f32, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if ctx.fonts.text_width(face, px, &cand) > max_w && !line.is_empty() {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        } else {
            line = cand;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > max_lines {
        let rest = lines.split_off(max_lines - 1).join(" ");
        lines.push(rest);
    }
    lines.into_iter().map(|l| ctx.truncate(face, px, &l, max_w)).collect()
}

/// Full-screen sleep screen: title and author centred, "Sleeping" under them, battery at the bottom.
fn draw_sleep_screen(ctx: &mut Ctx, info: Option<(String, String)>) {
    ctx.clear();
    let (w, h) = (ctx.w(), ctx.h());
    let (title, author) = info.unwrap_or_else(|| ("Folio".to_string(), String::new()));
    let max_w = (w - 2 * MARGIN) as f32;
    let tl = wrap(ctx, Face::Bold, 56.0, &title, max_w, 3);
    let al = wrap(ctx, Face::Regular, 36.0, &author, max_w, 2);
    // Block height: title lines, gap, author lines, gap, "Sleeping".
    let (t_lh, a_lh) = (70, 50);
    let block = tl.len() as i32 * t_lh
        + if al.is_empty() { 0 } else { 20 + al.len() as i32 * a_lh }
        + 50;
    let mut base = h / 2 - block / 2 + 52;
    for l in &tl {
        ctx.text_centered(Face::Bold, 56.0, 0, w, base, l);
        base += t_lh;
    }
    if !al.is_empty() {
        base += 20 - 8;
        for l in &al {
            ctx.text_centered(Face::Regular, 36.0, 0, w, base, l);
            base += a_lh;
        }
        base -= 12;
    }
    base += 14;
    ctx.text_centered(Face::Regular, 28.0, 0, w, base, "Sleeping");

    let b = ctx.hw.battery();
    let pct = b.percent.map_or("--".to_string(), |p| format!("{p}%"));
    let st = Status { text: pct, charging: b.charging };
    let sw = ctx.status_width(&st);
    ctx.draw_status(&st, (w - sw) / 2, h - 110);
}

enum Wake {
    /// Power key or cover-open seen.
    Real,
    Spurious,
    Quit,
}

/// After a suspend returned: wait for the event that proves a person woke the device.
fn wait_wake(input: &mut dyn Input) -> Wake {
    let start = std::time::Instant::now();
    let mut ticks = 0;
    loop {
        match input.next_event() {
            Event::Power | Event::CoverOpened => return Wake::Real,
            Event::Quit => return Wake::Quit,
            Event::Tick => {
                ticks += 1;
                if ticks >= WAKE_WINDOW_TICKS {
                    return Wake::Spurious;
                }
            }
            // Touch noise and a (re)closed cover do not wake anything.
            _ => {}
        }
        if start.elapsed() >= WAKE_WINDOW_MAX {
            return Wake::Spurious;
        }
    }
}

/// Show the sleep screen, switch the light off and suspend until a real wake-up,
/// then restore the light and redraw `view`. Returns true if the input ended (Quit).
pub fn sleep(ctx: &mut Ctx, input: &mut dyn Input, view: &mut dyn View, info: Option<(String, String)>) -> bool {
    log!("sleep: going to sleep");
    view.on_sleep(ctx);
    ctx.settings.save();
    draw_sleep_screen(ctx, info);
    // Refresh::Full waits for the panel to finish.
    ctx.present_all(Refresh::Full);
    ctx.hw.set_brightness(0);

    let mut retried = false;
    let mut bounces = 0;
    loop {
        if ctx.hw.battery().charging {
            // On this hardware suspending while on external power hangs the kernel, so
            // stay on the sleep screen with the light off until the button or cover.
            // If the charger is unplugged meanwhile, fall through to a real suspend.
            match input.next_event() {
                Event::Power | Event::CoverOpened => {
                    log!("sleep: woken from charging sleep");
                    break;
                }
                Event::Quit => return true,
                _ => continue,
            }
        }
        match ctx.hw.suspend() {
            Err(e) => {
                log!("sleep: suspend failed: {e}");
                if retried {
                    log!("sleep: giving up, staying awake");
                    break;
                }
                retried = true;
                ctx.hw.pause(RETRY_MS);
            }
            Ok(()) => match wait_wake(input) {
                Wake::Real => {
                    log!("sleep: woken by power key or cover");
                    break;
                }
                Wake::Quit => return true,
                Wake::Spurious => {
                    if bounces >= MAX_BOUNCES {
                        log!("sleep: {bounces} spurious wakeups in a row, staying awake");
                        break;
                    }
                    bounces += 1;
                    log!("sleep: spurious wakeup {bounces}/{MAX_BOUNCES}, back to sleep");
                }
            },
        }
    }

    // Drop whatever queued up while asleep and the waking press itself.
    input.discard_for(IGNORE_MS);
    view.redraw(ctx);
    ctx.hw.set_brightness(ctx.settings.light);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::display::{Display, Rect};
    use crate::gfx::{Canvas, FamilySpec, Fonts, Src, BUILTIN_NAME};
    use crate::hw::fake::FakeHw;
    use crate::hw::{Battery, Hw};
    use crate::input::script::ScriptInput;
    use std::path::PathBuf;

    #[derive(Default)]
    struct RecDisplay {
        log: Vec<(Rect, Refresh)>,
    }

    impl Display for RecDisplay {
        fn size(&self) -> (u32, u32) {
            (1072, 1448)
        }
        fn present(&mut self, _c: &Canvas, rect: Rect, mode: Refresh) {
            self.log.push((rect, mode));
        }
    }

    struct Run {
        frames: Vec<(Rect, Refresh)>,
        code: i32,
    }

    impl Run {
        fn modes(&self) -> Vec<Refresh> {
            self.frames.iter().map(|f| f.1).collect()
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("folio-power-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn run(tag: &str, script: &str, hw: &mut dyn Hw, auto_sleep_min: Option<u32>) -> Run {
        let dir = scratch(tag);
        if let Some(m) = auto_sleep_min {
            std::fs::write(dir.join("settings.tsv"), format!("auto_sleep_min\t{m}\n")).unwrap();
        }
        let root = dir.join("books");
        std::fs::create_dir_all(&root).unwrap();
        let mut display = RecDisplay::default();
        let mut input = ScriptInput::parse(script, None).unwrap();
        let fonts = Fonts::new(vec![FamilySpec { name: BUILTIN_NAME.to_string(), src: Src::Builtin }], BUILTIN_NAME).unwrap();
        let usb = Box::new(crate::usb::FakeUsb { shared: Default::default() });
        let code = App::new(&mut display, &mut input, fonts, root, dir.clone(), usb, hw).run(None);
        std::fs::remove_dir_all(&dir).ok();
        Run { frames: display.log, code }
    }

    fn count(hw: &FakeHw, what: &str) -> usize {
        hw.calls.iter().filter(|c| c.as_str() == what).count()
    }

    #[test]
    fn power_sleeps_and_power_wakes() {
        let mut hw = FakeHw::new();
        let r = run("basic", "power;power", &mut hw, None);
        assert_eq!(r.code, 0);
        assert_eq!(hw.suspends, 1);
        // startup light, light off for sleep, light restored after wake.
        let lights: Vec<_> = hw.calls.iter().filter(|c| c.starts_with("brightness")).cloned().collect();
        assert_eq!(lights, ["brightness 20", "brightness 0", "brightness 20"]);
        // enter, sleep screen, redraw: all Full.
        assert_eq!(r.modes(), [Refresh::Full, Refresh::Full, Refresh::Full]);
    }

    #[test]
    fn cover_close_sleeps_and_open_wakes() {
        let mut hw = FakeHw::new();
        let r = run("cover", "coverclose;coveropen", &mut hw, None);
        assert_eq!((hw.suspends, r.frames.len()), (1, 3));
    }

    #[test]
    fn input_while_asleep_does_not_wake() {
        // A tap and a re-closed cover while suspended are not wake reasons.
        let mut hw = FakeHw::new();
        run("noise", "power;tap:10,10;coverclose;tick;tick;power", &mut hw, None);
        // The two ticks end the first wake window as spurious -> back to sleep -> power wakes.
        assert_eq!(hw.suspends, 2);
    }

    #[test]
    fn spurious_wakes_are_capped_at_five() {
        let script = format!("power;{}", "tick;tick;".repeat(6));
        let mut hw = FakeHw::new();
        let r = run("bounce", &script, &mut hw, None);
        // 1 initial suspend + 5 bounces; the 6th spurious wake stays awake.
        assert_eq!(hw.suspends, 6);
        // Awake again: enter + sleep screen + redraw, light restored.
        assert_eq!(r.frames.len(), 3);
        assert_eq!(count(&hw, "brightness 20"), 2);
    }

    #[test]
    fn spurious_wakes_then_real_wake() {
        let mut hw = FakeHw::new();
        let r = run("bounce2", "power;tick;tick;tick;tick;power", &mut hw, None);
        assert_eq!(hw.suspends, 3);
        assert_eq!(r.frames.len(), 3);
    }

    #[test]
    fn idle_timeout_by_ticks() {
        let mut hw = FakeHw::new();
        run("idle", &"tick;".repeat(299), &mut hw, Some(5));
        assert_eq!(hw.suspends, 0, "5 min limit must not trigger before 300 ticks");
        let mut hw = FakeHw::new();
        let script = format!("{}power", "tick;".repeat(300));
        let r = run("idle2", &script, &mut hw, Some(5));
        assert_eq!(hw.suspends, 1);
        assert_eq!(r.frames.len(), 3);
    }

    #[test]
    fn touch_resets_idle_and_zero_means_never() {
        let mut hw = FakeHw::new();
        let script = format!("{}tap:5,5;{}", "tick;".repeat(299), "tick;".repeat(299));
        run("idle3", &script, &mut hw, Some(5));
        assert_eq!(hw.suspends, 0);
        let mut hw = FakeHw::new();
        run("idle4", &"tick;".repeat(5000), &mut hw, Some(0));
        assert_eq!(hw.suspends, 0);
    }

    #[test]
    fn suspend_failure_retries_once_then_stays_awake() {
        let mut hw = FakeHw::new();
        hw.suspend_results.push_back(Err("busy".into()));
        hw.suspend_results.push_back(Err("busy".into()));
        let r = run("fail", "power;tick", &mut hw, None);
        assert_eq!(hw.suspends, 2);
        assert_eq!(count(&hw, "pause 2000"), 1);
        // Redrawn and light restored even though the device never slept.
        assert_eq!(r.frames.len(), 3);
        assert_eq!(hw.brightness, 20);
    }

    #[test]
    fn suspend_failure_then_success() {
        let mut hw = FakeHw::new();
        hw.suspend_results.push_back(Err("busy".into()));
        let r = run("fail2", "power;power", &mut hw, None);
        assert_eq!(hw.suspends, 2);
        assert_eq!(r.frames.len(), 3);
    }

    #[test]
    fn script_end_while_asleep_exits_without_redraw() {
        let mut hw = FakeHw::new();
        let r = run("quit", "power", &mut hw, None);
        assert_eq!((r.code, hw.suspends), (0, 1));
        assert_eq!(r.frames.len(), 2);
    }

    /// A clock that advances a minute on every read, to exercise the status refresh.
    struct Stepping {
        inner: FakeHw,
        reads: u32,
    }

    impl Hw for Stepping {
        fn battery(&mut self) -> Battery {
            self.inner.battery()
        }
        fn has_warmth(&self) -> bool {
            true
        }
        fn set_brightness(&mut self, p: u32) {
            self.inner.set_brightness(p)
        }
        fn set_warmth(&mut self, p: u32) {
            self.inner.set_warmth(p)
        }
        fn suspend(&mut self) -> Result<(), String> {
            self.inner.suspend()
        }
        fn local_time(&mut self) -> Option<(u32, u32)> {
            self.reads += 1;
            Some((9, (40 + self.reads) % 60))
        }
        fn pause(&mut self, ms: u64) {
            self.inner.pause(ms)
        }
    }

    #[test]
    fn status_refresh_is_partial_and_at_most_once_a_minute() {
        // The shown text differs on every read, so only the 60-tick gate limits refreshes.
        let mut hw = Stepping { inner: FakeHw::new(), reads: 0 };
        let r = run("status", &"tick;".repeat(130), &mut hw, None);
        let m = r.modes();
        assert_eq!(m, [Refresh::Full, Refresh::Page, Refresh::Page], "enter, then ticks 60 and 120");
        let rect = r.frames[1].0;
        assert!(rect.h < 120 && rect.w < 400, "status refresh must be a small rect: {rect:?}");
    }

    #[test]
    fn unchanged_status_draws_nothing() {
        let mut hw = FakeHw::new();
        let r = run("status0", &"tick;".repeat(130), &mut hw, None);
        assert_eq!(r.frames.len(), 1);
    }
}
