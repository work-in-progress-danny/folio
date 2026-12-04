//! Persistent text settings: `<state-dir>/settings.tsv` (`key<TAB>value` lines).

use std::path::{Path, PathBuf};

pub const SIZE_MIN: u32 = 28;
pub const SIZE_MAX: u32 = 60;
pub const SIZE_STEP: u32 = 2;
pub const SIZE_DEFAULT: u32 = 40;
/// Line height is kept in hundredths (145 = 1.45) to avoid float drift.
pub const LH_MIN: u32 = 120;
pub const LH_MAX: u32 = 180;
pub const LH_STEP: u32 = 5;
pub const LH_DEFAULT: u32 = 145;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Family name; empty means "built-in".
    pub font: String,
    /// Body text size in pixels.
    pub size: u32,
    /// Line height in hundredths of the text size.
    pub line_x100: u32,
    /// Unknown keys, preserved on save.
    extra: Vec<(String, String)>,
    file: PathBuf,
}

fn snap(v: u32, min: u32, max: u32, step: u32) -> u32 {
    let v = v.clamp(min, max);
    (min + ((v - min) + step / 2) / step * step).min(max)
}

impl Settings {
    pub fn defaults(dir: &Path) -> Settings {
        Settings {
            font: String::new(),
            size: SIZE_DEFAULT,
            line_x100: LH_DEFAULT,
            extra: Vec::new(),
            file: dir.join("settings.tsv"),
        }
    }

    pub fn load(dir: &Path) -> Settings {
        let mut s = Settings::defaults(dir);
        if let Ok(text) = std::fs::read_to_string(&s.file) {
            s.apply_text(&text);
        }
        s
    }

    /// Parse `text` over the current values; bad values keep the default.
    fn apply_text(&mut self, text: &str) {
        for line in text.lines() {
            let Some((k, v)) = line.split_once('\t') else { continue };
            let v = v.trim();
            match k {
                "font" => self.font = v.to_string(),
                "size" => {
                    if let Ok(n) = v.parse::<u32>() {
                        self.size = snap(n, SIZE_MIN, SIZE_MAX, SIZE_STEP);
                    }
                }
                "line_height" => {
                    if let Ok(f) = v.parse::<f32>() {
                        if f.is_finite() && f > 0.0 {
                            self.line_x100 = snap((f * 100.0).round() as u32, LH_MIN, LH_MAX, LH_STEP);
                        }
                    }
                }
                _ if !k.is_empty() => self.extra.push((k.to_string(), v.to_string())),
                _ => {}
            }
        }
    }

    pub fn line_ratio(&self) -> f32 {
        self.line_x100 as f32 / 100.0
    }

    pub fn line_label(&self) -> String {
        format!("{:.2}", self.line_ratio())
    }

    pub fn change_size(&mut self, up: bool) {
        let v = if up { self.size + SIZE_STEP } else { self.size.saturating_sub(SIZE_STEP) };
        self.size = v.clamp(SIZE_MIN, SIZE_MAX);
    }

    pub fn change_line(&mut self, up: bool) {
        let v = if up { self.line_x100 + LH_STEP } else { self.line_x100.saturating_sub(LH_STEP) };
        self.line_x100 = v.clamp(LH_MIN, LH_MAX);
    }

    fn to_text(&self) -> String {
        let mut t = format!("font\t{}\nsize\t{}\nline_height\t{:.2}\n", self.font, self.size, self.line_ratio());
        for (k, v) in &self.extra {
            t.push_str(&format!("{k}\t{v}\n"));
        }
        t
    }

    /// Write the file (temp file + rename).
    pub fn save(&self) {
        let tmp = self.file.with_extension("tsv.tmp");
        let res = std::fs::write(&tmp, self.to_text()).and_then(|_| std::fs::rename(&tmp, &self.file));
        if let Err(e) = res {
            log!("settings save {}: {e}", self.file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Settings {
        let mut s = Settings::defaults(Path::new("/nonexistent"));
        s.apply_text(text);
        s
    }

    #[test]
    fn defaults() {
        let s = parse("");
        assert_eq!((s.size, s.line_x100, s.font.as_str()), (40, 145, ""));
    }

    #[test]
    fn parse_and_clamp() {
        let s = parse("font\tBitter\nsize\t100\nline_height\t0.5\n");
        assert_eq!((s.font.as_str(), s.size, s.line_x100), ("Bitter", 60, 120));
        let s = parse("size\t3\nline_height\t9\n");
        assert_eq!((s.size, s.line_x100), (28, 180));
        let s = parse("size\t41\nline_height\t1.47\n");
        assert_eq!((s.size, s.line_x100), (42, 145));
    }

    #[test]
    fn garbage_falls_back() {
        let s = parse("size\tabc\nline_height\tnan\n\u{0}\u{1}junk\nsize\n");
        assert_eq!((s.size, s.line_x100), (40, 145));
    }

    #[test]
    fn corrupt_file_gives_defaults() {
        let dir = std::env::temp_dir().join(format!("folio-settings-corrupt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.tsv"), [0xffu8, 0xfe, 0x00, 0x80]).unwrap();
        let s = Settings::load(&dir);
        assert_eq!((s.size, s.line_x100), (40, 145));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn steps_stop_at_limits() {
        let mut s = parse("");
        for _ in 0..50 {
            s.change_size(true);
            s.change_line(true);
        }
        assert_eq!((s.size, s.line_x100), (60, 180));
        for _ in 0..50 {
            s.change_size(false);
            s.change_line(false);
        }
        assert_eq!((s.size, s.line_x100), (28, 120));
    }

    #[test]
    fn round_trip_keeps_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("folio-settings-rt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Settings::defaults(&dir);
        s.apply_text("future\tvalue\n");
        s.font = "Charis SIL".into();
        s.change_size(true);
        s.change_line(false);
        s.save();
        let back = Settings::load(&dir);
        assert_eq!(back, s);
        assert_eq!((back.size, back.line_x100), (42, 140));
        assert!(std::fs::read_to_string(dir.join("settings.tsv")).unwrap().contains("future\tvalue"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
