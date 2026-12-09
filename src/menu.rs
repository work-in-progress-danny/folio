//! The menu cards. The top card is shared by the library and the reader: a white card with a
//! heavy outline and a hard shadow, drawn over the page. The reader's has the book details above
//! a row of four symbol buttons; the library's has the header, a row of two or three buttons and
//! the frontlight rows. The reader's frontlight rows are in a separate `LightPanel` card at the
//! bottom of the screen. Geometry lives in `Layout`, `LightRows` and `LightPanel`, used by both
//! drawing and hit testing.

use crate::display::{Rect, Refresh};
use crate::gfx::{Face, Fonts};
use crate::icons::Glyph;
use crate::settings::LIGHT_STEP;
use crate::ui::*;

/// Width of the status area (right-aligned text of about "HH:MM \u{b7} NN%" plus the charging bolt).
const STATUS_W: i32 = 190;
/// Page margin of the reader variant: the same as the reading page's text.
pub const READER_MARGIN: i32 = 48;
/// Page margin of the library variant.
pub const LIBRARY_MARGIN: i32 = 40;
/// Library page header geometry (the menu button and the status left of it).
const ICON_W: i32 = 180;

/// Cards: left edge, width (the right edge is 24 px short of the screen), side padding inside the
/// outline.
const CARD_X: i32 = 36;
const CARD_W: i32 = 1012;
const CARD_TOP: i32 = 24;
const PAD_X: i32 = 32;
/// Left edge and width of what is inside a card (past its outline and padding).
pub const INNER_X: i32 = CARD_X + CARD_LINE + PAD_X;
pub const INNER_W: i32 = CARD_W - 2 * (CARD_LINE + PAD_X);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Library,
    Reader,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// The backlight on/off key.
    Power,
    /// The flush key: a full refresh of the screen.
    Flush,
    /// A light cell: the light level (0..=20) the tap sets.
    Light(u32),
    /// A warmth cell: the warmth level (0..=20) the tap sets.
    Warm(u32),
    /// One of the buttons, left to right.
    Button(usize),
    /// "Go to mark" in the reader's bottom card (only when the book has a mark).
    GoToMark,
    /// The close button (library variant only).
    Close,
    /// On a card but on nothing.
    Inside,
    /// Off the cards.
    Outside,
}

