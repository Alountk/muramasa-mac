//! The window's layout and drawing, in pixels: where each part is, what a click on it means, and the picture of it all.
use crate::{Sheet, State, Zone};
use ab_glyph::FontVec;
use paint::{Art, Canvas};

const BACKGROUND: [u8; 4] = [24, 24, 28, 255];
const PANEL: [u8; 4] = [38, 38, 44, 255];
const SELECTED: [u8; 4] = [70, 90, 140, 255];
const TEXT: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [150, 150, 160, 255];
const BUTTON: [u8; 4] = [60, 64, 78, 255];
const BUTTON_OFF: [u8; 4] = [40, 40, 46, 255];
const ZONE: [u8; 4] = [255, 70, 70, 255];

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Rect {
    fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.x as f32
            && y >= self.y as f32
            && x < (self.x + self.w) as f32
            && y < (self.y + self.h) as f32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Choose a picture of the player's own for the selected sheet.
    Choose,
    /// Switch the selected version off or on.
    Toggle,
    Undo,
    Remove,
    /// Make the pack from what is in use.
    Pack,
}

const BUTTONS: [Button; 5] = [
    Button::Choose,
    Button::Toggle,
    Button::Undo,
    Button::Remove,
    Button::Pack,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// The row of a sheet in the list, counted from the first sheet.
    Row(usize),
    Button(Button),
}

/// Where everything is for a window of `width` x `height` pixels at `unit` pixels to a point.
pub struct Layout {
    pub list: Rect,
    pub row_height: usize,
    pub original: Rect,
    pub mine: Rect,
    pub status: Rect,
    pub buttons: [(Button, Rect); 5],
}

impl Layout {
    pub fn new(width: usize, height: usize, unit: f32) -> Layout {
        let u = |n: f32| (n * unit) as usize;
        let (m, gap) = (u(12.0), u(8.0));
        let list = Rect {
            x: m,
            y: m,
            w: u(280.0),
            h: height.saturating_sub(2 * m),
        };
        let right_x = list.x + list.w + m;
        let right_w = width.saturating_sub(right_x + m);
        let button_h = u(34.0);
        let button_y = height.saturating_sub(m + button_h);
        let button_w = right_w.saturating_sub(4 * gap) / 5;
        let buttons = BUTTONS.map(|b| {
            let i = BUTTONS.iter().position(|&x| x == b).unwrap_or(0);
            (
                b,
                Rect {
                    x: right_x + i * (button_w + gap),
                    y: button_y,
                    w: button_w,
                    h: button_h,
                },
            )
        });
        let status = Rect {
            x: right_x,
            y: button_y.saturating_sub(u(26.0)),
            w: right_w,
            h: u(22.0),
        };
        let panes_y = m + u(26.0);
        let panes_h = status.y.saturating_sub(panes_y + gap);
        let pane_w = right_w.saturating_sub(gap) / 2;
        Layout {
            list,
            row_height: u(26.0),
            original: Rect {
                x: right_x,
                y: panes_y,
                w: pane_w,
                h: panes_h,
            },
            mine: Rect {
                x: right_x + pane_w + gap,
                y: panes_y,
                w: pane_w,
                h: panes_h,
            },
            status,
            buttons,
        }
    }

    /// How many rows of the list show at once.
    pub fn rows(&self) -> usize {
        self.list.h / self.row_height.max(1)
    }

    /// What a click at `(x, y)` means, with the list scrolled `first` rows and `count` sheets in it.
    pub fn hit(&self, x: f32, y: f32, first: usize, count: usize) -> Option<Hit> {
        if let Some((b, _)) = self.buttons.iter().find(|(_, r)| r.holds(x, y)) {
            return Some(Hit::Button(*b));
        }
        if self.list.holds(x, y) {
            let row = first + (y as usize - self.list.y) / self.row_height.max(1);
            return (row < count).then_some(Hit::Row(row));
        }
        None
    }
}

/// How a picture of `iw` x `ih` fits a pane `pane`: where it goes and how big, keeping its shape.
pub fn fit(pane: Rect, iw: usize, ih: usize) -> Rect {
    if iw == 0 || ih == 0 || pane.w == 0 || pane.h == 0 {
        return Rect {
            x: pane.x,
            y: pane.y,
            w: 0,
            h: 0,
        };
    }
    let scale = (pane.w as f32 / iw as f32).min(pane.h as f32 / ih as f32);
    let (w, h) = (
        ((iw as f32 * scale) as usize).max(1),
        ((ih as f32 * scale) as usize).max(1),
    );
    Rect {
        x: pane.x + (pane.w - w) / 2,
        y: pane.y + (pane.h - h) / 2,
        w,
        h,
    }
}

