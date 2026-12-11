//! The null audio device: handles for systems, racks, voices and patches, zeroed parameter buffers, and every
//! command accepted.
use cpu::Cpu;
use kernel::*;
use loader::Memory;

const STACK: u32 = 0x7000_0000;
const P: u32 = STACK + 0x100;
const OUT: u32 = STACK + 0x400;

struct Rig {
    kernel: Kernel,
    memory: Memory,
}

impl Rig {
    fn new() -> Rig {
        let mut memory = Memory::new();
        memory.map(STACK, 0x1000).unwrap();
        Rig {
            kernel: Kernel::new(),
            memory,
        }
    }

    fn call(&mut self, nid: u32, regs: [u32; 4]) -> u32 {
        let mut cpu = Cpu::new(0);
        cpu.r[..4].copy_from_slice(&regs);
        cpu.r[13] = STACK + 0x800;
        cpu.r[14] = 0x8100_0101;
        self.kernel.call(nid, &mut cpu, &mut self.memory).unwrap();
        cpu.r[0]
    }

    fn system(&mut self) -> u32 {
        assert_eq!(self.call(SCE_NGS_SYSTEM_INIT, [0, 0, P, OUT]), 0);
        self.memory.read_u32(OUT).unwrap()
    }

    /// A rack of `voices` voices (the description's second word is the count).
    fn rack(&mut self, system: u32, voices: u32) -> u32 {
        self.memory.write_u32(P + 4, voices).unwrap();
        assert_eq!(self.call(SCE_NGS_RACK_INIT, [system, 0, P, OUT]), 0);
        self.memory.read_u32(OUT).unwrap()
    }

    fn kernel_memory_write(&mut self, address: u32, value: u32) {
        self.memory.write_u32(address, value).unwrap();
    }

    fn voice(&mut self, rack: u32, index: u32) -> u32 {
        assert_eq!(
            self.call(SCE_NGS_RACK_GET_VOICE_HANDLE, [rack, index, OUT, 0]),
            0
        );
        self.memory.read_u32(OUT).unwrap()
    }
}

#[test]
fn voice_definitions_are_distinct_zeroed_and_readable() {
    let mut r = Rig::new();
    let nids = [
        SCE_NGS_VOICE_DEF_GET_ATRAC9_VOICE,
        SCE_NGS_VOICE_DEF_GET_DELAY_BUSS,
        SCE_NGS_VOICE_DEF_GET_DISTORTION_BUSS,
        SCE_NGS_VOICE_DEF_GET_MASTER_BUSS,
        SCE_NGS_VOICE_DEF_GET_REVERB_BUSS,
        SCE_NGS_VOICE_DEF_GET_TEMPLATE1,
    ];
    let defs: Vec<u32> = nids.iter().map(|&n| r.call(n, [0; 4])).collect();
    for (i, d) in defs.iter().enumerate() {
        assert_eq!(r.memory.read_u32(*d).unwrap(), 0);
        assert!(defs[i + 1..].iter().all(|e| e != d));
        assert_eq!(
            r.call(nids[i], [0; 4]),
            *d,
            "the same definition every time"
        );
    }
}

#[test]
fn a_rack_gives_its_voices_distinct_handles() {
    let mut r = Rig::new();
    let system = r.system();
    let rack = r.rack(system, 3);
    let voices: Vec<u32> = (0..3).map(|i| r.voice(rack, i)).collect();
    assert!(voices[0] != voices[1] && voices[1] != voices[2] && voices[0] != voices[2]);
    assert!(!voices.contains(&rack) && !voices.contains(&system));
    assert_eq!(
        r.call(SCE_NGS_RACK_GET_VOICE_HANDLE, [rack, 3, OUT, 0]),
        0x804a_0002,
        "past the last voice"
    );
    assert_eq!(r.kernel.ngs().live_objects(), 1 + 1 + 3);
}

#[test]
fn locking_parameters_gives_a_zeroed_buffer_that_stays_the_same() {
    let mut r = Rig::new();
    let system = r.system();
    let rack = r.rack(system, 2);
    let (v0, v1) = (r.voice(rack, 0), r.voice(rack, 1));
    assert_eq!(r.call(SCE_NGS_VOICE_LOCK_PARAMS, [v0, 0, 0, OUT]), 0);
    let (buffer, size) = (
        r.memory.read_u32(OUT).unwrap(),
        r.memory.read_u32(OUT + 4).unwrap(),
    );
    assert!(size >= 0x100);
    assert_eq!(
        r.memory.read(buffer, size as usize).unwrap(),
        vec![0u8; size as usize]
    );
    // The same voice and module get the same buffer; another voice or module another one.
    assert_eq!(r.call(SCE_NGS_VOICE_LOCK_PARAMS, [v0, 0, 0, OUT]), 0);
    assert_eq!(r.memory.read_u32(OUT).unwrap(), buffer);
    r.call(SCE_NGS_VOICE_LOCK_PARAMS, [v0, 1, 0, OUT]);
    let other_module = r.memory.read_u32(OUT).unwrap();
    r.call(SCE_NGS_VOICE_LOCK_PARAMS, [v1, 0, 0, OUT]);
    let other_voice = r.memory.read_u32(OUT).unwrap();
    assert!(other_module != buffer && other_voice != buffer && other_voice != other_module);
    assert_eq!(r.call(SCE_NGS_VOICE_UNLOCK_PARAMS, [v0, 0, 0, 0]), 0);
}

#[test]
fn voice_commands_are_accepted_and_unknown_handles_are_refused() {
    let mut r = Rig::new();
    let system = r.system();
    let rack = r.rack(system, 1);
    let voice = r.voice(rack, 0);
    for nid in [
        SCE_NGS_VOICE_PLAY,
        SCE_NGS_VOICE_PAUSE,
        SCE_NGS_VOICE_RESUME,
        SCE_NGS_VOICE_KEY_OFF,
        SCE_NGS_VOICE_KILL,
        SCE_NGS_VOICE_BYPASS_MODULE,
        SCE_NGS_VOICE_SET_MODULE_CALLBACK,
    ] {
        assert_eq!(r.call(nid, [voice, 0, 0, 0]), 0, "{nid:#x}");
        assert_eq!(
            r.call(nid, [voice + 0x40, 0, 0, 0]),
            0x804a_000c,
            "{nid:#x} on a stranger"
        );
    }
    r.memory.write(OUT, &[0xff; 0x18]).unwrap();
    assert_eq!(r.call(SCE_NGS_VOICE_GET_INFO, [voice, OUT, 0, 0]), 0);
    assert_eq!(
        r.memory.read(OUT, 0x18).unwrap(),
        [0u8; 0x18],
        "an idle voice"
    );
    assert_eq!(r.call(SCE_NGS_SYSTEM_UPDATE, [system, 0, 0, 0]), 0);
    assert_eq!(
        r.call(SCE_NGS_SYSTEM_UPDATE, [system + 0x40, 0, 0, 0]),
        0x804a_000c
    );
}