/// A card's box (without its shadow, which spills `CARD_SHADOW` left and below).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CardBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl CardBox {
    fn at(y: i32, h: i32) -> CardBox {
        CardBox { x: CARD_X, y, w: CARD_W, h }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        hit((self.x, self.y, self.w, self.h), x, y)
    }

    /// The card and its shadow: what a refresh has to cover.
    pub fn rect(&self) -> Rect {
        Rect { x: (self.x - CARD_SHADOW) as u32, y: self.y as u32, w: (self.w + CARD_SHADOW) as u32, h: (self.h + CARD_SHADOW) as u32 }
    }

    /// First row below the card and its shadow.
    pub fn bottom(&self) -> i32 {
        self.y + self.h + CARD_SHADOW
    }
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
            LibButton::Text => "Text",
            LibButton::Usb => "USB",
            LibButton::Wifi => "Wi-Fi",
        }
    }

    /// The symbol before the label.
    fn symbol(self) -> Option<Symbol> {
        match self {
            LibButton::Text => Some(Symbol::Aa),
            LibButton::Usb => Some(Symbol::Glyph(Glyph::UsbSmall)),
            LibButton::Wifi => Some(Symbol::Glyph(Glyph::WifiSmall)),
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

/// The reader menu's buttons, left to right.
const READER_BUTTONS: [(Option<Symbol>, &str); 4] = [
    (Some(Symbol::Glyph(Glyph::Shelf)), "Library"),
    (Some(Symbol::Glyph(Glyph::List)), "Index"),
    (Some(Symbol::Aa), "Text"),
    (Some(Symbol::Glyph(Glyph::Book)), "Cover"),
];

/// Hit box of the backlight key: this far left of it (the label's end), a little right of it.
const POWER_HIT_L: i32 = 30;
/// Gap between the backlight key and the flush key right of it; the flush key's hit box reaches
/// half of it left, the backlight key's to the same point right.
const KEYS_GAP: i32 = 16;
/// Gap between the "Backlight" label and its key.
const KEY_GAP: i32 = 28;
/// Edge of a level row's end markers and the gap between marker and cells.
const MARKER: i32 = 46;
const MARKER_GAP: i32 = 18;

/// The backlight, light and warmth rows (backlight and light only without warmth hardware),
/// `gap` apart, starting at `y`. Shared by the library's card and the reader's bottom card. `x`
/// and `w` are the area inside the card.
#[derive(Clone, Copy, Debug)]
pub struct LightRows {
    pub y: i32,
    pub x: i32,
    pub w: i32,
    /// Height of the "Display / Backlight" row and of each level row.
    pub power_h: i32,
    pub level_h: i32,
    pub gap: i32,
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

    pub fn row_h(&self, row: i32) -> i32 {
        if row == ROW_POWER {
            self.power_h
        } else {
            self.level_h
        }
    }

    /// Height of all rows together.
    pub fn height(&self) -> i32 {
        self.power_h + (self.count() - 1) * self.level_h + (self.count() - 1) * self.gap
    }

    pub fn row_y(&self, row: i32) -> i32 {
        match row {
            ROW_POWER => self.y,
            _ => self.y + self.power_h + self.gap + (row - 1) * (self.level_h + self.gap),
        }
    }

    pub fn row_rect(&self, row: i32) -> Rect {
        Rect { x: self.x as u32, y: self.row_y(row) as u32, w: self.w as u32, h: self.row_h(row) as u32 }
    }

    /// Left edge and width of the cells of a level row.
    fn cells(&self) -> (i32, i32) {
        let m = MARKER + MARKER_GAP;
        (self.x + m, self.w - 2 * m)
    }

    /// Left edge of the flush key's `icon_key` origin (it draws the box `SHADOW` px right of it,
    /// so the box ends at the card's inner right edge).
    fn key_x(&self) -> i32 {
        self.x + self.w - KEY - SHADOW
    }

    /// Same for the backlight key, left of the flush key.
    fn power_key_x(&self) -> i32 {
        self.key_x() - KEY - KEYS_GAP
    }

    /// What a tap at (x, y) hits on the rows: the backlight key, a level cell (`levels`: the
    /// current light and warmth levels, for the tap on the last lit cell), or None.
    pub fn hit(&self, x: i32, y: i32, levels: (u32, u32)) -> Option<Hit> {
        for row in 0..self.count() {
            let (ry, rh) = (self.row_y(row), self.row_h(row));
            if row == ROW_POWER {
                let (fl, pr) = (self.x + self.w - KEY - KEYS_GAP / 2, self.x + self.w - KEY - KEYS_GAP / 2);
                if hit((fl, ry, self.x + self.w + 4 - fl, rh), x, y) {
                    return Some(Hit::Flush);
                }
                let l = self.power_key_x() + SHADOW - POWER_HIT_L;
                if hit((l, ry, pr - l, rh), x, y) {
                    return Some(Hit::Power);
                }
                continue;
            }
            let (cx, cw) = self.cells();
            if hit((cx, ry, cw, rh), x, y) {
                return Some(if row == ROW_LIGHT { Hit::Light(cell_tap_level(cx, cw, x, levels.0)) } else { Hit::Warm(cell_tap_level(cx, cw, x, levels.1)) });
            }
        }
        None
    }

    fn draw_row(&self, ctx: &mut Ctx, row: i32) {
        let ry = self.row_y(row);
        let rh = self.row_h(row);
        ctx.canvas.fill_rect(self.x, ry, self.w, rh, WHITE);
        let base = ry + rh / 2 + (ctx.fonts.ascent(Face::Bold, 44.0) * 0.35) as i32;
        match row {
            ROW_POWER => {
                ctx.text(Face::Bold, 44.0, self.x as f32, base, "Display");
                let key_box = self.power_key_x() + SHADOW;
                let lw = ctx.fonts.text_width(Face::Regular, 36.0, "Backlight");
                let base = ry + rh / 2 + (ctx.fonts.ascent(Face::Regular, 36.0) * 0.35) as i32;
                ctx.text(Face::Regular, 36.0, (key_box - KEY_GAP) as f32 - lw, base, "Backlight");
                self.draw_power_key(ctx);
                ctx.icon_key(self.key_x(), ry + (rh - KEY) / 2, Glyph::Refresh, false);
            }
            _ => {
                let (value, left, right) = if row == ROW_LIGHT {
                    (ctx.settings.light, Glyph::BulbOff, Glyph::BulbOn)
                } else {
                    (ctx.settings.warmth, Glyph::Sun, Glyph::Moon)
                };
                let my = ry + (rh - MARKER) / 2;
                crate::icons::draw(&mut ctx.canvas, left, self.x, my, BLACK);
                crate::icons::draw(&mut ctx.canvas, right, self.x + self.w - MARKER, my, BLACK);
                let (cx, cw) = self.cells();
                ctx.level_cells(cx, ry + (rh - KEY) / 2, cw, level_for(value));
            }
        }
    }

    /// Draw just the backlight key (black lit bulb when on, white plain bulb when off) and
    /// return the rect it covers, for presenting on its own.
    fn draw_power_key(&self, ctx: &mut Ctx) -> Rect {
        let on = ctx.settings.backlight;
        let y = self.row_y(ROW_POWER) + (self.row_h(ROW_POWER) - KEY) / 2;
        ctx.icon_key(self.power_key_x(), y, if on { Glyph::BulbOn } else { Glyph::BulbOff }, on);
        Rect { x: self.power_key_x() as u32, y: y as u32, w: (KEY + SHADOW) as u32, h: (KEY + SHADOW) as u32 }
    }

    pub fn draw(&self, ctx: &mut Ctx) {
        for row in 0..self.count() {
            self.draw_row(ctx, row);
        }
    }
}

/// Library light rows: heights (no gap).
const LIB_POWER_H: i32 = 84;
const LIB_LEVEL_H: i32 = 96;
/// Height of the library card's header row.
const LIB_HEADER_H: i32 = 108;
/// Library card: space between the header and the buttons row, and between that and the light rows.
const LIB_BTN_TOP: i32 = 4;
const LIB_BTN_GAP: i32 = 26;
const LIB_PAD_BOTTOM: i32 = 30;
/// Reader top card: padding, baselines of the two detail lines, space between details and buttons.
const READER_PAD_V: i32 = 26;
const READER_TITLE_BASE: i32 = 88;
const READER_DETAIL_BASE: i32 = 132;
/// Height of the two detail lines together (34 px line, 10 px gap, 28 px line, about).
const READER_DETAILS_H: i32 = 85;

/// Layout of the top card (pixels from the top of the screen).
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub kind: Kind,
    /// The frontlight rows (library only; the reader's are in `LightPanel`).
    pub rows: Option<LightRows>,
    pub btn_y: i32,
    pub btn_h: i32,
    /// Number of buttons in the row.
    pub buttons: usize,
    /// Left edge and width of each button's box, spread across the card (space-between).
    btn_x: [i32; 4],
    btn_w: [i32; 4],
    pub card: CardBox,
}

impl Layout {
    pub fn new(ctx: &Ctx, kind: Kind) -> Layout {
        Layout::measure(&ctx.fonts, kind, ctx.hw.has_warmth(), ctx.wifi_available)
    }

    /// `wifi`: the library row has the Wi-Fi button (ignored for the reader).
    pub fn measure(fonts: &Fonts, kind: Kind, warmth: bool, wifi: bool) -> Layout {
        let labels: Vec<(Option<Symbol>, &str)> = match kind {
            Kind::Library => library_buttons(wifi).iter().map(|b| (b.symbol(), b.label())).collect(),
            Kind::Reader => READER_BUTTONS.to_vec(),
        };
        let widths: Vec<i32> = labels
            .iter()
            .map(|&(sym, l)| match sym {
                Some(s) => symbol_width(fonts, s, l),
                None => button_width(fonts, l),
            })
            .collect();
        let n = widths.len();
        let total: i32 = widths.iter().sum();
        let (mut btn_x, mut btn_w) = ([0; 4], [0; 4]);
        let mut used = 0;
        for i in 0..n {
            let extra = if n > 1 { i as i32 * (INNER_W - total) / (n as i32 - 1) } else { 0 };
            btn_x[i] = INNER_X + used + extra;
            btn_w[i] = widths[i];
            used += widths[i];
        }
        let btn_h = box_height(fonts);
        let (rows, btn_y, h);
        match kind {
            Kind::Library => {
                btn_y = CARD_TOP + CARD_LINE + LIB_HEADER_H + LIB_BTN_TOP;
                let r = LightRows { y: btn_y + btn_h + LIB_BTN_GAP, x: INNER_X, w: INNER_W, power_h: LIB_POWER_H, level_h: LIB_LEVEL_H, gap: 0, warmth };
                h = r.y + r.height() + LIB_PAD_BOTTOM + CARD_LINE - CARD_TOP;
                rows = Some(r);
            }
            Kind::Reader => {
                rows = None;
                btn_y = CARD_TOP + CARD_LINE + READER_PAD_V + READER_DETAILS_H + READER_PAD_V;
                h = btn_y + btn_h + READER_PAD_V + CARD_LINE - CARD_TOP;
            }
        }
        Layout { kind, rows, btn_y, btn_h, buttons: n, btn_x, btn_w, card: CardBox::at(CARD_TOP, h) }
    }

    /// Box of button `i` (0..`buttons`), without its shadow.
    pub fn button(&self, i: usize) -> (i32, i32, i32, i32) {
        (self.btn_x[i], self.btn_y, self.btn_w[i], self.btn_h)
    }

    /// Where a tap counts for button `i`: its box and shadow, a little more around.
    fn button_hit(&self, i: usize) -> (i32, i32, i32, i32) {
        let (x, y, w, h) = self.button(i);
        (x - SHADOW - 10, y - 10, w + SHADOW + 20, h + SHADOW + 10)
    }

    /// The close button of the library card, flush right in the header.
    pub fn close_rect(&self) -> (i32, i32, i32, i32) {
        (INNER_X + INNER_W - ICON_W, CARD_TOP + CARD_LINE, ICON_W, LIB_HEADER_H)
    }

    /// The card and its shadow.
    pub fn rect(&self) -> Rect {
        self.card.rect()
    }
}

/// The marked word of the open book, as the bottom card's first row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkInfo {
    /// The word itself (may be empty if it cannot be found any more).
    pub word: String,
    /// Page number within its chapter, from 1.
    pub page: usize,
}

