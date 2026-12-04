//! Text settings: size, line spacing, frontlight, auto sleep and the font list.

use crate::display::Refresh;
use crate::gfx::Face;
use crate::input::Event;
use crate::ui::*;

const HEADER_H: i32 = 134;
const CTRL_H: i32 = 150;
const CTRL_W: i32 = 200;
/// Top of the first adjust row and the distance between rows.
const SIZE_Y: i32 = 150;
const ROW_PITCH: i32 = 170;
const ROW_H: i32 = 136;
const FOOTER_H: i32 = 100;
const MINUS_X: i32 = 300;
const PLUS_X: i32 = 760;
const BOX: i32 = 56;
const SAMPLE: &str = "The quick brown fox \u{2014} 0123";

pub struct SettingsView {
    page: usize,
    /// Family chosen in the list; applied when Done is tapped.
    selected: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Size,
    Spacing,
    Light,
    Warmth,
    Sleep,
}

/// The adjust rows shown, top to bottom (no warmth row without a warm/cold mixer).
fn rows(ctx: &Ctx) -> Vec<Row> {
    let mut v = vec![Row::Size, Row::Spacing, Row::Light];
    if ctx.hw.has_warmth() {
        v.push(Row::Warmth);
    }
    v.push(Row::Sleep);
    v
}

fn row_y(i: usize) -> i32 {
    SIZE_Y + i as i32 * ROW_PITCH
}

/// Top of the font list: below the adjust rows.
fn list_y(ctx: &Ctx) -> i32 {
    row_y(rows(ctx).len()) - ROW_PITCH + CTRL_H + 50
}

/// Rows per page shrink as adjust rows are added; the touch targets keep their size.
fn rows_per_page(ctx: &Ctx) -> usize {
    ((ctx.h() - FOOTER_H - list_y(ctx)) / ROW_H).max(1) as usize
}

fn minus_rect(y: i32) -> (i32, i32, i32, i32) {
    (MINUS_X, y, CTRL_W, CTRL_H)
}

fn plus_rect(y: i32) -> (i32, i32, i32, i32) {
    (PLUS_X, y, CTRL_W, CTRL_H)
}

/// Outlined button with a minus or plus drawn from rectangles.
fn sign_button(ctx: &mut Ctx, r: (i32, i32, i32, i32), plus: bool) {
    let (x, y, w, h) = r;
    ctx.canvas.fill_rect(x, y, w, h, WHITE);
    ctx.canvas.rect_outline(x, y, w, h, 4, BLACK);
    let (cx, cy) = (x + w / 2, y + h / 2);
    ctx.canvas.fill_rect(cx - 30, cy - 4, 60, 8, BLACK);
    if plus {
        ctx.canvas.fill_rect(cx - 4, cy - 30, 8, 60, BLACK);
    }
}

impl SettingsView {
    pub fn new() -> SettingsView {
        SettingsView { page: 0, selected: String::new() }
    }

    fn pages(&self, ctx: &Ctx) -> usize {
        ctx.fonts.catalog().len().div_ceil(rows_per_page(ctx)).max(1)
    }

    fn adjust_row(&self, ctx: &mut Ctx, y: i32, label: &str, value: &str) {
        let base = y + CTRL_H / 2 + 12;
        ctx.text(Face::Regular, 36.0, MARGIN as f32, base, label);
        sign_button(ctx, minus_rect(y), false);
        let vx = MINUS_X + CTRL_W;
        ctx.text_centered(Face::Bold, 48.0, vx, PLUS_X - vx, base + 4, value);
        sign_button(ctx, plus_rect(y), true);
    }

    fn render(&self, ctx: &mut Ctx) {
        ctx.clear();
        let (w, h) = (ctx.w(), ctx.h());
        let base = EXIT_Y + EXIT_H / 2 + (ctx.fonts.ascent(Face::Bold, 44.0) * 0.35) as i32;
        ctx.text(Face::Bold, 44.0, MARGIN as f32, base, "Text");
        ctx.button(exit_rect(w), "Done");
        ctx.canvas.hline(MARGIN, HEADER_H - 6, w - 2 * MARGIN, 2, BLACK);

        for (i, row) in rows(ctx).into_iter().enumerate() {
            let (label, value) = match row {
                Row::Size => ("Size", ctx.settings.size.to_string()),
                Row::Spacing => ("Spacing", ctx.settings.line_label()),
                Row::Light => ("Light", ctx.settings.light.to_string()),
                Row::Warmth => ("Warmth", ctx.settings.warmth.to_string()),
                Row::Sleep => ("Auto sleep", ctx.settings.auto_sleep_label()),
            };
            self.adjust_row(ctx, row_y(i), label, &value);
        }
        let list_y = list_y(ctx);
        ctx.canvas.hline(MARGIN, list_y - 38, w - 2 * MARGIN, 2, BLACK);
        ctx.text(Face::Regular, 28.0, MARGIN as f32, list_y - 8, "FONT");

        let per = rows_per_page(ctx);
        let n = ctx.fonts.catalog().len();
        let max_w = (w - 2 * MARGIN - BOX - 40) as f32;
        for (row, i) in (self.page * per..n.min((self.page + 1) * per)).enumerate() {
            let y = list_y + row as i32 * ROW_H;
            let name = ctx.fonts.catalog()[i].name.clone();
            let face = ctx.fonts.sample_face(i);
            let t = ctx.truncate(face, 38.0, &name, max_w);
            ctx.text(face, 38.0, MARGIN as f32, y + 58, &t);
            let t = ctx.truncate(face, 30.0, SAMPLE, max_w);
            ctx.text(face, 30.0, MARGIN as f32, y + 106, &t);
            let bx = w - MARGIN - BOX;
            let by = y + (ROW_H - BOX) / 2;
            ctx.canvas.rect_outline(bx, by, BOX, BOX, 4, BLACK);
            if name == self.selected {
                ctx.canvas.fill_rect(bx + 12, by + 12, BOX - 24, BOX - 24, BLACK);
            }
            ctx.canvas.hline(MARGIN, y + ROW_H - 2, w - 2 * MARGIN, 1, GRAY);
        }

        let np = self.pages(ctx);
        let fb = h - FOOTER_H + FOOTER_H / 2 + 12;
        if self.page > 0 {
            ctx.text(Face::Regular, 30.0, MARGIN as f32, fb, "< Prev");
        }
        if self.page + 1 < np {
            let tw = ctx.fonts.text_width(Face::Regular, 30.0, "Next >");
            ctx.text(Face::Regular, 30.0, (w - MARGIN) as f32 - tw, fb, "Next >");
        }
        ctx.text_centered(Face::Regular, 30.0, 0, w, fb, &format!("page {} of {}", self.page + 1, np));
    }

