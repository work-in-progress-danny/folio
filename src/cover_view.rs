//! Cover picker: shows the book's generated cover exactly as the sleep screen does, with a bar of
//! controls underneath to step through the styles, shuffle the variation and save the choice.

use crate::ascii_cover::{self, Style};
use crate::covers::Choice;
use crate::display::Refresh;
use crate::gfx::Face;
use crate::input::Event;
use crate::power::draw_cover_art;
use crate::usb_view::{centre_base, raised_label};
use crate::ui::*;

/// Height of the control bar and its top rule.
const BAR_H: i32 = crate::power::PICKER_BAR_H;
const RULE: i32 = 3;
/// Square arrow boxes, the other boxes' height, gaps, margins (the left one leaves room for the shadow).
const ARROW: i32 = 76;
const BOX_H: i32 = 74;
const GAP: i32 = 24;
const LEFT: i32 = 54;
const RIGHT: i32 = 48;
/// Padding plus outline either side of a label in Shuffle / Done.
const LABEL_PAD: i32 = 25;
const LABEL_PX: f32 = 40.0;

pub struct CoverView {
    key: String,
    title: String,
    author: String,
    seed: u64,
    style: Style,
    variation: u32,
    shown: u32,
}

#[derive(Clone, Copy)]
struct Bar {
    prev: (i32, i32, i32, i32),
    next: (i32, i32, i32, i32),
    shuffle: (i32, i32, i32, i32),
    done: (i32, i32, i32, i32),
    /// Horizontal span between the arrows, for the name.
    name: (i32, i32),
    y: i32,
}

fn bar(ctx: &Ctx) -> Bar {
    bar_for(&ctx.fonts, ctx.w(), ctx.h())
}

fn bar_for(fonts: &crate::gfx::Fonts, w: i32, h: i32) -> Bar {
    let y = h - BAR_H;
    let mid = y + RULE + (BAR_H - RULE) / 2;
    let label_w = |s: &str| fonts.text_width(Face::Regular, LABEL_PX, s).ceil() as i32 + 2 * LABEL_PAD;
    let (sw, dw) = (label_w("Shuffle"), label_w("Done"));
    let done = (w - RIGHT - dw, mid - BOX_H / 2, dw, BOX_H);
    let shuffle = (done.0 - GAP - sw, done.1, sw, BOX_H);
    let next = (shuffle.0 - GAP - ARROW, mid - ARROW / 2, ARROW, ARROW);
    let prev = (LEFT, next.1, ARROW, ARROW);
    Bar { prev, next, shuffle, done, name: (prev.0 + prev.2 + GAP, next.0 - GAP), y }
}

impl CoverView {
    pub fn new(key: String, title: String, author: String, seed: u64, choice: Option<Choice>) -> CoverView {
        let (style, variation) = match choice {
            Some(c) => (c.style, c.variation),
            None => (ascii_cover::auto_style(seed), 0),
        };
        CoverView { key, title, author, seed, style, variation, shown: 0 }
    }

    fn info(&self) -> SleepInfo {
        SleepInfo { title: self.title.clone(), author: self.author.clone(), seed: self.seed, style: Some(self.style), variation: self.variation }
    }

    fn render(&self, ctx: &mut Ctx) {
        ctx.clear();
        let w = ctx.w();
        draw_cover_art(ctx, &self.info(), false);
        let b = bar(ctx);
        ctx.canvas.fill_rect(0, b.y, w, BAR_H, WHITE);
        ctx.canvas.fill_rect(0, b.y, w, RULE, BLACK);
        raised_label(ctx, b.prev, 48.0, "\u{2039}");
        raised_label(ctx, b.next, 48.0, "\u{203a}");
        raised_label(ctx, b.shuffle, LABEL_PX, "Shuffle");
        raised_label(ctx, b.done, LABEL_PX, "Done");
        // Style name over "N of 23", left-aligned in the space between the arrows.
        let (x0, x1) = b.name;
        let name = ctx.truncate(Face::Bold, 34.0, self.style.name(), (x1 - x0) as f32);
        let mid = b.y + RULE + (BAR_H - RULE) / 2;
        let base = centre_base(ctx, Face::Bold, 34.0, mid - 20);
        ctx.text(Face::Bold, 34.0, x0 as f32, base, &name);
        let n = format!("{} of {}", self.style.index() + 1, Style::ALL.len());
        let base = centre_base(ctx, Face::Regular, 28.0, mid + 20);
        ctx.text(Face::Regular, 28.0, x0 as f32, base, &n);
    }

    fn redraw(&mut self, ctx: &mut Ctx) {
        self.render(ctx);
        self.shown += 1;
        ctx.present_all(Refresh::Page);
    }

    fn step(&mut self, ctx: &mut Ctx, delta: isize) {
        let n = Style::ALL.len() as isize;
        let i = (self.style.index() as isize + delta).rem_euclid(n) as usize;
        self.style = Style::ALL[i];
        self.redraw(ctx);
    }
}

impl View for CoverView {
    fn enter(&mut self, ctx: &mut Ctx) {
        self.render(ctx);
        ctx.present_screen();
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        self.render(ctx);
        ctx.present_screen();
    }

    fn sleep_info(&mut self) -> Option<SleepInfo> {
        Some(self.info())
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tick | Event::PowerDown | Event::Power | Event::PowerHold | Event::CoverClosed | Event::CoverOpened | Event::LongPress { .. } | Event::SwipeUp | Event::SwipeDown => Action::None,
            Event::SwipeLeft => {
                self.step(ctx, 1);
                Action::None
            }
            Event::SwipeRight => {
                self.step(ctx, -1);
                Action::None
            }
            Event::Tap { x, y } => {
                let b = bar(ctx);
                // Touch targets: the face grown by half the gap on every side.
                let t = |r: (i32, i32, i32, i32)| hit((r.0 - GAP / 2, r.1 - GAP / 2, r.2 + GAP, r.3 + GAP), x, y);
                if t(b.prev) {
                    self.step(ctx, -1);
                } else if t(b.next) {
                    self.step(ctx, 1);
                } else if t(b.shuffle) {
                    self.variation += 1;
                    self.redraw(ctx);
                } else if t(b.done) {
                    ctx.covers.set(&self.key, Choice { style: self.style, variation: self.variation });
                    return Action::CloseCover;
                }
                Action::None
            }
        }
    }
}

/// Script tokens that tap the centre of the picker's Next arrow (`done`: its Done button) on the
/// test hardware (1072x1448).
#[cfg(test)]
pub(crate) fn tap_bar(done: bool) -> String {
    let fonts = crate::gfx::Fonts::new(crate::gfx::discover(std::path::Path::new("/nonexistent")), crate::gfx::BUILTIN_NAME).unwrap();
    let b = bar_for(&fonts, 1072, 1448);
    let (x, y, w, h) = if done { b.done } else { b.next };
    format!("tap:{},{}", x + w / 2, y + h / 2)
}
