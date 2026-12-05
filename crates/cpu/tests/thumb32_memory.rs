//! 32-bit single loads and stores. Encoders follow the manual's encoding diagrams for the imm12 (T3), imm8 (T4),
//! register (T2) and literal (T2) forms; expected values are worked out from the instruction definitions.
use cpu::{Cpu, Error};
use loader::Memory;

const BASE: u32 = 0x8100_0000;
const DATA: u32 = 0x8200_0000;

#[derive(Clone, Copy)]
struct Kind {
    size: u16, // 0 byte, 1 halfword, 2 word
    signed: bool,
    load: bool,
}
const STR: Kind = Kind {
    size: 2,
    signed: false,
    load: false,
};
const STRH: Kind = Kind {
    size: 1,
    signed: false,
    load: false,
};
const STRB: Kind = Kind {
    size: 0,
    signed: false,
    load: false,
};
const LDR: Kind = Kind {
    size: 2,
    signed: false,
    load: true,
};
const LDRH: Kind = Kind {
    size: 1,
    signed: false,
    load: true,
};
const LDRB: Kind = Kind {
    size: 0,
    signed: false,
    load: true,
};
const LDRSH: Kind = Kind {
    size: 1,
    signed: true,
    load: true,
};
const LDRSB: Kind = Kind {
    size: 0,
    signed: true,
    load: true,
};

fn first(k: Kind, imm12: bool, rn: u16) -> u16 {
    0xf800
        | u16::from(k.signed) << 8
        | u16::from(imm12) << 7
        | k.size << 5
        | u16::from(k.load) << 4
        | rn
}
fn imm12(k: Kind, rn: u16, rt: u16, imm: u16) -> (u16, u16) {
    (first(k, true, rn), rt << 12 | imm)
}
fn imm8(k: Kind, rn: u16, rt: u16, p: bool, u: bool, w: bool, imm: u16) -> (u16, u16) {
    (
        first(k, false, rn),
        rt << 12 | 1 << 11 | u16::from(p) << 10 | u16::from(u) << 9 | u16::from(w) << 8 | imm,
    )
}
fn reg(k: Kind, rn: u16, rt: u16, rm: u16, shift: u16) -> (u16, u16) {
    (first(k, false, rn), rt << 12 | shift << 4 | rm)
}
fn literal(k: Kind, rt: u16, add: bool, imm: u16) -> (u16, u16) {
    (first(k, add, 15), rt << 12 | imm)
}

struct Machine {
    cpu: Cpu,
    mem: Memory,
}

fn machine(code: (u16, u16), at: u32) -> Machine {
    let mut mem = Memory::new();
    mem.map(BASE, 0x1000).unwrap();
    mem.map(DATA, 0x2000).unwrap();
    mem.write_u16(at, code.0).unwrap();
    mem.write_u16(at + 2, code.1).unwrap();
    Machine {
        cpu: Cpu::new(at),
        mem,
    }
}

impl Machine {
    fn step(&mut self) -> Result<(), Error> {
        self.cpu.step(&mut self.mem)
    }
}

#[test]
fn imm12_loads_extend_by_kind_and_reach_4095_bytes() {
    let value = 0x1234_8fe2u32;
    let load = |k: Kind| {
        let mut m = machine(imm12(k, 1, 0, 0xfff), BASE);
        m.mem.write_u32(DATA + 0xfff, value).unwrap();
        m.cpu.r[1] = DATA;
        m.cpu.r[0] = 0xdead_beef;
        m.step().unwrap();
        (m.cpu.r[0], m.cpu.r[1], m.cpu.r[15])
    };
    assert_eq!(load(LDR), (0x1234_8fe2, DATA, BASE + 4));
    assert_eq!(load(LDRH).0, 0x8fe2);
    assert_eq!(load(LDRB).0, 0xe2);
    assert_eq!(load(LDRSH).0, 0xffff_8fe2);
    assert_eq!(load(LDRSB).0, 0xffff_ffe2);
}

