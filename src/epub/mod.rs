//! EPUB container, OPF metadata, spine, table of contents and chapter loading.

pub mod headings;
pub mod xhtml;

use crate::doc::{Block, BlockKind, Span};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use xhtml::{attr, configure, decode_entity, local_name, ClassMap, Converted};
use zip::ZipArchive;

pub struct SpineItem {
    /// Path inside the zip.
    pub path: String,
    /// Uncompressed size in bytes (used for progress estimates).
    pub size: u64,
}

/// One table-of-contents entry (flat list in reading order).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TocEntry {
    pub title: String,
    /// Nesting level, 0-based.
    pub depth: u8,
    /// Index into the spine.
    pub spine: usize,
    /// `#fragment` of the target (element id), percent-decoded.
    pub frag: Option<String>,
}

pub struct Epub {
    zip: ZipArchive<File>,
    pub title: String,
    pub author: String,
    pub spine: Vec<SpineItem>,
    pub toc: Vec<TocEntry>,
    css_paths: Vec<String>,
    classes: Option<ClassMap>,
    /// Navigation documents to try, in order: (path in zip, is EPUB 3 nav).
    toc_sources: Vec<(String, bool)>,
}

#[derive(Default)]
struct Opf {
    title: String,
    author: String,
    /// id -> (href, media-type, properties)
    manifest: HashMap<String, (String, String, String)>,
    spine: Vec<String>,
    toc_id: Option<String>,
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resolve `href` (maybe percent-encoded, maybe with a fragment) against the directory `base`.
fn resolve(base: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or("");
    let href = percent_decode(href);
    let mut parts: Vec<&str> = if href.starts_with('/') { Vec::new() } else { base.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// The percent-decoded `#fragment` of an href, if any and non-empty.
fn fragment(href: &str) -> Option<String> {
    href.split_once('#').map(|(_, f)| percent_decode(f)).filter(|f| !f.is_empty())
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map(|x| x.0).unwrap_or("")
}

/// Collects the text of a few interesting elements while scanning events.
fn text_of(ev: &Event) -> Option<String> {
    match ev {
        Event::Text(t) => Some(t.to_string()),
        Event::CData(t) => Some(t.to_string()),
        Event::GeneralRef(r) => Some(decode_entity(r)),
        _ => None,
    }
}

fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_opf(src: &str) -> Opf {
    let mut opf = Opf::default();
    let mut rd = Reader::from_str(src);
    configure(&mut rd);
    let mut capture: Option<bool> = None; // Some(true)=title, Some(false)=creator
    let mut buf = String::new();
    loop {
        match rd.read_event() {
            Ok(Event::Start(e)) => match local_name(&e).as_str() {
                "title" if opf.title.is_empty() => {
                    capture = Some(true);
                    buf.clear();
                }
                "creator" if opf.author.is_empty() => {
                    capture = Some(false);
                    buf.clear();
                }
                "item" => {
                    if let (Some(id), Some(href)) = (attr(&e, "id"), attr(&e, "href")) {
                        opf.manifest.insert(
                            id,
                            (href, attr(&e, "media-type").unwrap_or_default(), attr(&e, "properties").unwrap_or_default()),
                        );
                    }
                }
                "spine" => opf.toc_id = attr(&e, "toc"),
                "itemref" => {
                    if let Some(id) = attr(&e, "idref") {
                        opf.spine.push(id);
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) => {
                let name = e.local_name().as_ref().to_ascii_lowercase();
                if let Some(is_title) = capture {
                    if (is_title && name == "title") || (!is_title && name == "creator") {
                        let v = clean(&buf);
                        if is_title {
                            opf.title = v;
                        } else {
                            opf.author = v;
                        }
                        capture = None;
                    }
                }
            }
            Ok(Event::Eof) => break,
            Ok(ev) => {
                if capture.is_some() {
                    if let Some(t) = text_of(&ev) {
                        buf.push_str(&t);
                    }
                }
            }
            Err(e) => {
                log!("opf parse error: {e}");
                break;
            }
        }
    }
    opf
}

impl Epub {
    fn find_name(&self, name: &str) -> Option<String> {
        self.zip.file_names().flatten().find(|n| n.eq_ignore_ascii_case(name)).map(|n| n.into_owned())
    }

    fn read_entry(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let real = if self.zip.index_for_name(name).is_some() {
            name.to_string()
        } else {
            self.find_name(name).ok_or_else(|| format!("{name} not found in epub"))?
        };
        let mut out = Vec::new();
        let mut f = self.zip.by_name(&real).map_err(|e| format!("{name}: {e}"))?;
        f.read_to_end(&mut out).map_err(|e| format!("read {name}: {e}"))?;
        Ok(out)
    }

    fn read_string(&mut self, name: &str) -> Result<String, String> {
        let b = self.read_entry(name)?;
        let s = String::from_utf8_lossy(&b);
        Ok(s.trim_start_matches('\u{feff}').to_string())
    }

    fn entry_size(&mut self, name: &str) -> u64 {
        if let Ok(f) = self.zip.by_name(name) {
            return f.size();
        }
        let real = self.find_name(name);
        real.and_then(|r| self.zip.by_name(&r).ok().map(|f| f.size())).unwrap_or(0)
    }

    /// Open an EPUB and read its metadata and spine (no chapter text, no table of contents).
    pub fn open(path: &Path) -> Result<Epub, String> {
        let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let zip = ZipArchive::new(file).map_err(|e| format!("not a valid epub zip: {e}"))?;
        let mut ep = Epub {
            zip,
            title: String::new(),
            author: String::new(),
            spine: Vec::new(),
            toc: Vec::new(),
            css_paths: Vec::new(),
            classes: None,
            toc_sources: Vec::new(),
        };
        let container = ep.read_string("META-INF/container.xml")?;
        let mut rd = Reader::from_str(&container);
        configure(&mut rd);
        let mut opf_path = None;
        loop {
            match rd.read_event() {
                Ok(Event::Start(e)) if local_name(&e) == "rootfile" => {
                    opf_path = attr(&e, "full-path");
                    break;
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
        let opf_path = resolve("", &opf_path.ok_or("container.xml has no rootfile")?);
        let base = dir_of(&opf_path).to_string();
        let opf = parse_opf(&ep.read_string(&opf_path)?);
        ep.title = opf.title.clone();
        ep.author = opf.author.clone();
        for id in &opf.spine {
            if let Some((href, _, _)) = opf.manifest.get(id) {
                let p = resolve(&base, href);
                let size = ep.entry_size(&p);
                ep.spine.push(SpineItem { path: p, size });
            }
        }
        if ep.spine.is_empty() {
            return Err("epub has an empty spine".into());
        }
        for (href, media, props) in opf.manifest.values() {
            if media == "text/css" {
                ep.css_paths.push(resolve(&base, href));
            }
            if props.split_whitespace().any(|p| p == "nav") {
                ep.toc_sources.push((resolve(&base, href), true));
            }
        }
        ep.css_paths.sort();
        let ncx = opf
            .toc_id
            .as_ref()
            .and_then(|id| opf.manifest.get(id))
            .or_else(|| opf.manifest.values().find(|(_, m, _)| m == "application/x-dtbncx+xml"));
        if let Some((h, _, _)) = ncx {
            ep.toc_sources.push((resolve(&base, h), false));
        }
        Ok(ep)
    }

    fn spine_index(&self, path: &str) -> Option<usize> {
        self.spine.iter().position(|s| s.path == path).or_else(|| self.spine.iter().position(|s| s.path.eq_ignore_ascii_case(path)))
    }

    /// Read the table of contents from the nav document or NCX, or synthesise one from the
    /// chapters' headings. Failures are logged and ignored.
    pub fn load_toc(&mut self) {
        let mut entries: Vec<TocEntry> = Vec::new();
        for (path, is_nav) in self.toc_sources.clone() {
            let src = match self.read_string(&path) {
                Ok(s) => s,
                Err(e) => {
                    log!("toc: {e}");
                    continue;
                }
            };
            let base = dir_of(&path).to_string();
            let raw = if is_nav { parse_nav(&src) } else { parse_ncx(&src) };
            for (href, title, depth) in raw {
                if let Some(spine) = self.spine_index(&resolve(&base, &href)) {
                    entries.push(TocEntry { title, depth, spine, frag: fragment(&href) });
                }
            }
            if !entries.is_empty() {
                break;
            }
        }
        if entries.is_empty() {
            entries = self.synthesize_toc();
        }
        entries.sort_by_key(|e| e.spine);
        // Dropped entries may leave gaps in nesting; never indent more than one level past the previous entry.
        let mut prev: Option<u8> = None;
        for e in &mut entries {
            e.depth = e.depth.min(prev.map_or(0, |d| d + 1));
            prev = Some(e.depth);
        }
        self.toc = entries;
    }

    /// One entry per non-empty spine item: its first heading, else "Section N".
    fn synthesize_toc(&mut self) -> Vec<TocEntry> {
        let mut out = Vec::new();
        for idx in 0..self.spine.len() {
            let Ok(c) = self.chapter(idx) else { continue };
            if c.blocks.is_empty() {
                continue;
            }
            let title = c
                .blocks
                .iter()
                .find(|b| matches!(b.kind, BlockKind::Heading(_)))
                .map(headings::block_text)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| format!("Section {}", out.len() + 1));
            out.push(TocEntry { title, depth: 0, spine: idx, frag: None });
        }
        out
    }

    fn class_map(&mut self) -> &ClassMap {
        if self.classes.is_none() {
            let mut map = ClassMap::new();
            for p in self.css_paths.clone() {
                if let Ok(css) = self.read_string(&p) {
                    xhtml::parse_css(&css, &mut map);
                }
            }
            self.classes = Some(map);
        }
        self.classes.as_ref().unwrap()
    }

    /// The blocks of spine item `idx`, with clear titles promoted to headings.
    pub fn chapter(&mut self, idx: usize) -> Result<Converted, String> {
        let path = self.spine.get(idx).ok_or("spine index out of range")?.path.clone();
        let src = self.read_string(&path)?;
        let titles: Vec<String> = self.toc.iter().filter(|e| e.spine == idx).map(|e| e.title.clone()).collect();
        let styles = self.class_map();
        let mut c = xhtml::convert(&src, styles);
        headings::promote(&mut c.blocks, &c.classes, styles, &titles);
        Ok(c)
    }
}

/// (href, label, depth) for every navPoint.
fn parse_ncx(src: &str) -> Vec<(String, String, u8)> {
    let mut out = Vec::new();
    let mut rd = Reader::from_str(src);
    configure(&mut rd);
    let mut in_label = false;
    let mut label = String::new();
    let mut pending: Vec<String> = Vec::new(); // labels awaiting a content src (navPoint nesting)
    loop {
        match rd.read_event() {
            Ok(Event::Start(e)) => match local_name(&e).as_str() {
                "navpoint" => pending.push(String::new()),
                "navlabel" => {
                    in_label = true;
                    label.clear();
                }
                "content" => {
                    if let (Some(src), Some(l)) = (attr(&e, "src"), pending.last()) {
                        if !l.is_empty() {
                            out.push((src, l.clone(), (pending.len() - 1).min(255) as u8));
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref().to_ascii_lowercase().as_str() {
                "navlabel" => {
                    in_label = false;
                    if let Some(l) = pending.last_mut() {
                        *l = clean(&label);
                    }
                }
                "navpoint" => {
                    pending.pop();
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            Ok(ev) => {
                if in_label {
                    if let Some(t) = text_of(&ev) {
                        label.push_str(&t);
                    }
                }
            }
        }
    }
    out
}

/// (href, label, depth) for every link of the first `toc` nav (depth = `<ol>` nesting - 1).
fn parse_nav(src: &str) -> Vec<(String, String, u8)> {
    let mut out = Vec::new();
    let mut rd = Reader::from_str(src);
    configure(&mut rd);
    let mut nav_depth = 0;
    let mut seen_toc = false;
    let mut lists = 0usize;
    let mut href: Option<String> = None;
    let mut label = String::new();
    loop {
        match rd.read_event() {
            Ok(Event::Start(e)) => match local_name(&e).as_str() {
                "nav" => {
                    let ty = attr(&e, "type").unwrap_or_default();
                    if nav_depth == 0 && !seen_toc && (ty.is_empty() || ty.split_whitespace().any(|t| t == "toc")) {
                        nav_depth = 1;
                        seen_toc = true;
                    } else if nav_depth > 0 {
                        nav_depth += 1;
                    }
                }
                "ol" | "ul" if nav_depth > 0 => lists += 1,
                "a" if nav_depth > 0 => {
                    href = attr(&e, "href");
                    label.clear();
                }
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref().to_ascii_lowercase().as_str() {
                "nav" if nav_depth > 0 => {
                    nav_depth -= 1;
                    if nav_depth == 0 {
                        break;
                    }
                }
                "ol" | "ul" if nav_depth > 0 => lists = lists.saturating_sub(1),
                "a" => {
                    if let Some(h) = href.take() {
                        let l = clean(&label);
                        if !l.is_empty() {
                            out.push((h, l, lists.saturating_sub(1).min(255) as u8));
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            Ok(ev) => {
                if href.is_some() {
                    if let Some(t) = text_of(&ev) {
                        label.push_str(&t);
                    }
                }
            }
        }
    }
    out
}

/// A placeholder chapter body shown when a chapter cannot be loaded.
pub fn error_chapter(msg: &str) -> Converted {
    let blocks = vec![Block { kind: BlockKind::Para, spans: vec![Span { text: format!("[This section could not be loaded: {msg}]"), italic: true, bold: false }] }];
    Converted { blocks, classes: vec![String::new()], anchors: HashMap::new() }
}

/// Debug aid (`--dump-toc`): print the table of contents and how the first chapters' blocks were classified.
pub fn dump(path: &Path) -> Result<(), String> {
    let mut ep = Epub::open(path)?;
    ep.load_toc();
    println!("== {} ({} spine items)", path.file_name().and_then(|n| n.to_str()).unwrap_or("?"), ep.spine.len());
    println!("TOC entries: {}", ep.toc.len());
    for e in ep.toc.iter().take(8) {
        println!("  depth={} spine={} frag={:?} title={:?}", e.depth, e.spine, e.frag, e.title);
    }
    let mut shown = 0;
    for idx in 0..ep.spine.len() {
        if shown == 6 {
            break;
        }
        let c = ep.chapter(idx)?;
        if c.blocks.is_empty() {
            continue;
        }
        shown += 1;
        println!("  spine {idx} ({} blocks):", c.blocks.len());
        for b in c.blocks.iter().take(3) {
            let words: Vec<String> = headings::block_text(b).split_whitespace().take(6).map(String::from).collect();
            println!("    {:?}: {}", b.kind, words.join(" "));
        }
    }
    // Everything the heuristic promoted, across the whole book.
    let mut promoted = Vec::new();
    for idx in 0..ep.spine.len() {
        let src = ep.read_string(&ep.spine[idx].path.clone())?;
        let styles = ep.class_map();
        let raw = xhtml::convert(&src, styles).blocks;
        let c = ep.chapter(idx)?;
        for (i, (a, b)) in raw.iter().zip(&c.blocks).enumerate() {
            if a.kind != b.kind {
                let words: Vec<String> = headings::block_text(b).split_whitespace().take(8).map(String::from).collect();
                promoted.push(format!("spine {idx} ({}) block {i} {:?}: {}", ep.spine[idx].path, b.kind, words.join(" ")));
            }
        }
    }
    println!("promoted by heuristic: {}", promoted.len());
    for p in promoted.iter().take(40) {
        println!("  {p}");
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    /// A small synthetic EPUB: headings, class italics, nested styles, quote, list, hr, entities, broken markup.
    pub fn build_sample_epub() -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = SimpleFileOptions::default();
        let mut add = |name: &str, data: &str| {
            z.start_file(name, o).unwrap();
            z.write_all(data.as_bytes()).unwrap();
        };
        add("mimetype", "application/epub+zip");
        add("META-INF/container.xml", r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#);
        add("OEBPS/content.opf", r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Synthetic &amp; Test</dc:title><dc:creator>Ada Example</dc:creator><dc:creator>Second Author</dc:creator></metadata><manifest><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/><item id="css" href="style/book.css" media-type="text/css"/><item id="c1" href="text/ch%201.xhtml" media-type="application/xhtml+xml"/><item id="c2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/></manifest><spine toc="ncx"><itemref idref="c1"/><itemref idref="c2"/></spine></package>"#);
        add("OEBPS/toc.ncx", r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap><navPoint id="a"><navLabel><text>The First Chapter</text></navLabel><content src="text/ch%201.xhtml"/></navPoint><navPoint id="b"><navLabel><text>Second &amp; Last</text></navLabel><content src="text/ch2.xhtml#top"/></navPoint></navMap></ncx>"#);
        add("OEBPS/style/book.css", ".ital { font-style: italic; font-size: 3em }\np.strong, .heavy { font-weight: 700 }\n");
        add("OEBPS/text/ch 1.xhtml", r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title><style>p { color: red }</style></head><body>
<h1>Chapter One</h1>
<p>It was a <span class="ital">dark</span> and <em>stormy <strong>night</strong></em>; the rain fell in <b>torrents</b> &mdash; except at occasional intervals, when it was checked by a violent gust of wind. Caf&eacute;&nbsp;society &amp; &#8220;quotes&#8221; &hellip;</p>
<p>The second paragraph follows with the usual first-line indent, and contains a hard<br/>line break to prove it works, plus a considerably long sentence so that wrapping across several lines happens.</p>
<h2>A Subheading</h2>
<blockquote><p>A quoted passage that is set in from both sides, with <i>italic words</i> inside it.</p></blockquote>
<ul><li>First list item</li><li>Second list item with <span class="heavy">bold class</span> text that is long enough to wrap onto a second line for hanging indent</li></ul>
<p>* * *</p>
<p>After the scene break, no indent. <span class="ital">Italic from stylesheet.</span></p>
<hr/>
<p>After a rule. Broken markup follows: <em>unclosed italic
</p><p>Next paragraph survives</b></i> the stray end tags &amp; AT&T bare ampersand &unknown; end.</p>
</body></html>"#);
        add("OEBPS/text/ch2.xhtml", r#"<html><body><h3>Short One</h3><div>Loose div text becomes a paragraph.</div><p>Last paragraph of the synthetic book.</p></body></html>"#);
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn synthetic_epub_end_to_end() {
        let bytes = build_sample_epub();
        let path = std::env::temp_dir().join(format!("folio-test-{}.epub", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        if let Ok(out) = std::env::var("FOLIO_SYNTH_OUT") {
            std::fs::write(out, &bytes).unwrap();
        }
        let mut ep = Epub::open(&path).unwrap();
        ep.load_toc();
        std::fs::remove_file(&path).ok();
        assert_eq!(ep.title, "Synthetic & Test");
        assert_eq!(ep.author, "Ada Example");
        assert_eq!(ep.spine.len(), 2);
        assert_eq!(ep.spine[0].path, "OEBPS/text/ch 1.xhtml");
        assert_eq!(
            ep.toc,
            vec![
                TocEntry { title: "The First Chapter".into(), depth: 0, spine: 0, frag: None },
                TocEntry { title: "Second & Last".into(), depth: 0, spine: 1, frag: Some("top".into()) },
            ]
        );
        let c1 = ep.chapter(0).unwrap().blocks;
        let kinds: Vec<_> = c1.iter().map(|b| b.kind).collect();
        use BlockKind::*;
        assert_eq!(kinds, vec![Heading(1), Para, Para, Heading(2), Quote, ListItem, ListItem, SceneBreak, Para, SceneBreak, Para, Para]);
        // Class-based italics and bold from the stylesheet.
        assert!(c1[1].spans.iter().any(|s| s.text == "dark" && s.italic));
        assert!(c1[6].spans.iter().any(|s| s.text == "bold class" && s.bold));
        assert!(c1[1].spans[0].text.starts_with("It was a "));
        assert!(c1[1].spans.iter().any(|s| s.text.contains("\u{2014}")));
        assert!(c1[2].spans[0].text.contains("hard\nline break"));
        let c2 = ep.chapter(1).unwrap().blocks;
        assert_eq!(c2.len(), 3);
        assert_eq!(c2[1].kind, Para);
    }

    #[test]
    fn toc_is_synthesised_without_navigation() {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = SimpleFileOptions::default();
        let mut add = |name: &str, data: &str| {
            z.start_file(name, o).unwrap();
            z.write_all(data.as_bytes()).unwrap();
        };
        add("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="content.opf"/></rootfiles></container>"#);
        add("content.opf", r#"<package><metadata/><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" media-type="application/xhtml+xml"/><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/><itemref idref="c"/></spine></package>"#);
        add("a.xhtml", "<html><body><h1>Alpha</h1><p>Text.</p></body></html>");
        add("b.xhtml", "<html><body></body></html>");
        add("c.xhtml", "<html><body><p>Plain text only.</p></body></html>");
        let path = std::env::temp_dir().join(format!("folio-synth-toc-{}.epub", std::process::id()));
        std::fs::write(&path, z.finish().unwrap().into_inner()).unwrap();
        let mut ep = Epub::open(&path).unwrap();
        ep.load_toc();
        std::fs::remove_file(&path).ok();
        let got: Vec<(&str, usize)> = ep.toc.iter().map(|e| (e.title.as_str(), e.spine)).collect();
        assert_eq!(got, vec![("Alpha", 0), ("Section 2", 2)]);
    }

    #[test]
    fn nav_nesting_and_fragments() {
        let nav = r#"<html xmlns:epub="x"><body><nav epub:type="landmarks"><ol><li><a href="cover.xhtml">Cover</a></li></ol></nav>
<nav epub:type="toc"><ol><li><a href="a.xhtml">Part <i>One</i></a><ol><li><a href="b%201.xhtml#s%2D1">Ch 1</a></li><li><a href="c.xhtml">Ch 2</a><ol><li><a href="c.xhtml#x">Sec</a></li></ol></li></ol></li><li><a href="d.xhtml">Epilogue</a></li></ol></nav></body></html>"#;
        let got = parse_nav(nav);
        let flat: Vec<(&str, &str, u8)> = got.iter().map(|(h, l, d)| (h.as_str(), l.as_str(), *d)).collect();
        assert_eq!(
            flat,
            vec![
                ("a.xhtml", "Part One", 0),
                ("b%201.xhtml#s%2D1", "Ch 1", 1),
                ("c.xhtml", "Ch 2", 1),
                ("c.xhtml#x", "Sec", 2),
                ("d.xhtml", "Epilogue", 0)
            ]
        );
        assert_eq!(fragment("b%201.xhtml#s%2D1").as_deref(), Some("s-1"));
        assert_eq!(fragment("b.xhtml#"), None);
        assert_eq!(fragment("b.xhtml"), None);
        let ncx = r#"<ncx><navMap><navPoint id="1"><navLabel><text>One</text></navLabel><content src="a.html"/><navPoint id="2"><navLabel><text>One.1</text></navLabel><content src="a.html#k"/></navPoint></navPoint><navPoint id="3"><navLabel><text>Two</text></navLabel><content src="b.html"/></navPoint></navMap></ncx>"#;
        let got = parse_ncx(ncx);
        let depths: Vec<u8> = got.iter().map(|g| g.2).collect();
        assert_eq!(depths, vec![0, 1, 0]);
        assert_eq!(got[1].0, "a.html#k");
    }

    #[test]
    fn path_helpers() {
        assert_eq!(resolve("OEBPS/text", "../img/a%20b.xhtml#frag"), "OEBPS/img/a b.xhtml");
        assert_eq!(percent_decode("a%2"), "a%2");
        assert_eq!(percent_decode("%e2%80%99"), "\u{2019}");
    }
}
