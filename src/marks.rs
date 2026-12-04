//! Per-book mark: `<state-dir>/marks.tsv`, one `path<TAB>spine<TAB>block<TAB>word` line per book
//! that has a marked word. A book without a line has no mark.

use crate::state::Pos;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Marks {
    file: PathBuf,
    map: HashMap<String, Pos>,
}

impl Marks {
    pub fn load(dir: &Path) -> Marks {
        let file = dir.join("marks.tsv");
        let map = std::fs::read_to_string(&file).map(|t| Self::parse(&t)).unwrap_or_default();
        Marks { file, map }
    }

    /// Lines that are malformed are skipped.
    fn parse(text: &str) -> HashMap<String, Pos> {
        let mut map = HashMap::new();
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() != 4 {
                continue;
            }
            if let (Ok(spine), Ok(block), Ok(word)) = (f[1].parse::<usize>(), f[2].parse::<usize>(), f[3].parse::<usize>()) {
                map.insert(f[0].to_string(), Pos { spine, block, word });
            }
        }
        map
    }

    fn to_text(&self) -> String {
        let mut keys: Vec<&String> = self.map.keys().collect();
        keys.sort();
        let mut text = String::new();
        for k in keys {
            let p = self.map[k];
            text.push_str(&format!("{k}\t{}\t{}\t{}\n", p.spine, p.block, p.word));
        }
        text
    }

    pub fn get(&self, key: &str) -> Option<Pos> {
        self.map.get(key).copied()
    }

    /// Set (or with `None` remove) the mark of a book and write the file (temp file + rename).
    pub fn set(&mut self, key: &str, mark: Option<Pos>) {
        match mark {
            Some(p) => {
                self.map.insert(key.to_string(), p);
            }
            None => {
                self.map.remove(key);
            }
        }
        let tmp = self.file.with_extension("tsv.tmp");
        let res = std::fs::write(&tmp, self.to_text()).and_then(|_| std::fs::rename(&tmp, &self.file));
        if let Err(e) = res {
            log!("marks save {}: {e}", self.file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_good_lines_and_skips_bad_ones() {
        let m = Marks::parse("a.epub\t1\t2\t3\nb.epub\tx\t2\t3\nc.epub\t1\t2\nbad\nd.epub\t0\t0\t0\ne.epub\t1\t2\t3\t4\n\n");
        assert_eq!(m.len(), 2);
        assert_eq!(m["a.epub"], Pos { spine: 1, block: 2, word: 3 });
        assert_eq!(m["d.epub"], Pos { spine: 0, block: 0, word: 0 });
    }

    #[test]
    fn round_trips_through_the_file() {
        let dir = std::env::temp_dir().join(format!("folio-marks-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut m = Marks::load(&dir);
        assert!(m.get("x").is_none());
        m.set("x.epub", Some(Pos { spine: 1, block: 2, word: 3 }));
        m.set("y z.epub", Some(Pos { spine: 0, block: 0, word: 9 }));
        m.set("x.epub", Some(Pos { spine: 4, block: 5, word: 6 }));
        let d = Marks::load(&dir);
        assert_eq!(d.get("x.epub"), Some(Pos { spine: 4, block: 5, word: 6 }));
        assert_eq!(d.get("y z.epub"), Some(Pos { spine: 0, block: 0, word: 9 }));
        assert_eq!(std::fs::read_to_string(dir.join("marks.tsv")).unwrap(), "x.epub\t4\t5\t6\ny z.epub\t0\t0\t9\n");
        m.set("x.epub", None);
        let d = Marks::load(&dir);
        assert!(d.get("x.epub").is_none());
        assert_eq!(d.get("y z.epub"), Some(Pos { spine: 0, block: 0, word: 9 }));
        assert!(!dir.join("marks.tsv.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_is_empty() {
        let dir = std::env::temp_dir().join(format!("folio-marks-none-{}", std::process::id()));
        assert!(Marks::load(&dir).get("a").is_none());
    }
}
