//! `sceAudioOut`: a null audio output. Ports can be opened, configured and released and every buffer is accepted,
//! but nothing is played. `sceAudioOutOutput` still paces the calling thread the way real hardware does, in
//! virtual time: it returns once the frames of one buffer would have played, which is what keeps the engine's
//! audio thread running at its natural rate instead of spinning.
//!
//! Prototypes, enum values and error codes come from the public vita-headers (`audioout.h`); the choices the
//! headers do not state are listed in docs/SOURCES.md.
use crate::{Error, Kernel, Res, Wait};
use loader::Memory;

pub const SCE_AUDIO_OUT_OUTPUT: u32 = 0x02db_3f5f;
pub const SCE_AUDIO_OUT_GET_ADOPT: u32 = 0x12fb_1767;
pub const SCE_AUDIO_OUT_OPEN_PORT: u32 = 0x5bc3_41e4;
pub const SCE_AUDIO_OUT_SET_VOLUME: u32 = 0x6416_7f11;
pub const SCE_AUDIO_OUT_RELEASE_PORT: u32 = 0x69e2_e6b5;

pub const ERR_AUDIO_NOT_OPENED: u32 = 0x8026_0001;
pub const ERR_AUDIO_INVALID_PORT: u32 = 0x8026_0003;
pub const ERR_AUDIO_INVALID_POINTER: u32 = 0x8026_0004;
pub const ERR_AUDIO_PORT_FULL: u32 = 0x8026_0005;
pub const ERR_AUDIO_INVALID_SIZE: u32 = 0x8026_0006;
pub const ERR_AUDIO_INVALID_FORMAT: u32 = 0x8026_0007;
pub const ERR_AUDIO_INVALID_SAMPLE_FREQ: u32 = 0x8026_0008;
pub const ERR_AUDIO_INVALID_VOLUME: u32 = 0x8026_0009;
pub const ERR_AUDIO_INVALID_PORT_TYPE: u32 = 0x8026_000a;

/// `SCE_AUDIO_MIN_LEN` and `SCE_AUDIO_MAX_LEN`.
const MIN_LEN: u32 = 64;
const MAX_LEN: u32 = 65472;
/// `SCE_AUDIO_OUT_MAX_VOL`.
const MAX_VOLUME: i32 = 32768;
/// Port handles are 0 to 7 (8 is the extended port, not modelled).
const PORTS: usize = 8;
const MAIN: u32 = 0;
const VOICE: u32 = 2;
const SAMPLE_RATES: [u32; 9] = [8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000];

#[derive(Debug, Clone, Copy)]
struct Port {
    kind: u32,
    /// Frames per buffer.
    len: u32,
    freq: u32,
    stereo: bool,
    volume: [i32; 2],
}

#[derive(Debug, Default)]
pub struct AudioOut {
    ports: [Option<Port>; PORTS],
}

impl AudioOut {
    /// Ports currently open.
    pub fn open_ports(&self) -> usize {
        self.ports.iter().flatten().count()
    }
}

