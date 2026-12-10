//! NGS module callbacks run guest code from inside `sceNgsSystemUpdate`, on the thread that calls it, and the update
//! returns to its caller once every callback has returned.
use cpu::Cpu;
use kernel::*;

const CODE: u32 = 0x8100_0000;
/// The import stub of `sceNgsSystemUpdate`.
const UPDATE: u32 = CODE;
/// The callback: copies the callback information's voice, reason, second reason and a call count to its user data.
const CALLBACK: u32 = CODE + 0x100;
const DATA: u32 = 0x7100_0000;
const P: u32 = DATA + 0x100;
const OUT: u32 = DATA + 0x400;
/// What the callback writes: voice, reason, second reason, calls.
const SEEN: u32 = DATA + 0x800;
const SAMPLES: u32 = DATA + 0x1000;
const STACK: u32 = DATA + 0x1_0000;

struct Rig {
    system: System,
    ngs: u32,
}

impl Rig {
    fn new() -> Rig {
        let mut system = System::new();
        system.memory.map(CODE, 0x1000).unwrap();
        system.memory.map(DATA, 0x1_1000).unwrap();
        system.register_import(UPDATE, "SceNgs", SCE_NGS_SYSTEM_UPDATE);
        // ldr r1,[r0,#0]; ldr r3,[r0,#12]; ldr r2,[r0,#24]; str r1,[r2,#0]; str r3,[r2,#4];
        // ldr r1,[r0,#16]; str r1,[r2,#8]; ldr r1,[r2,#12]; adds r1,#1; str r1,[r2,#12]; bx lr
        let code: [u16; 11] = [
            0x6801, 0x68c3, 0x6982, 0x6011, 0x6053, 0x6901, 0x6091, 0x68d1, 0x3101, 0x60d1, 0x4770,
        ];
        for (i, op) in code.iter().enumerate() {
            system
                .memory
                .write_u16(CALLBACK + 2 * i as u32, *op)
                .unwrap();
        }
        let mut rig = Rig { system, ngs: 0 };
        assert_eq!(rig.kcall(SCE_NGS_SYSTEM_INIT, [0, 0, P, OUT]), 0);
        rig.ngs = rig.system.memory.read_u32(OUT).unwrap();
        rig
    }

    /// A kernel call made directly, as the NGS tests do.
    fn kcall(&mut self, nid: u32, regs: [u32; 4]) -> u32 {
        let mut cpu = Cpu::new(0);
        cpu.r[..4].copy_from_slice(&regs);
        cpu.r[13] = STACK;
        cpu.r[14] = 0x8100_0801;
        self.system
            .kernel
            .call(nid, &mut cpu, &mut self.system.memory)
            .unwrap();
        cpu.r[0]
    }

    fn voice(&mut self, definition: u32) -> u32 {
        let definition = self.kcall(definition, [0; 4]);
        self.system.memory.write_u32(P, definition).unwrap();
        self.system.memory.write_u32(P + 4, 1).unwrap();
        assert_eq!(self.kcall(SCE_NGS_RACK_INIT, [self.ngs, 0, P, OUT]), 0);
        let rack = self.system.memory.read_u32(OUT).unwrap();
        assert_eq!(
            self.kcall(SCE_NGS_RACK_GET_VOICE_HANDLE, [rack, 0, OUT, 0]),
            0
        );
        self.system.memory.read_u32(OUT).unwrap()
    }

