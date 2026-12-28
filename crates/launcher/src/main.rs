//! The launcher: the program that opens first. It checks the game and starts the player, hiding while the game runs
//! and coming back when it ends. The player keeps its own in-game menu.
//!
//! `MURAMASA_SETTINGS` names another settings file and `MURAMASA_PLAYER` another player executable.
mod play;
mod prefs;
mod report;
mod state;
mod view;
mod work;

use ab_glyph::FontVec;
use paint::Art;
use state::Launcher;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use view::Hit;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey, PhysicalKey};
use winit::window::{Window, WindowId};

const SYSTEM_SERIF: &str = "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf";

/// What the thread that waits for the player says when it is done.
enum Event {
    PlayerEnded(Result<std::process::ExitStatus, String>),
    Worked(state::Done),
    /// What GitHub said of the newest release.
    Checked(Result<provision::update::Release, String>),
}

struct App {
    launcher: Launcher,
    font: FontVec,
    logo: Art,
    proxy: EventLoopProxy<Event>,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    cursor: PhysicalPosition<f64>,
    /// When the window opened: what the marquees of long names are timed from.
    started: std::time::Instant,
    /// The controllers, looked at while the Controls page is shown.
    pads: pads::Pads,
}

impl App {
    fn unit(&self) -> f32 {
        self.window
            .as_ref()
            .map_or(1.0, |w| w.scale_factor() as f32)
    }

    /// The screens connected, named as the player names them.
    fn refresh_monitors(&mut self) {
        if let Some(window) = &self.window {
            let screens = window
                .available_monitors()
                .map(|m| displays::info(&m))
                .collect();
            self.launcher.monitors = settings::label_screens(screens);
            // The log says what the player will be told to choose from, for whoever cannot find a screen.
            let log = self.launcher.settings_file().with_file_name("launcher.log");
            play::note(&log, &format!("-- screens: {:?}", self.launcher.monitors));
        }
    }

