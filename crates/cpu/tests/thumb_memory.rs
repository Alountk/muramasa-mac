//! Loads, stores, stack and branch instructions, hand-assembled from the manual's encoding diagrams, with results worked
//! out from the instruction definitions.
use cpu::{Cpu, Error};
use loader::Memory;

const BASE: u32 = 0x8100_0000;
const DATA: u32 = 0x8200_0000;

fn rr(op: u16, rm: u16, rn: u16, rt: u16) -> u16 {
    0b0101 << 12 | op << 9 | rm << 6 | rn << 3 | rt
}
fn imm5(top5: u16, imm: u16, rn: u16, rt: u16) -> u16 {
    top5 << 11 | imm << 6 | rn << 3 | rt
}
fn imm8(top5: u16, rt: u16, imm: u16) -> u16 {
    top5 << 11 | rt << 8 | imm
}

struct Machine {
    cpu: Cpu,
    mem: Memory,
}

fn machine(code: &[u16]) -> Machine {
    let mut mem = Memory::new();
    mem.map(BASE, 0x100).unwrap();
    mem.map(DATA, 0x100).unwrap();
    for (i, h) in code.iter().enumerate() {
        mem.write_u16(BASE + 2 * i as u32, *h).unwrap();
    }
    Machine {
        cpu: Cpu::new(BASE),
        mem,
    }
}

impl Machine {
    fn run(&mut self, steps: usize) {
        for _ in 0..steps {
            self.cpu.step(&mut self.mem).unwrap();
        }
    }
}

#[test]
fn word_halfword_and_byte_loads_extend_correctly() {
    // ldr, ldrh, ldrb, ldrsb, ldrsh with register offset: r1 = base, r2 = 0.
    let code = [
        rr(0b100, 2, 1, 0), // ldr r0, [r1, r2]
        rr(0b101, 2, 1, 3), // ldrh r3, [r1, r2]
        rr(0b110, 2, 1, 4), // ldrb r4, [r1, r2]
        rr(0b011, 2, 1, 5), // ldrsb r5, [r1, r2]
        rr(0b111, 2, 1, 6), // ldrsh r6, [r1, r2]
    ];
    let mut m = machine(&code);
    m.mem.write_u32(DATA, 0x1234_8fe2).unwrap();
    m.cpu.r[1] = DATA;
    m.run(5);
    assert_eq!(m.cpu.r[0], 0x1234_8fe2);
    assert_eq!(m.cpu.r[3], 0x8fe2);
    assert_eq!(m.cpu.r[4], 0xe2);
    assert_eq!(m.cpu.r[5], 0xffff_ffe2, "ldrsb sign-extends 0xe2");
    assert_eq!(m.cpu.r[6], 0xffff_8fe2, "ldrsh sign-extends 0x8fe2");
}

#[test]
fn stores_write_only_their_width_and_offsets_scale_by_the_access_size() {
    let code = [
        imm5(0b01100, 2, 1, 0), // str r0, [r1, #8]
        imm5(0b01110, 3, 1, 0), // strb r0, [r1, #3]
        imm5(0b10000, 5, 1, 0), // strh r0, [r1, #10]
        imm5(0b01101, 2, 1, 4), // ldr r4, [r1, #8]
        imm5(0b01111, 3, 1, 5), // ldrb r5, [r1, #3]
        imm5(0b10001, 5, 1, 6), // ldrh r6, [r1, #10]
    ];
    let mut m = machine(&code);
    m.cpu.r[0] = 0xaabb_ccdd;
    m.cpu.r[1] = DATA;
    m.run(6);
    assert_eq!(
        m.mem.read_u32(DATA + 8).unwrap(),
        0xccdd_ccdd,
        "str wrote 0xaabbccdd, then strh replaced the top half"
    );
    assert_eq!(m.mem.read_u8(DATA + 3).unwrap(), 0xdd);
    assert_eq!(
        m.mem.read_u32(DATA).unwrap(),
        0xdd00_0000,
        "the byte store touched one byte"
    );
    assert_eq!(
        m.mem.read_u16(DATA + 10).unwrap(),
        0xccdd,
        "strh at offset 5 * 2 overwrote the top half"
    );
    assert_eq!((m.cpu.r[5], m.cpu.r[6]), (0xdd, 0xccdd));
    assert_eq!(
        m.cpu.r[4], 0xccdd_ccdd,
        "the halfword store changed the top half of the word loaded back"
    );
}

#[test]
fn pc_relative_and_sp_relative_forms() {
    // At BASE: ldr r0, [pc, #4] ; adr r1, #8 ; add r2, sp, #12 ; str r0, [sp, #4] ; ldr r3, [sp, #4]
    let code = [
        imm8(0b01001, 0, 8),
        imm8(0b10100, 1, 2),
        imm8(0b10101, 2, 3),
        imm8(0b10010, 0, 1),
        imm8(0b10011, 3, 1),
    ];
    let mut m = machine(&code);
    // First instruction at BASE: PC reads BASE + 4, already word aligned, so the literal is at BASE + 4 + 8 * 4.
    m.mem.write_u32(BASE + 0x24, 0xfeed_f00d).unwrap();
    m.cpu.r[13] = DATA + 0x80;
    m.run(5);
    assert_eq!(m.cpu.r[0], 0xfeed_f00d);
    // adr at BASE + 2: (BASE + 2 + 4) aligned down to BASE + 4, plus 2 * 4.
    assert_eq!(m.cpu.r[1], BASE + 12);
    assert_eq!(m.cpu.r[2], DATA + 0x80 + 12);
    assert_eq!(m.mem.read_u32(DATA + 0x84).unwrap(), 0xfeed_f00d);
    assert_eq!(m.cpu.r[3], 0xfeed_f00d);
}

