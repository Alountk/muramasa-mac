//! The window: winit for the window and the keys, wgpu for drawing the newest prepared scene at the window's size.
//! The emulator thread prepares scenes and leaves the newest in a mailbox; nothing here waits for it.
use crate::drawing::{self, Controller};
use crate::menu::{Menu, Outcome, Press, Settings, MATCH_WINDOW};
use crate::native_pad::{self, Snapshot};
use crate::pad;
use crate::Controls;
use gilrs::{Axis, Button, EventType};
use gpu::Gpu;
use kernel::button;
use render::{PreparedScene, HEIGHT, WIDTH};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

/// Where the emulator leaves its newest scene; the window takes it and draws it. A scene the window did not get to
/// is replaced by a newer one.
pub type Mailbox = Arc<Mutex<Option<Frame>>>;

/// What the window is handed to show: a prepared scene to draw (the CPU render path), or the finished picture of a
/// colour buffer kept on the GPU, at the scale the buffers are drawn at.
pub enum Frame {
    Scene(PreparedScene),
    Picture(wgpu::Texture),
}

/// The multiple of 960 x 544 the game is drawn at: the one chosen, or the one that gives at least the window's
/// real pixels. Never over what the GPU takes (`most`).
fn buffer_scale(chosen: u32, window_width: u32, most: u32) -> u32 {
    let wanted = if chosen == MATCH_WINDOW {
        window_width.div_ceil(WIDTH as u32)
    } else {
        chosen
    };
    wanted.clamp(1, 8).min(most)
}

/// What a key means while the settings menu is open.
fn press_for(key: KeyCode) -> Option<Press> {
    match key {
        KeyCode::ArrowUp | KeyCode::KeyI => Some(Press::Up),
        KeyCode::ArrowDown | KeyCode::KeyK => Some(Press::Down),
        KeyCode::ArrowLeft | KeyCode::KeyJ => Some(Press::Left),
        KeyCode::ArrowRight | KeyCode::KeyL => Some(Press::Right),
        KeyCode::KeyX | KeyCode::Enter => Some(Press::Confirm),
        KeyCode::KeyZ | KeyCode::Escape | KeyCode::F1 => Some(Press::Back),
        _ => None,
    }
}

/// Whether a press of `key` does something: the auto-repeat of a key held down only moves through the menu.
fn counts(key: KeyCode, repeat: bool) -> bool {
    let moves = matches!(
        press_for(key),
        Some(Press::Up | Press::Down | Press::Left | Press::Right)
    );
    !repeat || moves
}

/// Whether pressing `key`, with the buttons `held` after it, opens the settings menu: F1, or Start and Select
/// together.
fn opens_menu(key: KeyCode, pressed: u32, held: u32) -> bool {
    key == KeyCode::F1 || completes_the_pair(pressed, held)
}

/// Whether `pressed` is Start or Select, and now both are held.
fn completes_the_pair(pressed: u32, held: u32) -> bool {
    let both = button::START | button::SELECT;
    pressed & both != 0 && held & both == both
}

/// The buttons held right now. A key released while another application is in front is never reported to this
/// window, so losing the focus lets go of everything.
#[derive(Default)]
pub struct Held(u32);

impl Held {
    /// `bits` are the console's buttons the key stands for.
    pub fn press(&mut self, bits: u32) {
        self.0 |= bits;
    }
    pub fn release(&mut self, bits: u32) {
        self.0 &= !bits;
    }
    pub fn clear(&mut self) {
        self.0 = 0;
    }
    pub fn bits(&self) -> u32 {
        self.0
    }
}

/// `MURAMASA_PLAYER_SHOT=file.png`: once the window has been open for `after`, write what it draws on its surface to
/// a file (then carry on). The way to see the window's own picture where a screenshot of the window is not possible.
pub struct Shot {
    pub file: std::path::PathBuf,
    pub after: Duration,
}

/// What the first-run screen's background work answers: the folder it started with, and either the game's folder (with
/// a note for the player, if something is left to them) or why it failed.
type BackgroundAnswer = (
    std::path::PathBuf,
    Result<(std::path::PathBuf, Option<String>), String>,
);

pub struct Config {
    pub shot: Option<Shot>,
    /// The window starts at this many times 960 x 544 (logical pixels); on a high-density display the picture is
    /// drawn at the window's real pixels.
    pub scale: u32,
    /// The settings of this session: those saved, with what the environment forces. Full screen opens covering the
    /// whole display (borderless), and F11 switches.
    pub settings: Settings,
    /// The settings as saved, which only the user's changes go into.
    pub saved: Settings,
    /// Where the settings are saved when they change.
    pub settings_file: Option<std::path::PathBuf>,
    /// The menu as it first opens: it knows which translations are there and which language is running.
    pub menu: Menu,
    /// The font of the settings menu; without it the menu does not open.
    pub menu_font: Option<ab_glyph::FontVec>,
    pub controls: Controls,
    pub quit: Arc<AtomicBool>,
    pub mailbox: Mailbox,
    /// Where the window sends the GPU it opened and the whole multiple of 960 x 544 its pixels make, for the render
    /// thread to draw the colour buffers with at that size. Dropped unused when the window cannot open.
    pub gpu: std::sync::mpsc::Sender<(Arc<Gpu>, u32)>,
    /// There is no game to run yet: the window asks for it (the first-run screen) and starts the player again once
    /// it is chosen.
    pub first_run: bool,
}

struct Graphics {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Arc<Gpu>,
    /// The multiple of 960 x 544 the render thread was last told to draw the buffers at.
    buffers_at: u32,
    /// The resolution setting `buffers_at` follows.
    resolution: u32,
    /// The picture to save and when, until it has been saved.
    shot: Option<(Shot, Instant)>,
    /// Set when the last `draw` handed a picture to the surface (not when it could not get one).
    presented: bool,
    /// Whether the surface holds the window's current size: a configuration the device refused is tried again
    /// before the next picture.
    configured: bool,
}

