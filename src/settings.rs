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
pub const LIGHT_STEP: u32 = 5;
pub const LIGHT_DEFAULT: u32 = 20;
pub const WARMTH_DEFAULT: u32 = 0;
/// Selectable idle times before auto sleep, in minutes (0 = never).
pub const AUTO_SLEEP_CHOICES: [u32; 5] = [0, 5, 10, 15, 30];
pub const AUTO_SLEEP_DEFAULT: u32 = 5;
/// Minutes asleep before powering off (0 = never).
pub const POWER_OFF_DEFAULT: u32 = 180;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Family name; empty means "built-in".
    pub font: String,
    /// Body text size in pixels.
    pub size: u32,
    /// Line height in hundredths of the text size.
    pub line_x100: u32,
    /// Frontlight brightness 0-100.
    pub light: u32,
    /// Frontlight warmth 0-100.
    pub warmth: u32,
    /// Frontlight switched on (the light and warmth values are kept while it is off).
    pub backlight: bool,
    /// Minutes without touch before sleeping; 0 = never.
    pub auto_sleep_min: u32,
    /// Minutes asleep before the device powers off; 0 = never. No UI.
    pub power_off_min: u32,
    /// Show the time in the reader footer centre.
    pub footer_clock: bool,
    /// Unknown keys, preserved on save.
    extra: Vec<(String, String)>,
    file: PathBuf,
}

