//! Sleep / wake handling, idle timeout and the once-a-minute status refresh.
//!
//! `App` passes every event through `Pm::filter` before the view sees it.

use crate::ascii_cover;
use crate::display::Refresh;
use crate::gfx::Face;
use crate::icons::Glyph;
use crate::hw::Suspend;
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
/// After a refused suspend or too many spurious wakes: stay asleep this many ticks (~1 s each).
const BACKOFF_TICKS: u32 = 30;
/// The RTC alarm is never armed for less than this many seconds.
const MIN_ALARM_SECS: u64 = 5;
/// Minimum ticks (seconds) between status refreshes.
pub const STATUS_GATE_TICKS: u32 = 60;
/// At or below this charge, not charging, Folio saves and powers off cleanly.
pub const BATTERY_EMPTY_PCT: u32 = 3;
/// Awake, the battery is read about once this many ticks (seconds).
pub const BATTERY_CHECK_TICKS: u32 = 60;

pub enum Intercept {
    /// Handled here.
    Swallow,
    /// Go to sleep now.
    Sleep,
    /// Power off now (the power key was held).
    PowerOff,
    /// Not ours; give it to the view.
    Forward,
}

pub struct Pm {
    idle_ticks: u32,
    status_ticks: u32,
    /// Set after waking: `Power` and `PowerHold` belong to the press that woke the device (or
    /// to nothing, after a cover wake) until the next `PowerDown`.
    ignore_power: bool,
}

impl Pm {
    pub fn new() -> Pm {
        Pm { idle_ticks: 0, status_ticks: 0, ignore_power: false }
    }

    /// Call after `sleep` returned `Woke`: ignore the release or hold of the waking press.
    pub fn woke(&mut self) {
        self.ignore_power = true;
    }

    /// Reset the idle clock (after waking, or after a sleep attempt that failed).
    pub fn reset_idle(&mut self) {
        self.idle_ticks = 0;
    }

