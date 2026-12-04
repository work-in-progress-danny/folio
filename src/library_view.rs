//! Start screen: the list of books.

use crate::display::{Rect, Refresh};
use crate::gfx::Face;
use crate::input::Event;
use crate::library::{self, Entry};
use crate::ui::*;
use std::path::PathBuf;

const HEADER_H: i32 = 140;
const FOOTER_H: i32 = 100;
const ROW_H: i32 = 150;
const LABEL_H: i32 = 56;
/// Width of the status area in the header, right-aligned just left of the "Aa" button.
const STATUS_W: i32 = 190;

enum Item {
    Label(&'static str),
    Book(usize),
}

pub struct LibraryView {
    books: Vec<Entry>,
    items: Vec<Item>,
    /// Item index ranges per page.
    pages: Vec<(usize, usize)>,
    page: usize,
    turns: u32,
    /// Hit boxes of the books on the current page: (y0, y1, book index).
    hits: Vec<(i32, i32, usize)>,
    /// Status line as last drawn in the header.
    shown: Option<Status>,
}

fn show_scanning(ctx: &mut Ctx, new: usize) {
    ctx.clear();
    let (w, h) = (ctx.w(), ctx.h());
    ctx.text_centered(Face::Bold, 52.0, 0, w, h / 2 - 20, "Scanning library\u{2026}");
    let msg = format!("Reading {new} new or changed book{}", if new == 1 { "" } else { "s" });
    ctx.text_centered(Face::Regular, 32.0, 0, w, h / 2 + 40, &msg);
    ctx.present_all(Refresh::Full);
}

impl LibraryView {
    pub fn new(ctx: &mut Ctx) -> LibraryView {
        let found = library::walk(&ctx.root);
        let cache = library::load_cache(&ctx.state_dir);
        let misses = found.iter().filter(|f| library::cached(&cache, f).is_none()).count();
        if misses > 0 {
            log!("library: {misses} of {} books need scanning", found.len());
            show_scanning(ctx, misses);
        }
        let books: Vec<Entry> = found
            .iter()
            .map(|f| library::cached(&cache, f).cloned().unwrap_or_else(|| library::read_entry(f)))
            .collect();
        if misses > 0 || cache.len() != books.len() {
            library::save_cache(&ctx.state_dir, &books);
        }
        LibraryView::from_books(ctx, books)
    }

    fn from_books(ctx: &Ctx, books: Vec<Entry>) -> LibraryView {
        let mut recent: Vec<(u64, usize)> = Vec::new();
        let mut rest: Vec<usize> = Vec::new();
        for (i, b) in books.iter().enumerate() {
            match ctx.state.get(&b.path) {
                Some(s) => recent.push((s.opened, i)),
                None => rest.push(i),
            }
        }
        recent.sort_by(|a, b| b.0.cmp(&a.0));
        rest.sort_by_key(|&i| {
            let b = &books[i];
            (b.author.is_empty(), b.author.to_lowercase(), b.display_title().to_lowercase())
        });
        let mut items = Vec::new();
        if !recent.is_empty() {
            items.push(Item::Label("Continue reading"));
            items.extend(recent.iter().map(|r| Item::Book(r.1)));
            if !rest.is_empty() {
                items.push(Item::Label("All books"));
            }
        }
        items.extend(rest.into_iter().map(Item::Book));

        // Paginate by heights; a label never ends a page.
        let avail = ctx.h() - HEADER_H - FOOTER_H;
        let height = |it: &Item| match it {
            Item::Label(_) => LABEL_H,
            Item::Book(_) => ROW_H,
        };
        let mut pages = Vec::new();
        let (mut start, mut used) = (0, 0);
        for (i, it) in items.iter().enumerate() {
            let need = height(it) + if matches!(it, Item::Label(_)) { ROW_H } else { 0 };
            if used > 0 && used + need > avail {
                pages.push((start, i));
                start = i;
                used = 0;
            }
            used += height(it);
        }
        pages.push((start, items.len()));
        LibraryView { books, items, pages, page: 0, turns: 0, hits: Vec::new(), shown: None }
    }

