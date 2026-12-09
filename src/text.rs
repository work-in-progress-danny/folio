//! Layout and pagination of styled blocks.

use crate::doc::{Block, BlockKind, Span};
use crate::gfx::Face;

pub trait Measure {
    fn width(&self, face: Face, px: f32, s: &str) -> f32;
}

#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Text column width in pixels.
    pub width: f32,
    /// Body area height in pixels.
    pub body_h: i32,
    pub body_px: f32,
    pub line_ratio: f32,
}

/// One laid-out line. `y` is relative to the top of the body area.
#[derive(Clone, Debug, PartialEq)]
pub struct PLine {
    pub x: f32,
    pub y: i32,
    pub h: i32,
    pub px: f32,
    pub runs: Vec<(Face, String)>,
    /// Block index of the line.
    pub block: usize,
    /// Index within the block of the line's first word.
    pub first_word: usize,
    /// (x0, x1) of each word on the line, in the same space as `x` (column-relative, including
    /// the indent and any list prefix). Entry `i` is word `first_word + i`. A word broken by
    /// characters across lines has one entry on each line, as that line's first entry. A list
    /// prefix is not a word; scene-break lines have none.
    pub words: Vec<(f32, f32)>,
}

#[derive(Clone, Debug)]
pub struct Page {
    /// (block index, word index within block) of the first thing on the page.
    pub start: (usize, usize),
    pub lines: Vec<PLine>,
}

struct Word {
    pieces: Vec<(Face, String)>,
    /// Face of the space following the word.
    space: Face,
    /// A hard line break follows.
    brk: bool,
}

fn push_run(runs: &mut Vec<(Face, String)>, face: Face, s: &str) {
    match runs.last_mut() {
        Some((f, t)) if *f == face => t.push_str(s),
        _ => runs.push((face, s.to_string())),
    }
}

fn words_of(spans: &[Span], force_bold: bool) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let mut cur: Option<Word> = None;
    for sp in spans {
        let face = Face::of(sp.italic, sp.bold || force_bold);
        let text = sp.text.as_str();
        // Text between separators is appended to the current word as one slice.
        let flush = |cur: &mut Option<Word>, seg: &str| {
            if !seg.is_empty() {
                let w = cur.get_or_insert_with(|| Word { pieces: Vec::new(), space: face, brk: false });
                push_run(&mut w.pieces, face, seg);
            }
        };
        let mut start = 0;
        for (i, c) in text.char_indices() {
            if c != '\n' && c != ' ' {
                continue;
            }
            flush(&mut cur, &text[start..i]);
            start = i + 1;
            if c == '\n' {
                match cur.take() {
                    Some(mut w) => {
                        w.brk = true;
                        w.space = face;
                        words.push(w);
                    }
                    None => {
                        if let Some(l) = words.last_mut() {
                            l.brk = true;
                        }
                    }
                }
            } else if let Some(mut w) = cur.take() {
                w.space = face;
                words.push(w);
            }
        }
        flush(&mut cur, &text[start..]);
    }
    if let Some(w) = cur {
        words.push(w);
    }
    words
}

struct WrapIn<'a> {
    m: &'a dyn Measure,
    px: f32,
    width: f32,
    first_x: f32,
    rest_x: f32,
    right: f32,
    prefix: Option<(Face, &'a str)>,
}

struct WLine {
    x: f32,
    runs: Vec<(Face, String)>,
    first_word: usize,
    words: Vec<(f32, f32)>,
}

