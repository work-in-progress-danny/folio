//! Cover picker: shows the book's generated cover exactly as the sleep screen does, with a bar of
//! controls underneath to step through the styles, shuffle the variation and save the choice.

use crate::ascii_cover::{self, Style};
use crate::covers::Choice;
use crate::display::Refresh;
use crate::gfx::Face;
use crate::input::Event;
use crate::power::{draw_cover_art, PICKER_BAR_H};
use crate::ui::*;

const BTN_W: i32 = 110;
const BTN_H: i32 = 110;
const GAP: i32 = 16;
const SHUFFLE_W: i32 = 200;
const DONE_W: i32 = 170;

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

fn bar(w: i32, h: i32) -> Bar {
    let y = h - PICKER_BAR_H;
    let ry = y + (PICKER_BAR_H - BTN_H) / 2;
    let done = (w - MARGIN / 2 - DONE_W, ry, DONE_W, BTN_H);
    let shuffle = (done.0 - GAP - SHUFFLE_W, ry, SHUFFLE_W, BTN_H);
    let next = (shuffle.0 - GAP - BTN_W, ry, BTN_W, BTN_H);
    let prev = (MARGIN / 2, ry, BTN_W, BTN_H);
    Bar { prev, next, shuffle, done, name: (prev.0 + prev.2, next.0), y }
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
        let (w, h) = (ctx.w(), ctx.h());
        draw_cover_art(ctx, &self.info(), false);
        let b = bar(w, h);
        ctx.canvas.fill_rect(0, b.y, w, PICKER_BAR_H, WHITE);
        ctx.canvas.hline(0, b.y, w, 2, BLACK);
        ctx.button(b.prev, "\u{2039}");
        ctx.button(b.next, "\u{203a}");
        ctx.button(b.shuffle, "Shuffle");
        ctx.button(b.done, "Done");
        let (x0, x1) = b.name;
        let name = ctx.truncate(Face::Bold, 34.0, self.style.name(), (x1 - x0 - 16) as f32);
        ctx.text_centered(Face::Bold, 34.0, x0, x1 - x0, b.y + 58, &name);
        let n = format!("{} of {}", self.style.index() + 1, Style::ALL.len());
        ctx.text_centered(Face::Regular, 26.0, x0, x1 - x0, b.y + 100, &n);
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
        ctx.present_all(Refresh::Full);
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        self.render(ctx);
        ctx.present_all(Refresh::Full);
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
                let b = bar(ctx.w(), ctx.h());
                if hit(b.prev, x, y) {
                    self.step(ctx, -1);
                } else if hit(b.next, x, y) {
                    self.step(ctx, 1);
                } else if hit(b.shuffle, x, y) {
                    self.variation += 1;
                    self.redraw(ctx);
                } else if hit(b.done, x, y) {
                    ctx.covers.set(&self.key, Choice { style: self.style, variation: self.variation });
                    return Action::CloseCover;
                }
                Action::None
            }
        }
    }
}
