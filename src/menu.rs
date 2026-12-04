//! The menu panel shared by the library and the reader: drawn over the top of the screen,
//! full width, ending in a heavy rule. Holds the frontlight rows and a row of buttons (three in the
//! library, four in the reader).

use crate::display::{Rect, Refresh};
use crate::gfx::Face;
use crate::ui::*;

/// Width of the status area (right-aligned text of about "HH:MM · NN%" plus the charging bolt).
const STATUS_W: i32 = 190;
const ROW_PITCH: i32 = 110;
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

/// Left edge of the "-" button, and the distance from it to the level bar.
fn minus_x(kind: Kind) -> i32 {
    kind.margin() + 170
}

fn bar_x(kind: Kind) -> i32 {
    minus_x(kind) + 150
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    LightDown,
    LightUp,
    WarmDown,
    WarmUp,
    /// One of the buttons, left to right.
    Button(usize),
    /// The close button (library variant only).
    Close,
    /// On the panel but on nothing.
    Inside,
    /// Below the panel.
    Outside,
}

/// Vertical layout of a panel (pixels from the top of the screen).
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub kind: Kind,
    pub light_y: i32,
    pub warm_y: Option<i32>,
    pub btn_y: i32,
    pub rule_y: i32,
    /// Total height; the panel is the rect (0, 0, w, h).
    pub h: i32,
}

impl Layout {
    pub fn new(ctx: &Ctx, kind: Kind) -> Layout {
        Layout::with_warmth(ctx.hw.has_warmth(), kind)
    }

    pub fn with_warmth(warmth: bool, kind: Kind) -> Layout {
        let rows = if warmth { 2 } else { 1 };
        let (light_y, btn_y, last_bottom);
        match kind {
            Kind::Library => {
                light_y = 150;
                btn_y = light_y + rows * ROW_PITCH + 10;
                last_bottom = btn_y + BTN_H;
            }
            Kind::Reader => {
                btn_y = 130;
                light_y = btn_y + BTN_H + 26;
                last_bottom = light_y + (rows - 1) * ROW_PITCH + CTRL_H;
            }
        }
        let rule_y = last_bottom + 22;
        Layout { kind, light_y, warm_y: warmth.then_some(light_y + ROW_PITCH), btn_y, rule_y, h: rule_y + RULE_H }
    }

    /// Number of buttons in the row.
    pub fn buttons(&self) -> usize {
        match self.kind {
            Kind::Library => 3,
            Kind::Reader => 4,
        }
    }

    /// Rect of button `i` (0..`buttons()`): equal widths, equal gaps.
    pub fn button(&self, w: i32, i: usize) -> (i32, i32, i32, i32) {
        let m = self.kind.margin();
        let n = self.buttons() as i32;
        let bw = (w - 2 * m - (n - 1) * BTN_GAP) / n;
        (m + i as i32 * (bw + BTN_GAP), self.btn_y, bw, BTN_H)
    }

    pub fn rect(&self, w: i32) -> Rect {
        Rect { x: 0, y: 0, w: w as u32, h: self.h as u32 }
    }
}

fn plus_x(w: i32, kind: Kind) -> i32 {
    w - kind.margin() - CTRL_W
}

/// The header icon button of the library (menu button closed, close button open).
pub fn icon_rect(w: i32) -> (i32, i32, i32, i32) {
    (w - LIBRARY_MARGIN - ICON_W, EXIT_Y, ICON_W, EXIT_H)
}

/// Baseline of the library header text and of its status.
fn library_base(ctx: &Ctx) -> i32 {
    EXIT_Y + EXIT_H / 2 + (ctx.fonts.ascent(Face::Bold, 44.0) * 0.35) as i32
}

const READER_TITLE_BASE: i32 = 58;
const READER_DETAIL_BASE: i32 = 106;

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

