//! The menu panels. The top panel is shared by the library and the reader: drawn over the top of
//! the screen, full width, ending in a heavy rule, with a row of buttons (two or three in the
//! library, four in the reader). The library's top panel also holds the frontlight rows; the
//! reader has them in a separate `LightPanel` flush with the bottom of the screen. Geometry lives
//! in `Layout`, `LightRows` and `LightPanel`, used by both drawing and hit testing.

use crate::display::{Rect, Refresh};
use crate::gfx::Face;
use crate::icons::Glyph;
use crate::ui::*;

/// Width of the status area (right-aligned text of about "HH:MM · NN%" plus the charging bolt).
const STATUS_W: i32 = 190;
const BTN_H: i32 = 100;
const BTN_GAP: i32 = 20;
/// Page margin of the reader variant: the same as the reading page's text.
pub const READER_MARGIN: i32 = 48;
/// Page margin of the library variant.
pub const LIBRARY_MARGIN: i32 = 40;
/// Library header geometry (the menu button and the status left of it).
const ICON_W: i32 = 180;
const RULE_H: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Library,
    Reader,
}

impl Kind {
    /// Left and right page margin of this variant.
    pub fn margin(self) -> i32 {
        match self {
            Kind::Library => LIBRARY_MARGIN,
            Kind::Reader => READER_MARGIN,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// The backlight on/off key.
    Power,
    LightDown,
    LightUp,
    WarmDown,
    WarmUp,
    /// One of the buttons, left to right.
    Button(usize),
    /// The close button (library variant only).
    Close,
    /// On a panel but on nothing.
    Inside,
    /// Off the panels.
    Outside,
}

/// A button of the library menu. The list from `library_buttons` is what is drawn and what a tap
/// maps to, so the two cannot drift apart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibButton {
    Text,
    Usb,
    Wifi,
}

impl LibButton {
    pub fn label(self) -> &'static str {
        match self {
            LibButton::Text => "Aa Text",
            LibButton::Usb => "USB",
            LibButton::Wifi => "Wi-Fi",
        }
    }

    pub fn action(self) -> Action {
        match self {
            LibButton::Text => Action::OpenSettings,
            LibButton::Usb => Action::OpenUsb,
            LibButton::Wifi => Action::OpenWifi,
        }
    }
}

/// The library menu's buttons, left to right (Wi-Fi only when its transfer is installed).
pub fn library_buttons(wifi: bool) -> Vec<LibButton> {
    let mut v = vec![LibButton::Text, LibButton::Usb];
    if wifi {
        v.push(LibButton::Wifi);
    }
    v
}

/// Hit box of a light control: this wide, at its key's outer edge, as tall as its row.
const CTRL_HIT_W: i32 = 130;
/// Gap between a key and the bar or text beside it.
const KEY_GAP: i32 = 28;

/// The backlight, light and warmth rows (backlight and light only without warmth hardware), each
/// `row_h` tall and `gap` apart, starting at `y`. Shared by the library's top panel and the
/// reader's bottom panel.
#[derive(Clone, Copy, Debug)]
pub struct LightRows {
    pub y: i32,
    pub row_h: i32,
    pub gap: i32,
    pub margin: i32,
    pub warmth: bool,
}

/// Row numbers.
const ROW_POWER: i32 = 0;
const ROW_LIGHT: i32 = 1;
const ROW_WARM: i32 = 2;

impl LightRows {
    pub fn count(&self) -> i32 {
        if self.warmth {
            3
        } else {
            2
        }
    }

    /// Height of all rows together.
    pub fn height(&self) -> i32 {
        self.count() * self.row_h + (self.count() - 1) * self.gap
    }

    pub fn row_y(&self, row: i32) -> i32 {
        self.y + row * (self.row_h + self.gap)
    }

    pub fn rect(&self, w: i32) -> Rect {
        Rect { x: 0, y: self.y as u32, w: w as u32, h: self.height() as u32 }
    }

    pub fn row_rect(&self, w: i32, row: i32) -> Rect {
        Rect { x: 0, y: self.row_y(row) as u32, w: w as u32, h: self.row_h as u32 }
    }

    fn key_x(&self, right: bool, w: i32) -> i32 {
        if right {
            w - self.margin - KEY
        } else {
            self.margin
        }
    }

