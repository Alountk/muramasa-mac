//! What the window shows, in the game's own menu style: the logo on white, tabs joined to a dark panel with a gold edge,
//! and Play at the bottom right. Everything is measured in logical points; `unit` is how many pixels one of them is.
use crate::prefs::Setting;
use crate::state::{Launcher, News, Tab};
use ab_glyph::FontVec;
use paint::{fit, marquee_offset, width, Art, Canvas};

pub const WIDTH: f32 = 1180.0;
pub const HEIGHT: f32 = 760.0;

const PAPER: [u8; 4] = [255, 255, 255, 255];
const TAB: [u8; 4] = [0xEE, 0xE9, 0xDE, 255];
const PANEL: [u8; 4] = [0x12, 0x14, 0x1A, 255];
const FIELD: [u8; 4] = [0x1A, 0x1D, 0x25, 255];
const EDGE: [u8; 4] = [0xB2, 0x96, 0x62, 255];
const CRIMSON: [u8; 4] = [0x5C, 0x1E, 0x1E, 255];
const IDLE: [u8; 4] = [0x2A, 0x2D, 0x36, 255];
const IVORY: [u8; 4] = [0xEC, 0xE8, 0xDE, 255];
const GREY: [u8; 4] = [0xA0, 0x9C, 0x94, 255];
const DIM: [u8; 4] = [0x55, 0x55, 0x55, 255];
const GOOD: [u8; 4] = [0x68, 0xBC, 0x80, 255];
const BAD: [u8; 4] = [0xE2, 0x40, 0x38, 255];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

const PANEL_AT: Rect = Rect::new(20.0, 190.0, 1140.0, 550.0);
const FIELD_AT: Rect = Rect::new(68.0, 290.0, 560.0, 52.0);
const BROWSE_AT: Rect = Rect::new(640.0, 290.0, 120.0, 52.0);
const ADDONS_FIELD_AT: Rect = Rect::new(68.0, 442.0, 560.0, 52.0);
const ADDONS_AT: Rect = Rect::new(640.0, 442.0, 120.0, 52.0);
const CHECK_AT: Rect = Rect::new(68.0, 470.0, 200.0, 44.0);
const INSTALL_AT: Rect = Rect::new(284.0, 470.0, 260.0, 44.0);
const RELEASE_AT: Rect = Rect::new(560.0, 470.0, 200.0, 44.0);
const ADD_PACK_AT: Rect = Rect::new(68.0, 400.0, 240.0, 44.0);
const PLAY_AT: Rect = Rect::new(800.0, 620.0, 312.0, 70.0);
const DO_AT: Rect = Rect::new(68.0, 510.0, 240.0, 44.0);
const TRANSLATE_AT: Rect = Rect::new(324.0, 510.0, 240.0, 44.0);
/// The rows of hints under the buttons start here and are this far apart.
const HINTS_TOP: f32 = 584.0;
const HINT_STEP: f32 = 22.0;
/// How far the 16-point hint text rises above its baseline, which is what the rows are measured from.
const HINT_RISE: f32 = 16.0;
const LINK: [u8; 4] = [0x7A, 0xB0, 0xF0, 255];
const REPORT_AT: Rect = Rect::new(68.0, 690.0, 220.0, 36.0);

/// Where a tab is: they end at the panel's right edge, side by side, resting on it.
pub fn tab_at(index: usize) -> Rect {
    let (w, h) = (124.0, 50.0);
    let from_right = (Tab::ALL.len() - index) as f32;
    Rect::new(
        PANEL_AT.x + PANEL_AT.w - w * from_right - 4.0 * (from_right - 1.0),
        PANEL_AT.y - h,
        w,
        h,
    )
}

/// What a click can land on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(Tab),
    Browse,
    Dlc,
    /// The button of the Graphics page that adds a texture pack from a file.
    AddPack,
    /// The Update page's buttons: look for a newer version, install it, open its page.
    CheckNow,
    Install,
    ReleasePage,
    Play,
    Report,
    Decrypt,
    Move,
    Translate,
    /// The line that says where the Spanish patch is: it opens that page in the browser.
    Page,
    /// An arrow (or the value) of a row of the Display or Audio page: a step down or up.
    Adjust(Setting, bool),
    /// The key box of an action of the Controls page (an index of `ACTIONS`): it waits for the key to give it.
    Bind(usize),
    /// The controller box of an action: it waits for the controller button to give it.
    BindPad(usize),
    /// Puts the keys and buttons back to the defaults.
    Restore,
    /// Opens the folder of the saves in Finder.
    OpenSaves,
    /// Opens the texture studio; `choose` asks for the folder of the pictures first.
    Studio { choose: bool },
}

const CONTROLS_TOP: f32 = 330.0;
const CONTROLS_STEP: f32 = 34.0;
const CONTROLS_COLUMN: f32 = 350.0;
const SAVES_FIELD_AT: Rect = Rect::new(68.0, 290.0, 560.0, 52.0);
const STUDIO_AT: Rect = Rect::new(420.0, 480.0, 120.0, 44.0);
const STUDIO_OTHER_AT: Rect = Rect::new(556.0, 480.0, 220.0, 44.0);
const SAVES_OPEN_AT: Rect = Rect::new(640.0, 290.0, 120.0, 52.0);
const RESTORE_AT: Rect = Rect::new(540.0, 226.0, 212.0, 38.0);
/// The controller's drawings: where they are, and how wide, in points. The face is above, the top edge below.
const DRAW_X: f32 = 820.0;
const DRAW_Y: f32 = 268.0;
const DRAW_WIDTH: f32 = 300.0;
const LIT: [u8; 4] = [170, 48, 48, 255];

/// Where the key box of action `action` is: the actions go down two columns of eight.
fn key_at(action: usize) -> Rect {
    let (column, row) = ((action / 8) as f32, (action % 8) as f32);
    Rect::new(
        68.0 + CONTROLS_COLUMN * column + 84.0,
        CONTROLS_TOP + CONTROLS_STEP * row - 26.0,
        108.0,
        30.0,
    )
}

/// Where the controller's buttons of action `action` are, beside its key.
fn pad_at(action: usize) -> Rect {
    let key = key_at(action);
    Rect::new(key.x + key.w + 8.0, key.y, 140.0, key.h)
}

/// The rows of a page that sets something, top to bottom.
pub fn rows(tab: Tab) -> &'static [(Setting, &'static str)] {
    match tab {
        Tab::Display => &[
            (Setting::Fullscreen, "Full screen"),
            (Setting::Monitor, "Screen"),
            (Setting::Resolution, "Window size"),
            (Setting::SharpText, "Sharp text"),
            (Setting::Language, "Language"),
        ],
        Tab::Audio => &[
            (Setting::Volume, "Volume"),
            (Setting::AudioDevice, "Output"),
        ],
        Tab::Graphics => &[
            (Setting::TexturePack, "Textures"),
            (Setting::DumpTextures, "Save the game's pictures"),
        ],
        Tab::Update => &[(Setting::CheckUpdates, "Check at start")],
        Tab::Game | Tab::Controls | Tab::SaveFolder => &[],
    }
}

