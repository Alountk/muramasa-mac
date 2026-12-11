//! How the settings menu looks: a panel drawn into a picture that is laid over the paused game. What the menu does
//! is in `menu.rs`, so this look can be replaced without touching it.
use crate::menu::{Language, Menu, Row, Settings, FULL_VOLUME, MATCH_WINDOW, ROWS};
use ab_glyph::{Font, FontVec, Glyph, PxScale, ScaleFont};

/// Twice the game's picture, so the text stays sharp in a large window.
const WIDTH: usize = 1920;
const HEIGHT: usize = 1088;

const SHADE: [u8; 4] = [0, 0, 0, 150];
const PANEL: [u8; 4] = [18, 20, 26, 238];
const EDGE: [u8; 4] = [178, 150, 98, 255];
const HIGHLIGHT: [u8; 4] = [92, 30, 30, 255];
const TEXT: [u8; 4] = [236, 232, 222, 255];
const FAINT: [u8; 4] = [160, 156, 148, 255];

const LEFT: usize = 460;
const TOP: usize = 46;
const PANEL_WIDTH: usize = 1000;
const PANEL_HEIGHT: usize = 996;
const ROW_HEIGHT: usize = 96;
const FIRST_ROW: usize = TOP + 190;

struct Canvas {
    rgba: Vec<u8>,
}

impl Canvas {
    fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, colour: [u8; 4]) {
        for row in y..(y + height).min(HEIGHT) {
            for column in x..(x + width).min(WIDTH) {
                let at = (row * WIDTH + column) * 4;
                self.rgba[at..at + 4].copy_from_slice(&colour);
            }
        }
    }

    /// Writes `text` with its baseline at `y`, starting at `x`, over what is there (which must be near opaque).
    fn write(&mut self, font: &FontVec, size: f32, x: f32, y: f32, colour: [u8; 4], text: &str) {
        let scaled = font.as_scaled(PxScale::from(size));
        let mut pen = x;
        for c in text.chars() {
            let id = scaled.glyph_id(c);
            let glyph: Glyph = id.with_scale_and_position(size, ab_glyph::point(pen, y));
            pen += scaled.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|dx, dy, cover| {
                let (px, py) = (
                    bounds.min.x as i32 + dx as i32,
                    bounds.min.y as i32 + dy as i32,
                );
                if px < 0 || py < 0 || px >= WIDTH as i32 || py >= HEIGHT as i32 {
                    return;
                }
                let at = (py as usize * WIDTH + px as usize) * 4;
                let cover = cover.clamp(0.0, 1.0);
                for (under, over) in self.rgba[at..at + 3].iter_mut().zip(colour) {
                    let mixed = f32::from(*under) * (1.0 - cover) + f32::from(over) * cover;
                    *under = mixed.round() as u8;
                }
            });
        }
    }
}

fn label(row: Row) -> &'static str {
    match row {
        Row::Volume => "Volume",
        Row::Fullscreen => "Full screen",
        Row::Resolution => "Resolution",
        Row::SharpText => "Enhanced text",
        Row::Language => "Language",
        Row::Resume => "Resume",
        Row::Quit => "Quit game",
    }
}

fn on_off(on: bool) -> &'static str {
    if on {
        "On"
    } else {
        "Off"
    }
}

fn resolution(times: u32) -> String {
    if times == MATCH_WINDOW {
        "Auto".to_string()
    } else {
        format!("{times}x  {} × {}", 960 * times, 544 * times)
    }
}

/// What the language row says beside the language chosen.
fn language_note(menu: &Menu, chosen: Language) -> Option<&'static str> {
    if !menu.spanish_installed {
        Some("no translation")
    } else if chosen != menu.running {
        Some("at next start")
    } else {
        None
    }
}

