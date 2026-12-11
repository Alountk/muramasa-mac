//! `sceNgs`, the audio device: systems, racks, voices and patches are handles. The engine writes its voice
//! parameters into buffers it locks, zeroed guest memory of a generous size. Each `sceNgsSystemUpdate` mixes one
//! grain: the ATRAC9 and template 1 voices that play read their buffers (`ngs_voice`), patches carry them through
//! their gains, and the master bus's output is what the engine reads back as its module 1 state data. The effect
//! busses (reverb, delay, distortion) give nothing yet, and no callback reaches the game.
//!
//! Handles are addresses in a small zeroed guest region (so a stray read finds zeros); the voice definitions the
//! `sceNgsVoiceDefGet*` functions return live in the same region and are zeroed too.
use crate::ngs_reverb::{self, Reverb};
use crate::ngs_voice::{Kind, Player};
use crate::{Error, Kernel, Res};
use loader::Memory;
use std::collections::{HashMap, HashSet};

pub const SCE_NGS_MODULE_GET_NUM_PRESETS: u32 = 0x5c71_fe09;
pub const SCE_NGS_MODULE_GET_PRESET: u32 = 0xc582_98a7;
pub const SCE_NGS_PATCH_CREATE_ROUTING: u32 = 0xd668_b49c;
pub const SCE_NGS_PATCH_GET_INFO: u32 = 0x9870_3dbc;
pub const SCE_NGS_PATCH_REMOVE_ROUTING: u32 = 0xd0c9_ae5a;
pub const SCE_NGS_RACK_GET_REQUIRED_MEMORY_SIZE: u32 = 0x4773_18c0;
pub const SCE_NGS_RACK_GET_VOICE_HANDLE: u32 = 0xfe1a_98e9;
pub const SCE_NGS_RACK_INIT: u32 = 0x0a92_e4ec;
pub const SCE_NGS_RACK_RELEASE: u32 = 0xdd5c_a10b;
pub const SCE_NGS_SYSTEM_GET_REQUIRED_MEMORY_SIZE: u32 = 0x6ce8_b36f;
pub const SCE_NGS_SYSTEM_INIT: u32 = 0xed14_cf4a;
pub const SCE_NGS_SYSTEM_RELEASE: u32 = 0x4a25_bebc;
pub const SCE_NGS_SYSTEM_UPDATE: u32 = 0x684f_080c;
pub const SCE_NGS_VOICE_BYPASS_MODULE: u32 = 0x9ab8_7e71;
pub const SCE_NGS_VOICE_DEF_GET_ATRAC9_VOICE: u32 = 0x14ef_65a0;
pub const SCE_NGS_VOICE_DEF_GET_DELAY_BUSS: u32 = 0x4d70_5e3e;
pub const SCE_NGS_VOICE_DEF_GET_DISTORTION_BUSS: u32 = 0xaad9_0deb;
pub const SCE_NGS_VOICE_DEF_GET_MASTER_BUSS: u32 = 0x79a1_21d1;
pub const SCE_NGS_VOICE_DEF_GET_REVERB_BUSS: u32 = 0x9dcf_50f5;
pub const SCE_NGS_VOICE_DEF_GET_TEMPLATE1: u32 = 0xe9b5_72b7;
pub const SCE_NGS_VOICE_GET_INFO: u32 = 0x5551_410d;
pub const SCE_NGS_VOICE_GET_PARAMS_OUT_OF_RANGE: u32 = 0x4cbe_08f3;
pub const SCE_NGS_VOICE_GET_STATE_DATA: u32 = 0xc9b8_c0b4;
pub const SCE_NGS_VOICE_KEY_OFF: u32 = 0xbb13_373d;
pub const SCE_NGS_VOICE_KILL: u32 = 0x0e29_1aad;
pub const SCE_NGS_VOICE_LOCK_PARAMS: u32 = 0xab6b_ef8f;
pub const SCE_NGS_VOICE_PATCH_SET_VOLUMES_MATRIX: u32 = 0xa0f5_402d;
pub const SCE_NGS_VOICE_PAUSE: u32 = 0xd778_6e99;
pub const SCE_NGS_VOICE_PLAY: u32 = 0xfa0a_0f34;
pub const SCE_NGS_VOICE_RESUME: u32 = 0x54cf_b981;
pub const SCE_NGS_VOICE_SET_MODULE_CALLBACK: u32 = 0x24e9_09a8;
pub const SCE_NGS_VOICE_UNLOCK_PARAMS: u32 = 0x3d46_d8a7;

pub const ERR_INVALID_PARAM: u32 = 0x804a_0002;
pub const ERR_OUT_OF_ASSETS: u32 = 0x804a_0006;
pub const ERR_INVALID_HANDLE: u32 = 0x804a_000c;
/// How many updates a thread may have suspended in callbacks at once (a callback starting another update, and so
/// on); one more is refused with [`ERR_OUT_OF_ASSETS`] before it mixes anything.
pub const MAX_NESTED_UPDATES: usize = 8;