#[test]
fn imm12_stores_write_their_width() {
    for (k, expect) in [
        (STR, 0xaabb_ccddu32),
        (STRH, 0x0000_ccdd),
        (STRB, 0x0000_00dd),
    ] {
        let mut m = machine(imm12(k, 1, 2, 0x10), BASE);
        m.cpu.r[1] = DATA;
        m.cpu.r[2] = 0xaabb_ccdd;
        m.step().unwrap();
        assert_eq!(m.mem.read_u32(DATA + 0x10).unwrap(), expect);
    }
}

#[test]
fn imm8_forms_index_and_write_back_as_p_u_w_say() {
    // ldr r0, [r1 ...] with imm8 = 8, r1 = DATA + 0x100; words at -8, 0 and +8 hold 1, 2 and 3.
    let run = |p, u, w| {
        let mut m = machine(imm8(LDR, 1, 0, p, u, w, 8), BASE);
        m.cpu.r[1] = DATA + 0x100;
        m.mem.write_u32(DATA + 0xf8, 1).unwrap();
        m.mem.write_u32(DATA + 0x100, 2).unwrap();
        m.mem.write_u32(DATA + 0x108, 3).unwrap();
        m.step().unwrap();
        (m.cpu.r[0], m.cpu.r[1] - DATA)
    };
    assert_eq!(run(true, false, false), (1, 0x100), "[r1, #-8]");
    assert_eq!(
        run(true, true, true),
        (3, 0x108),
        "[r1, #8]! pre-indexed with write-back"
    );
    assert_eq!(run(true, false, true), (1, 0xf8), "[r1, #-8]!");
    assert_eq!(
        run(false, true, true),
        (2, 0x108),
        "[r1], #8 post-indexed: loads from the old base"
    );
    assert_eq!(run(false, false, true), (2, 0xf8), "[r1], #-8");
}

#[test]
fn imm8_stores_with_write_back() {
    let mut m = machine(imm8(STR, 1, 2, true, false, true, 4), BASE); // str r2, [r1, #-4]!
    m.cpu.r[1] = DATA + 0x20;
    m.cpu.r[2] = 0x1111_2222;
    m.step().unwrap();
    assert_eq!(
        (m.cpu.r[1], m.mem.read_u32(DATA + 0x1c).unwrap()),
        (DATA + 0x1c, 0x1111_2222)
    );
    let mut m = machine(imm8(STRB, 1, 2, false, true, true, 1), BASE); // strb r2, [r1], #1
    m.cpu.r[1] = DATA + 0x20;
    m.cpu.r[2] = 0xab;
    m.step().unwrap();
    assert_eq!(
        (m.cpu.r[1], m.mem.read_u8(DATA + 0x20).unwrap()),
        (DATA + 0x21, 0xab)
    );
}

#[test]
fn register_offset_scales_rm_by_the_shift() {
    let mut m = machine(reg(LDR, 1, 0, 2, 2), BASE); // ldr.w r0, [r1, r2, lsl #2]
    m.cpu.r[1] = DATA;
    m.cpu.r[2] = 5;
    m.mem.write_u32(DATA + 20, 0xcafe_f00d).unwrap();
    m.step().unwrap();
    assert_eq!(m.cpu.r[0], 0xcafe_f00d);
    let mut m = machine(reg(STRH, 1, 0, 2, 1), BASE); // strh.w r0, [r1, r2, lsl #1]
    m.cpu.r[1] = DATA;
    m.cpu.r[2] = 3;
    m.cpu.r[0] = 0xbeef;
    m.step().unwrap();
    assert_eq!(m.mem.read_u16(DATA + 6).unwrap(), 0xbeef);
}

#[test]
fn literal_loads_use_the_aligned_pc_and_the_u_bit() {
    // At BASE + 0x12 (not word aligned): Align(BASE + 0x16, 4) = BASE + 0x14.
    let mut m = machine(literal(LDR, 0, true, 0x20), BASE + 0x12);
    m.mem.write_u32(BASE + 0x14 + 0x20, 7).unwrap();
    m.step().unwrap();
    assert_eq!(m.cpu.r[0], 7);
    let mut m = machine(literal(LDR, 0, false, 0x10), BASE + 0x12);
    m.mem.write_u32(BASE + 0x14 - 0x10, 9).unwrap();
    m.step().unwrap();
    assert_eq!(m.cpu.r[0], 9);
    let mut m = machine(literal(LDRSB, 0, true, 0x40), BASE + 0x12);
    m.mem.write_u8(BASE + 0x14 + 0x40, 0x80).unwrap();
    m.step().unwrap();
    assert_eq!(m.cpu.r[0], 0xffff_ff80);
}

