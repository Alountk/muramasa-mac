//! How the settings menu looks: a panel drawn into a picture that is laid over the paused game. What the menu does
//! is in `menu.rs`, so this look can be replaced without touching it.
use crate::bindings::ACTIONS;
use crate::drawing::{art, lit, logo, spot, Art, Controller, View};
use crate::menu::{
    Language, Menu, Row, Settings, BACK_ROW, FULL_VOLUME, MATCH_WINDOW, RESTORE_ROW, ROWS,
};
use crate::setup::{Setup, Tone};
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
/// A button of the drawn controller that does the selected action.
const LIT: [u8; 4] = [170, 48, 48, 255];

const LEFT: usize = 460;
const TOP: usize = 46;
const PANEL_WIDTH: usize = 1000;
const PANEL_HEIGHT: usize = 996;
const ROW_HEIGHT: usize = 86;
/// The controls screen has many more rows.
const MAPPING_ROW: usize = 40;
const NOT_SAVED: &str = "Could not save: these changes will be lost on quitting.";
const FIRST_ROW: usize = TOP + 190;
/// The controls screen is wider, to hold the table and the drawings of the controller beside it.
const MAPPING_LEFT: usize = 60;
const MAPPING_WIDTH: usize = 1800;
const TABLE_WIDTH: usize = 1000;
const DRAWING_LEFT: usize = 1100;
const FACE_TOP: usize = TOP + 124;
const TOP_VIEW_TOP: usize = TOP + 614;

struct Canvas {
    rgba: Vec<u8>,
}

impl Canvas {
    fn picture(self) -> render::Texture {
        render::Texture {
            width: WIDTH,
            height: HEIGHT,
            rgba: self.rgba.into(),
            linear: true,
        }
    }

    fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, colour: [u8; 4]) {
        for row in y..(y + height).min(HEIGHT) {
            for column in x..(x + width).min(WIDTH) {
                let at = (row * WIDTH + column) * 4;
                self.rgba[at..at + 4].copy_from_slice(&colour);
            }
        }
    }

    /// Mixes the rectangle towards white, so that only `amount` (0 to 1) of what is there shows.
    fn fade(&mut self, x: usize, y: usize, width: usize, height: usize, amount: f32) {
        for row in y..(y + height).min(HEIGHT) {
            for column in x..(x + width).min(WIDTH) {
                let at = (row * WIDTH + column) * 4;
                for byte in &mut self.rgba[at..at + 3] {
                    *byte = (255.0 - (255.0 - f32::from(*byte)) * amount).round() as u8;
                }
            }
        }
    }

    /// Lays a drawing over what is there, with its top left corner at `(x, y)`.
    fn lay(&mut self, art: &Art, x: usize, y: usize) {
        for row in 0..art.height.min(HEIGHT.saturating_sub(y)) {
            for column in 0..art.width.min(WIDTH.saturating_sub(x)) {
                let from = &art.rgba[(row * art.width + column) * 4..][..4];
                let at = ((y + row) * WIDTH + x + column) * 4;
                let cover = f32::from(from[3]) / 255.0;
                for (under, over) in self.rgba[at..at + 3].iter_mut().zip(from) {
                    let mixed = f32::from(*under) * (1.0 - cover) + f32::from(*over) * cover;
                    *under = mixed as u8;
                }
            }
        }
    }

    /// Fills the ellipse with centre `(x, y)`.
    fn ellipse(
        &mut self,
        x: usize,
        y: usize,
        half_width: usize,
        half_height: usize,
        colour: [u8; 4],
    ) {
        let (w, h) = (half_width as f32, half_height as f32);
        for row in y.saturating_sub(half_height)..=y + half_height {
            let dy = (row as f32 - y as f32) / h;
            let reach = (w * (1.0 - dy * dy).max(0.0).sqrt()) as usize;
            self.fill(x.saturating_sub(reach), row, 2 * reach + 1, 1, colour);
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
        Row::Controls => "Controls",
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

/// The question on the way out of the menu, in place of its rows.
fn ask_to_restart(canvas: &mut Canvas, font: &FontVec, restart: bool, unsaved: bool) {
    let x = (LEFT + 60) as f32;
    if unsaved {
        let baseline = (FIRST_ROW + 5 * ROW_HEIGHT + 58) as f32;
        let why = "The settings could not be saved, so the game was not restarted.";
        canvas.write(font, 32.0, x, baseline, EDGE, why);
    }
    let lines = [
        (
            42.0,
            TEXT,
            "The language changes when the game starts again.",
        ),
        (36.0, FAINT, "Progress you have not saved will be lost."),
    ];
    canvas.write(font, 72.0, x, (TOP + 100) as f32, TEXT, "Restart now?");
    for (i, (size, colour, line)) in lines.into_iter().enumerate() {
        let baseline = (FIRST_ROW + 40 + i * ROW_HEIGHT) as f32;
        canvas.write(font, size, x, baseline, colour, line);
    }
    for (i, (answer, marked)) in [("Later", !restart), ("Restart", restart)]
        .into_iter()
        .enumerate()
    {
        let top = FIRST_ROW + (3 + i) * ROW_HEIGHT;
        if marked {
            canvas.fill(LEFT + 30, top, PANEL_WIDTH - 60, ROW_HEIGHT - 12, HIGHLIGHT);
        }
        canvas.write(font, 48.0, x, (top + 58) as f32, TEXT, answer);
    }
    let baseline = (TOP + PANEL_HEIGHT - 40) as f32;
    let keys = "Arrows: choose     X: confirm     Z, Esc or F1: later";
    canvas.write(font, 30.0, x, baseline, FAINT, keys);
}

/// The controls screen: each action with its key and its controller button, and the one waiting for a new one.
fn mapping(canvas: &mut Canvas, font: &FontVec, menu: &Menu, settings: Settings, selected: usize) {
    canvas.fill(
        MAPPING_LEFT - 4,
        TOP - 4,
        MAPPING_WIDTH + 8,
        PANEL_HEIGHT + 8,
        EDGE,
    );
    canvas.fill(MAPPING_LEFT, TOP, MAPPING_WIDTH, PANEL_HEIGHT, PANEL);
    controller(canvas, menu.controller, &lit(&settings.bindings, selected));
    let x = (MAPPING_LEFT + 60) as f32;
    let (key, pad) = (x + 330.0, x + 610.0);
    canvas.write(font, 60.0, x, (TOP + 80) as f32, TEXT, "Controls");
    canvas.write(font, 28.0, key, (TOP + 136) as f32, EDGE, "Keyboard");
    canvas.write(font, 28.0, pad, (TOP + 136) as f32, EDGE, "Controller");
    for row in 0..=BACK_ROW {
        let top = TOP + 156 + row * MAPPING_ROW;
        if row == selected {
            let (left, width) = (MAPPING_LEFT + 30, TABLE_WIDTH - 60);
            canvas.fill(left, top, width, MAPPING_ROW - 2, HIGHLIGHT);
        }
        let baseline = (top + 29) as f32;
        let Some((_, _, name)) = ACTIONS.get(row) else {
            let name = if row == RESTORE_ROW {
                "Restore defaults"
            } else {
                "Back"
            };
            canvas.write(font, 32.0, x, baseline, TEXT, name);
            continue;
        };
        canvas.write(font, 32.0, x, baseline, TEXT, name);
        if row == selected && menu.waiting() {
            let ask = "Press a key or a button...";
            canvas.write(font, 32.0, key, baseline, TEXT, ask);
        } else {
            let bindings = settings.bindings;
            canvas.write(font, 32.0, key, baseline, TEXT, bindings.key_name(row));
            canvas.write(
                font,
                32.0,
                pad,
                baseline,
                TEXT,
                &bindings.pad_names(row, menu.controller),
            );
        }
    }
    let baseline = (TOP + PANEL_HEIGHT - 24) as f32;
    if menu.is_unsaved() {
        canvas.write(font, 28.0, x, baseline - 40.0, EDGE, NOT_SAVED);
    }
    let keys = if menu.waiting() {
        match menu.controller {
            Controller::PlayStation => "Esc, or Options + Share: cancel",
            Controller::Xbox => "Esc, or Menu + View: cancel",
        }
    } else {
        "Up, down: choose     X or Cross: change     Esc or Circle: back"
    };
    canvas.write(font, 28.0, x, baseline, FAINT, keys);
}

/// The controller from its face and from its top edge, with the buttons in `lit` coloured under the lines.
fn controller(canvas: &mut Canvas, drawn: Controller, lit: &[gilrs::Button]) {
    for (view, top) in [(View::Face, FACE_TOP), (View::Top, TOP_VIEW_TOP)] {
        for spot in lit.iter().filter_map(|b| spot(drawn, *b)) {
            if spot.view == view {
                let (x, y) = (DRAWING_LEFT + spot.x, top + spot.y);
                canvas.ellipse(x, y, spot.half_width, spot.half_height, LIT);
            }
        }
        canvas.lay(&art(drawn, view), DRAWING_LEFT, top);
    }
}

/// What the window shows while the game loads: the logo, in the middle of white.
pub fn splash() -> render::Texture {
    let mut canvas = Canvas {
        rgba: vec![255; WIDTH * HEIGHT * 4],
    };
    let logo = logo();
    let (x, y) = ((WIDTH - logo.width) / 2, (HEIGHT - logo.height) / 2);
    canvas.lay(&logo, x, y);
    canvas.picture()
}

const GOOD: [u8; 4] = [104, 188, 128, 255];
const BAD: [u8; 4] = [226, 64, 56, 255];
const FIRST_RUN_TOP: usize = 430;
const FIRST_RUN_HEIGHT: usize = 618;

/// `text`, or its end behind an ellipsis when it is wider than `width` at `size`.
fn fit(font: &FontVec, size: f32, width: f32, text: &str) -> String {
    let scaled = font.as_scaled(PxScale::from(size));
    let wide = |t: &str| {
        t.chars()
            .map(|c| scaled.h_advance(scaled.glyph_id(c)))
            .sum::<f32>()
    };
    if wide(text) <= width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    (1..chars.len())
        .map(|cut| format!("…{}", chars[cut..].iter().collect::<String>()))
        .find(|t| wide(t) <= width)
        .unwrap_or_default()
}

/// How long the logo stays in the middle before it moves up, and how long it takes to get there.
const HOLD: std::time::Duration = std::time::Duration::from_millis(700);
const GLIDE: std::time::Duration = std::time::Duration::from_millis(900);
/// Where the logo rests on the first-run screen, from the top.
const LOGO_TOP: usize = 10;

/// How far up the logo is, `elapsed` after the first picture: 0 in the middle, 1 at rest at the top.
pub fn rise(elapsed: std::time::Duration) -> f32 {
    let t = elapsed.saturating_sub(HOLD).as_secs_f32() / GLIDE.as_secs_f32();
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// The first-run screen, in the style of the menu: the logo on its paper as at start-up, which moves up (`rise`
/// from 0 to 1) to make room for a gold-edged panel with what to do and what was found in the folder offered.
pub fn first_run(font: &FontVec, setup: &Setup, rise: f32) -> render::Texture {
    let mut canvas = Canvas {
        rgba: vec![255; WIDTH * HEIGHT * 4],
    };
    let logo = logo();
    let middle = (HEIGHT - logo.height) / 2;
    let top = middle as f32 + (LOGO_TOP as f32 - middle as f32) * rise;
    // The panel appears over the last quarter of the way.
    let shown = ((rise - 0.75) / 0.25).clamp(0.0, 1.0);
    if shown > 0.0 {
        panel(&mut canvas, font, setup);
        canvas.fade(
            LEFT - 4,
            FIRST_RUN_TOP - 4,
            PANEL_WIDTH + 8,
            FIRST_RUN_HEIGHT + 8,
            shown,
        );
    }
    canvas.lay(&logo, (WIDTH - logo.width) / 2, top.round() as usize);
    canvas.picture()
}

fn panel(canvas: &mut Canvas, font: &FontVec, setup: &Setup) {
    canvas.fill(
        LEFT - 4,
        FIRST_RUN_TOP - 4,
        PANEL_WIDTH + 8,
        FIRST_RUN_HEIGHT + 8,
        EDGE,
    );
    canvas.fill(LEFT, FIRST_RUN_TOP, PANEL_WIDTH, FIRST_RUN_HEIGHT, PANEL);
    let x = (LEFT + 60) as f32;
    let mut y = (FIRST_RUN_TOP + 90) as f32;
    canvas.write(font, 64.0, x, y, TEXT, "Choose your game");
    y += 62.0;
    canvas.write(
        font,
        34.0,
        x,
        y,
        FAINT,
        "Drop the folder of Muramasa Rebirth on this window,",
    );
    y += 46.0;
    canvas.write(
        font,
        34.0,
        x,
        y,
        FAINT,
        "or choose it with the button below.",
    );
    y += 70.0;
    let lines = setup.about_the_folder();
    // Six lines would run under the button: they are set a little tighter.
    let (size, step) = if lines.len() > 5 {
        (28.0, 34.0)
    } else {
        (32.0, 42.0)
    };
    for (tone, line) in lines {
        let colour = match tone {
            Tone::Plain => TEXT,
            Tone::Good => GOOD,
            Tone::Bad => BAD,
        };
        let line = fit(font, size, (PANEL_WIDTH - 120) as f32, &line);
        canvas.write(font, size, x, y, colour, &line);
        y += step;
    }
    let (action, keys) = if setup.to_decrypt().is_some() || setup.working() {
        (
            match setup.working_on() {
                Some(crate::setup::Work::Moving) => "Moving…",
                Some(crate::setup::Work::Translating) => "Installing…",
                Some(crate::setup::Work::Decrypting) => "Decrypting…",
                None => "Decrypt and start",
            },
            "Enter: decrypt and start     O: choose another folder     Esc: quit",
        )
    } else if setup.game().is_some() {
        (
            "Start",
            match (setup.to_move().is_some(), setup.to_translate().is_some()) {
                (true, true) => {
                    "Enter: start   M: move into the app   T: Spanish   O: other folder   Esc: quit"
                }
                (true, false) => {
                    "Enter: start     M: move into the app     O: other folder     Esc: quit"
                }
                (false, true) => {
                    "Enter: start     T: Spanish     O: choose another folder     Esc: quit"
                }
                (false, false) => "Enter: start     O: choose another folder     Esc: quit",
            },
        )
    } else {
        (
            "Choose the folder",
            "Enter: choose the folder     Esc: quit",
        )
    };
    let bar = FIRST_RUN_TOP + FIRST_RUN_HEIGHT - 170;
    canvas.fill(LEFT + 30, bar, PANEL_WIDTH - 60, ROW_HEIGHT - 12, HIGHLIGHT);
    canvas.write(font, 48.0, x, (bar + 58) as f32, TEXT, action);
    if let (None, Some(note)) = (setup.failure(), setup.note()) {
        let said = fit(font, 28.0, (PANEL_WIDTH - 120) as f32, note);
        canvas.write(font, 28.0, x, (bar + 108) as f32, GOOD, &said);
    }
    if let Some(why) = setup.failure() {
        let said = fit(font, 28.0, (PANEL_WIDTH - 120) as f32, why);
        canvas.write(font, 28.0, x, (bar + 108) as f32, BAD, &said);
    }
    canvas.write(
        font,
        30.0,
        x,
        (FIRST_RUN_TOP + FIRST_RUN_HEIGHT - 25) as f32,
        FAINT,
        keys,
    );
}

/// The menu as it stands, as a picture the size of the screen: see-through outside the panel.
pub fn draw(font: &FontVec, menu: &Menu, settings: Settings) -> render::Texture {
    let mut canvas = Canvas {
        rgba: SHADE.repeat(WIDTH * HEIGHT),
    };
    canvas.fill(LEFT - 4, TOP - 4, PANEL_WIDTH + 8, PANEL_HEIGHT + 8, EDGE);
    canvas.fill(LEFT, TOP, PANEL_WIDTH, PANEL_HEIGHT, PANEL);
    if let Some(restart) = menu.asking_to_restart() {
        ask_to_restart(&mut canvas, font, restart, menu.is_unsaved());
        return canvas.picture();
    }
    if let Some(selected) = menu.mapping() {
        mapping(&mut canvas, font, menu, settings, selected);
        return canvas.picture();
    }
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
            Row::Controls | Row::Resume | Row::Quit => continue,
        };
        canvas.write(font, 48.0, value as f32, baseline, TEXT, &shown);
    }
    if menu.is_unsaved() {
        let baseline = (TOP + PANEL_HEIGHT - 80) as f32;
        canvas.write(font, 30.0, x, baseline, EDGE, NOT_SAVED);
    }
    canvas.write(
        font,
        30.0,
        x,
        (TOP + PANEL_HEIGHT - 40) as f32,
        FAINT,
        "Arrows: choose and change     X: confirm     Z, Esc or F1: back",
    );
    canvas.picture()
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
    fn the_question_about_restarting_is_shown_with_the_answer_marked() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let mut settings = Settings::default();
        let mut menu = Menu::new(true, Language::English).opening(settings);
        while menu.selected() != Row::Language {
            menu.press(Press::Down, &mut settings);
        }
        menu.press(Press::Right, &mut settings);
        let rows = draw(&font, &menu, settings);
        menu.press(Press::Back, &mut settings);
        let later = draw(&font, &menu, settings);
        assert!(later.rgba != rows.rgba, "the question is shown");
        menu.press(Press::Right, &mut settings);
        let now = draw(&font, &menu, settings);
        assert!(now.rgba != later.rgba, "the other answer is marked");
        menu.not_saved();
        let failed = draw(&font, &menu, settings);
        assert!(failed.rgba != now.rgba, "it says why nothing happened");
        // `MURAMASA_RESTART_PNG=file.png` writes the picture, to look at it.
        if let Some(file) = std::env::var_os("MURAMASA_RESTART_PNG") {
            let png = render::encode_png(WIDTH as u32, HEIGHT as u32, &later.rgba);
            std::fs::write(file, png).expect("write the picture");
        }
    }

    #[test]
    fn the_controls_screen_shows_the_mapping_and_what_it_waits_for() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let mut settings = Settings::default();
        let mut menu = Menu::default();
        while menu.selected() != Row::Controls {
            menu.press(Press::Down, &mut settings);
        }
        let rows = draw(&font, &menu, settings);
        menu.press(Press::Confirm, &mut settings);
        let screen = draw(&font, &menu, settings);
        assert!(screen.rgba != rows.rgba, "the controls screen is shown");
        // `MURAMASA_CONTROLS_PNG=file.png` writes the picture, to look at it.
        if let Some(file) = std::env::var_os("MURAMASA_CONTROLS_PNG") {
            let png = render::encode_png(WIDTH as u32, HEIGHT as u32, &screen.rgba);
            std::fs::write(file, png).expect("write the picture");
        }
        menu.press(Press::Confirm, &mut settings);
        let waiting = draw(&font, &menu, settings);
        assert!(waiting.rgba != screen.rgba, "it says what it waits for");
        menu.capture_key(winit::keyboard::KeyCode::Space, &mut settings);
        let changed = draw(&font, &menu, settings);
        assert!(changed.rgba != screen.rgba, "the new key is shown");
    }

    #[test]
    fn the_first_run_screen_shows_what_was_found() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let mut setup = Setup::default();
        let empty = first_run(&font, &setup, 1.0);
        setup.offer(std::env::temp_dir().join("muramasa-first-run-nothing-here"));
        let refused = first_run(&font, &setup, 1.0);
        assert_eq!((refused.width, refused.height), (WIDTH, HEIGHT));
        assert_ne!(
            empty.rgba, refused.rgba,
            "the folder and its faults are written"
        );
        assert!(
            refused.rgba.chunks(4).any(|p| p[0] > 200 && p[1] < 80),
            "in red"
        );
        if let Some(file) = std::env::var_os("MURAMASA_FIRST_RUN_PNG") {
            std::fs::write(
                file,
                render::encode_png(WIDTH as u32, HEIGHT as u32, &refused.rgba),
            )
            .expect("write the picture");
        }
    }

    #[test]
    fn a_game_that_can_move_into_the_app_is_offered_the_move() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let folder =
            std::env::temp_dir().join(format!("muramasa-overlay-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        crate::install::make_game(&folder);
        let mut setup = Setup::default();
        setup.offer(folder.clone());
        let plain = first_run(&font, &setup, 1.0);
        setup.use_bundle(Some(
            folder.join("..").join("App.app/Contents/Resources/game"),
        ));
        setup.offer(folder.clone());
        let movable = first_run(&font, &setup, 1.0);
        assert!(movable.rgba != plain.rgba, "the move is shown");
        if let Some(file) = std::env::var_os("MURAMASA_FIRST_RUN_MOVE_PNG") {
            std::fs::write(
                file,
                render::encode_png(WIDTH as u32, HEIGHT as u32, &movable.rgba),
            )
            .expect("write the picture");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_translation_is_offered_until_it_is_installed() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let folder =
            std::env::temp_dir().join(format!("muramasa-overlay-spanish-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        crate::install::make_game(&folder);
        let mut setup = Setup::default();
        setup.use_bundle(Some(
            folder.join("..").join("App.app/Contents/Resources/game"),
        ));
        setup.offer(folder.clone());
        let offered = first_run(&font, &setup, 1.0);
        setup.use_spanish(true);
        let installed = first_run(&font, &setup, 1.0);
        assert!(
            offered.rgba != installed.rgba,
            "T is shown only while it can be used"
        );
        if let Some(file) = std::env::var_os("MURAMASA_FIRST_RUN_SPANISH_PNG") {
            std::fs::write(
                file,
                render::encode_png(WIDTH as u32, HEIGHT as u32, &offered.rgba),
            )
            .expect("write the picture");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_button_names_the_work_that_runs() {
        use crate::setup::Work;
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let folder =
            std::env::temp_dir().join(format!("muramasa-overlay-work-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        crate::install::make_game(&folder);
        let mut setup = Setup::default();
        setup.offer(folder.clone());
        let mut shown = Vec::new();
        for work in [Work::Decrypting, Work::Moving, Work::Translating] {
            setup.set_working(Some(work));
            shown.push(first_run(&font, &setup, 1.0).rgba);
        }
        assert!(
            shown[0] != shown[1] && shown[1] != shown[2] && shown[0] != shown[2],
            "each work has its own words"
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_logo_waits_in_the_middle_then_rises_and_rests() {
        use std::time::Duration;
        let ms = Duration::from_millis;
        assert_eq!(rise(ms(0)), 0.0);
        assert_eq!(rise(HOLD), 0.0, "it waits");
        let (early, late) = (rise(HOLD + ms(200)), rise(HOLD + ms(600)));
        assert!(0.0 < early && early < late && late < 1.0, "{early} {late}");
        assert_eq!(rise(HOLD + GLIDE), 1.0);
        assert_eq!(rise(Duration::from_secs(60)), 1.0, "and stays");
    }

    #[test]
    fn the_first_screen_starts_as_the_splash_and_ends_with_the_panel_below_the_logo() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let setup = Setup::default();
        assert_eq!(
            first_run(&font, &setup, 0.0).rgba,
            splash().rgba,
            "no jump when the screen takes over from the logo"
        );
        let at =
            |p: &render::Texture, x: usize, y: usize| p.rgba[(y * WIDTH + x) * 4..][..3].to_vec();
        let (half, done) = (first_run(&font, &setup, 0.5), first_run(&font, &setup, 1.0));
        assert_eq!(
            at(&half, LEFT + 20, FIRST_RUN_TOP + 20),
            [255; 3],
            "no panel yet"
        );
        assert_eq!(
            at(&done, LEFT + 20, FIRST_RUN_TOP + 20),
            PANEL[..3],
            "the panel at rest"
        );
        let dark = |p: &render::Texture, y: usize| (0..WIDTH).any(|x| at(p, x, y)[0] < 120);
        assert!(
            dark(&done, 100) && !dark(&done, 425),
            "the logo is at the top"
        );
        assert!(dark(&half, 200), "halfway the logo is still on its way");
    }

    #[test]
    fn a_long_line_is_cut_at_its_start_to_fit_the_panel() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let long = "/a/very/long/path/".repeat(12) + "game";
        let shown = fit(&font, 32.0, 880.0, &long);
        assert!(shown.starts_with('…') && shown.ends_with("game"), "{shown}");
        assert_eq!(fit(&font, 32.0, 880.0, "short"), "short");
    }

    #[test]
    fn the_splash_is_the_logo_in_the_middle_of_white() {
        let picture = splash();
        assert_eq!((picture.width, picture.height), (WIDTH, HEIGHT));
        let at = |x: usize, y: usize| picture.rgba[(y * WIDTH + x) * 4..][..4].to_vec();
        for (x, y) in [
            (0, 0),
            (WIDTH - 1, 0),
            (0, HEIGHT - 1),
            (WIDTH - 1, HEIGHT - 1),
        ] {
            assert_eq!(at(x, y), [255, 255, 255, 255], "{x},{y}");
        }
        // Ink and blue glow in the middle, and the picture is opaque everywhere.
        let inked = picture.rgba.chunks(4).filter(|p| p[0] < 128).count();
        assert!(inked > 20_000, "{inked} dark pixels");
        assert!(picture.rgba.chunks(4).all(|p| p[3] == 255));
        // `MURAMASA_SPLASH_PNG=file.png` writes the picture, to look at it.
        if let Some(file) = std::env::var_os("MURAMASA_SPLASH_PNG") {
            std::fs::write(
                file,
                render::encode_png(WIDTH as u32, HEIGHT as u32, &picture.rgba),
            )
            .expect("write the picture");
        }
    }

    #[test]
    fn the_connected_controller_is_drawn_with_the_selected_button_lit() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let mut settings = Settings::default();
        let mut menu = Menu::default();
        while menu.selected() != Row::Controls {
            menu.press(Press::Down, &mut settings);
        }
        menu.press(Press::Confirm, &mut settings);
        for drawn in [Controller::PlayStation, Controller::Xbox] {
            menu.controller = drawn;
            let picture = draw(&font, &menu, settings);
            // The first row is Cross, the lower of the four face buttons.
            let cross = spot(drawn, gilrs::Button::South).unwrap();
            let at = ((FACE_TOP + cross.y) * WIDTH + DRAWING_LEFT + cross.x) * 4;
            assert_eq!(&picture.rgba[at..at + 4], &LIT, "{drawn:?}");
            let circle = spot(drawn, gilrs::Button::East).unwrap();
            let at = ((FACE_TOP + circle.y) * WIDTH + DRAWING_LEFT + circle.x) * 4;
            assert_eq!(&picture.rgba[at..at + 4], &PANEL, "{drawn:?}");
            // `MURAMASA_CONTROLS_PNG=file.png` also writes one picture for each controller.
            if let Some(file) = std::env::var_os("MURAMASA_CONTROLS_PNG") {
                let file = format!("{}.{drawn:?}.png", file.to_string_lossy());
                let png = render::encode_png(WIDTH as u32, HEIGHT as u32, &picture.rgba);
                std::fs::write(file, png).expect("write the picture");
            }
        }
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
