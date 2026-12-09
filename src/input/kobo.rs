//! Kobo input: touch screen (event1), power button (event2) and the sleep-cover
//! hall sensor (event0) via poll().

use super::{Event, Input, PowerKey};
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::unix::io::AsRawFd;

const TOUCH_DEV: &str = "/dev/input/event1";
const POWER_DEV: &str = "/dev/input/event2";
/// "gpio-keys" (sysfs ntx_event0): sleep cover / hall sensor.
const COVER_DEV: &str = "/dev/input/event0";
/// poll() timeout; when it elapses with no input, `Event::Tick` is returned.
const TICK_MS: i32 = 1000;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const KEY_POWER: u16 = 116;
/// Sleep cover codes (KOReader device.lua event_map): KEY_H (35, set in event0's KEY bitmap
/// in probe1.log) and KEY_F1 (59). Press = cover closed, release = cover opened.
const KEY_COVER_H: u16 = 35;
const KEY_COVER_F1: u16 = 59;
const BTN_TOUCH: u16 = 0x14a;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;

const EVIOCGABS_BASE: u32 = 0x8018_4540;

const TAP_MAX_MOVE: i32 = 40;
/// A touch held at least this long (and not moved) is a long press instead of a tap.
const LONG_PRESS_MS: u128 = 500;
const SWIPE_MIN_DX: i32 = 120;
const SWIPE_MIN_DY: i32 = 120;
const RAW_LOG_LIMIT: u32 = 400;

/// Raw axis range as reported by EVIOCGABS.
#[derive(Clone, Copy, Debug)]
struct Range {
    min: i32,
    max: i32,
}

pub struct KoboInput {
    touch: File,
    power: File,
    /// A missing hall sensor device only disables cover handling.
    cover: Option<File>,
    screen: (u32, u32),
    /// Range of raw ABS_MT_POSITION_X.
    rx: Range,
    /// Range of raw ABS_MT_POSITION_Y.
    ry: Range,
    queue: VecDeque<Event>,
    power_key: PowerKey,
    raw_logged: u32,
    // Touch tracking (single finger).
    down: bool,
    raw_x: i32,
    raw_y: i32,
    have_x: bool,
    have_y: bool,
    pos_dirty: bool,
    start: Option<(i32, i32)>,
    /// When the current touch began (set together with `start`).
    started_at: Option<std::time::Instant>,
    cur: (i32, i32),
}

fn query_abs(file: &File, code: u16) -> Option<Range> {
    let mut a = [0i32; 6]; // value, min, max, fuzz, flat, resolution
    // SAFETY: buffer is 24 bytes = sizeof(struct input_absinfo).
    let r = unsafe { libc::ioctl(file.as_raw_fd(), (EVIOCGABS_BASE + code as u32) as _, a.as_mut_ptr()) };
    if r < 0 {
        log!("EVIOCGABS {code:#x} failed: {}", std::io::Error::last_os_error());
        return None;
    }
    log!("absinfo {code:#x}: value={} min={} max={} fuzz={} flat={} res={}", a[0], a[1], a[2], a[3], a[4], a[5]);
    Some(Range { min: a[1], max: a[2] })
}

impl KoboInput {
    pub fn open(screen: (u32, u32)) -> Result<KoboInput, String> {
        let open = |p: &str| OpenOptions::new().read(true).open(p).map_err(|e| format!("open {p}: {e}"));
        let touch = open(TOUCH_DEV)?;
        let power = open(POWER_DEV)?;
        let cover = match open(COVER_DEV) {
            Ok(f) => Some(f),
            Err(e) => {
                log!("{e} (sleep cover disabled)");
                None
            }
        };
        // Fallback: assume raw ranges already equal pixel ranges (raw X spans
        // the screen height, raw Y the screen width, because axes are swapped).
        let rx = query_abs(&touch, ABS_MT_POSITION_X).unwrap_or(Range { min: 0, max: screen.1 as i32 - 1 });
        let ry = query_abs(&touch, ABS_MT_POSITION_Y).unwrap_or(Range { min: 0, max: screen.0 as i32 - 1 });
        Ok(KoboInput {
            touch,
            power,
            cover,
            screen,
            rx,
            ry,
            queue: VecDeque::new(),
            power_key: PowerKey::default(),
            raw_logged: 0,
            down: false,
            raw_x: 0,
            raw_y: 0,
            have_x: false,
            have_y: false,
            pos_dirty: false,
            start: None,
            started_at: None,
            cur: (0, 0),
        })
    }