#[test]
fn releasing_a_system_takes_its_racks_voices_and_buffers_with_it() {
    let mut r = Rig::new();
    let system = r.system();
    let rack = r.rack(system, 4);
    let voice = r.voice(rack, 0);
    r.call(SCE_NGS_VOICE_LOCK_PARAMS, [voice, 0, 0, OUT]);
    let buffer = r.memory.read_u32(OUT).unwrap();
    assert_eq!(r.call(SCE_NGS_SYSTEM_RELEASE, [system, 0, 0, 0]), 0);
    assert_eq!(r.kernel.ngs().live_objects(), 0);
    assert_eq!(
        r.call(SCE_NGS_SYSTEM_RELEASE, [system, 0, 0, 0]),
        0x804a_000c
    );
    // Everything is reusable: far more cycles than there are slots.
    for _ in 0..600 {
        let system = r.system();
        let rack = r.rack(system, 8);
        let voice = r.voice(rack, 0);
        assert_eq!(r.call(SCE_NGS_VOICE_LOCK_PARAMS, [voice, 0, 0, OUT]), 0);
        assert_eq!(r.call(SCE_NGS_SYSTEM_RELEASE, [system, 0, 0, 0]), 0);
    }
    // The first buffer slot was given back and handed out again.
    let system = r.system();
    let rack = r.rack(system, 1);
    let voice = r.voice(rack, 0);
    r.call(SCE_NGS_VOICE_LOCK_PARAMS, [voice, 0, 0, OUT]);
    assert_eq!(r.memory.read_u32(OUT).unwrap(), buffer);
}

#[test]
fn a_rack_needs_a_known_system_and_a_sensible_voice_count() {
    let mut r = Rig::new();
    let system = r.system();
    r.memory.write_u32(P + 4, 2).unwrap();
    assert_eq!(
        r.call(SCE_NGS_RACK_INIT, [system + 0x40, 0, P, OUT]),
        0x804a_000c
    );
    for count in [0, 257] {
        r.memory.write_u32(P + 4, count).unwrap();
        assert_eq!(
            r.call(SCE_NGS_RACK_INIT, [system, 0, P, OUT]),
            0x804a_0002,
            "{count} voices"
        );
    }
    assert_eq!(
        r.kernel.ngs().live_objects(),
        1,
        "the failures left nothing behind"
    );
}

#[test]
fn patches_connect_two_voices_and_can_be_removed() {
    let mut r = Rig::new();
    let system = r.system();
    let rack = r.rack(system, 2);
    let (a, b) = (r.voice(rack, 0), r.voice(rack, 1));
    // SceNgsPatchSetupInfo: source voice, output index, sub index, destination voice, input index.
    for (i, w) in [a, 0, 0xffff_ffff, b, 0].iter().enumerate() {
        r.memory.write_u32(P + 4 * i as u32, *w).unwrap();
    }
    assert_eq!(r.call(SCE_NGS_PATCH_CREATE_ROUTING, [P, OUT, 0, 0]), 0);
    let patch = r.memory.read_u32(OUT).unwrap();
    assert_eq!(
        r.call(SCE_NGS_VOICE_PATCH_SET_VOLUMES_MATRIX, [patch, 0, 0, 0]),
        0
    );
    assert_eq!(r.call(SCE_NGS_PATCH_REMOVE_ROUTING, [patch, 0, 0, 0]), 0);
    assert_eq!(
        r.call(SCE_NGS_PATCH_REMOVE_ROUTING, [patch, 0, 0, 0]),
        0x804a_000c
    );
    r.memory.write_u32(P + 12, 0xdead_beef).unwrap();
    assert_eq!(
        r.call(SCE_NGS_PATCH_CREATE_ROUTING, [P, OUT, 0, 0]),
        0x804a_000c,
        "unknown destination"
    );
}

#[test]
fn there_are_no_presets() {
    let mut r = Rig::new();
    let system = r.system();
    r.memory.write_u32(OUT, 9).unwrap();
    assert_eq!(
        r.call(SCE_NGS_MODULE_GET_NUM_PRESETS, [system, 0, OUT, 0]),
        0
    );
    assert_eq!(r.memory.read_u32(OUT).unwrap(), 0);
    assert_eq!(
        r.call(SCE_NGS_MODULE_GET_PRESET, [system, 0, 0, OUT]),
        0x804a_0002
    );
}

#[test]
fn a_recycled_parameter_slot_starts_zeroed() {
    let mut r = Rig::new();
    let system = r.system();
    let rack = r.rack(system, 1);
    let voice = r.voice(rack, 0);
    r.call(SCE_NGS_VOICE_LOCK_PARAMS, [voice, 0, 0, OUT]);
    let buffer = r.memory.read_u32(OUT).unwrap();
    r.memory.write_u32(buffer, 0xdead_beef).unwrap();
    assert_eq!(r.call(SCE_NGS_RACK_RELEASE, [rack, 0, 0, 0]), 0);
    let rack = r.rack(system, 1);
    let voice = r.voice(rack, 0);
    r.call(SCE_NGS_VOICE_LOCK_PARAMS, [voice, 0, 0, OUT]);
    assert_eq!(
        r.memory.read_u32(OUT).unwrap(),
        buffer,
        "the slot was recycled"
    );
    assert_eq!(r.memory.read_u32(buffer).unwrap(), 0, "and cleared");
    // Locking again does not wipe what the voice wrote.
    r.memory.write_u32(buffer, 7).unwrap();
    r.call(SCE_NGS_VOICE_LOCK_PARAMS, [voice, 0, 0, OUT]);
    assert_eq!(r.memory.read_u32(buffer).unwrap(), 7);
}

#[test]
fn releasing_a_rack_ends_its_patches_and_frees_their_handles() {
    let mut r = Rig::new();
    let system = r.system();
    let rack = r.rack(system, 2);
    let (a, b) = (r.voice(rack, 0), r.voice(rack, 1));
    for (i, w) in [a, 0, 0xffff_ffff, b, 0].iter().enumerate() {
        r.memory.write_u32(P + 4 * i as u32, *w).unwrap();
    }
    r.call(SCE_NGS_PATCH_CREATE_ROUTING, [P, OUT, 0, 0]);
    let patch = r.memory.read_u32(OUT).unwrap();
    assert_eq!(r.call(SCE_NGS_RACK_RELEASE, [rack, 0, 0, 0]), 0);
    assert_eq!(
        r.call(SCE_NGS_PATCH_GET_INFO, [patch, OUT, 0, 0]),
        0x804a_000c
    );
    assert_eq!(r.kernel.ngs().live_objects(), 1, "only the system is left");
}

#[test]
fn patch_info_reports_the_route_and_the_setup() {
    let mut r = Rig::new();
    let system = r.system();
    let rack = r.rack(system, 2);
    let (a, b) = (r.voice(rack, 0), r.voice(rack, 1));
    for (i, w) in [a, 3, 0xffff_ffff, b, 2].iter().enumerate() {
        r.memory.write_u32(P + 4 * i as u32, *w).unwrap();
    }
    r.call(SCE_NGS_PATCH_CREATE_ROUTING, [P, OUT, 0, 0]);
    let patch = r.memory.read_u32(OUT).unwrap();
    let (route, setup) = (STACK + 0x500, STACK + 0x600);
    r.memory.write(route, &[0xff; 0x18]).unwrap();
    assert_eq!(r.call(SCE_NGS_PATCH_GET_INFO, [patch, route, setup, 0]), 0);
    assert_eq!(
        r.memory.read(route, 0x18).unwrap(),
        [0u8; 0x18],
        "zero gains, no channels"
    );
    let words: Vec<u32> = (0..5)
        .map(|i| r.memory.read_u32(setup + 4 * i).unwrap())
        .collect();
    assert_eq!(words, [a, 3, 0xffff_ffff, b, 2]);
    // The setup is optional.
    assert_eq!(r.call(SCE_NGS_PATCH_GET_INFO, [patch, route, 0, 0]), 0);
}

