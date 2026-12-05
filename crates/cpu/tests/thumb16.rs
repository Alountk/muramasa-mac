//! Hand-assembled 16-bit Thumb instructions, with the expected results worked out from the instruction definitions in
//! the ARM Architecture Reference Manual (not produced by this interpreter).
use cpu::{add_with_carry, Cpu, Error};
use loader::Memory;

const BASE: u32 = 0x8100_0000;

// Encoders written from the manual's encoding diagrams.
fn shift_imm(kind: u16, imm5: u16, rm: u16, rd: u16) -> u16 {
    kind << 11 | imm5 << 6 | rm << 3 | rd
}
fn add_sub(sub: bool, immediate: bool, rm_or_imm3: u16, rn: u16, rd: u16) -> u16 {
    0b00011 << 11
        | u16::from(immediate) << 10
        | u16::from(sub) << 9
        | rm_or_imm3 << 6
        | rn << 3
        | rd
}
fn imm8(op: u16, rdn: u16, imm: u16) -> u16 {
    0b001 << 13 | op << 11 | rdn << 8 | imm
}
fn alu(op: u16, rm: u16, rdn: u16) -> u16 {
    0b010000 << 10 | op << 6 | rm << 3 | rdn
}
fn hi(op: u16, rm: u16, rdn: u16) -> u16 {
    0b010001 << 10 | op << 8 | (rdn >> 3) << 7 | rm << 3 | (rdn & 7)
}
const BX: u16 = 3;

/// Runs `code` from `BASE` with `setup` applied to registers and flags first, one instruction per halfword.
fn run(code: &[u16], setup: impl Fn(&mut Cpu)) -> Cpu {
    let mut m = Memory::new();
    m.map(BASE, 0x100).unwrap();
    for (i, h) in code.iter().enumerate() {
        m.write_u16(BASE + 2 * i as u32, *h).unwrap();
    }
    let mut c = Cpu::new(BASE);
    setup(&mut c);
    for _ in code {
        c.step(&mut m).unwrap();
    }
    c
}

fn flags(c: &Cpu) -> (bool, bool, bool, bool) {
    (c.n, c.z, c.c, c.v)
}

#[test]
fn add_with_carry_matches_the_definition() {
    assert_eq!(add_with_carry(1, 2, false), (3, false, false));
    assert_eq!(add_with_carry(0xffff_ffff, 1, false), (0, true, false)); // unsigned carry, no signed overflow
    assert_eq!(
        add_with_carry(0x7fff_ffff, 1, false),
        (0x8000_0000, false, true)
    ); // signed overflow only
    assert_eq!(
        add_with_carry(0x8000_0000, 0x8000_0000, false),
        (0, true, true)
    );
    assert_eq!(add_with_carry(0xffff_ffff, 0, true), (0, true, false));
    // a - b is a + !b + 1: 5 - 5 sets carry (no borrow), 5 - 6 clears it.
    assert_eq!(add_with_carry(5, !5, true), (0, true, false));
    assert_eq!(add_with_carry(5, !6, true), (0xffff_ffff, false, false));
}

#[test]
fn immediate_moves_and_arithmetic_set_flags() {
    let c = run(&[imm8(0, 0, 5), imm8(2, 0, 250), imm8(2, 0, 1)], |_| {});
    assert_eq!(c.r[0], 0x100); // 5 + 250 + 1 = 256
    assert_eq!(flags(&c), (false, false, false, false));
    let c = run(&[imm8(0, 1, 0)], |c| c.n = true);
    assert_eq!(
        (c.r[1], flags(&c)),
        (0, (false, true, false, false)),
        "movs #0 sets Z, clears N"
    );
    let c = run(&[imm8(3, 2, 6)], |c| c.r[2] = 5);
    assert_eq!(c.r[2], 0xffff_ffff, "5 - 6");
    assert_eq!(
        flags(&c),
        (true, false, false, false),
        "borrow: carry clear"
    );
    let c = run(&[imm8(1, 3, 7)], |c| c.r[3] = 7);
    assert_eq!(
        (c.r[3], flags(&c)),
        (7, (false, true, true, false)),
        "cmp equal: Z and C, register unchanged"
    );
}

#[test]
fn add_and_subtract_register_and_three_bit_immediate() {
    let c = run(&[add_sub(false, true, 3, 0, 1)], |c| c.r[0] = 10);
    assert_eq!(c.r[1], 13);
    let c = run(&[add_sub(true, false, 2, 1, 3)], |c| {
        c.r[1] = 0x8000_0000;
        c.r[2] = 1;
    });
    assert_eq!(c.r[3], 0x7fff_ffff);
    assert_eq!(
        flags(&c),
        (false, false, true, true),
        "signed overflow, no borrow"
    );
    let c = run(&[add_sub(false, false, 2, 1, 0)], |c| {
        c.r[1] = 0xffff_ffff;
        c.r[2] = 1;
    });
    assert_eq!((c.r[0], flags(&c)), (0, (false, true, true, false)));
}