    fn redraw(&mut self) {
        let (Some(window), Some(surface)) = (self.window.clone(), self.surface.as_mut()) else {
            return;
        };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if surface.resize(w, h).is_err() {
            return;
        }
        let unit = window.scale_factor() as f32;
        let canvas = view::draw(&self.launcher, &self.font, &self.logo, unit);
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };
        // The canvas is the window's size when the scale is a whole number of pixels; otherwise what is not covered stays white.
        buffer.fill(0x00FF_FFFF);
        for y in 0..canvas.height.min(size.height as usize) {
            for x in 0..canvas.width.min(size.width as usize) {
                let at = (y * canvas.width + x) * 4;
                let p = &canvas.rgba[at..at + 3];
                buffer[y * size.width as usize + x] =
                    u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]);
            }
        }
        let _ = buffer.present();
    }

    fn click(&mut self) {
        let unit = f64::from(self.unit());
        let (x, y) = ((self.cursor.x / unit) as f32, (self.cursor.y / unit) as f32);
        let hit = view::hit(&self.launcher, x, y);
        // A click anywhere but on a key box gives up the wait for a key.
        if !matches!(hit, Some(Hit::Bind(_) | Hit::BindPad(_))) {
            self.launcher.rebinding = None;
        }
        match hit {
            Some(Hit::Browse) => {
                if self.launcher.working.is_some() {
                    return;
                }
                if let Some(folder) = choose_folder("Choose the folder of Muramasa Rebirth") {
                    self.launcher.choose(folder);
                }
            }
            Some(Hit::Dlc) => {
                if self.launcher.working.is_some() {
                    return;
                }
                if let Some(folder) = choose_folder(
                    "Choose the folder of the DLC content (the one holding OBOROMURAMASAPK1)",
                ) {
                    self.launcher.choose_addcont(folder);
                }
            }
            Some(Hit::AddPack) => {
                if self.launcher.working.is_some() {
                    return;
                }
                if let Some(file) = choose_file("Choose the texture pack (a .muratex file)") {
                    let job = self.launcher.add_pack(&file);
                    self.start(job);
                }
            }
            Some(Hit::Play) => self.play(),
            Some(Hit::Report) => self.report(),
            Some(Hit::Decrypt) => {
                let job = self.launcher.decrypt_job();
                self.start(job);
            }
            Some(Hit::Move) => {
                let job = self.launcher.move_job();
                self.start(job);
            }
            Some(Hit::Page) => {
                (self.launcher.notice, self.launcher.status) =
                    match report::open(provision::translation::PAGE) {
                        Ok(()) => (None, Some("The page is open in your browser.".to_string())),
                        Err(e) => (Some(format!("Could not open the browser: {e}")), None),
                    };
            }
            Some(Hit::Translate) => {
                if self.launcher.can_translate() {
                    if let Some(patch) = choose_file(
                        "Choose the Spanish patch, the 7z downloaded from the Muramasa Team's page",
                    ) {
                        let job = self.launcher.translate_job(patch);
                        self.start(job);
                    }
                }
            }
            Some(Hit::CheckNow) => self.start_check(),
            Some(Hit::Install) => {
                let job = self.launcher.install_job();
                self.start(job);
            }
            Some(Hit::ReleasePage) => {
                if let Err(e) = report::open(provision::update::PAGE) {
                    self.launcher.notice = Some(format!("Could not open the browser: {e}"));
                }
            }
            Some(Hit::Adjust(setting, up)) => {
                let job = self.launcher.adjust(setting, up);
                self.start(job);
            }
            Some(Hit::Bind(action)) => self.launcher.rebind(action, false),
            Some(Hit::BindPad(action)) => {
                // What was pressed before the click is not the answer: only a press after it is.
                self.pads.arm();
                // Arming may have found a controller that connected since the last poll.
                self.launcher.controller = self.pads.controller();
                self.launcher.rebind(action, true);
            }
            Some(Hit::Restore) => self.launcher.restore_controls(),
            Some(Hit::OpenSaves) => {
                if let Some(folder) = self.launcher.savedata_to_open() {
                    self.launcher.notice = report::open(&folder.display().to_string())
                        .err()
                        .map(|e| format!("Could not open the folder: {e}"));
                }
            }
            Some(Hit::Studio { choose }) => self.open_studio(choose),
            Some(Hit::Tab(tab)) => {
                self.launcher.tab = tab;
                // What can be chosen depends on what is connected now.
                match tab {
                    state::Tab::Display => self.refresh_monitors(),
                    state::Tab::Audio => self.launcher.outputs = audiodev::names(),
                    state::Tab::Graphics => self.launcher.refresh_packs(),
                    _ => {}
                }
            }
            None => {}
        }
        self.redraw();
    }

    /// Asks GitHub for the newest release on a thread of its own.
    fn start_check(&mut self) {
        if !self.launcher.begin_check() {
            return;
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(Event::Checked(provision::update::latest()));
        });
    }

    /// Runs the job on a thread of its own and hears of it when it is done.
    fn start(&mut self, job: Option<state::Job>) {
        let Some(job) = job else {
            return;
        };
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(Event::Worked(work::run(job)));
        });
    }

    fn report(&mut self) {
        let log = self.launcher.settings_file().with_file_name("launcher.log");
        let home = std::env::var("HOME").ok();
        (self.launcher.notice, self.launcher.status) = match report::send(&log, home.as_deref()) {
            Ok(()) => (
                None,
                Some("The report is open in your browser: read it and send it.".to_string()),
            ),
            Err(e) => (Some(format!("Could not open the browser: {e}")), None),
        };
    }

    fn play(&mut self) {
        if let Err(why) = self.launcher.prepare_to_play() {
            // Nothing to play yet needs no telling: the page says so. A folder that failed now does.
            if self.launcher.folder.is_some() {
                self.launcher.notice = Some(why);
            }
            return;
        }
        self.spawn_player(false);
    }

    /// Starts the player and waits for it on a thread of its own; the window hides while it runs. A `restart` is the
    /// menu's: the new player records nothing.
    /// Opens the texture studio on its own: on the folder asked for (`choose`), else the one it finds itself.
    fn open_studio(&mut self, choose: bool) {
        let exe = std::env::current_exe().unwrap_or_default();
        let Some(studio) = play::studio_exe(&exe) else {
            self.launcher.notice =
                Some("The texture studio is missing next to the launcher".to_string());
            return;
        };
        let mut command = std::process::Command::new(studio);
        if choose {
            let Some(folder) = choose_folder("Choose the folder of your dumped pictures") else {
                return;
            };
            command.arg(folder);
        }
        match command.spawn() {
            // Waited for apart, so that it does not stay behind as a finished process.
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                self.launcher.notice = None;
            }
            Err(e) => self.launcher.notice = Some(format!("Could not open the studio: {e}")),
        }
    }

    fn spawn_player(&mut self, restart: bool) {
        let exe = std::env::current_exe().unwrap_or_default();
        let Some(player) = play::player_exe(std::env::var_os("MURAMASA_PLAYER"), &exe) else {
            self.launcher.notice = Some("The player is missing next to the launcher".to_string());
            return;
        };
        let log = self.launcher.settings_file().with_file_name("launcher.log");
        play::note(
            &log,
            &format!(
                "-- launcher {} starts the player",
                env!("CARGO_PKG_VERSION")
            ),
        );
        let started = play::command(&player, &log, restart).and_then(|mut command| command.spawn());
        match started {
            Ok(mut child) => {
                self.launcher.playing = true;
                self.launcher.notice = None;
                if let Some(window) = &self.window {
                    window.set_visible(false);
                }
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let _ = proxy
                        .send_event(Event::PlayerEnded(child.wait().map_err(|e| e.to_string())));
                });
            }
            Err(e) => self.launcher.notice = Some(format!("Could not start the player: {e}")),
        }
    }
}