#[test]
fn without_the_trace_nothing_is_recorded() {
    let mut r = Rig::new();
    let system = r.system();
    r.rack(system, 1);
    assert!(r.kernel.take_ngs_trace().is_empty());
}

#[test]
fn the_trace_names_a_rack_by_its_definition_and_records_parameters_as_they_change() {
    let mut r = Rig::new();
    r.kernel.trace_ngs(true);
    let master = r.call(SCE_NGS_VOICE_DEF_GET_MASTER_BUSS, [0; 4]);
    let system = r.system();
    // SceNgsRackDescription: definition, voices, channels, patches per input, patches per output, user data.
    for (i, w) in [master, 1, 2, 0, 1, 0].iter().enumerate() {
        r.memory.write_u32(P + 4 * i as u32, *w).unwrap();
    }
    assert_eq!(r.call(SCE_NGS_RACK_INIT, [system, 0, P, OUT]), 0);
    let rack = r.memory.read_u32(OUT).unwrap();
    let voice = r.voice(rack, 0);
    let trace = r.kernel.take_ngs_trace().join("\n");
    assert!(
        trace.contains(&format!(
            "rack {rack:#x} master: 1 voices of 2 channels, 0 patches per input, 1 per output"
        )),
        "{trace}"
    );
    // A parameter block: SceNgsParamsDescriptor (id, size from the id), then the module's own words.
    assert_eq!(
        r.call(SCE_NGS_VOICE_LOCK_PARAMS, [voice, 0, 0x1234, OUT]),
        0
    );
    let params = r.memory.read_u32(OUT).unwrap();
    for (i, w) in [0x1234, 12, 0xdead_beef].iter().enumerate() {
        r.kernel_memory_write(params + 4 * i as u32, *w);
    }
    assert_eq!(r.call(SCE_NGS_VOICE_UNLOCK_PARAMS, [voice, 0, 0, 0]), 0);
    assert_eq!(
        r.kernel.take_ngs_trace(),
        vec![
            format!("lock {voice:#x} master module 0 interface 0x1234"),
            format!("params {voice:#x} master module 0: 00001234 0000000c deadbeef"),
        ]
    );
    // Unlocked again unchanged: nothing new.
    assert_eq!(
        r.call(SCE_NGS_VOICE_LOCK_PARAMS, [voice, 0, 0x1234, OUT]),
        0
    );
    assert_eq!(r.call(SCE_NGS_VOICE_UNLOCK_PARAMS, [voice, 0, 0, 0]), 0);
    assert!(r.kernel.take_ngs_trace().is_empty());
}

#[test]
fn a_state_read_is_traced_once_for_each_voice_module_and_size() {
    let mut r = Rig::new();
    r.kernel.trace_ngs(true);
    let system = r.system();
    let rack = r.rack(system, 1);
    let voice = r.voice(rack, 0);
    r.kernel.take_ngs_trace();
    for _ in 0..3 {
        assert_eq!(
            r.call(SCE_NGS_VOICE_GET_STATE_DATA, [voice, 1, OUT, 0x20]),
            0
        );
        assert_eq!(r.call(SCE_NGS_SYSTEM_UPDATE, [system, 0, 0, 0]), 0);
    }
    assert_eq!(
        r.kernel.take_ngs_trace(),
        vec![
            format!("state {voice:#x} ? module 1 size 0x20"),
            format!("update {system:#x}"),
        ]
    );
}

#[test]
fn a_refused_rack_is_traced_with_its_error() {
    let mut r = Rig::new();
    r.kernel.trace_ngs(true);
    let system = r.system();
    r.kernel.take_ngs_trace();
    r.memory.write_u32(P + 4, 0).unwrap();
    assert_eq!(
        r.call(SCE_NGS_RACK_INIT, [system, 0, P, OUT]),
        ERR_INVALID_PARAM
    );
    assert_eq!(
        r.kernel.take_ngs_trace(),
        vec![format!("rack for system {system:#x} -> 0x804a0002")]
    );
}

#[test]
fn a_failed_call_does_not_hide_the_same_call_succeeding_later() {
    let mut r = Rig::new();
    r.kernel.trace_ngs(true);
    // The handle the first voice will get: system, rack, then its voice.
    let voice = 0x6010_1080;
    assert_eq!(
        r.call(SCE_NGS_VOICE_GET_STATE_DATA, [voice, 1, OUT, 0x20]),
        ERR_INVALID_HANDLE
    );
    let system = r.system();
    let rack = r.rack(system, 1);
    assert_eq!(r.voice(rack, 0), voice);
    r.kernel.take_ngs_trace();
    assert_eq!(
        r.call(SCE_NGS_VOICE_GET_STATE_DATA, [voice, 1, OUT, 0x20]),
        0
    );
    assert_eq!(
        r.kernel.take_ngs_trace(),
        vec![format!("state {voice:#x} ? module 1 size 0x20")]
    );
}

#[test]
fn a_callback_with_new_data_is_traced_again() {
    let mut r = Rig::new();
    r.kernel.trace_ngs(true);
    let system = r.system();
    let rack = r.rack(system, 1);
    let voice = r.voice(rack, 0);
    r.kernel.take_ngs_trace();
    for data in [0x10, 0x20] {
        assert_eq!(
            r.call(
                SCE_NGS_VOICE_SET_MODULE_CALLBACK,
                [voice, 0, 0x8100_0001, data]
            ),
            0
        );
    }
    assert_eq!(r.kernel.take_ngs_trace().len(), 2);
}

#[test]
fn a_patch_made_again_on_a_recycled_handle_has_its_gains_traced_again() {
    let mut r = Rig::new();
    r.kernel.trace_ngs(true);
    let system = r.system();
    let rack = r.rack(system, 2);
    let (a, b) = (r.voice(rack, 0), r.voice(rack, 1));
    for (i, w) in [a, 0, 0, b, 0].iter().enumerate() {
        r.memory.write_u32(P + 0x40 + 4 * i as u32, *w).unwrap();
    }
    for (i, g) in [1.0f32, 0.0, 0.0, 1.0].iter().enumerate() {
        r.memory
            .write_u32(P + 0x80 + 4 * i as u32, g.to_bits())
            .unwrap();
    }
    let mut patches = Vec::new();
    for _ in 0..2 {
        assert_eq!(
            r.call(SCE_NGS_PATCH_CREATE_ROUTING, [P + 0x40, OUT, 0, 0]),
            0
        );
        let patch = r.memory.read_u32(OUT).unwrap();
        r.kernel.take_ngs_trace();
        assert_eq!(
            r.call(
                SCE_NGS_VOICE_PATCH_SET_VOLUMES_MATRIX,
                [patch, P + 0x80, 0, 0]
            ),
            0
        );
        assert_eq!(
            r.kernel.take_ngs_trace(),
            vec![format!("matrix {patch:#x}: 1 0 0 1")]
        );
        assert_eq!(r.call(SCE_NGS_PATCH_REMOVE_ROUTING, [patch, 0, 0, 0]), 0);
        patches.push(patch);
    }
    assert_eq!(patches[0], patches[1], "the handle is recycled");
}

// ---- Voices that play: the parameter layouts are those measured in docs/ngs.md. ----