/// One mapped region: the voice definitions, then the handles, then the parameter buffers.
const REGION: u32 = 0x6010_0000;
const REGION_SIZE: u32 = 0x10_0000;
const DEFINITIONS: u32 = REGION;
const DEFINITION_SIZE: u32 = 0x100;
const HANDLES: u32 = REGION + 0x1000;
const HANDLE_STRIDE: u32 = 0x40;
const HANDLE_SLOTS: u32 = 0x400;
const PARAMS: u32 = REGION + 0x2_0000;
const PARAMS_SIZE: u32 = 0x400;
const PARAMS_SLOTS: u32 = (REGION_SIZE - 0x2_0000) / PARAMS_SIZE;
/// The size the engine is told it needs for a system or a rack. The device keeps nothing there.
const PLACEHOLDER_SIZE: u32 = 0x1000;
/// `SceNgsPatchRouteInfo` is 0x18 bytes.
const ROUTE_INFO_SIZE: u32 = 0x18;
/// `SceNgsVoiceInfo` is 0x18 bytes.
const VOICE_INFO_SIZE: u32 = 0x18;
/// `SCE_NGS_VOICE_STATE_*`.
const STATE_ACTIVE: u32 = 0x1;
const STATE_PAUSED: u32 = 0x20;
/// The grain and rate a system mixes at when its parameters give none.
const DEFAULT_GRAIN: u32 = 256;
const DEFAULT_RATE: u32 = 48000;
/// The definitions' indices in the definitions region (see `DEFINITION_NAMES`).
const ATRAC9: u32 = 0;
const MASTER: u32 = 3;
const REVERB: u32 = 4;
const TEMPLATE1: u32 = 5;
/// The master bus's output is its module 1 state data.
const MASTER_OUTPUT_MODULE: u32 = 1;
/// An effect bus's effect is its module 1.
const EFFECT_MODULE: u32 = 1;
/// The flag of `sceNgsVoiceBypassModule` that the game sets to switch a module off; 0 switches it on again.
const BYPASSED: u32 = 2;
/// How many reverb busses reverberate at once, each holding some 200 KB of delay lines. The game has one.
const MAX_REVERBS: usize = 4;

#[derive(Debug)]
struct Rack {
    system: u32,
    voices: Vec<u32>,
}

#[derive(Debug, Default)]
pub struct Ngs {
    mapped: bool,
    slots_used: u32,
    free_slots: Vec<u32>,
    systems: Vec<u32>,
    racks: HashMap<u32, Rack>,
    /// Voice handle -> its rack.
    voices: HashMap<u32, u32>,
    /// Patch handle -> the setup it was created with (`SceNgsPatchSetupInfo`, five words).
    patches: HashMap<u32, [u32; 5]>,
    /// (voice, module) -> the parameter buffer slot locked for it.
    params: HashMap<(u32, u32), u32>,
    free_params: Vec<u32>,
    params_used: u32,
    /// Rack handle -> the voice definition it was created with.
    rack_definitions: HashMap<u32, u32>,
    /// System handle -> (samples a grain, samples a second).
    system_params: HashMap<u32, (u32, u32)>,
    /// Voices that were played and have not stopped.
    playing: HashMap<u32, Playing>,
    /// Patch handle -> its gains, row by row. The game uses them as `matrix[in][out]` (a mono sound effect pans with
    /// its first row, `a b 0 0`), though `ngs.h` names them `matrix[out][in]`. A route starts with none.
    gains: HashMap<u32, [f32; 4]>,
    /// Master bus voice -> its last grain, interleaved stereo.
    master_output: HashMap<u32, Vec<i16>>,
    /// (voice, module) -> the module callback and its user data.
    callbacks: HashMap<(u32, u32), (u32, u32)>,
    /// (voice, module) pairs the game has switched off.
    bypassed: HashSet<(u32, u32)>,
    /// Reverb bus voice -> what it has heard and what still rings. Starts afresh with each play.
    reverbs: HashMap<u32, Reverb>,
    /// Voice -> which play it is in (a number no other play has had), so that a callback queued in one play is not
    /// called in another.
    plays: HashMap<u32, u64>,
    serials_given: u64,
    /// System -> a number no other system has had, so that an update suspended in a callback does not go on with a
    /// system made later under the same handle.
    system_serials: HashMap<u32, u64>,
    /// Behind a cell so that an observer holding the system only to read it can take the lines.
    trace: Option<std::cell::RefCell<Trace>>,
}

/// A module callback a grain raised, to call once the grain is mixed.
#[derive(Debug, Clone)]
pub(crate) struct Notification {
    function: u32,
    user_data: u32,
    voice: u32,
    play: u64,
    buffer: u32,
}

/// An update calling its callbacks: the system and the callbacks still to call, handed back to the update's run
/// after each callback returns (see `Res::CallGuest`).
#[derive(Debug)]
pub(crate) struct Resume {
    system: u32,
    serial: Option<u64>,
    queue: std::collections::VecDeque<Notification>,
}

/// A voice that was played.
struct Playing {
    paused: bool,
    /// The players' place in their buffers; busses have none.
    player: Option<Player>,
}

impl std::fmt::Debug for Playing {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Playing")
            .field("paused", &self.paused)
            .field("player", &self.player.is_some())
            .finish()
    }
}

/// What the game asks of the device, one line per call that says something new (see [`Kernel::trace_ngs`]).
#[derive(Debug, Default)]
struct Trace {
    lines: Vec<String>,
    /// Calls traced already, to keep the many repeated ones out: (kind, voice or system, module, values, result).
    seen: HashSet<(u32, u32, u32, [u32; 2], u32)>,
    /// The parameter words last traced for (voice, module), and the gains last traced for a patch.
    params: HashMap<(u32, u32), Vec<u32>>,
    matrices: HashMap<u32, [u32; 4]>,
}

/// The names of the voice definitions, by their index in the definitions region.
const DEFINITION_NAMES: [&str; 6] = [
    "atrac9",
    "delay",
    "distortion",
    "master",
    "reverb",
    "template1",
];

impl Ngs {
    /// Systems, racks, voices and patches alive.
    pub fn live_objects(&self) -> usize {
        self.systems.len() + self.racks.len() + self.voices.len() + self.patches.len()
    }
}

