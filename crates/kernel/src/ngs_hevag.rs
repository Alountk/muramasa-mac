//! HE-VAG ADPCM, the format of the game's sound effects on template 1 voices (`docs/ngs.md`).
//!
//! A frame is 16 bytes and gives 28 samples of one channel:
//! - **Byte 0:** the low four bits of the filter index (high nibble) and the shift (low nibble).
//! - **Byte 1:** the high bits of the filter index (high nibble) and a flag (low nibble); flag 7 makes the frame
//!   silence.
//! - **Bytes 2 to 15:** 28 signed 4-bit codes, the low nibble first.
//!
//! Each sample is its code scaled up by `12 - shift` bits, plus the filter's prediction from the last four samples,
//! truncated toward zero. The history keeps the samples before they are clamped to 16 bits. The format's layout and
//! filters are from vgmstream (ISC); see `ngs_hevag_table.rs`.
use crate::ngs_hevag_table::FILTERS;

pub(crate) const FRAME_BYTES: usize = 16;
pub(crate) const FRAME_SAMPLES: usize = 28;

/// One channel's decoder: the last four samples, newest first.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Hevag {
    history: [i32; 4],
}

impl Hevag {
    pub(crate) fn decode(&mut self, frame: &[u8], out: &mut [i16; FRAME_SAMPLES]) {
        let filter = usize::from(frame[0] >> 4 | (frame[1] & 0xf0));
        let shift = u32::from(frame[0] & 0xf);
        let silent = frame[1] & 0xf == 7;
        // An index past the table has no filter.
        let c = FILTERS.get(filter).copied().unwrap_or([0.0; 4]);
        for (i, sample) in out.iter_mut().enumerate() {
            let value = if silent {
                0
            } else {
                let byte = frame[2 + i / 2];
                let nibble = if i % 2 == 0 { byte & 0xf } else { byte >> 4 };
                // Sign-extend the 4-bit code, then scale it.
                let code = i32::from(((nibble << 4) as i8) >> 4);
                let code = (code << 12) >> shift.min(31);
                let h = self.history;
                let prediction = h[0] as f32 * c[0]
                    + h[1] as f32 * c[1]
                    + h[2] as f32 * c[2]
                    + h[3] as f32 * c[3];
                code.saturating_add(prediction as i32)
            };
            *sample = value.clamp(-32768, 32767) as i16;
            self.history = [value, self.history[0], self.history[1], self.history[2]];
        }
    }
}
