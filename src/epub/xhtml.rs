//! XHTML (and sloppy HTML) to document blocks, plus the minimal CSS reader.

use crate::doc::{Block, BlockKind, Span};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;

/// What the minimal CSS scan keeps per class. `italic`/`bold` change how text is drawn;
/// `center`/`big` (text-align:center, font-size above 1em) are read only by the heading heuristic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassStyle {
    pub italic: bool,
    pub bold: bool,
    pub center: bool,
    pub big: bool,
}

/// class name -> style facts, from the book's stylesheets.
pub type ClassMap = HashMap<String, ClassStyle>;

/// Decode one entity name (without `&` and `;`). Unknown names decode to "".
pub fn decode_entity(name: &str) -> String {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => num.parse::<u32>().ok(),
        };
        return code.and_then(char::from_u32).map(String::from).unwrap_or_default();
    }
    let simple = |s: &str| s.to_string();
    let lower = |n: &str| -> Option<&'static str> {
        Some(match n {
            "nbsp" => "\u{a0}",
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "mdash" => "\u{2014}",
            "ndash" => "\u{2013}",
            "lsquo" => "\u{2018}",
            "rsquo" => "\u{2019}",
            "sbquo" => "\u{201a}",
            "ldquo" => "\u{201c}",
            "rdquo" => "\u{201d}",
            "bdquo" => "\u{201e}",
            "laquo" => "\u{ab}",
            "raquo" => "\u{bb}",
            "lsaquo" => "\u{2039}",
            "rsaquo" => "\u{203a}",
            "hellip" => "\u{2026}",
            "bull" => "\u{2022}",
            "middot" => "\u{b7}",
            "copy" => "\u{a9}",
            "reg" => "\u{ae}",
            "trade" => "\u{2122}",
            "deg" => "\u{b0}",
            "plusmn" => "\u{b1}",
            "times" => "\u{d7}",
            "divide" => "\u{f7}",
            "frac12" => "\u{bd}",
            "frac14" => "\u{bc}",
            "frac34" => "\u{be}",
            "sect" => "\u{a7}",
            "para" => "\u{b6}",
            "dagger" => "\u{2020}",
            "prime" => "\u{2032}",
            "iexcl" => "\u{a1}",
            "iquest" => "\u{bf}",
            "cent" => "\u{a2}",
            "pound" => "\u{a3}",
            "yen" => "\u{a5}",
            "euro" => "\u{20ac}",
            "sup1" => "\u{b9}",
            "sup2" => "\u{b2}",
            "sup3" => "\u{b3}",
            "thinsp" | "ensp" | "emsp" => " ",
            "shy" | "zwj" | "zwnj" => "",
            "agrave" => "\u{e0}",
            "aacute" => "\u{e1}",
            "acirc" => "\u{e2}",
            "atilde" => "\u{e3}",
            "auml" => "\u{e4}",
            "aring" => "\u{e5}",
            "aelig" => "\u{e6}",
            "ccedil" => "\u{e7}",
            "egrave" => "\u{e8}",
            "eacute" => "\u{e9}",
            "ecirc" => "\u{ea}",
            "euml" => "\u{eb}",
            "igrave" => "\u{ec}",
            "iacute" => "\u{ed}",
            "icirc" => "\u{ee}",
            "iuml" => "\u{ef}",
            "ntilde" => "\u{f1}",
            "ograve" => "\u{f2}",
            "oacute" => "\u{f3}",
            "ocirc" => "\u{f4}",
            "otilde" => "\u{f5}",
            "ouml" => "\u{f6}",
            "oslash" => "\u{f8}",
            "ugrave" => "\u{f9}",
            "uacute" => "\u{fa}",
            "ucirc" => "\u{fb}",
            "uuml" => "\u{fc}",
            "yacute" => "\u{fd}",
            "yuml" => "\u{ff}",
            "szlig" => "\u{df}",
            _ => return None,
        })
    };
    if let Some(s) = lower(name) {
        return simple(s);
    }
    // Capitalised accented letters: Eacute -> uppercase of eacute.
    if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
        if let Some(s) = lower(&name.to_ascii_lowercase()) {
            return s.to_uppercase();
        }
    }
    String::new()
}

