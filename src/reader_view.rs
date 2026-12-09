//! The reader: full-screen text, footer, tap-to-toggle menu panel.

use crate::display::{Rect, Refresh};
use crate::ascii_cover;
use crate::contents_view::ContentsView;
use crate::cover_view::CoverView;
use crate::epub::{self, Epub};
use crate::gfx::Face;
use crate::input::Event;
use crate::menu::{self, Hit, Kind};
use crate::state::Pos;
use crate::text::{self, Page, Params};
use crate::ui::*;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

/// Reading page margins (the shared `MARGIN` stays for the other screens).
const TOP: i32 = 42;
const SIDE: i32 = menu::READER_MARGIN;
/// Bottom margin without and with the footer clock.
const BOTTOM: i32 = 28;
const BOTTOM_CLOCK: i32 = 64;
const FOOTER_PX: f32 = 28.0;
/// Taps in the top this many pixels open the menu (not the menu's own height).
const OVERLAY_H: i32 = 196;
/// Half-width of the footer clock's area (the clock is centred).
const CLOCK_HALF: i32 = 90;
/// Gray of the box drawn behind the marked word: light enough that the black text stays
/// readable, dark enough to show on e-ink.
const MARK_GRAY: u8 = 184;

const TITLE_SEP: &str = " \u{b7} ";

/// "page P of N" (capitalised when it stands alone) for 0-based page `page` of `n`.
fn page_part(page: usize, n: usize) -> String {
    format!("page {} of {}", page + 1, n.max(1))
}

