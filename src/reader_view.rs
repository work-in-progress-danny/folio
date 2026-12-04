//! The reader: full-screen text, footer, tap-to-toggle overlay.

use crate::display::{Rect, Refresh};
use crate::contents_view::ContentsView;
use crate::epub::{self, Epub};
use crate::gfx::Face;
use crate::input::Event;
use crate::state::Pos;
use crate::text::{self, Page, Params};
use crate::ui::*;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

const TOP: i32 = 70;
const FOOTER_H: i32 = 110;
const FOOTER_PX: f32 = 28.0;
const OVERLAY_H: i32 = 196;
/// Half-width of the footer clock's area (the clock is centred).
const CLOCK_HALF: i32 = 90;
const BUTTON_GAP: i32 = 20;

pub struct ReaderView {
    epub: Epub,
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
    /// Status line as last drawn in the overlay bar.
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
        let mut v = ReaderView { epub, key: key.clone(), params, laid_font, chapters: vec![None; n], anchors: vec![None; n], before, ch: 0, page: 0, overlay: false, turns: 0, shown_status: None, shown_clock: None };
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

    fn params(ctx: &Ctx) -> Params {
        Params {
            width: (ctx.w() - 2 * MARGIN) as f32,
            body_h: ctx.h() - TOP - FOOTER_H,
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
            ctx.state.set(&self.key, Pos { spine: self.ch, block: p.start.0, word: p.start.1 });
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

    fn overlay_rect(&self, ctx: &Ctx) -> Rect {
        Rect { x: 0, y: 0, w: ctx.canvas.w, h: OVERLAY_H as u32 }
    }

    /// Overlay buttons, left to right: Library, Contents, Aa, Exit.
    fn buttons(&self, ctx: &Ctx) -> [(i32, i32, i32, i32); 4] {
        let bw = (ctx.w() - 2 * MARGIN - 3 * BUTTON_GAP) / 4;
        std::array::from_fn(|i| (MARGIN + i as i32 * (bw + BUTTON_GAP), 30, bw, 100))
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
        let (w, h) = (ctx.w(), ctx.h());
        let pages = self.pages(ctx, self.ch);
        if let Some(page) = pages.get(self.page) {
            for l in &page.lines {
                let face0 = l.runs.first().map(|r| r.0).unwrap_or(Face::Regular);
                let base = TOP + l.y + (l.h as f32 - l.px) as i32 / 2 + ctx.fonts.ascent(face0, l.px) as i32;
                let mut x = (MARGIN as f32) + l.x;
                for (face, s) in &l.runs {
                    x += ctx.text(*face, l.px, x, base, s);
                }
            }
        }

        // Footer: chapter (or book) title at left, percent at right.
        let pct = format!("{}%", self.percent());
        let pw = ctx.fonts.text_width(Face::Regular, FOOTER_PX, &pct);
        let title = self.current_entry(ctx).map(|i| self.epub.toc[i].title.clone()).filter(|t| !t.is_empty());
        let title = title.unwrap_or_else(|| self.epub.title.clone());
        let mut title_max = (w - 2 * MARGIN) as f32 - pw - 40.0;
        let clock_on = ctx.settings.footer_clock;
        if clock_on {
            title_max = title_max.min((w / 2 - CLOCK_HALF - 20 - MARGIN) as f32);
        }
        let title = ctx.truncate(Face::Regular, FOOTER_PX, &title, title_max);
        let base = h - 45;
        ctx.text(Face::Regular, FOOTER_PX, MARGIN as f32, base, &title);
        ctx.text(Face::Regular, FOOTER_PX, (w - MARGIN) as f32 - pw, base, &pct);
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

    /// Area of the overlay bar holding the status line (below the buttons).
    fn status_area(ctx: &Ctx) -> Rect {
        Rect { x: (ctx.w() / 2 - 200) as u32, y: (OVERLAY_H - 52) as u32, w: 400, h: 44 }
    }

    /// Draw the status centred in its area (does not clear or present).
    fn draw_overlay_status(&mut self, ctx: &mut Ctx, st: Status) {
        let a = Self::status_area(ctx);
        let x = a.x as i32 + (a.w as i32 - ctx.status_width(&st)) / 2;
        ctx.draw_status(&st, x, OVERLAY_H - 20);
        self.shown_status = Some(st);
    }

    fn clock_area(ctx: &Ctx) -> Rect {
        Rect { x: (ctx.w() / 2 - CLOCK_HALF) as u32, y: (ctx.h() - 45 - 30) as u32, w: (2 * CLOCK_HALF) as u32, h: 44 }
    }

    fn draw_clock(&self, ctx: &mut Ctx, text: &str) {
        let w = ctx.w();
        let base = ctx.h() - 45;
        ctx.text_centered(Face::Regular, FOOTER_PX, 0, w, base, text);
    }

    fn draw_overlay(&mut self, ctx: &mut Ctx) {
        let w = ctx.w();
        ctx.canvas.fill_rect(0, 0, w, OVERLAY_H, WHITE);
        ctx.canvas.hline(0, OVERLAY_H - 4, w, 4, BLACK);
        let exit = ctx.exit_label();
        for (r, label) in self.buttons(ctx).into_iter().zip(["Library", "Contents", "Aa", exit]) {
            ctx.button(r, label);
        }
        let st = ctx.status();
        self.draw_overlay_status(ctx, st);
    }

    fn turn(&mut self, ctx: &mut Ctx, forward: bool) {
        self.overlay = false;
        if !self.step(ctx, forward) {
            return;
        }
        self.turns += 1;
        self.render(ctx);
        ctx.present_all(if self.turns % FULL_EVERY == 0 { Refresh::Full } else { Refresh::Page });
        self.save(ctx);
    }

    fn set_overlay(&mut self, ctx: &mut Ctx, on: bool) {
        self.overlay = on;
        self.render(ctx);
        let r = self.overlay_rect(ctx);
        ctx.present(r, Refresh::Page);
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
                let a = Self::status_area(ctx);
                ctx.canvas.fill_rect(a.x as i32, a.y as i32, a.w as i32, a.h as i32, WHITE);
                self.draw_overlay_status(ctx, st);
                ctx.present(a, Refresh::Page);
                did = true;
            }
        }
        if ctx.settings.footer_clock {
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

    fn sleep_info(&self) -> Option<(String, String)> {
        let title = if self.epub.title.trim().is_empty() {
            Path::new(&self.key).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            self.epub.title.clone()
        };
        Some((title, self.epub.author.clone()))
    }

    fn goto(&mut self, ctx: &mut Ctx, entry: usize) {
        self.overlay = false;
        self.goto_entry(ctx, entry);
        self.enter(ctx);
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        self.overlay = false;
        let p = Self::params(ctx);
        let q = &self.params;
        if p.body_px != q.body_px || p.line_ratio != q.line_ratio || self.laid_font != ctx.fonts.active_name() {
            self.relayout(ctx);
            self.save(ctx);
        }
        self.enter(ctx);
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tick | Event::Power | Event::CoverClosed | Event::CoverOpened => Action::None,
            Event::SwipeLeft => {
                self.turn(ctx, true);
                Action::None
            }
            Event::SwipeRight => {
                self.turn(ctx, false);
                Action::None
            }
            Event::SwipeUp | Event::SwipeDown => Action::None,
            Event::Tap { x, y } => {
                if DEBUG_TAPS {
                    ctx.debug_tap(x, y);
                }
                if self.overlay {
                    let [library, contents, aa, exit] = self.buttons(ctx);
                    if hit(library, x, y) {
                        return Action::ToLibrary;
                    }
                    if hit(contents, x, y) {
                        let current = self.current_entry(ctx);
                        let entries = self.epub.toc.iter().map(|e| (e.title.clone(), e.depth)).collect();
                        return Action::OpenContents(ContentsView::new(self.epub.title.clone(), entries, current));
                    }
                    if hit(aa, x, y) {
                        return Action::OpenSettings;
                    }
                    if hit(exit, x, y) {
                        return Action::Exit;
                    }
                    self.set_overlay(ctx, false);
                } else if y < OVERLAY_H {
                    self.set_overlay(ctx, true);
                } else {
                    let fwd = x >= ctx.w() / 3;
                    self.turn(ctx, fwd);
                }
                Action::None
            }
        }
    }
}
