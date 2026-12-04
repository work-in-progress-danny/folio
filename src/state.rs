//! Persistent reading positions: `<state-dir>/state.tsv`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
    pub spine: usize,
    pub block: usize,
    pub word: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct BookState {
    pub pos: Pos,
    /// Unix seconds when last opened or turned.
    pub opened: u64,
    /// Reading progress 0..=100 (100 only on the very last page); None for old entries.
    pub percent: Option<u8>,
}

pub struct State {
    file: PathBuf,
    map: HashMap<String, BookState>,
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl State {
    pub fn load(dir: &Path) -> State {
        let file = dir.join("state.tsv");
        let map = std::fs::read_to_string(&file).map(|t| Self::parse(&t)).unwrap_or_default();
        State { file, map }
    }

    /// Lines of 5 fields (no percent) or 6 fields (with percent); others are skipped.
    fn parse(text: &str) -> HashMap<String, BookState> {
        let mut map = HashMap::new();
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() != 5 && f.len() != 6 {
                continue;
            }
            // An unreadable percent only loses the percent, not the position.
            let percent = f.get(5).and_then(|p| p.parse::<u8>().ok()).map(|p| p.min(100));
            if let (Ok(spine), Ok(block), Ok(word), Ok(opened)) = (f[1].parse(), f[2].parse(), f[3].parse(), f[4].parse()) {
                map.insert(f[0].to_string(), BookState { pos: Pos { spine, block, word }, opened, percent });
            }
        }
        map
    }

    fn to_text(&self) -> String {
        let mut text = String::new();
        for (k, v) in &self.map {
            text.push_str(&format!("{}\t{}\t{}\t{}\t{}", k, v.pos.spine, v.pos.block, v.pos.word, v.opened));
            if let Some(p) = v.percent {
                text.push_str(&format!("\t{p}"));
            }
            text.push('\n');
        }
        text
    }

    pub fn get(&self, key: &str) -> Option<BookState> {
        self.map.get(key).copied()
    }

    /// Record a position and progress and write the file (temp file + rename).
    pub fn set(&mut self, key: &str, pos: Pos, percent: u8) {
        self.map.insert(key.to_string(), BookState { pos, opened: now(), percent: Some(percent.min(100)) });
        self.save();
    }

    fn save(&self) {
        let text = self.to_text();
        let tmp = self.file.with_extension("tsv.tmp");
        let res = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &self.file));
        if let Err(e) = res {
            log!("state save {}: {e}", self.file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_five_and_six_field_lines() {
        let m = State::parse("a.epub\t1\t2\t3\t1000\nb.epub\t0\t5\t6\t2000\t41\nc.epub\t0\t0\t0\t3\t100\nbad\t1\n");
        assert_eq!(m.len(), 3);
        assert_eq!(m["a.epub"].percent, None);
        assert_eq!(m["a.epub"].pos, Pos { spine: 1, block: 2, word: 3 });
        assert_eq!(m["b.epub"].percent, Some(41));
        assert_eq!(m["b.epub"].opened, 2000);
        assert_eq!(m["c.epub"].percent, Some(100));
    }

    #[test]
    fn bad_percent_keeps_position() {
        let m = State::parse("a.epub\t1\t2\t3\t1000\tabc\nb.epub\t4\t5\t6\t7\t\nc.epub\t0\t0\t0\t1\t999\n");
        assert_eq!(m.len(), 3);
        assert_eq!(m["a.epub"].pos, Pos { spine: 1, block: 2, word: 3 });
        assert_eq!(m["a.epub"].percent, None);
        assert_eq!(m["b.epub"].percent, None);
        assert_eq!(m["c.epub"].percent, None);
    }

    #[test]
    fn round_trips_with_and_without_percent() {
        let dir = std::env::temp_dir().join(format!("folio-state-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = State::load(&dir);
        s.set("x.epub", Pos { spine: 2, block: 3, word: 4 }, 57);
        s.map.insert("old.epub".into(), BookState { pos: Pos { spine: 0, block: 0, word: 0 }, opened: 9, percent: None });
        s.save();
        let text = std::fs::read_to_string(dir.join("state.tsv")).unwrap();
        assert!(text.lines().any(|l| l.starts_with("x.epub\t2\t3\t4\t") && l.ends_with("\t57")));
        assert!(text.lines().any(|l| l == "old.epub\t0\t0\t0\t9"));
        let t = State::load(&dir);
        assert_eq!(t.get("x.epub").unwrap().percent, Some(57));
        assert_eq!(t.get("x.epub").unwrap().pos, Pos { spine: 2, block: 3, word: 4 });
        assert_eq!(t.get("old.epub").unwrap().percent, None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