    pub fn filter(&mut self, ev: Event, ctx: &mut Ctx, view: &mut dyn View) -> Intercept {
        match ev {
            Event::CoverClosed => Intercept::Sleep,
            Event::PowerDown => {
                self.ignore_power = false;
                self.idle_ticks = 0;
                Intercept::Swallow
            }
            Event::Power if self.ignore_power => Intercept::Swallow,
            Event::PowerHold if self.ignore_power => Intercept::Swallow,
            Event::Power => Intercept::Sleep,
            Event::PowerHold => Intercept::PowerOff,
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
            Event::Tap { .. } | Event::LongPress { .. } | Event::SwipeLeft | Event::SwipeRight | Event::SwipeUp | Event::SwipeDown => {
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

/// Grid cell size and glyph size of the ASCII-art cover.
const CELL_W: i32 = 15;
const CELL_H: i32 = 26;
const CELL_PX: f32 = 24.0;

/// Height of the picker's control bar: the plate stays above it when there is no status patch.
pub const PICKER_BAR_H: i32 = 150;

/// The word in the status box and in the plain fallback screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Badge {
    Sleeping,
    PoweredOff,
    BatteryEmpty,
}

impl Badge {
    fn word(self) -> &'static str {
        match self {
            Badge::Sleeping => "Sleeping",
            Badge::PoweredOff => "Powered off",
            Badge::BatteryEmpty => "Battery empty",
        }
    }

    /// Line under the word in the plain fallback screen (none when merely sleeping).
    fn hint(self) -> Option<&'static str> {
        match self {
            Badge::Sleeping => None,
            Badge::PoweredOff => Some("Hold the power button to start"),
            Badge::BatteryEmpty => Some("Charge the Kobo, then hold the power button to start"),
        }
    }
}

/// Status box: text size, grey, distance from the top and right edges, gap between the word and the
/// battery, and padding (top, bottom, left, right).
const BOX_PX: f32 = 22.0;
const BOX_GREY: u8 = 28;
const BOX_EDGE: i32 = 24;
const BOX_GAP: i32 = 12;
const BOX_PAD: (i32, i32, i32, i32) = (5, 7, 13, 14);
/// Charging marker (koppa) and its gap, as `Ctx::draw_status` draws it.
const BOLT: &str = "\u{3df}";
const BOLT_GAP: i32 = 6;

/// What follows the word in the box.
enum BoxTail {
    /// Battery percentage, with the bolt when charging.
    Percent { text: String, charging: bool },
    /// The empty-battery glyph.
    Glyph,
}

/// Geometry of the status box: (x, y, w, h, baseline).
fn status_box_rect(ctx: &Ctx, word: &str, tail: &BoxTail) -> (i32, i32, i32, i32, i32) {
    let fonts = &ctx.fonts;
    let tw = |s: &str| fonts.text_width(Face::Regular, BOX_PX, s).ceil() as i32;
    let tail_w = match tail {
        BoxTail::Percent { text, charging } => tw(text) + if *charging { tw(BOLT) + BOLT_GAP } else { 0 },
        BoxTail::Glyph => Glyph::BatteryEmpty.size(),
    };
    let asc = fonts.ascent(Face::Regular, BOX_PX);
    let line_h = (asc + BOX_PX * 0.25).round() as i32;
    let (pt, pb, pl, pr) = BOX_PAD;
    let (w, h) = (pl + tw(word) + BOX_GAP + tail_w + pr, pt + line_h + pb);
    (ctx.w() - BOX_EDGE - w, BOX_EDGE, w, h, BOX_EDGE + pt + asc.round() as i32)
}

/// Status box in the top-right corner: a dark rounded box with the word in white and then the
/// battery, as the percentage (bolt first when charging, "--" when unknown) or the empty-battery
/// glyph. Returns the box's bottom edge.
fn draw_status_box(ctx: &mut Ctx, badge: Badge) -> i32 {
    let tail = if badge == Badge::BatteryEmpty {
        BoxTail::Glyph
    } else {
        let b = ctx.hw.battery();
        BoxTail::Percent { text: b.percent.map_or("--".to_string(), |p| format!("{p}%")), charging: b.charging }
    };
    let word = badge.word();
    let (x, y, w, h, base) = status_box_rect(ctx, word, &tail);
    ctx.canvas.round_rect_fill(x, y, w, h, RADIUS, BOX_GREY);
    let mut cx = (x + BOX_PAD.2) as f32;
    cx += ctx.canvas.draw_text(&ctx.fonts, Face::Regular, BOX_PX, cx, base, word, WHITE) + BOX_GAP as f32;
    match tail {
        BoxTail::Percent { text, charging } => {
            if charging {
                cx += ctx.canvas.draw_text(&ctx.fonts, Face::Regular, BOX_PX, cx, base, BOLT, WHITE) + BOLT_GAP as f32;
            }
            ctx.canvas.draw_text(&ctx.fonts, Face::Regular, BOX_PX, cx, base, &text, WHITE);
        }
        BoxTail::Glyph => {
            let g = Glyph::BatteryEmpty;
            // Vertically centred on the line.
            let gy = base - (ctx.fonts.ascent(Face::Regular, BOX_PX) as i32) + ((BOX_PX * 1.25) as i32 - g.height()) / 2;
            crate::icons::draw(&mut ctx.canvas, g, cx as i32, gy, WHITE);
        }
    }
    y + h
}

/// The generated ASCII-art cover over the whole screen with a title plate over it, as the sleep
/// screen and the cover picker both show it. With `patch` the "Sleeping" status box sits in the
/// top-right corner; without it the plate is kept above the picker's bar. The grid is centred and
/// clipped by the canvas; the plate is snapped to whole cells.
pub fn draw_cover_art(ctx: &mut Ctx, info: &SleepInfo, patch: bool) {
    draw_cover(ctx, info, patch.then_some(Badge::Sleeping));
}

/// `draw_cover_art` with the status box's word chosen (None: no box, plate above the picker's bar).
fn draw_cover(ctx: &mut Ctx, info: &SleepInfo, badge: Option<Badge>) {
    ctx.clear();
    let (w, h) = (ctx.w(), ctx.h());
    let cols = (w + CELL_W - 1) / CELL_W;
    let rows = (h + CELL_H - 1) / CELL_H;
    let (gx, gy) = ((w - cols * CELL_W) / 2, (h - rows * CELL_H) / 2);
    let art = ascii_cover::generate(info.seed, info.style, info.variation, cols as usize, rows as usize, CELL_H as f32 / CELL_W as f32);
    debug_assert_eq!(art.cells.len(), art.cols * art.rows);
    let asc = ctx.fonts.ascent(Face::Regular, CELL_PX);
    let off = ((CELL_H as f32 + asc - CELL_PX * 0.25) / 2.0) as i32;
    for (i, &c) in art.cells.iter().enumerate() {
        if c == b' ' {
            continue;
        }
        let (col, row) = ((i % art.cols) as i32, (i / art.cols) as i32);
        let ch = c as char;
        let x = gx as f32 + (col * CELL_W) as f32 + (CELL_W as f32 - ctx.fonts.advance(Face::Regular, CELL_PX, ch)) / 2.0;
        let mut buf = [0u8; 4];
        ctx.text(Face::Regular, CELL_PX, x, gy + row * CELL_H + off, ch.encode_utf8(&mut buf));
    }

    let bottom = if badge.is_some() { h } else { h - PICKER_BAR_H };
    // With the status box, the plate also keeps clear of it.
    let min_y = if badge.is_some() { CELL_H.max(BOX_EDGE + 40 + CELL_H / 2) } else { CELL_H };

    // Title plate, whole cells.
    let mut ncols = (w * 4 / 5) / CELL_W;
    if (cols - ncols) % 2 != 0 {
        ncols -= 1;
    }
    let (pw, px) = (ncols * CELL_W, gx + (cols - ncols) / 2 * CELL_W);
    let inner = (pw - 2 * 28) as f32;
    let tl = wrap(ctx, Face::Bold, 46.0, &info.title, inner, 3);
    let al = wrap(ctx, Face::Regular, 30.0, &info.author, inner, 2);
    let (t_lh, a_lh, vpad) = (56, 38, 26);
    let nat = 2 * vpad + tl.len() as i32 * t_lh + if al.is_empty() { 0 } else { 14 + al.len() as i32 * a_lh };
    let nrows = (nat + CELL_H - 1) / CELL_H;
    let ph = nrows * CELL_H;
    let mid = match art.plate {
        ascii_cover::Plate::Top => h / 5,
        ascii_cover::Plate::Middle => h / 2,
        ascii_cover::Plate::Bottom => h * 4 / 5,
    };
    // Row of the plate's top: at least one cell below the screen top (and the status box), one above the bottom.
    let rmin = (min_y - gy + CELL_H - 1).div_euclid(CELL_H);
    let rmax = (bottom - CELL_H - ph - gy).div_euclid(CELL_H);
    let r = ((mid - ph / 2 - gy + CELL_H / 2).div_euclid(CELL_H)).min(rmax).max(rmin);
    let py = gy + r * CELL_H;
    ctx.canvas.fill_rect(px, py, pw, ph, WHITE);
    ctx.canvas.round_rect_outline(px, py, pw, ph, 2, RADIUS, BLACK);
    let mut top = py + vpad + (ph - nat) / 2;
    for l in &tl {
        let base = top + ctx.fonts.ascent(Face::Bold, 46.0) as i32;
        ctx.text_centered(Face::Bold, 46.0, px, pw, base, l);
        top += t_lh;
    }
    if !al.is_empty() {
        top += 14;
        for l in &al {
            let base = top + ctx.fonts.ascent(Face::Regular, 30.0) as i32;
            ctx.text_centered(Face::Regular, 30.0, px, pw, base, l);
            top += a_lh;
        }
    }
    if let Some(b) = badge {
        draw_status_box(ctx, b);
    }
}

fn draw_sleep_battery(ctx: &mut Ctx) {
    let (w, h) = (ctx.w(), ctx.h());
    let b = ctx.hw.battery();
    let pct = b.percent.map_or("--".to_string(), |p| format!("{p}%"));
    let st = Status { text: pct, charging: b.charging };
    let sw = ctx.status_width(&st);
    ctx.draw_status(&st, (w - sw) / 2, h - 110);
}

/// Full-screen sleep screen: with a book open, the generated cover (`draw_cover`); with no book
/// open, one of the built-in pixel-art posters (`screensaver`), picked by the clock. Either way the
/// status box (`badge`'s word and the battery) sits in the top-right corner. If the poster cannot be
/// drawn, the plain text screen below, with the same word.
fn draw_poster_screen(ctx: &mut Ctx, info: Option<&SleepInfo>, badge: Badge) {
    if let Some(i) = info {
        return draw_cover(ctx, i, Some(badge));
    }
    let index = (ctx.hw.now_secs() % crate::screensaver::count() as u64) as usize;
    if crate::screensaver::draw(&mut ctx.canvas, index) {
        draw_status_box(ctx, badge);
        return;
    }
    draw_plain_screen(ctx, info, badge);
}

/// Plain text screen for when the poster cannot be drawn. Sleeping: title and author centred, the
/// word under them, battery at the bottom. Off screens: the word and how to start again.
fn draw_plain_screen(ctx: &mut Ctx, info: Option<&SleepInfo>, badge: Badge) {
    ctx.clear();
    let (w, h) = (ctx.w(), ctx.h());
    if let Some(hint) = badge.hint() {
        ctx.text_centered(Face::Bold, 56.0, 0, w, h / 2 - 20, badge.word());
        ctx.text_centered(Face::Regular, 32.0, 0, w, h / 2 + 40, hint);
        return;
    }
    let (title, author) = info.map_or(("Folio".to_string(), String::new()), |i| (i.title.clone(), i.author.clone()));
    let max_w = (w - 2 * MARGIN) as f32;
    let tl = wrap(ctx, Face::Bold, 56.0, &title, max_w, 3);
    let al = wrap(ctx, Face::Regular, 36.0, &author, max_w, 2);
    // Block height: title lines, gap, author lines, gap, the word.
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
    ctx.text_centered(Face::Regular, 28.0, 0, w, base, badge.word());
    draw_sleep_battery(ctx);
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
            Event::PowerDown | Event::CoverOpened => return Wake::Real,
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

/// Why `sleep` returned.
#[derive(Debug, PartialEq, Eq)]
pub enum SleepEnd {
    /// A person woke the device (power key or cover-open); view redrawn, light restored.
    Woke,
    /// The input ended.
    Quit,
    /// Asleep past `power_off_min`; the power-off screen is up and the app should exit.
    PowerOff,
}

/// Which message the power-off screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffScreen {
    /// Power key held, or asleep past `power_off_min`.
    Powered,
    /// The battery ran down.
    BatteryEmpty,
}

/// The sleep screen for the current state with the status box reading "Powered off" or "Battery
/// empty", shown just before the launcher powers the device off.
fn draw_power_off_screen(ctx: &mut Ctx, kind: OffScreen, info: Option<&SleepInfo>) {
    let badge = match kind {
        OffScreen::Powered => Badge::PoweredOff,
        OffScreen::BatteryEmpty => Badge::BatteryEmpty,
    };
    draw_poster_screen(ctx, info, badge);
}

/// Show the power-off screen; the caller then exits with `EXIT_POWER_OFF`.
fn show_power_off(ctx: &mut Ctx, kind: OffScreen, info: Option<&SleepInfo>) {
    // An armed alarm could switch the device straight back on.
    ctx.hw.clear_wake_alarm();
    draw_power_off_screen(ctx, kind, info);
    ctx.present_all(Refresh::Full);
}

fn power_off(ctx: &mut Ctx, info: Option<&SleepInfo>) -> SleepEnd {
    log!("sleep: power-off deadline reached");
    show_power_off(ctx, OffScreen::Powered, info);
    SleepEnd::PowerOff
}

/// Power off by hand or on an empty battery: persist state as a sleep entry does, then show
/// the power-off screen. The caller exits with `EXIT_POWER_OFF`.
/// `info`: the open book to show the cover of (the view's own, or its parent's).
pub fn power_off_now(ctx: &mut Ctx, view: &mut dyn View, kind: OffScreen, info: Option<SleepInfo>) {
    if kind == OffScreen::Powered {
        log!("power: long press, powering off");
    }
    view.on_sleep(ctx);
    ctx.settings.save();
    show_power_off(ctx, kind, info.as_ref());
}

/// True if the battery is at or below `BATTERY_EMPTY_PCT` and not charging (an unreadable
/// level never counts). Logs when it is. Never call while the storage is exported.
pub fn battery_empty(ctx: &mut Ctx) -> bool {
    let b = ctx.hw.battery();
    match b.percent {
        Some(p) if p <= BATTERY_EMPTY_PCT && !b.charging => {
            log!("power: battery at {p}%, powering off");
            true
        }
        _ => false,
    }
}

/// Stay on the sleep screen for `BACKOFF_TICKS` ticks. `Some` = a real wake or Quit ended it early.
fn backoff(input: &mut dyn Input) -> Option<Wake> {
    let mut ticks = 0;
    loop {
        match input.next_event() {
            Event::PowerDown | Event::CoverOpened => return Some(Wake::Real),
            Event::Quit => return Some(Wake::Quit),
            Event::Tick => {
                ticks += 1;
                if ticks >= BACKOFF_TICKS {
                    return None;
                }
            }
            _ => {}
        }
    }
}

/// Switch the light off, show the sleep screen and suspend until a real wake-up,
/// then redraw `view` (full refresh) and restore the light. Only a real wake, Quit or the power-off
/// deadline ends it: failures back off on the sleep screen and try again. A computer that
/// appears on USB while asleep (`host` turning true) wakes like a power press; a plain charger
/// does not, nor does a computer that was already attached when the sleep began.
pub fn sleep(
    ctx: &mut Ctx,
    input: &mut dyn Input,
    view: &mut dyn View,
    info: Option<SleepInfo>,
) -> SleepEnd {
    log!("sleep: going to sleep");
    view.on_sleep(ctx);
    ctx.settings.save();
    // Light off first, so the sleep screen is never seen lit.
    ctx.hw.set_brightness(0);
    draw_poster_screen(ctx, info.as_ref(), Badge::Sleeping);
    // Refresh::Full waits for the panel to finish.
    ctx.present_all(Refresh::Full);

    log!("sleep: battery {}", ctx.hw.battery_summary());
    let t0 = ctx.hw.now_secs();
    let deadline = (ctx.settings.power_off_min > 0).then(|| t0 + ctx.settings.power_off_min as u64 * 60);
    let mut bounces = 0;
    loop {
        if ctx.hw.battery().charging {
            // On this hardware suspending while on external power hangs the kernel, so
            // stay on the sleep screen with the light off until the button or cover.
            // If the charger is unplugged meanwhile, fall through to a real suspend.
            // Never powers off or arms the alarm here.
            match input.next_event() {
                Event::PowerDown | Event::CoverOpened => {
                    log!("sleep: woken from charging sleep");
                    break;
                }
                Event::Quit => return SleepEnd::Quit,
                _ => continue,
            }
        }
        if let Some(d) = deadline {
            let now = ctx.hw.now_secs();
            if now >= d {
                return power_off(ctx, info.as_ref());
            }
            if let Err(e) = ctx.hw.set_wake_alarm((d - now).max(MIN_ALARM_SECS)) {
                log!("sleep: could not arm wake alarm: {e}");
            }
        }
        // Bound first so the closure's borrow of `input` ends before `wait_wake` uses it.
        let suspended = ctx.hw.suspend(&mut || input.wake_pending());
        let reason = match suspended {
            Err(e) => {
                log!("sleep: suspend failed: {e}");
                "suspend failed"
            }
            Ok(Suspend::Aborted) => {
                log!("sleep: woken by power key or cover (before suspend)");
                break;
            }
            Ok(Suspend::Slept) if battery_empty(ctx) => {
                // State was saved on the way in; whatever woke the device, do not run on.
                show_power_off(ctx, OffScreen::BatteryEmpty, info.as_ref());
                return SleepEnd::PowerOff;
            }
            Ok(Suspend::Slept) => match wait_wake(input) {
                Wake::Real => {
                    log!("sleep: woken by power key or cover");
                    break;
                }
                Wake::Quit => return SleepEnd::Quit,
                Wake::Spurious => {
                    if let Some(d) = deadline {
                        if ctx.hw.now_secs() + MIN_ALARM_SECS >= d {
                            return power_off(ctx, info.as_ref());
                        }
                    }
                    if bounces < MAX_BOUNCES {
                        bounces += 1;
                        log!("sleep: spurious wakeup {bounces}/{MAX_BOUNCES}, back to sleep");
                        continue;
                    }
                    "too many spurious wakeups"
                }
            },
        };
        log!("sleep: backing off {BACKOFF_TICKS} s on the sleep screen ({reason})");
        match backoff(input) {
            Some(Wake::Quit) => return SleepEnd::Quit,
            Some(_) => {
                log!("sleep: woken during back-off");
                break;
            }
            None => bounces = 0,
        }
    }

    ctx.hw.clear_wake_alarm();
    let after = ctx.hw.now_secs().saturating_sub(t0);
    log!("wake: battery {} after {after}s", ctx.hw.battery_summary());
    // Drop whatever queued up while asleep and the waking press itself.
    input.discard_for(IGNORE_MS);
    // A full refresh clears the sleep poster; a partial one would leave a ghost of it.
    ctx.flash_next = true;
    view.redraw(ctx);
    ctx.hw.set_brightness(ctx.settings.effective_light());
    SleepEnd::Woke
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
        let extra = auto_sleep_min.map(|m| format!("auto_sleep_min\t{m}\n")).unwrap_or_default();
        run_cfg(tag, script, hw, &extra)
    }