    /// The ONE place that maps raw touch coordinates to screen pixels.
    /// Currently: swap axes, then mirror X (per FBInk's device table).
    fn map_touch(&self, raw_x: i32, raw_y: i32) -> (i32, i32) {
        let scale = |v: i32, r: Range, dim: u32| -> i32 {
            let span = (r.max - r.min).max(1) as i64;
            ((v - r.min) as i64 * (dim as i64 - 1) / span).clamp(0, dim as i64 - 1) as i32
        };
        let sx = scale(raw_y, self.ry, self.screen.0);
        let sy = scale(raw_x, self.rx, self.screen.1);
        (self.screen.0 as i32 - 1 - sx, sy)
    }

    fn flush_pos(&mut self) {
        if self.pos_dirty && self.have_x && self.have_y {
            self.cur = self.map_touch(self.raw_x, self.raw_y);
            if self.start.is_none() {
                self.start = Some(self.cur);
                self.started_at = Some(std::time::Instant::now());
            }
            self.down = true;
        }
        self.pos_dirty = false;
    }

    fn finger_up(&mut self) {
        self.flush_pos();
        if let Some((sx, sy)) = self.start {
            let (dx, dy) = (self.cur.0 - sx, self.cur.1 - sy);
            if dx.abs() > SWIPE_MIN_DX && dx.abs() > dy.abs() {
                self.queue.push_back(if dx < 0 { Event::SwipeLeft } else { Event::SwipeRight });
            } else if dy.abs() > SWIPE_MIN_DY && dy.abs() > dx.abs() {
                self.queue.push_back(if dy < 0 { Event::SwipeUp } else { Event::SwipeDown });
            } else if dx * dx + dy * dy < TAP_MAX_MOVE * TAP_MAX_MOVE {
                let held = self.started_at.map_or(0, |t| t.elapsed().as_millis());
                self.queue.push_back(if held >= LONG_PRESS_MS { Event::LongPress { x: sx, y: sy } } else { Event::Tap { x: sx, y: sy } });
            } else {
                log!("touch ignored: moved dx={dx} dy={dy}");
            }
        }
        self.down = false;
        self.start = None;
        self.started_at = None;
        self.have_x = false;
        self.have_y = false;
        self.pos_dirty = false;
    }

    fn touch_event(&mut self, ty: u16, code: u16, value: i32) {
        match (ty, code) {
            (EV_ABS, ABS_MT_POSITION_X) | (EV_ABS, ABS_X) => {
                self.raw_x = value;
                self.have_x = true;
                self.pos_dirty = true;
            }
            (EV_ABS, ABS_MT_POSITION_Y) | (EV_ABS, ABS_Y) => {
                self.raw_y = value;
                self.have_y = true;
                self.pos_dirty = true;
            }
            (EV_ABS, ABS_MT_TRACKING_ID) if value == -1 => self.finger_up(),
            (EV_KEY, BTN_TOUCH) if value == 0 => self.finger_up(),
            (EV_SYN, SYN_REPORT) => {
                if self.pos_dirty {
                    self.flush_pos();
                } else if self.down && self.start.is_some() {
                    // Frame without position while a finger was down.
                    self.finger_up();
                }
            }
            _ => {}
        }
    }

    fn log_raw(&mut self, dev: &str, buf: &[u8]) {
        if self.raw_logged >= RAW_LOG_LIMIT {
            return;
        }
        let sec = u32::from_ne_bytes(buf[0..4].try_into().unwrap());
        let usec = u32::from_ne_bytes(buf[4..8].try_into().unwrap());
        let ty = u16::from_ne_bytes(buf[8..10].try_into().unwrap());
        let code = u16::from_ne_bytes(buf[10..12].try_into().unwrap());
        let value = i32::from_ne_bytes(buf[12..16].try_into().unwrap());
        self.raw_logged += 1;
        log!("raw {dev} t={sec}.{usec:06} type={ty} code={code:#x} value={value}");
    }
}