#[test]
fn push_and_pop_use_ascending_addresses_and_move_sp() {
    // push {r0, r2, lr} ; pop {r4, r5, r6}
    let code = [0xb500 | 0b0000_0101, 0xbc00 | 0b0111_0000];
    let mut m = machine(&code);
    m.cpu.r[0] = 10;
    m.cpu.r[2] = 20;
    m.cpu.r[14] = 30;
    m.cpu.r[13] = DATA + 0x40;
    m.run(1);
    assert_eq!(m.cpu.r[13], DATA + 0x40 - 12);
    assert_eq!(
        m.mem.read_u32(DATA + 0x34).unwrap(),
        10,
        "lowest register at the lowest address"
    );
    assert_eq!(m.mem.read_u32(DATA + 0x38).unwrap(), 20);
    assert_eq!(
        m.mem.read_u32(DATA + 0x3c).unwrap(),
        30,
        "lr last, just under the old sp"
    );
    m.run(1);
    assert_eq!((m.cpu.r[4], m.cpu.r[5], m.cpu.r[6]), (10, 20, 30));
    assert_eq!(m.cpu.r[13], DATA + 0x40);
}

#[test]
fn pop_into_pc_returns_and_selects_the_instruction_set() {
    let code = [0xbd00u16]; // pop {pc}
    let mut m = machine(&code);
    m.cpu.r[13] = DATA;
    m.mem.write_u32(DATA, 0x8100_0051).unwrap();
    m.run(1);
    assert_eq!(
        (m.cpu.r[15], m.cpu.thumb, m.cpu.r[13]),
        (0x8100_0050, true, DATA + 4)
    );
    let mut m = machine(&code);
    m.cpu.r[13] = DATA;
    m.mem.write_u32(DATA, 0x8100_0050).unwrap();
    m.run(1);
    assert_eq!(
        (m.cpu.r[15], m.cpu.thumb),
        (0x8100_0050, false),
        "an even address leaves Thumb state"
    );
}

#[test]
fn ldm_and_stm_write_back_unless_the_base_is_loaded() {
    // stmia r0!, {r1, r2} ; ldmia r0!, {r3, r4} (after resetting r0) ; ldmia r5, {r5, r6}
    let code = [
        0xc000 | 0b110,
        0xc800 | 0b11000,
        0xc800 | 5 << 8 | 0b0110_0000,
    ];
    let mut m = machine(&code);
    m.cpu.r[0] = DATA;
    m.cpu.r[1] = 111;
    m.cpu.r[2] = 222;
    m.run(1);
    assert_eq!(
        (
            m.cpu.r[0],
            m.mem.read_u32(DATA).unwrap(),
            m.mem.read_u32(DATA + 4).unwrap()
        ),
        (DATA + 8, 111, 222)
    );
    m.cpu.r[0] = DATA;
    m.run(1);
    assert_eq!((m.cpu.r[3], m.cpu.r[4], m.cpu.r[0]), (111, 222, DATA + 8));
    m.mem.write_u32(DATA + 0x20, 7).unwrap();
    m.mem.write_u32(DATA + 0x24, 8).unwrap();
    m.cpu.r[5] = DATA + 0x20;
    m.run(1);
    assert_eq!(
        (m.cpu.r[5], m.cpu.r[6]),
        (7, 8),
        "base in the list: loaded value wins, no write-back"
    );
}

