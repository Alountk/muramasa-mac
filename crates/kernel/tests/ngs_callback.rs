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