    /// A PCM voice whose two 256-frame buffers play round, patched to a master bus.
    fn ring(&mut self) -> u32 {
        let master = self.voice(SCE_NGS_VOICE_DEF_GET_MASTER_BUSS);
        let voice = self.voice(SCE_NGS_VOICE_DEF_GET_TEMPLATE1);
        assert_eq!(
            self.kcall(SCE_NGS_VOICE_LOCK_PARAMS, [voice, 0, 0x0101_5ce6, OUT]),
            0
        );
        let at = self.system.memory.read_u32(OUT).unwrap();
        let mut words = [0u32; 21];
        words[..8].copy_from_slice(&[
            0x0101_5ce6,
            0x54,
            SAMPLES,
            0x400,
            0x0001_0000,
            SAMPLES + 0x400,
            0x400,
            0,
        ]);
        words[14] = 48000.0f32.to_bits();
        words[19] = 0x0001_0002;
        for (i, w) in words.iter().enumerate() {
            self.system.memory.write_u32(at + 4 * i as u32, *w).unwrap();
        }
        for (i, w) in [voice, 0, 0, master, 0].iter().enumerate() {
            self.system
                .memory
                .write_u32(P + 0x40 + 4 * i as u32, *w)
                .unwrap();
        }
        assert_eq!(
            self.kcall(SCE_NGS_PATCH_CREATE_ROUTING, [P + 0x40, OUT, 0, 0]),
            0
        );
        voice
    }

    /// `sceNgsSystemUpdate` called by guest code, run to its return.
    fn update(&mut self) -> u32 {
        let mut cpu = Cpu::new(0x8100_0800);
        cpu.r[13] = STACK;
        cpu.r[4] = 0x4444;
        let ngs = self.ngs;
        let result = self
            .system
            .call(&mut cpu, UPDATE | 1, &[ngs], 10_000, |_, _| {})
            .unwrap();
        assert_eq!(
            (cpu.r[4], cpu.r[13]),
            (0x4444, STACK),
            "the caller's registers survive the callbacks"
        );
        result
    }

    fn seen(&self) -> [u32; 4] {
        std::array::from_fn(|i| self.system.memory.read_u32(SEEN + 4 * i as u32).unwrap())
    }
}

#[test]
fn a_voice_that_finishes_a_buffer_calls_its_module_callback_with_the_buffer() {
    let mut r = Rig::new();
    let voice = r.ring();
    assert_eq!(
        r.kcall(
            SCE_NGS_VOICE_SET_MODULE_CALLBACK,
            [voice, 0, CALLBACK | 1, SEEN]
        ),
        0
    );
    assert_eq!(r.kcall(SCE_NGS_VOICE_PLAY, [voice, 0, 0, 0]), 0);
    assert_eq!(r.update(), 0);
    assert_eq!(r.seen(), [voice, 1, 0, 1], "buffer 0 done");
    assert_eq!(r.update(), 0);
    assert_eq!(r.seen(), [voice, 1, 1, 2], "buffer 1 done");
}

#[test]
fn a_cleared_callback_is_not_called() {
    let mut r = Rig::new();
    let voice = r.ring();
    assert_eq!(
        r.kcall(
            SCE_NGS_VOICE_SET_MODULE_CALLBACK,
            [voice, 0, CALLBACK | 1, SEEN]
        ),
        0
    );
    assert_eq!(
        r.kcall(SCE_NGS_VOICE_SET_MODULE_CALLBACK, [voice, 0, 0, 0]),
        0
    );
    assert_eq!(r.kcall(SCE_NGS_VOICE_PLAY, [voice, 0, 0, 0]), 0);
    assert_eq!(r.update(), 0);
    assert_eq!(r.seen(), [0; 4]);
}

impl Rig {
    /// A thread arriving at the update's stub, the call made, and where the thread then stands.
    fn start_update(&mut self) -> Cpu {
        let mut cpu = Cpu::new(UPDATE);
        cpu.r[0] = self.ngs;
        cpu.r[13] = STACK;
        cpu.r[14] = 0x8100_0801;
        self.system
            .kernel
            .call(SCE_NGS_SYSTEM_UPDATE, &mut cpu, &mut self.system.memory)
            .unwrap();
        cpu
    }