#[test]
fn conditional_branches_follow_the_flags() {
    // b<cond> #+8 at BASE: target = BASE + 4 + 8.
    let taken = |cond: u16, n, z, c, v| {
        let mut m = machine(&[0xd000 | cond << 8 | 4]);
        (m.cpu.n, m.cpu.z, m.cpu.c, m.cpu.v) = (n, z, c, v);
        m.run(1);
        m.cpu.r[15] == BASE + 12
    };
    assert!(
        taken(0x0, false, true, false, false) && !taken(0x0, false, false, false, false),
        "eq"
    );
    assert!(
        taken(0x1, false, false, false, false) && !taken(0x1, false, true, false, false),
        "ne"
    );
    assert!(
        taken(0x2, false, false, true, false) && !taken(0x2, false, false, false, false),
        "cs"
    );
    assert!(
        taken(0x3, false, false, false, false) && !taken(0x3, false, false, true, false),
        "cc"
    );
    assert!(
        taken(0x4, true, false, false, false) && !taken(0x4, false, false, false, false),
        "mi"
    );
    assert!(
        taken(0x5, false, false, false, false) && !taken(0x5, true, false, false, false),
        "pl"
    );
    assert!(
        taken(0x6, false, false, false, true) && !taken(0x6, false, false, false, false),
        "vs"
    );
    assert!(
        taken(0x7, false, false, false, false) && !taken(0x7, false, false, false, true),
        "vc"
    );
    assert!(
        taken(0x8, false, false, true, false) && !taken(0x8, false, true, true, false),
        "hi: c and not z"
    );
    assert!(
        taken(0x9, false, true, true, false)
            && taken(0x9, false, false, false, false)
            && !taken(0x9, false, false, true, false),
        "ls"
    );
    assert!(
        taken(0xa, true, false, false, true)
            && taken(0xa, false, false, false, false)
            && !taken(0xa, true, false, false, false),
        "ge: n == v"
    );
    assert!(
        taken(0xb, true, false, false, false) && !taken(0xb, false, false, false, false),
        "lt: n != v"
    );
    assert!(
        taken(0xc, false, false, false, false)
            && !taken(0xc, false, true, false, false)
            && !taken(0xc, true, false, false, false),
        "gt"
    );
    assert!(
        taken(0xd, false, true, false, false)
            && taken(0xd, true, false, false, false)
            && !taken(0xd, false, false, false, false),
        "le"
    );
}

#[test]
fn branch_offsets_are_signed_and_unconditional_branches_reach_further() {
    // b<ne> #-6: imm8 = 0xfd (-3 * 2); at BASE + 8 the target is BASE + 8 + 4 - 6 = BASE + 6.
    let mut m = machine(&[]);
    m.mem.write_u16(BASE + 8, 0xd100 | 0xfd).unwrap();
    m.cpu.r[15] = BASE + 8;
    m.run(1);
    assert_eq!(m.cpu.r[15], BASE + 6);
    // b #-4 (imm11 = 0x7fe, i.e. -2 * 2): from BASE + 0x10 the target is BASE + 0x10 + 4 - 4.
    let mut m = machine(&[]);
    m.mem.write_u16(BASE + 0x10, 0xe000 | 0x7fe).unwrap();
    m.cpu.r[15] = BASE + 0x10;
    m.run(1);
    assert_eq!(m.cpu.r[15], BASE + 0x10);
    // b #+0x7fe * 2 reaches 4 KiB forward from the largest positive imm11 (0x3ff).
    let mut m = machine(&[0xe000 | 0x3ff]);
    m.run(1);
    assert_eq!(m.cpu.r[15], BASE + 4 + 0x7fe);
}

#[test]
fn cbz_and_cbnz_branch_forward_on_zero_and_nonzero() {
    // cbz r1, #+6 at BASE: imm5 = 3 (i = 0): target BASE + 4 + 6 = BASE + 10 ; cbnz sets bit 11.
    let cb = |op: u16, i: u16, imm5: u16, rn: u16| 0xb100 | op << 11 | i << 9 | imm5 << 3 | rn;
    let go = |instr: u16, r1: u32| {
        let mut m = machine(&[instr]);
        m.cpu.r[1] = r1;
        m.run(1);
        m.cpu.r[15]
    };
    assert_eq!(go(cb(0, 0, 3, 1), 0), BASE + 10);
    assert_eq!(go(cb(0, 0, 3, 1), 5), BASE + 2);
    assert_eq!(go(cb(1, 0, 3, 1), 5), BASE + 10);
    assert_eq!(go(cb(1, 0, 3, 1), 0), BASE + 2);
    assert_eq!(
        go(cb(0, 1, 3, 1), 0),
        BASE + 4 + 0x46,
        "i adds 64 to the offset"
    );
}

#[test]
fn add_and_sub_sp_scale_by_four() {
    let mut m = machine(&[0xb000 | 5, 0xb080 | 2]);
    m.cpu.r[13] = DATA;
    m.run(1);
    assert_eq!(m.cpu.r[13], DATA + 20);
    m.run(1);
    assert_eq!(m.cpu.r[13], DATA + 12);
}

#[test]
fn a_failed_access_is_an_error_with_the_address() {
    let mut m = machine(&[rr(0b100, 2, 1, 0)]);
    m.cpu.r[1] = 0x4000_0000;
    assert_eq!(
        m.cpu.step(&mut m.mem),
        Err(Error::Access {
            pc: BASE,
            address: 0x4000_0000
        })
    );
    assert_eq!(m.cpu.r[15], BASE, "the instruction did not complete");
}

#[test]
fn a_faulting_ldm_leaves_every_register_untouched() {
    // ldmia r0, {r0, r1}: the first word is the last one mapped, the second faults. Retrying must see the old base.
    let mut m = machine(&[0xc800 | 0b11]);
    m.cpu.r[0] = DATA + 0xfc;
    m.cpu.r[1] = 77;
    m.mem.write_u32(DATA + 0xfc, 5).unwrap();
    assert!(
        matches!(m.cpu.step(&mut m.mem), Err(Error::Access { address, .. }) if address == DATA + 0x100)
    );
    assert_eq!(
        (m.cpu.r[0], m.cpu.r[1], m.cpu.r[15]),
        (DATA + 0xfc, 77, BASE)
    );
}
