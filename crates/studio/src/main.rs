//! The texture studio: the game's own pictures (`--dump-textures`) with the zones the game draws, beside the player's
//! own versions, each of which can be put in use, switched off, undone or removed by itself. The game's pictures are
//! never written; nothing leaves the machine.
//!
//! `texture-studio [<folder of the dumped pictures>]` asks for the folder when none is named.
use ab_glyph::FontVec;
use paint::Art;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use studio::view::{self, Button, Hit, Layout, Scene};
use studio::{Sheet, State, Studio};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

const SYSTEM_SERIF: &str = "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf";

fn dialog(script: &str) -> Option<PathBuf> {
    let out = std::process::Command::new("osascript")
        .args(["-e", script])
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let text = text.trim_end_matches('\n');
    (out.status.success() && !text.is_empty()).then(|| PathBuf::from(text.trim_end_matches('/')))
}

struct App {
    font: FontVec,
    studio: Studio,
    dir: PathBuf,
    sheets: Vec<Sheet>,
    first: usize,
    selected: Option<usize>,
    original: Option<Art>,
    mine: Option<Art>,
    status: String,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    cursor: PhysicalPosition<f64>,
}

impl App {
    fn unit(&self) -> f32 {
        self.window
            .as_ref()
            .map_or(1.0, |w| w.scale_factor() as f32)
    }

    fn reload(&mut self) {
        match self.studio.sheets() {
            Ok(sheets) => self.sheets = sheets,
            Err(e) => self.status = e,
        }
        self.show();
    }

    /// Loads the pictures of the selected sheet.
    fn show(&mut self) {
        let sheet = self.selected.and_then(|i| self.sheets.get(i)).cloned();
        self.original = sheet
            .as_ref()
            .and_then(|s| studio::load(&self.studio.original(s)));
        self.mine = sheet
            .as_ref()
            .and_then(|s| self.studio.version(s))
            .and_then(|p| studio::load(&p));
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
        let scene = Scene {
            sheets: &self.sheets,
            first: self.first,
            selected: self.selected,
            original: self.original.as_ref(),
            mine: self.mine.as_ref(),
            can_undo: self
                .selected
                .and_then(|i| self.sheets.get(i))
                .is_some_and(|s| self.studio.previous(s).is_some()),
            status: &self.status,
        };
        let canvas = view::draw(
            &scene,
            &self.font,
            size.width as usize,
            size.height as usize,
            window.scale_factor() as f32,
        );
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };
        for (i, p) in canvas.rgba.chunks_exact(4).enumerate().take(buffer.len()) {
            buffer[i] = u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]);
        }
        let _ = buffer.present();
    }

    fn click(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let size = window.inner_size();
        let layout = Layout::new(size.width as usize, size.height as usize, self.unit());
        let hit = layout.hit(
            self.cursor.x as f32,
            self.cursor.y as f32,
            self.first,
            self.sheets.len(),
        );
        let sheet = self.selected.and_then(|i| self.sheets.get(i)).cloned();
        match (hit, sheet) {
            (Some(Hit::Row(i)), _) => {
                self.selected = Some(i);
                self.status.clear();
                self.show();
            }
            (Some(Hit::Button(Button::Choose)), Some(sheet)) => {
                let script = "POSIX path of (choose file with prompt \"Choose your picture for this one (PNG)\")";
                if let Some(file) = dialog(script) {
                    self.status = match self.studio.adopt(&sheet, &file) {
                        Ok(()) => "Yours is in use.".to_string(),
                        Err(e) => e,
                    };
                    self.reload();
                }
            }
            (Some(Hit::Button(Button::Toggle)), Some(sheet)) => {
                let done = match sheet.state {
                    State::Mine => self
                        .studio
                        .switch_off(&sheet)
                        .map(|()| "Switched off: the game's picture is used."),
                    State::Off => self.studio.switch_on(&sheet).map(|()| "Switched on."),
                    State::Original => Err("There is no picture of yours here.".to_string()),
                };
                self.status = done.map_or_else(|e| e, str::to_string);
                self.reload();
            }
            (Some(Hit::Button(Button::Undo)), Some(sheet)) => {
                self.status = self
                    .studio
                    .undo(&sheet)
                    .map_or_else(|e| e, |()| "Undone.".to_string());
                self.reload();
            }
            (Some(Hit::Button(Button::Remove)), Some(sheet)) => {
                self.status = self
                    .studio
                    .remove(&sheet)
                    .map_or_else(|e| e, |()| "Taken out. Undo brings it back.".to_string());
                self.reload();
            }
            (Some(Hit::Button(Button::Pack)), _) => {
                let out = self.dir.join("studio-pack.muratex");
                self.status = match self.studio.build(&out) {
                    Ok(n) => format!(
                        "{n} pictures in {} (use it with --texture-pack).",
                        out.display()
                    ),
                    Err(e) => e,
                };
            }
            _ => {}
        }
        self.redraw();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Muramasa texture studio")
            .with_inner_size(LogicalSize::new(1100.0, 700.0));
        let Ok(window) = event_loop.create_window(attributes) else {
            event_loop.exit();
            return;
        };
        let window = Rc::new(window);
        let Ok(context) = softbuffer::Context::new(window.clone()) else {
            event_loop.exit();
            return;
        };
        self.surface = softbuffer::Surface::new(&context, window.clone()).ok();
        self.window = Some(window);
        self.redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        event_loop.set_control_flow(ControlFlow::Wait);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => {
                self.redraw();
            }
            WindowEvent::CursorMoved { position, .. } => self.cursor = position,
            WindowEvent::MouseWheel { delta, .. } => {
                let rows = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y as i64,
                    MouseScrollDelta::PixelDelta(p) => -(p.y / 20.0) as i64,
                };
                let last = self.sheets.len().saturating_sub(1) as i64;
                self.first = (self.first as i64 + rows).clamp(0, last) as usize;
                self.redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => self.click(),
            _ => {}
        }
    }
}

fn main() {
    let dir = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| {
            studio::kept_dump(
                std::env::var_os("RECOMPLAUNCHER_DATA"),
                std::env::var_os("HOME"),
            )
        })
        .or_else(|| dialog("POSIX path of (choose folder with prompt \"Choose the folder of your dumped pictures\")"));
    let Some(dir) = dir else { return };
    let Some(font) = std::fs::read(SYSTEM_SERIF)
        .ok()
        .and_then(|b| FontVec::try_from_vec(b).ok())
    else {
        eprintln!("-- the studio needs the font at {SYSTEM_SERIF}");
        std::process::exit(2);
    };
    let studio = Studio::open(&dir);
    let sheets = match studio.sheets() {
        Ok(sheets) => sheets,
        Err(e) => {
            eprintln!("-- {e}");
            std::process::exit(2);
        }
    };
    let status = if sheets.is_empty() {
        "No pictures here: play with --dump-textures=<this folder> first.".to_string()
    } else {
        format!("{} pictures.", sheets.len())
    };
    let mut app = App {
        font,
        studio,
        dir,
        sheets,
        first: 0,
        selected: None,
        original: None,
        mine: None,
        status,
        window: None,
        surface: None,
        cursor: PhysicalPosition::new(0.0, 0.0),
    };
    let event_loop = EventLoop::new().expect("an event loop");
    event_loop.run_app(&mut app).expect("the event loop");
}