impl Kernel {
    fn ngs_map(&mut self, memory: &mut Memory) -> Result<(), Error> {
        if !self.ngs.mapped {
            memory.map(REGION, REGION_SIZE).map_err(Error::Memory)?;
            self.ngs.mapped = true;
        }
        Ok(())
    }

    /// The handle the next object would get, without taking it.
    fn ngs_next_handle(&self) -> Result<u32, u32> {
        let slot = match self.ngs.free_slots.last() {
            Some(&slot) => slot,
            None if self.ngs.slots_used < HANDLE_SLOTS => self.ngs.slots_used,
            None => return Err(ERR_OUT_OF_ASSETS),
        };
        Ok(HANDLES + slot * HANDLE_STRIDE)
    }

    fn ngs_take_handle(&mut self) {
        if self.ngs.free_slots.pop().is_none() {
            self.ngs.slots_used += 1;
        }
    }

    fn ngs_release_handle(&mut self, handle: u32) {
        self.ngs.free_slots.push((handle - HANDLES) / HANDLE_STRIDE);
        self.ngs.system_params.remove(&handle);
        self.ngs.playing.remove(&handle);
        self.ngs.gains.remove(&handle);
        self.ngs.master_output.remove(&handle);
        self.ngs.callbacks.retain(|key, _| key.0 != handle);
        self.ngs.plays.remove(&handle);
        self.ngs.system_serials.remove(&handle);
        // What the trace remembers of the object ends with it: a handle given out again is a new object.
        if let Some(t) = self.ngs.trace.as_mut() {
            let t = t.get_mut();
            t.seen.retain(|key| key.1 != handle);
            t.params.retain(|key, _| key.0 != handle);
            t.matrices.remove(&handle);
        }
    }

    /// Takes down a rack: its voices, their parameter buffers and its handle.
    fn ngs_drop_rack(&mut self, rack: u32) {
        let Some(r) = self.ngs.racks.remove(&rack) else {
            return;
        };
        self.ngs.rack_definitions.remove(&rack);
        for voice in r.voices {
            self.ngs.voices.remove(&voice);
            self.ngs.reverbs.remove(&voice);
            self.ngs.bypassed.retain(|key| key.0 != voice);
            // A patch ends with either of its voices.
            let patches: Vec<u32> = self
                .ngs
                .patches
                .iter()
                .filter(|(_, setup)| setup[0] == voice || setup[3] == voice)
                .map(|(&h, _)| h)
                .collect();
            for patch in patches {
                self.ngs.patches.remove(&patch);
                self.ngs_release_handle(patch);
            }
            let keys: Vec<_> = self
                .ngs
                .params
                .keys()
                .filter(|k| k.0 == voice)
                .copied()
                .collect();
            for key in keys {
                self.ngs.free_params.extend(self.ngs.params.remove(&key));
            }
            self.ngs_release_handle(voice);
        }
        self.ngs_release_handle(rack);
    }

    /// Starts or stops recording what the game asks of `sceNgs` (rack descriptions, parameters as they change,
    /// patches and their gains, state reads, callbacks, play and stop), to learn how it drives the device. Taken with
    /// [`Kernel::take_ngs_trace`]; stopping drops what was not taken.
    pub fn trace_ngs(&mut self, on: bool) {
        self.ngs.trace = on.then(Default::default);
    }

    /// The trace lines recorded since the last call, oldest first.
    pub fn take_ngs_trace(&self) -> Vec<String> {
        self.ngs
            .trace
            .as_ref()
            .map(|t| std::mem::take(&mut t.borrow_mut().lines))
            .unwrap_or_default()
    }

    /// The `sceNgs` calls; `None` when `nid` is not one of them.
    pub(crate) fn ngs_call(
        &mut self,
        nid: u32,
        args: [u32; 4],
        memory: &mut Memory,
    ) -> Result<Option<Res>, Error> {
        let res = self.ngs_call_untraced(nid, args, memory)?;
        if self.ngs.trace.is_some() {
            if let Some(Res::Ret(result)) = res {
                self.ngs_trace_call(nid, args, result, memory);
            }
        }
        Ok(res)
    }

    /// The name of a voice's definition, `?` when its rack's definition is not one of ours.
    /// The index of a voice's definition, if its rack was made with one of ours.
    fn ngs_voice_definition(&self, voice: u32) -> Option<u32> {
        let rack = self.ngs.voices.get(&voice)?;
        let definition = self.ngs.rack_definitions.get(rack)?;
        let offset = definition.checked_sub(DEFINITIONS)?;
        (offset % DEFINITION_SIZE == 0 && offset / DEFINITION_SIZE < DEFINITION_NAMES.len() as u32)
            .then_some(offset / DEFINITION_SIZE)
    }