/// The reader's bottom card: flush with the bottom of the screen but for a margin that leaves
/// room for the shadow. It holds the "Go to mark" row, a dashed rule and the light rows.
#[derive(Clone, Debug)]
pub struct LightPanel {
    pub card: CardBox,
    pub rows: LightRows,
    /// Top of the "Go to mark" row.
    pub mark_y: i32,
    /// Width of the "Go to mark" button's box.
    mark_btn_w: i32,
    /// The book's mark: None draws the button disabled and ignores taps on it.
    pub mark: Option<MarkInfo>,
}

const PANEL_BOTTOM: i32 = 36;
const PANEL_PAD_TOP: i32 = 18;
const PANEL_PAD_BOTTOM: i32 = 24;
const PANEL_ROW_H: i32 = 96;
const PANEL_ROW_GAP: i32 = 4;
/// The "Go to mark" row: its height, the rule below it (2 px, with a gap on each side) and so how
/// far the light rows are pushed down.
const MARK_ROW_H: i32 = 96;
const MARK_RULE_H: i32 = 2;
const MARK_BLOCK_H: i32 = MARK_ROW_H + MARK_RULE_H + 2 * PANEL_ROW_GAP;
/// Space between the button's box and the text right of it.
const MARK_TEXT_GAP: i32 = 24;
const MARK_LABEL: &str = "Go to mark";
const MARK_GLYPH: Glyph = Glyph::BookmarkSmall;
const MARK_HINT: &str = "Long-press a word to mark it";
const MARK_HINT_GREY: u8 = 85;

