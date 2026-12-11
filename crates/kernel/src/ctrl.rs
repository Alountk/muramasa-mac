//! `sceCtrl`: a controller with nothing pressed unless `Kernel::pad_script` holds buttons at that time. `sceCtrlReadBufferPositive` waits for the next vertical blank in
//! virtual time, the way the blocking call does on hardware; `sceCtrlPeekBufferPositive` answers at once.
//!
//! The structure layout and error codes come from the public vita-headers (`ctrl.h`); the choices the headers do
//! not state are listed in docs/SOURCES.md.
use crate::{Error, Kernel, Res, VBLANK_US};
use loader::Memory;

pub const SCE_CTRL_PEEK_BUFFER_POSITIVE: u32 = 0xa9c3_ced6;
pub const SCE_CTRL_READ_BUFFER_POSITIVE: u32 = 0x67e7_ab83;
pub const ERR_CTRL_INVALID_ARG: u32 = 0x8034_0001;

/// `sizeof(SceCtrlData)`: time stamp (8), buttons (4), four stick axes, twelve analogue buttons, four reserved bytes.
const DATA_SIZE: u32 = 0x20;
/// Up to 64 buffers can be requested.
const MAX_BUFFERS: u32 = 64;
/// A stick at rest reports the middle of its 0..=255 range.
const STICK_CENTRE: u8 = 0x80;

/// Button bits of `SceCtrlData::buttons` (vita-headers `ctrl.h`, `SceCtrlButtons`).
pub mod button {
    pub const SELECT: u32 = 0x1;
    pub const START: u32 = 0x8;
    pub const UP: u32 = 0x10;
    pub const RIGHT: u32 = 0x20;
    pub const DOWN: u32 = 0x40;
    pub const LEFT: u32 = 0x80;
    pub const L1: u32 = 0x400;
    pub const R1: u32 = 0x800;
    pub const TRIANGLE: u32 = 0x1000;
    pub const CIRCLE: u32 = 0x2000;
    pub const CROSS: u32 = 0x4000;
    pub const SQUARE: u32 = 0x8000;

    /// Not buttons of the console: bits the pad script and the live keys use to push the left stick. The kernel
    /// turns them into axis values and never reports them in `buttons`.
    pub const STICK_UP: u32 = 0x1000_0000;
    pub const STICK_DOWN: u32 = 0x2000_0000;
    pub const STICK_LEFT: u32 = 0x4000_0000;
    pub const STICK_RIGHT: u32 = 0x8000_0000;
    pub const STICKS: u32 = STICK_UP | STICK_DOWN | STICK_LEFT | STICK_RIGHT;
}

/// The axis value for a stick pushed towards `low`, towards `high`, both (they cancel) or neither.
fn axis(held: u32, low: u32, high: u32) -> u8 {
    match (held & low != 0, held & high != 0) {
        (true, false) => 0,
        (false, true) => 255,
        _ => STICK_CENTRE,
    }
}

/// Buttons held from `from_us` up to (not including) `until_us` of virtual time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadPress {
    pub from_us: u64,
    pub until_us: u64,
    pub buttons: u32,
}

/// The names a pad script gives the buttons, and the bits they stand for.
const BUTTON_NAMES: [(&str, u32); 16] = [
    ("start", button::START),
    ("select", button::SELECT),
    ("up", button::UP),
    ("down", button::DOWN),
    ("left", button::LEFT),
    ("right", button::RIGHT),
    ("cross", button::CROSS),
    ("circle", button::CIRCLE),
    ("square", button::SQUARE),
    ("triangle", button::TRIANGLE),
    ("l1", button::L1),
    ("r1", button::R1),
    ("stick_up", button::STICK_UP),
    ("stick_down", button::STICK_DOWN),
    ("stick_left", button::STICK_LEFT),
    ("stick_right", button::STICK_RIGHT),
];

