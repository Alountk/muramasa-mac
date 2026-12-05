//! `sceNgs`, a null audio device: systems, racks, voices and patches exist as handles and accept every command, so
//! the engine's audio set-up runs, but nothing is mixed and no sound is made. The engine writes its voice
//! parameters into buffers it locks; these are zeroed guest memory of a generous size. Real audio is a later
//! phase; until then this keeps the engine from stalling on a library that returns garbage.
//!
//! Handles are addresses in a small zeroed guest region (so a stray read finds zeros); the voice definitions the
//! `sceNgsVoiceDefGet*` functions return live in the same region and are zeroed too.
use crate::{Error, Kernel, Res};
use loader::Memory;
use std::collections::HashMap;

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
}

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
    }

    /// Takes down a rack: its voices, their parameter buffers and its handle.
    fn ngs_drop_rack(&mut self, rack: u32) {
        let Some(r) = self.ngs.racks.remove(&rack) else {
            return;
        };
        for voice in r.voices {
            self.ngs.voices.remove(&voice);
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

    /// The `sceNgs` calls; `None` when `nid` is not one of them.
    pub(crate) fn ngs_call(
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
                let handle = match self.ngs_next_handle() {
                    Ok(h) => h,
                    Err(e) => return ret(e),
                };
                memory.write_u32(a3, handle).map_err(Error::Memory)?;
                self.ngs_take_handle();
                self.ngs.systems.push(handle);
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
            SCE_NGS_SYSTEM_UPDATE => ret(if self.ngs.systems.contains(&a0) {
                0
            } else {
                ERR_INVALID_HANDLE
            }),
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
            SCE_NGS_VOICE_UNLOCK_PARAMS
            | SCE_NGS_VOICE_PLAY
            | SCE_NGS_VOICE_PAUSE
            | SCE_NGS_VOICE_RESUME
            | SCE_NGS_VOICE_KEY_OFF
            | SCE_NGS_VOICE_KILL
            | SCE_NGS_VOICE_BYPASS_MODULE
            | SCE_NGS_VOICE_SET_MODULE_CALLBACK => ret(if self.ngs.voices.contains_key(&a0) {
                0
            } else {
                ERR_INVALID_HANDLE
            }),
            // `sceNgsVoiceGetInfo(voice, SceNgsVoiceInfo *info)`: an idle voice.
            SCE_NGS_VOICE_GET_INFO => {
                if !self.ngs.voices.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                memory.fill(a1, 0, VOICE_INFO_SIZE).map_err(Error::Memory)?;
                ret(0)
            }
            // `sceNgsVoiceGetStateData(voice, module, void *memory, SceSize size)`: no state.
            SCE_NGS_VOICE_GET_STATE_DATA => {
                if !self.ngs.voices.contains_key(&a0) {
                    return ret(ERR_INVALID_HANDLE);
                }
                memory.fill(a2, 0, a3).map_err(Error::Memory)?;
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
            SCE_NGS_VOICE_PATCH_SET_VOLUMES_MATRIX => ret(if self.ngs.patches.contains_key(&a0) {
                0
            } else {
                ERR_INVALID_HANDLE
            }),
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