#[test]
fn shifts_by_immediate_including_the_encoded_32() {
    let c = run(&[shift_imm(0, 4, 1, 0)], |c| c.r[1] = 0xf000_0001);
    assert_eq!(
        (c.r[0], c.c),
        (0x0000_0010, true),
        "lsl #4: last bit shifted out is bit 28 = 1"
    );
    let c = run(&[shift_imm(0, 0, 1, 0)], |c| {
        c.r[1] = 0x8000_0000;
        c.c = true;
    });
    assert_eq!(
        (c.r[0], c.c, c.n),
        (0x8000_0000, true, true),
        "lsl #0 leaves the carry alone"
    );
    let c = run(&[shift_imm(1, 0, 1, 0)], |c| c.r[1] = 0x8000_0000);
    assert_eq!((c.r[0], c.c, c.z), (0, true, true), "lsr #0 means lsr #32");
    let c = run(&[shift_imm(2, 0, 1, 0)], |c| c.r[1] = 0x8000_0000);
    assert_eq!(
        (c.r[0], c.c, c.n),
        (0xffff_ffff, true, true),
        "asr #0 means asr #32"
    );
    let c = run(&[shift_imm(2, 3, 1, 0)], |c| c.r[1] = 0x8000_0005);
    assert_eq!(
        (c.r[0], c.c),
        (0xf000_0000, true),
        "asr #3: the carry is bit 2 of the value, and 5 = 0b101 has it set"
    );
}

#[test]
fn register_shifts_use_the_low_byte_and_the_edge_cases() {
    // lsls r0, r1 (alu op 2): amount in r1.
    let by = |op: u16, value: u32, amount: u32, carry: bool| {
        let c = run(&[alu(op, 1, 0)], |c| {
            c.r[0] = value;
            c.r[1] = amount;
            c.c = carry;
        });
        (c.r[0], c.c)
    };
    assert_eq!(
        by(2, 0xffff_ffff, 0, true),
        (0xffff_ffff, true),
        "shift by 0 keeps the carry"
    );
    assert_eq!(by(2, 3, 32, false), (0, true), "lsl by 32: carry is bit 0");
    assert_eq!(by(2, 3, 33, true), (0, false), "lsl by more than 32");
    assert_eq!(
        by(2, 1, 0x100, true),
        (1, true),
        "only the low byte counts: 0x100 is a shift by 0"
    );
    assert_eq!(
        by(3, 0x8000_0000, 32, false),
        (0, true),
        "lsr by 32: carry is bit 31"
    );
    assert_eq!(by(3, 0xffff_ffff, 40, true), (0, false));
    assert_eq!(
        by(4, 0x8000_0000, 40, false),
        (0xffff_ffff, true),
        "asr by 40 fills with the sign"
    );
    assert_eq!(
        by(4, 0x4000_0000, 31, false),
        (0, true),
        "asr by 31: the carry is bit 30"
    );
    assert_eq!(
        by(4, 0x3fff_ffff, 31, true),
        (0, false),
        "asr by 31 when bit 30 is clear"
    );
    assert_eq!(
        by(7, 0x0000_0001, 1, false),
        (0x8000_0000, true),
        "ror by 1"
    );
    assert_eq!(
        by(7, 0x8000_0001, 32, false),
        (0x8000_0001, true),
        "ror by a multiple of 32: value kept, carry = bit 31"
    );
    assert_eq!(
        by(7, 0x1234, 0, true),
        (0x1234, true),
        "ror by 0 keeps the carry"
    );
}

