//! `sceCtrl`: a controller with nothing pressed unless `Kernel::pad_script` holds buttons at that time. `sceCtrlReadBufferPositive` waits for the next vertical blank in
//! virtual time, the way the blocking call does on hardware; `sceCtrlPeekBufferPositive` answers at once.
//!
//! The structure layout and error codes come from the public vita-headers (`ctrl.h`); the choices the headers do
//! not state are listed in docs/SOURCES.md.
use crate::{Error, Kernel, Res};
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

impl Kernel {
    /// The buttons the script holds at virtual time `at_us`.
    fn scripted_buttons(&self, at_us: u64) -> u32 {
        let live = self
            .live_buttons
            .as_ref()
            .map_or(0, |b| b.load(std::sync::atomic::Ordering::Relaxed));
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
            // Until the next vertical blank; when the wait is over the call goes on to answer.
            let waiting = self.wait_vblank();
            if !matches!(waiting, Res::Ret(_)) {
                return Ok(Some(waiting));
            }
        }
        let mut buffer = [0u8; DATA_SIZE as usize];
        let now = self.now_us();
        buffer[..8].copy_from_slice(&now.to_le_bytes());
        let held = self.scripted_buttons(now);
        buffer[8..12].copy_from_slice(&(held & !button::STICKS).to_le_bytes());
        buffer[0xc..0x10].fill(STICK_CENTRE);
        buffer[0xc] = axis(held, button::STICK_LEFT, button::STICK_RIGHT);
        buffer[0xd] = axis(held, button::STICK_UP, button::STICK_DOWN);
        memory.write(data, &buffer).map_err(Error::Memory)?;
        // One buffer is a valid answer to a request for several.
        Ok(Some(Res::Ret(1)))
    }
}