impl ApplicationHandler<Event> for App {
    /// On the Controls page the controllers are looked at a few times a second: for which one is connected, and for
    /// the button an action waits for. Anywhere else the window sleeps until something happens.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.launcher.playing {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let moving = self.launcher.scrolling.get();
        if moving {
            self.launcher.clock = self.started.elapsed().as_millis() as u64;
        }
        if self.launcher.tab != state::Tab::Controls {
            if moving {
                self.redraw();
                event_loop.set_control_flow(ControlFlow::WaitUntil(
                    std::time::Instant::now() + std::time::Duration::from_millis(40),
                ));
            } else {
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            return;
        }
        let mut changed = moving;
        for button in self.pads.pressed() {
            let waiting = self.launcher.rebinding.is_some();
            self.launcher.capture_pad(button);
            changed |= waiting;
        }
        let connected = self.pads.controller();
        if connected != self.launcher.controller {
            self.launcher.controller = connected;
            changed = true;
        }
        if changed {
            self.redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            std::time::Instant::now() + std::time::Duration::from_millis(40),
        ));
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Muramasa Mac")
            .with_inner_size(LogicalSize::new(view::WIDTH, view::HEIGHT))
            .with_resizable(false);
        let Ok(window) = event_loop.create_window(attributes) else {
            eprintln!("-- the launcher could not open its window");
            event_loop.exit();
            return;
        };
        let window = Rc::new(window);
        let context = softbuffer::Context::new(window.clone()).expect("a drawing context");
        self.surface = softbuffer::Surface::new(&context, window.clone()).ok();
        self.window = Some(window);
        self.refresh_monitors();
        if self.launcher.check_at_start() {
            self.start_check();
        }
        self.redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                if self.launcher.may_close() {
                    event_loop.exit();
                } else {
                    self.redraw();
                }
            }
            WindowEvent::RedrawRequested
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => {
                self.redraw();
            }
            // An action of the Controls page waits for a key: whichever is pressed is its, Enter included.
            WindowEvent::KeyboardInput { event, .. }
                if self.launcher.rebinding.is_some()
                    && event.state == ElementState::Pressed
                    && !event.repeat =>
            {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.launcher.capture_key(code);
                }
                self.redraw();
            }
            // Enter plays too, so that a short screen that cuts the window off still can.
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && matches!(event.logical_key, Key::Named(NamedKey::Enter)) =>
            {
                self.play();
                self.redraw();
            }
            WindowEvent::Focused(false) => {
                self.launcher.lose_focus();
                self.redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                if self.launcher.tab == state::Tab::Controls {
                    let unit = f64::from(self.unit());
                    let (x, y) = ((position.x / unit) as f32, (position.y / unit) as f32);
                    let on = match view::hit(&self.launcher, x, y) {
                        Some(Hit::Bind(a) | Hit::BindPad(a)) => Some(a),
                        _ => None,
                    };
                    if self.launcher.look_at(on) {
                        self.redraw();
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.click();
            }
            _ => {}
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        let ended = match event {
            Event::Checked(newest) => {
                self.launcher.checked(newest);
                self.redraw();
                return;
            }
            Event::Worked(done) => {
                self.launcher.finish(done);
                if self.launcher.closing() {
                    event_loop.exit();
                    return;
                }
                // An update was installed: the new application opens and this one, the old, ends.
                if let Some(app) = self.launcher.relaunch.take() {
                    match std::process::Command::new("open")
                        .arg("-n")
                        .arg(&app)
                        .spawn()
                    {
                        Ok(_) => {
                            event_loop.exit();
                            return;
                        }
                        Err(e) => {
                            self.launcher.notice =
                                Some(format!("Updated, but could not open it again: {e}"));
                        }
                    }
                }
                self.redraw();
                return;
            }
            Event::PlayerEnded(ended) => ended,
        };
        // The menu's restart: the player ended on purpose, and the next one starts with the window still hidden.
        if matches!(&ended, Ok(status) if play::restart_asked(status)) {
            play::note(
                &self.launcher.settings_file().with_file_name("launcher.log"),
                "-- the player asked to start again",
            );
            self.launcher.playing = false;
            self.launcher.prefs.reload();
            self.spawn_player(true);
            if !self.launcher.playing {
                // It could not start: the window comes back with the reason spawning left in the notice.
                if let Some(window) = &self.window {
                    window.set_visible(true);
                    window.focus_window();
                }
                self.redraw();
            }
            return;
        }
        self.launcher.playing = false;
        self.launcher.prefs.reload();
        self.launcher.notice = match ended {
            Ok(status) if status.success() => None,
            Ok(status) => Some(format!(
                "The game stopped ({status}). The log is next to the settings."
            )),
            Err(e) => Some(format!("Lost the game: {e}")),
        };
        if let Some(window) = &self.window {
            window.set_visible(true);
            window.focus_window();
        }
        self.redraw();
    }
}