/// Where a zone of an `iw` x `ih` picture falls inside `at`, the rectangle the picture is drawn in.
pub fn zone_rect(zone: Zone, iw: usize, ih: usize, at: Rect) -> Rect {
    let to = |v: u32, size: usize, span: usize| (v as usize * span) / size.max(1);
    let (x0, x1) = (to(zone[0], iw, at.w), to(zone[2], iw, at.w));
    let (y0, y1) = (to(zone[1], ih, at.h), to(zone[3], ih, at.h));
    Rect {
        x: at.x + x0,
        y: at.y + y0,
        w: (x1 - x0).max(1),
        h: (y1 - y0).max(1),
    }
}

fn outline(canvas: &mut Canvas, r: Rect, colour: [u8; 4]) {
    canvas.fill(r.x, r.y, r.w, 1, colour);
    canvas.fill(r.x, (r.y + r.h).saturating_sub(1), r.w, 1, colour);
    canvas.fill(r.x, r.y, 1, r.h, colour);
    canvas.fill((r.x + r.w).saturating_sub(1), r.y, 1, r.h, colour);
}

/// Draws `art` into `at`, nearest texel, over a checkerboard so what is see-through shows.
fn blit(canvas: &mut Canvas, art: &Art, at: Rect) {
    for y in 0..at.h {
        for x in 0..at.w {
            let (px, py) = (at.x + x, at.y + y);
            if px >= canvas.width || py >= canvas.height {
                continue;
            }
            let (sx, sy) = (x * art.width / at.w, y * art.height / at.h);
            let s = &art.rgba[(sy * art.width + sx) * 4..][..4];
            let board: f32 = if (x / 8 + y / 8) % 2 == 0 {
                70.0
            } else {
                100.0
            };
            let a = f32::from(s[3]) / 255.0;
            let at4 = (py * canvas.width + px) * 4;
            for (c, &v) in s.iter().take(3).enumerate() {
                canvas.rgba[at4 + c] = (f32::from(v) * a + board * (1.0 - a)) as u8;
            }
            canvas.rgba[at4 + 3] = 255;
        }
    }
}

/// What the window shows.
pub struct Scene<'a> {
    pub sheets: &'a [Sheet],
    pub first: usize,
    pub selected: Option<usize>,
    pub original: Option<&'a Art>,
    pub mine: Option<&'a Art>,
    /// Whether a version was put aside for the selected sheet.
    pub can_undo: bool,
    pub status: &'a str,
}

fn label(sheet: &Sheet) -> String {
    let mark = match sheet.state {
        State::Original => "  ",
        State::Mine => "● ",
        State::Off => "○ ",
    };
    format!(
        "{mark}{:08x} {}x{}",
        sheet.hash >> 32,
        sheet.width,
        sheet.height
    )
}

fn button_label(button: Button, sheet: Option<&Sheet>) -> &'static str {
    match button {
        Button::Choose => "Use my picture…",
        Button::Toggle if sheet.is_some_and(|s| s.state == State::Off) => "Switch on",
        Button::Toggle => "Switch off",
        Button::Undo => "Undo",
        Button::Remove => "Remove mine",
        Button::Pack => "Make the pack",
    }
}