    /// The callback the thread stands in returns: its registers come back at the stub, and the update runs again.
    fn return_from_callback(&mut self, cpu: &mut Cpu) {
        cpu.r[15] = GUEST_RETURN_SENTINEL;
        self.system.step(cpu).unwrap();
        assert_eq!(cpu.r[15], UPDATE);
        self.system.step(cpu).unwrap();
    }
}

#[test]
fn a_callback_return_keeps_a_reservation_cleared_meanwhile() {
    let mut r = Rig::new();
    let voice = r.ring();
    assert_eq!(
        r.kcall(
            SCE_NGS_VOICE_SET_MODULE_CALLBACK,
            [voice, 0, CALLBACK | 1, SEEN]
        ),
        0
    );
    assert_eq!(r.kcall(SCE_NGS_VOICE_PLAY, [voice, 0, 0, 0]), 0);
    let mut cpu = Cpu::new(UPDATE);
    cpu.r[0] = r.ngs;
    cpu.r[13] = STACK;
    cpu.r[14] = 0x8100_0801;
    cpu.exclusive = Some(SEEN);
    r.system
        .kernel
        .call(SCE_NGS_SYSTEM_UPDATE, &mut cpu, &mut r.system.memory)
        .unwrap();
    assert_eq!(cpu.r[15], CALLBACK);
    // A thread switch while the callback runs clears the reservation.
    cpu.exclusive = None;
    cpu.r[15] = GUEST_RETURN_SENTINEL;
    r.system.step(&mut cpu).unwrap();
    assert_eq!((cpu.r[15], cpu.exclusive), (UPDATE, None));
}

#[test]
fn a_competing_update_mixes_its_own_grain_while_a_callback_is_pending() {
    let mut r = Rig::new();
    let voice = r.ring();
    assert_eq!(
        r.kcall(
            SCE_NGS_VOICE_SET_MODULE_CALLBACK,
            [voice, 0, CALLBACK | 1, SEEN]
        ),
        0
    );
    assert_eq!(r.kcall(SCE_NGS_VOICE_PLAY, [voice, 0, 0, 0]), 0);
    assert_eq!(r.start_update().r[15], CALLBACK, "buffer 0 done");
    // Another update before that callback returns: it mixes the next grain, which finishes buffer 1.
    let other = r.start_update();
    assert_eq!(other.r[15], CALLBACK);
    assert_eq!(r.system.memory.read_u32(other.r[0] + 16).unwrap(), 1);
}

#[test]
fn a_queued_callback_is_not_called_once_its_registration_changed() {
    let mut r = Rig::new();
    let first = r.ring();
    let second = r.ring();
    for voice in [first, second] {
        assert_eq!(
            r.kcall(
                SCE_NGS_VOICE_SET_MODULE_CALLBACK,
                [voice, 0, CALLBACK | 1, SEEN]
            ),
            0
        );
        assert_eq!(r.kcall(SCE_NGS_VOICE_PLAY, [voice, 0, 0, 0]), 0);
    }
    let mut cpu = r.start_update();
    assert_eq!(cpu.r[15], CALLBACK);
    assert_eq!(r.system.memory.read_u32(cpu.r[0]).unwrap(), first);
    // The first callback clears the second voice's.
    assert_eq!(
        r.kcall(SCE_NGS_VOICE_SET_MODULE_CALLBACK, [second, 0, 0, 0]),
        0
    );
    r.return_from_callback(&mut cpu);
    assert_eq!(
        cpu.r[15], 0x8100_0800,
        "the update returned without calling the cleared callback"
    );
}

#[test]
fn a_thread_that_exits_inside_a_callback_leaves_nothing_behind() {
    let mut r = Rig::new();
    let voice = r.ring();
    assert_eq!(
        r.kcall(
            SCE_NGS_VOICE_SET_MODULE_CALLBACK,
            [voice, 0, CALLBACK | 1, SEEN]
        ),
        0
    );
    assert_eq!(r.kcall(SCE_NGS_VOICE_PLAY, [voice, 0, 0, 0]), 0);
    assert_eq!(r.start_update().r[15], CALLBACK);
    assert_eq!(r.system.kernel.guest_calls_pending(), 1);
    r.kcall(SCE_KERNEL_EXIT_THREAD, [0, 0, 0, 0]);
    assert_eq!(r.system.kernel.guest_calls_pending(), 0);
}