/// Asks for a folder with the system's own dialog. `None` when it was cancelled or cannot be shown.
fn choose_folder(prompt: &str) -> Option<PathBuf> {
    let script = format!("POSIX path of (choose folder with prompt \"{prompt}\")");
    let out = std::process::Command::new("osascript")
        .args(["-e", &script])
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let text = text.trim_end_matches('\n');
    (out.status.success() && !text.is_empty()).then(|| PathBuf::from(text.trim_end_matches('/')))
}

/// Asks for a file with the system's own dialog (the 7z of the patch). `None` when it was cancelled.
fn choose_file(prompt: &str) -> Option<PathBuf> {
    let script = format!("POSIX path of (choose file with prompt \"{prompt}\")");
    let out = std::process::Command::new("osascript")
        .args(["-e", &script])
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let text = text.trim_end_matches('\n');
    (out.status.success() && !text.is_empty()).then(|| PathBuf::from(text))
}

fn main() {
    let data = gamedir::data_root(
        std::env::var_os("RECOMPLAUNCHER_DATA"),
        std::env::var_os("HOME"),
    );
    let Some(settings) = state::settings_file(std::env::var_os("MURAMASA_SETTINGS"), data.clone())
    else {
        eprintln!(
            "-- the launcher needs HOME or MURAMASA_SETTINGS to know where to keep what you choose"
        );
        std::process::exit(2);
    };
    let font = std::fs::read(SYSTEM_SERIF)
        .ok()
        .and_then(|b| FontVec::try_from_vec(b).ok());
    let Some(font) = font else {
        eprintln!("-- the launcher needs the font at {SYSTEM_SERIF}");
        std::process::exit(2);
    };
    let logo = Art::from_png(include_bytes!("../assets/logo.png"))
        .expect("the logo built into the launcher");
    let event_loop = EventLoop::<Event>::with_user_event()
        .build()
        .expect("an event loop");
    let mut launcher = Launcher::open(
        settings,
        std::env::current_exe()
            .ok()
            .and_then(|exe| gamedir::bundle_game_folder(&exe))
            .filter(|folder| matches!(gamedir::inspect(folder), gamedir::Found::Ready(_))),
    );
    launcher.name_addcont(std::env::var_os("MURAMASA_ADDCONT").map(PathBuf::from));
    launcher.name_decrypt(std::env::var("MURAMASA_DECRYPT").ok());
    launcher.use_savedata(gamedir::savedata_dir(
        std::env::var_os("MURAMASA_SAVEDATA"),
        data,
    ));
    launcher.managed = gamedir::managed(std::env::var_os("RECOMPLAUNCHER"));
    launcher.use_bundle_folder(
        std::env::current_exe()
            .ok()
            .and_then(|exe| gamedir::bundle_game_folder(&exe)),
    );
    let mut app = App {
        launcher,
        font,
        logo,
        proxy: event_loop.create_proxy(),
        window: None,
        surface: None,
        cursor: PhysicalPosition::new(0.0, 0.0),
        started: std::time::Instant::now(),
        pads: pads::Pads::open(),
    };
    event_loop.run_app(&mut app).expect("the event loop");
}