#[test]
fn ldr_into_pc_jumps_and_selects_the_instruction_set() {
    let mut m = machine(imm12(LDR, 1, 15, 4), BASE);
    m.cpu.r[1] = DATA;
    m.mem.write_u32(DATA + 4, 0x8100_0101).unwrap();
    m.step().unwrap();
    assert_eq!((m.cpu.r[15], m.cpu.thumb), (0x8100_0100, true));
    let mut m = machine(imm12(LDR, 1, 15, 4), BASE);
    m.cpu.r[1] = DATA;
    m.mem.write_u32(DATA + 4, 0x8100_0100).unwrap();
    m.step().unwrap();
    assert_eq!((m.cpu.r[15], m.cpu.thumb), (0x8100_0100, false));
}

#[test]
fn a_faulting_access_changes_nothing() {
    // Load with write-back from unmapped memory: base and destination are untouched.
    let mut m = machine(imm8(LDR, 1, 0, true, true, true, 8), BASE);
    m.cpu.r[1] = 0x4000_0000;
    m.cpu.r[0] = 5;
    assert_eq!(
        m.step(),
        Err(Error::Access {
            pc: BASE,
            address: 0x4000_0008
        })
    );
    assert_eq!(
        (m.cpu.r[0], m.cpu.r[1], m.cpu.r[15]),
        (5, 0x4000_0000, BASE)
    );
    // Store with write-back to unmapped memory: base untouched.
    let mut m = machine(imm8(STR, 1, 0, true, true, true, 8), BASE);
    m.cpu.r[1] = 0x4000_0000;
    assert!(m.step().is_err());
    assert_eq!(m.cpu.r[1], 0x4000_0000);
}

#[test]
fn unprivileged_and_hint_forms_stop_instead_of_guessing() {
    // ldrt (p, u, no w)
    let mut m = machine(imm8(LDR, 1, 0, true, true, false, 4), BASE);
    m.cpu.r[1] = DATA;
    assert!(matches!(m.step(), Err(Error::Unimplemented { .. })));
}

#[test]
fn a_preload_hint_does_nothing_and_never_faults() {
    // Byte load into pc (the `pld` shape) with an unmapped base: a no-op that only advances pc.
    let mut m = machine(imm12(LDRB, 1, 15, 0), BASE);
    m.cpu.r[1] = 0x4000_0000;
    let before = m.cpu.r;
    m.step().unwrap();
    assert_eq!(m.cpu.r[15], BASE + 4);
    assert_eq!(m.cpu.r[..15], before[..15]);
    // The halfword-sized encodings (`pldw`, `F8B1 F000`) are hints too.
    let mut m = machine(imm12(LDRH, 1, 15, 0), BASE);
    m.cpu.r[1] = 0x4000_0000;
    m.step().unwrap();
    assert_eq!(m.cpu.r[15], BASE + 4);
    // Register-offset hints refuse Rm = sp or pc, as the register-offset loads do, and accept the rest.
    for (rm, ok) in [(13, false), (15, false), (2, true)] {
        let mut m = machine(reg(LDRB, 1, 15, rm, 0), BASE);
        m.cpu.r[1] = 0x4000_0000;
        let r = m.step();
        assert_eq!(r.is_ok(), ok, "rm = {rm}");
        if !ok {
            assert!(matches!(r, Err(Error::Unimplemented { .. })));
            assert_eq!(m.cpu.r[15], BASE);
        }
    }
    // A literal hint (`pld [pc, #-13]`, F81F F00D) is not a register-offset hint, whatever its low nibble.
    let mut m = machine((0xf81f, 0xf00d), BASE);
    m.step().unwrap();
    assert_eq!(m.cpu.r[15], BASE + 4);
    // A store with Rt = pc stays refused.
    let mut m = machine(imm12(STR, 1, 15, 0), BASE);
    m.cpu.r[1] = 0x4000_0000;
    assert!(matches!(m.step(), Err(Error::Unimplemented { .. })));
}