    fn run_cfg(tag: &str, script: &str, hw: &mut dyn Hw, settings: &str) -> Run {
        let dir = scratch(tag);
        if !settings.is_empty() {
            std::fs::write(dir.join("settings.tsv"), settings).unwrap();
        }
        let root = dir.join("books");
        std::fs::create_dir_all(&root).unwrap();
        let mut display = RecDisplay::default();
        let mut input = ScriptInput::parse(script, None).unwrap();
        let fonts = Fonts::new(vec![FamilySpec { name: BUILTIN_NAME.to_string(), src: Src::Builtin }], BUILTIN_NAME).unwrap();
        let usb = Box::new(crate::usb::FakeUsb { shared: Default::default() });
        let wifi = Box::new(crate::wifi::FakeWifi::new(false));
        let code = App::new(&mut display, &mut input, fonts, root, dir.clone(), usb, wifi, hw).run(None);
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
        // enter (first screen), sleep screen, redraw after waking: all Full.
        assert_eq!(r.modes(), [Refresh::Full, Refresh::Full, Refresh::Full]);
    }

    #[test]
    fn early_wake_press_aborts_the_suspend_and_does_not_resleep() {
        let mut hw = FakeHw::new();
        // power sleeps; wakeearly = a press during suspend entry (suspend aborted, awake) plus its
        // release Power, which is swallowed, ticks stay awake; then power sleeps and power wakes.
        let r = run("early", "power;wakeearly;tick;tick;tick;power;power", &mut hw, None);
        assert_eq!(r.code, 0);
        assert_eq!(count(&hw, "suspend aborted"), 1);
        assert_eq!(hw.suspends, 1, "only the later, normal sleep suspends");
        assert_eq!(count(&hw, "brightness 0"), 2);
        assert_eq!(count(&hw, "brightness 20"), 3, "startup, early wake, normal wake");
        assert_eq!(hw.brightness, 20);
        // enter, sleep screen, redraw, sleep screen, redraw.
        assert_eq!(r.modes(), [Refresh::Full; 5]);
    }