fn wrap(w: &WrapIn, words: &[Word]) -> Vec<WLine> {
    let mut lines: Vec<WLine> = Vec::new();
    let new_line = |first: bool, first_word: usize| -> (WLine, f32) {
        let mut l = WLine { x: if first { w.first_x } else { w.rest_x }, runs: Vec::new(), first_word, words: Vec::new() };
        let mut used = 0.0;
        if first {
            if let Some((f, s)) = w.prefix {
                push_run(&mut l.runs, f, s);
                used = w.m.width(f, w.px, s);
            }
        }
        (l, used)
    };
    let (mut cur, mut used) = new_line(true, 0);
    let mut nwords = 0; // words on the current line
    let mut prev_space = Face::Regular;
    // Width of " " per face, measured on first use.
    let mut space_w: [Option<f32>; 4] = [None; 4];
    let mut space = |f: Face| -> f32 {
        let i = match f {
            Face::Regular => 0,
            Face::Italic => 1,
            Face::Bold => 2,
            Face::BoldItalic => 3,
            Face::Sample(_) => return w.m.width(f, w.px, " "),
        };
        *space_w[i].get_or_insert_with(|| w.m.width(f, w.px, " "))
    };
    for (wi, word) in words.iter().enumerate() {
        let ww: f32 = word.pieces.iter().map(|(f, s)| w.m.width(*f, w.px, s)).sum();
        let avail = w.width - w.right - cur.x;
        let sp = if nwords > 0 { space(prev_space) } else { 0.0 };
        if nwords > 0 && used + sp + ww > avail {
            let (n, u) = new_line(false, wi);
            lines.push(std::mem::replace(&mut cur, n));
            used = u;
            nwords = 0;
        }
        if nwords == 0 {
            cur.first_word = wi;
        }
        let avail = w.width - w.right - cur.x;
        let sp = if nwords > 0 { space(prev_space) } else { 0.0 };
        if used + sp + ww <= avail || ww <= 0.0 {
            if nwords > 0 {
                push_run(&mut cur.runs, prev_space, " ");
                used += sp;
            }
            for (f, s) in &word.pieces {
                push_run(&mut cur.runs, *f, s);
            }
            cur.words.push((cur.x + used, cur.x + used + ww));
            used += ww;
            nwords += 1;
        } else {
            // A word wider than the line: break it by characters. `seg` is where the part of the
            // word on the current line starts.
            let mut seg: Option<f32> = None;
            for (f, s) in &word.pieces {
                for c in s.chars() {
                    let mut b = [0u8; 4];
                    let cs = c.encode_utf8(&mut b);
                    let cw = w.m.width(*f, w.px, cs);
                    if used + cw > w.width - w.right - cur.x && !(cur.runs.is_empty() || (nwords == 0 && used == 0.0)) {
                        if let Some(x0) = seg.take() {
                            cur.words.push((x0, cur.x + used));
                        }
                        let (n, u) = new_line(false, wi);
                        lines.push(std::mem::replace(&mut cur, n));
                        used = u;
                    }
                    seg.get_or_insert(cur.x + used);
                    push_run(&mut cur.runs, *f, cs);
                    used += cw;
                }
            }
            if let Some(x0) = seg {
                cur.words.push((x0, cur.x + used));
            }
            nwords += 1;
        }
        prev_space = word.space;
        if word.brk {
            let (n, u) = new_line(false, wi + 1);
            lines.push(std::mem::replace(&mut cur, n));
            used = u;
            nwords = 0;
        }
    }
    if !cur.runs.is_empty() {
        lines.push(cur);
    }
    lines
}

struct Item {
    line: PLine,
    block: usize,
    word: usize,
    before: i32,
    after: i32,
    keep: bool,
}

fn layout_block(m: &dyn Measure, p: &Params, bi: usize, blocks: &[Block], out: &mut Vec<Item>) {
    let b = &blocks[bi];
    let body_lh = (p.body_px * p.line_ratio).round() as i32;
    let em = p.body_px;
    match b.kind {
        BlockKind::SceneBreak => {
            let s = "* * *";
            let wd = m.width(Face::Regular, p.body_px, s);
            out.push(Item {
                line: PLine { x: ((p.width - wd) / 2.0).max(0.0), y: 0, h: body_lh, px: p.body_px, runs: vec![(Face::Regular, s.into())], block: bi, first_word: 0, words: Vec::new() },
                block: bi,
                word: 0,
                before: body_lh,
                after: body_lh,
                keep: false,
            });
        }
        kind => {
            let (px, lh, force_bold, left, right, first_x, prefix, before, after, keep) = match kind {
                BlockKind::Heading(n) => {
                    let px = p.body_px * match n { 1 => 1.5, 2 => 1.3, _ => 1.15 };
                    let before = if n == 1 { body_lh * 3 / 2 } else { body_lh };
                    (px, (px * 1.25).round() as i32, true, 0.0, 0.0, 0.0, None, before, body_lh / 2, true)
                }
                BlockKind::Quote => (p.body_px, body_lh, false, 1.5 * em, 1.5 * em, 1.5 * em, None, 0, 0, false),
                BlockKind::ListItem => {
                    let bw = m.width(Face::Regular, p.body_px, "\u{2022} ");
                    let left = 1.5 * em;
                    (p.body_px, body_lh, false, left, 0.0, (left - bw).max(0.0), Some((Face::Regular, "\u{2022} ")), 0, 0, false)
                }
                _ => {
                    let prev = bi.checked_sub(1).map(|i| blocks[i].kind);
                    let no_indent = matches!(prev, None | Some(BlockKind::Heading(_)) | Some(BlockKind::SceneBreak));
                    (p.body_px, body_lh, false, 0.0, 0.0, if no_indent { 0.0 } else { 1.2 * em }, None, 0, 0, false)
                }
            };
            let words = words_of(&b.spans, force_bold);
            let lines = wrap(
                &WrapIn { m, px, width: p.width, first_x, rest_x: left, right, prefix },
                &words,
            );
            for (i, l) in lines.into_iter().enumerate() {
                out.push(Item {
                    line: PLine { x: l.x, y: 0, h: lh, px, runs: l.runs, block: bi, first_word: l.first_word, words: l.words },
                    block: bi,
                    word: l.first_word,
                    before: if i == 0 { before } else { 0 },
                    after,
                    keep,
                });
            }
        }
    }
}