pub fn draw(scene: &Scene, font: &FontVec, width: usize, height: usize, unit: f32) -> Canvas {
    let mut canvas = Canvas::new(width, height, BACKGROUND);
    let l = Layout::new(width, height, unit);
    let size = 15.0 * unit;
    canvas.fill(l.list.x, l.list.y, l.list.w, l.list.h, PANEL);
    for (i, sheet) in scene
        .sheets
        .iter()
        .enumerate()
        .skip(scene.first)
        .take(l.rows())
    {
        let y = l.list.y + (i - scene.first) * l.row_height;
        if scene.selected == Some(i) {
            canvas.fill(l.list.x, y, l.list.w, l.row_height, SELECTED);
        }
        let colour = if sheet.state == State::Original {
            DIM
        } else {
            TEXT
        };
        canvas.write(
            font,
            size,
            (l.list.x + 8) as f32,
            (y + l.row_height * 3 / 4) as f32,
            colour,
            &label(sheet),
        );
        let zones = format!("{}", sheet.zones.len());
        canvas.write(
            font,
            size,
            (l.list.x + l.list.w) as f32 - 30.0 * unit,
            (y + l.row_height * 3 / 4) as f32,
            DIM,
            &zones,
        );
    }
    let selected = scene.selected.and_then(|i| scene.sheets.get(i));
    for (pane, title, art, zones) in [
        (
            l.original,
            "The game's picture, with its zones",
            scene.original,
            true,
        ),
        (l.mine, "Yours", scene.mine, false),
    ] {
        canvas.write(font, size, pane.x as f32, (pane.y - 8) as f32, DIM, title);
        canvas.fill(pane.x, pane.y, pane.w, pane.h, PANEL);
        match (art, selected) {
            (Some(art), Some(sheet)) => {
                let at = fit(pane, art.width, art.height);
                blit(&mut canvas, art, at);
                if zones {
                    for z in &sheet.zones {
                        outline(
                            &mut canvas,
                            zone_rect(*z, sheet.width, sheet.height, at),
                            ZONE,
                        );
                    }
                }
            }
            _ => {
                let text = if zones {
                    "Choose a picture in the list"
                } else {
                    "No picture of yours for this one"
                };
                canvas.write(
                    font,
                    size,
                    (pane.x + 12) as f32,
                    (pane.y + 28) as f32,
                    DIM,
                    text,
                );
            }
        }
    }
    canvas.write(
        font,
        size,
        l.status.x as f32,
        (l.status.y + l.status.h) as f32 - 4.0,
        TEXT,
        scene.status,
    );
    for (button, r) in l.buttons {
        let live = match button {
            Button::Choose => selected.is_some(),
            Button::Toggle | Button::Remove => selected.is_some_and(|s| s.state != State::Original),
            Button::Undo => scene.can_undo,
            Button::Pack => scene.sheets.iter().any(|s| s.state == State::Mine),
        };
        canvas.fill(r.x, r.y, r.w, r.h, if live { BUTTON } else { BUTTON_OFF });
        let text = button_label(button, selected);
        canvas.write(
            font,
            size,
            (r.x + 10) as f32,
            (r.y + r.h * 2 / 3) as f32,
            if live { TEXT } else { DIM },
            text,
        );
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_on_a_button_a_row_or_nothing_is_told_apart() {
        let l = Layout::new(1100, 700, 1.0);
        let b = l.buttons[1];
        assert_eq!(
            l.hit((b.1.x + 2) as f32, (b.1.y + 2) as f32, 0, 5),
            Some(Hit::Button(Button::Toggle))
        );
        let y = (l.list.y + l.row_height * 2 + 1) as f32;
        assert_eq!(l.hit((l.list.x + 4) as f32, y, 0, 5), Some(Hit::Row(2)));
        assert_eq!(
            l.hit((l.list.x + 4) as f32, y, 10, 20),
            Some(Hit::Row(12)),
            "scrolled"
        );
        assert_eq!(
            l.hit((l.list.x + 4) as f32, y, 0, 2),
            None,
            "below the last row"
        );
        assert_eq!(l.hit(l.list.x as f32 + 400.0, 5.0, 0, 5), None);
    }

    #[test]
    fn the_buttons_and_panes_stay_inside_the_window() {
        for (w, h, u) in [(1100, 700, 1.0), (2200, 1400, 2.0), (900, 500, 1.0)] {
            let l = Layout::new(w, h, u);
            for r in l
                .buttons
                .iter()
                .map(|b| b.1)
                .chain([l.original, l.mine, l.list, l.status])
            {
                assert!(r.x + r.w <= w && r.y + r.h <= h, "{r:?} in {w}x{h}");
            }
            assert!(
                l.original.x + l.original.w <= l.mine.x,
                "the panes do not overlap"
            );
        }
    }

    #[test]
    fn a_picture_fits_its_pane_keeping_its_shape_and_a_zone_lands_inside_it() {
        let pane = Rect {
            x: 100,
            y: 100,
            w: 400,
            h: 200,
        };
        let at = fit(pane, 100, 100);
        assert_eq!((at.w, at.h), (200, 200));
        assert_eq!((at.x, at.y), (200, 100), "centred");
        let z = zone_rect([50, 0, 100, 50], 100, 100, at);
        assert_eq!(
            z,
            Rect {
                x: 300,
                y: 100,
                w: 100,
                h: 100
            }
        );
        assert_eq!(fit(pane, 0, 5).w, 0, "an empty picture takes no room");
    }
}