const ROW_TOP: f32 = 284.0;
const ROW_STEP: f32 = 70.0;

/// Where the arrow that lowers (`up` false) or raises a row's setting is, and the value between them.
fn arrow_at(row: usize, up: bool) -> Rect {
    let top = ROW_TOP + ROW_STEP * row as f32;
    Rect::new(if up { 728.0 } else { 420.0 }, top, 52.0, 48.0)
}

fn value_at(row: usize) -> Rect {
    Rect::new(476.0, ROW_TOP + ROW_STEP * row as f32, 248.0, 48.0)
}

/// Whether the translators are credited: Spanish is installed for a game that can be played.
fn credited(launcher: &Launcher) -> bool {
    !launcher.can_translate() && launcher.spanish() && launcher.can_play()
}

/// Where the line with the patch's page is, when there is one: it follows the hint of the first button, if any, and
/// the translators' names once Spanish is installed.
fn page_at(launcher: &Launcher) -> Option<Rect> {
    let credited = credited(launcher);
    if !launcher.can_translate() && !credited {
        return None;
    }
    let after_hint = launcher.can_decrypt() || launcher.missing_tool() || launcher.can_move();
    let row = (usize::from(after_hint) + usize::from(credited)) as f32;
    Some(Rect::new(
        68.0,
        HINTS_TOP + HINT_STEP * row - HINT_RISE,
        760.0,
        HINT_STEP,
    ))
}

/// What is at the point (`x`, `y`) of the window, in logical points.
pub fn hit(launcher: &Launcher, x: f32, y: f32) -> Option<Hit> {
    if let Some(tab) = Tab::ALL
        .iter()
        .enumerate()
        .find(|(i, _)| tab_at(*i).holds(x, y))
    {
        return Some(Hit::Tab(*tab.1));
    }
    if REPORT_AT.holds(x, y) {
        return Some(Hit::Report);
    }
    if PLAY_AT.holds(x, y) {
        return Some(Hit::Play);
    }
    for (i, (setting, _)) in rows(launcher.tab).iter().enumerate() {
        // The value of a switch or a list goes on to the next; that of a volume or a size does not.
        let toggle = !matches!(setting, Setting::Volume | Setting::Resolution);
        if arrow_at(i, false).holds(x, y) {
            return Some(Hit::Adjust(*setting, false));
        }
        if arrow_at(i, true).holds(x, y) || (toggle && value_at(i).holds(x, y)) {
            return Some(Hit::Adjust(*setting, true));
        }
    }
    match launcher.tab {
        Tab::Controls if RESTORE_AT.holds(x, y) => Some(Hit::Restore),
        Tab::Controls => (0..settings::bindings::ACTIONS.len()).find_map(|a| {
            if key_at(a).holds(x, y) {
                Some(Hit::Bind(a))
            } else if pad_at(a).holds(x, y) {
                Some(Hit::BindPad(a))
            } else {
                None
            }
        }),
        Tab::Graphics if STUDIO_AT.holds(x, y) => Some(Hit::Studio { choose: false }),
        Tab::Graphics if STUDIO_OTHER_AT.holds(x, y) => Some(Hit::Studio { choose: true }),
        Tab::SaveFolder if SAVES_OPEN_AT.holds(x, y) && launcher.savedata().is_some() => {
            Some(Hit::OpenSaves)
        }
        Tab::Graphics if ADD_PACK_AT.holds(x, y) => Some(Hit::AddPack),
        Tab::Update if CHECK_AT.holds(x, y) => Some(Hit::CheckNow),
        Tab::Update if INSTALL_AT.holds(x, y) && launcher.can_install() => Some(Hit::Install),
        Tab::Update if RELEASE_AT.holds(x, y) && launcher.newer().is_some() => {
            Some(Hit::ReleasePage)
        }
        Tab::SaveFolder | Tab::Display | Tab::Audio | Tab::Graphics | Tab::Update => None,
        Tab::Game if DO_AT.holds(x, y) && launcher.can_decrypt() => Some(Hit::Decrypt),
        Tab::Game if DO_AT.holds(x, y) && launcher.can_move() => Some(Hit::Move),
        Tab::Game if TRANSLATE_AT.holds(x, y) && launcher.can_translate() => Some(Hit::Translate),
        Tab::Game if page_at(launcher).is_some_and(|r| r.holds(x, y)) => Some(Hit::Page),
        Tab::Game if BROWSE_AT.holds(x, y) => Some(Hit::Browse),
        Tab::Game if ADDONS_AT.holds(x, y) => Some(Hit::Dlc),
        Tab::Game => None,
    }
}

struct Pen<'a> {
    clock: u64,
    scrolling: &'a std::cell::Cell<bool>,
    canvas: &'a mut Canvas,
    font: &'a FontVec,
    unit: f32,
}

impl Pen<'_> {
    fn px(&self, v: f32) -> usize {
        (v * self.unit).round().max(0.0) as usize
    }

    fn fill(&mut self, r: Rect, colour: [u8; 4]) {
        let (x, y, w, h) = (self.px(r.x), self.px(r.y), self.px(r.w), self.px(r.h));
        self.canvas.fill(x, y, w, h, colour);
    }

    /// A frame of `thickness` points inside `r`.
    fn frame(&mut self, r: Rect, thickness: f32, colour: [u8; 4]) {
        let t = thickness;
        self.fill(Rect::new(r.x, r.y, r.w, t), colour);
        self.fill(Rect::new(r.x, r.y + r.h - t, r.w, t), colour);
        self.fill(Rect::new(r.x, r.y, t, r.h), colour);
        self.fill(Rect::new(r.x + r.w - t, r.y, t, r.h), colour);
    }

    fn text(&mut self, x: f32, baseline: f32, size: f32, colour: [u8; 4], text: &str) {
        let size = size * self.unit;
        self.canvas.write(
            self.font,
            size,
            x * self.unit,
            baseline * self.unit,
            colour,
            text,
        );
    }

    /// `text` clipped to `room` points.
    fn line(&mut self, x: f32, baseline: f32, size: f32, room: f32, colour: [u8; 4], text: &str) {
        let shown = fit(self.font, size * self.unit, room * self.unit, text);
        self.text(x, baseline, size, colour, &shown);
    }

    /// `text` centred in `r` when it fits with `margin` points to spare on each side; otherwise it runs back and forth
    /// behind the box's edges like a marquee, so that all of it can be read.
    fn marquee(&mut self, r: Rect, margin: f32, size: f32, colour: [u8; 4], text: &str) {
        let (px_size, room) = (size * self.unit, (r.w - 2.0 * margin) * self.unit);
        let overflow = width(self.font, px_size, text) - room;
        if overflow <= 0.0 {
            self.centred(r, size, colour, text);
            return;
        }
        self.scrolling.set(true);
        let left = (r.x + margin) * self.unit;
        let moved = marquee_offset(overflow, self.clock);
        self.canvas.write_within(
            self.font,
            px_size,
            left - moved,
            (r.y + r.h / 2.0 + size * 0.32) * self.unit,
            colour,
            text,
            (left, left + room),
        );
    }

    fn centred(&mut self, r: Rect, size: f32, colour: [u8; 4], text: &str) {
        let wide = width(self.font, size * self.unit, text) / self.unit;
        self.text(
            r.x + (r.w - wide) / 2.0,
            r.y + r.h / 2.0 + size * 0.32,
            size,
            colour,
            text,
        );
    }
}