#[test]
fn an_update_whose_system_is_released_and_made_again_in_a_callback_returns_without_touching_the_new_one(
) {
    let mut r = Rig::new();
    let first = r.ring();
    let second = r.ring();
    for voice in [first, second] {
        assert_eq!(
            r.kcall(
                SCE_NGS_VOICE_SET_MODULE_CALLBACK,
                [voice, 0, CALLBACK | 1, SEEN]
            ),
            0
        );
        assert_eq!(r.kcall(SCE_NGS_VOICE_PLAY, [voice, 0, 0, 0]), 0);
    }
    let mut cpu = r.start_update();
    assert_eq!(cpu.r[15], CALLBACK);
    // The callback releases the system and makes another, which gets the same handle, with a voice playing.
    let old = r.ngs;
    assert_eq!(r.kcall(SCE_NGS_SYSTEM_RELEASE, [old, 0, 0, 0]), 0);
    assert_eq!(r.kcall(SCE_NGS_SYSTEM_INIT, [0, 0, P, OUT]), 0);
    assert_eq!(r.system.memory.read_u32(OUT).unwrap(), old);
    let fresh = r.ring();
    assert_eq!(
        r.kcall(
            SCE_NGS_VOICE_SET_MODULE_CALLBACK,
            [fresh, 0, CALLBACK | 1, SEEN]
        ),
        0
    );
    assert_eq!(r.kcall(SCE_NGS_VOICE_PLAY, [fresh, 0, 0, 0]), 0);
    r.return_from_callback(&mut cpu);
    assert_eq!(
        cpu.r[15], 0x8100_0800,
        "the old update returned, calling nothing more"
    );
    // The new system's first grain is still to mix: its own update finishes the voice's buffer 0.
    let next = r.start_update();
    assert_eq!(next.r[15], CALLBACK);
    assert_eq!(r.system.memory.read_u32(next.r[0]).unwrap(), fresh);
    assert_eq!(r.system.memory.read_u32(next.r[0] + 16).unwrap(), 0);
}

#[test]
fn updates_nested_in_callbacks_past_the_limit_are_refused_before_they_mix() {
    let mut r = Rig::new();
    let voice = r.ring();
    assert_eq!(
        r.kcall(
            SCE_NGS_VOICE_SET_MODULE_CALLBACK,
            [voice, 0, CALLBACK | 1, SEEN]
        ),
        0
    );
    assert_eq!(r.kcall(SCE_NGS_VOICE_PLAY, [voice, 0, 0, 0]), 0);
    // Each callback starts another update before it returns; the buffers finish in turn, 0, 1, 0, ...
    let mut last = None;
    for depth in 1..=MAX_NESTED_UPDATES {
        let cpu = r.start_update();
        assert_eq!(cpu.r[15], CALLBACK);
        assert_eq!(r.system.kernel.guest_calls_pending(), depth);
        last = Some(cpu);
    }
    let refused = r.start_update();
    assert_eq!(refused.r[0], ERR_OUT_OF_ASSETS);
    assert_eq!(r.system.kernel.guest_calls_pending(), MAX_NESTED_UPDATES);
    // Nothing was mixed for it: once the deepest callback returns, the next update finishes the buffer after the
    // deepest one's.
    let mut cpu = last.unwrap();
    let deepest = r.system.memory.read_u32(cpu.r[0] + 16).unwrap();
    r.return_from_callback(&mut cpu);
    let next = r.start_update();
    assert_eq!(next.r[15], CALLBACK);
    assert_eq!(
        r.system.memory.read_u32(next.r[0] + 16).unwrap(),
        1 - deepest
    );
}