/// Writes what a live source (the keyboard) holds, as a pad script that replays it: each read of the controller
/// notes the buttons that changed since the last one, and the file is rewritten whenever a press ends.
#[derive(Debug)]
pub struct PadRecorder {
    path: std::path::PathBuf,
    held: u32,
    since: [u64; 32],
    done: Vec<String>,
    written_us: u64,
    /// The last write failed: the file is behind what was sampled and is written again at the next read.
    dirty: bool,
    staged: u32,
}

impl PadRecorder {
    pub fn new(path: std::path::PathBuf) -> PadRecorder {
        PadRecorder {
            path,
            held: 0,
            since: [0; 32],
            done: Vec::new(),
            written_us: 0,
            dirty: false,
            staged: 0,
        }
    }

    /// Notes that `live` is what is held at `at_us` of virtual time. The file is rewritten when a press starts or
    /// ends, and every half second while one is held, so that a player that stops abruptly leaves the held
    /// buttons in it, up to the last read.
    fn note(&mut self, at_us: u64, live: u32) {
        let changed = self.held ^ live;
        let due = at_us >= self.written_us + REWRITE_US;
        // A held button is extended, and a write that failed is tried again, at most every half second.
        if changed == 0 && !((live != 0 || self.dirty) && due) {
            return;
        }
        for bit in 0..32 {
            let mask = 1u32 << bit;
            if changed & mask == 0 {
                continue;
            }
            if live & mask != 0 {
                self.since[bit] = at_us;
            } else if let Some(name) = name_of(mask) {
                self.done.push(press(name, self.since[bit], at_us));
            }
        }
        self.held = live;
        // After a failed write the transitions are kept in memory and published at the retry deadline.
        if self.dirty && !due {
            return;
        }
        self.written_us = at_us;
        let mut all = self.done.clone();
        for bit in 0..32 {
            let mask = 1u32 << bit;
            if live & mask != 0 {
                if let Some(name) = name_of(mask) {
                    all.push(press(name, self.since[bit], at_us + 1));
                }
            }
        }
        self.dirty = match self.publish(&all.join(",")) {
            Ok(()) => false,
            Err(e) => {
                eprintln!("pad record {}: {e}", self.path.display());
                true
            }
        };
    }

    /// Writes `text` to a file made for this write beside the destination (never one that exists) and renames it
    /// over the destination, so that an exit during the write leaves the previous file.
    fn publish(&mut self, text: &str) -> std::io::Result<()> {
        use std::io::Write;
        let name = self.path.file_name().unwrap_or_default().to_os_string();
        for _ in 0..1000 {
            self.staged += 1;
            let mut staging = name.clone();
            staging.push(format!(".{}.{}.part", std::process::id(), self.staged));
            let staging = self.path.with_file_name(staging);
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            // The captured controls are the player's own: not readable by other users whatever the umask.
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = match options.open(&staging) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            };
            let written = file
                .write_all(text.as_bytes())
                .and_then(|()| file.sync_all())
                .and_then(|()| std::fs::rename(&staging, &self.path));
            if written.is_err() {
                let _ = std::fs::remove_file(&staging);
            }
            return written;
        }
        Err(std::io::Error::other("no free staging name"))
    }
}

/// How long a held button goes before the recording is rewritten to extend it.
const REWRITE_US: u64 = 500_000;

fn name_of(mask: u32) -> Option<&'static str> {
    BUTTON_NAMES
        .iter()
        .find(|(_, bit)| *bit == mask)
        .map(|(name, _)| *name)
}

/// One press as the script writes it: whole microseconds, so that parsing gives back the same times.
fn press(name: &str, from_us: u64, until_us: u64) -> String {
    format!(
        "{name}@{}.{:06}-{}.{:06}",
        from_us / 1_000_000,
        from_us % 1_000_000,
        until_us / 1_000_000,
        until_us % 1_000_000
    )
}