/// The whole window at `unit` pixels to a point.
pub fn draw(launcher: &Launcher, font: &FontVec, logo: &Art, unit: f32) -> Canvas {
    let size = |v: f32| (v * unit).round() as usize;
    let mut canvas = Canvas::new(size(WIDTH), size(HEIGHT), PAPER);
    let logo = logo.resized(size(380.0));
    canvas.lay(&logo, size(20.0), size(10.0));
    launcher.scrolling.set(false);
    let mut pen = Pen {
        clock: launcher.clock,
        scrolling: &launcher.scrolling,
        canvas: &mut canvas,
        font,
        unit,
    };

    for (i, tab) in Tab::ALL.iter().enumerate() {
        let at = tab_at(i);
        let on = *tab == launcher.tab;
        pen.fill(at, if on { EDGE } else { TAB });
        let inner = Rect::new(at.x + 3.0, at.y + 3.0, at.w - 6.0, at.h - 3.0);
        pen.fill(inner, if on { PANEL } else { TAB });
        // A newer version is marked on its tab.
        let label = match tab {
            Tab::Update if launcher.newer().is_some() => "Update *",
            _ => tab.label(),
        };
        pen.centred(at, 21.0, if on { IVORY } else { DIM }, label);
    }
    // The panel starts under the tabs; the selected tab is open into it.
    pen.fill(PANEL_AT, EDGE);
    pen.fill(
        Rect::new(
            PANEL_AT.x + 3.0,
            PANEL_AT.y + 3.0,
            PANEL_AT.w - 6.0,
            PANEL_AT.h - 6.0,
        ),
        PANEL,
    );
    if let Some(i) = Tab::ALL.iter().position(|t| *t == launcher.tab) {
        let at = tab_at(i);
        pen.fill(Rect::new(at.x + 3.0, PANEL_AT.y, at.w - 6.0, 3.0), PANEL);
    }

    match launcher.tab {
        Tab::Game => game_page(&mut pen, launcher),
        Tab::Controls => controls_page(&mut pen, launcher),
        Tab::SaveFolder => saves_page(&mut pen, launcher),
        Tab::Display => rows_page(&mut pen, launcher, "Display"),
        Tab::Audio => rows_page(&mut pen, launcher, "Audio"),
        Tab::Update => update_page(&mut pen, launcher),
        Tab::Graphics => {
            rows_page(&mut pen, launcher, "Graphics");
            button(&mut pen, ADD_PACK_AT, "Add texture pack");
            studio_row(&mut pen);
        }
    }
    messages(&mut pen, launcher);
    play_button(&mut pen, launcher);
    report_link(&mut pen);
    canvas
}

fn game_page(pen: &mut Pen, launcher: &Launcher) {
    pen.text(68.0, 262.0, 34.0, IVORY, "Choose your game");

    pen.fill(FIELD_AT, FIELD);
    pen.frame(FIELD_AT, 1.0, [0x3A, 0x3A, 0x3A, 255]);
    let (path, colour) = match &launcher.folder {
        Some(folder) => (folder.display().to_string(), IVORY),
        None => ("No folder chosen".to_string(), GREY),
    };
    pen.line(
        FIELD_AT.x + 16.0,
        FIELD_AT.y + 33.0,
        18.0,
        FIELD_AT.w - 32.0,
        colour,
        &path,
    );
    pen.frame(BROWSE_AT, 1.0, EDGE);
    pen.centred(BROWSE_AT, 18.0, IVORY, "Browse");

    match &launcher.check {
        Some(check) if check.ready => {
            pen.text(68.0, 378.0, 19.0, GOOD, "This is the game, ready to play.");
        }
        Some(check) => pen.line(68.0, 378.0, 19.0, 692.0, BAD, first_line(&check.says)),
        None => pen.text(
            68.0,
            378.0,
            19.0,
            GREY,
            "Choose the folder of Muramasa Rebirth, already decrypted.",
        ),
    }

    pen.text(68.0, 430.0, 16.0, GREY, "DLC content (optional)");
    pen.fill(ADDONS_FIELD_AT, FIELD);
    pen.frame(ADDONS_FIELD_AT, 1.0, [0x3A, 0x3A, 0x3A, 255]);
    let (path, colour) = match &launcher.addcont {
        Some(folder) => (folder.display().to_string(), IVORY),
        None => ("None found".to_string(), GREY),
    };
    pen.line(
        ADDONS_FIELD_AT.x + 16.0,
        ADDONS_FIELD_AT.y + 33.0,
        18.0,
        ADDONS_FIELD_AT.w - 32.0,
        colour,
        &path,
    );
    pen.frame(ADDONS_AT, 1.0, EDGE);
    pen.centred(ADDONS_AT, 18.0, IVORY, "DLC");

    // What can be done to this game, one button each; the hints say what they do.
    let mut hints = Vec::new();
    if launcher.can_decrypt() {
        button(pen, DO_AT, "Decrypt");
        hints.push((
            GREY,
            "Decrypt runs your tool; it takes a few minutes.".to_string(),
        ));
    } else if launcher.missing_tool() {
        hints.push((
            BAD,
            "Set MURAMASA_DECRYPT to a decrypting tool.".to_string(),
        ));
    } else if launcher.can_move() {
        button(pen, DO_AT, "Move into the app");
        hints.push((GREY, "Moving deletes the original folder.".to_string()));
    }
    if launcher.can_translate() {
        button(pen, TRANSLATE_AT, "Add Spanish");
        // A link: clicking the line opens the page.
        hints.push((
            LINK,
            format!(
                "Spanish patch (the 7z): {}  (click to open)",
                provision::translation::PAGE
            ),
        ));
    } else if credited(launcher) {
        hints.push((GOOD, provision::translation::CREDIT_SHORT.to_string()));
        hints.push((
            LINK,
            format!("{}  (click to open)", provision::translation::PAGE),
        ));
    }
    for (i, (colour, text)) in hints.iter().enumerate() {
        pen.line(
            68.0,
            HINTS_TOP + HINT_STEP * i as f32,
            16.0,
            692.0,
            *colour,
            text,
        );
    }
}