impl Graphics {
    fn new(window: Arc<Window>, shot: Option<Shot>) -> Result<Graphics, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("cannot draw in the window: {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU adapter: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("muramasa player"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("no GPU device: {e}"))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("the window's surface is not supported by the GPU")?;
        // The game's colours are written as they are, not as linear light: a surface format without the sRGB curve.
        let formats = surface.get_capabilities(&adapter).formats;
        if let Some(plain) = formats.iter().copied().find(|f| !f.is_srgb()) {
            config.format = plain;
        }
        config.present_mode = wgpu::PresentMode::Fifo;
        if shot.is_some() {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        surface.configure(&device, &config);
        let gpu = Arc::new(Gpu::new(device, queue, config.format));
        Ok(Graphics {
            presented: false,
            configured: true,
            buffers_at: 1,
            resolution: MATCH_WINDOW,
            window,
            surface,
            config,
            gpu,
            shot: shot.map(|s| (s, Instant::now())),
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        // A configuration can fail while the GPU is busy ("Failed to wait for GPU to come idle"); wgpu would
        // panic on the uncaught error, so it is caught here, and the next picture tries again.
        let scope = self
            .gpu
            .device()
            .push_error_scope(wgpu::ErrorFilter::Validation);
        self.surface.configure(self.gpu.device(), &self.config);
        let error = pollster::block_on(scope.pop());
        if let Some(e) = &error {
            eprintln!("-- the window's surface was not configured, tried again with the next picture: {e}");
        }
        self.configured = error.is_none();
    }

    /// Draws and presents `shown`. True when the picture should be tried again at once: the surface was out of date
    /// and has just been configured again. A window that cannot be drawn in (hidden, minimised) is not retried in a
    /// loop; it is drawn when it shows again (`WindowEvent::Occluded`) or the next scene comes.
    fn draw(&mut self, shown: &Frame, over: Option<&render::Texture>) -> bool {
        use wgpu::CurrentSurfaceTexture as Current;
        self.presented = false;
        if !self.configured {
            let size = self.window.inner_size();
            self.resize(size.width, size.height);
            if !self.configured {
                return false;
            }
        }
        let frame = match self.surface.get_current_texture() {
            Current::Success(frame) | Current::Suboptimal(frame) => frame,
            Current::Outdated | Current::Lost => {
                let size = self.window.inner_size();
                self.resize(size.width, size.height);
                return true;
            }
            // Not now (occluded, timed out).
            _ => return false,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let drawn = match shown {
            Frame::Scene(scene) => {
                self.gpu
                    .draw_fitted(scene, &view, self.config.width, self.config.height)
            }
            Frame::Picture(texture) => self.gpu.show(
                &texture.create_view(&wgpu::TextureViewDescriptor::default()),
                &view,
                self.config.width,
                self.config.height,
            ),
        };
        if let Err(e) = drawn {
            eprintln!("-- cannot draw the scene: {e}");
        }
        if let Some(over) = over {
            if let Err(e) = self
                .gpu
                .draw_over(over, &view, self.config.width, self.config.height)
            {
                eprintln!("-- cannot draw the menu: {e}");
            }
        }
        self.save_shot(&frame.texture);
        self.gpu.queue().present(frame);
        self.presented = true;
        false
    }

    /// Whether a requested picture of the window is waiting only for its time to come.
    fn shot_due(&self) -> bool {
        self.shot
            .as_ref()
            .is_some_and(|(shot, opened)| opened.elapsed() >= shot.after)
    }
}

impl Graphics {
    /// Writes the surface's picture once, when the time for it has come.
    fn save_shot(&mut self, texture: &wgpu::Texture) {
        let Some((shot, opened)) = &self.shot else {
            return;
        };
        if opened.elapsed() < shot.after {
            return;
        }
        let file = shot.file.clone();
        self.shot = None;
        let (w, h) = (self.config.width, self.config.height);
        match self.gpu.read_image(texture, w, h) {
            Ok(mut image) => {
                // The surface is usually BGRA: the PNG wants RGBA.
                if matches!(
                    self.config.format,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
                ) {
                    for px in image.rgba.chunks_exact_mut(4) {
                        px.swap(0, 2);
                    }
                }
                let png = render::encode_png(image.width as u32, image.height as u32, &image.rgba);
                match std::fs::write(&file, png) {
                    Ok(()) => eprintln!("-- wrote the window's picture to {}", file.display()),
                    Err(e) => eprintln!("-- cannot write {}: {e}", file.display()),
                }
            }
            Err(e) => eprintln!("-- cannot read the window's picture: {e}"),
        }
    }
}

/// The gap between each new picture and the previous one when it is handed to the surface, in 60 Hz refreshes
/// (`MURAMASA_PLAYER_CADENCE=1` prints the counts every ten seconds): a game at 30 pictures a second should give two.
/// This is the submission cadence, not a display timestamp: with a vertical-sync surface the call waits for the
/// refresh, so in steady state it follows what is shown, but a picture queued early can appear later than it says.
#[derive(Default)]
struct Cadence {
    last: Option<Instant>,
    /// Gaps of one, two, three and four or more refreshes.
    counts: [u64; 4],
    printed: Option<Instant>,
}

impl Cadence {
    /// A new picture has just been handed to the surface.
    fn shown(&mut self, now: Instant) {
        if let Some(last) = self.last {
            let refreshes = (now.duration_since(last).as_secs_f64() * 60.0).round() as usize;
            self.counts[refreshes.clamp(1, 4) - 1] += 1;
        }
        self.last = Some(now);
        let printed = *self.printed.get_or_insert(now);
        if now.duration_since(printed) >= Duration::from_secs(10) {
            self.printed = Some(now);
            let [one, two, three, more] = self.counts;
            // Ignoring a failed write: a closed stderr must not stop the window.
            let _ = writeln!(
                std::io::stderr(),
                "-- cadence: gap of 1 refresh {one}, 2 {two}, 3 {three}, 4+ {more}"
            );
            self.counts = [0; 4];
        }
    }
}

struct App {
    config: Config,
    /// The menu asked for the game to start again.
    restart: bool,
    /// What the controller holds, and where its events come from (none before the window runs).
    pads: pad::Pads,
    devices: Option<gilrs::Gilrs>,
    /// `MURAMASA_TRACE_PAD` is set: every button and pushed stick of the controllers is printed.
    trace_pad: bool,
    /// Whether the window is in front.
    focused: bool,
    /// When the controllers' home button was last claimed from macOS, and how many had it claimed.
    claimed_at: Option<Instant>,
    claimed: usize,
    /// The session's settings as last applied, to know what the user changed since.
    applied: Settings,
    /// Set when the picture in `scene` has not been presented yet.
    fresh: bool,
    cadence: Option<Cadence>,
    graphics: Option<Graphics>,
    held: Held,
    /// What the window shows until the game has something to show.
    splash: render::Texture,
    /// The first-run screen, while there is no game to run.
    setup: Option<crate::setup::Setup>,
    /// When the logo started waiting in the middle of the first-run screen, once the window has a picture.
    rise_from: Option<Instant>,
    /// `MURAMASA_DECRYPT` as the player started; a field so that a test does not depend on the environment.
    decrypt_env: Option<String>,
    /// Where the game goes when it is moved into the application, when the program is one.
    bundle_game: Option<std::path::PathBuf>,
    /// The decrypting tool or the move at work, which answers with the outcome.
    decrypting: Option<std::sync::mpsc::Receiver<BackgroundAnswer>>,
    /// How far up the logo of the first-run screen is, from 0 (middle) to 1 (at rest).
    risen: f32,
    /// When the player started, for the times `MURAMASA_TRACE_PAD` prints.
    started: Instant,
    /// What each Xbox controller held the last time it was read.
    natives: Vec<(usize, usize, Snapshot)>,
    /// How many ids the Xbox controllers have been given so far.
    native_ids: usize,
    /// The controller button pressed while an action waits for one.
    armed: Option<(usize, Button)>,
    /// The controller whose drawing the controls screen shows.
    drawn_from: Option<usize>,
    /// The last save of the settings failed.
    unsaved: bool,
    /// The settings menu and its picture, while it is open.
    menu: Option<(Menu, render::Texture)>,
    /// The newest scene taken from the mailbox, drawn again when the window is resized.
    scene: Option<Frame>,
    redraw: bool,
    /// Why the window could not be opened, for `run` to return.
    failure: Option<String>,
}

/// How often the window looks in the mailbox when nothing else wakes it.
const POLL: Duration = Duration::from_millis(4);
/// The ids the Xbox controllers read natively get among the controllers, apart from those of `gilrs`.
const NATIVE_PADS: usize = 1000;

impl App {
    fn new(config: Config) -> App {
        let first_run = config.first_run;
        let mut app = App {
            applied: config.settings,
            restart: false,
            pads: pad::Pads::default(),
            devices: None,
            trace_pad: std::env::var_os("MURAMASA_TRACE_PAD").is_some(),
            focused: true,
            claimed_at: None,
            claimed: 0,
            config,
            fresh: false,
            cadence: std::env::var_os("MURAMASA_PLAYER_CADENCE").map(|_| Cadence::default()),
            graphics: None,
            held: Held::default(),
            splash: crate::overlay::splash(),
            setup: None,
            rise_from: None,
            decrypt_env: std::env::var("MURAMASA_DECRYPT").ok(),
            bundle_game: std::env::current_exe()
                .ok()
                .and_then(|exe| crate::install::bundle_game_folder(&exe)),
            decrypting: None,
            risen: 1.0,
            started: Instant::now(),
            natives: Vec::new(),
            native_ids: 0,
            armed: None,
            drawn_from: None,
            unsaved: false,
            menu: None,
            scene: None,
            redraw: false,
            failure: None,
        };
        if first_run {
            app.setup = Some(crate::setup::Setup::default());
            app.risen = 0.0;
            if let Some(font) = &app.config.menu_font {
                app.splash = crate::overlay::first_run(font, &crate::setup::Setup::default(), 0.0);
            }
        }
        app
    }

    /// A button of the controller going down or up; what it asks of the menu, when that is open.
    fn pad_button(&mut self, id: usize, button: Button, down: bool) -> Option<Press> {
        self.pads.of(id).press(button, down);
        // Options and Share themselves, not what they are mapped to, so that no mapping takes the menu away.
        let menu_pair = down
            && matches!(button, Button::Start | Button::Select)
            && self.pads.holds(Button::Start)
            && self.pads.holds(Button::Select);
        if self.menu.as_ref().is_some_and(|(menu, _)| menu.waiting()) {
            // A button is taken when it is let go, so that Options and Share together can still cancel.
            if menu_pair {
                self.armed = None;
                self.capture(|menu, _| menu.stop_waiting());
            } else if down {
                self.armed = Some((id, button));
            } else if self.armed == Some((id, button)) {
                self.armed = None;
                self.capture(|menu, settings| menu.capture_pad(button, settings));
            }
            return None;
        }
        if self.menu.is_some() {
            return pad::press_for(button).filter(|_| down);
        }
        let bindings = self.config.settings.bindings;
        let held = self.held.bits() | self.pads.buttons(&bindings);
        // The PlayStation or Xbox button opens the menu on its own.
        let opener = button == Button::Mode || menu_pair;
        if down && (opener || completes_the_pair(bindings.pad(button), held)) {
            self.open_menu();
            if self.menu.is_some() {
                return None;
            }
        }
        self.publish_input();
        None
    }

    fn pad_stick(&mut self, id: usize, axis: Axis, value: f32) {
        self.pads.of(id).tilt(axis, value);
        self.publish_input();
    }

    /// Hands the game what the keyboard and the controllers hold: nothing while the menu is open.
    fn publish_input(&self) {
        let (buttons, sticks) = if self.menu.is_some() {
            (0, pad::Pad::default().sticks())
        } else {
            let pads = self.pads.buttons(&self.config.settings.bindings);
            (self.held.bits() | pads, self.pads.sticks())
        };
        let controls = &self.config.controls;
        controls.live.store(buttons, Ordering::Relaxed);
        controls.sticks.store(sticks, Ordering::Relaxed);
    }

    /// Keeps the controllers' PlayStation or Xbox button for the player, looking for new controllers once a second.
    fn claim_home_button(&mut self) {
        let due = self
            .claimed_at
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(1));
        if self.devices.is_none() || !due {
            return;
        }
        self.claimed_at = Some(Instant::now());
        let claimed = crate::home_button::claim();
        if claimed > self.claimed {
            eprintln!("-- the controller's home button is the player's ({claimed})");
        }
        self.claimed = claimed;
    }

    /// Takes what the controller did since the last look. While another application is in front it is not ours.
    /// What the Xbox controllers hold now, read through the system's own framework.
    fn poll_native_pads(&mut self, event_loop: &ActiveEventLoop) {
        let now = native_pad::read();
        let present: Vec<usize> = now.iter().map(|s| s.identity).collect();
        // Those unplugged go first, so that what is left is compared with its own past and not with a neighbour's.
        self.forget_gone_natives(&present);
        for snapshot in now {
            self.native_pad(snapshot, &mut |app, press| {
                // The menu asked to quit or restart: what came after it is for nobody.
                if !event_loop.exiting() {
                    app.menu_press(press, event_loop);
                }
            });
        }
    }

    /// Forgets the Xbox controllers that are not among `present` (by identity).
    fn forget_gone_natives(&mut self, present: &[usize]) {
        let gone: Vec<usize> = self
            .natives
            .iter()
            .filter(|(identity, ..)| !present.contains(identity))
            .map(|(_, id, _)| *id)
            .collect();
        self.natives
            .retain(|(identity, ..)| present.contains(identity));
        for id in gone {
            self.pads.remove(id);
            self.publish_input();
            if self.drawn_from == Some(id) {
                self.draw_connected_controller(Some(id));
            }
        }
    }

    /// Takes what an Xbox controller holds now, as what changed since the last time. Each press for the menu is
    /// handed to `act` before the next change is looked at, as the menu's state decides what that one means.
    fn native_pad(&mut self, now: Snapshot, act: &mut dyn FnMut(&mut App, Press)) {
        let at = match self.natives.iter().position(|(i, ..)| *i == now.identity) {
            Some(at) => at,
            None => {
                let id = NATIVE_PADS + self.native_ids;
                self.native_ids += 1;
                let new = Snapshot {
                    identity: now.identity,
                    ..Snapshot::default()
                };
                self.natives.push((now.identity, id, new));
                self.natives.len() - 1
            }
        };
        let (_, id, before) = self.natives[at].clone();
        if self.trace_pad && before != now {
            let ms = self.started.elapsed().as_millis();
            eprintln!(
                "-- {ms} ms native pad {id}: {now:?} (focused: {})",
                self.focused
            );
        }
        self.natives[at].2 = now.clone();
        for (button, down) in native_pad::changes(&before, &now) {
            // As with the others: a press while the window is not in front is not for the game.
            if down && !self.focused {
                continue;
            }
            if down {
                self.drawn_from = Some(id);
                self.show_controller(Controller::Xbox);
            }
            if let Some(press) = self.pad_button(id, button, down) {
                act(self, press);
            }
        }
        let axes = [
            Axis::LeftStickX,
            Axis::LeftStickY,
            Axis::RightStickX,
            Axis::RightStickY,
        ];
        for (at, axis) in axes.into_iter().enumerate() {
            if self.focused && before.sticks[at] != now.sticks[at] {
                if pad::tilted(now.sticks[at]) {
                    self.drawn_from = Some(id);
                    self.show_controller(Controller::Xbox);
                }
                self.pad_stick(id, axis, now.sticks[at]);
            }
        }
    }

    fn poll_pad(&mut self, event_loop: &ActiveEventLoop) {
        self.poll_native_pads(event_loop);
        while let Some(event) = self.devices.as_mut().and_then(gilrs::Gilrs::next_event) {
            // The menu asked to quit or restart: what came after it is for nobody.
            if event_loop.exiting() {
                return;
            }
            let id = usize::from(event.id);
            // macOS hands the buttons of an Xbox pad to its own framework, which `poll_native_pads` reads: gilrs
            // only sees the pad come and go.
            let vendor = self
                .devices
                .as_ref()
                .and_then(|d| d.gamepad(event.id).vendor_id());
            let silent = native_pad::ignore_gilrs(vendor, self.natives.len())
                && !matches!(event.event, EventType::Connected | EventType::Disconnected);
            if self.trace_pad {
                let at_rest =
                    matches!(event.event, EventType::AxisChanged(_, v, _) if !pad::tilted(v));
                if !at_rest {
                    let ms = self.started.elapsed().as_millis();
                    eprintln!(
                        "-- {ms} ms pad {id}: {:?} (focused: {})",
                        event.event, self.focused
                    );
                }
            }
            if silent {
                continue;
            }
            match event.event {
                EventType::ButtonPressed(button, _) if self.focused => {
                    self.draw_controller_of(event.id);
                    if let Some(press) = self.pad_button(id, button, true) {
                        self.menu_press(press, event_loop);
                    }
                }
                EventType::ButtonReleased(button, _) => {
                    self.pad_button(id, button, false);
                }
                EventType::AxisChanged(axis, value, _) if self.focused => {
                    if pad::tilted(value) {
                        self.draw_controller_of(event.id);
                    }
                    self.pad_stick(id, axis, value);
                }
                EventType::Connected => {
                    if let Some(devices) = &self.devices {
                        eprintln!("-- controller: {}", devices.gamepad(event.id).name());
                    }
                    self.draw_controller_of(event.id);
                }
                EventType::Disconnected => {
                    self.pads.remove(id);
                    self.publish_input();
                    // Its drawing gives way to that of a controller still there.
                    self.draw_connected_controller(Some(id));
                }
                _ => {}
            }
        }
    }

    /// Opens the menu over the game's picture; the game waits with no button held.
    fn open_menu(&mut self) {
        // With no picture yet there is nothing to draw the menu over: the game would wait with no menu in sight.
        let (Some(font), Some(_)) = (&self.config.menu_font, &self.scene) else {
            return;
        };
        let mut menu = self.config.menu.opening(self.config.settings);
        if self.unsaved {
            menu.not_saved();
        }
        let picture = crate::overlay::draw(font, &menu, self.config.settings);
        self.menu = Some((menu, picture));
        self.release_buttons();
        self.config.controls.paused.store(true, Ordering::Relaxed);
        self.redraw = true;
    }

    /// Whether the game has not shown anything yet, so that the window shows the logo.
    fn splash_shown(&self) -> bool {
        self.scene.is_none()
    }

    /// Moves the logo of the first-run screen up as far as `now` says, with a new picture when it moved.
    fn advance_rise(&mut self, now: Instant) {
        let (Some(setup), Some(font)) = (&self.setup, &self.config.menu_font) else {
            return;
        };
        if self.risen >= 1.0 {
            return;
        }
        let from = *self.rise_from.get_or_insert(now);
        let risen = crate::overlay::rise(now.saturating_duration_since(from));
        if risen != self.risen {
            self.risen = risen;
            self.splash = crate::overlay::first_run(font, setup, risen);
            self.redraw = true;
        }
    }

    /// The first-run screen as it stands, when there is a font to write it with.
    fn show_setup(&mut self) {
        if let (Some(setup), Some(font)) = (&self.setup, &self.config.menu_font) {
            self.splash = crate::overlay::first_run(font, setup, self.risen);
        }
        self.redraw = true;
    }

    /// The folder of the game was dropped on the window or chosen: what is in it is looked at and shown.
    fn setup_offer(&mut self, folder: std::path::PathBuf) {
        let Some(setup) = &mut self.setup else {
            return;
        };
        setup.use_tool(provision::decrypt::configured(
            self.decrypt_env.clone(),
            self.config
                .settings_file
                .as_deref()
                .and_then(|f| f.parent()),
        ));
        setup.use_bundle(self.bundle_game.clone());
        setup.offer(folder);
        self.refresh_spanish();
        self.show_setup();
    }

    /// Looks again at whether the translation is installed: it is shared by every game offered, and a worker may have
    /// installed it while another folder was on the screen.
    fn refresh_spanish(&mut self) {
        let installed = self.config.settings_file.as_deref().is_some_and(|f| {
            provision::translation::folder(f)
                .join("NinPriPatch.cpk")
                .is_file()
        });
        if let Some(setup) = &mut self.setup {
            setup.use_spanish(installed);
        }
    }

    /// Starts the decrypting tool on the console's folder offered, off the window's thread. False when there is
    /// nothing to decrypt.
    fn setup_decrypt(&mut self) -> bool {
        let Some(setup) = &mut self.setup else {
            return false;
        };
        let Some((folder, tool)) = setup.to_decrypt() else {
            return false;
        };
        let Some(file) = &self.config.settings_file else {
            let why = "there is no place for the decrypted game".to_string();
            setup.fail(why);
            self.show_setup();
            return true;
        };
        let (folder, tool, out) = (
            folder.to_path_buf(),
            tool.to_path_buf(),
            file.with_file_name("game"),
        );
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let done = provision::decrypt::run(&tool, &folder, &out).map(|()| (out, None));
            let _ = send.send((folder, done));
        });
        self.decrypting = Some(receive);
        setup.clear_failure();
        setup.set_working(Some(crate::setup::Work::Decrypting));
        self.show_setup();
        true
    }

    /// Starts moving the game offered into the application, off the window's thread. False when it cannot be
    /// moved (no application, or it is there already).
    fn setup_move(&mut self) -> bool {
        let Some(setup) = &mut self.setup else {
            return false;
        };
        let Some((folder, inside)) = setup.to_move() else {
            return false;
        };
        let (folder, inside) = (folder.to_path_buf(), inside.to_path_buf());
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let done = provision::moving::move_into(&folder, &inside).map(|note| (inside, note));
            let _ = send.send((folder, done));
        });
        self.decrypting = Some(receive);
        setup.clear_failure();
        setup.set_working(Some(crate::setup::Work::Moving));
        self.show_setup();
        true
    }

    /// Starts installing the Spanish translation from the patch folder chosen, off the window's thread. False when
    /// there is nothing to install it into (no game ready, or one is installed).
    fn setup_translate(&mut self, patch_folder: std::path::PathBuf) -> bool {
        let Some(setup) = &mut self.setup else {
            return false;
        };
        let (Some(source), Some((game, _)), Some(file)) = (
            setup.to_translate(),
            setup.game(),
            self.config.settings_file.as_deref(),
        ) else {
            return false;
        };
        let (game, destination) = (game.to_path_buf(), provision::translation::folder(file));
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let done = provision::translation::install(&patch_folder, &source, &destination)
                .map(|()| {
                    eprintln!("-- Spanish installed. {}", provision::translation::CREDIT);
                    let note = "Spanish installed. Choose it in the menu (F1).".to_string();
                    (game.clone(), Some(note))
                })
                .map_err(|why| format!("The translation was not installed: {why}"));
            let _ = send.send((game, done));
        });
        self.decrypting = Some(receive);
        setup.clear_failure();
        setup.set_working(Some(crate::setup::Work::Translating));
        self.show_setup();
        true
    }

    /// The tool's answer, if it has come: the decrypted game is offered (which starts it) or the failure is shown.
    /// Enter on the first-run screen. None when there is nothing to confirm yet (the folder is to be chosen);
    /// Some(true) when the game was kept and the window should close; Some(false) when the confirmation was
    /// handled and the screen stays (decrypting started or running, or the failure shown).
    fn setup_confirm(&mut self) -> Option<bool> {
        let setup = self.setup.as_ref()?;
        if setup.working() {
            // Nothing is kept while the tool or the move runs: a move is about to delete the folder offered.
            return Some(false);
        }
        if !(setup.game().is_some() || setup.to_decrypt().is_some()) {
            return None;
        }
        if setup.game().is_some() {
            return Some(self.setup_start());
        }
        self.setup_decrypt();
        Some(false)
    }

    /// True when the game was kept and the window should close for the player to start again.
    fn setup_decrypted(&mut self) -> bool {
        let Some(receive) = &self.decrypting else {
            return false;
        };
        let Ok((started_with, done)) = receive.try_recv() else {
            return false;
        };
        self.decrypting = None;
        let what = match self.setup.as_ref().and_then(|s| s.working_on()) {
            Some(crate::setup::Work::Moving) => "moving the game",
            Some(crate::setup::Work::Translating) => "installing the translation",
            _ => "decrypting",
        };
        if let Some(setup) = &mut self.setup {
            setup.set_working(None);
            // The player chose another folder meanwhile: the answer is for a choice no longer made.
            if setup.offered_folder() != Some(started_with.as_path()) {
                self.refresh_spanish();
                self.show_setup();
                return false;
            }
        }
        match done {
            Ok((out, Some(note))) => {
                // The game is in place but something is left to the player: it is said before the game starts.
                eprintln!("-- {note}");
                self.setup_offer(out);
                if let Some(setup) = &mut self.setup {
                    setup.tell(note);
                }
                self.show_setup();
            }
            Ok((out, None)) => {
                self.setup_offer(out);
                return self.setup_start();
            }
            Err(why) => {
                eprintln!("-- {what} failed: {why}");
                if let Some(setup) = &mut self.setup {
                    setup.fail(why);
                }
                self.show_setup();
            }
        }
        false
    }

    /// Keeps the folder offered as the game and starts the player again, which runs it. False when there is nothing
    /// to keep or it could not be kept, which the screen says.
    fn setup_start(&mut self) -> bool {
        let Some((folder, _)) = self.setup.as_ref().and_then(|s| s.game()) else {
            return false;
        };
        let kept = match &self.config.settings_file {
            Some(file) => crate::setup::remember(file, folder).map_err(|e| e.to_string()),
            None => Err("there is no place for the settings".to_string()),
        };
        match kept {
            Ok(()) => {
                if let Some(setup) = &mut self.setup {
                    setup.clear_failure();
                }
                self.restart = true;
                true
            }
            Err(why) => {
                eprintln!("-- cannot keep the game's folder: {why}");
                if let Some(setup) = &mut self.setup {
                    setup.fail(format!("Could not keep it: {why}"));
                }
                self.show_setup();
                false
            }
        }
    }

    fn close_menu(&mut self) {
        self.menu = None;
        self.release_buttons();
        self.config.controls.paused.store(false, Ordering::Relaxed);
        self.redraw = true;
    }

    fn release_buttons(&mut self) {
        self.armed = None;
        self.held.clear();
        self.pads.release();
        self.publish_input();
    }

    /// The controls screen draws the controller last connected or used.
    fn draw_controller_of(&mut self, id: gilrs::GamepadId) {
        if let Some(devices) = &self.devices {
            let pad = devices.gamepad(id);
            let drawn = Controller::of(pad.name(), pad.vendor_id());
            self.drawn_from = Some(usize::from(id));
            self.show_controller(drawn);
        }
    }

    /// At startup, or when `gone` is disconnected: draws a controller that is connected, if the drawing has to
    /// change.
    fn draw_connected_controller(&mut self, gone: Option<usize>) {
        let Some(devices) = &self.devices else {
            return;
        };
        let connected: Vec<(usize, String, Option<u16>)> = devices
            .gamepads()
            .map(|(id, pad)| (usize::from(id), pad.name().to_string(), pad.vendor_id()))
            .collect();
        if let Some((id, drawn)) = drawing::replacement(self.drawn_from, gone, &connected) {
            self.drawn_from = Some(id);
            self.show_controller(drawn);
        }
    }

    fn show_controller(&mut self, drawn: Controller) {
        self.config.menu.controller = drawn;
        let Some((menu, picture)) = &mut self.menu else {
            return;
        };
        if menu.controller == drawn {
            return;
        }
        menu.controller = drawn;
        if let Some(font) = &self.config.menu_font {
            *picture = crate::overlay::draw(font, menu, self.config.settings);
            self.redraw = true;
        }
    }

    /// Hands the menu the key or button an action is waiting for.
    fn capture(&mut self, take: impl FnOnce(&mut Menu, &mut Settings) -> Outcome) {
        let Some((menu, picture)) = &mut self.menu else {
            return;
        };
        let outcome = take(menu, &mut self.config.settings);
        // A button pressed during this wait does not answer a later one.
        if !menu.waiting() {
            self.armed = None;
        }
        if let (Outcome::Moved | Outcome::Changed, Some(font)) = (outcome, &self.config.menu_font) {
            *picture = crate::overlay::draw(font, menu, self.config.settings);
            self.redraw = true;
        }
        if outcome == Outcome::Changed {
            self.apply_settings();
        }
    }

    fn menu_press(&mut self, press: Press, event_loop: &ActiveEventLoop) {
        let Some((menu, picture)) = &mut self.menu else {
            return;
        };
        let outcome = menu.press(press, &mut self.config.settings);
        if let (Outcome::Moved | Outcome::Changed, Some(font)) = (outcome, &self.config.menu_font) {
            *picture = crate::overlay::draw(font, menu, self.config.settings);
            self.redraw = true;
        }
        match outcome {
            Outcome::Changed => self.apply_settings(),
            Outcome::Close => self.close_menu(),
            Outcome::Quit => event_loop.exit(),
            // The game stays paused: it ends here, and `main` starts it again.
            Outcome::Restart => {
                if self.save_for_restart() {
                    event_loop.exit();
                } else if let (Some((menu, picture)), Some(font)) =
                    (&mut self.menu, &self.config.menu_font)
                {
                    menu.not_saved();
                    *picture = crate::overlay::draw(font, menu, self.config.settings);
                    self.redraw = true;
                }
            }
            Outcome::None | Outcome::Moved => {}
        }
    }

    /// Saves the settings and, only if that worked, marks the game to be started again: without them it would come
    /// back as before, having lost what was not saved in it.
    fn save_for_restart(&mut self) -> bool {
        let saved = self.save().map_err(|e| {
            eprintln!("-- not restarting: the settings were not saved: {e}");
        });
        self.restart = saved.is_ok();
        self.restart
    }

    fn save(&self) -> std::io::Result<()> {
        let Some(file) = &self.config.settings_file else {
            return Err(std::io::Error::other("there is no settings file"));
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Written aside and moved into place, so that a save cut short leaves the old file whole. The name is the
        // whole file name and more, and it must not exist yet: no other file is written over.
        let mut aside = file.clone().into_os_string();
        aside.push(format!(".{}.new", std::process::id()));
        let aside = std::path::PathBuf::from(aside);
        let mut new = std::fs::File::create_new(&aside)?;
        let written = new
            .write_all(self.config.saved.to_text().as_bytes())
            .and_then(|()| std::fs::rename(&aside, file));
        if written.is_err() {
            let _ = std::fs::remove_file(&aside);
        }
        written
    }

    /// Tells the open menu whether the last save worked.
    fn note_save(&mut self, worked: bool) {
        self.unsaved = !worked;
        let Some((menu, picture)) = &mut self.menu else {
            return;
        };
        if menu.is_unsaved() != worked {
            return;
        }
        if worked {
            menu.saved();
        } else {
            menu.not_saved();
        }
        if let Some(font) = &self.config.menu_font {
            *picture = crate::overlay::draw(font, menu, self.config.settings);
            self.redraw = true;
        }
    }

    /// Puts the settings into effect and saves them.
    fn apply_settings(&mut self) {
        let settings = self.config.settings;
        self.config.saved.take_changes(self.applied, settings);
        self.applied = settings;
        self.config
            .controls
            .volume
            .store(settings.volume, Ordering::Relaxed);
        render::show_sharp_text(settings.sharp_text);
        if let Some(g) = &mut self.graphics {
            if g.resolution != settings.resolution {
                g.resolution = settings.resolution;
                let width = g.window.inner_size().width;
                let scale = buffer_scale(settings.resolution, width, g.gpu.max_scale());
                if scale != g.buffers_at {
                    g.buffers_at = scale;
                    let _ = self.config.gpu.send((g.gpu.clone(), scale));
                }
            }
            if g.window.fullscreen().is_some() != settings.fullscreen {
                g.window
                    .set_fullscreen(settings.fullscreen.then_some(Fullscreen::Borderless(None)));
            }
        }
        if self.config.settings_file.is_some() {
            let result = self.save();
            if let Err(e) = &result {
                eprintln!("-- the settings were not saved: {e}");
            }
            self.note_save(result.is_ok());
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.graphics.is_some() {
            return;
        }
        crate::dock::show_icon();
        let size = LogicalSize::new(
            WIDTH as u32 * self.config.scale,
            HEIGHT as u32 * self.config.scale,
        );
        let attributes = Window::default_attributes()
            .with_title("Muramasa Mac")
            .with_inner_size(size)
            .with_fullscreen(
                self.config
                    .settings
                    .fullscreen
                    .then_some(Fullscreen::Borderless(None)),
            );
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.failure = Some(format!("cannot open the window: {e}"));
                self.config.quit.store(true, Ordering::Relaxed);
                event_loop.exit();
                return;
            }
        };
        match Graphics::new(window, self.config.shot.take()) {
            Ok(mut g) => {
                // The buffers get the resolution chosen, or at least the window's real pixels.
                g.resolution = self.config.settings.resolution;
                let width = g.window.inner_size().width;
                let buffers_at = buffer_scale(g.resolution, width, g.gpu.max_scale());
                g.buffers_at = buffers_at;
                let _ = self.config.gpu.send((g.gpu.clone(), buffers_at));
                g.window.request_redraw();
                self.graphics = Some(g);
            }
            Err(e) => {
                self.failure = Some(e);
                self.config.quit.store(true, Ordering::Relaxed);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(g) = &mut self.graphics {
                    g.resize(size.width, size.height);
                    // A window that grew past the pixels the buffers are drawn at asks for bigger ones, unless a
                    // resolution was chosen.
                    let needed = buffer_scale(g.resolution, size.width, g.gpu.max_scale());
                    if needed > g.buffers_at {
                        g.buffers_at = needed;
                        let _ = self.config.gpu.send((g.gpu.clone(), needed));
                    }
                }
                self.redraw = true;
            }
            // Shown again after being hidden or minimised: the picture that could not be drawn meanwhile.
            WindowEvent::Occluded(false) => self.redraw = true,
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if !focused {
                    self.pads.clear();
                    self.release_buttons();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let pressed = event.state == ElementState::Pressed;
                if code == KeyCode::F11 && pressed && !event.repeat {
                    self.config.settings.fullscreen = !self.config.settings.fullscreen;
                    self.apply_settings();
                    if let (Some((menu, picture)), Some(font)) =
                        (&mut self.menu, &self.config.menu_font)
                    {
                        *picture = crate::overlay::draw(font, menu, self.config.settings);
                        self.redraw = true;
                    }
                    return;
                }
                if self.setup.is_some() {
                    if pressed && !event.repeat {
                        let confirmed = matches!(code, KeyCode::Enter | KeyCode::NumpadEnter)
                            .then(|| self.setup_confirm())
                            .flatten();
                        match code {
                            _ if confirmed == Some(true) => event_loop.exit(),
                            _ if confirmed.is_some() => {}
                            KeyCode::KeyM if self.setup_move() => {}
                            KeyCode::KeyT
                                if self
                                    .setup
                                    .as_ref()
                                    .is_some_and(|s| s.to_translate().is_some()) =>
                            {
                                if let Some(folder) = crate::setup::choose_folder() {
                                    self.setup_translate(folder);
                                }
                            }
                            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::KeyO => {
                                if let Some(folder) = crate::setup::choose_folder() {
                                    self.setup_offer(folder);
                                }
                            }
                            KeyCode::Escape => event_loop.exit(),
                            _ => {}
                        }
                    }
                    return;
                }
                if self.menu.as_ref().is_some_and(|(menu, _)| menu.waiting()) {
                    if pressed && !event.repeat {
                        self.capture(|menu, settings| menu.capture_key(code, settings));
                    }
                    return;
                }
                if self.menu.is_some() {
                    let acts = pressed && counts(code, event.repeat);
                    if let (true, Some(press)) = (acts, press_for(code)) {
                        self.menu_press(press, event_loop);
                    }
                    return;
                }
                if code == KeyCode::Escape && pressed && counts(code, event.repeat) {
                    event_loop.exit();
                    return;
                }
                let bits = self.config.settings.bindings.key(code);
                if pressed {
                    self.held.press(bits);
                } else {
                    self.held.release(bits);
                }
                if pressed && !event.repeat && opens_menu(code, bits, self.held.bits()) {
                    self.open_menu();
                    if self.menu.is_some() {
                        return;
                    }
                }
                self.publish_input();
            }
            WindowEvent::DroppedFile(folder) => self.setup_offer(folder),
            WindowEvent::RedrawRequested => {
                let splash = self.splash_shown();
                self.redraw = match (&mut self.graphics, &self.scene) {
                    (Some(g), Some(scene)) => {
                        g.draw(scene, self.menu.as_ref().map(|(_, picture)| picture))
                    }
                    // Nothing from the game yet: its logo, on an empty scene.
                    (Some(g), None) if splash => {
                        let empty = Frame::Scene(PreparedScene {
                            draws: Vec::new(),
                            textures: Vec::new(),
                        });
                        g.draw(&empty, Some(&self.splash))
                    }
                    _ => false,
                };
                // Only a picture that was handed to the surface counts; one that could not be (hidden window, no
                // surface) stays fresh for the draw that succeeds.
                // A redraw of a picture already shown (a resize) is not a new picture.
                if self.graphics.as_ref().is_some_and(|g| g.presented)
                    && std::mem::take(&mut self.fresh)
                {
                    if let Some(c) = &mut self.cadence {
                        c.shown(Instant::now());
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.config.quit.load(Ordering::Relaxed) {
            event_loop.exit();
            return;
        }
        self.poll_pad(event_loop);
        self.claim_home_button();
        if self.setup_decrypted() {
            event_loop.exit();
            return;
        }
        if self.graphics.is_some() && self.splash_shown() {
            self.advance_rise(Instant::now());
        }
        if let Some(scene) = self.config.mailbox.lock().expect("scene mailbox").take() {
            self.scene = Some(scene);
            self.redraw = true;
            self.fresh = true;
        }
        // A requested picture of the window waits for its time with nothing else to draw: wake it up for that.
        let shot_due =
            self.scene.is_some() && self.graphics.as_ref().is_some_and(Graphics::shot_due);
        if self.redraw || shot_due {
            if let Some(g) = &self.graphics {
                g.window.request_redraw();
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + POLL));
    }
}

/// Opens the window and runs it until it is closed (or the emulator stops).
/// Runs the window until it closes; true when the user asked for the game to start again.
pub fn run(config: Config) -> Result<bool, String> {
    let event_loop = EventLoop::new().map_err(|e| format!("cannot start the event loop: {e}"))?;
    let mut app = App::new(config);
    match gilrs::Gilrs::new() {
        Ok(devices) => {
            for (_, controller) in devices.gamepads() {
                eprintln!("-- controller: {}", controller.name());
            }
            app.devices = Some(devices);
            // Those already connected may send no event of their own.
            app.draw_connected_controller(None);
        }
        Err(e) => eprintln!("-- no controllers: {e}"),
    }
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("the event loop failed: {e}"))?;
    app.failure.map_or(Ok(app.restart), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The console's button a key stands for, with the keys as they come.
    fn button_for(key: KeyCode) -> u32 {
        crate::bindings::Bindings::default().key(key)
    }

    fn opens(key: KeyCode, held: u32) -> bool {
        opens_menu(key, button_for(key), held)
    }

    #[test]
    fn f1_or_start_and_select_together_open_the_menu() {
        let mut held = Held::default();
        assert!(opens(KeyCode::F1, held.bits()));
        held.press(button_for(KeyCode::Enter));
        assert!(!opens(KeyCode::Enter, held.bits()));
        held.press(button_for(KeyCode::ShiftRight));
        assert!(opens(KeyCode::ShiftRight, held.bits()));
        // Another key pressed while both are held does not open it again.
        assert!(!opens(KeyCode::KeyX, held.bits()));
    }

    #[test]
    fn a_key_held_down_moves_through_the_menu_but_does_not_act_again() {
        for key in [KeyCode::ArrowDown, KeyCode::ArrowLeft] {
            assert!(counts(key, true));
        }
        // Holding Escape to leave the menu must not go on to quit the game, nor F1 close what it opened.
        for key in [KeyCode::Escape, KeyCode::F1, KeyCode::KeyX] {
            assert!(!counts(key, true));
            assert!(counts(key, false));
        }
    }

    /// An app with no window yet, and the flag that pauses the game.
    fn app() -> Option<(App, Arc<AtomicBool>)> {
        let font =
            ab_glyph::FontVec::try_from_vec(std::fs::read(crate::SYSTEM_SERIF).ok()?).ok()?;
        let paused = Arc::new(AtomicBool::new(false));
        let app = App::new(Config {
            shot: None,
            scale: 1,
            settings: Settings::default(),
            saved: Settings::default(),
            settings_file: None,
            menu: Menu::default(),
            menu_font: Some(font),
            controls: Controls {
                translation: None,
                live: Arc::default(),
                sticks: Arc::default(),
                paused: paused.clone(),
                volume: Arc::default(),
            },
            quit: Arc::default(),
            mailbox: Arc::default(),
            gpu: std::sync::mpsc::channel().0,
            first_run: false,
        });
        Some((app, paused))
    }

    #[test]
    fn the_menu_opens_only_when_there_is_a_picture_to_show_it_over() {
        let Some((mut app, paused)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        app.open_menu();
        assert!(app.menu.is_none() && !paused.load(Ordering::Relaxed));
        app.scene = Some(Frame::Scene(PreparedScene {
            draws: Vec::new(),
            textures: Vec::new(),
        }));
        app.open_menu();
        assert!(app.menu.is_some() && paused.load(Ordering::Relaxed));
        app.close_menu();
        assert!(app.menu.is_none() && !paused.load(Ordering::Relaxed));
        // A language left for a later start is not asked about again.
        app.config.settings.language = crate::menu::Language::Spanish;
        app.open_menu();
        let (menu, _) = app.menu.as_mut().expect("the menu");
        assert_eq!(
            menu.press(Press::Back, &mut app.config.settings),
            Outcome::Close
        );
    }

    #[test]
    fn the_game_is_not_restarted_unless_the_choice_was_saved() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        // A directory where the file goes: it cannot be written.
        let dir = std::env::temp_dir().join(format!("muramasa-restart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        app.config.settings_file = Some(dir.clone());
        assert!(!app.save_for_restart());
        assert!(!app.restart);
        app.config.settings_file = Some(dir.join("settings.txt"));
        assert!(app.save_for_restart());
        assert!(app.restart);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn showing_a_picture(app: &mut App) {
        app.scene = Some(Frame::Scene(PreparedScene {
            draws: Vec::new(),
            textures: Vec::new(),
        }));
    }

    #[test]
    fn the_controller_s_buttons_reach_the_game_together_with_the_keyboard_s() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let live = app.config.controls.live.clone();
        app.held.press(button_for(KeyCode::KeyX));
        assert_eq!(app.pad_button(0, Button::DPadUp, true), None);
        assert_eq!(live.load(Ordering::Relaxed), button::CROSS | button::UP);
        app.pad_button(0, Button::DPadUp, false);
        assert_eq!(live.load(Ordering::Relaxed), button::CROSS);
        app.pad_stick(0, Axis::LeftStickX, -1.0);
        let sticks = app.config.controls.sticks.load(Ordering::Relaxed);
        assert_eq!(sticks.to_le_bytes(), [0, 0x80, 0x80, 0x80]);
    }

    /// The menu open on its controls screen, with the first action (Cross) waiting for its new button.
    fn waiting_for_a_button(app: &mut App) {
        showing_a_picture(app);
        app.open_menu();
        let (menu, _) = app.menu.as_mut().expect("the menu");
        while menu.selected() != crate::menu::Row::Controls {
            menu.press(Press::Down, &mut app.config.settings);
        }
        menu.press(Press::Confirm, &mut app.config.settings);
        menu.press(Press::Confirm, &mut app.config.settings);
    }

    /// Hands an Xbox controller's snapshot to the player and returns the menu's presses it caused.
    fn feed(app: &mut App, snapshot: Snapshot) -> Vec<Press> {
        let mut presses = Vec::new();
        app.native_pad(snapshot, &mut |_, press| presses.push(press));
        presses
    }

    fn holding(identity: usize, held: &[Button]) -> Snapshot {
        Snapshot {
            identity,
            held: held.to_vec(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn a_game_folder_offered_is_kept_and_the_player_starts_again() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir = std::env::temp_dir().join(format!("muramasa-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        crate::install::make_game(&game);
        app.config.settings_file = Some(dir.join("data").join("settings.txt"));
        app.setup = Some(crate::setup::Setup::default());
        assert!(!app.setup_start(), "nothing offered yet");
        let nothing = dir.join("nothing");
        std::fs::create_dir_all(&nothing).unwrap();
        app.setup_offer(nothing);
        assert!(
            !app.setup_start(),
            "a folder that is not the game is not kept"
        );
        assert!(!app.restart);
        app.setup_offer(game.clone());
        assert!(app.setup_start());
        assert!(app.restart);
        let kept = app.config.settings_file.as_ref().unwrap();
        assert_eq!(
            crate::setup::remembered(kept).map(|g| g.eboot),
            Some(game.join("patch0/eboot.bin.elf"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_game_moves_into_the_app_and_is_kept_there() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir = std::env::temp_dir().join(format!("muramasa-window-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        crate::install::make_game(&game);
        let inside = dir.join("App.app/Contents/Resources/game");
        std::fs::create_dir_all(dir.join("data")).unwrap();
        app.config.settings_file = Some(dir.join("data").join("settings.txt"));
        app.bundle_game = Some(inside.clone());
        app.setup = Some(crate::setup::Setup::default());
        assert!(!app.setup_move(), "nothing offered yet");
        app.setup_offer(game.clone());
        assert!(app.setup_move());
        assert_eq!(
            app.setup_confirm(),
            Some(false),
            "Enter keeps nothing while it moves"
        );
        assert!(!app.setup_move(), "not twice");
        let mut kept = false;
        for _ in 0..200 {
            if app.setup_decrypted() {
                kept = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(kept, "the game inside the app is kept");
        assert!(app.restart);
        assert!(!game.exists(), "the original is gone");
        let file = app.config.settings_file.as_ref().unwrap();
        assert_eq!(
            crate::setup::remembered(file).map(|g| g.eboot),
            Some(inside.join("patch0/eboot.bin.elf"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_spanish_translation_is_installed_from_the_patch_and_the_game_starts_after_it() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir =
            std::env::temp_dir().join(format!("muramasa-window-spanish-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        crate::install::make_game(&game);
        let update = game.join("patch0/NinPriPatch.cpk");
        let original: Vec<u8> = (0..20_000u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 24) as u8)
            .collect();
        std::fs::write(&update, &original).unwrap();
        let mut spanish = original.clone();
        spanish[50..60].copy_from_slice(b"traducido!");
        let patch = provision::translation::make_patch(&dir, &original, &spanish);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        app.config.settings_file = Some(dir.join("data").join("settings.txt"));
        app.setup = Some(crate::setup::Setup::default());
        app.setup_offer(game.clone());
        assert!(
            app.setup.as_ref().unwrap().to_translate().is_some(),
            "offered when it is not installed"
        );
        assert!(app.setup_translate(patch));
        assert!(
            app.setup.as_ref().unwrap().working(),
            "Enter does nothing meanwhile"
        );
        assert_eq!(app.setup_confirm(), Some(false));
        let mut started = true;
        for _ in 0..200 {
            started = app.setup_decrypted();
            if app.decrypting.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(!started, "the player is told first, then starts");
        let installed = dir.join("data/lang/es/NinPriPatch.cpk");
        assert_eq!(std::fs::read(&installed).unwrap(), spanish);
        assert_eq!(
            std::fs::read(&update).unwrap(),
            original,
            "the game's own file is untouched"
        );
        let setup = app.setup.as_ref().unwrap();
        let note = setup.note().expect("the install is said");
        assert!(
            note.contains("Spanish installed") && note.contains("F1"),
            "{note}"
        );
        let credit = setup
            .about_the_folder()
            .into_iter()
            .map(|(_, line)| line)
            .find(|line| line.contains("Muramasa Team"))
            .expect("the team's credit stays on the screen");
        assert!(
            credit.contains("FluffyRacoon") && credit.contains("Darkshadow3582"),
            "{credit}"
        );
        assert!(setup.to_translate().is_none(), "not offered again");
        assert_eq!(setup.offered_folder(), Some(game.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_translation_finished_for_a_game_no_longer_offered_still_hides_the_offer() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir =
            std::env::temp_dir().join(format!("muramasa-window-stale-es-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (a, b) = (dir.join("a"), dir.join("b"));
        for g in [&a, &b] {
            crate::install::make_game(g);
        }
        let original: Vec<u8> = (0..20_000u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 24) as u8)
            .collect();
        std::fs::write(a.join("patch0/NinPriPatch.cpk"), &original).unwrap();
        let patch = provision::translation::make_patch(&dir, &original, &original);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        app.config.settings_file = Some(dir.join("data").join("settings.txt"));
        app.setup = Some(crate::setup::Setup::default());
        app.setup_offer(a);
        assert!(app.setup_translate(patch));
        app.setup_offer(b);
        for _ in 0..200 {
            assert!(!app.setup_decrypted(), "the answer was for the other game");
            if app.decrypting.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(
            dir.join("data/lang/es/NinPriPatch.cpk").is_file(),
            "it was installed"
        );
        assert!(
            app.setup.as_ref().unwrap().to_translate().is_none(),
            "so it is not offered again for the game now shown"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_that_is_not_the_patch_is_shown_as_a_failure_and_changes_nothing() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir =
            std::env::temp_dir().join(format!("muramasa-window-nopatch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        crate::install::make_game(&game);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        app.config.settings_file = Some(dir.join("data").join("settings.txt"));
        app.setup = Some(crate::setup::Setup::default());
        app.setup_offer(game);
        assert!(app.setup_translate(dir.join("not-a-patch")));
        for _ in 0..200 {
            assert!(!app.setup_decrypted());
            if app.decrypting.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let setup = app.setup.as_ref().unwrap();
        assert!(setup
            .failure()
            .is_some_and(|f| f.contains("The translation was not installed")));
        assert!(!dir.join("data/lang").exists());
        assert!(setup.to_translate().is_some(), "it can be tried again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_move_that_leaves_the_original_is_said_before_the_game_starts() {
        use std::os::unix::fs::PermissionsExt;
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir = std::env::temp_dir().join(format!("muramasa-window-note-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let holder = dir.join("holder");
        let game = holder.join("game");
        crate::install::make_game(&game);
        std::fs::set_permissions(&holder, std::fs::Permissions::from_mode(0o555)).unwrap();
        let inside = dir.join("App.app/Contents/Resources/game");
        std::fs::create_dir_all(dir.join("data")).unwrap();
        app.config.settings_file = Some(dir.join("data").join("settings.txt"));
        app.bundle_game = Some(inside.clone());
        app.setup = Some(crate::setup::Setup::default());
        app.setup_offer(game);
        assert!(app.setup_move());
        let mut started = false;
        for _ in 0..200 {
            started = app.setup_decrypted();
            if app.decrypting.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        std::fs::set_permissions(&holder, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!started && !app.restart, "it waits for the player");
        let setup = app.setup.as_ref().unwrap();
        assert!(setup
            .note()
            .is_some_and(|n| n.contains("could not be removed")));
        assert_eq!(setup.offered_folder(), Some(inside.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_answer_for_a_folder_no_longer_offered_is_dropped() {
        use std::os::unix::fs::PermissionsExt;
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir =
            std::env::temp_dir().join(format!("muramasa-window-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let model = dir.join("model");
        crate::install::make_game(&model);
        let console = dir.join("console");
        std::fs::create_dir_all(console.join("app/PCSE00240/sce_pfs")).unwrap();
        let tool = dir.join("tool.sh");
        std::fs::write(
            &tool,
            format!(
                "#!/bin/sh\nsleep 0.3\ncp -R '{}'/. \"$2\"\n",
                model.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(
            dir.join("data/decrypt.txt"),
            format!("{}\n", tool.display()),
        )
        .unwrap();
        app.config.settings_file = Some(dir.join("data").join("settings.txt"));
        app.decrypt_env = None;
        app.setup = Some(crate::setup::Setup::default());
        app.setup_offer(console);
        assert_eq!(app.setup_confirm(), Some(false));
        let other = dir.join("other");
        crate::install::make_game(&other);
        app.setup_offer(other.clone());
        for _ in 0..200 {
            assert!(
                !app.setup_decrypted(),
                "the old answer must not start anything"
            );
            if app.decrypting.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(app.decrypting.is_none(), "the answer arrived");
        assert!(
            !app.setup.as_ref().unwrap().working(),
            "the screen no longer says it works"
        );
        assert!(!app.restart);
        assert_eq!(
            app.setup.as_ref().unwrap().offered_folder(),
            Some(other.as_path())
        );
        let file = app.config.settings_file.as_ref().unwrap();
        assert!(crate::setup::remembered(file).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_console_folder_is_decrypted_by_the_tool_and_kept() {
        use std::os::unix::fs::PermissionsExt;
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir =
            std::env::temp_dir().join(format!("muramasa-window-decrypt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let model = dir.join("model");
        crate::install::make_game(&model);
        let console = dir.join("console");
        std::fs::create_dir_all(console.join("app/PCSE00240/sce_pfs")).unwrap();
        let tool = dir.join("tool.sh");
        std::fs::write(
            &tool,
            format!("#!/bin/sh\ncp -R '{}'/. \"$2\"\n", model.display()),
        )
        .unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(
            dir.join("data/decrypt.txt"),
            format!("{}\n", tool.display()),
        )
        .unwrap();
        app.config.settings_file = Some(dir.join("data").join("settings.txt"));
        app.decrypt_env = None;
        app.setup = Some(crate::setup::Setup::default());
        assert_eq!(app.setup_confirm(), None, "nothing offered yet");
        app.setup_offer(console);
        assert_eq!(app.setup_confirm(), Some(false), "Enter starts the tool");
        assert_eq!(
            app.setup_confirm(),
            Some(false),
            "and does not open the chooser while it runs"
        );
        let mut kept = false;
        for _ in 0..200 {
            if app.setup_decrypted() {
                kept = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(kept, "the decrypted game is kept");
        assert!(app.restart);
        let file = app.config.settings_file.as_ref().unwrap();
        assert_eq!(
            crate::setup::remembered(file).map(|g| g.eboot),
            Some(dir.join("data/game/patch0/eboot.bin.elf"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_logo_of_the_first_screen_rises_with_time_and_asks_for_each_picture() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        app.setup = Some(crate::setup::Setup::default());
        app.risen = 0.0;
        let start = Instant::now();
        app.advance_rise(start);
        assert_eq!(app.risen, 0.0, "it waits in the middle first");
        assert!(!app.redraw);
        app.advance_rise(start + Duration::from_millis(1400));
        assert!(0.0 < app.risen && app.risen < 1.0);
        assert!(app.redraw, "a new picture is asked for");
        app.redraw = false;
        app.advance_rise(start + Duration::from_secs(30));
        assert_eq!(app.risen, 1.0);
        assert!(app.redraw);
        app.redraw = false;
        app.advance_rise(start + Duration::from_secs(31));
        assert!(!app.redraw, "at rest nothing is redrawn");
    }

    #[test]
    fn a_folder_is_kept_even_when_there_is_no_font_to_write_it_with() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        app.config.menu_font = None;
        app.setup = Some(crate::setup::Setup::default());
        let dir = std::env::temp_dir().join(format!("muramasa-nofont-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::install::make_game(&dir);
        app.setup_offer(dir.clone());
        assert!(app.setup.as_ref().unwrap().game().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn when_the_folder_cannot_be_kept_the_screen_says_so_and_a_retry_works() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir = std::env::temp_dir().join(format!("muramasa-unkept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        crate::install::make_game(&game);
        // A file where the settings folder should be: nothing can be kept.
        std::fs::write(dir.join("blocked"), b"x").unwrap();
        app.config.settings_file = Some(dir.join("blocked").join("settings.txt"));
        app.setup = Some(crate::setup::Setup::default());
        app.setup_offer(game);
        app.redraw = false;
        assert!(!app.setup_start());
        assert!(app.setup.as_ref().unwrap().failure().is_some(), "said");
        assert!(app.redraw, "and shown");
        app.config.settings_file = Some(dir.join("data").join("settings.txt"));
        assert!(app.setup_start(), "the retry works");
        assert!(app.setup.as_ref().unwrap().failure().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_logo_is_shown_until_the_game_has_a_picture_of_its_own() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        assert!(app.splash_shown());
        showing_a_picture(&mut app);
        assert!(!app.splash_shown());
    }

    #[test]
    fn an_xbox_controller_read_natively_plays_and_works_the_menu() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        showing_a_picture(&mut app);
        app.focused = true;
        // A is Cross for the game.
        feed(&mut app, holding(7, &[Button::South]));
        assert_eq!(
            app.config.controls.live.load(Ordering::Relaxed),
            button::CROSS
        );
        feed(&mut app, holding(7, &[]));
        assert_eq!(app.config.controls.live.load(Ordering::Relaxed), 0);
        // Menu and View together open the menu, which the d-pad then walks.
        feed(&mut app, holding(7, &[Button::Start]));
        feed(&mut app, holding(7, &[Button::Start, Button::Select]));
        assert!(app.menu.is_some());
        assert_eq!(app.menu.as_ref().unwrap().0.controller, Controller::Xbox);
        feed(&mut app, holding(7, &[]));
        let presses = feed(&mut app, holding(7, &[Button::DPadDown]));
        assert_eq!(presses, [Press::Down]);
    }

    #[test]
    fn the_xbox_button_opens_the_menu() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        showing_a_picture(&mut app);
        app.focused = true;
        feed(&mut app, holding(7, &[Button::Mode]));
        assert!(app.menu.is_some());
    }

    #[test]
    fn a_controller_unplugged_does_not_press_for_the_one_that_stays() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        showing_a_picture(&mut app);
        app.focused = true;
        app.open_menu();
        // Controller 2 is holding the d-pad down, which has already moved the menu once.
        feed(&mut app, holding(1, &[]));
        assert_eq!(
            feed(&mut app, holding(2, &[Button::DPadDown])),
            [Press::Down]
        );
        // Controller 1 is unplugged: 2 is first in the system's list now, and still holding.
        app.forget_gone_natives(&[2]);
        assert_eq!(feed(&mut app, holding(2, &[Button::DPadDown])), []);
        assert_eq!(app.natives.len(), 1);
    }

    #[test]
    fn two_presses_in_one_reading_each_see_the_menu_the_one_before_left() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        showing_a_picture(&mut app);
        app.focused = true;
        app.open_menu();
        let (menu, _) = app.menu.as_mut().expect("the menu");
        while menu.selected() != crate::menu::Row::Controls {
            menu.press(Press::Down, &mut app.config.settings);
        }
        menu.press(Press::Confirm, &mut app.config.settings);
        // A and B together while a controls row is selected: A starts the wait, and B is then a button for it.
        let mut handed = Vec::new();
        app.native_pad(
            holding(7, &[Button::South, Button::East]),
            &mut |app, press| {
                let (menu, _) = app.menu.as_mut().expect("the menu");
                menu.press(press, &mut app.config.settings);
                handed.push(press);
            },
        );
        assert_eq!(handed, [Press::Confirm]);
        let menu = &app.menu.as_ref().expect("still open").0;
        assert!(menu.waiting() && menu.mapping().is_some());
    }

    #[test]
    fn options_and_share_open_the_menu_however_they_are_mapped() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        showing_a_picture(&mut app);
        let start = crate::bindings::ACTIONS
            .iter()
            .position(|(_, name, _)| *name == "start")
            .unwrap();
        assert!(app
            .config
            .settings
            .bindings
            .bind_pad(start, Button::RightThumb));
        app.pad_button(0, Button::Start, true);
        assert!(app.menu.is_none());
        app.pad_button(0, Button::Select, true);
        assert!(app.menu.is_some());
    }

    #[test]
    fn options_and_share_stop_the_wait_for_a_button() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        waiting_for_a_button(&mut app);
        let before = app.config.settings;
        app.pad_button(0, Button::Start, true);
        app.pad_button(0, Button::Select, true);
        app.pad_button(0, Button::Select, false);
        app.pad_button(0, Button::Start, false);
        assert!(!app.menu.as_ref().expect("still open").0.waiting());
        assert_eq!(app.config.settings, before);
    }

    #[test]
    fn a_save_that_fails_keeps_the_old_file_and_the_menu_says_so() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir = std::env::temp_dir().join(format!("muramasa-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.txt");
        std::fs::write(&file, "volume=3\n").unwrap();
        // A folder where the new file would be written first.
        let aside = dir.join(format!("settings.txt.{}.new", std::process::id()));
        std::fs::create_dir_all(&aside).unwrap();
        app.config.settings_file = Some(file.clone());
        showing_a_picture(&mut app);
        app.open_menu();
        app.apply_settings();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "volume=3\n");
        assert!(app.menu.as_ref().unwrap().0.is_unsaved());
        // Closing the menu does not make the change saved.
        app.close_menu();
        app.open_menu();
        assert!(app.menu.as_ref().unwrap().0.is_unsaved());
        std::fs::remove_dir_all(&aside).unwrap();
        app.apply_settings();
        assert!(!app.menu.as_ref().unwrap().0.is_unsaved());
        assert_ne!(std::fs::read_to_string(&file).unwrap(), "volume=3\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saving_leaves_the_other_files_beside_the_settings_alone() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        let dir = std::env::temp_dir().join(format!("muramasa-beside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.tmp"), "not ours").unwrap();
        app.config.settings_file = Some(dir.join("settings.txt"));
        app.save().unwrap();
        let beside = std::fs::read_to_string(dir.join("settings.tmp")).unwrap();
        assert_eq!(beside, "not ours");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_button_held_from_a_cancelled_wait_does_not_answer_the_next_one() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        waiting_for_a_button(&mut app);
        let before = app.config.settings;
        app.pad_button(0, Button::West, true);
        app.capture(|menu, settings| menu.capture_key(KeyCode::Escape, settings));
        let (menu, _) = app.menu.as_mut().expect("still open");
        menu.press(Press::Down, &mut app.config.settings);
        menu.press(Press::Confirm, &mut app.config.settings);
        app.pad_button(0, Button::West, false);
        assert!(app.menu.as_ref().expect("still open").0.waiting());
        assert_eq!(app.config.settings, before);
    }

    #[test]
    fn the_controller_in_use_is_the_one_the_menu_draws_even_while_open() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        showing_a_picture(&mut app);
        app.show_controller(Controller::Xbox);
        app.open_menu();
        assert_eq!(app.menu.as_ref().unwrap().0.controller, Controller::Xbox);
        app.show_controller(Controller::PlayStation);
        let drawn = app.menu.as_ref().unwrap().0.controller;
        assert_eq!(drawn, Controller::PlayStation);
    }

    #[test]
    fn a_button_mapped_in_the_menu_is_what_the_game_gets_afterwards() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        showing_a_picture(&mut app);
        app.open_menu();
        let (menu, _) = app.menu.as_mut().expect("the menu");
        while menu.selected() != crate::menu::Row::Controls {
            menu.press(Press::Down, &mut app.config.settings);
        }
        // Into the screen, and the first action (Cross) waits for its new button.
        menu.press(Press::Confirm, &mut app.config.settings);
        menu.press(Press::Confirm, &mut app.config.settings);
        assert_eq!(app.pad_button(0, Button::RightThumb, true), None);
        app.pad_button(0, Button::RightThumb, false);
        assert!(!app.menu.as_ref().expect("still open").0.waiting());
        app.close_menu();
        app.pad_button(0, Button::RightThumb, true);
        let live = app.config.controls.live.load(Ordering::Relaxed);
        assert_eq!(live, button::CROSS);
    }

    #[test]
    fn a_stick_moved_in_the_menu_hands_the_game_nothing() {
        let Some((mut app, _)) = app() else {
            eprintln!("skipped: no system font");
            return;
        };
        showing_a_picture(&mut app);
        app.pad_button(0, Button::Mode, true);
        app.pad_button(0, Button::DPadDown, true);
        app.pad_stick(0, Axis::LeftStickX, 1.0);
        let controls = &app.config.controls;
        assert_eq!(controls.live.load(Ordering::Relaxed), 0);
        assert_eq!(controls.sticks.load(Ordering::Relaxed), 0x8080_8080);
        // Back in the game, the stick is where it was left.
        app.close_menu();
        let sticks = app.config.controls.sticks.load(Ordering::Relaxed);
        assert_eq!(sticks.to_le_bytes(), [255, 0x80, 0x80, 0x80]);
    }

    #[test]
    fn the_controller_opens_the_menu_and_then_works_it_without_the_game_seeing() {
        for combo in [&[Button::Mode][..], &[Button::Start, Button::Select]] {
            let Some((mut app, paused)) = app() else {
                eprintln!("skipped: no system font");
                return;
            };
            showing_a_picture(&mut app);
            for pad in combo {
                app.pad_button(0, *pad, true);
            }
            assert!(app.menu.is_some() && paused.load(Ordering::Relaxed));
            assert_eq!(app.pad_button(0, Button::DPadDown, true), Some(Press::Down));
            // Letting go asks nothing, and the game gets none of it.
            assert_eq!(app.pad_button(0, Button::DPadDown, false), None);
            assert_eq!(app.config.controls.live.load(Ordering::Relaxed), 0);
        }
    }

    #[test]
    fn a_chosen_resolution_is_kept_whatever_the_window_s_size() {
        assert_eq!(buffer_scale(MATCH_WINDOW, 3840, 8), 4);
        assert_eq!(buffer_scale(MATCH_WINDOW, 3841, 8), 5);
        assert_eq!(buffer_scale(2, 3840, 8), 2);
        assert_eq!(buffer_scale(6, 960, 8), 6);
        assert_eq!(buffer_scale(8, 960, 4), 4);
    }

    #[test]
    fn escape_goes_back_in_the_menu() {
        assert_eq!(press_for(KeyCode::Escape), Some(Press::Back));
        assert_eq!(press_for(KeyCode::KeyX), Some(Press::Confirm));
        assert_eq!(press_for(KeyCode::KeyA), None);
    }

    #[test]
    fn a_gap_of_n_refreshes_is_counted_under_n() {
        let start = Instant::now();
        let mut c = Cadence::default();
        // Pictures handed over 33 ms, 17 ms, 50 ms and 100 ms after the previous one: two, one, three, four or more.
        let mut at = start;
        c.shown(at);
        for ms in [33, 17, 50, 100] {
            at += Duration::from_millis(ms);
            c.shown(at);
        }
        assert_eq!(c.counts, [1, 1, 1, 1]);
    }

    #[test]
    fn keys_stand_for_the_buttons_they_always_did() {
        assert_eq!(button_for(KeyCode::Enter), button::START);
        assert_eq!(button_for(KeyCode::ShiftRight), button::SELECT);
        assert_eq!(button_for(KeyCode::KeyX), button::CROSS);
        assert_eq!(button_for(KeyCode::KeyL), button::STICK_RIGHT);
        assert_eq!(button_for(KeyCode::ArrowLeft), button::LEFT);
        assert_eq!(button_for(KeyCode::F1), 0);
    }

    #[test]
    fn held_keys_combine_and_release_one_by_one() {
        let mut held = Held::default();
        held.press(button_for(KeyCode::KeyX));
        held.press(button_for(KeyCode::ArrowLeft));
        assert_eq!(held.bits(), button::CROSS | button::LEFT);
        held.release(button_for(KeyCode::KeyX));
        assert_eq!(held.bits(), button::LEFT);
        // A key that is not a button changes nothing.
        held.press(button_for(KeyCode::F1));
        held.release(button_for(KeyCode::F1));
        assert_eq!(held.bits(), button::LEFT);
    }

    #[test]
    fn losing_the_focus_lets_go_of_everything() {
        let mut held = Held::default();
        held.press(button_for(KeyCode::KeyX));
        held.press(button_for(KeyCode::KeyI));
        held.clear();
        assert_eq!(held.bits(), 0);
    }
}
