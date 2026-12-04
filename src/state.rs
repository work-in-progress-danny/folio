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
        let mut map = HashMap::new();
        if let Ok(text) = std::fs::read_to_string(&file) {
            for line in text.lines() {
                let f: Vec<&str> = line.split('\t').collect();
                if f.len() != 5 {
                    continue;
                }
                if let (Ok(spine), Ok(block), Ok(word), Ok(opened)) =
                    (f[1].parse(), f[2].parse(), f[3].parse(), f[4].parse())
                {
                    map.insert(f[0].to_string(), BookState { pos: Pos { spine, block, word }, opened });
                }
            }
        }
        State { file, map }
    }

    pub fn get(&self, key: &str) -> Option<BookState> {
        self.map.get(key).copied()
    }

    /// Record a position and write the file (temp file + rename).
    pub fn set(&mut self, key: &str, pos: Pos) {
        self.map.insert(key.to_string(), BookState { pos, opened: now() });
        self.save();
    }

    fn save(&self) {
        let mut text = String::new();
        for (k, v) in &self.map {
            text.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", k, v.pos.spine, v.pos.block, v.pos.word, v.opened));
        }
        let tmp = self.file.with_extension("tsv.tmp");
        let res = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &self.file));
        if let Err(e) = res {
            log!("state save {}: {e}", self.file.display());
        }
    }
}