/// Decode entities in an attribute value.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find(';').filter(|&j| j <= 10) {
            Some(j) => {
                out.push_str(&decode_entity(&after[..j]));
                rest = &after[j + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn local_name(e: &BytesStart) -> String {
    e.local_name().as_ref().to_ascii_lowercase()
}

pub fn attr(e: &BytesStart, key: &str) -> Option<String> {
    for a in e.attributes().with_checks(false).flatten() {
        if a.key.local_name().as_ref().eq_ignore_ascii_case(key) {
            return Some(unescape(&a.value));
        }
    }
    None
}

pub fn configure<R>(rd: &mut Reader<R>) {
    let c = rd.config_mut();
    c.check_end_names = false;
    c.allow_unmatched_ends = true;
    c.allow_dangling_amp = true;
    c.expand_empty_elements = true;
}

// ---------------------------------------------------------------- CSS

/// Is this `font-size` value larger than the body size (1em / 100% / medium)?
fn size_is_big(v: &str) -> bool {
    let v = v.trim();
    match v {
        "larger" | "large" | "x-large" | "xx-large" | "xxx-large" => return true,
        _ => {}
    }
    let num = |suffix: &str| v.strip_suffix(suffix).and_then(|n| n.trim().parse::<f32>().ok());
    num("em").or_else(|| num("rem")).is_some_and(|n| n > 1.0)
        || num("%").is_some_and(|n| n > 100.0)
        || num("px").is_some_and(|n| n > 16.0)
        || num("pt").is_some_and(|n| n > 12.0)
}

/// Style facts from the declarations of one rule body or style attribute.
pub fn parse_decls(body: &str) -> ClassStyle {
    let mut st = ClassStyle::default();
    for decl in body.split(';') {
        let Some((name, value)) = decl.split_once(':') else { continue };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim().to_ascii_lowercase();
        let value = value.trim_end_matches("!important").trim();
        match name.as_str() {
            "font-style" => st.italic |= value.starts_with("italic") || value.starts_with("oblique"),
            "font-weight" => {
                st.bold |= value.starts_with("bold") || value.parse::<u32>().is_ok_and(|n| n >= 600);
            }
            "text-align" => st.center |= value == "center",
            "font-size" => st.big |= size_is_big(value),
            _ => {}
        }
    }
    st
}

/// Add `.class { font-style: italic }` style rules from a stylesheet to `map`.
pub fn parse_css(css: &str, map: &mut ClassMap) {
    // Strip comments.
    let mut clean = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        clean.push_str(&rest[..i]);
        rest = match rest[i + 2..].find("*/") {
            Some(j) => &rest[i + 2 + j + 2..],
            None => "",
        };
    }
    clean.push_str(rest);

    let mut sel_start = 0;
    let mut i = 0;
    let bytes = clean.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                let sel = clean[sel_start..i].trim();
                if sel.starts_with('@') && !sel.starts_with("@font-face") && !sel.starts_with("@page") {
                    // @media and friends: descend into the block.
                    sel_start = i + 1;
                    i += 1;
                    continue;
                }
                let end = clean[i..].find('}').map(|j| i + j).unwrap_or(clean.len());
                let st = parse_decls(&clean[i + 1..end]);
                if st != ClassStyle::default() && !sel.starts_with('@') {
                    for one in sel.split(',') {
                        if let Some(class) = class_of_selector(one) {
                            let e = map.entry(class).or_default();
                            e.italic |= st.italic;
                            e.bold |= st.bold;
                            e.center |= st.center;
                            e.big |= st.big;
                        }
                    }
                }
                i = end + 1;
                sel_start = i;
                continue;
            }
            b'}' => sel_start = i + 1,
            _ => {}
        }
        i += 1;
    }
}

/// The class name if the selector's last compound ends in `.classname`.
fn class_of_selector(sel: &str) -> Option<String> {
    let compound = sel.trim().rsplit(|c: char| c.is_whitespace() || c == '>' || c == '+' || c == '~').next()?;
    let (_, class) = compound.rsplit_once('.')?;
    if class.is_empty() || !class.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    Some(class.to_string())
}

// ---------------------------------------------------------------- XHTML

const SKIP: &[&str] = &["head", "style", "script", "svg", "title", "math"];
const VOID: &[&str] = &["img", "meta", "link", "input", "col", "wbr", "area", "base", "param", "source", "image"];
const BLOCK: &[&str] = &[
    "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "li", "ul", "ol", "dl", "dt", "dd", "tr", "table",
    "section", "article", "aside", "header", "footer", "nav", "figure", "figcaption", "pre", "body", "html",
    "address", "caption", "tbody", "thead", "tfoot", "main", "form", "fieldset", "details", "summary", "center",
];

struct Ctx {
    name: String,
    italic: bool,
    bold: bool,
    skip: bool,
    /// The element's raw `class` attribute (only kept on block elements).
    class: String,
}

