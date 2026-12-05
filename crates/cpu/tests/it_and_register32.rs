//! IT blocks, 16-bit extend/reverse/hints, and the 32-bit register forms (shift by register, extend, reverse, `clz`,
//! multiplies, divides). Expected values are worked out by hand from the manual's definitions.
use cpu::{Cpu, Error};
use loader::Memory;

const BASE: u32 = 0x8100_0000;

/// Runs `code` (halfwords at BASE) for `steps` instructions.
fn run_n(code: &[u16], steps: usize, setup: impl Fn(&mut Cpu)) -> (Cpu, Result<(), Error>) {
    let mut m = Memory::new();
    m.map(BASE, 0x1000).unwrap();
    for (i, h) in code.iter().enumerate() {
        m.write_u16(BASE + 2 * i as u32, *h).unwrap();
    }
    let mut c = Cpu::new(BASE);
    setup(&mut c);
    for _ in 0..steps {
        if let Err(e) = c.step(&mut m) {
            return (c, Err(e));
        }
    }
    (c, Ok(()))
}

fn run(code: &[u16], steps: usize, setup: impl Fn(&mut Cpu)) -> Cpu {
    let (c, r) = run_n(code, steps, setup);
    r.unwrap();
    c
}

fn flags(c: &Cpu) -> (bool, bool, bool, bool) {
    (c.n, c.z, c.c, c.v)
}

#[test]
fn ite_runs_one_arm_and_leaves_the_flags_alone() {
    // ite eq; moveq r0, #1; movne r0, #2
    let code = [0xbf0c, 0x2001, 0x2002];
    let c = run(&code, 3, |c| c.z = true);
    assert_eq!(c.r[0], 1);
    assert_eq!(
        (flags(&c), c.it, c.r[15]),
        ((false, true, false, false), 0, BASE + 6)
    );
    let c = run(&code, 3, |c| c.z = false);
    assert_eq!(c.r[0], 2);
    assert_eq!(flags(&c), (false, false, false, false));
}

#[test]
fn a_skipped_block_advances_and_the_next_instruction_sets_flags() {
    // itt eq; movs r0, #1; movs r1, #1; movs r2, #0 (outside the block)
    let c = run(&[0xbf04, 0x2001, 0x2101, 0x2200], 4, |_| {});
    assert_eq!((c.r[0], c.r[1], c.it), (0, 0, 0));
    assert!(c.z, "the movs after the block sets Z");
}

#[test]
fn comparisons_inside_a_block_still_set_the_flags() {
    // it eq; cmpeq r0, #5
    let c = run(&[0xbf08, 0x2805], 2, |c| {
        c.z = true;
        c.r[0] = 7;
    });
    assert_eq!(flags(&c), (false, false, true, false));
}

#[test]
fn a_32_bit_instruction_in_a_block_is_skipped_whole() {
    // it ne; movne.w r0, #1 (0xf04f 0x0001); movs r1, #3 outside
    let c = run(&[0xbf18, 0xf04f, 0x0001, 0x2103], 3, |c| c.z = true);
    assert_eq!((c.r[0], c.r[1], c.r[15]), (0, 3, BASE + 8));
}

#[test]
fn it_inside_a_block_and_wfi_are_refused() {
    let (c, r) = run_n(&[0xbf08, 0xbf08], 2, |c| c.z = true);
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    assert_eq!(c.r[15], BASE + 2);
    // The nested IT is refused even when the outer condition fails and it would be skipped.
    let (c, r) = run_n(&[0xbf08, 0xbf08], 2, |c| c.z = false);
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    assert_eq!((c.r[15], c.it), (BASE + 2, 0x08));
    let (_, r) = run_n(&[0xbf30], 1, |_| {});
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    run(&[0xbf00, 0xbf10, 0xbf40], 3, |_| {}); // nop, yield, sev
}

#[test]
fn it_al_accepts_masks_with_one_set_bit_only() {
    // itt al; movs r0, #1; movs r1, #2
    let c = run(&[0xbfe4, 0x2001, 0x2102], 3, |_| {});
    assert_eq!((c.r[0], c.r[1], c.it), (1, 2, 0));
    // ite al has an else slot: refused
    let (_, r) = run_n(&[0xbfec], 1, |_| {});
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
}