/// What went wrong, or what was done: under the page, on every page.
fn messages(pen: &mut Pen, launcher: &Launcher) {
    if let Some(notice) = &launcher.notice {
        pen.line(68.0, 650.0, 19.0, 692.0, BAD, notice);
    } else if let Some(status) = &launcher.status {
        pen.line(68.0, 650.0, 19.0, 692.0, GOOD, status);
    }
}

/// The game's name, whether it can be played, and Play: on every page.
fn play_button(pen: &mut Pen, launcher: &Launcher) {
    let ready = launcher.can_play();
    // The Controls page needs the room the captions are in.
    if launcher.tab != Tab::Controls {
        pen.text(800.0, 560.0, 28.0, IVORY, "Muramasa Rebirth");
        let sub = if launcher.playing {
            "Running"
        } else if ready {
            "Ready to play"
        } else {
            "Choose the game first"
        };
        pen.text(800.0, 592.0, 18.0, GREY, sub);
    }
    pen.fill(PLAY_AT, if ready { CRIMSON } else { IDLE });
    pen.frame(
        PLAY_AT,
        2.0,
        if ready { EDGE } else { [0x3A, 0x3A, 0x3A, 255] },
    );
    let label = if launcher.playing {
        "PLAYING\u{2026}"
    } else {
        "PLAY"
    };
    pen.centred(PLAY_AT, 30.0, if ready { IVORY } else { GREY }, label);
}

/// The keys of each button of the console, and the controller's buttons beside them, with the controller drawn as the
/// game's menu draws it: the buttons of the action in view are lit.
fn controls_page(pen: &mut Pen, launcher: &Launcher) {
    pen.text(68.0, 262.0, 34.0, IVORY, "Controls");
    pen.frame(RESTORE_AT, 1.0, EDGE);
    pen.centred(RESTORE_AT, 18.0, IVORY, "Restore defaults");
    let bindings = launcher.prefs.settings.bindings;
    // The names are those of the controller connected; with none, the PlayStation's.
    let controller = launcher.controller.unwrap_or_default();
    for column in 0..2 {
        let first = key_at(column * 8);
        pen.text(first.x, first.y - 8.0, 15.0, GREY, "Keyboard");
        pen.text(
            pad_at(column * 8).x,
            first.y - 8.0,
            15.0,
            GREY,
            "Controller",
        );
    }
    for (action, (_, _, name)) in settings::bindings::ACTIONS.iter().enumerate() {
        let (key, pad) = (key_at(action), pad_at(action));
        let waiting = launcher.rebinding.filter(|w| w.action == action);
        pen.text(key.x - 84.0, key.y + 22.0, 17.0, IVORY, name);
        for (at, on, shown) in [
            (
                key,
                waiting.is_some_and(|w| !w.pad),
                bindings.key_name(action).to_string(),
            ),
            (
                pad,
                waiting.is_some_and(|w| w.pad),
                bindings.pad_names(action, controller),
            ),
        ] {
            let seen = launcher.in_view() == Some(action);
            pen.fill(at, if on { CRIMSON } else { FIELD });
            let edge = if on || seen {
                EDGE
            } else {
                [0x3A, 0x3A, 0x3A, 255]
            };
            pen.frame(at, 1.0, edge);
            let text = if on { "Press it".to_string() } else { shown };
            pen.marquee(at, 4.0, 16.0, IVORY, &text);
        }
    }
    controller_drawing(pen, launcher);
    pen.text(
        68.0,
        CONTROLS_TOP + CONTROLS_STEP * 8.0 + 14.0,
        16.0,
        GREY,
        "Click a box, then press the key or the controller button it should have. Esc cancels.",
    );
}

/// The controller as the game's menu draws it: its face and its top edge, the buttons of the action in view lit under
/// the lines. The name of the controller drawn is above.
fn controller_drawing(pen: &mut Pen, launcher: &Launcher) {
    let drawn = launcher.controller.unwrap_or_default();
    let maker = match launcher.controller {
        Some(settings::Controller::PlayStation) => "PlayStation controller",
        Some(settings::Controller::Xbox) => "Xbox controller",
        None => "No controller connected: a PlayStation one is shown",
    };
    pen.line(DRAW_X, DRAW_Y - 8.0, 15.0, DRAW_WIDTH, GREY, maker);
    let lit = launcher.in_view().map_or_else(Vec::new, |action| {
        pads::drawing::lit(&launcher.prefs.settings.bindings, action)
    });
    let wide = pen.px(DRAW_WIDTH);
    let (left, mut top) = (pen.px(DRAW_X), pen.px(DRAW_Y));
    for view in [pads::drawing::View::Face, pads::drawing::View::Top] {
        let art = pads::drawing::art(drawn, view);
        // The positions are measured on the drawings as they are: they scale with them.
        let scale = wide as f32 / art.width as f32;
        let art = art.resized(wide);
        for spot in lit
            .iter()
            .filter_map(|b| pads::drawing::spot(drawn, *b))
            .filter(|s| s.view == view)
        {
            let at = |v: usize| (v as f32 * scale).round() as usize;
            pen.canvas.ellipse(
                left + at(spot.x),
                top + at(spot.y),
                at(spot.half_width),
                at(spot.half_height),
                LIT,
            );
        }
        pen.canvas.lay(&art, left, top);
        top += art.height + pen.px(6.0);
    }
}

/// Where the game's saves are, and a way to open the folder.
fn saves_page(pen: &mut Pen, launcher: &Launcher) {
    pen.text(68.0, 262.0, 34.0, IVORY, "Save Folder");
    pen.fill(SAVES_FIELD_AT, FIELD);
    pen.frame(SAVES_FIELD_AT, 1.0, [0x3A, 0x3A, 0x3A, 255]);
    let (path, colour) = match launcher.savedata() {
        Some(folder) => (folder.display().to_string(), IVORY),
        None => ("Unknown".to_string(), GREY),
    };
    pen.line(
        SAVES_FIELD_AT.x + 16.0,
        SAVES_FIELD_AT.y + 33.0,
        18.0,
        SAVES_FIELD_AT.w - 32.0,
        colour,
        &path,
    );
    if launcher.savedata().is_some() {
        button(pen, SAVES_OPEN_AT, "Open");
    }
    pen.text(68.0, 378.0, 19.0, GREY, &launcher.saves_say());
    pen.text(
        68.0,
        420.0,
        16.0,
        GREY,
        "The game's saves and trophies stay here, outside the app: deleting the app does not delete them.",
    );
    pen.text(
        68.0,
        446.0,
        16.0,
        GREY,
        "To back them up, copy this folder. MURAMASA_SAVEDATA keeps them somewhere else.",
    );
}