    #[test]
    fn early_wake_then_ticks_stays_awake() {
        let mut hw = FakeHw::new();
        let r = run("early2", "power;wakeearly;tick;tick;tick", &mut hw, None);
        assert_eq!((r.code, hw.suspends, hw.brightness), (0, 0, 20));
        assert_eq!(r.frames.len(), 3);
    }

    #[test]
    fn wake_with_a_hold_does_not_power_off_and_power_sleeps_again() {
        let mut hw = FakeHw::new();
        // powerhold = PowerDown (wakes), PowerHold (the waking press, ignored); power sleeps again.
        let r = run("wakehold", "power;powerhold;power", &mut hw, None);
        assert_eq!(r.code, 0);
        assert_eq!(hw.suspends, 2);
        assert_eq!(count(&hw, "brightness 20"), 2, "startup and the one wake");
    }

    #[test]
    fn wake_with_a_press_stays_awake_then_a_hold_powers_off() {
        let mut hw = FakeHw::new();
        // The Power of the waking press is ignored; the later hold powers off.
        let r = run("waketap", "power;power;powerhold", &mut hw, None);
        assert_eq!(r.code, 44);
        assert_eq!(hw.suspends, 1);
        assert!(hw.alarm.is_none());
        assert_eq!(r.modes().last(), Some(&Refresh::Full));
    }