    /// Left edge and width of the level bar between the two keys.
    fn bar(&self, w: i32) -> (i32, i32) {
        let x = self.margin + KEY + KEY_GAP;
        (x, w - x - (self.margin + KEY + KEY_GAP))
    }

    /// What a tap at (x, y) hits on the rows: a light control (full row height, `CTRL_HIT_W`
    /// wide at the key's edge), or None.
    pub fn hit(&self, w: i32, x: i32, y: i32) -> Option<Hit> {
        for row in 0..self.count() {
            let ry = self.row_y(row);
            let (down, up) = match row {
                ROW_POWER => (Hit::Power, None),
                ROW_LIGHT => (Hit::LightDown, Some(Hit::LightUp)),
                _ => (Hit::WarmDown, Some(Hit::WarmUp)),
            };
            if hit((self.margin, ry, CTRL_HIT_W, self.row_h), x, y) {
                return Some(down);
            }
            if let Some(up) = up {
                if hit((w - self.margin - CTRL_HIT_W, ry, CTRL_HIT_W, self.row_h), x, y) {
                    return Some(up);
                }
            }
        }
        None
    }

    fn draw_row(&self, ctx: &mut Ctx, row: i32) {
        let w = ctx.w();
        let ry = self.row_y(row);
        let on = ctx.settings.backlight;
        ctx.canvas.fill_rect(0, ry, w, self.row_h, WHITE);
        let key_y = ry + (self.row_h - KEY) / 2;
        let (bx, bw) = self.bar(w);
        let bar_y = ry + (self.row_h - LEVEL_BAR_H) / 2;
        match row {
            ROW_POWER => {
                ctx.icon_key(self.margin, key_y, Glyph::Power, on);
                let base = ry + self.row_h / 2 + (ctx.fonts.ascent(Face::Bold, 36.0) * 0.35) as i32;
                ctx.text(Face::Bold, 36.0, (self.margin + KEY + KEY_GAP) as f32, base, if on { "On" } else { "Off" });
            }
            _ => {
                let (value, left, right) = if row == ROW_LIGHT {
                    (ctx.settings.light, Glyph::BulbOff, Glyph::BulbOn)
                } else {
                    (ctx.settings.warmth, Glyph::Sun, Glyph::Moon)
                };
                ctx.icon_key(self.key_x(false, w), key_y, left, false);
                ctx.icon_key(self.key_x(true, w), key_y, right, false);
                ctx.level_bar(bx, bar_y, bw, level_for(value), on);
            }
        }
    }

    pub fn draw(&self, ctx: &mut Ctx) {
        for row in 0..self.count() {
            self.draw_row(ctx, row);
        }
    }
}

/// Vertical layout of the top panel (pixels from the top of the screen).
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub kind: Kind,
    /// The frontlight rows (library only; the reader's are in `LightPanel`).
    pub rows: Option<LightRows>,
    pub btn_y: i32,
    /// Number of buttons in the row.
    pub buttons: usize,
    pub rule_y: i32,
    /// Total height; the panel is the rect (0, 0, w, h).
    pub h: i32,
}

/// Library light rows: height, gap and top.
const LIB_ROW_H: i32 = 84;
const LIB_ROW_GAP: i32 = 4;
const LIB_ROWS_Y: i32 = 150;
/// Reader top panel: top of the buttons, rule position (below the book details).
const READER_BTN_Y: i32 = 20;
const READER_RULE_Y: i32 = 244;

impl Layout {
    pub fn new(ctx: &Ctx, kind: Kind) -> Layout {
        Layout::with_warmth(ctx.hw.has_warmth(), kind, ctx.wifi_available)
    }

    /// `wifi`: the library row has the Wi-Fi button (ignored for the reader).
    pub fn with_warmth(warmth: bool, kind: Kind, wifi: bool) -> Layout {
        let (rows, btn_y, rule_y);
        match kind {
            Kind::Library => {
                let r = LightRows { y: LIB_ROWS_Y, row_h: LIB_ROW_H, gap: LIB_ROW_GAP, margin: LIBRARY_MARGIN, warmth };
                btn_y = r.y + r.height() + 10;
                rule_y = btn_y + BTN_H + 22;
                rows = Some(r);
            }
            Kind::Reader => {
                rows = None;
                btn_y = READER_BTN_Y;
                rule_y = READER_RULE_Y;
            }
        }
        let buttons = match kind {
            Kind::Library => library_buttons(wifi).len(),
            Kind::Reader => 4,
        };
        Layout { kind, rows, btn_y, buttons, rule_y, h: rule_y + RULE_H }
    }

