//! `sceCtrl`: a controller with nothing pressed. `sceCtrlReadBufferPositive` waits for the next vertical blank in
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

impl Kernel {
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
        buffer[..8].copy_from_slice(&self.now_us().to_le_bytes());
        buffer[0xc..0x10].fill(STICK_CENTRE);
        memory.write(data, &buffer).map_err(Error::Memory)?;
        // One buffer is a valid answer to a request for several.
        Ok(Some(Res::Ret(1)))
    }
}