#[test]
fn extend_and_reverse_16_bit() {
    let one = |op: u16, v: u32| run(&[op], 1, |c| c.r[1] = v).r[0];
    // sxth, sxtb, uxth, uxtb r0, r1
    assert_eq!(one(0xb208, 0x1_8000), 0xffff_8000);
    assert_eq!(one(0xb248, 0x1ff), 0xffff_ffff);
    assert_eq!(one(0xb288, 0x1_8000), 0x8000);
    assert_eq!(one(0xb2c8, 0x1ff), 0xff);
    // rev, rev16, revsh
    assert_eq!(one(0xba08, 0x1122_3344), 0x4433_2211);
    assert_eq!(one(0xba48, 0x1122_3344), 0x2211_4433);
    assert_eq!(one(0xbac8, 0x0000_0080), 0xffff_8000);
}

/// 32-bit `0xfaxx` register forms: (first, second) halfwords.
fn fa(op1: u16, rn: u16, op2: u16, rd: u16, rm: u16) -> [u16; 2] {
    [0xfa00 | op1 << 4 | rn, 0xf000 | rd << 8 | op2 << 4 | rm]
}

#[test]
fn shifts_by_a_register_use_the_low_byte() {
    let lsl = run(&fa(0b0000, 1, 0, 0, 2), 1, |c| {
        c.r[1] = 1;
        c.r[2] = 0x104; // only the low byte, 4, counts
    });
    assert_eq!(lsl.r[0], 16);
    // lsrs by 32: result 0, carry = bit 31
    let c = run(&fa(0b0011, 1, 0, 0, 2), 1, |c| {
        c.r[1] = 0x8000_0000;
        c.r[2] = 32;
    });
    assert_eq!((c.r[0], flags(&c)), (0, (false, true, true, false)));
    // asrs by 40: all sign bits
    let c = run(&fa(0b0101, 1, 0, 0, 2), 1, |c| {
        c.r[1] = 0x8000_0000;
        c.r[2] = 40;
    });
    assert_eq!(
        (c.r[0], flags(&c)),
        (0xffff_ffff, (true, false, true, false))
    );
    // ror by 36 = ror by 4
    let c = run(&fa(0b0110, 1, 0, 0, 2), 1, |c| {
        c.r[1] = 0x0000_0012;
        c.r[2] = 36;
    });
    assert_eq!(c.r[0], 0x2000_0001);
    // a zero amount keeps the carry
    let c = run(&fa(0b0001, 1, 0, 0, 2), 1, |c| {
        c.r[1] = 5;
        c.c = true;
    });
    assert_eq!((c.r[0], c.c), (5, true));
}

#[test]
fn extend_with_rotation_and_addend() {
    // uxth.w r0, r1, ror #8
    let c = run(&fa(0b0001, 15, 0b1001, 0, 1), 1, |c| c.r[1] = 0x1234_5678);
    assert_eq!(c.r[0], 0x3456);
    // sxtb.w r0, r1
    let c = run(&fa(0b0100, 15, 0b1000, 0, 1), 1, |c| c.r[1] = 0x80);
    assert_eq!(c.r[0], 0xffff_ff80);
    // uxtab r0, r5, r1
    let c = run(&fa(0b0101, 5, 0b1000, 0, 1), 1, |c| {
        c.r[5] = 0x100;
        c.r[1] = 0x1ff;
    });
    assert_eq!(c.r[0], 0x1ff);
    // sxtah r0, r5, r1
    let c = run(&fa(0b0000, 5, 0b1000, 0, 1), 1, |c| {
        c.r[5] = 1;
        c.r[1] = 0x8000;
    });
    assert_eq!(c.r[0], 0xffff_8001);
}