/// The Update page: the version running, what is known of a newer one, and what can be done about it.
fn update_page(pen: &mut Pen, launcher: &Launcher) {
    rows_page(pen, launcher, "Update");
    pen.text(
        68.0,
        392.0,
        20.0,
        IVORY,
        &format!("Installed: {}", launcher.version),
    );
    if launcher.managed {
        pen.line(
            68.0,
            428.0,
            19.0,
            692.0,
            GREY,
            "RecompLauncher keeps this up to date.",
        );
        return;
    }
    let (colour, says) = match &launcher.news {
        News::Unknown => (GREY, "Not checked yet.".to_string()),
        News::Checking => (GREY, "Looking for a newer version…".to_string()),
        News::Latest => (GOOD, "You have the newest version.".to_string()),
        News::Newer(release) => (GOOD, format!("Version {} is available.", release.version)),
        News::Failed(why) => (BAD, why.clone()),
    };
    pen.line(68.0, 428.0, 19.0, 692.0, colour, first_line(&says));
    button(pen, CHECK_AT, "Check now");
    if launcher.can_install() {
        button(pen, INSTALL_AT, "Download and install");
    }
    if launcher.newer().is_some() {
        button(pen, RELEASE_AT, "Release page");
        if launcher.app_path().is_none() {
            pen.line(
                68.0,
                550.0,
                16.0,
                692.0,
                GREY,
                "This copy does not run from a Mac application, so it cannot replace itself: use the release page.",
            );
        }
    }
    pen.line(
        68.0,
        690.0 - 70.0,
        16.0,
        692.0,
        GREY,
        "Only the application is updated: the game, saves, settings and texture packs are not touched.",
    );
}

/// A page of rows: each a name, then the value between two arrows.
fn rows_page(pen: &mut Pen, launcher: &Launcher, title: &str) {
    pen.text(68.0, 262.0, 34.0, IVORY, title);
    let settings = &launcher.prefs.settings;
    for (i, (setting, name)) in rows(launcher.tab).iter().enumerate() {
        let top = ROW_TOP + ROW_STEP * i as f32;
        pen.text(68.0, top + 32.0, 22.0, IVORY, name);
        for up in [false, true] {
            let at = arrow_at(i, up);
            pen.frame(at, 1.0, EDGE);
            pen.centred(at, 24.0, IVORY, if up { ">" } else { "<" });
        }
        pen.fill(value_at(i), FIELD);
        pen.frame(value_at(i), 1.0, [0x3A, 0x3A, 0x3A, 255]);
        let text = value_text(
            *setting,
            settings,
            &launcher.monitors,
            &launcher.outputs,
            &launcher.packs,
        );
        pen.marquee(value_at(i), 8.0, 20.0, IVORY, &text);
        if let Some(hint) = hint(*setting, launcher) {
            pen.line(420.0, top + 62.0, 15.0, 700.0, GREY, &hint);
        }
    }
}

/// The buttons of the Graphics page that open the texture studio.
fn studio_row(pen: &mut Pen) {
    pen.text(68.0, STUDIO_AT.y + 29.0, 22.0, IVORY, "Texture studio");
    button(pen, STUDIO_AT, "Open");
    button(pen, STUDIO_OTHER_AT, "Other folder...");
    pen.line(
        420.0,
        STUDIO_AT.y + 66.0,
        15.0,
        700.0,
        GREY,
        "Your own pictures for the game, one at a time.",
    );
}

/// What a setting's value says.
fn value_text(
    setting: Setting,
    s: &settings::Settings,
    monitors: &[String],
    outputs: &[String],
    packs: &[String],
) -> String {
    // A name chosen once that is not there now (an unplugged screen) is still said.
    let named = |chosen: &Option<String>, there: &[String], none: &str| match chosen {
        None => none.to_string(),
        Some(name) if there.contains(name) => name.clone(),
        Some(name) => format!("{name} (not connected)"),
    };
    let on = |b: bool| if b { "On" } else { "Off" }.to_string();
    match setting {
        Setting::Volume => format!("{} / {}", s.volume, settings::FULL_VOLUME),
        Setting::Fullscreen => on(s.fullscreen),
        Setting::SharpText => on(s.sharp_text),
        Setting::DumpTextures => on(s.dump_textures),
        Setting::CheckUpdates => on(s.check_updates),
        Setting::Resolution if s.resolution == settings::MATCH_WINDOW => {
            "Follows the window".to_string()
        }
        Setting::Resolution => format!(
            "{}x  ({} x {})",
            s.resolution,
            960 * s.resolution,
            544 * s.resolution
        ),
        Setting::Monitor => named(&s.monitor, monitors, "Automatic"),
        Setting::AudioDevice => named(&s.audio_device, outputs, "System default"),
        Setting::TexturePack => match &s.texture_pack {
            Some(name) if !packs.contains(name) => format!("{name} (missing)"),
            chosen => named(chosen, packs, "Original"),
        },
        Setting::Language => match s.language {
            settings::Language::English => "English".to_string(),
            settings::Language::Spanish => "Spanish".to_string(),
        },
    }
}

/// The line under a row, when it has something to say.
fn hint(setting: Setting, launcher: &Launcher) -> Option<String> {
    match setting {
        Setting::Resolution => {
            Some("How many times the game's 960 x 544 the picture is drawn at.".to_string())
        }
        Setting::CheckUpdates => {
            Some("Asks GitHub for the newest version when the launcher opens; nothing else is sent.".to_string())
        }
        Setting::DumpTextures => Some(
            "While you play, to make a texture pack from; turn it off when you have enough.".to_string(),
        ),
        Setting::Monitor => Some("Where the game opens, and where full screen goes.".to_string()),
        Setting::AudioDevice => {
            Some("Where the game's sound plays; it takes effect when the game starts.".to_string())
        }
        Setting::TexturePack if launcher.packs.is_empty() => Some(
            "No texture packs yet: add one with the button below.".to_string(),
        ),
        Setting::TexturePack => Some(
            "Your own larger pictures of the game; the one chosen is unpacked now and applies when the game starts."
                .to_string(),
        ),
        Setting::Language if !launcher.spanish() => {
            Some("Spanish needs the translation: add it on the Game page.".to_string())
        }
        Setting::Language => Some("Takes effect when the game starts.".to_string()),
        _ => None,
    }
}

fn button(pen: &mut Pen, at: Rect, label: &str) {
    pen.frame(at, 1.0, EDGE);
    pen.centred(at, 18.0, IVORY, label);
}

/// The way to tell what went wrong, on every page.
fn report_link(pen: &mut Pen) {
    pen.text(
        REPORT_AT.x,
        REPORT_AT.y + 24.0,
        18.0,
        GREY,
        "Report a problem",
    );
}