fn nearest_choice(n: u32) -> u32 {
    *AUTO_SLEEP_CHOICES.iter().min_by_key(|&&c| c.abs_diff(n)).unwrap()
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
            light: LIGHT_DEFAULT,
            warmth: WARMTH_DEFAULT,
            backlight: true,
            auto_sleep_min: AUTO_SLEEP_DEFAULT,
            power_off_min: POWER_OFF_DEFAULT,
            footer_clock: false,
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
                "light" => {
                    if let Ok(n) = v.parse::<u32>() {
                        self.light = snap(n, 0, 100, LIGHT_STEP);
                    }
                }
                "warmth" => {
                    if let Ok(n) = v.parse::<u32>() {
                        self.warmth = snap(n, 0, 100, LIGHT_STEP);
                    }
                }
                "backlight" => match v.to_ascii_lowercase().as_str() {
                    "1" | "true" | "on" | "yes" => self.backlight = true,
                    "0" | "false" | "off" | "no" => self.backlight = false,
                    _ => {}
                },
                "auto_sleep_min" => {
                    if let Ok(n) = v.parse::<u32>() {
                        self.auto_sleep_min = nearest_choice(n);
                    }
                }
                "power_off_min" => {
                    if let Ok(n) = v.parse::<u32>() {
                        self.power_off_min = n.min(100_000);
                    }
                }
                "footer_clock" => match v.to_ascii_lowercase().as_str() {
                    "1" | "true" | "on" | "yes" => self.footer_clock = true,
                    "0" | "false" | "off" | "no" => self.footer_clock = false,
                    _ => {}
                },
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

    /// Brightness to send to the hardware: `light`, or 0 with the backlight off.
    pub fn effective_light(&self) -> u32 {
        if self.backlight {
            self.light
        } else {
            0
        }
    }

    #[cfg(test)] // only the tests step the light now; the menus set a level
    pub fn change_light(&mut self, up: bool) {
        let v = if up { self.light + LIGHT_STEP } else { self.light.saturating_sub(LIGHT_STEP) };
        self.light = v.min(100);
    }

    #[cfg(test)]
    pub fn change_warmth(&mut self, up: bool) {
        let v = if up { self.warmth + LIGHT_STEP } else { self.warmth.saturating_sub(LIGHT_STEP) };
        self.warmth = v.min(100);
    }

    /// Step through `AUTO_SLEEP_CHOICES`, stopping at the ends.
    pub fn change_auto_sleep(&mut self, up: bool) {
        let i = AUTO_SLEEP_CHOICES.iter().position(|&c| c == self.auto_sleep_min).unwrap_or(0);
        let i = if up { (i + 1).min(AUTO_SLEEP_CHOICES.len() - 1) } else { i.saturating_sub(1) };
        self.auto_sleep_min = AUTO_SLEEP_CHOICES[i];
    }

    pub fn auto_sleep_label(&self) -> String {
        if self.auto_sleep_min == 0 {
            "Off".to_string()
        } else {
            format!("{} min", self.auto_sleep_min)
        }
    }

    fn to_text(&self) -> String {
        let mut t = format!("font\t{}\nsize\t{}\nline_height\t{:.2}\n", self.font, self.size, self.line_ratio());
        t.push_str(&format!(
            "light\t{}\nwarmth\t{}\nbacklight\t{}\nauto_sleep_min\t{}\nfooter_clock\t{}\n",
            self.light, self.warmth, self.backlight as u8, self.auto_sleep_min, self.footer_clock as u8
        ));
        t.push_str(&format!("power_off_min\t{}\n", self.power_off_min));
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

    #[test]
    fn power_keys_defaults_and_parse() {
        let s = parse("");
        assert_eq!((s.light, s.warmth, s.auto_sleep_min, s.footer_clock), (20, 0, 5, false));
        let s = parse("light\t47\nwarmth\t250\nauto_sleep_min\t14\nfooter_clock\ton\n");
        assert_eq!((s.light, s.warmth, s.auto_sleep_min, s.footer_clock), (45, 100, 15, true));
        let s = parse("light\tx\nauto_sleep_min\t-3\nfooter_clock\tmaybe\n");
        assert_eq!((s.light, s.auto_sleep_min, s.footer_clock), (20, 5, false));
    }

    #[test]
    fn backlight_parse_and_effective_light() {
        let s = parse("");
        assert!(s.backlight);
        assert_eq!(s.effective_light(), 20);
        for (v, want) in [("1", true), ("true", true), ("on", true), ("YES", true), ("0", false), ("false", false), ("off", false), ("no", false)] {
            assert_eq!(parse(&format!("backlight\t{v}\n")).backlight, want, "{v}");
        }
        assert!(parse("backlight\tmaybe\n").backlight, "bad value keeps the default");
        let s = parse("light\t60\nbacklight\t0\n");
        assert_eq!((s.light, s.effective_light()), (60, 0));
    }

    #[test]
    fn backlight_round_trip() {
        let dir = std::env::temp_dir().join(format!("folio-settings-backlight-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Settings::defaults(&dir);
        s.light = 35;
        s.backlight = false;
        s.save();
        let text = std::fs::read_to_string(dir.join("settings.tsv")).unwrap();
        assert!(text.contains("backlight\t0\n") && text.contains("light\t35\n"));
        let back = Settings::load(&dir);
        assert_eq!(back, s);
        assert_eq!(back.effective_light(), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn power_keys_steps() {
        let mut s = parse("");
        for _ in 0..30 {
            s.change_light(true);
            s.change_warmth(true);
            s.change_auto_sleep(true);
        }
        assert_eq!((s.light, s.warmth, s.auto_sleep_min), (100, 100, 30));
        for _ in 0..30 {
            s.change_light(false);
            s.change_warmth(false);
            s.change_auto_sleep(false);
        }
        assert_eq!((s.light, s.warmth, s.auto_sleep_min), (0, 0, 0));
        assert_eq!(s.auto_sleep_label(), "Off");
        s.change_auto_sleep(true);
        assert_eq!(s.auto_sleep_label(), "5 min");
    }

    #[test]
    fn power_off_min_default_and_parse() {
        assert_eq!(parse("").power_off_min, 180);
        assert_eq!(parse("power_off_min\t0\n").power_off_min, 0);
        assert_eq!(parse("power_off_min\t90\n").power_off_min, 90);
        assert_eq!(parse("power_off_min\tx\n").power_off_min, 180);
        assert_eq!(parse("").auto_sleep_min, 5);
    }

    #[test]
    fn power_keys_round_trip() {
        let dir = std::env::temp_dir().join(format!("folio-settings-power-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Settings::defaults(&dir);
        s.light = 65;
        s.warmth = 35;
        s.auto_sleep_min = 0;
        s.footer_clock = true;
        s.power_off_min = 45;
        s.save();
        let text = std::fs::read_to_string(dir.join("settings.tsv")).unwrap();
        assert!(text.contains("light\t65\n") && text.contains("warmth\t35\n"));
        assert!(text.contains("auto_sleep_min\t0\n") && text.contains("footer_clock\t1\n"));
        let back = Settings::load(&dir);
        assert_eq!(back, s);
        std::fs::remove_dir_all(&dir).ok();
    }
}