    /// Rect of button `i` (0..`buttons`): equal widths, equal gaps.
    pub fn button(&self, w: i32, i: usize) -> (i32, i32, i32, i32) {
        let m = self.kind.margin();
        let n = self.buttons as i32;
        let bw = (w - 2 * m - (n - 1) * BTN_GAP) / n;
        (m + i as i32 * (bw + BTN_GAP), self.btn_y, bw, BTN_H)
    }

    pub fn rect(&self, w: i32) -> Rect {
        Rect { x: 0, y: 0, w: w as u32, h: self.h as u32 }
    }
}

/// The reader's bottom panel: flush with the screen bottom, a heavy rule, padding, the light rows,
/// padding.
#[derive(Clone, Copy, Debug)]
pub struct LightPanel {
    /// Top of the panel (its rule).
    pub y: i32,
    pub h: i32,
    pub rows: LightRows,
}

const PANEL_RULE_H: i32 = 4;
const PANEL_PAD_TOP: i32 = 20;
const PANEL_PAD_BOTTOM: i32 = 28;
const PANEL_ROW_H: i32 = 96;
const PANEL_ROW_GAP: i32 = 4;

impl LightPanel {
    pub fn new(ctx: &Ctx) -> LightPanel {
        LightPanel::with_warmth(ctx.hw.has_warmth(), ctx.h())
    }

    /// `screen_h`: height of the screen.
    pub fn with_warmth(warmth: bool, screen_h: i32) -> LightPanel {
        let mut rows = LightRows { y: 0, row_h: PANEL_ROW_H, gap: PANEL_ROW_GAP, margin: READER_MARGIN, warmth };
        let h = PANEL_RULE_H + PANEL_PAD_TOP + rows.height() + PANEL_PAD_BOTTOM;
        let y = screen_h - h;
        rows.y = y + PANEL_RULE_H + PANEL_PAD_TOP;
        LightPanel { y, h, rows }
    }

    /// Draw the whole panel (does not present).
    pub fn draw(&self, ctx: &mut Ctx) {
        let w = ctx.w();
        ctx.canvas.fill_rect(0, self.y, w, self.h, WHITE);
        ctx.canvas.hline(0, self.y, w, PANEL_RULE_H, BLACK);
        self.rows.draw(ctx);
    }

    /// What a tap at (x, y) hits: a control, `Inside` on the panel, `Outside` above it.
    pub fn hit_test(&self, w: i32, x: i32, y: i32) -> Hit {
        if y < self.y {
            return Hit::Outside;
        }
        self.rows.hit(w, x, y).unwrap_or(Hit::Inside)
    }
}

/// The header icon button of the library (menu button closed, close button open).
pub fn icon_rect(w: i32) -> (i32, i32, i32, i32) {
    (w - LIBRARY_MARGIN - ICON_W, EXIT_Y, ICON_W, EXIT_H)
}

/// Baseline of the library header text and of its status.
fn library_base(ctx: &Ctx) -> i32 {
    EXIT_Y + EXIT_H / 2 + (ctx.fonts.ascent(Face::Bold, 44.0) * 0.35) as i32
}

/// Baselines of the reader's title (with the status) and of its detail line.
const READER_TITLE_BASE: i32 = 170;
const READER_DETAIL_BASE: i32 = 218;

fn status_base(ctx: &Ctx, kind: Kind) -> i32 {
    match kind {
        Kind::Library => library_base(ctx),
        Kind::Reader => READER_TITLE_BASE,
    }
}

/// Area of the status text: right-aligned, left of the icon button in the library.
pub fn status_area(ctx: &Ctx, kind: Kind) -> Rect {
    let right = match kind {
        Kind::Library => ctx.w() - LIBRARY_MARGIN - ctx.icon_button_width().ceil() as i32 - 24,
        Kind::Reader => ctx.w() - READER_MARGIN,
    };
    let top = status_base(ctx, kind) - 36;
    Rect { x: (right - STATUS_W) as u32, y: top as u32, w: STATUS_W as u32, h: 52 }
}