fn gap(prev: Option<&Item>, it: &Item, first_page: bool) -> i32 {
    match prev {
        Some(p) => p.after.max(it.before),
        None if first_page => it.before,
        None => 0,
    }
}

fn extent(items: &[Item], first_page: bool) -> i32 {
    let mut used = 0;
    for (i, it) in items.iter().enumerate() {
        used += gap(i.checked_sub(1).map(|j| &items[j]), it, first_page) + it.line.h;
    }
    used
}

/// Lay out a whole chapter and split it into pages.
pub fn paginate_chapter(m: &dyn Measure, p: &Params, blocks: &[Block]) -> Vec<Page> {
    let mut items = Vec::new();
    for bi in 0..blocks.len() {
        layout_block(m, p, bi, blocks, &mut items);
    }
    let mut pages: Vec<Vec<Item>> = Vec::new();
    let mut cur: Vec<Item> = Vec::new();
    // Running height of `cur`, equal to `extent(&cur, pages.is_empty())`.
    let mut used = 0;
    for it in items {
        let mut first = pages.is_empty();
        let g = gap(cur.last(), &it, first);
        if !cur.is_empty() && used + g + it.line.h > p.body_h {
            // Keep headings with what follows: carry trailing keep-with-next lines over.
            let k = cur.iter().rev().take_while(|i| i.keep).count();
            let carry = if k < cur.len() { cur.split_off(cur.len() - k) } else { Vec::new() };
            pages.push(std::mem::replace(&mut cur, carry));
            first = false;
            used = extent(&cur, first);
        }
        used += gap(cur.last(), &it, first) + it.line.h;
        cur.push(it);
    }
    if !cur.is_empty() {
        pages.push(cur);
    }
    pages
        .into_iter()
        .enumerate()
        .map(|(pi, items)| {
            let start = (items[0].block, items[0].word);
            let mut y = 0;
            let mut lines = Vec::with_capacity(items.len());
            let mut prev_after: Option<i32> = None;
            for it in items {
                y += match prev_after {
                    Some(a) => a.max(it.before),
                    None if pi == 0 => it.before,
                    None => 0,
                };
                prev_after = Some(it.after);
                let mut l = it.line;
                l.y = y;
                y += l.h;
                lines.push(l);
            }
            Page { start, lines }
        })
        .collect()
}

/// Index of the page containing the reading position (block, word).
pub fn find_page(pages: &[Page], block: usize, word: usize) -> usize {
    pages.iter().rposition(|p| p.start <= (block, word)).unwrap_or(0)
}