impl LightPanel {
    pub fn new(ctx: &Ctx) -> LightPanel {
        LightPanel::with_warmth(&ctx.fonts, ctx.hw.has_warmth(), ctx.h())
    }

    /// `screen_h`: height of the screen.
    pub fn with_warmth(fonts: &Fonts, warmth: bool, screen_h: i32) -> LightPanel {
        let mut rows = LightRows { y: 0, x: INNER_X, w: INNER_W, power_h: PANEL_ROW_H, level_h: PANEL_ROW_H, gap: PANEL_ROW_GAP, warmth };
        let h = CARD_LINE + PANEL_PAD_TOP + MARK_BLOCK_H + rows.height() + PANEL_PAD_BOTTOM + CARD_LINE;
        let y = screen_h - PANEL_BOTTOM - h;
        let mark_y = y + CARD_LINE + PANEL_PAD_TOP;
        rows.y = mark_y + MARK_BLOCK_H;
        LightPanel { card: CardBox::at(y, h), rows, mark_y, mark_btn_w: compact_width(fonts, MARK_LABEL), mark: None }
    }

    /// Left edge of the "Go to mark" button's box: flush with the card's inner right edge.
    fn mark_btn_x(&self) -> i32 {
        INNER_X + INNER_W - self.mark_btn_w
    }

    /// The rect `compact_button` centres the button's box in (room for its shadow on each side).
    fn mark_rect(&self) -> (i32, i32, i32, i32) {
        (self.mark_btn_x() - SHADOW, self.mark_y, self.mark_btn_w + 2 * SHADOW, MARK_ROW_H)
    }

    /// Where a tap counts for the "Go to mark" button: its box and shadow, a little more around.
    fn mark_hit(&self) -> (i32, i32, i32, i32) {
        (self.mark_btn_x() - SHADOW - 10, self.mark_y, self.mark_btn_w + SHADOW + 10 + 4, MARK_ROW_H)
    }

    /// Draw the "Go to mark" row (does not present).
    pub fn draw_mark_row(&self, ctx: &mut Ctx) {
        let (x, y) = (INNER_X, self.mark_y);
        ctx.canvas.fill_rect(x, y, INNER_W + SHADOW, MARK_ROW_H, WHITE);
        let left = INNER_X as f32;
        let room = (self.mark_btn_x() - SHADOW - MARK_TEXT_GAP - INNER_X) as f32;
        let mid = self.mark_y + MARK_ROW_H / 2;
        match &self.mark {
            Some(m) => {
                ctx.compact_button(self.mark_rect(), MARK_GLYPH, MARK_LABEL, true);
                let base = mid + (ctx.fonts.ascent(Face::Regular, 30.0) * 0.35) as i32;
                let tail = if m.word.is_empty() { format!("Page {}", m.page) } else { format!(" \u{b7} page {}", m.page) };
                let tw = ctx.fonts.text_width(Face::Regular, 30.0, &tail);
                let quoted = if m.word.is_empty() {
                    String::new()
                } else {
                    let q = ctx.fonts.text_width(Face::Italic, 30.0, "\u{201c}\u{201d}");
                    format!("\u{201c}{}\u{201d}", ctx.truncate(Face::Italic, 30.0, &m.word, room - tw - q))
                };
                let qw = ctx.text(Face::Italic, 30.0, left, base, &quoted);
                ctx.text(Face::Regular, 30.0, left + qw, base, &tail);
            }
            None => {
                ctx.compact_button(self.mark_rect(), MARK_GLYPH, MARK_LABEL, false);
                let base = mid + (ctx.fonts.ascent(Face::Regular, 28.0) * 0.35) as i32;
                let t = ctx.truncate(Face::Regular, 28.0, MARK_HINT, room);
                ctx.text_grey(Face::Regular, 28.0, left, base, &t, MARK_HINT_GREY);
            }
        }
    }

    /// Draw the whole card (does not present).
    pub fn draw(&self, ctx: &mut Ctx) {
        let c = self.card;
        ctx.card(c.x, c.y, c.w, c.h);
        self.draw_mark_row(ctx);
        ctx.dashed_rule(INNER_X, self.mark_y + MARK_ROW_H, INNER_W);
        self.rows.draw(ctx);
    }

    /// What a tap at (x, y) hits: a control, `Inside` on the card, `Outside` off it.
    pub fn hit_test(&self, x: i32, y: i32, levels: (u32, u32)) -> Hit {
        if !self.card.contains(x, y) {
            return Hit::Outside;
        }
        if self.mark.is_some() && hit(self.mark_hit(), x, y) {
            return Hit::GoToMark;
        }
        self.rows.hit(x, y, levels).unwrap_or(Hit::Inside)
    }
}

/// The header button of the library page that opens the menu.
pub fn icon_rect(w: i32) -> (i32, i32, i32, i32) {
    (w - LIBRARY_MARGIN - ICON_W, EXIT_Y, ICON_W, EXIT_H)
}

/// Baseline of the library page header's text and status.
fn library_base(ctx: &Ctx) -> i32 {
    EXIT_Y + EXIT_H / 2 + (ctx.fonts.ascent(Face::Bold, 44.0) * 0.35) as i32
}

