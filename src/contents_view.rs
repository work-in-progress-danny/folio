//! Table of contents: a paged list of the book's entries.

use crate::display::Refresh;
use crate::gfx::Face;
use crate::input::Event;
use crate::ui::*;

const HEADER_H: i32 = 140;
const FOOTER_H: i32 = 100;
const ROW_H: i32 = 120;
const INDENT: i32 = 40;
const MARK: i32 = 22;
const TEXT_PX: f32 = 34.0;

pub struct ContentsView {
    book: String,
    /// (title, depth) in reading order.
    entries: Vec<(String, u8)>,
    current: Option<usize>,
    page: usize,
    turns: u32,
}

fn rows_per_page(ctx: &Ctx) -> usize {
    ((ctx.h() - HEADER_H - FOOTER_H) / ROW_H).max(1) as usize
}

impl ContentsView {
    pub fn new(book: String, entries: Vec<(String, u8)>, current: Option<usize>) -> ContentsView {
        ContentsView { book, entries, current, page: usize::MAX, turns: 0 }
    }

    fn pages(&self, ctx: &Ctx) -> usize {
        self.entries.len().div_ceil(rows_per_page(ctx)).max(1)
    }

    fn render(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let (w, h) = (ctx.w(), ctx.h());
        let per = rows_per_page(ctx);
        let n = self.pages(ctx);
        // First draw: open on the page holding the current entry.
        if self.page == usize::MAX {
            self.page = self.current.map_or(0, |c| c / per).min(n - 1);
        }
        let back = exit_rect(w);
        ctx.button_right(back, "Back");
        let base = EXIT_Y + EXIT_H / 2 + (ctx.fonts.ascent(Face::Bold, 44.0) * 0.35) as i32;
        let title = ctx.truncate(Face::Bold, 44.0, &self.book, (back.0 - 30 - MARGIN) as f32);
        ctx.text(Face::Bold, 44.0, MARGIN as f32, base, &title);
        ctx.canvas.hline(MARGIN, HEADER_H - 6, w - 2 * MARGIN, 2, BLACK);

        if self.entries.is_empty() {
            ctx.text_centered(Face::Regular, 36.0, 0, w, h / 2, "No contents");
        }
        let first = self.page * per;
        for (row, (i, (title, depth))) in self.entries.iter().enumerate().skip(first).take(per).enumerate() {
            let y = HEADER_H + row as i32 * ROW_H;
            let mid = y + ROW_H / 2;
            if self.current == Some(i) {
                ctx.canvas.fill_rect(MARGIN, mid - MARK / 2, MARK, MARK, BLACK);
            }
            let x = MARGIN + MARK + 22 + INDENT * *depth as i32;
            let label = ctx.truncate(Face::Regular, TEXT_PX, title, (w - MARGIN - x) as f32);
            let base = mid + (ctx.fonts.ascent(Face::Regular, TEXT_PX) * 0.35) as i32;
            ctx.text(Face::Regular, TEXT_PX, x as f32, base, &label);
            ctx.dashed_rule(MARGIN, y + ROW_H - 4, w - 2 * MARGIN);
        }

        let fy = h - FOOTER_H;
        let base = fy + FOOTER_H / 2 + 12;
        if self.page > 0 {
            ctx.text(Face::Regular, 30.0, MARGIN as f32, base, "\u{2039} Prev");
        }
        if self.page + 1 < n {
            let tw = ctx.fonts.text_width(Face::Regular, 30.0, "Next \u{203a}");
            ctx.text(Face::Regular, 30.0, w as f32 - MARGIN as f32 - tw, base, "Next \u{203a}");
        }
        ctx.text_centered(Face::Regular, 30.0, 0, w, base, &format!("{} of {}", self.page + 1, n));
    }

    fn turn_to(&mut self, ctx: &mut Ctx, page: usize) {
        if page == self.page {
            return;
        }
        self.page = page;
        self.turns += 1;
        self.render(ctx);
        ctx.present_all(if self.turns.is_multiple_of(FULL_EVERY) { Refresh::Full } else { Refresh::Page });
    }

    fn next(&mut self, ctx: &mut Ctx) {
        let p = (self.page + 1).min(self.pages(ctx) - 1);
        self.turn_to(ctx, p);
    }

    fn prev(&mut self, ctx: &mut Ctx) {
        let p = self.page.saturating_sub(1);
        self.turn_to(ctx, p);
    }
}

impl View for ContentsView {
    fn enter(&mut self, ctx: &mut Ctx) {
        self.render(ctx);
        ctx.present_all(Refresh::Full);
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tick | Event::PowerDown | Event::Power | Event::PowerHold | Event::CoverClosed | Event::CoverOpened | Event::LongPress { .. } => Action::None,
            Event::SwipeLeft | Event::SwipeUp => {
                self.next(ctx);
                Action::None
            }
            Event::SwipeRight | Event::SwipeDown => {
                self.prev(ctx);
                Action::None
            }
            Event::Tap { x, y } => {
                if DEBUG_TAPS {
                    ctx.debug_tap(x, y);
                }
                if hit(exit_rect(ctx.w()), x, y) {
                    return Action::CloseContents(None);
                }
                if y >= ctx.h() - FOOTER_H {
                    if x < ctx.w() / 2 {
                        self.prev(ctx);
                    } else {
                        self.next(ctx);
                    }
                    return Action::None;
                }
                if y >= HEADER_H {
                    let row = ((y - HEADER_H) / ROW_H) as usize;
                    let i = self.page * rows_per_page(ctx) + row;
                    if row < rows_per_page(ctx) && i < self.entries.len() {
                        return Action::CloseContents(Some(i));
                    }
                }
                Action::None
            }
        }
    }
}