/// A converted XHTML document.
pub struct Converted {
    pub blocks: Vec<Block>,
    /// Raw `class` attribute of the block element each block came from (parallel to `blocks`).
    pub classes: Vec<String>,
    /// Element `id` (or `name`) -> index of the block it falls in, or of the next block.
    pub anchors: HashMap<String, usize>,
}

struct Conv<'a> {
    classes: &'a ClassMap,
    blocks: Vec<Block>,
    block_classes: Vec<String>,
    anchors: HashMap<String, usize>,
    cur: Option<(BlockKind, Vec<Span>, String)>,
    stack: Vec<Ctx>,
    skip: usize,
}

impl<'a> Conv<'a> {
    fn style(&self) -> (bool, bool) {
        (self.stack.iter().any(|c| c.italic), self.stack.iter().any(|c| c.bold))
    }

    fn kind(&self) -> BlockKind {
        for c in self.stack.iter().rev() {
            match c.name.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    return BlockKind::Heading(c.name.as_bytes()[1] - b'0');
                }
                "li" => return BlockKind::ListItem,
                "blockquote" => return BlockKind::Quote,
                _ => {}
            }
        }
        BlockKind::Para
    }

    fn append(&mut self, s: &str) {
        let (italic, bold) = self.style();
        let kind = self.kind();
        let class = self
            .stack
            .iter()
            .rev()
            .find(|c| BLOCK.contains(&c.name.as_str()))
            .map(|c| c.class.clone())
            .unwrap_or_default();
        let cur = self.cur.get_or_insert_with(|| (kind, Vec::new(), class));
        match cur.1.last_mut() {
            Some(last) if last.italic == italic && last.bold == bold => last.text.push_str(s),
            _ => cur.1.push(Span { text: s.to_string(), italic, bold }),
        }
    }

    fn last_char(&self) -> Option<char> {
        self.cur.as_ref().and_then(|c| c.1.iter().rev().find_map(|s| s.text.chars().next_back()))
    }

    fn text(&mut self, s: &str) {
        if self.skip > 0 {
            return;
        }
        let mut buf = String::new();
        for c in s.chars() {
            if matches!(c, '\u{ad}' | '\u{200b}' | '\u{feff}' | '\u{200c}' | '\u{200d}') {
                continue;
            }
            if c.is_whitespace() && c != '\u{a0}' {
                let prev = buf.chars().next_back().or_else(|| self.last_char());
                if !matches!(prev, None | Some(' ') | Some('\n')) {
                    buf.push(' ');
                }
            } else {
                buf.push(c);
            }
            // Flush lazily so last_char() sees pending text only through buf.
        }
        if !buf.is_empty() {
            // A block must not start with a space (handled above by prev == None).
            self.append(&buf);
        }
    }

    fn line_break(&mut self) {
        if self.skip > 0 || self.cur.is_none() {
            return;
        }
        if let Some((_, spans, _)) = self.cur.as_mut() {
            while let Some(last) = spans.last_mut() {
                let t = last.text.trim_end_matches(' ').len();
                last.text.truncate(t);
                if last.text.is_empty() {
                    spans.pop();
                } else {
                    break;
                }
            }
            if spans.is_empty() {
                self.cur = None;
                return;
            }
        }
        if self.last_char() != Some('\n') {
            self.append("\n");
        }
    }

    fn flush(&mut self) {
        let Some((kind, mut spans, class)) = self.cur.take() else { return };
        while let Some(last) = spans.last_mut() {
            let t = last.text.trim_end_matches([' ', '\n']).len();
            last.text.truncate(t);
            if last.text.is_empty() {
                spans.pop();
            } else {
                break;
            }
        }
        if spans.iter().all(|s| s.text.chars().all(char::is_whitespace)) {
            return;
        }
        let is_break = matches!(kind, BlockKind::Para | BlockKind::Quote)
            && spans
                .iter()
                .all(|s| s.text.chars().all(|c| c.is_whitespace() || "*\u{2042}\u{2022}\u{2217}\u{b7}\u{273b}\u{273d}".contains(c)));
        if is_break {
            self.blocks.push(Block { kind: BlockKind::SceneBreak, spans: Vec::new() });
            self.block_classes.push(String::new());
        } else {
            self.blocks.push(Block { kind, spans });
            self.block_classes.push(class);
        }
    }

    fn push_scene_break(&mut self) {
        self.blocks.push(Block { kind: BlockKind::SceneBreak, spans: Vec::new() });
        self.block_classes.push(String::new());
    }

    /// Remember the block an element's `id` falls in (call after any flush the element causes).
    fn record_id(&mut self, e: &BytesStart) {
        if self.skip > 0 {
            return;
        }
        for key in ["id", "name"] {
            if let Some(id) = attr(e, key).filter(|s| !s.is_empty()) {
                self.anchors.entry(id).or_insert(self.blocks.len());
            }
        }
    }

    fn start(&mut self, e: &BytesStart) {
        let name = local_name(e);
        if VOID.contains(&name.as_str()) {
            self.record_id(e);
            return;
        }
        match name.as_str() {
            "br" => return self.line_break(),
            "hr" => {
                if self.skip == 0 {
                    self.flush();
                    self.push_scene_break();
                }
                return;
            }
            _ => {}
        }
        if BLOCK.contains(&name.as_str()) {
            self.flush();
        }
        if matches!(name.as_str(), "td" | "th") && self.skip == 0 && self.cur.is_some() {
            self.text(" | ");
        }
        self.record_id(e);
        let mut italic = matches!(name.as_str(), "em" | "i" | "cite" | "dfn" | "var");
        let mut bold = matches!(name.as_str(), "strong" | "b");
        let class = attr(e, "class").unwrap_or_default();
        for c in class.split_whitespace() {
            if let Some(st) = self.classes.get(c) {
                italic |= st.italic;
                bold |= st.bold;
            }
        }
        if let Some(style) = attr(e, "style") {
            let st = parse_decls(&style);
            italic |= st.italic;
            bold |= st.bold;
        }
        let skip = SKIP.contains(&name.as_str());
        if skip {
            self.skip += 1;
        }
        let class = if BLOCK.contains(&name.as_str()) && !matches!(name.as_str(), "body" | "html") { class } else { String::new() };
        self.stack.push(Ctx { name, italic, bold, skip, class });
    }

    fn end(&mut self, name: &str) {
        let block = BLOCK.contains(&name);
        if let Some(idx) = self.stack.iter().rposition(|c| c.name == name) {
            for c in self.stack.drain(idx..) {
                if c.skip {
                    self.skip -= 1;
                }
            }
        }
        if block && self.skip == 0 {
            self.flush();
        }
    }
}