/// Baseline of the library card's header text and status.
fn card_header_base(ctx: &Ctx) -> i32 {
    CARD_TOP + CARD_LINE + LIB_HEADER_H / 2 + (ctx.fonts.ascent(Face::Bold, 46.0) * 0.35) as i32
}

fn status_base(ctx: &Ctx, kind: Kind, open: bool) -> i32 {
    match (kind, open) {
        (Kind::Library, false) => library_base(ctx),
        (Kind::Library, true) => card_header_base(ctx),
        (Kind::Reader, _) => READER_TITLE_BASE,
    }
}

/// Area of the status text: right-aligned, left of the icon button in the library. `open`: the
/// library menu is open (its header is the card's, not the page's).
pub fn status_area(ctx: &Ctx, kind: Kind, open: bool) -> Rect {
    let right = match (kind, open) {
        (Kind::Library, false) => ctx.w() - LIBRARY_MARGIN - ctx.icon_button_width().ceil() as i32 - 24,
        (Kind::Library, true) => INNER_X + INNER_W - ctx.icon_button_width().ceil() as i32 - 24,
        (Kind::Reader, _) => INNER_X + INNER_W,
    };
    let top = status_base(ctx, kind, open) - 36;
    Rect { x: (right - STATUS_W) as u32, y: top as u32, w: STATUS_W as u32, h: 52 }
}

/// Clear the status area and draw `st` right-aligned in it (does not present).
pub fn draw_status(ctx: &mut Ctx, kind: Kind, open: bool, st: &Status) -> Rect {
    let a = status_area(ctx, kind, open);
    ctx.canvas.fill_rect(a.x as i32, a.y as i32, a.w as i32, a.h as i32, WHITE);
    let x = a.x as i32 + a.w as i32 - ctx.status_width(st);
    let base = status_base(ctx, kind, open);
    ctx.draw_status(st, x, base);
    a
}

/// Draw the whole top card. `title`, `detail` (left) and `right` are the reader's book details
/// (ignored for the library). Does not present.
pub fn draw(ctx: &mut Ctx, kind: Kind, title: &str, detail: &str, right: &str, st: &Status) {
    let lay = Layout::new(ctx, kind);
    let c = lay.card;
    ctx.card(c.x, c.y, c.w, c.h);
    let labels: Vec<(Option<Symbol>, &str)> = match kind {
        Kind::Library => {
            let base = card_header_base(ctx);
            ctx.text(Face::Bold, 46.0, INNER_X as f32, base, "Library");
            ctx.icon_button(lay.close_rect(), Icon::Close);
            library_buttons(ctx.wifi_available).iter().map(|b| (b.symbol(), b.label())).collect()
        }
        Kind::Reader => {
            let max = (INNER_W - STATUS_W - 24) as f32;
            let t = ctx.truncate(Face::Bold, 34.0, title, max);
            ctx.text(Face::Bold, 34.0, INNER_X as f32, READER_TITLE_BASE, &t);
            ctx.text(Face::Regular, 28.0, INNER_X as f32, READER_DETAIL_BASE, detail);
            let rw = ctx.fonts.text_width(Face::Regular, 28.0, right);
            ctx.text(Face::Regular, 28.0, (INNER_X + INNER_W) as f32 - rw, READER_DETAIL_BASE, right);
            READER_BUTTONS.to_vec()
        }
    };
    draw_status(ctx, kind, true, st);
    if let Some(rows) = &lay.rows {
        rows.draw(ctx);
    }
    for (i, &(sym, l)) in labels.iter().enumerate() {
        // The rect leaves the shadow room on the left and below, and (as the box is centred in
        // it) 6 px spare on the right so the label keeps its size.
        let (x, y, w, h) = lay.button(i);
        let r = (x - SHADOW, y, w + 2 * SHADOW, h + SHADOW);
        match sym {
            Some(s) => ctx.symbol_button(r, s, l, false),
            None => ctx.button(r, l),
        }
    }
}

/// What a tap at (x, y) hits on the top card.
pub fn hit_test(lay: &Layout, x: i32, y: i32, levels: (u32, u32)) -> Hit {
    if !lay.card.contains(x, y) {
        return Hit::Outside;
    }
    if lay.kind == Kind::Library && hit(lay.close_rect(), x, y) {
        return Hit::Close;
    }
    if let Some(h) = lay.rows.and_then(|r| r.hit(x, y, levels)) {
        return h;
    }
    for i in 0..lay.buttons {
        if hit(lay.button_hit(i), x, y) {
            return Hit::Button(i);
        }
    }
    Hit::Inside
}

/// What a tap hits with the reader's menu open: the bottom card, the top card, or (off both)
/// `Outside`.
pub fn reader_hit_test(top: &Layout, bottom: &LightPanel, x: i32, y: i32, levels: (u32, u32)) -> Hit {
    if bottom.card.contains(x, y) {
        bottom.hit_test(x, y, levels)
    } else {
        hit_test(top, x, y, levels)
    }
}

/// The current light and warmth levels (0..=20) of the settings.
pub fn levels(ctx: &Ctx) -> (u32, u32) {
    (level_for(ctx.settings.light), level_for(ctx.settings.warmth))
}

/// The light rows of the card of `kind` that is on screen.
fn light_rows(ctx: &Ctx, kind: Kind) -> Option<LightRows> {
    match kind {
        Kind::Library => Layout::new(ctx, kind).rows,
        Kind::Reader => Some(LightPanel::new(ctx).rows),
    }
}

