//! Start screen: the list of books.

use crate::display::Refresh;
use crate::gfx::Face;
use crate::input::Event;
use crate::library::{self, Entry};
use crate::menu::{self, Hit, Kind};
use crate::ui::*;
use std::path::PathBuf;

/// Page margin of the library screen (narrower than the shared `MARGIN`).
const MARGIN: i32 = menu::LIBRARY_MARGIN;
const HEADER_H: i32 = 140;
const FOOTER_H: i32 = 100;
const ROW_H: i32 = 150;
const LABEL_H: i32 = 56;
/// The "continue reading" card: its box, and the box plus the space below it.
const CARD_BOX_H: i32 = 296;
const CARD_H: i32 = 320;
const CARD_PAD: i32 = 30;
const PCT_PX: f32 = 30.0;
/// Books shown under "RECENT" (after the card).
const RECENT_MAX: usize = 2;
const RECENT_LABEL: &str = "RECENT";
const ALL_LABEL: &str = "ALL BOOKS  \u{b7}  A\u{2013}Z BY AUTHOR";

enum Item {
    Label(&'static str),
    Card(usize),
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
    /// The menu panel is open.
    menu: bool,
}

fn show_scanning(ctx: &mut Ctx, new: usize) {
    ctx.clear();
    let (w, h) = (ctx.w(), ctx.h());
    ctx.text_centered(Face::Bold, 52.0, 0, w, h / 2 - 20, "Scanning library\u{2026}");
    let msg = format!("Reading {new} new or changed book{}", if new == 1 { "" } else { "s" });
    ctx.text_centered(Face::Regular, 32.0, 0, w, h / 2 + 40, &msg);
    ctx.present_screen();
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
        // In progress: saved state and not finished, newest first.
        let mut recent: Vec<(u64, usize)> = Vec::new();
        let mut rest: Vec<usize> = Vec::new();
        for (i, b) in books.iter().enumerate() {
            match ctx.state.get(&b.path) {
                Some(s) if s.percent != Some(100) => recent.push((s.opened, i)),
                _ => rest.push(i),
            }
        }
        recent.sort_by_key(|r| std::cmp::Reverse(r.0));
        let recent: Vec<usize> = recent.into_iter().map(|r| r.1).collect();
        let split = recent.len().min(1 + RECENT_MAX);
        rest.extend_from_slice(&recent[split..]);
        rest.sort_by_key(|&i| {
            let b = &books[i];
            (b.author.is_empty(), b.author.to_lowercase(), b.display_title().to_lowercase())
        });
        let mut items = Vec::new();
        if let Some(&first) = recent.first() {
            items.push(Item::Card(first));
            if split > 1 {
                items.push(Item::Label(RECENT_LABEL));
                items.extend(recent[1..split].iter().map(|&i| Item::Book(i)));
            }
        }
        if !rest.is_empty() {
            items.push(Item::Label(ALL_LABEL));
            items.extend(rest.into_iter().map(Item::Book));
        }

        // Paginate by heights; a label never ends a page.
        let avail = ctx.h() - HEADER_H - FOOTER_H;
        let height = |it: &Item| match it {
            Item::Label(_) => LABEL_H,
            Item::Card(_) => CARD_H,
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
        LibraryView { books, items, pages, page: 0, turns: 0, hits: Vec::new(), shown: None, menu: false }
    }

    /// Text at the right end of a book's title line: percent, "Finished" or nothing.
    fn right_text(ctx: &Ctx, e: &Entry) -> Option<String> {
        match ctx.state.get(&e.path)?.percent {
            Some(100) => Some("Finished".to_string()),
            Some(p) => Some(format!("{p}%")),
            None => None,
        }
    }

    fn draw_card(&self, ctx: &mut Ctx, y: i32, e: &Entry) {
        let w = ctx.w();
        let y = y + 10;
        let x = MARGIN + CARD_PAD;
        let inner = (w - 2 * MARGIN - 2 * CARD_PAD) as f32;
        ctx.canvas.round_rect_outline(MARGIN, y, w - 2 * MARGIN, CARD_BOX_H, 3, RADIUS, BLACK);
        ctx.text(Face::Regular, 28.0, x as f32, y + 56, "CONTINUE READING");
        let title = ctx.truncate(Face::Bold, 44.0, &e.display_title(), inner);
        ctx.text(Face::Bold, 44.0, x as f32, y + 138, &title);
        if !e.author.is_empty() {
            let author = ctx.truncate(Face::Regular, 32.0, &e.author, inner);
            ctx.text(Face::Regular, 32.0, x as f32, y + 186, &author);
        }
        if let Some(p) = ctx.state.get(&e.path).and_then(|s| s.percent) {
            let pct = format!("{p}%");
            let pw = ctx.fonts.text_width(Face::Regular, 32.0, &pct).ceil() as i32;
            let bar_w = (inner as i32) - pw - 24;
            let by = y + 226;
            ctx.progress_bar(x, by, bar_w, 30, p as u32);
            ctx.text(Face::Regular, 32.0, (x + bar_w + 24) as f32, by + 25, &pct);
        }
    }

    fn render(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let w = ctx.w();
        let st = ctx.status();
        if !self.menu {
            let base = EXIT_Y + EXIT_H / 2 + (ctx.fonts.ascent(Face::Bold, 44.0) * 0.35) as i32;
            ctx.text(Face::Bold, 44.0, MARGIN as f32, base, "Library");
            ctx.icon_button(menu::icon_rect(w), Icon::Menu);
            menu::draw_status(ctx, Kind::Library, false, &st);
            ctx.canvas.hline(MARGIN, HEADER_H - 6, w - 2 * MARGIN, 2, BLACK);
        }
        self.draw_body(ctx);
        // The panel is drawn last so it covers the top of the list.
        if self.menu {
            menu::draw(ctx, Kind::Library, "", "", "", &st);
        }
        self.shown = Some(st);
    }

    fn draw_body(&mut self, ctx: &mut Ctx) {
        let (w, h) = (ctx.w(), ctx.h());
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
                    ctx.text(Face::Regular, 28.0, MARGIN as f32, y + 38, s);
                    y += LABEL_H;
                }
                Item::Card(i) => {
                    let e = self.books[*i].clone();
                    self.draw_card(ctx, y, &e);
                    self.hits.push((y, y + CARD_H, *i));
                    y += CARD_H;
                }
                Item::Book(i) => {
                    let e = &self.books[*i];
                    let right = Self::right_text(ctx, e);
                    let rw = right.as_ref().map_or(0.0, |r| ctx.fonts.text_width(Face::Regular, PCT_PX, r));
                    let title_w = if right.is_some() { max_w - rw - 30.0 } else { max_w };
                    let title = ctx.truncate(Face::Bold, 38.0, &e.display_title(), title_w);
                    ctx.text(Face::Bold, 38.0, MARGIN as f32, y + 64, &title);
                    if let Some(r) = &right {
                        ctx.text(Face::Regular, PCT_PX, (w - MARGIN) as f32 - rw, y + 64, r);
                    }
                    if !e.author.is_empty() {
                        let author = ctx.truncate(Face::Regular, 30.0, &e.author, max_w);
                        ctx.text(Face::Regular, 30.0, MARGIN as f32, y + 112, &author);
                    }
                    ctx.dashed_rule(MARGIN, y + ROW_H - 4, w - 2 * MARGIN);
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

    fn set_menu(&mut self, ctx: &mut Ctx, on: bool) {
        self.menu = on;
        self.render(ctx);
        let r = menu::Layout::new(ctx, Kind::Library).rect();
        ctx.present(r, Refresh::Page);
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
        self.menu = false;
        self.render(ctx);
        ctx.present_screen();
    }

    fn tick(&mut self, ctx: &mut Ctx) -> bool {
        let st = ctx.status();
        if self.shown.as_ref() == Some(&st) {
            return false;
        }
        let a = menu::draw_status(ctx, Kind::Library, self.menu, &st);
        self.shown = Some(st);
        ctx.present(a, Refresh::Page);
        true
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tick | Event::PowerDown | Event::Power | Event::PowerHold | Event::CoverClosed | Event::CoverOpened | Event::LongPress { .. } => Action::None,
            Event::SwipeLeft | Event::SwipeUp | Event::SwipeRight | Event::SwipeDown if self.menu => {
                self.set_menu(ctx, false);
                Action::None
            }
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
                if self.menu {
                    let lay = menu::Layout::new(ctx, Kind::Library);
                    let buttons = menu::library_buttons(ctx.wifi_available);
                    return match menu::hit_test(&lay, x, y, menu::levels(ctx)) {
                        Hit::Power => {
                            menu::toggle_backlight(ctx, Kind::Library);
                            Action::None
                        }
                        Hit::Flush => {
                            ctx.present_all(Refresh::Full);
                            Action::None
                        }
                        Hit::Light(l) => {
                            menu::set_level(ctx, Kind::Library, false, l);
                            Action::None
                        }
                        Hit::Warm(l) => {
                            menu::set_level(ctx, Kind::Library, true, l);
                            Action::None
                        }
                        Hit::Button(i) => buttons.get(i).map_or(Action::None, |b| b.action()),
                        Hit::Close | Hit::Outside => {
                            self.set_menu(ctx, false);
                            Action::None
                        }
                        Hit::Inside | Hit::GoToMark => Action::None,
                    };
                }
                if hit(menu::icon_rect(ctx.w()), x, y) {
                    self.set_menu(ctx, true);
                    return Action::None;
                }
                if y >= ctx.h() - FOOTER_H {
                    if x < ctx.w() / 2 {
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