    /// Mixes one grain of `system`: each playing player renders, each patch adds its source through its gains to its
    /// destination's input, and each master bus keeps its input as its output. Returns the module callbacks the
    /// grain raised: a player's module 0 callback for each buffer it finished, with reason 1 and the buffer's index
    /// as the second reason (inferred from how the game's callback reads them: `docs/ngs.md`).
    fn ngs_mix(
        &mut self,
        system: u32,
        memory: &Memory,
    ) -> std::collections::VecDeque<Notification> {
        let mut callbacks = std::collections::VecDeque::new();
        let (grain, rate) = self
            .ngs
            .system_params
            .get(&system)
            .copied()
            .unwrap_or((DEFAULT_GRAIN, DEFAULT_RATE));
        let grain = grain as usize;
        let mut voices: Vec<u32> = self
            .ngs
            .racks
            .values()
            .filter(|r| r.system == system)
            .flat_map(|r| r.voices.iter().copied())
            .collect();
        voices.sort_unstable();
        let mut outputs: HashMap<u32, Vec<[f32; 2]>> = HashMap::new();
        for &voice in &voices {
            let params = self
                .ngs
                .params
                .get(&(voice, 0))
                .map(|slot| PARAMS + slot * PARAMS_SIZE);
            let Some(playing) = self.ngs.playing.get_mut(&voice) else {
                continue;
            };
            let Some(player) = playing.player.as_mut() else {
                continue;
            };
            if playing.paused {
                continue;
            }
            let mut out = vec![[0.0f32; 2]; grain];
            if let Some(params) = params {
                player.render(memory, params, rate, &mut out);
            }
            let finished = std::mem::take(&mut player.finished);
            if let Some(&(function, user_data)) = self.ngs.callbacks.get(&(voice, 0)) {
                let play = self.ngs.plays.get(&voice).copied().unwrap_or(0);
                for buffer in finished {
                    callbacks.push_back(Notification {
                        function,
                        user_data,
                        voice,
                        play,
                        buffer,
                    });
                }
            }
            if params.is_none() || player.ended() {
                self.ngs.playing.remove(&voice);
            }
            outputs.insert(voice, out);
        }
        let mut inputs: HashMap<u32, Vec<[f32; 2]>> = HashMap::new();
        self.ngs_route(&outputs, &mut inputs, grain);
        // The reverb runs after the players have fed it, and what it gives goes on through its own patches.
        let mut effects = HashMap::new();
        for &voice in &voices {
            if let Some(out) = self.ngs_reverberate(voice, inputs.get(&voice), grain, rate, memory)
            {
                effects.insert(voice, out);
            }
        }
        self.ngs_route(&effects, &mut inputs, grain);
        for &voice in &voices {
            if self.ngs_voice_definition(voice) != Some(MASTER) {
                continue;
            }
            let pcm = inputs
                .get(&voice)
                .map(|input| {
                    input
                        .iter()
                        .flatten()
                        .map(|&v| (v * 32768.0).clamp(-32768.0, 32767.0) as i16)
                        .collect()
                })
                .unwrap_or_else(|| vec![0; 2 * grain]);
            self.ngs.master_output.insert(voice, pcm);
        }
        callbacks
    }

    /// Adds what each source gave to the inputs its patches lead to, through their gains.
    fn ngs_route(
        &self,
        sources: &HashMap<u32, Vec<[f32; 2]>>,
        inputs: &mut HashMap<u32, Vec<[f32; 2]>>,
        grain: usize,
    ) {
        for (patch, setup) in &self.ngs.patches {
            let (Some(source), Some(g)) = (sources.get(&setup[0]), self.ngs.gains.get(patch))
            else {
                continue;
            };
            let input = inputs
                .entry(setup[3])
                .or_insert_with(|| vec![[0.0; 2]; grain]);
            for (to, from) in input.iter_mut().zip(source) {
                to[0] += g[0] * from[0] + g[2] * from[1];
                to[1] += g[1] * from[0] + g[3] * from[1];
            }
        }
    }

    /// A grain from `voice` if it is a reverb bus that is playing, switched on and set up. It rings on when nothing
    /// feeds it.
    fn ngs_reverberate(
        &mut self,
        voice: u32,
        input: Option<&Vec<[f32; 2]>>,
        grain: usize,
        rate: u32,
        memory: &Memory,
    ) -> Option<Vec<[f32; 2]>> {
        if self.ngs_voice_definition(voice) != Some(REVERB)
            || self.ngs.playing.get(&voice).is_none_or(|p| p.paused)
            || self.ngs.bypassed.contains(&(voice, EFFECT_MODULE))
        {
            return None;
        }
        let at = PARAMS + self.ngs.params.get(&(voice, EFFECT_MODULE))? * PARAMS_SIZE;
        let mut words = [0u32; ngs_reverb::PARAMS_WORDS];
        for (i, w) in words.iter_mut().enumerate() {
            *w = memory.read_u32(at + 4 * i as u32).ok()?;
        }
        let settings = ngs_reverb::Settings::from_words(&words)?;
        if !self.ngs.reverbs.contains_key(&voice) && self.ngs.reverbs.len() >= MAX_REVERBS {
            return None;
        }
        let silence;
        let input = match input {
            Some(input) => input,
            None => {
                silence = vec![[0.0; 2]; grain];
                &silence
            }
        };
        let reverb = self
            .ngs
            .reverbs
            .entry(voice)
            .or_insert_with(|| Reverb::new(rate));
        Some(reverb.process(&settings, input))
    }