/// "<title> \u{b7} page P of N", or "Page P of N" without a title.
fn join_line(title: Option<&str>, page: &str) -> String {
    match title {
        Some(t) => format!("{t}{TITLE_SEP}{page}"),
        None => {
            let mut c = page.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

pub struct ReaderView {
    epub: Epub,
    /// The book's chosen cover (style, variation); None = automatic.
    cover_choice: Option<crate::covers::Choice>,
    /// The marked word of this book (spine, block, word), if any.
    mark: Option<Pos>,
    key: String,
    params: Params,
    /// Family the chapters were laid out with.
    laid_font: String,
    chapters: Vec<Option<Rc<Vec<Page>>>>,
    /// Element id -> block index, per loaded chapter (same indexing as `chapters`).
    anchors: Vec<Option<Rc<HashMap<String, usize>>>>,
    /// Bytes of spine items before each index, plus the total at the end.
    before: Vec<u64>,
    ch: usize,
    page: usize,
    overlay: bool,
    turns: u32,
    /// Status line as last drawn in the menu panel.
    shown_status: Option<Status>,
    /// Footer clock text as last drawn (only with the `footer_clock` setting).
    shown_clock: Option<String>,
}

impl ReaderView {
    pub fn open(path: &Path, ctx: &mut Ctx) -> Result<ReaderView, String> {
        let mut epub = Epub::open(path)?;
        epub.load_toc();
        let key = path.to_string_lossy().into_owned();
        let n = epub.spine.len();
        let mut before = vec![0u64];
        for s in &epub.spine {
            before.push(before.last().unwrap() + s.size.max(1));
        }
        let params = Self::params(ctx);
        let laid_font = ctx.fonts.active_name().to_string();
        let mut v = ReaderView { epub, key: key.clone(), params, laid_font, chapters: vec![None; n], anchors: vec![None; n], before, ch: 0, page: 0, overlay: false, turns: 0, shown_status: None, shown_clock: None, cover_choice: ctx.covers.get(&key), mark: ctx.marks.get(&key) };
        let saved = ctx.state.get(&key).map(|s| s.pos);
        let start = saved.map(|p| p.spine.min(n - 1)).unwrap_or(0);
        // First non-empty chapter at or after the saved one, else the last one before it.
        let found = (start..n).chain((0..start).rev()).find(|&i| !v.pages(ctx, i).is_empty());
        let Some(ch) = found else { return Err("This book has no readable text".into()) };
        v.ch = ch;
        if let Some(p) = saved.filter(|p| p.spine == ch) {
            v.page = text::find_page(&v.pages(ctx, ch), p.block, p.word);
        }
        v.save(ctx);
        Ok(v)
    }

    fn bottom(ctx: &Ctx) -> i32 {
        if ctx.settings.footer_clock {
            BOTTOM_CLOCK
        } else {
            BOTTOM
        }
    }

    fn params(ctx: &Ctx) -> Params {
        Params {
            width: (ctx.w() - 2 * SIDE) as f32,
            body_h: ctx.h() - TOP - Self::bottom(ctx),
            body_px: ctx.settings.size as f32,
            line_ratio: ctx.settings.line_ratio(),
        }
    }

    /// Re-lay out after a font, size or spacing change, keeping the reading position
    /// (spine, block, word) of the top of the current page.
    fn relayout(&mut self, ctx: &mut Ctx) {
        let pos = self.pages(ctx, self.ch).get(self.page).map(|p| p.start);
        let t = std::time::Instant::now();
        self.params = Self::params(ctx);
        self.laid_font = ctx.fonts.active_name().to_string();
        self.chapters = vec![None; self.chapters.len()];
        self.anchors = vec![None; self.chapters.len()];
        let pages = self.pages(ctx, self.ch);
        self.page = match pos {
            Some((block, word)) => text::find_page(&pages, block, word),
            None => 0,
        };
        log!("relayout chapter {} -> page {}/{} in {} ms", self.ch, self.page + 1, pages.len(), t.elapsed().as_millis());
    }

    fn pages(&mut self, ctx: &Ctx, idx: usize) -> Rc<Vec<Page>> {
        if let Some(p) = &self.chapters[idx] {
            return p.clone();
        }
        let conv = self.epub.chapter(idx).unwrap_or_else(|e| {
            log!("chapter {idx}: {e}");
            epub::error_chapter(&e)
        });
        let pages = Rc::new(text::paginate_chapter(&ctx.fonts, &self.params, &conv.blocks));
        log!("chapter {idx}: {} blocks, {} pages", conv.blocks.len(), pages.len());
        self.chapters[idx] = Some(pages.clone());
        self.anchors[idx] = Some(Rc::new(conv.anchors));
        pages
    }

    fn save(&mut self, ctx: &mut Ctx) {
        let pages = self.pages(ctx, self.ch);
        if let Some(p) = pages.get(self.page) {
            let percent = self.stored_percent(ctx);
            ctx.state.set(&self.key, Pos { spine: self.ch, block: p.start.0, word: p.start.1 }, percent);
        }
    }

    /// Progress to store: 100 only on the very last page of the book, else `percent()` up to 99.
    fn stored_percent(&mut self, ctx: &Ctx) -> u8 {
        let on_last = self.page + 1 >= self.pages(ctx, self.ch).len()
            && (self.ch + 1..self.chapters.len()).all(|i| self.pages(ctx, i).is_empty());
        if on_last {
            100
        } else {
            self.percent().min(99) as u8
        }
    }

    /// Move one page forward or back, skipping empty chapters. False at the book's ends.
    fn step(&mut self, ctx: &Ctx, forward: bool) -> bool {
        let pages = self.pages(ctx, self.ch);
        if forward {
            if self.page + 1 < pages.len() {
                self.page += 1;
                return true;
            }
            for i in self.ch + 1..self.chapters.len() {
                if !self.pages(ctx, i).is_empty() {
                    self.ch = i;
                    self.page = 0;
                    return true;
                }
            }
        } else {
            if self.page > 0 {
                self.page -= 1;
                return true;
            }
            for i in (0..self.ch).rev() {
                let p = self.pages(ctx, i);
                if !p.is_empty() {
                    self.ch = i;
                    self.page = p.len() - 1;
                    return true;
                }
            }
        }
        false
    }

    fn percent(&self) -> u32 {
        let n = self.chapters[self.ch].as_ref().map(|p| p.len()).unwrap_or(1).max(1);
        let size = (self.before[self.ch + 1] - self.before[self.ch]) as f64;
        let done = self.before[self.ch] as f64 + size * (self.page + 1) as f64 / n as f64;
        ((done / *self.before.last().unwrap() as f64) * 100.0).round().min(100.0) as u32
    }

    /// Index of the table-of-contents entry containing the current position: the last entry
    /// (reading order) that starts at or before the end of the current page.
    fn current_entry(&mut self, ctx: &Ctx) -> Option<usize> {
        let pages = self.pages(ctx, self.ch);
        let end_block = match pages.get(self.page + 1) {
            Some(n) if n.start.1 > 0 => n.start.0,
            Some(n) => n.start.0.saturating_sub(1),
            None => usize::MAX,
        };
        let anchors = self.anchors[self.ch].clone()?;
        let mut best: Option<((usize, usize), usize)> = None;
        for (i, e) in self.epub.toc.iter().enumerate() {
            let pos = match e.spine.cmp(&self.ch) {
                std::cmp::Ordering::Less => (e.spine, 0),
                std::cmp::Ordering::Equal => {
                    let b = e.frag.as_ref().and_then(|f| anchors.get(f)).copied().unwrap_or(0);
                    if b > end_block {
                        continue;
                    }
                    (e.spine, b)
                }
                std::cmp::Ordering::Greater => break,
            };
            if best.is_none_or(|(p, _)| pos >= p) {
                best = Some((pos, i));
            }
        }
        best.map(|b| b.1)
    }

    /// Jump to a table-of-contents entry: the page holding its fragment's block, or the
    /// first page of its spine item.
    fn goto_entry(&mut self, ctx: &mut Ctx, i: usize) {
        let Some(e) = self.epub.toc.get(i).cloned() else { return };
        let n = self.chapters.len();
        let found = (e.spine..n).chain((0..e.spine).rev()).find(|&k| !self.pages(ctx, k).is_empty());
        let Some(ch) = found else { return };
        let pages = self.pages(ctx, ch);
        let block = if ch == e.spine {
            let anchors = self.anchors[ch].clone();
            e.frag.as_ref().and_then(|f| anchors.as_ref().and_then(|a| a.get(f))).copied()
        } else {
            None
        };
        self.ch = ch;
        self.page = block.map_or(0, |b| text::find_page(&pages, b, 0));
        self.save(ctx);
    }

    fn render(&mut self, ctx: &mut Ctx) {
        ctx.clear();
        let pages = self.pages(ctx, self.ch);
        if let Some(page) = pages.get(self.page) {
            for l in &page.lines {
                let face0 = l.runs.first().map(|r| r.0).unwrap_or(Face::Regular);
                let base = TOP + l.y + (l.h as f32 - l.px) as i32 / 2 + ctx.fonts.ascent(face0, l.px) as i32;
                if let Some(m) = self.mark.filter(|m| m.spine == self.ch && m.block == l.block && (l.first_word..l.first_word + l.words.len()).contains(&m.word)) {
                    let (x0, x1) = l.words[m.word - l.first_word];
                    let left = SIDE + x0 as i32 - 4;
                    let right = SIDE + x1.ceil() as i32 + 4;
                    ctx.canvas.fill_rect(left, TOP + l.y, right - left, l.h, MARK_GRAY);
                }
                let mut x = (SIDE as f32) + l.x;
                for (face, s) in &l.runs {
                    x += ctx.text(*face, l.px, x, base, s);
                }
            }
        }

        // Footer: only the optional centred clock (title and progress live in the menu).
        let clock_on = ctx.settings.footer_clock;
        self.shown_clock = None;
        if clock_on {
            let c = ctx.clock_text();
            self.draw_clock(ctx, &c);
            self.shown_clock = Some(c);
        }

        if self.overlay {
            self.draw_overlay(ctx);
        }
    }

    fn clock_area(ctx: &Ctx) -> Rect {
        Rect { x: (ctx.w() / 2 - CLOCK_HALF) as u32, y: (ctx.h() - BOTTOM_CLOCK) as u32, w: (2 * CLOCK_HALF) as u32, h: BOTTOM_CLOCK as u32 }
    }

    fn draw_clock(&self, ctx: &mut Ctx, text: &str) {
        let w = ctx.w();
        // Vertically centred in the bottom strip.
        let base = ctx.h() - BOTTOM_CLOCK / 2 + (ctx.fonts.ascent(Face::Regular, FOOTER_PX) * 0.35) as i32;
        ctx.text_centered(Face::Regular, FOOTER_PX, 0, w, base, text);
    }

    /// Title (the file name without a title), author and cover seed of this book.
    fn cover_basis(&self) -> (String, String, u64) {
        let title = if self.epub.title.trim().is_empty() {
            Path::new(&self.key).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            self.epub.title.clone()
        };
        let seed = ascii_cover::seed(&title, &self.epub.author, self.before.last().copied().unwrap_or(0));
        (title, self.epub.author.clone(), seed)
    }

    /// Second header line of the menu: left text "<contents title> \u{b7} page P of N" (title
    /// truncated to fit) and right text "NN% of book".
    fn chapter_line(&mut self, ctx: &Ctx) -> (String, String) {
        let n = self.pages(ctx, self.ch).len();
        let tail = page_part(self.page, n);
        let right = format!("{}% of book", self.percent());
        let title = self.current_entry(ctx).map(|i| self.epub.toc[i].title.clone()).filter(|t| !t.trim().is_empty());
        let rw = ctx.fonts.text_width(Face::Regular, 28.0, &right);
        let room = (ctx.w() - 2 * SIDE) as f32 - rw - 30.0;
        let left = match title {
            None => tail,
            Some(t) => {
                let room = room - ctx.fonts.text_width(Face::Regular, 28.0, &format!("{TITLE_SEP}{tail}"));
                join_line(Some(&ctx.truncate(Face::Regular, 28.0, t.trim(), room)), &tail)
            }
        };
        (left, right)
    }

    fn draw_overlay(&mut self, ctx: &mut Ctx) {
        let (detail, right) = self.chapter_line(ctx);
        let title = if self.epub.title.trim().is_empty() {
            Path::new(&self.key).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            self.epub.title.clone()
        };
        let st = ctx.status();
        menu::draw(ctx, Kind::Reader, &title, &detail, &right, &st);
        let panel = menu::Layout::new(ctx, Kind::Reader).h;
        let (cover, bottom_from) = self.menu_cover(ctx);
        let w = ctx.w();
        ctx.canvas.fill_rect(0, panel, w, cover - panel, WHITE);
        let bottom = menu::LightPanel::new(ctx);
        ctx.canvas.fill_rect(0, bottom_from, w, bottom.y - bottom_from, WHITE);
        bottom.draw(ctx);
        self.shown_status = Some(st);
    }

    fn turn(&mut self, ctx: &mut Ctx, forward: bool) {
        self.overlay = false;
        if !self.step(ctx, forward) {
            return;
        }
        self.turns += 1;
        self.render(ctx);
        ctx.present_all(if self.turns.is_multiple_of(FULL_EVERY) { Refresh::Full } else { Refresh::Page });
        self.save(ctx);
    }

    /// What the open menu covers of the page: the top panel extended down to the bottom of a page
    /// text line that its bottom edge would otherwise cut in half (returns that height), and the
    /// bottom panel extended up to the top of a line that its top edge would cut (returns that y).
    fn menu_cover(&mut self, ctx: &Ctx) -> (i32, i32) {
        let top = menu::Layout::new(ctx, Kind::Reader).h;
        let bottom = menu::LightPanel::new(ctx).y;
        let pages = self.pages(ctx, self.ch);
        let Some(page) = pages.get(self.page) else { return (top, bottom) };
        let lines = || page.lines.iter().map(|l| (TOP + l.y - 2, TOP + l.y + l.h + 2));
        let top_h = lines().find(|&(a, b)| a < top && b > top).map_or(top, |(_, b)| b);
        let bottom_y = lines().find(|&(a, b)| a < bottom && b > bottom).map_or(bottom, |(a, _)| a);
        (top_h, bottom_y)
    }

    /// Open or close the menu on the same page: only the areas the panels cover change, so only
    /// those are refreshed (a whole-screen refresh is slower on the panel).
    fn set_overlay(&mut self, ctx: &mut Ctx, on: bool) {
        self.overlay = on;
        self.render(ctx);
        let (top, bottom) = self.menu_cover(ctx);
        let (w, h) = (ctx.w() as u32, ctx.h());
        ctx.present(Rect { x: 0, y: 0, w, h: top as u32 }, Refresh::Page);
        ctx.present(Rect { x: 0, y: bottom as u32, w, h: (h - bottom) as u32 }, Refresh::Page);
    }

    /// A tap: open or close the menu, press a menu button, or turn the page.
    fn tap(&mut self, x: i32, y: i32, ctx: &mut Ctx) -> Action {
        if DEBUG_TAPS {
            ctx.debug_tap(x, y);
        }
        if self.overlay {
            let lay = menu::Layout::new(ctx, Kind::Reader);
            let panel = menu::LightPanel::new(ctx);
            match menu::reader_hit_test(&lay, &panel, ctx.w(), x, y) {
                Hit::Power => menu::toggle_backlight(ctx, Kind::Reader),
                Hit::LightDown => menu::adjust(ctx, Kind::Reader, false, false),
                Hit::LightUp => menu::adjust(ctx, Kind::Reader, false, true),
                Hit::WarmDown => menu::adjust(ctx, Kind::Reader, true, false),
                Hit::WarmUp => menu::adjust(ctx, Kind::Reader, true, true),
                Hit::Button(0) => return Action::ToLibrary,
                Hit::Button(1) => {
                    let current = self.current_entry(ctx);
                    let entries = self.epub.toc.iter().map(|e| (e.title.clone(), e.depth)).collect();
                    return Action::OpenContents(ContentsView::new(self.epub.title.clone(), entries, current));
                }
                Hit::Button(2) => return Action::OpenSettings,
                Hit::Button(_) => {
                    let (title, author, seed) = self.cover_basis();
                    return Action::OpenCover(CoverView::new(self.key.clone(), title, author, seed, self.cover_choice));
                }
                Hit::Outside | Hit::Close => self.set_overlay(ctx, false),
                Hit::Inside => {}
            }
        } else if y < OVERLAY_H {
            self.set_overlay(ctx, true);
        } else {
            let fwd = x >= ctx.w() / 3;
            self.turn(ctx, fwd);
        }
        Action::None
    }
}

impl View for ReaderView {
    fn enter(&mut self, ctx: &mut Ctx) {
        self.render(ctx);
        ctx.present_all(Refresh::Full);
    }

    fn tick(&mut self, ctx: &mut Ctx) -> bool {
        let mut did = false;
        if self.overlay {
            let st = ctx.status();
            if self.shown_status.as_ref() != Some(&st) {
                let a = menu::draw_status(ctx, Kind::Reader, &st);
                self.shown_status = Some(st);
                ctx.present(a, Refresh::Page);
                did = true;
            }
        }
        // The open menu's bottom panel covers the footer clock; render redraws it on close.
        if ctx.settings.footer_clock && !self.overlay {
            let c = ctx.clock_text();
            if self.shown_clock.as_deref() != Some(c.as_str()) {
                let a = Self::clock_area(ctx);
                ctx.canvas.fill_rect(a.x as i32, a.y as i32, a.w as i32, a.h as i32, WHITE);
                self.draw_clock(ctx, &c);
                self.shown_clock = Some(c);
                ctx.present(a, Refresh::Page);
                did = true;
            }
        }
        did
    }

    fn on_sleep(&mut self, ctx: &mut Ctx) {
        self.save(ctx);
    }

    fn sleep_info(&mut self) -> Option<SleepInfo> {
        let (title, author, seed) = self.cover_basis();
        Some(SleepInfo { title, author, seed, style: self.cover_choice.map(|c| c.style), variation: self.cover_choice.map_or(0, |c| c.variation) })
    }

    fn goto(&mut self, ctx: &mut Ctx, entry: usize) {
        self.overlay = false;
        self.goto_entry(ctx, entry);
        self.enter(ctx);
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        self.overlay = false;
        self.cover_choice = ctx.covers.get(&self.key);
        self.mark = ctx.marks.get(&self.key);
        let p = Self::params(ctx);
        let q = &self.params;
        if p.body_px != q.body_px || p.body_h != q.body_h || p.width != q.width || p.line_ratio != q.line_ratio || self.laid_font != ctx.fonts.active_name() {
            self.relayout(ctx);
            self.save(ctx);
        }
        self.enter(ctx);
    }

    fn wants_long_press(&self) -> bool {
        true
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tick | Event::PowerDown | Event::Power | Event::PowerHold | Event::CoverClosed | Event::CoverOpened => Action::None,
            Event::SwipeLeft => {
                self.turn(ctx, true);
                Action::None
            }
            Event::SwipeRight => {
                self.turn(ctx, false);
                Action::None
            }
            Event::SwipeUp | Event::SwipeDown => {
                if self.overlay {
                    self.set_overlay(ctx, false);
                }
                Action::None
            }
            Event::Tap { x, y } => self.tap(x, y, ctx),
            Event::LongPress { x, y } => {
                let hit = if self.overlay {
                    None
                } else {
                    let pages = self.pages(ctx, self.ch);
                    pages.get(self.page).and_then(|pg| text::word_at(pg, (x - SIDE) as f32, y - TOP))
                };
                let Some((block, word)) = hit else { return self.tap(x, y, ctx) };
                let hit = Pos { spine: self.ch, block, word };
                self.mark = if self.mark == Some(hit) { None } else { Some(hit) };
                ctx.marks.set(&self.key, self.mark);
                self.render(ctx);
                ctx.present_all(Refresh::Page);
                Action::None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_numbers_first_and_last() {
        assert_eq!(page_part(0, 5), "page 1 of 5");
        assert_eq!(page_part(4, 5), "page 5 of 5");
    }

    #[test]
    fn line_with_and_without_title() {
        assert_eq!(join_line(Some("The Arrival"), &page_part(2, 5)), "The Arrival \u{b7} page 3 of 5");
        assert_eq!(join_line(None, &page_part(0, 1)), "Page 1 of 1");
    }
}