/// Switch the backlight on or off (the light and warmth values stay), push it to the hardware,
/// save, and redraw and present just the backlight key (the cells don't change).
pub fn toggle_backlight(ctx: &mut Ctx, kind: Kind) {
    ctx.settings.backlight = !ctx.settings.backlight;
    ctx.hw.set_brightness(ctx.settings.effective_light());
    ctx.settings.save();
    redraw_key(ctx, kind);
}

/// Redraw and present the backlight key alone, after the backlight switched on or off.
fn redraw_key(ctx: &mut Ctx, kind: Kind) {
    let Some(rows) = light_rows(ctx, kind) else { return };
    let r = rows.draw_power_key(ctx);
    ctx.present(r, Refresh::Page);
}

/// Set light or warmth to `level` (0..=20 cells), push it to the hardware, save, and redraw and
/// present just that row. Setting the light with the backlight off switches it on too (the key
/// is redrawn as well then).
pub fn set_level(ctx: &mut Ctx, kind: Kind, warmth: bool, level: u32) {
    let Some(rows) = light_rows(ctx, kind) else { return };
    let was_on = ctx.settings.backlight;
    let value = (level * LIGHT_STEP).min(100);
    let row = if warmth {
        if !rows.warmth {
            return;
        }
        ctx.settings.warmth = value;
        ctx.hw.set_warmth(value);
        ROW_WARM
    } else {
        ctx.settings.backlight = true;
        ctx.settings.light = value;
        ROW_LIGHT
    };
    ctx.hw.set_brightness(ctx.settings.effective_light());
    ctx.settings.save();
    if was_on != ctx.settings.backlight {
        redraw_key(ctx, kind);
    }
    rows.draw_row(ctx, row);
    ctx.present(rows.row_rect(row), Refresh::Page);
}

#[cfg(test)]
fn test_fonts() -> Fonts {
    Fonts::new(crate::gfx::discover(std::path::Path::new("/nonexistent")), crate::gfx::BUILTIN_NAME).unwrap()
}

#[cfg(test)]
fn test_layout(kind: Kind, warmth: bool, wifi: bool) -> Layout {
    Layout::measure(&test_fonts(), kind, warmth, wifi)
}

/// Script token that taps the middle of the reader menu's "Go to mark" button.
#[cfg(test)]
pub(crate) fn tap_go_to_mark() -> String {
    let p = LightPanel::with_warmth(&test_fonts(), true, 1448);
    let (x, y, w, h) = p.mark_hit();
    format!("tap:{},{}", x + w / 2, y + h / 2)
}

/// Script tokens that open the library menu and tap `b` (test hardware: 1072 px wide, with warmth).
#[cfg(test)]
pub(crate) fn tap_button(wifi: bool, b: LibButton) -> String {
    let i = library_buttons(wifi).iter().position(|&x| x == b).expect("button not in this layout");
    let (x, y, w, h) = test_layout(Kind::Library, true, wifi).button(i);
    let (ix, iy, iw, ih) = icon_rect(1072);
    format!("tap:{},{};tap:{},{}", ix + iw / 2, iy + ih / 2, x + w / 2, y + h / 2)
}


/// Script token that taps the middle of button `i` of the reader's menu.
#[cfg(test)]
pub(crate) fn tap_reader_button(i: usize) -> String {
    let (x, y, w, h) = test_layout(Kind::Reader, true, false).button(i);
    format!("tap:{},{}", x + w / 2, y + h / 2)
}

/// Script token that taps the backlight key of the reader's menu (test hardware has warmth).
#[cfg(test)]
pub(crate) fn tap_reader_power() -> String {
    let (x, y) = power_centre(&LightPanel::with_warmth(&test_fonts(), true, 1448).rows);
    format!("tap:{x},{y}")
}

/// Script token that taps the flush key of the reader's menu.
#[cfg(test)]
pub(crate) fn tap_reader_flush() -> String {
    let (x, y) = flush_centre(&LightPanel::with_warmth(&test_fonts(), true, 1448).rows);
    format!("tap:{x},{y}")
}

/// Script token that opens the library menu and taps its flush key.
#[cfg(test)]
pub(crate) fn tap_library_flush() -> String {
    let (x, y) = flush_centre(&test_layout(Kind::Library, true, false).rows.unwrap());
    let (ix, iy, iw, ih) = icon_rect(1072);
    format!("tap:{},{};tap:{x},{y}", ix + iw / 2, iy + ih / 2)
}

/// Centre of the flush key at the right end of the backlight row.
#[cfg(test)]
fn flush_centre(r: &LightRows) -> (i32, i32) {
    (r.x + r.w - KEY / 2, r.row_y(ROW_POWER) + r.power_h / 2)
}

/// Centre of the backlight key, left of the flush key.
#[cfg(test)]
fn power_centre(r: &LightRows) -> (i32, i32) {
    (r.x + r.w - KEY - KEYS_GAP - KEY / 2, r.row_y(ROW_POWER) + r.power_h / 2)
}

