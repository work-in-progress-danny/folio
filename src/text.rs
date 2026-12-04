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
        for c in sp.text.chars() {
            match c {
                '\n' => match cur.take() {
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
                },
                ' ' => {
                    if let Some(mut w) = cur.take() {
                        w.space = face;
                        words.push(w);
                    }
                }
                c => {
                    let w = cur.get_or_insert_with(|| Word { pieces: Vec::new(), space: face, brk: false });
                    let mut b = [0u8; 4];
                    push_run(&mut w.pieces, face, c.encode_utf8(&mut b));
                }
            }
        }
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
}

fn wrap(w: &WrapIn, words: &[Word]) -> Vec<WLine> {
    let mut lines: Vec<WLine> = Vec::new();
    let new_line = |first: bool, first_word: usize| -> (WLine, f32) {
        let mut l = WLine { x: if first { w.first_x } else { w.rest_x }, runs: Vec::new(), first_word };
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
    for (wi, word) in words.iter().enumerate() {
        let ww: f32 = word.pieces.iter().map(|(f, s)| w.m.width(*f, w.px, s)).sum();
        let avail = w.width - w.right - cur.x;
        let sp = if nwords > 0 { w.m.width(prev_space, w.px, " ") } else { 0.0 };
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
        if used + (if nwords > 0 { w.m.width(prev_space, w.px, " ") } else { 0.0 }) + ww <= avail || ww <= 0.0 {
            if nwords > 0 {
                push_run(&mut cur.runs, prev_space, " ");
                used += w.m.width(prev_space, w.px, " ");
            }
            for (f, s) in &word.pieces {
                push_run(&mut cur.runs, *f, s);
            }
            used += ww;
            nwords += 1;
        } else {
            // A word wider than the line: break it by characters.
            for (f, s) in &word.pieces {
                for c in s.chars() {
                    let mut b = [0u8; 4];
                    let cs = c.encode_utf8(&mut b);
                    let cw = w.m.width(*f, w.px, cs);
                    if used + cw > w.width - w.right - cur.x && !(cur.runs.is_empty() || (nwords == 0 && used == 0.0)) {
                        let (n, u) = new_line(false, wi);
                        lines.push(std::mem::replace(&mut cur, n));
                        used = u;
                    }
                    push_run(&mut cur.runs, *f, cs);
                    used += cw;
                }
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
                line: PLine { x: ((p.width - wd) / 2.0).max(0.0), y: 0, h: body_lh, px: p.body_px, runs: vec![(Face::Regular, s.into())] },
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
                    line: PLine { x: l.x, y: 0, h: lh, px, runs: l.runs },
                    block: bi,
                    word: l.first_word,
                    before: if i == 0 { before } else { 0 },
                    after: after,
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
    for it in items {
        let first = pages.is_empty();
        let used = extent(&cur, first);
        let g = gap(cur.last(), &it, first);
        if !cur.is_empty() && used + g + it.line.h > p.body_h {
            // Keep headings with what follows: carry trailing keep-with-next lines over.
            let k = cur.iter().rev().take_while(|i| i.keep).count();
            let carry = if k < cur.len() { cur.split_off(cur.len() - k) } else { Vec::new() };
            pages.push(std::mem::replace(&mut cur, carry));
        }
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
            for (i, it) in items.iter().enumerate() {
                y += gap(i.checked_sub(1).map(|j| &items[j]), it, pi == 0);
                let mut l = it.line.clone();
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
}