/// Clear the status area and draw `st` right-aligned in it (does not present).
pub fn draw_status(ctx: &mut Ctx, kind: Kind, st: &Status) -> Rect {
    let a = status_area(ctx, kind);
    ctx.canvas.fill_rect(a.x as i32, a.y as i32, a.w as i32, a.h as i32, WHITE);
    let x = a.x as i32 + a.w as i32 - ctx.status_width(st);
    let base = status_base(ctx, kind);
    ctx.draw_status(st, x, base);
    a
}

/// Draw the whole top panel. `title`, `detail` (left) and `right` are the reader's book details
/// (ignored for the library). Does not present.
pub fn draw(ctx: &mut Ctx, kind: Kind, title: &str, detail: &str, right: &str, st: &Status) {
    let w = ctx.w();
    let lay = Layout::new(ctx, kind);
    ctx.canvas.fill_rect(0, 0, w, lay.h, WHITE);
    let labels: Vec<String> = match kind {
        Kind::Library => {
            let base = library_base(ctx);
            ctx.text(Face::Bold, 44.0, LIBRARY_MARGIN as f32, base, "Library");
            ctx.icon_button(icon_rect(w), Icon::Close);
            library_buttons(ctx.wifi_available).iter().map(|b| b.label().to_string()).collect()
        }
        Kind::Reader => {
            let max = (w - 2 * READER_MARGIN - STATUS_W - 20) as f32;
            let t = ctx.truncate(Face::Bold, 36.0, title, max);
            ctx.text(Face::Bold, 36.0, READER_MARGIN as f32, READER_TITLE_BASE, &t);
            ctx.text(Face::Regular, 28.0, READER_MARGIN as f32, READER_DETAIL_BASE, detail);
            let rw = ctx.fonts.text_width(Face::Regular, 28.0, right);
            ctx.text(Face::Regular, 28.0, (w - READER_MARGIN) as f32 - rw, READER_DETAIL_BASE, right);
            vec!["\u{2039} Library".into(), "Contents".into(), "Aa Text".into(), "Cover".into()]
        }
    };
    draw_status(ctx, kind, st);
    if let Some(rows) = &lay.rows {
        rows.draw(ctx);
    }
    for (i, l) in labels.iter().enumerate() {
        ctx.button(lay.button(w, i), l);
    }
    ctx.canvas.hline(0, lay.rule_y, w, RULE_H, BLACK);
}

/// What a tap at (x, y) hits on the top panel.
pub fn hit_test(lay: &Layout, w: i32, x: i32, y: i32) -> Hit {
    if y >= lay.h {
        return Hit::Outside;
    }
    if lay.kind == Kind::Library && hit(icon_rect(w), x, y) {
        return Hit::Close;
    }
    if let Some(h) = lay.rows.and_then(|r| r.hit(w, x, y)) {
        return h;
    }
    for i in 0..lay.buttons {
        if hit(lay.button(w, i), x, y) {
            return Hit::Button(i);
        }
    }
    Hit::Inside
}

/// What a tap hits with the reader's menu open: the bottom light panel, the top panel, or
/// (between them) `Outside`.
pub fn reader_hit_test(top: &Layout, bottom: &LightPanel, w: i32, x: i32, y: i32) -> Hit {
    if y >= bottom.y {
        bottom.hit_test(w, x, y)
    } else {
        hit_test(top, w, x, y)
    }
}

/// The light rows of the panel of `kind` that is on screen.
fn light_rows(ctx: &Ctx, kind: Kind) -> Option<LightRows> {
    match kind {
        Kind::Library => Layout::new(ctx, kind).rows,
        Kind::Reader => Some(LightPanel::new(ctx).rows),
    }
}

/// Switch the backlight on or off (the light and warmth values stay), push it to the hardware,
/// save, and redraw and present the light rows (the bars turn solid or dotted).
pub fn toggle_backlight(ctx: &mut Ctx, kind: Kind) {
    ctx.settings.backlight = !ctx.settings.backlight;
    ctx.hw.set_brightness(ctx.settings.effective_light());
    ctx.settings.save();
    redraw_rows(ctx, kind);
}