impl Kernel {
    /// The `sceAudioOut` calls; `None` when `nid` is not one of them.
    pub(crate) fn audio_call(
        &mut self,
        nid: u32,
        [a0, a1, a2, a3]: [u32; 4],
        memory: &Memory,
    ) -> Result<Option<Res>, Error> {
        let ret = |v: u32| Ok(Some(Res::Ret(v)));
        match nid {
            // `int sceAudioOutOpenPort(SceAudioOutPortType type, int len, int freq, SceAudioOutMode mode)`.
            SCE_AUDIO_OUT_OPEN_PORT => {
                if a0 > VOICE {
                    // Compressed voice is for non-game processes only.
                    return ret(ERR_AUDIO_INVALID_PORT_TYPE);
                }
                if !(MIN_LEN..=MAX_LEN).contains(&a1) || a1 % MIN_LEN != 0 {
                    return ret(ERR_AUDIO_INVALID_SIZE);
                }
                let rate_ok = if a0 == MAIN {
                    a2 == 48000
                } else {
                    SAMPLE_RATES.contains(&a2)
                };
                if !rate_ok {
                    return ret(ERR_AUDIO_INVALID_SAMPLE_FREQ);
                }
                if a3 > 1 {
                    return ret(ERR_AUDIO_INVALID_FORMAT);
                }
                let Some(handle) = self.audio.ports.iter().position(Option::is_none) else {
                    return ret(ERR_AUDIO_PORT_FULL);
                };
                self.audio.ports[handle] = Some(Port {
                    kind: a0,
                    len: a1,
                    freq: a2,
                    stereo: a3 == 1,
                    volume: [MAX_VOLUME; 2],
                });
                ret(handle as u32)
            }
            SCE_AUDIO_OUT_RELEASE_PORT => match self.audio_port(a0) {
                Ok(_) => {
                    self.audio.ports[a0 as usize] = None;
                    ret(0)
                }
                Err(e) => ret(e),
            },
            // `int sceAudioOutOutput(int port, const void *buf)`: a buffer takes as long as its frames last; a
            // null buffer waits for queued audio, and nothing is ever queued.
            SCE_AUDIO_OUT_OUTPUT => {
                let port = match self.audio_port(a0) {
                    Ok(p) => p,
                    Err(e) => return ret(e),
                };
                if a1 == 0 {
                    return ret(0);
                }
                let bytes = port.len as usize * if port.stereo { 4 } else { 2 };
                if memory.read(a1, bytes).is_err() {
                    return ret(ERR_AUDIO_INVALID_POINTER);
                }
                if self.take_timeout() {
                    return ret(0);
                }
                let us = u64::from(port.len) * 1_000_000 / u64::from(port.freq);
                Ok(Some(Res::Block(Wait::Sleep, Some(us))))
            }
            // `int sceAudioOutSetVolume(int port, SceAudioOutChannelFlag ch, int *vol)`: left then right, Q15.
            SCE_AUDIO_OUT_SET_VOLUME => {
                if let Err(e) = self.audio_port(a0) {
                    return ret(e);
                }
                let left = memory.read_u32(a2).map_err(Error::Memory)? as i32;
                let right = memory
                    .read_u32(a2.checked_add(4).ok_or(Error::BadArgument { nid })?)
                    .map_err(Error::Memory)? as i32;
                if !(0..=MAX_VOLUME).contains(&left) || !(0..=MAX_VOLUME).contains(&right) {
                    return ret(ERR_AUDIO_INVALID_VOLUME);
                }
                let port = self.audio.ports[a0 as usize]
                    .as_mut()
                    .expect("checked open");
                // Bit 0 is the left channel and bit 1 the right one; other bits are ignored.
                if a1 & 1 != 0 {
                    port.volume[0] = left;
                }
                if a1 & 2 != 0 {
                    port.volume[1] = right;
                }
                ret(0)
            }
            // `int sceAudioOutGetAdopt(SceAudioOutPortType type)`: the adoption flag is never set, so MAIN reports 1
            // only while no MAIN port is open (the header's "no selected MAIN port" case).
            SCE_AUDIO_OUT_GET_ADOPT => {
                let _ = (a2, a3);
                if a0 > VOICE {
                    return ret(ERR_AUDIO_INVALID_PORT_TYPE);
                }
                let main_open = self.audio.ports.iter().flatten().any(|p| p.kind == MAIN);
                ret(u32::from(a0 == MAIN && !main_open))
            }
            _ => Ok(None),
        }
    }

    /// The open port behind a handle, or the error the guest gets.
    fn audio_port(&self, handle: u32) -> Result<Port, u32> {
        match self.audio.ports.get(handle as usize) {
            None => Err(ERR_AUDIO_INVALID_PORT),
            Some(None) => Err(ERR_AUDIO_NOT_OPENED),
            Some(Some(port)) => Ok(*port),
        }
    }

    /// The audio output's state, for tests and diagnostics.
    pub fn audio(&self) -> &AudioOut {
        &self.audio
    }
}