/// The menu as it stands, as a picture the size of the screen: see-through outside the panel.
pub fn draw(font: &FontVec, menu: &Menu, settings: Settings) -> render::Texture {
    let mut canvas = Canvas {
        rgba: SHADE.repeat(WIDTH * HEIGHT),
    };
    canvas.fill(LEFT - 4, TOP - 4, PANEL_WIDTH + 8, PANEL_HEIGHT + 8, EDGE);
    canvas.fill(LEFT, TOP, PANEL_WIDTH, PANEL_HEIGHT, PANEL);
    let x = (LEFT + 60) as f32;
    canvas.write(font, 72.0, x, (TOP + 100) as f32, TEXT, "Settings");
    canvas.write(font, 34.0, x + 300.0, (TOP + 100) as f32, EDGE, "pre-beta");
    for (i, row) in ROWS.into_iter().enumerate() {
        let top = FIRST_ROW + i * ROW_HEIGHT;
        if row == menu.selected() {
            canvas.fill(LEFT + 30, top, PANEL_WIDTH - 60, ROW_HEIGHT - 12, HIGHLIGHT);
        }
        let baseline = (top + 58) as f32;
        canvas.write(font, 48.0, x, baseline, TEXT, label(row));
        let value = LEFT + 560;
        let shown = match row {
            Row::Volume => {
                for step in 0..FULL_VOLUME {
                    let colour = if step < settings.volume {
                        TEXT
                    } else {
                        [70, 70, 78, 255]
                    };
                    canvas.fill(value + step as usize * 34, top + 24, 24, 36, colour);
                }
                continue;
            }
            Row::Fullscreen => on_off(settings.fullscreen).to_string(),
            Row::Resolution => resolution(settings.resolution),
            Row::SharpText => on_off(settings.sharp_text).to_string(),
            Row::Language => {
                if let Some(note) = language_note(menu, settings.language) {
                    canvas.write(font, 30.0, (value + 200) as f32, baseline, FAINT, note);
                }
                match settings.language {
                    Language::English => "English".to_string(),
                    Language::Spanish => "Español".to_string(),
                }
            }
            Row::Resume | Row::Quit => continue,
        };
        canvas.write(font, 48.0, value as f32, baseline, TEXT, &shown);
    }
    canvas.write(
        font,
        30.0,
        x,
        (TOP + PANEL_HEIGHT - 40) as f32,
        FAINT,
        "Arrows: choose and change     X: confirm     Z, Esc or F1: back",
    );
    render::Texture {
        width: WIDTH,
        height: HEIGHT,
        rgba: canvas.rgba.into(),
        linear: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::Press;

    fn font() -> Option<FontVec> {
        FontVec::try_from_vec(std::fs::read(crate::SYSTEM_SERIF).ok()?).ok()
    }

    #[test]
    fn the_language_row_says_when_a_choice_will_not_or_not_yet_show() {
        let installed = Menu::new(true, Language::English);
        assert_eq!(language_note(&installed, Language::English), None);
        assert_eq!(
            language_note(&installed, Language::Spanish),
            Some("at next start")
        );
        // Spanish saved, then the translation removed: no restart will bring it.
        let removed = Menu::new(false, Language::English);
        assert_eq!(
            language_note(&removed, Language::Spanish),
            Some("no translation")
        );
    }

    #[test]
    fn the_picture_shows_the_selected_row_and_the_values() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let mut menu = Menu::default();
        let mut settings = Settings::default();
        let first = draw(&font, &menu, settings);
        assert_eq!(first.rgba.len(), WIDTH * HEIGHT * 4);
        // See-through outside the panel, so the game shows behind.
        assert_eq!(&first.rgba[..4], &SHADE);
        menu.press(Press::Down, &mut settings);
        let moved = draw(&font, &menu, settings);
        assert!(moved.rgba != first.rgba, "the highlight moved");
        menu.press(Press::Confirm, &mut settings);
        let changed = draw(&font, &menu, settings);
        assert!(changed.rgba != moved.rgba, "the value changed");
        // `MURAMASA_MENU_PNG=file.png` writes the picture, to look at it.
        if let Some(file) = std::env::var_os("MURAMASA_MENU_PNG") {
            let png = render::encode_png(WIDTH as u32, HEIGHT as u32, &changed.rgba);
            std::fs::write(file, png).expect("write the picture");
        }
    }
}
