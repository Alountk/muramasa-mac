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