/// Guest memory for sample data.
const DATA: u32 = 0x7100_0000;
const STATE_ACTIVE: u32 = 1;
const STATE_PAUSED: u32 = 0x20;

struct Mix {
    r: Rig,
    system: u32,
    master: u32,
}

impl Mix {
    /// A system with a master bus.
    fn new() -> Mix {
        let mut r = Rig::new();
        r.memory.map(DATA, 0x2_0000).unwrap();
        let system = r.system();
        let master = Mix::first_voice(&mut r, system, SCE_NGS_VOICE_DEF_GET_MASTER_BUSS);
        Mix { r, system, master }
    }

    fn first_voice(r: &mut Rig, system: u32, definition: u32) -> u32 {
        let definition = r.call(definition, [0; 4]);
        r.memory.write_u32(P, definition).unwrap();
        let rack = r.rack(system, 1);
        r.voice(rack, 0)
    }

    fn voice(&mut self, definition: u32) -> u32 {
        Mix::first_voice(&mut self.r, self.system, definition)
    }

    /// Writes a voice module's parameter words, the way the game does: lock, write, unlock.
    fn params(&mut self, voice: u32, module: u32, words: &[u32]) {
        assert_eq!(
            self.r
                .call(SCE_NGS_VOICE_LOCK_PARAMS, [voice, module, words[0], OUT]),
            0
        );
        let at = self.r.memory.read_u32(OUT).unwrap();
        for (i, w) in words.iter().enumerate() {
            self.r.memory.write_u32(at + 4 * i as u32, *w).unwrap();
        }
        assert_eq!(
            self.r.call(SCE_NGS_VOICE_UNLOCK_PARAMS, [voice, 0, 0, 0]),
            0
        );
    }

    /// A PCM voice (template 1) playing stereo 16-bit `buffers` of (address, bytes, next buffer) at `frequency`.
    fn pcm(&mut self, buffers: &[(u32, u32, i16)], frequency: f32) -> u32 {
        let voice = self.voice(SCE_NGS_VOICE_DEF_GET_TEMPLATE1);
        let mut words = vec![0u32; 21];
        words[0] = 0x0101_5ce6;
        words[1] = 0x54;
        for (i, &(address, size, next)) in buffers.iter().enumerate() {
            words[2 + 3 * i] = address;
            words[3 + 3 * i] = size;
            words[4 + 3 * i] = (next as u16 as u32) << 16;
        }
        words[14] = frequency.to_bits();
        words[15] = 1.0f32.to_bits();
        words[19] = 0x0001_0002;
        self.params(voice, 0, &words);
        voice
    }

    /// A patch from `voice` to the master bus with `gains` (`matrix[in][out]`, row by row).
    fn patch(&mut self, voice: u32, gains: Option<[f32; 4]>) -> u32 {
        self.patch_between(voice, self.master, gains)
    }

    /// A patch from `voice` to `to` with `gains`.
    fn patch_between(&mut self, voice: u32, to: u32, gains: Option<[f32; 4]>) -> u32 {
        for (i, w) in [voice, 0, 0, to, 0].iter().enumerate() {
            self.r
                .memory
                .write_u32(P + 0x40 + 4 * i as u32, *w)
                .unwrap();
        }
        assert_eq!(
            self.r
                .call(SCE_NGS_PATCH_CREATE_ROUTING, [P + 0x40, OUT, 0, 0]),
            0
        );
        let patch = self.r.memory.read_u32(OUT).unwrap();
        if let Some(gains) = gains {
            for (i, g) in gains.iter().enumerate() {
                self.r
                    .memory
                    .write_u32(P + 0x80 + 4 * i as u32, g.to_bits())
                    .unwrap();
            }
            assert_eq!(
                self.r.call(
                    SCE_NGS_VOICE_PATCH_SET_VOLUMES_MATRIX,
                    [patch, P + 0x80, 0, 0]
                ),
                0
            );
        }
        patch
    }

    fn play(&mut self, voice: u32) {
        assert_eq!(self.r.call(SCE_NGS_VOICE_PLAY, [voice, 0, 0, 0]), 0);
    }

    /// One grain, and the master bus's output for it: 256 stereo frames.
    fn update(&mut self) -> Vec<[i16; 2]> {
        assert_eq!(
            self.r.call(SCE_NGS_SYSTEM_UPDATE, [self.system, 0, 0, 0]),
            0
        );
        assert_eq!(
            self.r.call(
                SCE_NGS_VOICE_GET_STATE_DATA,
                [self.master, 1, DATA + 0x1_f000, 0x400]
            ),
            0
        );
        let bytes = self.r.memory.read(DATA + 0x1_f000, 0x400).unwrap();
        bytes
            .chunks(4)
            .map(|f| {
                [
                    i16::from_le_bytes([f[0], f[1]]),
                    i16::from_le_bytes([f[2], f[3]]),
                ]
            })
            .collect()
    }

    fn state(&mut self, voice: u32) -> u32 {
        assert_eq!(self.r.call(SCE_NGS_VOICE_GET_INFO, [voice, OUT, 0, 0]), 0);
        self.r.memory.read_u32(OUT).unwrap()
    }

    /// Stereo 16-bit frames at `address`.
    fn samples(&mut self, address: u32, frames: &[[i16; 2]]) {
        for (i, f) in frames.iter().enumerate() {
            let at = address + 4 * i as u32;
            self.r.memory.write_u16(at, f[0] as u16).unwrap();
            self.r.memory.write_u16(at + 2, f[1] as u16).unwrap();
        }
    }
}

/// 256 frames whose left channel counts up from `from` and whose right channel is the negative.
fn ramp(from: i16) -> Vec<[i16; 2]> {
    (0..256).map(|i| [from + i, -(from + i)]).collect()
}

#[test]
fn a_played_voice_is_active_until_it_is_killed() {
    let mut m = Mix::new();
    let voice = m.pcm(&[], 48000.0);
    assert_eq!(m.state(voice), 0);
    m.play(voice);
    assert_eq!(m.state(voice), STATE_ACTIVE);
    assert_eq!(m.r.call(SCE_NGS_VOICE_PAUSE, [voice, 0, 0, 0]), 0);
    assert_eq!(m.state(voice), STATE_ACTIVE | STATE_PAUSED);
    assert_eq!(m.r.call(SCE_NGS_VOICE_RESUME, [voice, 0, 0, 0]), 0);
    assert_eq!(m.state(voice), STATE_ACTIVE);
    assert_eq!(m.r.call(SCE_NGS_VOICE_KILL, [voice, 0, 0, 0]), 0);
    assert_eq!(m.state(voice), 0);
}

#[test]
fn a_pcm_voice_reaches_the_master_bus_through_its_patch_gains() {
    let mut m = Mix::new();
    m.samples(DATA, &ramp(100));
    let voice = m.pcm(&[(DATA, 0x400, -1)], 48000.0);
    m.patch(voice, Some([0.5, 0.0, 0.0, 1.0]));
    m.play(voice);
    let out = m.update();
    let want: Vec<[i16; 2]> = ramp(100).iter().map(|f| [f[0] / 2, f[1]]).collect();
    assert_eq!(out, want);
}

#[test]
fn a_patch_whose_gains_were_never_set_carries_nothing() {
    let mut m = Mix::new();
    m.samples(DATA, &ramp(100));
    let voice = m.pcm(&[(DATA, 0x400, -1)], 48000.0);
    m.patch(voice, None);
    m.play(voice);
    assert_eq!(m.update(), vec![[0, 0]; 256]);
}

