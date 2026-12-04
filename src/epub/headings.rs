//! Conservative heading detection for books that mark titles as plain paragraphs.
//!
//! Applied once per spine item after XHTML conversion. A paragraph is promoted to a
//! heading only when it is among the first few blocks, is short, and matches a clear
//! title signal. Only meaning is recovered here; nothing about appearance is kept.

use super::xhtml::ClassMap;
use crate::doc::{Block, BlockKind};

const MAX_BLOCKS: usize = 3;
const MAX_WORDS: usize = 12;
const KEYWORDS: &[&str] = &["chapter", "part", "book", "section", "prologue", "epilogue", "introduction", "preface", "foreword", "afterword", "appendix"];
const CLASS_HINTS: &[&str] = &["title", "chapter", "heading", "head", "chap", "part"];
const NUMBERED: &[&str] = &["chapter", "part", "book", "section"];
const NUMBER_WORDS: &[&str] = &[
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
    "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty", "first", "second", "third",
];

pub fn block_text(b: &Block) -> String {
    let raw: String = b.spans.iter().map(|s| s.text.as_str()).collect();
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lowercase, with punctuation and whitespace trimmed from both ends and runs collapsed.
pub fn normalize(s: &str) -> String {
    let lower = s.to_lowercase();
    let t = lower.trim_matches(|c: char| !c.is_alphanumeric());
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A strict roman numeral (upper case only, so ordinary words like "mix" or "did" never match).
fn is_roman(s: &str) -> bool {
    if s.is_empty() || !s.chars().all(|c| "IVXLCDM".contains(c)) {
        return false;
    }
    // Canonical form check: rebuild from the value.
    let val = |c: char| match c {
        'I' => 1,
        'V' => 5,
        'X' => 10,
        'L' => 50,
        'C' => 100,
        'D' => 500,
        _ => 1000,
    };
    let cs: Vec<char> = s.chars().collect();
    let mut total = 0;
    for (i, &c) in cs.iter().enumerate() {
        let v = val(c);
        if cs.get(i + 1).is_some_and(|&n| val(n) > v) {
            total -= v;
        } else {
            total += v;
        }
    }
    if total <= 0 || total >= 4000 {
        return false;
    }
    let mut out = String::new();
    let mut n = total;
    for (v, r) in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= v {
            out.push_str(r);
            n -= v;
        }
    }
    out == s
}

fn is_number_token(tok: &str) -> bool {
    let t = tok.trim_end_matches(['.', ':']);
    (!t.is_empty() && t.chars().all(|c| c.is_ascii_digit())) || is_roman(t) || NUMBER_WORDS.contains(&t.to_lowercase().as_str())
}

/// "Chapter 12." / "Part IV." / "IV." / "12." and the same without the period.
fn is_label_pattern(text: &str) -> bool {
    let toks: Vec<&str> = text.split_whitespace().collect();
    match toks.as_slice() {
        [n] => {
            let t = n.trim_end_matches('.');
            (!t.is_empty() && t.chars().all(|c| c.is_ascii_digit())) || is_roman(t)
        }
        [k, n] => NUMBERED.contains(&k.to_lowercase().as_str()) && is_number_token(n),
        _ => false,
    }
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end_matches(|c: char| "\"'\u{201d}\u{2019}\u{bb})]".contains(c)).ends_with('.')
}

/// "Chapter 3", "Book Two: The Sea", "Prologue", "Introduction: A Guide" -- the keyword must be
/// the whole title, be followed by a number, or be followed by a separator. This keeps lines
/// such as "Foreword copyright (c) 2005 ..." out.
fn keyword_title(text: &str) -> bool {
    let lower = text.to_lowercase();
    let Some(k) = KEYWORDS.iter().find(|k| {
        lower.strip_prefix(**k).is_some_and(|rest| rest.chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_')))
    }) else {
        return false;
    };
    let rest: String = text.chars().skip(k.chars().count()).collect();
    let rest = rest.trim_start();
    let Some(first) = rest.chars().next() else { return true };
    if ":-\u{2014}\u{2013}.".contains(first) {
        return true;
    }
    let tok = rest.split_whitespace().next().unwrap_or("").trim_end_matches([':', '.', ',', '\u{2014}', '-']);
    let letter = *k == "appendix" && tok.chars().count() == 1 && tok.chars().all(|c| c.is_uppercase());
    (NUMBERED.contains(k) || *k == "appendix") && (is_number_token(tok) || letter)
}

/// Only a number (digits) or an upper-case roman numeral, with optional trailing period.
fn is_bare_number(text: &str) -> bool {
    let t = text.trim_end_matches('.');
    (!t.is_empty() && t.chars().all(|c| c.is_ascii_digit())) || is_roman(t)
}

fn class_signal(class: &str, styles: &ClassMap) -> bool {
    class.split_whitespace().any(|c| {
        let lower = c.to_lowercase();
        CLASS_HINTS.iter().any(|h| lower.contains(h)) && styles.get(c).is_some_and(|s| s.center || s.big)
    })
}

/// Promote clear titles among the first blocks of one spine item.
///
/// `classes` is parallel to `blocks`; `toc_titles` are the table-of-contents titles that
/// point at this spine item.
pub fn promote(blocks: &mut [Block], classes: &[String], styles: &ClassMap, toc_titles: &[String]) {
    let titles: Vec<String> = toc_titles.iter().map(|t| normalize(t)).filter(|t| !t.is_empty()).collect();
    // A single bare number is a chapter number; several in a row are footnote or list numbers.
    let lone_number = blocks
        .iter()
        .filter(|b| b.kind != BlockKind::SceneBreak)
        .take(MAX_BLOCKS)
        .filter(|b| b.kind == BlockKind::Para && is_bare_number(&block_text(b)))
        .count()
        == 1;
    let mut seen = 0;
    let mut promoted: Vec<usize> = Vec::new();
    for i in 0..blocks.len() {
        if blocks[i].kind == BlockKind::SceneBreak {
            continue;
        }
        if seen == MAX_BLOCKS {
            break;
        }
        seen += 1;
        // A book that already uses real headings up front is left alone.
        if matches!(blocks[i].kind, BlockKind::Heading(_)) {
            return;
        }
        if blocks[i].kind != BlockKind::Para || promoted.len() == MAX_BLOCKS {
            continue;
        }
        let text = block_text(&blocks[i]);
        if text.is_empty() || text.split_whitespace().count() > MAX_WORDS {
            continue;
        }
        if ends_sentence(&text) && !is_label_pattern(&text) {
            continue;
        }
        let class = classes.get(i).map(String::as_str).unwrap_or("");
        let norm = normalize(&text);
        let signal = (!norm.is_empty() && titles.contains(&norm))
            || keyword_title(&text)
            || (is_bare_number(&text) && lone_number)
            || class_signal(class, styles);
        if signal {
            promoted.push(i);
        }
    }
    for (k, &i) in promoted.iter().enumerate() {
        // The last of a run of adjacent promoted blocks is the title; the ones before it are labels.
        let last_of_run = promoted.get(k + 1).is_none_or(|&n| n != i + 1);
        blocks[i].kind = BlockKind::Heading(if last_of_run { 2 } else { 3 });
    }
}

#[cfg(test)]
mod tests {
    use super::super::xhtml::{convert, parse_css};
    use super::*;

    fn run(css: &str, body: &str, toc: &[&str]) -> Vec<BlockKind> {
        let mut styles = ClassMap::new();
        parse_css(css, &mut styles);
        let mut c = convert(&format!("<html><body>{body}</body></html>"), &styles);
        let toc: Vec<String> = toc.iter().map(|s| s.to_string()).collect();
        promote(&mut c.blocks, &c.classes, &styles, &toc);
        c.blocks.iter().map(|b| b.kind).collect()
    }

    use BlockKind::{Heading, Para};

    #[test]
    fn rule_a_toc_title() {
        let k = run("", "<p>The Old Man.</p><p>Body text here that is long enough.</p>", &[]);
        assert_eq!(k, vec![Para, Para]);
        let k = run("", "<p>The Old Man</p><p>Body.</p>", &["the old man!"]);
        assert_eq!(k, vec![Heading(2), Para]);
        // Not in the first three blocks.
        let k = run("", "<p>a b c.</p><p>d e f.</p><p>g h i.</p><p>The Old Man</p>", &["The Old Man"]);
        assert_eq!(k[3], Para);
    }

    #[test]
    fn rule_b_keywords_and_numbers() {
        for t in ["Chapter 12", "CHAPTER ONE", "Part IV.", "Prologue", "Book Two: The Sea", "Introduction", "Appendix A", "IV", "12", "XII.", "7."] {
            let k = run("", &format!("<p>{t}</p><p>Text.</p>"), &[]);
            assert_eq!(k[0], Heading(2), "{t}");
        }
        for t in ["Booking a table was hard", "Chapters of my life were short", "mix", "Did", "Partly cloudy", "Foreword copyright \u{a9} 2005 by Someone", "Chapter and verse", "Part of the problem"] {
            let k = run("", &format!("<p>{t}</p><p>Text.</p>"), &[]);
            assert_eq!(k[0], Para, "{t}");
        }
    }

    #[test]
    fn several_bare_numbers_are_footnotes() {
        let k = run("", "<p>1</p><p>Putzie was a nickname.</p><p>2</p><p>Another note.</p>", &[]);
        assert_eq!(k, vec![Para, Para, Para, Para]);
    }

    #[test]
    fn rule_c_class_needs_css_fact() {
        let body = r#"<p class="chaptertitle">Dawn</p><p>Text goes on.</p>"#;
        assert_eq!(run(".chaptertitle { text-align: center }", body, &[]), vec![Heading(2), Para]);
        assert_eq!(run(".chaptertitle { font-size: 1.6em }", body, &[]), vec![Heading(2), Para]);
        assert_eq!(run(".chaptertitle { font-size: 1em }", body, &[]), vec![Para, Para]);
        assert_eq!(run(".chaptertitle { color: red }", body, &[]), vec![Para, Para]);
        assert_eq!(run("", body, &[]), vec![Para, Para]);
        // Centered, but the class name carries no hint.
        assert_eq!(run(".quote { text-align: center }", r#"<p class="quote">Dawn</p><p>Text.</p>"#, &[]), vec![Para, Para]);
    }

    #[test]
    fn adjacent_promotions_label_then_title() {
        let k = run("", "<p>Chapter 1</p><p>The Old Man</p><p>Text.</p>", &["The Old Man"]);
        assert_eq!(k, vec![Heading(3), Heading(2), Para]);
    }

    #[test]
    fn ordinary_openings_are_not_promoted() {
        assert_eq!(run("", "<p>Call me Ishmael.</p><p>Some years ago.</p>", &[]), vec![Para, Para]);
        assert_eq!(run("", "<p>\u{201c}Where are you going?\u{201d} she said.</p><p>\u{201c}Out.\u{201d}</p>", &[]), vec![Para, Para]);
        assert_eq!(run("", "<p>It was a bright cold day in April.</p>", &[]), vec![Para]);
        // Even with a hinted class, a sentence ending in a period is not a title.
        let css = ".chapter { text-align: center }";
        assert_eq!(run(css, r#"<p class="chapter">Call me Ishmael.</p>"#, &[]), vec![Para]);
        // Too long.
        let long = "Chapter one of a very long winded title that goes on and on forever";
        assert_eq!(run("", &format!("<p>{long}</p>"), &[]), vec![Para]);
    }

    #[test]
    fn never_inside_quotes_or_lists_and_capped() {
        assert_eq!(run("", "<blockquote><p>Chapter 1</p></blockquote><ul><li>Part II</li></ul>", &[]), vec![BlockKind::Quote, BlockKind::ListItem]);
        let k = run("", "<p>Part I</p><p>Part II</p><p>Part III</p><p>Part IV</p>", &[]);
        assert_eq!(k, vec![Heading(3), Heading(3), Heading(2), Para]);
    }

    #[test]
    fn real_headings_disable_promotion() {
        let k = run("", "<h1>Title</h1><p>Chapter 1</p>", &[]);
        assert_eq!(k, vec![Heading(1), Para]);
    }

    #[test]
    fn scene_breaks_do_not_count() {
        let k = run("", "<p>* * *</p><p>Epilogue</p>", &[]);
        assert_eq!(k, vec![BlockKind::SceneBreak, Heading(2)]);
    }

    #[test]
    fn romans_are_strict() {
        assert!(is_roman("XIV") && is_roman("MCMXC") && is_roman("I"));
        assert!(!is_roman("IIII") && !is_roman("MIL") && !is_roman("mix") && !is_roman("CIVIL"));
    }
}