impl Input for KoboInput {
    fn discard_for(&mut self, ms: u64) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        let mut buf = [0u8; 16 * 32];
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now()).as_millis() as i32;
            if left <= 0 {
                break;
            }
            let mut fds = [
                libc::pollfd { fd: self.touch.as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: self.power.as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: self.cover.as_ref().map_or(-1, |f| f.as_raw_fd()), events: libc::POLLIN, revents: 0 },
            ];
            // SAFETY: fds is a valid array of 3 pollfd.
            let r = unsafe { libc::poll(fds.as_mut_ptr(), 3, left) };
            if r < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                break;
            }
            if r > 0 {
                // Only read what poll() reported ready: the devices are opened blocking.
                if fds[0].revents & libc::POLLIN != 0 {
                    let _ = self.touch.read(&mut buf);
                }
                if fds[1].revents & libc::POLLIN != 0 {
                    let _ = self.power.read(&mut buf);
                }
                if fds[2].revents & libc::POLLIN != 0 {
                    if let Some(f) = self.cover.as_mut() {
                        let _ = f.read(&mut buf);
                    }
                }
            }
        }
        // Forget everything queued or half-parsed.
        self.queue.clear();
        self.power_key.clear();
        self.down = false;
        self.have_x = false;
        self.have_y = false;
        self.pos_dirty = false;
        self.start = None;
        self.started_at = None;
    }

    fn wake_pending(&mut self) -> bool {
        // Zero-timeout poll of the power and cover fds only; touch data is left for `wait_wake`.
        let mut fds = [
            libc::pollfd { fd: self.power.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: self.cover.as_ref().map_or(-1, |f| f.as_raw_fd()), events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: fds is a valid array of 2 pollfd.
        let r = unsafe { libc::poll(fds.as_mut_ptr(), 2, 0) };
        if r <= 0 {
            return false;
        }
        let mut woke = false;
        let mut buf = [0u8; 16 * 32];
        // Only read what poll() reported ready: the devices are opened blocking.
        if fds[0].revents & libc::POLLIN != 0 {
            if let Ok(n) = self.power.read(&mut buf) {
                for ev in buf[..n - n % 16].as_chunks::<16>().0 {
                    self.log_raw("power", ev);
                    let ty = u16::from_ne_bytes([ev[8], ev[9]]);
                    let code = u16::from_ne_bytes([ev[10], ev[11]]);
                    let value = i32::from_ne_bytes([ev[12], ev[13], ev[14], ev[15]]);
                    if ty == EV_KEY && code == KEY_POWER {
                        match self.power_key.key(value, std::time::Instant::now()) {
                            // Consumed: reported by the return value, not queued again.
                            Some(Event::PowerDown) => woke = true,
                            // The release of that press stays queued; `Pm::woke` swallows it.
                            Some(e) => self.queue.push_back(e),
                            None => {}
                        }
                    }
                }
            }
        }
        if fds[1].revents & libc::POLLIN != 0 {
            let res = self.cover.as_mut().map(|f| f.read(&mut buf));
            match res {
                Some(Ok(n)) => {
                    for ev in buf[..n - n % 16].as_chunks::<16>().0 {
                        self.log_raw("cover", ev);
                        let ty = u16::from_ne_bytes([ev[8], ev[9]]);
                        let code = u16::from_ne_bytes([ev[10], ev[11]]);
                        let value = i32::from_ne_bytes([ev[12], ev[13], ev[14], ev[15]]);
                        if ty == EV_KEY && (code == KEY_COVER_H || code == KEY_COVER_F1) {
                            match value {
                                1 => self.queue.push_back(Event::CoverClosed),
                                0 => woke = true,
                                _ => {}
                            }
                        }
                    }
                }
                Some(Err(e)) => {
                    log!("cover read failed: {e} (sleep cover disabled)");
                    self.cover = None;
                }
                None => {}
            }
        }
        woke
    }

    fn next_event(&mut self) -> Event {
        loop {
            if let Some(e) = self.queue.pop_front() {
                return e;
            }
            let now = std::time::Instant::now();
            if let Some(e) = self.power_key.check_hold(now) {
                return e;
            }
            // While a press waits to become a hold, wake in time to report it.
            let hold_ms = self.power_key.until_hold(now).map(|d| (d.as_millis() as i32 + 1).max(1));
            let timeout = hold_ms.map_or(TICK_MS, |m| m.min(TICK_MS));
            let mut fds = [
                libc::pollfd { fd: self.touch.as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: self.power.as_raw_fd(), events: libc::POLLIN, revents: 0 },
                // A negative fd is ignored by poll().
                libc::pollfd { fd: self.cover.as_ref().map_or(-1, |f| f.as_raw_fd()), events: libc::POLLIN, revents: 0 },
            ];
            // SAFETY: fds is a valid array of 3 pollfd.
            let r = unsafe { libc::poll(fds.as_mut_ptr(), 3, timeout) };
            if r == 0 {
                if let Some(e) = self.power_key.check_hold(std::time::Instant::now()) {
                    return e;
                }
                if timeout == TICK_MS {
                    return Event::Tick;
                }
                continue;
            }
            if r < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                log!("poll failed: {e}");
                return Event::Quit;
            }
            let mut buf = [0u8; 16 * 32];
            if fds[0].revents & libc::POLLIN != 0 {
                match self.touch.read(&mut buf) {
                    Ok(n) if n >= 16 => {
                        for ev in buf[..n - n % 16].as_chunks::<16>().0 {
                            self.log_raw("touch", ev);
                            let ty = u16::from_ne_bytes([ev[8], ev[9]]);
                            let code = u16::from_ne_bytes([ev[10], ev[11]]);
                            let value = i32::from_ne_bytes([ev[12], ev[13], ev[14], ev[15]]);
                            self.touch_event(ty, code, value);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        log!("touch read failed: {e}");
                        return Event::Quit;
                    }
                }
            }
            if fds[1].revents & libc::POLLIN != 0 {
                match self.power.read(&mut buf) {
                    Ok(n) if n >= 16 => {
                        for ev in buf[..n - n % 16].as_chunks::<16>().0 {
                            self.log_raw("power", ev);
                            let ty = u16::from_ne_bytes([ev[8], ev[9]]);
                            let code = u16::from_ne_bytes([ev[10], ev[11]]);
                            let value = i32::from_ne_bytes([ev[12], ev[13], ev[14], ev[15]]);
                            if ty == EV_KEY && code == KEY_POWER {
                                if let Some(e) = self.power_key.key(value, std::time::Instant::now()) {
                                    self.queue.push_back(e);
                                }
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        log!("power read failed: {e}");
                        return Event::Quit;
                    }
                }
            }
            if fds[2].revents & libc::POLLIN != 0 {
                let res = self.cover.as_mut().map(|f| f.read(&mut buf));
                match res {
                    Some(Ok(n)) if n >= 16 => {
                        for ev in buf[..n - n % 16].as_chunks::<16>().0 {
                            self.log_raw("cover", ev);
                            let ty = u16::from_ne_bytes([ev[8], ev[9]]);
                            let code = u16::from_ne_bytes([ev[10], ev[11]]);
                            let value = i32::from_ne_bytes([ev[12], ev[13], ev[14], ev[15]]);
                            if ty == EV_KEY && (code == KEY_COVER_H || code == KEY_COVER_F1) {
                                match value {
                                    1 => self.queue.push_back(Event::CoverClosed),
                                    0 => self.queue.push_back(Event::CoverOpened),
                                    _ => {}
                                }
                            }
                        }
                    }
                    Some(Err(e)) => {
                        // Not fatal: carry on without the hall sensor.
                        log!("cover read failed: {e} (sleep cover disabled)");
                        self.cover = None;
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Boot-time escape hatch: is a finger on the touch screen now, or does one touch it within
/// `ms` milliseconds? Deliberately raw and separate from `KoboInput` (no mapping, no gestures).
/// Counts as "down": the kernel's current BTN_TOUCH state (EVIOCGKEY, which also sees a finger
/// that was already resting before we opened the device), or any BTN_TOUCH press, tracking id
/// >= 0 or position report. Any error means "no": a broken check must never block Folio.
pub fn finger_down_within(ms: u64) -> bool {
    const EVIOCGKEY_96: u32 = 0x8060_4518; // _IOR('E', 0x18, 96 bytes) = key state bitmap
    let touch = match OpenOptions::new().read(true).open(TOUCH_DEV) {
        Ok(f) => f,
        Err(e) => {
            log!("boot touch check: open {TOUCH_DEV}: {e}");
            return false;
        }
    };
    let mut keys = [0u8; 96];
    // SAFETY: buffer is 96 bytes, as encoded in the request number.
    let r = unsafe { libc::ioctl(touch.as_raw_fd(), EVIOCGKEY_96 as _, keys.as_mut_ptr()) };
    if r >= 0 && keys[BTN_TOUCH as usize / 8] & (1 << (BTN_TOUCH % 8)) != 0 {
        log!("boot touch check: BTN_TOUCH already down");
        return true;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    let mut buf = [0u8; 16 * 32];
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now()).as_millis() as i32;
        if left <= 0 {
            return false;
        }
        let mut fds = [libc::pollfd { fd: touch.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
        // SAFETY: fds is a valid array of 1 pollfd.
        let r = unsafe { libc::poll(fds.as_mut_ptr(), 1, left) };
        if r < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return false;
        }
        if r == 0 {
            return false;
        }
        // Only read after poll() said ready: the device is open blocking.
        let n = match (&touch).read(&mut buf) {
            Ok(n) => n,
            Err(_) => return false,
        };
        for ev in buf[..n - n % 16].as_chunks::<16>().0 {
            let ty = u16::from_ne_bytes([ev[8], ev[9]]);
            let code = u16::from_ne_bytes([ev[10], ev[11]]);
            let value = i32::from_ne_bytes([ev[12], ev[13], ev[14], ev[15]]);
            let down = match (ty, code) {
                (EV_KEY, BTN_TOUCH) => value == 1,
                (EV_ABS, ABS_MT_TRACKING_ID) => value >= 0,
                (EV_ABS, ABS_MT_POSITION_X | ABS_MT_POSITION_Y | ABS_X | ABS_Y) => true,
                _ => false,
            };
            if down {
                log!("boot touch check: finger down (type={ty} code={code:#x} value={value})");
                return true;
            }
        }
    }
}