/// Word (block, word) under column-relative point (x, y) on a page, if any. `y` is relative to
/// the top of the body area, like `PLine::y`. A line is hit within 12 px of its first and last
/// word; within it the word containing `x`, else the nearest one, is returned.
pub fn word_at(page: &Page, x: f32, y: i32) -> Option<(usize, usize)> {
    const SLOP: f32 = 12.0;
    let l = page.lines.iter().find(|l| l.y <= y && y < l.y + l.h)?;
    let (first, last) = (l.words.first()?, l.words.last()?);
    if x < first.0 - SLOP || x > last.1 + SLOP {
        return None;
    }
    let dist = |&(x0, x1): &(f32, f32)| if x < x0 { x0 - x } else if x > x1 { x - x1 } else { 0.0 };
    let (i, _) = l.words.iter().enumerate().min_by(|a, b| dist(a.1).total_cmp(&dist(b.1)))?;
    Some((l.block, l.first_word + i))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct M;
    impl Measure for M {
        fn width(&self, _: Face, _: f32, s: &str) -> f32 {
            s.chars().count() as f32 * 10.0
        }
    }

    fn sp(t: &str, i: bool, b: bool) -> Span {
        Span { text: t.into(), italic: i, bold: b }
    }

    fn para(spans: Vec<Span>) -> Block {
        Block { kind: BlockKind::Para, spans }
    }

    fn params(width: f32, body_h: i32) -> Params {
        Params { width, body_h, body_px: 10.0, line_ratio: 1.5 }
    }

    fn text(l: &PLine) -> String {
        l.runs.iter().map(|r| r.1.as_str()).collect()
    }

    #[test]
    fn wraps_mixed_styles_and_keeps_split_words_together() {
        // First para: no indent (first block). Width 70 = 7 chars.
        let b = vec![para(vec![sp("aaa ", false, false), sp("bbb", true, false), sp(" un", false, false), sp("be", true, false), sp("lievable", false, false)])];
        let pages = paginate_chapter(&M, &params(70.0, 1000), &b);
        let lines = &pages[0].lines;
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0].runs, vec![(Face::Regular, "aaa ".to_string()), (Face::Italic, "bbb".to_string())]);
        assert_eq!(text(&lines[1]), "unbelie"); // 12-char word is broken by characters
        assert_eq!(text(&lines[2]), "vable");
        assert_eq!(lines[1].runs[1].0, Face::Italic);
    }

    #[test]
    fn indents_hard_breaks_and_scene_breaks() {
        let b = vec![
            para(vec![sp("one", false, false)]),
            para(vec![sp("two\nthree", false, false)]),
            Block { kind: BlockKind::SceneBreak, spans: vec![] },
            para(vec![sp("four", false, false)]),
        ];
        let pages = paginate_chapter(&M, &params(200.0, 1000), &b);
        let l = &pages[0].lines;
        assert_eq!(l[0].x, 0.0); // first block of chapter
        assert_eq!(l[1].x, 12.0); // 1.2em indent
        assert_eq!(text(&l[2]), "three");
        assert_eq!(l[2].x, 0.0);
        assert_eq!(text(&l[3]), "* * *");
        assert_eq!(l[3].x, 75.0); // centred
        assert_eq!(l[4].x, 0.0); // after a scene break
        assert!(l[3].y - (l[2].y + l[2].h) == 15 && l[4].y - (l[3].y + l[3].h) == 15, "blank line above and below");
    }

    #[test]
    fn heading_is_kept_with_next_line() {
        // Width 100 = 5 one-letter words per line; body_h 90 = 6 body lines of 15px.
        let mk = |n: usize| para(vec![sp(&vec!["w"; n].join(" "), false, false)]);
        let head = Block { kind: BlockKind::Heading(2), spans: vec![sp("Title", false, false)] };
        // 45 words = 9 lines: 6 on page 1, 3 on page 2. The heading (15 gap + 16) still fits on
        // page 2 (76 <= 90) but the next paragraph line (+15) does not, so it must move on.
        let blocks = vec![mk(45), head, mk(10)];
        let pages = paginate_chapter(&M, &params(100.0, 90), &blocks);
        assert_eq!(pages.len(), 3);
        assert_eq!(pages[1].lines.len(), 3, "heading must not stay on page 2");
        assert_eq!(text(&pages[2].lines[0]), "Title");
        assert_eq!(pages[2].lines[0].runs[0].0, Face::Bold);
        assert_eq!(pages[2].lines[0].y, 0, "no leading gap at the top of a later page");
        assert_eq!(pages[2].start, (1, 0));
        for (i, pg) in pages.iter().enumerate() {
            assert_eq!(find_page(&pages, pg.start.0, pg.start.1), i);
        }
        // Without a following block the heading has nothing to keep with and stays put.
        let pages = paginate_chapter(&M, &params(100.0, 90), &blocks[..2]);
        assert_eq!(pages.len(), 2);
        assert_eq!(text(pages[1].lines.last().unwrap()), "Title");
    }

    #[test]
    fn list_items_hang() {
        let b = vec![Block { kind: BlockKind::ListItem, spans: vec![sp("aaa bbb ccc ddd", false, false)] }];
        let pages = paginate_chapter(&M, &params(150.0, 1000), &b);
        let l = &pages[0].lines;
        assert!(text(&l[0]).starts_with("\u{2022} aaa"));
        assert_eq!(l[0].x, 0.0); // bullet is wider than the 1.5em hang in this fake metric
        assert_eq!(l[1].x, 15.0);
    }

    #[test]
    fn word_extents_increase_and_align_with_first_word() {
        // Width 70 = 7 chars; "aa bb cc dd ee ff": lines "aa bb", "cc dd", "ee ff".
        let b = vec![para(vec![sp("aa bb cc dd ee ff", false, false)])];
        let pages = paginate_chapter(&M, &params(70.0, 1000), &b);
        let l = &pages[0].lines;
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].words, vec![(0.0, 20.0), (30.0, 50.0)]);
        assert_eq!(l[1].first_word, 2);
        assert_eq!(l[2].first_word, 4);
        assert_eq!(l[2].words, vec![(0.0, 20.0), (30.0, 50.0)]);
        for ln in l {
            assert_eq!(ln.block, 0);
            for p in ln.words.windows(2) {
                assert!(p[0].0 < p[0].1 && p[0].1 < p[1].0, "{:?}", ln.words);
            }
        }
    }

    #[test]
    fn extents_include_indent_and_list_prefix() {
        let b = vec![
            para(vec![sp("one", false, false)]),
            para(vec![sp("two six", false, false)]),
            Block { kind: BlockKind::ListItem, spans: vec![sp("aaa bbb", false, false)] },
        ];
        let pages = paginate_chapter(&M, &params(300.0, 1000), &b);
        let l = &pages[0].lines;
        assert_eq!(l[1].words, vec![(12.0, 42.0), (52.0, 82.0)]); // 1.2em indent
        assert_eq!(l[2].block, 2);
        // The bullet "\u{2022} " is 2 chars wide (20) and not a word; the hang is 15.
        assert_eq!(l[2].x, 0.0);
        assert_eq!(l[2].words, vec![(20.0, 50.0), (60.0, 90.0)]);
    }

    #[test]
    fn broken_word_has_an_entry_on_each_line() {
        let b = vec![para(vec![sp("aaa unbelievable", false, false)])];
        let pages = paginate_chapter(&M, &params(70.0, 1000), &b);
        let l = &pages[0].lines;
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].words, vec![(0.0, 30.0)]);
        // "unbelie" / "vable": word 1 starts both lines.
        assert_eq!((l[1].first_word, l[1].words.clone()), (1, vec![(0.0, 70.0)]));
        assert_eq!((l[2].first_word, l[2].words.clone()), (1, vec![(0.0, 50.0)]));
    }

    #[test]
    fn scene_break_has_no_words() {
        let b = vec![Block { kind: BlockKind::SceneBreak, spans: vec![] }];
        let pages = paginate_chapter(&M, &params(200.0, 1000), &b);
        assert!(pages[0].lines[0].words.is_empty());
        assert_eq!(word_at(&pages[0], 100.0, pages[0].lines[0].y), None);
    }

    #[test]
    fn word_at_hits_and_misses() {
        let b = vec![para(vec![sp("one", false, false)]), para(vec![sp("aa bb cc dd ee ff", false, false)])];
        let pages = paginate_chapter(&M, &params(70.0, 1000), &b);
        let pg = &pages[0];
        let l1 = &pg.lines[1]; // para 1: indent 12 -> "aa bb" at (12,32), (42,62)
        assert_eq!(l1.words, vec![(12.0, 32.0), (42.0, 62.0)]);
        assert_eq!(word_at(pg, 20.0, l1.y), Some((1, 0)));
        assert_eq!(word_at(pg, 50.0, l1.y + l1.h - 1), Some((1, 1)));
        // Between the words: nearest wins (36 is 4 from "aa", 6 from "bb").
        assert_eq!(word_at(pg, 36.0, l1.y), Some((1, 0)));
        assert_eq!(word_at(pg, 39.0, l1.y), Some((1, 1)));
        // Within the 12 px slop of the line ends, but not beyond.
        assert_eq!(word_at(pg, 1.0, l1.y), Some((1, 0)));
        assert_eq!(word_at(pg, 73.0, l1.y), Some((1, 1)));
        assert_eq!(word_at(pg, 75.0, l1.y), None);
        assert_eq!(word_at(pg, -1.0, l1.y), None);
        // Second wrapped line continues the numbering.
        let l2 = &pg.lines[2];
        assert_eq!(word_at(pg, 5.0, l2.y), Some((1, 2)));
        // Below the last line, and above the first.
        assert_eq!(word_at(pg, 5.0, l2.y + l2.h + 50), None);
        assert_eq!(word_at(pg, 5.0, -1), None);
    }
}