/// Script token that taps cell `cell` (1..=20) of the reader menu's light (or warmth) row.
#[cfg(test)]
pub(crate) fn tap_reader_cell(warmth: bool, cell: u32) -> String {
    let r = LightPanel::with_warmth(&test_fonts(), true, 1448).rows;
    let (cx, cw) = r.cells();
    let y = r.row_y(if warmth { ROW_WARM } else { ROW_LIGHT }) + r.level_h / 2;
    format!("tap:{},{y}", cx + (cell as i32 - 1) * cw / 20 + cw / 40)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i32 = 1448;
    const NONE: (u32, u32) = (0, 0);

    #[test]
    fn library_row_follows_wifi_availability() {
        use LibButton::*;
        assert_eq!(library_buttons(true), [Text, Usb, Wifi]);
        assert_eq!(library_buttons(false), [Text, Usb]);
        assert_eq!(test_layout(Kind::Library, true, true).buttons, 3);
        assert_eq!(test_layout(Kind::Library, true, false).buttons, 2);
        assert_eq!(test_layout(Kind::Reader, true, false).buttons, 4);
        assert_eq!(test_layout(Kind::Reader, true, true).buttons, 4);
    }

    #[test]
    fn every_library_button_has_a_symbol_of_the_same_size() {
        for b in [LibButton::Text, LibButton::Usb, LibButton::Wifi] {
            assert!(b.symbol().is_some(), "{b:?}");
        }
        for g in [Glyph::UsbSmall, Glyph::WifiSmall, Glyph::Shelf, Glyph::List, Glyph::Book] {
            assert_eq!((g.size(), g.height()), (40, 40), "{g:?}");
        }
    }

    #[test]
    fn buttons_are_spread_across_the_card_without_overlap() {
        for (kind, wifi) in [(Kind::Library, true), (Kind::Library, false), (Kind::Reader, false)] {
            let lay = test_layout(kind, true, wifi);
            let mut prev_right = INNER_X;
            for i in 0..lay.buttons {
                let (x, _, w, _) = lay.button(i);
                assert!(x >= prev_right, "button {i} overlaps the previous one");
                prev_right = x + w;
            }
            assert_eq!(lay.button(0).0, INNER_X, "first button at the left edge");
            assert!((INNER_X + INNER_W - prev_right).abs() <= 2, "last button at the right edge: {prev_right}");
        }
    }

    #[test]
    fn taps_hit_the_buttons_that_are_drawn_in_both_layouts() {
        for wifi in [true, false] {
            let lay = test_layout(Kind::Library, true, wifi);
            let list = library_buttons(wifi);
            for (i, b) in list.iter().enumerate() {
                let (x, y, w, h) = lay.button(i);
                assert_eq!(hit_test(&lay, x + w / 2, y + h / 2, NONE), Hit::Button(i));
                let want = match b {
                    LibButton::Text => matches!(b.action(), Action::OpenSettings),
                    LibButton::Usb => matches!(b.action(), Action::OpenUsb),
                    LibButton::Wifi => matches!(b.action(), Action::OpenWifi),
                };
                assert!(want, "{b:?}");
            }
            // Between the last button and the card's edge is nothing.
            let (x, y, w, h) = lay.button(list.len() - 1);
            assert_eq!(hit_test(&lay, x + w + 15, y + h / 2, NONE), Hit::Inside);
        }
    }

    fn check_rows(r: &LightRows, hit_at: &dyn Fn(i32, i32, (u32, u32)) -> Hit) {
        let c = power_centre(r);
        assert_eq!(hit_at(c.0, c.1, NONE), Hit::Power);
        let f = flush_centre(r);
        assert_eq!(hit_at(f.0, f.1, NONE), Hit::Flush);
        // The two hit boxes meet in the gap without overlapping, and cover both keys' edges.
        let mid = r.x + r.w - KEY - KEYS_GAP / 2;
        assert_eq!(hit_at(mid - 1, c.1, NONE), Hit::Power);
        assert_eq!(hit_at(mid, c.1, NONE), Hit::Flush);
        assert_eq!(hit_at(r.x + r.w - 1, c.1, NONE), Hit::Flush);
        assert_eq!(hit_at(r.x + r.w - KEY - KEYS_GAP - KEY, c.1, NONE), Hit::Power);
        // The "Display" label is nothing.
        assert_eq!(hit_at(r.x + 20, c.1, NONE), Hit::Inside);
        let (cx, cw) = r.cells();
        for (row, mk) in [(ROW_LIGHT, Hit::Light as fn(u32) -> Hit), (ROW_WARM, Hit::Warm as fn(u32) -> Hit)] {
            if row == ROW_WARM && !r.warmth {
                continue;
            }
            let y = r.row_y(row) + r.level_h / 2;
            // Cell i (slot i of 20) sets level i + 1; the last lit cell steps down.
            for i in 0..20 {
                let x = cx + i * cw / 20 + cw / 40;
                assert_eq!(hit_at(x, y, NONE), mk(i as u32 + 1), "cell {i}");
                let cur = if row == ROW_LIGHT { (i as u32 + 1, 0) } else { (0, i as u32 + 1) };
                assert_eq!(hit_at(x, y, cur), mk(i as u32), "cell {i} is the last lit one");
            }
            // Full row height; the markers at the ends and the gaps beside them are nothing.
            let ry = r.row_y(row);
            assert_eq!(hit_at(cx, ry, NONE), mk(1));
            assert_eq!(hit_at(cx + cw - 1, ry + r.level_h - 1, NONE), mk(20));
            assert_eq!(hit_at(r.x + 10, y, NONE), Hit::Inside);
            assert_eq!(hit_at(r.x + r.w - 10, y, NONE), Hit::Inside);
        }
        if !r.warmth {
            // No third row: below the light row is not a warmth control.
            let y = r.row_y(ROW_WARM);
            assert!(!matches!(hit_at(cx + 10, y + 10, NONE), Hit::Warm(_)));
        }
    }

    #[test]
    fn library_light_controls_hit_what_is_drawn() {
        for warmth in [true, false] {
            for wifi in [true, false] {
                let lay = test_layout(Kind::Library, warmth, wifi);
                let rows = lay.rows.unwrap();
                assert_eq!((rows.x, rows.w, rows.power_h, rows.level_h), (72, 940, 84, 96));
                                assert_eq!(lay.btn_y, 24 + 4 + 108 + 4);
                assert_eq!(rows.y, lay.btn_y + lay.btn_h + 26, "rows sit below the buttons");
                check_rows(&rows, &|x, y, l| hit_test(&lay, x, y, l));
                let (x, y, w, h) = lay.close_rect();
                assert_eq!(hit_test(&lay, x + w / 2, y + h / 2, NONE), Hit::Close);
                // Off the card, and on its shadow, is outside.
                assert_eq!(hit_test(&lay, 500, lay.card.y + lay.card.h + 1, NONE), Hit::Outside);
                assert_eq!(hit_test(&lay, 20, 200, NONE), Hit::Outside);
                assert_eq!(hit_test(&lay, 536, 60, NONE), Hit::Inside);
                // The shadow stays on the screen.
                assert!(lay.card.bottom() <= H);
            }
        }
    }

    #[test]
    fn reader_cards_hit_what_is_drawn() {
        for warmth in [true, false] {
            let top = test_layout(Kind::Reader, warmth, false);
            let bot = LightPanel::with_warmth(&test_fonts(), warmth, H);
            assert!(top.rows.is_none());
            assert_eq!((top.card.x, top.card.y, top.card.w), (36, 24, 1012));
            assert_eq!(bot.card.h, if warmth { 452 } else { 352 });
            assert_eq!(bot.card.y + bot.card.h, H - 36);
            assert_eq!(bot.card.bottom(), H - 24, "the 12 px shadow stays on the screen");
            assert_eq!(bot.rows.level_h, 96);
            assert_eq!(bot.rows.y, bot.card.y + 4 + 18 + MARK_BLOCK_H);
            check_rows(&bot.rows, &|x, y, l| reader_hit_test(&top, &bot, x, y, l));
            assert!(top.btn_y > READER_DETAIL_BASE, "buttons below the details");
            for i in 0..4 {
                let (x, y, w, h) = top.button(i);
                assert_eq!(reader_hit_test(&top, &bot, x + w / 2, y + h / 2, NONE), Hit::Button(i));
            }
        }
    }

    #[test]
    fn go_to_mark_is_hit_only_when_there_is_a_mark() {
        for warmth in [true, false] {
            let mut bot = LightPanel::with_warmth(&test_fonts(), warmth, H);
            let top = test_layout(Kind::Reader, warmth, false);
            let (x, y, w, h) = bot.mark_hit();
            let (cx, cy) = (x + w / 2, y + h / 2);
            // Disabled: the tap lands on the card and nothing.
            assert_eq!(reader_hit_test(&top, &bot, cx, cy, NONE), Hit::Inside);
            bot.mark = Some(MarkInfo { word: "universally".into(), page: 12 });
            assert_eq!(reader_hit_test(&top, &bot, cx, cy, NONE), Hit::GoToMark);
            // The text on the left, and the Display row below, are not the button.
            assert_eq!(reader_hit_test(&top, &bot, INNER_X + 20, cy, NONE), Hit::Inside);
            assert_ne!(reader_hit_test(&top, &bot, cx, bot.rows.row_y(ROW_POWER) + 4, NONE), Hit::GoToMark);
            // The button's right edge lines up with the backlight key's.
            assert_eq!(bot.mark_btn_x() + bot.mark_btn_w, bot.rows.x + bot.rows.w);
            // The rule and the rows below it do not overlap the mark row.
            assert!(bot.mark_y + MARK_ROW_H + MARK_RULE_H <= bot.rows.y);
            assert_eq!(bot.card.y + bot.card.h + CARD_SHADOW, H - PANEL_BOTTOM + CARD_SHADOW);
        }
    }

    #[test]
    fn a_tap_off_the_reader_cards_is_outside() {
        for warmth in [true, false] {
            let top = test_layout(Kind::Reader, warmth, false);
            let bot = LightPanel::with_warmth(&test_fonts(), warmth, H);
            for y in [top.card.y + top.card.h, 700, bot.card.y - 1] {
                assert_eq!(reader_hit_test(&top, &bot, 536, y, NONE), Hit::Outside);
                assert_eq!(reader_hit_test(&top, &bot, 60, y, NONE), Hit::Outside);
            }
            // Beside the cards (the shadow's strip and the right margin).
            assert_eq!(reader_hit_test(&top, &bot, 30, 60, NONE), Hit::Outside);
            assert_eq!(reader_hit_test(&top, &bot, 1060, 60, NONE), Hit::Outside);
            assert_eq!(reader_hit_test(&top, &bot, 30, bot.card.y + 50, NONE), Hit::Outside);
            // On the cards but on nothing.
            assert_eq!(reader_hit_test(&top, &bot, 536, 60, NONE), Hit::Inside);
            assert_eq!(reader_hit_test(&top, &bot, 536, bot.card.y + 2, NONE), Hit::Inside);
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