    fn render(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let (w, h) = (ctx.w(), ctx.h());
        let base = EXIT_Y + EXIT_H / 2 + (ctx.fonts.ascent(Face::Bold, 44.0) * 0.35) as i32;
        ctx.text(Face::Bold, 44.0, MARGIN as f32, base, "Library");
        let er = exit_rect(w);
        let label = ctx.exit_label();
        ctx.button(er, label);
        ctx.button(aa_rect(w, EXIT_Y, EXIT_H), "Aa");
        ctx.button(usb_rect(w, EXIT_Y, EXIT_H), "USB");
        let st = ctx.status();
        self.draw_status(ctx, st);
        ctx.canvas.hline(MARGIN, HEADER_H - 6, w - 2 * MARGIN, 2, BLACK);

        self.hits.clear();
        let max_w = (w - 2 * MARGIN) as f32;
        let mut y = HEADER_H;
        let (a, b) = self.pages[self.page];
        if self.items.is_empty() {
            ctx.text_centered(Face::Regular, 36.0, 0, w, h / 2, "No books found");
        }
        for it in &self.items[a..b] {
            match it {
                Item::Label(s) => {
                    ctx.text(Face::Regular, 28.0, MARGIN as f32, y + 38, &s.to_uppercase());
                    y += LABEL_H;
                }
                Item::Book(i) => {
                    let e = &self.books[*i];
                    let title = ctx.truncate(Face::Bold, 38.0, &e.display_title(), max_w);
                    ctx.text(Face::Bold, 38.0, MARGIN as f32, y + 64, &title);
                    if !e.author.is_empty() {
                        let author = ctx.truncate(Face::Regular, 30.0, &e.author, max_w);
                        ctx.text(Face::Regular, 30.0, MARGIN as f32, y + 112, &author);
                    }
                    ctx.canvas.hline(MARGIN, y + ROW_H - 2, w - 2 * MARGIN, 1, GRAY);
                    self.hits.push((y, y + ROW_H, *i));
                    y += ROW_H;
                }
            }
        }

        // Footer strip.
        let fy = h - FOOTER_H;
        let base = fy + FOOTER_H / 2 + 12;
        let n = self.pages.len();
        if self.page > 0 {
            ctx.text(Face::Regular, 30.0, MARGIN as f32, base, "< Prev");
        }
        if self.page + 1 < n {
            let tw = ctx.fonts.text_width(Face::Regular, 30.0, "Next >");
            ctx.text(Face::Regular, 30.0, w as f32 - MARGIN as f32 - tw, base, "Next >");
        }
        ctx.text_centered(Face::Regular, 30.0, 0, w, base, &format!("page {} of {}", self.page + 1, n));
    }

    fn header_base(ctx: &Ctx) -> i32 {
        EXIT_Y + EXIT_H / 2 + (ctx.fonts.ascent(Face::Bold, 44.0) * 0.35) as i32
    }

    /// Area of the header holding the status line.
    fn status_area(ctx: &Ctx) -> Rect {
        let right = usb_rect(ctx.w(), EXIT_Y, EXIT_H).0 - 20;
        let top = Self::header_base(ctx) - 36;
        Rect { x: (right - STATUS_W) as u32, y: top as u32, w: STATUS_W as u32, h: 52 }
    }

    /// Draw the status right-aligned in its area (does not clear or present).
    fn draw_status(&mut self, ctx: &mut Ctx, st: Status) {
        let a = Self::status_area(ctx);
        let x = a.x as i32 + a.w as i32 - ctx.status_width(&st);
        ctx.draw_status(&st, x, Self::header_base(ctx));
        self.shown = Some(st);
    }

    fn turn_to(&mut self, ctx: &mut Ctx, page: usize) {
        if page == self.page {
            return;
        }
        self.page = page;
        self.turns += 1;
        self.render(ctx);
        ctx.present_all(if self.turns % FULL_EVERY == 0 { Refresh::Full } else { Refresh::Page });
    }

    fn next(&mut self, ctx: &mut Ctx) {
        let p = (self.page + 1).min(self.pages.len() - 1);
        self.turn_to(ctx, p);
    }

    fn prev(&mut self, ctx: &mut Ctx) {
        let p = self.page.saturating_sub(1);
        self.turn_to(ctx, p);
    }
}

impl View for LibraryView {
    fn enter(&mut self, ctx: &mut Ctx) {
        self.render(ctx);
        ctx.present_all(Refresh::Full);
    }

    fn tick(&mut self, ctx: &mut Ctx) -> bool {
        let st = ctx.status();
        if self.shown.as_ref() == Some(&st) {
            return false;
        }
        let a = Self::status_area(ctx);
        ctx.canvas.fill_rect(a.x as i32, a.y as i32, a.w as i32, a.h as i32, WHITE);
        self.draw_status(ctx, st);
        ctx.present(a, Refresh::Page);
        true
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tick | Event::Power | Event::CoverClosed | Event::CoverOpened => Action::None,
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
                    return Action::Exit;
                }
                if hit(aa_rect(ctx.w(), EXIT_Y, EXIT_H), x, y) {
                    return Action::OpenSettings;
                }
                if hit(usb_rect(ctx.w(), EXIT_Y, EXIT_H), x, y) {
                    return Action::OpenUsb;
                }
                if y >= ctx.h() - FOOTER_H {
                    if x < ctx.w() / 3 {
                        self.prev(ctx);
                    } else {
                        self.next(ctx);
                    }
                    return Action::None;
                }
                if let Some(&(_, _, i)) = self.hits.iter().find(|h| y >= h.0 && y < h.1) {
                    return Action::OpenBook(PathBuf::from(&self.books[i].path));
                }
                Action::None
            }
        }
    }
}