/// The text up to its first line break.
fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn font() -> Option<FontVec> {
        let bytes =
            std::fs::read("/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf").ok()?;
        FontVec::try_from_vec(bytes).ok()
    }

    fn logo() -> Art {
        Art::from_png(include_bytes!("../assets/logo.png")).unwrap()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("muramasa-view-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn colour_at(canvas: &Canvas, unit: f32, x: f32, y: f32) -> [u8; 4] {
        let at = ((y * unit) as usize * canvas.width + (x * unit) as usize) * 4;
        canvas.rgba[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn play_is_crimson_when_the_game_is_ready_and_dull_when_it_is_not() {
        let Some(font) = font() else { return };
        let (data, game) = (scratch("d"), scratch("g"));
        gamedir::make_game(&game);
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        let corner = |l: &Launcher| {
            colour_at(
                &draw(l, &font, &logo(), 1.0),
                1.0,
                PLAY_AT.x + 8.0,
                PLAY_AT.y + 8.0,
            )
        };
        assert_eq!(corner(&launcher), IDLE);
        launcher.choose(game.clone());
        assert_eq!(corner(&launcher), CRIMSON);
        launcher.playing = true;
        assert_eq!(corner(&launcher), IDLE, "while it runs Play is dull again");
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn the_window_is_as_large_as_its_unit_makes_it() {
        let Some(font) = font() else { return };
        let launcher = Launcher::open(scratch("u").join("settings.txt"), None);
        let canvas = draw(&launcher, &font, &logo(), 2.0);
        assert_eq!((canvas.width, canvas.height), (2360, 1520));
        assert_eq!(colour_at(&canvas, 2.0, 2.0, 2.0), PAPER);
        assert_eq!(colour_at(&canvas, 2.0, 40.0, 400.0), PANEL, "the panel");
        assert_eq!(colour_at(&canvas, 2.0, 21.0, 400.0), EDGE, "its gold edge");
    }

    #[test]
    fn the_selected_tab_is_open_into_the_panel() {
        let Some(font) = font() else { return };
        let launcher = Launcher::open(scratch("t").join("settings.txt"), None);
        let canvas = draw(&launcher, &font, &logo(), 1.0);
        let tab = tab_at(0);
        assert_eq!(
            colour_at(&canvas, 1.0, tab.x + 20.0, PANEL_AT.y + 1.0),
            PANEL,
            "no gold line under the tab"
        );
        assert_eq!(
            colour_at(&canvas, 1.0, tab.x - 20.0, PANEL_AT.y + 1.0),
            EDGE,
            "but one beside it"
        );
    }

    #[test]
    fn clicks_land_on_what_is_drawn_there() {
        let launcher = Launcher::open(scratch("h").join("settings.txt"), None);
        let at = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (x, y) = at(BROWSE_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::Browse));
        let (x, y) = at(ADDONS_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::Dlc));
        let (x, y) = at(PLAY_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::Play));
        let (x, y) = at(REPORT_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::Report));
        // The buttons that start work are there only when the work can start.
        let (x, y) = at(DO_AT);
        assert_eq!(hit(&launcher, x, y), None);
        let (x, y) = at(TRANSLATE_AT);
        assert_eq!(hit(&launcher, x, y), None);
        let (x, y) = at(tab_at(0));
        assert_eq!(hit(&launcher, x, y), Some(Hit::Tab(Tab::Game)));
        assert_eq!(hit(&launcher, 5.0, 5.0), None);
    }

    #[test]
    fn the_buttons_of_the_work_that_can_start_are_hit() {
        let (data, game) = (scratch("bh"), scratch("bhg"));
        gamedir::make_game(&game);
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.use_bundle_folder(Some(data.join("app").join("game")));
        launcher.choose(game);
        let at = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (x, y) = at(DO_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::Move));
        let (x, y) = at(TRANSLATE_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::Translate));
        // The patch's page is a link: on the second row, under the move's hint.
        let page = page_at(&launcher).expect("the line is there to translate");
        // The second row's baseline is HINTS_TOP + HINT_STEP; the text stands on it, so its middle is a little above.
        let baseline = HINTS_TOP + HINT_STEP;
        for y in [baseline - 12.0, baseline - 6.0, baseline + 2.0] {
            assert_eq!(hit(&launcher, 90.0, y), Some(Hit::Page), "y = {y}");
        }
        assert_ne!(
            hit(&launcher, 90.0, baseline - 20.0),
            Some(Hit::Page),
            "the move's hint above"
        );
        assert_ne!(
            hit(&launcher, 90.0, baseline + 12.0),
            Some(Hit::Page),
            "nothing below"
        );
        assert!(page.y > HINTS_TOP - 1.0, "under the first hint's baseline");
        // While it runs, none of them is there to press.
        launcher.working = Some(crate::state::Work::Moving);
        let (x, y) = at(DO_AT);
        assert_eq!(hit(&launcher, x, y), None);
    }

    #[test]
    fn the_translators_page_stays_under_their_names_once_spanish_is_installed() {
        let (data, game) = (scratch("cr"), scratch("crg"));
        gamedir::make_game(&game);
        let settings = data.join("settings.txt");
        let folder = provision::translation::folder(&settings);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("NinPriPatch.cpk"), b"x").unwrap();
        let mut launcher = Launcher::open(settings, None);
        launcher.choose(game);
        // The names are on the first row and the page is a link on the second.
        let baseline = HINTS_TOP + HINT_STEP;
        assert_eq!(hit(&launcher, 90.0, baseline - 6.0), Some(Hit::Page));
        assert_ne!(hit(&launcher, 90.0, HINTS_TOP - 6.0), Some(Hit::Page));
    }

    #[test]
    fn a_picture_of_it_for_the_eyes_when_asked() {
        let (Some(font), Ok(file)) = (font(), std::env::var("MURAMASA_LAUNCHER_PNG")) else {
            return;
        };
        let (data, game) = (scratch("p"), scratch("pg"));
        gamedir::make_game(&game);
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.use_bundle_folder(Some(data.join("app").join("game")));
        launcher.choose(game);
        // `MURAMASA_LAUNCHER_TAB` names the page to draw, by its label.
        if let Ok(name) = std::env::var("MURAMASA_LAUNCHER_TAB") {
            if let Some(tab) = Tab::ALL
                .iter()
                .find(|t| t.label().eq_ignore_ascii_case(&name))
            {
                launcher.tab = *tab;
            }
        }
        // `MURAMASA_LAUNCHER_PAD` is `xbox` or `playstation`: a controller connected, for the Controls page.
        launcher.controller = match std::env::var("MURAMASA_LAUNCHER_PAD").as_deref() {
            Ok("xbox") => Some(settings::Controller::Xbox),
            Ok("playstation") => Some(settings::Controller::PlayStation),
            _ => None,
        };
        // `MURAMASA_LAUNCHER_FOCUS` is the number of the action whose buttons are lit on the Controls page.
        launcher.focus = std::env::var("MURAMASA_LAUNCHER_FOCUS")
            .ok()
            .and_then(|n| n.parse().ok());
        // `MURAMASA_LAUNCHER_NEWER` is a version: that release is shown as the newer one, for the Update page.
        if let Ok(version) = std::env::var("MURAMASA_LAUNCHER_NEWER") {
            launcher.news = News::Newer(provision::update::Release {
                version,
                url: String::new(),
                size: 1,
                sha256: String::new(),
                page: provision::update::PAGE.to_string(),
            });
        }
        let canvas = draw(&launcher, &font, &logo(), 1.0);
        let mut out = png::Encoder::new(
            std::fs::File::create(file).unwrap(),
            canvas.width as u32,
            canvas.height as u32,
        );
        out.set_color(png::ColorType::Rgba);
        out.set_depth(png::BitDepth::Eight);
        out.write_header()
            .unwrap()
            .write_image_data(&canvas.rgba)
            .unwrap();
    }

    #[test]
    fn the_arrows_and_the_values_of_the_rows_are_hit_and_play_is_on_every_page() {
        let mut launcher = Launcher::open(scratch("rows").join("settings.txt"), None);
        let centre = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        for tab in Tab::ALL {
            launcher.tab = tab;
            let (x, y) = centre(PLAY_AT);
            assert_eq!(hit(&launcher, x, y), Some(Hit::Play), "{tab:?}");
        }
        launcher.tab = Tab::Display;
        let (x, y) = centre(arrow_at(2, false));
        assert_eq!(
            hit(&launcher, x, y),
            Some(Hit::Adjust(Setting::Resolution, false))
        );
        let (x, y) = centre(arrow_at(2, true));
        assert_eq!(
            hit(&launcher, x, y),
            Some(Hit::Adjust(Setting::Resolution, true))
        );
        // A switch flips from its value too; a stepped value does not step from it.
        let (x, y) = centre(value_at(0));
        assert_eq!(
            hit(&launcher, x, y),
            Some(Hit::Adjust(Setting::Fullscreen, true))
        );
        let (x, y) = centre(value_at(2));
        assert_eq!(hit(&launcher, x, y), None);
        // A list (the screens) steps on to the next from its value too.
        let (x, y) = centre(value_at(1));
        assert_eq!(
            hit(&launcher, x, y),
            Some(Hit::Adjust(Setting::Monitor, true))
        );
        // The rows of the Display page are not on the Audio page, which has its own.
        launcher.tab = Tab::Audio;
        let (x, y) = centre(arrow_at(0, true));
        assert_eq!(
            hit(&launcher, x, y),
            Some(Hit::Adjust(Setting::Volume, true))
        );
        let (x, y) = centre(arrow_at(1, true));
        assert_eq!(
            hit(&launcher, x, y),
            Some(Hit::Adjust(Setting::AudioDevice, true))
        );
        let (x, y) = centre(arrow_at(2, true));
        assert_eq!(hit(&launcher, x, y), None);
        // The Game page's buttons are not there on another page, even where a row now is.
        launcher.tab = Tab::Display;
        let (x, y) = centre(BROWSE_AT);
        assert_ne!(hit(&launcher, x, y), Some(Hit::Browse));
    }

    #[test]
    fn the_play_button_is_drawn_on_every_page_and_the_values_say_what_is_set() {
        let Some(font) = font() else { return };
        let data = scratch("pages");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        for tab in Tab::ALL {
            launcher.tab = tab;
            let canvas = draw(&launcher, &font, &logo(), 1.0);
            assert_eq!(
                colour_at(&canvas, 1.0, PLAY_AT.x + 8.0, PLAY_AT.y + 8.0),
                IDLE,
                "{tab:?}"
            );
        }
        assert_eq!(
            value_text(Setting::Volume, &launcher.prefs.settings, &[], &[], &[]),
            format!("{} / {}", settings::FULL_VOLUME, settings::FULL_VOLUME)
        );
        launcher.adjust(Setting::Resolution, true);
        launcher.adjust(Setting::Resolution, true);
        assert_eq!(
            value_text(Setting::Resolution, &launcher.prefs.settings, &[], &[], &[]),
            "2x  (1920 x 1088)"
        );
        assert_eq!(
            value_text(Setting::Fullscreen, &launcher.prefs.settings, &[], &[], &[]),
            "Off"
        );
        launcher.adjust(Setting::Fullscreen, true);
        assert_eq!(
            value_text(Setting::Fullscreen, &launcher.prefs.settings, &[], &[], &[]),
            "On"
        );
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn each_key_box_of_the_controls_page_is_its_action_and_restore_is_a_button() {
        let mut launcher = Launcher::open(scratch("controls").join("settings.txt"), None);
        launcher.tab = Tab::Controls;
        let centre = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        for action in 0..settings::bindings::ACTIONS.len() {
            let (x, y) = centre(key_at(action));
            assert_eq!(hit(&launcher, x, y), Some(Hit::Bind(action)), "{action}");
        }
        for action in 0..settings::bindings::ACTIONS.len() {
            let (x, y) = centre(pad_at(action));
            assert_eq!(hit(&launcher, x, y), Some(Hit::BindPad(action)), "{action}");
        }
        let (x, y) = centre(RESTORE_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::Restore));
        // Neither the boxes nor the button reach Play, and the boxes are on the page.
        for action in 0..settings::bindings::ACTIONS.len() {
            let b = key_at(action);
            assert!(
                b.y + b.h < PLAY_AT.y || b.x + b.w < PLAY_AT.x,
                "{action} is over Play"
            );
            assert!(b.x + b.w < PANEL_AT.x + PANEL_AT.w && b.y > PANEL_AT.y);
        }
        // On another page they are not there.
        launcher.tab = Tab::Audio;
        let (x, y) = centre(key_at(0));
        assert_ne!(hit(&launcher, x, y), Some(Hit::Bind(0)));
    }

    #[test]
    fn open_is_a_button_of_the_save_folder_page_only_when_the_folder_is_known() {
        let mut launcher = Launcher::open(scratch("saves-hit").join("settings.txt"), None);
        launcher.tab = Tab::SaveFolder;
        let centre = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (x, y) = centre(SAVES_OPEN_AT);
        assert_eq!(hit(&launcher, x, y), None, "no folder to open");
        launcher.use_savedata(Some(PathBuf::from("/somewhere/savedata")));
        assert_eq!(hit(&launcher, x, y), Some(Hit::OpenSaves));
        launcher.tab = Tab::Display;
        assert_ne!(hit(&launcher, x, y), Some(Hit::OpenSaves));
    }

    #[test]
    fn the_screen_and_the_output_are_named_and_a_missing_one_says_so() {
        let mut s = settings::Settings::default();
        let there = vec!["Built-in".to_string()];
        assert_eq!(
            value_text(Setting::Monitor, &s, &there, &[], &[]),
            "Automatic"
        );
        assert_eq!(
            value_text(Setting::AudioDevice, &s, &[], &there, &[]),
            "System default"
        );
        s.monitor = Some("Built-in".to_string());
        s.audio_device = Some("USB DAC".to_string());
        assert_eq!(
            value_text(Setting::Monitor, &s, &there, &[], &[]),
            "Built-in"
        );
        assert_eq!(
            value_text(Setting::AudioDevice, &s, &[], &there, &[]),
            "USB DAC (not connected)"
        );
    }

    #[test]
    fn a_name_too_long_for_its_box_moves_and_a_short_one_stays() {
        let Some(font) = font() else {
            eprintln!("skipped: no system font");
            return;
        };
        let data = scratch("marquee");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.tab = Tab::Display;
        launcher.monitors = vec!["LG".to_string()];
        let picture = |l: &Launcher| draw(l, &font, &logo(), 1.0).rgba;
        let still = picture(&launcher);
        assert!(!launcher.scrolling.get(), "short names do not scroll");
        launcher.monitors =
            vec!["A display with a very long name indeed (1920x1080, right of main)".to_string()];
        launcher.prefs.settings.monitor = launcher.monitors.first().cloned();
        launcher.clock = 0;
        let at_start = picture(&launcher);
        assert!(launcher.scrolling.get(), "a long name scrolls");
        launcher.clock = 1200 + 1500;
        let later = picture(&launcher);
        assert_ne!(at_start, later, "the name has moved");
        assert_ne!(still, at_start);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_graphics_page_has_a_row_for_the_pack_that_says_what_is_chosen() {
        let mut launcher = Launcher::open(
            std::env::temp_dir().join("muramasa-view-graphics.txt"),
            None,
        );
        launcher.tab = Tab::Graphics;
        let centre = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (x, y) = centre(arrow_at(0, true));
        assert_eq!(
            hit(&launcher, x, y),
            Some(Hit::Adjust(Setting::TexturePack, true))
        );
        let (x, y) = centre(value_at(0));
        assert_eq!(
            hit(&launcher, x, y),
            Some(Hit::Adjust(Setting::TexturePack, true)),
            "a list steps from its value"
        );
        let mut s = launcher.prefs.settings.clone();
        assert_eq!(
            value_text(Setting::TexturePack, &s, &[], &[], &launcher.packs),
            "Original"
        );
        launcher.packs = vec!["ia-anime".to_string()];
        s.texture_pack = Some("ia-anime".to_string());
        assert_eq!(
            value_text(Setting::TexturePack, &s, &[], &[], &launcher.packs),
            "ia-anime"
        );
        s.texture_pack = Some("gone".to_string());
        assert_eq!(
            value_text(Setting::TexturePack, &s, &[], &[], &launcher.packs),
            "gone (missing)"
        );
        assert!(hint(Setting::TexturePack, &launcher)
            .unwrap()
            .contains("unpacked"));
        launcher.packs.clear();
        assert!(hint(Setting::TexturePack, &launcher)
            .unwrap()
            .contains("No texture packs yet"));
    }

    #[test]
    fn the_graphics_page_has_a_button_to_add_a_texture_pack() {
        let mut launcher =
            Launcher::open(std::env::temp_dir().join("muramasa-addpack/s.txt"), None);
        launcher.tab = Tab::Graphics;
        let (x, y) = (ADD_PACK_AT.x + 10.0, ADD_PACK_AT.y + 10.0);
        assert_eq!(hit(&launcher, x, y), Some(Hit::AddPack));
        launcher.tab = Tab::Game;
        assert_ne!(hit(&launcher, x, y), Some(Hit::AddPack));
    }

    #[test]
    fn the_update_page_has_its_buttons_only_when_they_can_be_used() {
        let mut launcher =
            Launcher::open(std::env::temp_dir().join("muramasa-updpage/s.txt"), None);
        launcher.tab = Tab::Update;
        let at = |r: Rect| (r.x + 10.0, r.y + 10.0);
        let (x, y) = at(CHECK_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::CheckNow));
        // Nothing newer: no install and no release page.
        let (ix, iy) = at(INSTALL_AT);
        let (rx, ry) = at(RELEASE_AT);
        assert_eq!(hit(&launcher, ix, iy), None);
        assert_eq!(hit(&launcher, rx, ry), None);
        launcher.checked(Ok(release("9.9.9")));
        assert_eq!(hit(&launcher, rx, ry), Some(Hit::ReleasePage));
        // Not run from an application: it cannot replace itself, so there is no install button.
        assert_eq!(hit(&launcher, ix, iy), None);
        launcher.set_app_for_test(Some(std::env::temp_dir().join("X.app")));
        assert_eq!(hit(&launcher, ix, iy), Some(Hit::Install));
        // The row that switches the check at start is the page's own.
        assert_eq!(
            rows(Tab::Update),
            [(Setting::CheckUpdates, "Check at start")]
        );
        let (ax, ay) = (arrow_at(0, true).x + 5.0, arrow_at(0, true).y + 5.0);
        assert_eq!(
            hit(&launcher, ax, ay),
            Some(Hit::Adjust(Setting::CheckUpdates, true))
        );
    }

    fn release(version: &str) -> provision::update::Release {
        provision::update::Release {
            version: version.to_string(),
            url: "https://github.com/x".to_string(),
            size: 1,
            sha256: "0".repeat(64),
            page: provision::update::PAGE.to_string(),
        }
    }

    #[test]
    fn a_newer_version_is_marked_on_its_tab_and_every_tab_fits_the_window() {
        let tabs = Tab::ALL.len();
        let first = tab_at(0);
        let last = tab_at(tabs - 1);
        assert!(first.x > 150.0, "the tabs stay clear of the window's edge");
        assert!(last.x + last.w <= PANEL_AT.x + PANEL_AT.w);
        for i in 1..tabs {
            assert!(
                tab_at(i - 1).x + tab_at(i - 1).w <= tab_at(i).x,
                "no tab covers another"
            );
        }
    }

    #[test]
    fn the_graphics_page_alone_has_the_studio_buttons() {
        let mut launcher = Launcher::open(std::env::temp_dir().join("no-settings.txt"), None);
        let centre = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        launcher.tab = Tab::Graphics;
        let (x, y) = centre(STUDIO_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::Studio { choose: false }));
        let (x, y) = centre(STUDIO_OTHER_AT);
        assert_eq!(hit(&launcher, x, y), Some(Hit::Studio { choose: true }));
        launcher.tab = Tab::Display;
        assert_ne!(hit(&launcher, x, y), Some(Hit::Studio { choose: true }));
    }

    #[test]
    fn the_graphics_page_turns_saving_the_pictures_on() {
        let mut launcher = Launcher::open(std::env::temp_dir().join("no-settings.txt"), None);
        launcher.tab = Tab::Graphics;
        let row = rows(Tab::Graphics)
            .iter()
            .position(|(s, _)| *s == Setting::DumpTextures)
            .expect("a row for it");
        let at = arrow_at(row, true);
        assert_eq!(
            hit(&launcher, at.x + 1.0, at.y + 1.0),
            Some(Hit::Adjust(Setting::DumpTextures, true))
        );
    }
}