fn redraw_rows(ctx: &mut Ctx, kind: Kind) {
    let Some(rows) = light_rows(ctx, kind) else { return };
    rows.draw(ctx);
    let w = ctx.w();
    ctx.present(rows.rect(w), Refresh::Page);
}

/// Step light or warmth, push it to the hardware, save, and redraw and present just that row.
/// Stepping the light with the backlight off switches it on first (the power key and the bars
/// change too, so all rows are redrawn then).
pub fn adjust(ctx: &mut Ctx, kind: Kind, warmth: bool, up: bool) {
    let Some(rows) = light_rows(ctx, kind) else { return };
    let was_on = ctx.settings.backlight;
    let row = if warmth {
        if !rows.warmth {
            return;
        }
        ctx.settings.change_warmth(up);
        ctx.hw.set_warmth(ctx.settings.warmth);
        ROW_WARM
    } else {
        ctx.settings.backlight = true;
        ctx.settings.change_light(up);
        ROW_LIGHT
    };
    ctx.hw.set_brightness(ctx.settings.effective_light());
    ctx.settings.save();
    if was_on != ctx.settings.backlight {
        return redraw_rows(ctx, kind);
    }
    rows.draw_row(ctx, row);
    let w = ctx.w();
    ctx.present(rows.row_rect(w, row), Refresh::Page);
}