    fn ngs_voice_label(&self, voice: u32) -> &'static str {
        self.ngs
            .voices
            .get(&voice)
            .and_then(|rack| self.ngs.rack_definitions.get(rack))
            .and_then(|&d| {
                let index = d.checked_sub(DEFINITIONS)? / DEFINITION_SIZE;
                DEFINITION_NAMES.get(index as usize).copied()
            })
            .unwrap_or("?")
    }

    /// Records one call for the trace, after it ran: `result` is what it returned.
    fn ngs_trace_call(
        &mut self,
        nid: u32,
        [a0, a1, a2, a3]: [u32; 4],
        result: u32,
        memory: &Memory,
    ) {
        let words = |address: u32, count: u32| -> Vec<u32> {
            (0..count)
                .map(|i| memory.read_u32(address + 4 * i).unwrap_or(0))
                .collect()
        };
        let out = |address: u32| memory.read_u32(address).unwrap_or(0);
        let label = |k: &Kernel, voice: u32| format!("{voice:#x} {}", k.ngs_voice_label(voice));
        // Once per distinct key; `true` the first time.
        let first = |k: &mut Kernel, (kind, object, module, values): (u32, u32, u32, [u32; 2])| {
            k.ngs.trace.as_mut().is_some_and(|t| {
                t.get_mut()
                    .seen
                    .insert((kind, object, module, values, result))
            })
        };
        let line = match nid {
            SCE_NGS_SYSTEM_INIT => {
                let p = words(a2, 5);
                Some(format!(
                    "system {:#x}: {} racks, {} voices, {} samples a grain, {} Hz",
                    out(a3),
                    p[0],
                    p[1],
                    p[2],
                    p[3]
                ))
            }
            SCE_NGS_RACK_INIT if result != 0 => Some(format!("rack for system {a0:#x}")),
            SCE_NGS_RACK_INIT => {
                let d = words(a2, 6);
                let rack = out(a3);
                let name = self.ngs_voice_label(self.ngs.racks[&rack].voices[0]);
                Some(format!(
                    "rack {rack:#x} {name}: {} voices of {} channels, {} patches per input, {} per output",
                    d[1], d[2], d[3], d[4]
                ))
            }
            SCE_NGS_VOICE_LOCK_PARAMS => first(self, (nid, a0, a1, [a2, 0]))
                .then(|| format!("lock {} module {a1} interface {a2:#x}", label(self, a0))),
            SCE_NGS_VOICE_UNLOCK_PARAMS => {
                let Some(&slot) = self.ngs.params.get(&(a0, a1)) else {
                    return;
                };
                let base = PARAMS + slot * PARAMS_SIZE;
                // The descriptor's size counts from its id; at least the descriptor, at most the buffer.
                let size = out(base + 4).clamp(8, PARAMS_SIZE);
                let now = words(base, size.div_ceil(4));
                let trace = self.ngs.trace.as_mut().expect("traced").get_mut();
                if trace.params.get(&(a0, a1)) == Some(&now) {
                    return;
                }
                let hex: Vec<String> = now.iter().map(|w| format!("{w:08x}")).collect();
                trace.params.insert((a0, a1), now);
                Some(format!(
                    "params {} module {a1}: {}",
                    label(self, a0),
                    hex.join(" ")
                ))
            }
            SCE_NGS_VOICE_GET_STATE_DATA => first(self, (nid, a0, a1, [a3, 0]))
                .then(|| format!("state {} module {a1} size {a3:#x}", label(self, a0))),
            SCE_NGS_SYSTEM_UPDATE => {
                first(self, (nid, a0, 0, [0; 2])).then(|| format!("update {a0:#x}"))
            }
            SCE_NGS_VOICE_SET_MODULE_CALLBACK => first(self, (nid, a0, a1, [a2, a3])).then(|| {
                format!(
                    "callback {} module {a1} function {a2:#x} data {a3:#x}",
                    label(self, a0)
                )
            }),
            SCE_NGS_VOICE_BYPASS_MODULE => first(self, (nid, a0, a1, [a2, 0]))
                .then(|| format!("bypass {} module {a1} flag {a2}", label(self, a0))),
            SCE_NGS_VOICE_PLAY
            | SCE_NGS_VOICE_PAUSE
            | SCE_NGS_VOICE_RESUME
            | SCE_NGS_VOICE_KEY_OFF
            | SCE_NGS_VOICE_KILL => {
                let verb = match nid {
                    SCE_NGS_VOICE_PLAY => "play",
                    SCE_NGS_VOICE_PAUSE => "pause",
                    SCE_NGS_VOICE_RESUME => "resume",
                    SCE_NGS_VOICE_KEY_OFF => "key-off",
                    _ => "kill",
                };
                Some(format!("{verb} {}", label(self, a0)))
            }
            SCE_NGS_PATCH_CREATE_ROUTING => {
                let s = words(a0, 5);
                Some(format!(
                    "patch {:#x}: {} output {}.{} -> {} input {}",
                    out(a1),
                    label(self, s[0]),
                    s[1],
                    s[2] as i32,
                    label(self, s[3]),
                    s[4]
                ))
            }
            SCE_NGS_VOICE_PATCH_SET_VOLUMES_MATRIX if result != 0 => {
                Some(format!("matrix {a0:#x}"))
            }
            SCE_NGS_VOICE_PATCH_SET_VOLUMES_MATRIX => {
                let m = words(a1, 4);
                let m = [m[0], m[1], m[2], m[3]];
                let trace = self.ngs.trace.as_mut().expect("traced").get_mut();
                if trace.matrices.insert(a0, m) == Some(m) {
                    return;
                }
                let gains: Vec<String> = m.iter().map(|&w| f32::from_bits(w).to_string()).collect();
                Some(format!("matrix {a0:#x}: {}", gains.join(" ")))
            }
            SCE_NGS_PATCH_REMOVE_ROUTING => Some(format!("unpatch {a0:#x}")),
            SCE_NGS_RACK_RELEASE => Some(format!("release rack {a0:#x}")),
            SCE_NGS_SYSTEM_RELEASE => Some(format!("release system {a0:#x}")),
            _ => None,
        };
        if let Some(mut line) = line {
            if result != 0 {
                line += &format!(" -> {result:#x}");
            }
            if let Some(t) = self.ngs.trace.as_mut() {
                t.get_mut().lines.push(line);
            }
        }
    }

    fn ngs_call_untraced(
        &mut self,
        nid: u32,
        [a0, a1, a2, a3]: [u32; 4],
        memory: &mut Memory,
    ) -> Result<Option<Res>, Error> {
        let ret = |v: u32| Ok(Some(Res::Ret(v)));
        let definition = |index: u32| ret(DEFINITIONS + index * DEFINITION_SIZE);
        match nid {
            SCE_NGS_VOICE_DEF_GET_ATRAC9_VOICE
            | SCE_NGS_VOICE_DEF_GET_DELAY_BUSS
            | SCE_NGS_VOICE_DEF_GET_DISTORTION_BUSS
            | SCE_NGS_VOICE_DEF_GET_MASTER_BUSS
            | SCE_NGS_VOICE_DEF_GET_REVERB_BUSS
            | SCE_NGS_VOICE_DEF_GET_TEMPLATE1 => {
                self.ngs_map(memory)?;
                definition(match nid {
                    SCE_NGS_VOICE_DEF_GET_ATRAC9_VOICE => 0,
                    SCE_NGS_VOICE_DEF_GET_DELAY_BUSS => 1,
                    SCE_NGS_VOICE_DEF_GET_DISTORTION_BUSS => 2,
                    SCE_NGS_VOICE_DEF_GET_MASTER_BUSS => 3,
                    SCE_NGS_VOICE_DEF_GET_REVERB_BUSS => 4,
                    _ => 5,
                })
            }
            // `sceNgsSystemGetRequiredMemorySize(params, SceSize *size)`.
            SCE_NGS_SYSTEM_GET_REQUIRED_MEMORY_SIZE => {
                memory
                    .write_u32(a1, PLACEHOLDER_SIZE)
                    .map_err(Error::Memory)?;
                ret(0)
            }
            // `sceNgsRackGetRequiredMemorySize(system, description, SceSize *size)`.
            SCE_NGS_RACK_GET_REQUIRED_MEMORY_SIZE => {
                memory
                    .write_u32(a2, PLACEHOLDER_SIZE)
                    .map_err(Error::Memory)?;
                ret(0)
            }
            // `sceNgsSystemInit(void *memory, SceSize size, const SceNgsSystemInitParams *params, handle *out)`.
            SCE_NGS_SYSTEM_INIT => {
                self.ngs_map(memory)?;
                // `SceNgsSystemInitParams`: the grain is its third word, the rate its fourth. Words the guest cannot
                // hand over (unmapped, or past the top of the address space) leave the defaults.
                let word = |at: u32| {
                    a2.checked_add(at)
                        .and_then(|a| memory.read_u32(a).ok())
                        .unwrap_or(0)
                };
                let (grain, rate) = (word(8), word(12));
                let handle = match self.ngs_next_handle() {
                    Ok(h) => h,
                    Err(e) => return ret(e),
                };
                memory.write_u32(a3, handle).map_err(Error::Memory)?;
                self.ngs_take_handle();
                self.ngs.systems.push(handle);
                self.ngs.serials_given += 1;
                self.ngs
                    .system_serials
                    .insert(handle, self.ngs.serials_given);
                self.ngs.system_params.insert(
                    handle,
                    (
                        if (1..=4096).contains(&grain) {
                            grain
                        } else {
                            DEFAULT_GRAIN
                        },
                        if rate == 0 { DEFAULT_RATE } else { rate },
                    ),
                );
                ret(0)
            }
            // Releasing a system takes its racks with it.
            SCE_NGS_SYSTEM_RELEASE => {
                let Some(i) = self.ngs.systems.iter().position(|&s| s == a0) else {
                    return ret(ERR_INVALID_HANDLE);
                };
                self.ngs.systems.remove(i);
                let racks: Vec<u32> = self
                    .ngs
                    .racks
                    .iter()
                    .filter(|(_, r)| r.system == a0)
                    .map(|(&k, _)| k)
                    .collect();
                for rack in racks {
                    self.ngs_drop_rack(rack);
                }
                self.ngs_release_handle(a0);
                ret(0)
            }
            SCE_NGS_SYSTEM_UPDATE => {
                if !self.ngs.systems.contains(&a0) {
                    // A system released while its update called back: what that update had left goes with it.
                    let uid = self.cur_uid();
                    self.resuming.remove(&uid);
                    return ret(ERR_INVALID_HANDLE);
                }
                // The run after one of this update's callbacks goes on with its queue; any other run mixes a grain.
                let uid = self.cur_uid();
                let serial = self.ngs.system_serials.get(&a0).copied();
                let mut queue = match self.resuming.remove(&uid) {
                    Some(r) if r.system == a0 && r.serial == serial => r.queue,
                    // The system this update was calling back for is gone, whatever now has its handle.
                    Some(r) if r.system == a0 => return ret(0),
                    _ if self.guest_call_depth(uid) >= MAX_NESTED_UPDATES => {
                        return ret(ERR_OUT_OF_ASSETS)
                    }
                    _ => self.ngs_mix(a0, memory),
                };
                // One callback per run, each still as it was raised: its voice alive, in the same play, with the same
                // callback (an earlier callback may have changed any of these).
                while let Some(n) = queue.pop_front() {
                    let current = self.ngs.voices.get(&n.voice).copied().filter(|_| {
                        self.ngs.plays.get(&n.voice) == Some(&n.play)
                            && self.ngs.callbacks.get(&(n.voice, 0))
                                == Some(&(n.function, n.user_data))
                    });
                    let Some(rack) = current else {
                        continue;
                    };
                    // `SceNgsCallbackInfo`: voice, rack, module, reason, second reason, pointer, user data.
                    let data = [n.voice, rack, 0, 1, n.buffer, 0, n.user_data]
                        .iter()
                        .flat_map(|w| w.to_le_bytes())
                        .collect();
                    return Ok(Some(Res::CallGuest {
                        function: n.function,
                        data,
                        resume: Some(Resume {
                            system: a0,
                            serial,
                            queue,
                        }),
                    }));
                }
                ret(0)
            }
            // `sceNgsRackInit(system, const SceNgsBufferInfo *buffer, const SceNgsRackDescription *desc, rack *out)`:
            // the description's voice count is its second word.
            SCE_NGS_RACK_INIT => {
                if !self.ngs.systems.contains(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                let count = memory.read_u32(a2 + 4).map_err(Error::Memory)?;
                if count == 0 || count > 256 {
                    return ret(ERR_INVALID_PARAM);
                }
                // The description's first word is its voice definition, read before the handle is written: the
                // guest may have the handle written over the description.
                let definition = memory.read_u32(a2).map_err(Error::Memory)?;
                // The rack and its voices are all or nothing.
                let free = self.ngs.free_slots.len() as u32 + (HANDLE_SLOTS - self.ngs.slots_used);
                if free < count + 1 {
                    return ret(ERR_OUT_OF_ASSETS);
                }
                let rack = self
                    .ngs_next_handle()
                    .map_err(|_| Error::BadArgument { nid })?;
                memory.write_u32(a3, rack).map_err(Error::Memory)?;
                self.ngs_take_handle();
                let mut voices = Vec::new();
                for _ in 0..count {
                    let voice = self
                        .ngs_next_handle()
                        .map_err(|_| Error::BadArgument { nid })?;
                    self.ngs_take_handle();
                    self.ngs.voices.insert(voice, rack);
                    voices.push(voice);
                }
                self.ngs.racks.insert(rack, Rack { system: a0, voices });
                self.ngs.rack_definitions.insert(rack, definition);
                ret(0)
            }
            // `sceNgsRackGetVoiceHandle(rack, index, voice *out)`.
            SCE_NGS_RACK_GET_VOICE_HANDLE => {
                let Some(rack) = self.ngs.racks.get(&a0) else {
                    return ret(ERR_INVALID_HANDLE);
                };
                let Some(&voice) = rack.voices.get(a1 as usize) else {
                    return ret(ERR_INVALID_PARAM);
                };
                memory.write_u32(a2, voice).map_err(Error::Memory)?;
                ret(0)
            }
            SCE_NGS_RACK_RELEASE => {
                if !self.ngs.racks.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                self.ngs_drop_rack(a0);
                ret(0)
            }
            // `sceNgsVoiceLockParams(voice, module, paramsInterfaceId, SceNgsBufferInfo *buffer)`: a zeroed buffer,
            // the same one every time for the same voice and module while it exists.
            SCE_NGS_VOICE_LOCK_PARAMS => {
                if !self.ngs.voices.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                let slot = match self.ngs.params.get(&(a0, a1)) {
                    Some(&slot) => slot,
                    None => match self.ngs.free_params.last() {
                        Some(&slot) => slot,
                        None if self.ngs.params_used < PARAMS_SLOTS => self.ngs.params_used,
                        None => return ret(ERR_OUT_OF_ASSETS),
                    },
                };
                let fresh = !self.ngs.params.contains_key(&(a0, a1));
                if fresh {
                    // A slot given back may hold the last voice's parameters: a new assignment starts zeroed.
                    memory
                        .fill(PARAMS + slot * PARAMS_SIZE, 0, PARAMS_SIZE)
                        .map_err(Error::Memory)?;
                }
                memory
                    .write_u32(a3, PARAMS + slot * PARAMS_SIZE)
                    .map_err(Error::Memory)?;
                memory
                    .write_u32(a3 + 4, PARAMS_SIZE)
                    .map_err(Error::Memory)?;
                if self.ngs.params.insert((a0, a1), slot).is_none()
                    && self.ngs.free_params.pop().is_none()
                {
                    self.ngs.params_used += 1;
                }
                ret(0)
            }
            SCE_NGS_VOICE_PLAY
            | SCE_NGS_VOICE_PAUSE
            | SCE_NGS_VOICE_RESUME
            | SCE_NGS_VOICE_KEY_OFF
            | SCE_NGS_VOICE_KILL => {
                if !self.ngs.voices.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                match nid {
                    // A player starts from its first buffer.
                    SCE_NGS_VOICE_PLAY => {
                        self.ngs.serials_given += 1;
                        self.ngs.plays.insert(a0, self.ngs.serials_given);
                        self.ngs.reverbs.remove(&a0);
                        let player = match self.ngs_voice_definition(a0) {
                            Some(ATRAC9) => Some(Player::new(Kind::Atrac9)),
                            Some(TEMPLATE1) => Some(Player::new(Kind::Pcm)),
                            _ => None,
                        };
                        self.ngs.playing.insert(
                            a0,
                            Playing {
                                paused: false,
                                player,
                            },
                        );
                    }
                    SCE_NGS_VOICE_PAUSE | SCE_NGS_VOICE_RESUME => {
                        if let Some(p) = self.ngs.playing.get_mut(&a0) {
                            p.paused = nid == SCE_NGS_VOICE_PAUSE;
                        }
                    }
                    // With no envelope, a key-off ends the voice as a kill does.
                    _ => {
                        self.ngs.playing.remove(&a0);
                        self.ngs.reverbs.remove(&a0);
                    }
                }
                ret(0)
            }
            // `sceNgsVoiceSetModuleCallback(voice, module, callback, user data)`: a null callback clears it.
            SCE_NGS_VOICE_SET_MODULE_CALLBACK => {
                if !self.ngs.voices.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                if a2 == 0 {
                    self.ngs.callbacks.remove(&(a0, a1));
                } else {
                    self.ngs.callbacks.insert((a0, a1), (a2, a3));
                }
                ret(0)
            }
            // `sceNgsVoiceBypassModule(voice, module, flag)`.
            SCE_NGS_VOICE_BYPASS_MODULE => {
                if !self.ngs.voices.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                // Only the effects' bypass changes what is mixed; others are not kept.
                if a2 & BYPASSED != 0 && a1 == EFFECT_MODULE {
                    self.ngs.bypassed.insert((a0, a1));
                } else {
                    self.ngs.bypassed.remove(&(a0, a1));
                }
                ret(0)
            }
            SCE_NGS_VOICE_UNLOCK_PARAMS => ret(if self.ngs.voices.contains_key(&a0) {
                0
            } else {
                ERR_INVALID_HANDLE
            }),
            // `sceNgsVoiceGetInfo(voice, SceNgsVoiceInfo *info)`: the voice's state is its first word.
            SCE_NGS_VOICE_GET_INFO => {
                if !self.ngs.voices.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                memory.fill(a1, 0, VOICE_INFO_SIZE).map_err(Error::Memory)?;
                let state = match self.ngs.playing.get(&a0) {
                    Some(p) if p.paused => STATE_ACTIVE | STATE_PAUSED,
                    Some(_) => STATE_ACTIVE,
                    None => 0,
                };
                memory.write_u32(a1, state).map_err(Error::Memory)?;
                ret(0)
            }
            // `sceNgsVoiceGetStateData(voice, module, void *memory, SceSize size)`: the master bus's last grain as
            // 16-bit stereo for its module 1; otherwise no state.
            SCE_NGS_VOICE_GET_STATE_DATA => {
                if !self.ngs.voices.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                memory.fill(a2, 0, a3).map_err(Error::Memory)?;
                if a1 == MASTER_OUTPUT_MODULE {
                    if let Some(pcm) = self.ngs.master_output.get(&a0) {
                        let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
                        let n = bytes.len().min(a3 as usize);
                        memory.write(a2, &bytes[..n]).map_err(Error::Memory)?;
                    }
                }
                ret(0)
            }
            // `sceNgsVoiceGetParamsOutOfRange(voice, module, char *message)`: nothing is out of range.
            SCE_NGS_VOICE_GET_PARAMS_OUT_OF_RANGE => {
                if !self.ngs.voices.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                memory.write_u8(a2, 0).map_err(Error::Memory)?;
                ret(0)
            }
            // `sceNgsPatchCreateRouting(const SceNgsPatchSetupInfo *info, patch *out)`: the source voice is the
            // info's first word, the destination its fourth.
            SCE_NGS_PATCH_CREATE_ROUTING => {
                let mut setup = [0u32; 5];
                for (i, word) in setup.iter_mut().enumerate() {
                    *word = memory.read_u32(a0 + 4 * i as u32).map_err(Error::Memory)?;
                }
                if !self.ngs.voices.contains_key(&setup[0])
                    || !self.ngs.voices.contains_key(&setup[3])
                {
                    return ret(ERR_INVALID_HANDLE);
                }
                let handle = match self.ngs_next_handle() {
                    Ok(h) => h,
                    Err(e) => return ret(e),
                };
                memory.write_u32(a1, handle).map_err(Error::Memory)?;
                self.ngs_take_handle();
                self.ngs.patches.insert(handle, setup);
                ret(0)
            }
            SCE_NGS_PATCH_REMOVE_ROUTING => {
                if self.ngs.patches.remove(&a0).is_none() {
                    return ret(ERR_INVALID_HANDLE);
                }
                self.ngs_release_handle(a0);
                ret(0)
            }
            // `sceNgsPatchGetInfo(patch, SceNgsPatchRouteInfo *route, SceNgsPatchSetupInfo *setup)`: a new route
            // starts with zero gains and no channels; the setup is optional.
            SCE_NGS_PATCH_GET_INFO => {
                let Some(setup) = self.ngs.patches.get(&a0).copied() else {
                    return ret(ERR_INVALID_HANDLE);
                };
                memory.fill(a1, 0, ROUTE_INFO_SIZE).map_err(Error::Memory)?;
                if a2 != 0 {
                    for (i, word) in setup.iter().enumerate() {
                        memory
                            .write_u32(a2 + 4 * i as u32, *word)
                            .map_err(Error::Memory)?;
                    }
                }
                ret(0)
            }
            // `sceNgsVoicePatchSetVolumesMatrix(patch, const SceNgsVolumeMatrix *matrix)`: four f32, row by row. A
            // matrix that cannot be read leaves the gains as they were.
            SCE_NGS_VOICE_PATCH_SET_VOLUMES_MATRIX => {
                if !self.ngs.patches.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                let mut g = [0.0f32; 4];
                for (i, v) in g.iter_mut().enumerate() {
                    match memory.read_u32(a1.wrapping_add(4 * i as u32)) {
                        Ok(bits) => *v = f32::from_bits(bits),
                        Err(_) => return ret(0),
                    }
                }
                self.ngs.gains.insert(a0, g);
                ret(0)
            }
            // `sceNgsModuleGetNumPresets(system, module, SceUInt32 *count)`: no presets.
            SCE_NGS_MODULE_GET_NUM_PRESETS => {
                if !self.ngs.systems.contains(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                memory.write_u32(a2, 0).map_err(Error::Memory)?;
                ret(0)
            }
            // With no presets, every index is out of range.
            SCE_NGS_MODULE_GET_PRESET => ret(ERR_INVALID_PARAM),
            _ => Ok(None),
        }
    }

    /// The audio device's state, for tests and diagnostics.
    pub fn ngs(&self) -> &Ngs {
        &self.ngs
    }
}