    #[test]
    fn wake_with_the_cover_then_a_press_sleeps() {
        let mut hw = FakeHw::new();
        // No press is pending after a cover wake: the next press starts with PowerDown.
        let r = run("wakecover", "coverclose;coveropen;power;power", &mut hw, None);
        assert_eq!(r.code, 0);
        assert_eq!(hw.suspends, 2);
    }

    #[test]
    fn power_down_alone_does_nothing_awake() {
        let mut hw = FakeHw::new();
        run("downonly", "tick;quit", &mut hw, None);
        assert_eq!(hw.suspends, 0);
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
    fn spurious_wakes_are_capped_at_five_then_back_off() {
        // 1 initial suspend + 5 bounces; the 6th spurious wake backs off 30 ticks on the
        // sleep screen, then tries again and a power press wakes.
        let script = format!("power;{}{}power", "tick;tick;".repeat(6), "tick;".repeat(30));
        let mut hw = FakeHw::new();
        let r = run("bounce", &script, &mut hw, None);
        assert_eq!(hw.suspends, 7);
        // Never woke in between: light stayed 0, restored once at the end.
        assert_eq!(count(&hw, "brightness 20"), 2);
        assert_eq!(count(&hw, "brightness 0"), 1);
        assert_eq!(r.frames.len(), 3);
    }

    #[test]
    fn power_during_backoff_wakes() {
        let script = format!("power;{}tick;tick;tick;power", "tick;tick;".repeat(6));
        let mut hw = FakeHw::new();
        let r = run("bounce3", &script, &mut hw, None);
        assert_eq!(hw.suspends, 6);
        assert_eq!(r.frames.len(), 3);
        assert_eq!(hw.brightness, 20);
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
    fn suspend_failure_backs_off_then_retries_and_stays_asleep() {
        let mut hw = FakeHw::new();
        hw.suspend_results.push_back(Err("busy".into()));
        hw.suspend_results.push_back(Err("busy".into()));
        // Two refusals, each followed by a 30-tick back-off; the third try succeeds, power wakes.
        let script = format!("power;{}{}power", "tick;".repeat(30), "tick;".repeat(30));
        let r = run("fail", &script, &mut hw, None);
        assert_eq!(hw.suspends, 3);
        assert_eq!(count(&hw, "pause 2000"), 0);
        assert_eq!(count(&hw, "brightness 0"), 1);
        assert_eq!(r.frames.len(), 3);
        assert_eq!(hw.brightness, 20);
    }

    #[test]
    fn suspend_failure_never_restores_light_until_real_wake() {
        // Script ends during the back-off: Quit, still on the sleep screen, light off.
        let mut hw = FakeHw::new();
        hw.suspend_results.push_back(Err("busy".into()));
        let r = run("fail3", "power;tick;tick", &mut hw, None);
        assert_eq!((r.code, hw.suspends, hw.brightness), (0, 1, 0));
        assert_eq!(r.frames.len(), 2);
    }

    #[test]
    fn suspend_failure_then_success() {
        let mut hw = FakeHw::new();
        hw.suspend_results.push_back(Err("busy".into()));
        let script = format!("power;{}power", "tick;".repeat(30));
        let r = run("fail2", &script, &mut hw, None);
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
        fn suspend(&mut self, abort: &mut dyn FnMut() -> bool) -> Result<Suspend, String> {
            self.inner.suspend(abort)
        }
        fn local_time(&mut self) -> Option<(u32, u32)> {
            self.reads += 1;
            Some((9, (40 + self.reads) % 60))
        }
        fn battery_summary(&mut self) -> String {
            self.inner.battery_summary()
        }
        fn now_secs(&mut self) -> u64 {
            self.inner.now_secs()
        }
        fn set_wake_alarm(&mut self, secs: u64) -> Result<(), String> {
            self.inner.set_wake_alarm(secs)
        }
        fn clear_wake_alarm(&mut self) {
            self.inner.clear_wake_alarm()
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

    // Power-off after a long sleep.

    #[test]
    fn deadline_reached_powers_off_with_exit_44() {
        let mut hw = FakeHw::new();
        hw.suspend_advance_secs = 3 * 3600 + 10;
        let t0 = hw.now;
        // Suspend returns, wait window passes with no real wake: the deadline has passed.
        let r = run("poweroff", "power;tick;tick", &mut hw, None);
        assert_eq!(r.code, crate::app::EXIT_POWER_OFF);
        assert_eq!(r.code, 44);
        assert_eq!(hw.suspends, 1);
        // Armed for the full 3 h before suspending; cleared before powering off.
        assert_eq!(count(&hw, "alarm 10800"), 1);
        assert!(hw.alarm.is_none());
        let _ = t0;
        // enter, sleep screen, power-off screen: all Full; light never restored.
        assert_eq!(r.modes(), [Refresh::Full, Refresh::Full, Refresh::Full]);
        assert_eq!(hw.brightness, 0);
    }

    #[test]
    fn alarm_arms_remaining_seconds_after_spurious_wake() {
        let mut hw = FakeHw::new();
        hw.suspend_advance_secs = 3600;
        // Three 1 h spurious wakes, then power wakes during the third wait window.
        let r = run("remaining", "power;tick;tick;tick;tick;power", &mut hw, None);
        assert_eq!(r.code, 0);
        assert_eq!(hw.suspends, 3);
        let alarms: Vec<_> = hw.calls.iter().filter(|c| c.starts_with("alarm ") && *c != "alarm clear").cloned().collect();
        assert_eq!(alarms, ["alarm 10800", "alarm 7200", "alarm 3600"]);
        assert!(hw.alarm.is_none(), "a real wake clears the alarm");
        assert_eq!(hw.brightness, 20);
    }

    #[test]
    fn near_deadline_alarm_is_at_least_five_seconds() {
        let mut hw = FakeHw::new();
        hw.suspend_advance_secs = 3 * 3600 - 2;
        // First suspend leaves 2 s: that is within 5 s of the deadline, so power off.
        let r = run("min5", "power;tick;tick", &mut hw, None);
        assert_eq!(r.code, 44);
    }

    #[test]
    fn power_off_min_zero_never_arms_or_powers_off() {
        let mut hw = FakeHw::new();
        hw.suspend_advance_secs = 1_000_000;
        let r = run_cfg("never", "power;tick;tick;power", &mut hw, "power_off_min\t0\n");
        assert_eq!(r.code, 0);
        assert_eq!(hw.suspends, 2);
        assert!(hw.calls.iter().all(|c| !c.starts_with("alarm ") || c == "alarm clear"));
    }

    #[test]
    fn real_wake_clears_alarm() {
        let mut hw = FakeHw::new();
        let r = run("clear", "power;power", &mut hw, None);
        assert_eq!(r.code, 0);
        assert_eq!(count(&hw, "alarm 10800"), 1);
        assert_eq!(hw.calls.last().map(String::as_str), Some("brightness 20"));
        assert!(hw.alarm.is_none());
        assert_eq!(count(&hw, "alarm clear"), 1);
    }

    #[test]
    fn custom_power_off_min_sets_alarm() {
        let mut hw = FakeHw::new();
        run_cfg("custom", "power;power", &mut hw, "power_off_min\t1\n");
        assert_eq!(count(&hw, "alarm 60"), 1);
    }

    #[test]
    fn charging_sleep_never_powers_off_or_arms() {
        let mut hw = FakeHw::new();
        hw.battery.charging = true;
        hw.suspend_advance_secs = 1_000_000;
        let r = run("charging", "power;tick;tick;tick;power", &mut hw, None);
        assert_eq!(r.code, 0);
        assert_eq!(hw.suspends, 0);
        assert!(hw.calls.iter().all(|c| !c.starts_with("alarm ") || c == "alarm clear"));
    }

    #[test]
    fn suspend_error_backoff_still_checks_deadline() {
        // A refused suspend whose back-off outlasts the deadline powers off at the next try.
        let mut hw = FakeHw::new();
        hw.suspend_results.push_back(Err("busy".into()));
        let r = run_cfg("fail-deadline", &format!("power;{}", "tick;".repeat(30)), &mut hw, "power_off_min\t1\n");
        // The fake clock does not move without suspend, so the deadline is still ahead: second try.
        assert_eq!(hw.suspends, 2);
        assert_eq!(r.code, 0);
    }

    // Empty battery.

    fn bat(percent: u32) -> Battery {
        Battery { percent: Some(percent), charging: false }
    }

    #[test]
    fn real_wake_with_an_empty_battery_powers_off_instead_of_redrawing() {
        let mut hw = FakeHw::new();
        hw.battery_after_suspend = Some(bat(2));
        let r = run("bat-wake", "power;power;tick", &mut hw, None);
        assert_eq!(r.code, crate::app::EXIT_POWER_OFF);
        assert_eq!(hw.suspends, 1);
        // enter, sleep screen, battery screen; the view is not redrawn, the light stays off.
        assert_eq!(r.modes(), [Refresh::Full; 3]);
        assert_eq!(hw.brightness, 0);
        assert!(hw.alarm.is_none());
    }

    #[test]
    fn spurious_wake_with_an_empty_battery_powers_off_too() {
        let mut hw = FakeHw::new();
        hw.battery_after_suspend = Some(bat(3));
        // No power key afterwards: the wake would be spurious (and the sleep would go on).
        let r = run("bat-spurious", "power;tick;tick;tick;tick", &mut hw, None);
        assert_eq!(r.code, 44);
        assert_eq!(hw.suspends, 1);
    }

    #[test]
    fn wake_with_a_battery_above_the_limit_carries_on() {
        let mut hw = FakeHw::new();
        hw.battery_after_suspend = Some(bat(4));
        let r = run("bat-ok", "power;power;tick", &mut hw, None);
        assert_eq!(r.code, 0);
        assert_eq!(hw.brightness, 20);
        assert_eq!(r.frames.len(), 3);
    }
    fn with_ctx(hw: &mut FakeHw, f: impl FnOnce(&mut Ctx)) {
        let dir = std::env::temp_dir().join(format!("folio-power-box-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut display = RecDisplay::default();
        let fonts = Fonts::new(vec![FamilySpec { name: BUILTIN_NAME.to_string(), src: Src::Builtin }], BUILTIN_NAME).unwrap();
        let mut ctx = Ctx {
            display: &mut display,
            canvas: Canvas::new(1072, 1448, WHITE),
            fonts,
            state: crate::state::State::load(&dir),
            covers: crate::covers::Covers::load(&dir),
            marks: crate::marks::Marks::load(&dir),
            settings: crate::settings::Settings::load(&dir),
            root: dir.clone(),
            state_dir: dir.clone(),
            hw,
            wifi_available: false,
            flash_next: true,
        };
        f(&mut ctx);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn write_png(c: &Canvas, name: &str) {
        if let Ok(d) = std::env::var("FOLIO_POWER_PNG_DIR") {
            let f = std::fs::File::create(PathBuf::from(d).join(name)).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), c.w, c.h);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&c.data).unwrap();
        }
    }

    fn book() -> SleepInfo {
        SleepInfo { title: "A Conflict of Visions".into(), author: "Thomas Sowell".into(), seed: 7, style: None, variation: 0 }
    }

    #[test]
    fn status_box_sits_top_right_with_the_three_words() {
        let mut hw = FakeHw::new();
        with_ctx(&mut hw, |ctx| {
            let pct = || BoxTail::Percent { text: "87%".into(), charging: false };
            let mut widths = Vec::new();
            for badge in [Badge::Sleeping, Badge::PoweredOff, Badge::BatteryEmpty] {
                let tail = if badge == Badge::BatteryEmpty { BoxTail::Glyph } else { pct() };
                let (x, y, w, h, base) = status_box_rect(ctx, badge.word(), &tail);
                assert_eq!((x + w, y), (1072 - 24, 24), "{badge:?} top-right, 24 px from the edges");
                assert!((5 + 22 + 7..=5 + 30 + 7).contains(&h),"height from the text metrics: {h}");
                assert!(base > y + 5 && base < y + h, "baseline inside the box");
                widths.push(w);
                for info in [None, Some(book())] {
                    ctx.canvas.fill_rect(0, 0, 1072, 1448, BLACK);
                    draw_poster_screen(ctx, info.as_ref(), badge);
                    let px = |x: i32, y: i32| ctx.canvas.data[(y * 1072 + x) as usize];
                    // Padding at the top edge is the box grey; the text puts white inside the box.
                    assert_eq!(px(x + w / 2, y + 1), BOX_GREY, "{badge:?} box fill");
                    let white = (y..y + h).flat_map(|yy| (x..x + w).map(move |xx| (xx, yy))).filter(|&(xx, yy)| px(xx, yy) > 200).count();
                    assert!(white > 40, "{badge:?} has white text in the box");
                    let name = format!("{}-{}.png", if info.is_some() { "book" } else { "poster" }, badge.word().replace(' ', "-"));
                    write_png(&ctx.canvas, &name);
                }
            }
            // "Powered off" and "Battery empty" are longer than "Sleeping".
            assert!(widths[1] > widths[0] - 40 && widths[2] > widths[0]);
        });
    }

    #[test]
    fn status_box_shows_unknown_and_charging_batteries() {
        for (b, bolt) in [(Battery { percent: None, charging: false }, false), (Battery { percent: Some(64), charging: true }, true)] {
            let mut hw = FakeHw::new();
            hw.battery = b;
            with_ctx(&mut hw, |ctx| {
                let plain = BoxTail::Percent { text: "64%".into(), charging: false };
                let (_, _, w0, _, _) = status_box_rect(ctx, "Sleeping", &plain);
                let tail = BoxTail::Percent { text: "64%".into(), charging: bolt };
                let (_, _, w1, _, _) = status_box_rect(ctx, "Sleeping", &tail);
                assert_eq!(w1 > w0, bolt);
                draw_poster_screen(ctx, None, Badge::Sleeping);
                write_png(&ctx.canvas, if bolt { "poster-charging.png" } else { "poster-unknown.png" });
            });
        }
    }

    #[test]
    fn plain_fallback_names_the_word_in_use() {
        let mut hw = FakeHw::new();
        with_ctx(&mut hw, |ctx| {
            for badge in [Badge::Sleeping, Badge::PoweredOff, Badge::BatteryEmpty] {
                draw_plain_screen(ctx, None, badge);
                // Something dark was drawn; the start hint only belongs to the off screens.
                assert!(ctx.canvas.data.iter().any(|&v| v < 100));
                assert_eq!(badge.hint().is_some(), badge != Badge::Sleeping);
            }
            assert_eq!(Badge::PoweredOff.hint(), Some("Hold the power button to start"));
        });
    }

    #[test]
    fn power_off_screen_covers_the_whole_panel_with_a_full_refresh() {
        let mut hw = FakeHw::new();
        let r = run("off-refresh", "powerhold", &mut hw, None);
        assert_eq!(r.code, crate::app::EXIT_POWER_OFF);
        let (rect, mode) = *r.frames.last().unwrap();
        assert_eq!((rect.x, rect.y, rect.w, rect.h, mode), (0, 0, 1072, 1448, Refresh::Full));
    }

}