#[test]
fn register_alu_operations() {
    let two = |op: u16, a: u32, b: u32, carry: bool| {
        let c = run(&[alu(op, 1, 0)], |c| {
            c.r[0] = a;
            c.r[1] = b;
            c.c = carry;
            c.v = true; // logical operations must leave V alone
        });
        (c.r[0], flags(&c))
    };
    assert_eq!(
        two(0x0, 0xff00, 0x0ff0, false),
        (0x0f00, (false, false, false, true)),
        "ands"
    );
    assert_eq!(
        two(0x1, 0xff, 0xff, true),
        (0, (false, true, true, true)),
        "eors: Z; C and V unchanged"
    );
    assert_eq!(
        two(0xc, 0x8000_0000, 1, false),
        (0x8000_0001, (true, false, false, true)),
        "orrs"
    );
    assert_eq!(
        two(0xe, 0xff, 0x0f, false),
        (0xf0, (false, false, false, true)),
        "bics"
    );
    assert_eq!(
        two(0xf, 0, 0, false),
        (0xffff_ffff, (true, false, false, true)),
        "mvns"
    );
    assert_eq!(
        two(0xd, 0x10000, 0x10000, true),
        (0, (false, true, true, true)),
        "muls: low 32 bits, C and V unchanged"
    );
    assert_eq!(
        two(0x5, 0xffff_ffff, 0, true),
        (0, (false, true, true, false)),
        "adcs: -1 + 0 + 1"
    );
    assert_eq!(
        two(0x6, 5, 3, true),
        (2, (false, false, true, false)),
        "sbcs with carry set: 5 - 3"
    );
    assert_eq!(
        two(0x6, 5, 3, false),
        (1, (false, false, true, false)),
        "sbcs with carry clear: 5 - 3 - 1"
    );
    assert_eq!(
        two(0x9, 0, 5, false),
        (0xffff_fffb, (true, false, false, false)),
        "rsbs rd, rm, #0: negate"
    );
    assert_eq!(
        two(0x9, 0, 0, false),
        (0, (false, true, true, false)),
        "negating 0 gives carry"
    );
    // tst, cmp, cmn compare without writing.
    assert_eq!(two(0x8, 0xf0, 0x0f, false).0, 0xf0);
    assert!(
        two(0x8, 0xf0, 0x0f, false).1 .1,
        "tst: Z when no common bits"
    );
    assert_eq!(
        two(0xa, 3, 5, false),
        (3, (true, false, false, false)),
        "cmp 3, 5: negative, borrow"
    );
    assert_eq!(
        two(0xb, 0xffff_ffff, 1, false),
        (0xffff_ffff, (false, true, true, false)),
        "cmn: -1 + 1"
    );
}

#[test]
fn high_register_forms_and_branch_exchange() {
    // mov r8, r1 ; add r8, r8 ; cmp r8, r1 (flags only)
    let c = run(&[hi(2, 1, 8), hi(0, 8, 8), hi(1, 1, 8)], |c| c.r[1] = 0x21);
    assert_eq!(c.r[8], 0x42);
    assert_eq!(flags(&c), (false, false, true, false), "0x42 - 0x21");
    // mov and add do not touch the flags.
    let c = run(&[hi(2, 1, 8), hi(0, 1, 8)], |c| {
        c.r[1] = 1;
        c.n = true;
        c.z = true;
    });
    assert_eq!((c.r[8], c.n, c.z), (2, true, true));
    // add rd, pc reads the instruction address + 4.
    let c = run(&[hi(2, 15, 0)], |_| {});
    assert_eq!(c.r[0], BASE + 4);
    // bx r2: jump, staying in Thumb state because bit 0 is set.
    let c = run(&[hi(BX, 2, 0)], |c| c.r[2] = 0x8100_0041);
    assert_eq!((c.r[15], c.thumb), (0x8100_0040, true));
    // bx to an even address switches to ARM state.
    let c = run(&[hi(BX, 2, 0)], |c| c.r[2] = 0x8100_0040);
    assert_eq!((c.r[15], c.thumb), (0x8100_0040, false));
    // blx r3 (encoded with bit 7 set): lr = next instruction | 1.
    let c = run(&[hi(BX, 3, 8)], |c| c.r[3] = 0x8100_0081);
    assert_eq!((c.r[14], c.r[15]), ((BASE + 2) | 1, 0x8100_0080));
    // mov pc, r1 branches (no state change).
    let c = run(&[hi(2, 1, 15)], |c| c.r[1] = 0x8100_0021);
    assert_eq!((c.r[15], c.thumb), (0x8100_0020, true));
}

#[test]
fn what_is_not_implemented_stops_instead_of_guessing() {
    let mut m = Memory::new();
    m.map(BASE, 0x10).unwrap();
    m.write_u16(BASE, 0xb200).unwrap(); // sxth r0, r0: not implemented yet
    let mut c = Cpu::new(BASE);
    assert_eq!(
        c.step(&mut m),
        Err(Error::Unimplemented {
            pc: BASE,
            opcode: 0xb200
        })
    );
    assert_eq!(c.r[15], BASE, "state is unchanged");
    // ARM state is not implemented either.
    c.thumb = false;
    assert!(matches!(c.step(&mut m), Err(Error::Unimplemented { .. })));
    // Fetching from unmapped memory is reported.
    let mut c = Cpu::new(0x1000);
    assert!(matches!(c.step(&mut m), Err(Error::Fetch(_))));
}