#[test]
fn a_voice_plays_its_buffers_in_turn_and_ends_after_the_last() {
    let mut m = Mix::new();
    m.samples(DATA, &ramp(1));
    m.samples(DATA + 0x400, &ramp(1000));
    let voice = m.pcm(&[(DATA, 0x400, 1), (DATA + 0x400, 0x400, -1)], 48000.0);
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    assert_eq!(m.update(), ramp(1));
    assert_eq!(m.state(voice), STATE_ACTIVE);
    assert_eq!(m.update(), ramp(1000));
    assert_eq!(m.update(), vec![[0, 0]; 256]);
    assert_eq!(
        m.state(voice),
        0,
        "a voice that ran out of buffers is available again"
    );
}

#[test]
fn a_buffer_whose_next_is_an_earlier_one_plays_round_again() {
    let mut m = Mix::new();
    m.samples(DATA, &ramp(1));
    m.samples(DATA + 0x400, &ramp(1000));
    let voice = m.pcm(&[(DATA, 0x400, 1), (DATA + 0x400, 0x400, 0)], 48000.0);
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    for want in [ramp(1), ramp(1000), ramp(1)] {
        assert_eq!(m.update(), want);
    }
}

#[test]
fn a_paused_voice_holds_its_place() {
    let mut m = Mix::new();
    m.samples(DATA, &ramp(1));
    m.samples(DATA + 0x400, &ramp(1000));
    let voice = m.pcm(&[(DATA, 0x400, 1), (DATA + 0x400, 0x400, -1)], 48000.0);
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    assert_eq!(m.update(), ramp(1));
    assert_eq!(m.r.call(SCE_NGS_VOICE_PAUSE, [voice, 0, 0, 0]), 0);
    assert_eq!(m.update(), vec![[0, 0]; 256]);
    assert_eq!(m.r.call(SCE_NGS_VOICE_RESUME, [voice, 0, 0, 0]), 0);
    assert_eq!(m.update(), ramp(1000));
}

#[test]
fn a_voice_at_half_the_systems_rate_plays_at_half_speed() {
    let mut m = Mix::new();
    let frames: Vec<[i16; 2]> = (0..256).map(|i| [i * 100, 0]).collect();
    m.samples(DATA, &frames);
    let voice = m.pcm(&[(DATA, 0x400, -1)], 24000.0);
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    let out = m.update();
    assert_eq!(&out[..5], &[[0, 0], [50, 0], [100, 0], [150, 0], [200, 0]]);
}

#[test]
fn voices_patched_to_the_master_bus_are_summed() {
    let mut m = Mix::new();
    m.samples(DATA, &ramp(100));
    m.samples(DATA + 0x400, &ramp(1000));
    for at in [DATA, DATA + 0x400] {
        let voice = m.pcm(&[(at, 0x400, -1)], 48000.0);
        m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
        m.play(voice);
    }
    let want: Vec<[i16; 2]> = (0..256).map(|i| [1100 + 2 * i, -(1100 + 2 * i)]).collect();
    assert_eq!(m.update(), want);
}

#[test]
fn an_atrac9_voice_whose_data_does_not_decode_ends() {
    let mut m = Mix::new();
    let voice = m.voice(SCE_NGS_VOICE_DEF_GET_ATRAC9_VOICE);
    m.r.memory.fill(DATA, 0, 0x600).unwrap();
    let mut words = vec![0u32; 24];
    words[0] = 0x0101_5caa;
    words[1] = 0x60;
    words[2] = DATA;
    words[3] = 0x600;
    words[4] = 0xffff_0000;
    words[18] = 48000.0f32.to_bits();
    words[19] = 1.0f32.to_bits();
    words[22] = 0x0001_0002;
    words[23] = 0xf00f_74fe;
    m.params(voice, 0, &words);
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    assert_eq!(m.update(), vec![[0, 0]; 256]);
    assert_eq!(m.state(voice), 0);
}

/// The config and the data of the first stream in `dir`, by name (`crates/atrac9/tools/extract.py` writes
/// `2ch_NN.at9`), that is stereo, has 256-sample frames in 512-byte superframes of more than one frame (as the game's music, `f00f74fe`) and
/// holds at least 0xc00 bytes.
fn reference_stream(dir: &std::ffi::OsStr) -> Option<([u8; 4], Vec<u8>)> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "at9"))
        .collect();
    names.sort();
    names.iter().find_map(|p| {
        let bytes = std::fs::read(p).ok()?;
        let fmt_at = bytes.windows(4).position(|w| w == b"fmt ")? + 8;
        let data_at = bytes.windows(4).position(|w| w == b"data")? + 8;
        let config: [u8; 4] = bytes.get(fmt_at + 44..fmt_at + 48)?.try_into().ok()?;
        let info = atrac9::Decoder::new(config).ok()?.info();
        let fits = info.channels == 2
            && info.frames_per_superframe > 1
            && info.frame_samples == 256
            && info.superframe_bytes == 512
            && bytes.len() >= data_at + 0xc00;
        fits.then(|| (config, bytes[data_at..].to_vec()))
    })
}

/// With `MURAMASA_AT9_DIR` naming the ATRAC9 reference files (see `crates/atrac9/tools/README.md`; the first that
/// [`reference_stream`] takes is used, and its first 0xc00 bytes), an ATRAC9 voice
/// plays a real stream: what the master bus gives is the decoder's output after the buffer's start skip.
#[test]
fn an_atrac9_voice_plays_its_stream_after_the_start_skip() {
    let Some(dir) = std::env::var_os("MURAMASA_AT9_DIR") else {
        eprintln!("skipped: MURAMASA_AT9_DIR is not set");
        return;
    };
    let Some((config, stream)) = reference_stream(&dir) else {
        panic!("MURAMASA_AT9_DIR holds no stereo .at9 file of 256-sample frames, 512-byte superframes and 0xc00 bytes");
    };
    let stream = &stream[..0xc00];
    let mut decoder = atrac9::Decoder::new(config).unwrap();
    let mut want = Vec::new();
    let mut at = 0;
    let mut out = vec![0i16; 512];
    while at < stream.len() {
        at += decoder.decode_frame(&stream[at..], &mut out).unwrap();
        want.extend(out.chunks(2).map(|f| [f[0], f[1]]));
    }
    let want = &want[256..];

    let mut m = Mix::new();
    let voice = m.voice(SCE_NGS_VOICE_DEF_GET_ATRAC9_VOICE);
    m.r.memory.write(DATA, stream).unwrap();
    let mut words = vec![0u32; 24];
    words[0] = 0x0101_5caa;
    words[1] = 0x60;
    // Two buffers of three superframes each, as the game streams; the first skips the encoder's delay.
    words[2..6].copy_from_slice(&[DATA, 0x600, 0x0001_0000, 0x0000_0100]);
    words[6..10].copy_from_slice(&[DATA + 0x600, 0x600, 0xffff_0000, 0]);
    words[18] = 48000.0f32.to_bits();
    words[19] = 1.0f32.to_bits();
    words[22] = 0x0001_0002;
    words[23] = u32::from_le_bytes(config);
    m.params(voice, 0, &words);
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    let mut got = Vec::new();
    while got.len() < want.len() {
        got.extend(m.update());
    }
    assert_eq!(&got[..want.len()], want);
    assert_eq!(m.update(), vec![[0, 0]; 256]);
    assert_eq!(m.state(voice), 0);
}