#[test]
fn reverse_and_count_leading_zeros() {
    let go = |op1: u16, op2: u16, v: u32| run(&fa(op1, 1, op2, 0, 1), 1, |c| c.r[1] = v).r[0];
    assert_eq!(go(0b1001, 0b1000, 0x1122_3344), 0x4433_2211); // rev
    assert_eq!(go(0b1001, 0b1001, 0x1122_3344), 0x2211_4433); // rev16
    assert_eq!(go(0b1001, 0b1010, 1), 0x8000_0000); // rbit
    assert_eq!(go(0b1001, 0b1011, 0x80), 0xffff_8000); // revsh
    assert_eq!(go(0b1011, 0b1000, 1), 31); // clz
    assert_eq!(go(0b1011, 0b1000, 0), 32);
}

/// `0xfbxx`: (first, second) halfwords with `l` carrying the register fields as given.
fn fb(op1: u16, rn: u16, l: u16) -> [u16; 2] {
    [0xfb00 | op1 << 4 | rn, l]
}

#[test]
fn multiplies() {
    let regs = |c: &mut Cpu| {
        c.r[1] = 6;
        c.r[2] = 7;
        c.r[3] = 100;
    };
    // mul r0, r1, r2; mla r0, r1, r2, r3; mls r0, r1, r2, r3
    assert_eq!(run(&fb(0, 1, 0xf002), 1, regs).r[0], 42);
    assert_eq!(run(&fb(0, 1, 0x3002), 1, regs).r[0], 142);
    assert_eq!(run(&fb(0, 1, 0x3012), 1, regs).r[0], 58);
    // smull r4, r5, r1, r2 with r1 = -2, r2 = 3
    let c = run(&fb(0x8, 1, 0x4502), 1, |c| {
        c.r[1] = -2i32 as u32;
        c.r[2] = 3;
    });
    assert_eq!((c.r[4], c.r[5]), (0xffff_fffa, 0xffff_ffff));
    // umull: 0xffffffff * 2
    let c = run(&fb(0xa, 1, 0x4502), 1, |c| {
        c.r[1] = u32::MAX;
        c.r[2] = 2;
    });
    assert_eq!((c.r[4], c.r[5]), (0xffff_fffe, 1));
    // umlal adds the existing r5:r4 = 0x1_00000001
    let c = run(&fb(0xe, 1, 0x4502), 1, |c| {
        c.r[1] = 3;
        c.r[2] = 5;
        c.r[4] = 1;
        c.r[5] = 1;
    });
    assert_eq!((c.r[4], c.r[5]), (16, 1));
    // smlal with a negative product
    let c = run(&fb(0xc, 1, 0x4502), 1, |c| {
        c.r[1] = -3i32 as u32;
        c.r[2] = 2;
        c.r[4] = 10;
        c.r[5] = 0;
    });
    assert_eq!((c.r[4], c.r[5]), (4, 0));
}

#[test]
fn divides_truncate_and_divide_by_zero_gives_zero() {
    let div = |op1: u16, a: u32, b: u32| {
        run(&fb(op1, 1, 0xf0f2), 1, |c| {
            c.r[1] = a;
            c.r[2] = b;
        })
        .r[0]
    };
    assert_eq!(div(0x9, -7i32 as u32, 2), -3i32 as u32);
    assert_eq!(div(0xb, 0xffff_fff9, 2), 0x7fff_fffc);
    assert_eq!(div(0x9, 5, 0), 0);
    assert_eq!(div(0xb, 5, 0), 0);
    assert_eq!(div(0x9, i32::MIN as u32, -1i32 as u32), i32::MIN as u32);
}

#[test]
fn unsupported_and_unpredictable_register_forms_are_refused() {
    for code in [
        fa(0b0010, 15, 0b1000, 0, 1), // sxtb16
        fa(0b1000, 1, 0b0000, 0, 2),  // a parallel add
        fb(0, 1, 0xfd02),             // mul with sp as the destination
        fb(0x8, 1, 0x4402),           // smull with the same destination twice
        fa(0b0000, 1, 0, 15, 2),      // lsl with pc as the destination
        fa(0b0000, 1, 0b1100, 0, 2),  // an unallocated extend encoding
        fb(0, 1, 0xd002),             // mla with sp as the addend
    ] {
        let (c, r) = run_n(&code, 1, |c| c.r[0] = 0x77);
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
        assert_eq!((c.r[0], c.r[15]), (0x77, BASE));
    }
}