/// Parses a pad script such as `left@66-66.3,cross@67-67.3`: a button name, `@`, then the seconds of virtual time it is
/// held from and until. Names: start select up down left right cross circle square triangle l1 r1 stick_up
/// stick_down stick_left stick_right.
pub fn parse_pad_script(spec: &str) -> Result<Vec<PadPress>, String> {
    let seconds = |s: &str| {
        s.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| (v * 1e6).round() as u64)
            .ok_or_else(|| format!("bad time `{s}`"))
    };
    spec.split(',')
        .filter(|item| !item.is_empty())
        .map(|item| {
            let (name, window) = item
                .split_once('@')
                .ok_or_else(|| format!("`{item}`: expected button@from-until"))?;
            let (from, until) = window
                .split_once('-')
                .ok_or_else(|| format!("`{item}`: expected button@from-until"))?;
            let buttons = BUTTON_NAMES
                .iter()
                .find(|(known, _)| *known == name)
                .map(|(_, bit)| *bit)
                .ok_or_else(|| format!("unknown button {name}"))?;
            Ok(PadPress {
                from_us: seconds(from)?,
                until_us: seconds(until)?,
                buttons,
            })
        })
        .collect()
}

impl Kernel {
    /// The buttons the script holds at virtual time `at_us`.
    fn scripted_buttons(&mut self, at_us: u64) -> u32 {
        let live = self
            .live_buttons
            .as_ref()
            .map_or(0, |b| b.load(std::sync::atomic::Ordering::Relaxed));
        if let Some(recorder) = &mut self.pad_record {
            recorder.note(at_us, live);
        }
        self.pad_script
            .iter()
            .filter(|p| (p.from_us..p.until_us).contains(&at_us))
            .fold(live, |all, p| all | p.buttons)
    }

    /// The `sceCtrl` reads; `None` when `nid` is not one of them.
    pub(crate) fn ctrl_call(
        &mut self,
        nid: u32,
        [port, data, count]: [u32; 3],
        memory: &mut Memory,
    ) -> Result<Option<Res>, Error> {
        if nid != SCE_CTRL_PEEK_BUFFER_POSITIVE && nid != SCE_CTRL_READ_BUFFER_POSITIVE {
            return Ok(None);
        }
        // Everything is checked before the first write, and before the caller waits.
        if port != 0 || count == 0 || count > MAX_BUFFERS {
            return Ok(Some(Res::Ret(ERR_CTRL_INVALID_ARG)));
        }
        memory
            .read(data, DATA_SIZE as usize)
            .map_err(Error::Memory)?;
        if nid == SCE_CTRL_READ_BUFFER_POSITIVE {
            // The controller is sampled at every vertical blank and each thread's read takes the samples it has not
            // taken yet: it answers at once when the latest blank's sample is new to the thread, and waits for the
            // next blank only when the thread read it already. (Waiting at every read made a game that waits for a
            // blank and then reads the pad spend two blanks on each step: half speed.) Readers do not take samples
            // from each other, so one that reads at every blank cannot starve another.
            let (thread, blank) = (self.cur_uid(), self.now_us() / VBLANK_US);
            if self.ctrl_read_blank.get(&thread) == Some(&blank) {
                self.finish_wait();
                return Ok(Some(self.wait_vblank()));
            }
            self.ctrl_read_blank.insert(thread, blank);
        }
        let mut buffer = [0u8; DATA_SIZE as usize];
        let now = self.now_us();
        buffer[..8].copy_from_slice(&now.to_le_bytes());
        let held = self.scripted_buttons(now);
        buffer[8..12].copy_from_slice(&(held & !button::STICKS).to_le_bytes());
        let sticks = self.live_sticks.as_ref().map_or([STICK_CENTRE; 4], |s| {
            s.load(std::sync::atomic::Ordering::Relaxed).to_le_bytes()
        });
        buffer[0xc..0x10].copy_from_slice(&sticks);
        // A key or the script pushing the left stick wins over the controller, axis by axis.
        for (at, low, high) in [
            (0xc, button::STICK_LEFT, button::STICK_RIGHT),
            (0xd, button::STICK_UP, button::STICK_DOWN),
        ] {
            if held & (low | high) != 0 {
                buffer[at] = axis(held, low, high);
            }
        }
        memory.write(data, &buffer).map_err(Error::Memory)?;
        // One buffer is a valid answer to a request for several.
        Ok(Some(Res::Ret(1)))
    }
}