/// Convert an XHTML document to blocks. On a hard parse error, keeps what was parsed.
pub fn convert(src: &str, classes: &ClassMap) -> Converted {
    let mut conv = Conv {
        classes,
        blocks: Vec::new(),
        block_classes: Vec::new(),
        anchors: HashMap::new(),
        cur: None,
        stack: Vec::new(),
        skip: 0,
    };
    let mut rd = Reader::from_str(src);
    configure(&mut rd);
    loop {
        match rd.read_event() {
            Ok(Event::Start(e)) => conv.start(&e),
            Ok(Event::End(e)) => {
                let name = e.local_name().as_ref().to_ascii_lowercase();
                conv.end(&name);
            }
            Ok(Event::Text(t)) => conv.text(&t),
            Ok(Event::CData(t)) => conv.text(&t),
            Ok(Event::GeneralRef(r)) => {
                let s = decode_entity(&r);
                conv.text(&s);
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => {
                log!("xhtml parse error at byte {}: {e}; keeping what was parsed", rd.error_position());
                break;
            }
        }
    }
    conv.flush();
    Converted { blocks: conv.blocks, classes: conv.block_classes, anchors: conv.anchors }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_blocks(src: &str, classes: &ClassMap) -> Vec<Block> {
        convert(src, classes).blocks
    }

    fn conv(body: &str) -> Vec<Block> {
        to_blocks(&format!("<html><head><title>T</title><style>p{{}}</style></head><body>{body}</body></html>"), &ClassMap::new())
    }

    fn italic_only() -> ClassStyle {
        ClassStyle { italic: true, ..Default::default() }
    }

    fn sp(t: &str, i: bool, b: bool) -> Span {
        Span { text: t.into(), italic: i, bold: b }
    }

    #[test]
    fn nesting_combines() {
        let b = conv("<p>a <em>b <strong>c</strong></em> <b>d</b> e</p>");
        assert_eq!(b.len(), 1);
        assert_eq!(
            b[0].spans,
            vec![sp("a ", false, false), sp("b ", true, false), sp("c", true, true), sp(" ", false, false), sp("d", false, true), sp(" e", false, false)]
        );
    }

    #[test]
    fn entities_and_whitespace() {
        let b = conv("<p>  Caf&eacute;&nbsp;&mdash; &#8220;hi&#x201D;\n\t &amp; &bogus;x &copy; </p>");
        assert_eq!(b[0].spans[0].text, "Caf\u{e9}\u{a0}\u{2014} \u{201c}hi\u{201d} & x \u{a9}");
    }

    #[test]
    fn headings_quotes_lists_and_hr() {
        let b = conv("<h2>Title</h2><p>x</p><blockquote><p>q1</p><p>q2</p></blockquote><ul><li>one</li><li><em>two</em></li></ul><hr/><div>loose</div>");
        let kinds: Vec<_> = b.iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            vec![
                BlockKind::Heading(2),
                BlockKind::Para,
                BlockKind::Quote,
                BlockKind::Quote,
                BlockKind::ListItem,
                BlockKind::ListItem,
                BlockKind::SceneBreak,
                BlockKind::Para
            ]
        );
    }

    #[test]
    fn class_based_italics_and_inline_style() {
        let mut map = ClassMap::new();
        parse_css("/* c */ span.it, .emph { font-style: italic; color: red }\n@media print { p.b { font-weight: 700 } }\n.x:first-letter { font-style: italic } .n { font-style: normal }", &mut map);
        assert_eq!(map.get("it"), Some(&italic_only()));
        assert_eq!(map.get("emph"), Some(&italic_only()));
        assert_eq!(map.get("b"), Some(&ClassStyle { bold: true, ..Default::default() }));
        assert_eq!(map.get("x"), None);
        assert_eq!(map.get("n"), None);
        let b = to_blocks(
            r#"<body><p>a <span class="it">b</span> <span style="font-weight: bold">c</span> <span class="n">d</span></p></body>"#,
            &map,
        );
        assert_eq!(
            b[0].spans,
            vec![sp("a ", false, false), sp("b", true, false), sp(" ", false, false), sp("c", false, true), sp(" d", false, false)]
        );
    }

    #[test]
    fn scene_breaks() {
        let b = conv("<p>one</p><p>* * *</p><p>***</p><p>\u{2042}</p><p>&bull;&bull;&bull;</p><p>two</p>");
        let kinds: Vec<_> = b.iter().map(|b| b.kind).collect();
        assert_eq!(kinds.iter().filter(|k| **k == BlockKind::SceneBreak).count(), 4);
        assert_eq!(b.len(), 6);
    }

    #[test]
    fn br_and_tables() {
        let b = conv("<p>line one<br/>  line two<br>three</p><table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>");
        assert_eq!(b[0].spans[0].text, "line one\nline two\nthree");
        assert_eq!(b[1].spans[0].text, "a | b");
        assert_eq!(b[2].spans[0].text, "c | d");
    }

    #[test]
    fn sloppy_markup() {
        // Unclosed em, mismatched end tags, stray end tag, unquoted attribute, bare ampersand.
        let b = conv("<p class=x>AT&T <em>never closed</p><p>next</b></i> para</p><div>tail <b>bold</div>");
        let texts: Vec<String> = b.iter().map(|b| b.spans.iter().map(|s| s.text.as_str()).collect()).collect();
        assert_eq!(texts, vec!["AT&T never closed", "next para", "tail bold"]);
        assert!(b[0].spans[1].italic);
        assert!(!b[1].spans[0].italic);
    }

    #[test]
    fn hard_error_keeps_prefix() {
        let b = to_blocks("<body><p>kept</p><p>also <![CDATA[ broken", &ClassMap::new());
        assert_eq!(b[0].spans[0].text, "kept");
    }

    #[test]
    fn skips_head_script_svg() {
        let b = conv("<script>var x = 1;</script><svg><text>no</text></svg><p>yes<img src='a'/></p>");
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].spans[0].text, "yes");
    }

    #[test]
    fn css_records_center_and_big() {
        let mut map = ClassMap::new();
        parse_css(".a { text-align: center } .b { font-size: 1.5em } .c { font-size: 100% } .d { font-size: 1em } .e { font-size: larger } .f { font-size: 90% } .g { text-align: left }", &mut map);
        assert!(map["a"].center && !map["a"].big);
        assert!(map["b"].big && !map["b"].center);
        assert!(map["e"].big);
        for c in ["c", "d", "f", "g"] {
            assert!(map.get(c).is_none(), "{c}");
        }
    }

    #[test]
    fn records_anchors_and_block_classes() {
        let c = convert(
            r#"<body><p id="a">one</p><div id="mid"><a id="inl"></a><p class="t x">two</p></div><span id="s"></span><p>three <i id="deep">x</i></p></body>"#,
            &ClassMap::new(),
        );
        assert_eq!(c.blocks.len(), 3);
        assert_eq!(c.anchors["a"], 0);
        assert_eq!(c.anchors["mid"], 1);
        assert_eq!(c.anchors["inl"], 1);
        assert_eq!(c.anchors["s"], 2);
        assert_eq!(c.anchors["deep"], 2);
        assert_eq!(c.classes, vec!["", "t x", ""]);
    }
}
