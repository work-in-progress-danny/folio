//! Per-book cover choice: `<state-dir>/covers.tsv`, one `path<TAB>style-key<TAB>variation` line per
//! book that has a chosen cover. A book without a line uses the automatic cover.

use crate::ascii_cover::Style;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub style: Style,
    pub variation: u32,
}

pub struct Covers {
    file: PathBuf,
    map: HashMap<String, Choice>,
}

impl Covers {
    pub fn load(dir: &Path) -> Covers {
        let file = dir.join("covers.tsv");
        let map = std::fs::read_to_string(&file).map(|t| Self::parse(&t)).unwrap_or_default();
        Covers { file, map }
    }

    /// Lines that are malformed or name an unknown style are skipped.
    fn parse(text: &str) -> HashMap<String, Choice> {
        let mut map = HashMap::new();
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() != 3 {
                continue;
            }
            if let (Some(style), Ok(variation)) = (Style::from_key(f[1]), f[2].parse::<u32>()) {
                map.insert(f[0].to_string(), Choice { style, variation });
            }
        }
        map
    }

    fn to_text(&self) -> String {
        let mut keys: Vec<&String> = self.map.keys().collect();
        keys.sort();
        let mut text = String::new();
        for k in keys {
            let c = self.map[k];
            text.push_str(&format!("{k}\t{}\t{}\n", c.style.key(), c.variation));
        }
        text
    }

    pub fn get(&self, key: &str) -> Option<Choice> {
        self.map.get(key).copied()
    }

    /// Record a choice and write the file (temp file + rename).
    pub fn set(&mut self, key: &str, choice: Choice) {
        self.map.insert(key.to_string(), choice);
        let tmp = self.file.with_extension("tsv.tmp");
        let res = std::fs::write(&tmp, self.to_text()).and_then(|_| std::fs::rename(&tmp, &self.file));
        if let Err(e) = res {
            log!("covers save {}: {e}", self.file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_good_lines_and_skips_bad_ones() {
        let m = Covers::parse("a.epub\twarped-noise\t3\nb.epub\tnope\t1\nc.epub\tmaze\tx\nd.epub\tmaze\nbad\ne.epub\tjulia\t0\n\n");
        assert_eq!(m.len(), 2);
        assert_eq!(m["a.epub"], Choice { style: Style::WarpedNoise, variation: 3 });
        assert_eq!(m["e.epub"], Choice { style: Style::Julia, variation: 0 });
    }

    #[test]
    fn round_trips_through_the_file() {
        let dir = std::env::temp_dir().join(format!("folio-covers-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Covers::load(&dir);
        assert!(c.get("x").is_none());
        c.set("x.epub", Choice { style: Style::Chladni, variation: 2 });
        c.set("y z.epub", Choice { style: Style::Voronoi, variation: 0 });
        c.set("x.epub", Choice { style: Style::Voronoi, variation: 5 });
        let d = Covers::load(&dir);
        assert_eq!(d.get("x.epub"), Some(Choice { style: Style::Voronoi, variation: 5 }));
        assert_eq!(d.get("y z.epub"), Some(Choice { style: Style::Voronoi, variation: 0 }));
        assert!(dir.join("covers.tsv").exists());
        assert!(!dir.join("covers.tsv.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removed_style_keys_are_skipped() {
        let m = Covers::parse("a.epub\trule-30\t1\nb.epub\tridgelines\t0\nc.epub\tdiamonds\t2\nd.epub\trule-90\t0\ne.epub\tmaze\t4\n");
        assert_eq!(m.len(), 1);
        assert_eq!(m["e.epub"], Choice { style: Style::Maze, variation: 4 });
    }

    #[test]
    fn missing_file_is_empty() {
        let dir = std::env::temp_dir().join(format!("folio-covers-none-{}", std::process::id()));
        assert!(Covers::load(&dir).get("a").is_none());
    }
}