/// Script tokens that open the library menu and tap `b` (test hardware: 1072 px wide, with warmth).
#[cfg(test)]
pub(crate) fn tap_button(wifi: bool, b: LibButton) -> String {
    let i = library_buttons(wifi).iter().position(|&x| x == b).expect("button not in this layout");
    let (x, y, w, h) = Layout::with_warmth(true, Kind::Library, wifi).button(1072, i);
    let (ix, iy, iw, ih) = icon_rect(1072);
    format!("tap:{},{};tap:{},{}", ix + iw / 2, iy + ih / 2, x + w / 2, y + h / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: i32 = 1072;
    const H: i32 = 1448;

    #[test]
    fn library_row_follows_wifi_availability() {
        use LibButton::*;
        assert_eq!(library_buttons(true), [Text, Usb, Wifi]);
        assert_eq!(library_buttons(false), [Text, Usb]);
        assert_eq!(Layout::with_warmth(true, Kind::Library, true).buttons, 3);
        assert_eq!(Layout::with_warmth(true, Kind::Library, false).buttons, 2);
        assert_eq!(Layout::with_warmth(true, Kind::Reader, false).buttons, 4);
        assert_eq!(Layout::with_warmth(true, Kind::Reader, true).buttons, 4);
    }

    #[test]
    fn taps_hit_the_buttons_that_are_drawn_in_both_layouts() {
        for wifi in [true, false] {
            let lay = Layout::with_warmth(true, Kind::Library, wifi);
            let list = library_buttons(wifi);
            let mut prev_right = 0;
            for (i, b) in list.iter().enumerate() {
                let (x, y, w, h) = lay.button(W, i);
                assert!(x >= prev_right, "button {i} overlaps the previous one");
                prev_right = x + w;
                assert!(x + w <= W - LIBRARY_MARGIN);
                assert_eq!(hit_test(&lay, W, x + w / 2, y + h / 2), Hit::Button(i));
                let want = match b {
                    LibButton::Text => matches!(b.action(), Action::OpenSettings),
                    LibButton::Usb => matches!(b.action(), Action::OpenUsb),
                    LibButton::Wifi => matches!(b.action(), Action::OpenWifi),
                };
                assert!(want, "{b:?}");
            }
            // Nothing past the last button.
            let (x, y, w, h) = lay.button(W, list.len() - 1);
            assert_eq!(hit_test(&lay, W, x + w + 5, y + h / 2), Hit::Inside);
        }
    }

    /// Centre of the key at the left or right end of `row`.
    fn key_centre(r: &LightRows, row: i32, right: bool) -> (i32, i32) {
        (r.key_x(right, W) + KEY / 2, r.row_y(row) + r.row_h / 2)
    }

    fn check_rows(r: &LightRows, hit_at: &dyn Fn(i32, i32) -> Hit) {
        let c = key_centre(r, ROW_POWER, false);
        assert_eq!(hit_at(c.0, c.1), Hit::Power);
        for (row, down, up) in [(ROW_LIGHT, Hit::LightDown, Hit::LightUp), (ROW_WARM, Hit::WarmDown, Hit::WarmUp)] {
            if row == ROW_WARM && !r.warmth {
                continue;
            }
            let c = key_centre(r, row, false);
            assert_eq!(hit_at(c.0, c.1), down);
            let c = key_centre(r, row, true);
            assert_eq!(hit_at(c.0, c.1), up);
            // Full row height and 130 wide at the key's edge; the bar in the middle is nothing.
            let y = r.row_y(row);
            assert_eq!(hit_at(r.margin, y), down);
            assert_eq!(hit_at(r.margin + CTRL_HIT_W - 1, y + r.row_h - 1), down);
            assert_eq!(hit_at(W - r.margin - 1, y + r.row_h - 1), up);
            assert_eq!(hit_at(W - r.margin - CTRL_HIT_W, y), up);
            assert_ne!(hit_at(W / 2, y + r.row_h / 2), down);
            assert_ne!(hit_at(W / 2, y + r.row_h / 2), up);
        }
        if !r.warmth {
            // No third row: below the light row is not a warmth control.
            let y = r.row_y(ROW_WARM);
            assert!(!matches!(hit_at(r.margin + 10, y + 10), Hit::WarmDown | Hit::WarmUp));
        }
    }

    #[test]
    fn library_light_controls_hit_what_is_drawn() {
        for warmth in [true, false] {
            for wifi in [true, false] {
                let lay = Layout::with_warmth(warmth, Kind::Library, wifi);
                let rows = lay.rows.unwrap();
                assert_eq!(rows.margin, LIBRARY_MARGIN);
                assert_eq!(rows.row_h, 84);
                assert!(rows.y >= 150 && rows.y + rows.height() <= lay.btn_y, "rows sit between the header and the buttons");
                check_rows(&rows, &|x, y| hit_test(&lay, W, x, y));
                let (ix, iy, iw, ih) = icon_rect(W);
                assert_eq!(hit_test(&lay, W, ix + iw / 2, iy + ih / 2), Hit::Close);
                assert_eq!(hit_test(&lay, W, 500, lay.h + 1), Hit::Outside);
            }
        }
    }

    #[test]
    fn reader_panels_hit_what_is_drawn() {
        for warmth in [true, false] {
            let top = Layout::with_warmth(warmth, Kind::Reader, false);
            let bot = LightPanel::with_warmth(warmth, H);
            assert!(top.rows.is_none());
            assert_eq!((top.btn_y, top.rule_y, top.h), (20, 244, 248));
            assert_eq!(bot.h, if warmth { 348 } else { 248 });
            assert_eq!(bot.y + bot.h, H);
            assert_eq!(bot.rows.row_h, 96);
            assert_eq!(bot.rows.y, bot.y + 4 + 20);
            check_rows(&bot.rows, &|x, y| reader_hit_test(&top, &bot, W, x, y));
            for i in 0..4 {
                let (x, y, w, h) = top.button(W, i);
                assert_eq!(reader_hit_test(&top, &bot, W, x + w / 2, y + h / 2), Hit::Button(i));
            }
        }
    }

    #[test]
    fn a_tap_between_the_reader_panels_is_outside() {
        for warmth in [true, false] {
            let top = Layout::with_warmth(warmth, Kind::Reader, false);
            let bot = LightPanel::with_warmth(warmth, H);
            for y in [top.h, 600, bot.y - 1] {
                assert_eq!(reader_hit_test(&top, &bot, W, 536, y), Hit::Outside);
                assert_eq!(reader_hit_test(&top, &bot, W, 60, y), Hit::Outside);
            }
            // On the panels but on nothing.
            assert_eq!(reader_hit_test(&top, &bot, W, 536, 130), Hit::Inside);
            assert_eq!(reader_hit_test(&top, &bot, W, 536, bot.y + 2), Hit::Inside);
        }
    }

    #[test]
    fn level_from_value() {
        assert_eq!(level_for(0), 0);
        assert_eq!(level_for(5), 1);
        assert_eq!(level_for(50), 10);
        assert_eq!(level_for(100), 20);
        assert_eq!(level_for(20), 4);
        assert_eq!(level_for(250), 20);
    }
}