#[test]
fn the_word_after_the_frequency_scales_the_playback_rate() {
    let mut m = Mix::new();
    let frames: Vec<[i16; 2]> = (0..256).map(|i| [i * 100, 0]).collect();
    m.samples(DATA, &frames);
    let voice = m.pcm(&[(DATA, 0x400, -1)], 48000.0);
    // As the game sets its sound effects: 48000 Hz, scaled by about a half.
    m.params(voice, 0, &{
        let mut words = vec![0u32; 21];
        words[..5].copy_from_slice(&[0x0101_5ce6, 0x54, DATA, 0x400, 0xffff_0000]);
        words[14] = 48000.0f32.to_bits();
        words[15] = 0.5f32.to_bits();
        words[19] = 0x0001_0002;
        words
    });
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    let out = m.update();
    assert_eq!(&out[..5], &[[0, 0], [50, 0], [100, 0], [150, 0], [200, 0]]);
}

#[test]
fn a_mono_voice_plays_its_samples_on_both_channels() {
    let mut m = Mix::new();
    let samples: Vec<[i16; 2]> = (0..128).map(|i| [2 * i, 2 * i + 1]).collect();
    m.samples(DATA, &samples);
    let voice = m.pcm(&[(DATA, 0x200, -1)], 48000.0);
    m.params(voice, 0, &{
        let mut words = vec![0u32; 21];
        words[..5].copy_from_slice(&[0x0101_5ce6, 0x54, DATA, 0x200, 0xffff_0000]);
        words[14] = 48000.0f32.to_bits();
        words[15] = 1.0f32.to_bits();
        // Mono 16-bit samples: the channel count with the PCM format (inferred: the game sets none).
        words[19] = 0x0001_0001;
        words
    });
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    let out = m.update();
    let want: Vec<[i16; 2]> = (0..256).map(|i| [i, i]).collect();
    assert_eq!(out, want);
}

/// A template 1 voice playing the HE-VAG `frames` (16 bytes each, mono), as the game sets its sound effects.
fn hevag(m: &mut Mix, frames: &[[u8; 16]]) -> u32 {
    let bytes: Vec<u8> = frames.iter().flatten().copied().collect();
    m.r.memory.write(DATA, &bytes).unwrap();
    let voice = m.voice(SCE_NGS_VOICE_DEF_GET_TEMPLATE1);
    let mut words = vec![0u32; 21];
    words[..5].copy_from_slice(&[0x0101_5ce6, 0x54, DATA, bytes.len() as u32, 0xffff_0000]);
    words[14] = 48000.0f32.to_bits();
    words[15] = 1.0f32.to_bits();
    words[19] = 0x0100_0001;
    m.params(voice, 0, &words);
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    voice
}

/// A frame: filter and shift in its first byte, the filter's high bits and the flag in its second, then 28 4-bit
/// codes, low nibble first.
fn frame(filter: u8, shift: u8, flag: u8, codes: &[i8]) -> [u8; 16] {
    let mut f = [0u8; 16];
    f[0] = (filter & 0xf) << 4 | shift;
    f[1] = (filter & 0xf0) | flag;
    for (i, &c) in codes.iter().enumerate() {
        f[2 + i / 2] |= ((c as u8) & 0xf) << (4 * (i % 2));
    }
    f
}

fn mono(samples: &[i16]) -> Vec<[i16; 2]> {
    samples.iter().map(|&s| [s, s]).collect()
}

#[test]
fn a_hevag_voice_decodes_its_frames_with_their_filter_and_shift() {
    let mut m = Mix::new();
    // Filter 1 (0.9375 of the last sample), shift 0: a code of 1 is 4096, then it decays.
    hevag(&mut m, &[frame(1, 0, 0, &[1]), frame(1, 12, 0, &[1])]);
    let out = m.update();
    assert_eq!(&out[..4], &mono(&[4096, 3840, 3600, 3375])[..]);
    // The second frame keeps the history and shifts its code of 1 down to 1.
    // Sample 27, the frame's last, is 4096 decayed 27 times.
    let last = (0..27).fold(4096i32, |h, _| (h as f32 * 0.9375) as i32);
    assert_eq!(out[28], [(1 + (last as f32 * 0.9375) as i32) as i16; 2]);
}

#[test]
fn the_second_byte_of_a_hevag_frame_extends_its_filter_index() {
    let mut m = Mix::new();
    hevag(&mut m, &[frame(32, 0, 0, &[1])]);
    assert_eq!(
        &m.update()[..6],
        &mono(&[4096, -83, -1359, -191, 189, 147])[..]
    );
}

#[test]
fn a_hevag_frame_flagged_7_is_silence() {
    let mut m = Mix::new();
    hevag(&mut m, &[frame(0, 0, 7, &[1; 28]), frame(0, 0, 0, &[1])]);
    let out = m.update();
    assert_eq!(&out[..28], &mono(&[0; 28])[..]);
    assert_eq!(out[28], [4096, 4096]);
}

#[test]
fn a_patch_pans_a_mono_voice_with_the_first_row_of_its_gains() {
    let mut m = Mix::new();
    let samples: Vec<[i16; 2]> = (0..128).map(|_| [1000, 1000]).collect();
    m.samples(DATA, &samples);
    let voice = m.pcm(&[(DATA, 0x200, -1)], 48000.0);
    m.params(voice, 0, &{
        let mut words = vec![0u32; 21];
        words[..5].copy_from_slice(&[0x0101_5ce6, 0x54, DATA, 0x200, 0xffff_0000]);
        words[14] = 48000.0f32.to_bits();
        words[15] = 1.0f32.to_bits();
        words[19] = 0x0001_0001;
        words
    });
    // As the game pans its mono sound effects: the input's gains to the left and to the right.
    m.patch(voice, Some([0.25, 0.5, 0.0, 0.0]));
    m.play(voice);
    assert_eq!(m.update()[0], [250, 500]);
}

/// A template 1 voice playing 16-bit stereo `buffers` of (address, bytes, links word), at `pitch` times 48 kHz.
fn linked(m: &mut Mix, buffers: &[(u32, u32, u32)], pitch: f32) -> u32 {
    let voice = m.voice(SCE_NGS_VOICE_DEF_GET_TEMPLATE1);
    play_linked(m, voice, buffers, pitch);
    voice
}

/// Plays `voice`, a template 1 voice, as [`linked`] does.
fn play_linked(m: &mut Mix, voice: u32, buffers: &[(u32, u32, u32)], pitch: f32) {
    let mut words = vec![0u32; 21];
    words[0] = 0x0101_5ce6;
    words[1] = 0x54;
    for (i, &(address, size, links)) in buffers.iter().enumerate() {
        words[2 + 3 * i..5 + 3 * i].copy_from_slice(&[address, size, links]);
    }
    words[14] = 48000.0f32.to_bits();
    words[15] = pitch.to_bits();
    words[19] = 0x0001_0002;
    m.params(voice, 0, &words);
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
}

#[test]
fn a_ring_of_buffers_too_small_for_a_frame_ends_the_voice() {
    let mut m = Mix::new();
    let voice = linked(&mut m, &[(DATA, 2, 0x0001_0000), (DATA + 4, 2, 0)], 1.0);
    assert_eq!(m.update(), vec![[0, 0]; 256]);
    assert_eq!(m.state(voice), 0);
}