    fn redraw_page(&self, ctx: &mut Ctx) {
        self.render(ctx);
        ctx.present_all(Refresh::Page);
    }

    /// Step one setting; frontlight changes reach the hardware immediately.
    fn adjust(&self, ctx: &mut Ctx, row: Row, up: bool) {
        match row {
            Row::Size => ctx.settings.change_size(up),
            Row::Spacing => ctx.settings.change_line(up),
            Row::Light => {
                ctx.settings.change_light(up);
                ctx.hw.set_brightness(ctx.settings.light);
            }
            Row::Warmth => {
                ctx.settings.change_warmth(up);
                ctx.hw.set_warmth(ctx.settings.warmth);
            }
            Row::Sleep => ctx.settings.change_auto_sleep(up),
        }
    }

    fn turn_to(&mut self, ctx: &mut Ctx, page: usize) {
        if page != self.page {
            self.page = page;
            self.redraw_page(ctx);
        }
    }

    fn next(&mut self, ctx: &mut Ctx) {
        let p = (self.page + 1).min(self.pages(ctx) - 1);
        self.turn_to(ctx, p);
    }

    fn prev(&mut self, ctx: &mut Ctx) {
        self.turn_to(ctx, self.page.saturating_sub(1));
    }

    /// Apply the chosen family (the text size and spacing are read from the settings).
    fn done(&mut self, ctx: &mut Ctx) -> Action {
        if !ctx.fonts.set_family(&self.selected) {
            log!("could not switch to {:?}", self.selected);
        }
        ctx.fonts.drop_samples();
        Action::CloseSettings
    }
}

impl View for SettingsView {
    fn enter(&mut self, ctx: &mut Ctx) {
        self.selected = ctx.fonts.active_name().to_string();
        ctx.fonts.load_samples();
        self.render(ctx);
        ctx.present_all(Refresh::Full);
    }

    fn redraw(&mut self, ctx: &mut Ctx) {
        // Not `enter`: keep the family picked but not yet applied.
        self.render(ctx);
        ctx.present_all(Refresh::Full);
    }

    fn event(&mut self, ev: Event, ctx: &mut Ctx) -> Action {
        match ev {
            Event::Quit => Action::Exit,
            Event::Tick | Event::Power | Event::CoverClosed | Event::CoverOpened => Action::None,
            Event::SwipeLeft => {
                self.next(ctx);
                Action::None
            }
            Event::SwipeRight => {
                self.prev(ctx);
                Action::None
            }
            Event::SwipeUp | Event::SwipeDown => Action::None,
            Event::Tap { x, y } => {
                if DEBUG_TAPS {
                    ctx.debug_tap(x, y);
                }
                if hit(exit_rect(ctx.w()), x, y) {
                    return self.done(ctx);
                }
                let mut changed = true;
                let pressed = rows(ctx).into_iter().enumerate().find_map(|(i, row)| {
                    if hit(minus_rect(row_y(i)), x, y) {
                        Some((row, false))
                    } else if hit(plus_rect(row_y(i)), x, y) {
                        Some((row, true))
                    } else {
                        None
                    }
                });
                if let Some((row, up)) = pressed {
                    self.adjust(ctx, row, up);
                } else if y >= ctx.h() - FOOTER_H {
                    if x < ctx.w() / 3 {
                        self.prev(ctx);
                    } else {
                        self.next(ctx);
                    }
                    changed = false;
                } else if y >= list_y(ctx) {
                    let (per, top) = (rows_per_page(ctx), list_y(ctx));
                    let i = self.page * per + ((y - top) / ROW_H) as usize;
                    match ctx.fonts.catalog().get(i).map(|s| s.name.clone()) {
                        Some(name) if (y - top) / ROW_H < per as i32 => {
                            // Not persisted: the `--font-dir` family exists only for this run.
                            if !name.ends_with("(--font-dir)") {
                                ctx.settings.font = name.clone();
                            }
                            self.selected = name;
                        }
                        _ => changed = false,
                    }
                } else {
                    changed = false;
                }
                if changed {
                    ctx.settings.save();
                    self.redraw_page(ctx);
                }
                Action::None
            }
        }
    }
}