fn draw_row(ctx: &mut Ctx, kind: Kind, y: i32, label: &str, value: u32) {
    let w = ctx.w();
    ctx.canvas.fill_rect(0, y, w, CTRL_H, WHITE);
    let base = y + CTRL_H / 2 + 12;
    ctx.text(Face::Regular, 36.0, kind.margin() as f32, base, label);
    ctx.sign_button((minus_x(kind), y, CTRL_W, CTRL_H), false);
    ctx.level_bar(bar_x(kind), y + (CTRL_H - LEVEL_BAR_H) / 2, ((value + 5) / 10).min(10));
    let vx = bar_x(kind) + LEVEL_BAR_W;
    ctx.text_centered(Face::Bold, 40.0, vx, plus_x(w, kind) - vx, base + 2, &value.to_string());
    ctx.sign_button((plus_x(w, kind), y, CTRL_W, CTRL_H), true);
}

/// Draw the whole panel. `title`, `detail` (left) and `right` are the reader's header lines (ignored for
/// the library). Does not present.
pub fn draw(ctx: &mut Ctx, kind: Kind, title: &str, detail: &str, right: &str, st: &Status) {
    let w = ctx.w();
    let lay = Layout::new(ctx, kind);
    ctx.canvas.fill_rect(0, 0, w, lay.h, WHITE);
    let labels: Vec<String> = match kind {
        Kind::Library => {
            let base = library_base(ctx);
            ctx.text(Face::Bold, 44.0, LIBRARY_MARGIN as f32, base, "Library");
            ctx.icon_button(icon_rect(w), Icon::Close);
            vec!["Aa Text".into(), "USB transfer".into(), ctx.exit_label().into()]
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
    let (light, warmth) = (ctx.settings.light, ctx.settings.warmth);
    draw_row(ctx, kind, lay.light_y, "Light", light);
    if let Some(wy) = lay.warm_y {
        draw_row(ctx, kind, wy, "Warmth", warmth);
    }
    for (i, l) in labels.iter().enumerate() {
        ctx.button(lay.button(w, i), l);
    }
    ctx.canvas.hline(0, lay.rule_y, w, RULE_H, BLACK);
}

/// What a tap at (x, y) hits on the panel.
pub fn hit_test(lay: &Layout, w: i32, x: i32, y: i32) -> Hit {
    if y >= lay.h {
        return Hit::Outside;
    }
    if lay.kind == Kind::Library && hit(icon_rect(w), x, y) {
        return Hit::Close;
    }
    let row = |ry: i32, down: Hit, up: Hit| {
        if hit((minus_x(lay.kind), ry, CTRL_W, CTRL_H), x, y) {
            Some(down)
        } else if hit((plus_x(w, lay.kind), ry, CTRL_W, CTRL_H), x, y) {
            Some(up)
        } else {
            None
        }
    };
    if let Some(h) = row(lay.light_y, Hit::LightDown, Hit::LightUp) {
        return h;
    }
    if let Some(h) = lay.warm_y.and_then(|wy| row(wy, Hit::WarmDown, Hit::WarmUp)) {
        return h;
    }
    for i in 0..lay.buttons() {
        if hit(lay.button(w, i), x, y) {
            return Hit::Button(i);
        }
    }
    Hit::Inside
}

/// Step light or warmth, push it to the hardware, save, and redraw and present just that row.
pub fn adjust(ctx: &mut Ctx, kind: Kind, warmth: bool, up: bool) {
    let lay = Layout::new(ctx, kind);
    let (y, label, value) = if warmth {
        let Some(y) = lay.warm_y else { return };
        ctx.settings.change_warmth(up);
        ctx.hw.set_warmth(ctx.settings.warmth);
        (y, "Warmth", ctx.settings.warmth)
    } else {
        ctx.settings.change_light(up);
        ctx.hw.set_brightness(ctx.settings.light);
        (lay.light_y, "Light", ctx.settings.light)
    };
    ctx.settings.save();
    draw_row(ctx, kind, y, label, value);
    let w = ctx.canvas.w;
    ctx.present(Rect { x: 0, y: y as u32, w, h: CTRL_H as u32 }, Refresh::Page);
}