#[test]
fn a_huge_playback_rate_is_held_to_a_bound() {
    let mut m = Mix::new();
    m.samples(DATA, &ramp(1));
    // A buffer that plays round forever, at a billion times its rate: the update still returns.
    let voice = linked(&mut m, &[(DATA, 0x400, 0)], 1.0e9);
    m.update();
    assert_eq!(m.state(voice), STATE_ACTIVE);
}

#[test]
fn a_buffer_that_loops_without_end_plays_on() {
    let mut m = Mix::new();
    m.samples(DATA, &[[7, -7]]);
    // One frame, looped forever (a loop count of -1): more loops than a 16-bit count holds.
    let voice = linked(&mut m, &[(DATA, 4, 0xffff_ffff)], 1.0);
    for _ in 0..130 {
        assert_eq!(m.update()[255], [7, -7]);
    }
    assert_eq!(m.state(voice), STATE_ACTIVE);
}

/// With `MURAMASA_AT9_DIR` set: a voice whose config changes mid-superframe to one of shorter superframes starts a new
/// superframe where it stands, instead of reading back from the old one's start; the stream then plays on if it
/// decodes there under the new config, and ends if not, and the update returns either way.
#[test]
fn an_atrac9_voice_whose_config_changes_mid_superframe_starts_a_new_superframe() {
    let Some(dir) = std::env::var_os("MURAMASA_AT9_DIR") else {
        eprintln!("skipped: MURAMASA_AT9_DIR is not set");
        return;
    };
    let (config, stream) = reference_stream(&dir).expect("no fitting stream in MURAMASA_AT9_DIR");
    let mut m = Mix::new();
    let voice = m.voice(SCE_NGS_VOICE_DEF_GET_ATRAC9_VOICE);
    m.r.memory.write(DATA, &stream[..0xc00]).unwrap();
    let mut words = vec![0u32; 24];
    words[0] = 0x0101_5caa;
    words[1] = 0x60;
    words[2] = DATA;
    words[3] = 0xc00;
    words[4] = 0xffff_0000;
    words[18] = 48000.0f32.to_bits();
    words[19] = 1.0f32.to_bits();
    words[22] = 0x0001_0002;
    words[23] = u32::from_le_bytes(config);
    m.params(voice, 0, &words);
    m.patch(voice, Some([1.0, 0.0, 0.0, 1.0]));
    m.play(voice);
    m.update();
    assert_eq!(m.state(voice), STATE_ACTIVE);
    // One frame a superframe now (the superframe index, bits 3-4 of the last byte, cleared): 128 bytes.
    words[23] = u32::from_le_bytes(config) & !(0x18 << 24);
    assert_ne!(words[23], u32::from_le_bytes(config));
    m.params(voice, 0, &words);
    m.update();
    // The first grain decoded two frames (it renders 256 and looks one ahead), so the next superframe starts after
    // them; the voice plays on exactly when the stream decodes there under the new config.
    let frame_bytes = atrac9::Decoder::new(config).unwrap().info().frame_bytes;
    let mut decoder = atrac9::Decoder::new(words[23].to_le_bytes()).unwrap();
    let mut out = vec![0i16; 2 * decoder.info().frame_samples];
    let decodes = decoder
        .decode_frame(&stream[2 * frame_bytes..0xc00], &mut out)
        .is_ok();
    assert_eq!(m.state(voice), if decodes { STATE_ACTIVE } else { 0 });
}

#[test]
fn a_buffer_running_past_the_top_of_the_address_space_ends_the_voice() {
    let mut m = Mix::new();
    let voice = linked(&mut m, &[(0xffff_fffc, 0x100, 0xffff_0000)], 1.0);
    assert_eq!(m.update(), vec![[0, 0]; 256]);
    assert_eq!(m.state(voice), 0);
}

#[test]
fn a_buffer_ending_at_the_top_of_the_address_space_plays() {
    let mut m = Mix::new();
    m.r.memory.map(0xffff_ff00, 0x100).unwrap();
    m.r.memory.write(0xffff_fffc, &[7, 0, 0xf9, 0xff]).unwrap();
    // Looped without end (a loop count of -1), so that the voice is still playing after the grain.
    let voice = linked(&mut m, &[(0xffff_ff00, 0x100, 0x0000_ffff)], 1.0);
    assert_eq!(m.update()[63], [7, -7]);
    assert_eq!(m.state(voice), STATE_ACTIVE);
}

#[test]
fn a_system_whose_parameters_sit_at_the_top_of_the_address_space_takes_the_defaults() {
    let mut r = Rig::new();
    r.memory.map(DATA, 0x2_0000).unwrap();
    assert_eq!(r.call(SCE_NGS_SYSTEM_INIT, [0, 0, 0xffff_fffc, OUT]), 0);
    assert_ne!(r.memory.read_u32(OUT).unwrap(), 0);
}

#[test]
fn a_rack_whose_handle_is_written_over_its_description_keeps_its_definition() {
    let mut m = Mix::new();
    m.samples(DATA, &[[7, -7]]);
    let definition = m.r.call(SCE_NGS_VOICE_DEF_GET_TEMPLATE1, [0; 4]);
    m.r.memory.write_u32(P, definition).unwrap();
    m.r.memory.write_u32(P + 4, 1).unwrap();
    // The handle goes where the description's definition word was.
    assert_eq!(m.r.call(SCE_NGS_RACK_INIT, [m.system, 0, P, P]), 0);
    let rack = m.r.memory.read_u32(P).unwrap();
    let voice = m.r.voice(rack, 0);
    play_linked(&mut m, voice, &[(DATA, 4, 0x0000_ffff)], 1.0);
    assert_eq!(m.update()[255], [7, -7]);
}

/// The reverb's parameter block as the game writes it, here with no attenuation: `mb` are levels in millibels,
/// times in seconds.
fn reverb_words(
    reflections_mb: f32,
    reflections_delay: f32,
    reverb_mb: f32,
    decay: f32,
) -> Vec<u32> {
    let f = f32::to_bits;
    vec![
        0x0101_5ce7,
        0x4c,
        f(0.0),            // room
        f(0.0),            // room at high frequencies
        f(decay),          // decay time
        f(1.0),            // high frequency decay ratio
        f(reflections_mb), // early reflections
        f(reflections_delay),
        f(reverb_mb), // late reverberation
        f(0.0),       // its delay after the reflections
        f(100.0),     // diffusion
        f(100.0),     // density
        f(5000.0),    // high frequency reference
        0,
        1,
        f(100.0),
        f(80.0),
        0,
        f(-10000.0), // dry
    ]
}

/// A voice playing one grain of loud noise into a reverb bus that plays into the master bus.
fn reverberated(words: &[u32]) -> (Mix, u32) {
    let mut m = Mix::new();
    let mut seed = 1u32;
    let noise: Vec<[i16; 2]> = (0..256)
        .map(|_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let v = if seed & 0x4000_0000 == 0 {
                12_000
            } else {
                -12_000
            };
            [v, v]
        })
        .collect();
    m.samples(DATA, &noise);
    let voice = m.pcm(&[(DATA, 0x400, -1)], 48000.0);
    let reverb = m.voice(SCE_NGS_VOICE_DEF_GET_REVERB_BUSS);
    let identity = Some([1.0, 0.0, 0.0, 1.0]);
    m.patch_between(voice, reverb, identity);
    m.patch(reverb, identity);
    m.params(reverb, 1, words);
    m.play(reverb);
    m.play(voice);
    (m, reverb)
}

