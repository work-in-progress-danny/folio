//! Finding books and caching their metadata in `<state-dir>/library.tsv`.

use crate::epub::Epub;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub mtime: u64,
    pub title: String,
    pub author: String,
}

impl Entry {
    /// Title for display: metadata title, else the file name.
    pub fn display_title(&self) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        Path::new(&self.path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| self.path.clone())
    }
}

pub struct Found {
    pub path: PathBuf,
    pub size: u64,
    pub mtime: u64,
}

/// Recursively list `*.epub` files, skipping dot-files and `*.kepub.epub`.
pub fn walk(root: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    walk_into(root, &mut out);
    out
}

fn walk_into(dir: &Path, out: &mut Vec<Found>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = e.path();
        let Ok(md) = std::fs::metadata(&path) else { continue };
        if md.is_dir() {
            walk_into(&path, out);
        } else {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".epub") && !lower.ends_with(".kepub.epub") {
                let mtime = md
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                out.push(Found { path, size: md.len(), mtime });
            }
        }
    }
}

fn field(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

pub fn load_cache(dir: &Path) -> HashMap<String, Entry> {
    let mut map = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(dir.join("library.tsv")) {
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() != 5 {
                continue;
            }
            if let (Ok(size), Ok(mtime)) = (f[1].parse(), f[2].parse()) {
                map.insert(
                    f[0].to_string(),
                    Entry { path: f[0].to_string(), size, mtime, title: f[3].to_string(), author: f[4].to_string() },
                );
            }
        }
    }
    map
}

pub fn save_cache(dir: &Path, entries: &[Entry]) {
    let mut text = String::new();
    for e in entries {
        text.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", field(&e.path), e.size, e.mtime, field(&e.title), field(&e.author)));
    }
    let file = dir.join("library.tsv");
    let tmp = dir.join("library.tsv.tmp");
    if let Err(e) = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &file)) {
        log!("library cache save: {e}");
    }
}

/// Cached entry if path, size and mtime all match.
pub fn cached<'a>(cache: &'a HashMap<String, Entry>, f: &Found) -> Option<&'a Entry> {
    cache.get(f.path.to_string_lossy().as_ref()).filter(|e| e.size == f.size && e.mtime == f.mtime)
}

/// Read metadata of one book (slow: opens the zip).
pub fn read_entry(f: &Found) -> Entry {
    let path = f.path.to_string_lossy().into_owned();
    let (title, author) = match Epub::open(&f.path) {
        Ok(ep) => (ep.title, ep.author),
        Err(e) => {
            log!("metadata {}: {e}", f.path.display());
            (String::new(), String::new())
        }
    };
    Entry { path, size: f.size, mtime: f.mtime, title: field(&title), author: field(&author) }
}