/// The energy of each of the next `grains` grains of the master bus.
fn energies(m: &mut Mix, grains: usize) -> Vec<f64> {
    (0..grains)
        .map(|_| {
            m.update()
                .iter()
                .flatten()
                .map(|&v| f64::from(v) * f64::from(v))
                .sum()
        })
        .collect()
}

/// Grains in a second.
const SECOND: usize = 48000 / 256;

#[test]
fn a_reverb_bus_answers_a_sound_after_the_reflections_delay() {
    // Reflections 0.1 s after the sound: 18.75 grains.
    let (mut m, _) = reverberated(&reverb_words(0.0, 0.1, 0.0, 1.0));
    let e = energies(&mut m, SECOND / 2);
    assert!(
        e[..18].iter().all(|&e| e == 0.0),
        "silent before: {:?}",
        &e[..18]
    );
    assert!(e[18..24].iter().any(|&e| e > 0.0), "then the reflections");
    assert!(
        e[60..90].iter().sum::<f64>() > 0.0,
        "and a tail after the sound"
    );
}

#[test]
fn a_reverb_tail_dies_away_in_its_decay_time() {
    let tail = |decay: f32| {
        let (mut m, _) = reverberated(&reverb_words(-10000.0, 0.0, 0.0, decay));
        let e = energies(&mut m, 2 * SECOND);
        let near = |at: usize| e[at..at + 20].iter().sum::<f64>();
        (near(10), near(SECOND), near(2 * SECOND - 20))
    };
    // 60 dB in the decay time: a millionth of the energy. With 1 s, 1 s later next to nothing is left.
    let (early, after_one, after_two) = tail(1.0);
    assert!(after_one < early / 10_000.0, "{early} {after_one}");
    assert!(after_two <= after_one);
    // With 4 s it is only 15 dB down.
    let (early, after_one, _) = tail(4.0);
    assert!(after_one > early / 200.0, "{early} {after_one}");
}

#[test]
fn a_reverbs_level_is_in_millibels() {
    let total = |mb: f32| {
        let (mut m, _) = reverberated(&reverb_words(-10000.0, 0.0, mb, 1.0));
        energies(&mut m, 2 * SECOND).iter().sum::<f64>()
    };
    // The sound that went in: 256 frames of two channels at 12000.
    let sent = 512.0 * 12000.0 * 12000.0;
    // At 0 mB the tail carries about as much energy as the sound.
    let full = total(0.0);
    assert!(full > sent / 4.0 && full < sent * 4.0, "{full} for {sent}");
    // 20 dB down is a hundredth of the energy.
    let quiet = total(-2000.0);
    assert!(
        quiet > full / 130.0 && quiet < full / 75.0,
        "{quiet} of {full}"
    );
}

#[test]
fn a_bypassed_reverb_bus_gives_nothing() {
    let (mut m, reverb) = reverberated(&reverb_words(0.0, 0.0, 0.0, 1.0));
    assert_eq!(m.r.call(SCE_NGS_VOICE_BYPASS_MODULE, [reverb, 1, 2, 0]), 0);
    assert!(energies(&mut m, 40).iter().all(|&e| e == 0.0));
}

#[test]
fn a_reverb_bus_comes_back_when_its_bypass_is_lifted_and_stops_when_killed() {
    let (mut m, reverb) = reverberated(&reverb_words(0.0, 0.0, 0.0, 2.0));
    assert_eq!(m.r.call(SCE_NGS_VOICE_BYPASS_MODULE, [reverb, 1, 2, 0]), 0);
    assert_eq!(m.r.call(SCE_NGS_VOICE_BYPASS_MODULE, [reverb, 1, 0, 0]), 0);
    assert!(energies(&mut m, 40).iter().sum::<f64>() > 0.0);
    assert_eq!(m.r.call(SCE_NGS_VOICE_KILL, [reverb, 0, 0, 0]), 0);
    assert!(energies(&mut m, 4).iter().all(|&e| e == 0.0));
    // Played again, nothing of the old tail is left.
    m.play(reverb);
    assert!(energies(&mut m, 4).iter().all(|&e| e == 0.0));
}

#[test]
fn a_reverb_with_nonsense_parameters_stays_within_bounds() {
    let mut words = reverb_words(0.0, 0.0, 0.0, 1.0);
    for w in &mut words[2..13] {
        *w = f32::NAN.to_bits();
    }
    let (mut m, _) = reverberated(&words);
    energies(&mut m, 8);
    let mut words = reverb_words(0.0, 0.0, 0.0, 1.0);
    for w in &mut words[2..13] {
        *w = f32::MAX.to_bits();
    }
    let (mut m, _) = reverberated(&words);
    energies(&mut m, 8);
}

#[test]
fn the_late_reverberation_starts_when_its_delay_says() {
    // No reflections; the tail 0.1 s after the sound, which is 18.75 grains.
    let mut words = reverb_words(-10000.0, 0.0, 0.0, 1.0);
    words[9] = 0.1f32.to_bits();
    let (mut m, _) = reverberated(&words);
    let e = energies(&mut m, 30);
    assert!(
        e[..18].iter().all(|&e| e == 0.0),
        "silent before: {:?}",
        &e[..18]
    );
    assert!(
        e[18..21].iter().any(|&e| e > 0.0),
        "then at once: {:?}",
        &e[18..24]
    );
}

#[test]
fn a_gain_that_is_no_number_does_not_stay_in_the_reverb() {
    let (mut m, reverb) = reverberated(&reverb_words(0.0, 0.0, 0.0, 1.0));
    // The good sound goes in first.
    energies(&mut m, 1);
    let bad = m.pcm(&[(DATA, 0x400, -1)], 48000.0);
    let patch = m.patch_between(bad, reverb, Some([f32::NAN, f32::INFINITY, 0.0, 0.0]));
    m.play(bad);
    energies(&mut m, 1);
    assert_eq!(m.r.call(SCE_NGS_PATCH_REMOVE_ROUTING, [patch, 0, 0, 0]), 0);
    // The good sound still rings.
    assert!(energies(&mut m, 40)[20..].iter().sum::<f64>() > 0.0);
}

/// Each reverb holds its delay lines: there are only so many.
#[test]
fn only_a_few_reverb_busses_reverberate() {
    let mut m = Mix::new();
    m.samples(DATA, &ramp(10_000));
    let busses: Vec<u32> = (0..5)
        .map(|_| {
            let reverb = m.voice(SCE_NGS_VOICE_DEF_GET_REVERB_BUSS);
            m.params(reverb, 1, &reverb_words(0.0, 0.0, 0.0, 1.0));
            m.play(reverb);
            reverb
        })
        .collect();
    // Only the last one reaches the master bus.
    m.patch(busses[4], Some([1.0, 0.0, 0.0, 1.0]));
    let voice = m.pcm(&[(DATA, 0x400, -1)], 48000.0);
    for &reverb in &busses {
        m.patch_between(voice, reverb, Some([1.0, 0.0, 0.0, 1.0]));
    }
    m.play(voice);
    assert!(energies(&mut m, 20).iter().all(|&e| e == 0.0));
}
