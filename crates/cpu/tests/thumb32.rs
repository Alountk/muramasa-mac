//! 32-bit Thumb-2 instructions: branches and the immediate data-processing forms. Encoders follow the encoding
//! diagrams (T1-T4 as numbered in the manual); expected values are worked out from the definitions.
use cpu::Cpu;
use loader::Memory;

const BASE: u32 = 0x8100_0000;

fn run(code: &[u16], at: u32, setup: impl Fn(&mut Cpu)) -> Cpu {
    let mut m = Memory::new();
    m.map(BASE, 0x1000).unwrap();
    for (i, h) in code.iter().enumerate() {
        m.write_u16(at + 2 * i as u32, *h).unwrap();
    }
    let mut c = Cpu::new(at);
    setup(&mut c);
    c.step(&mut m).unwrap();
    c
}

/// `bl`, `b.w` (T4) or `blx` with a signed byte offset: (first, second) halfwords.
fn long_branch(kind: u16, offset: i32) -> (u16, u16) {
    let o = offset as u32;
    let s = o >> 24 & 1;
    let (i1, i2) = (o >> 23 & 1, o >> 22 & 1);
    let (j1, j2) = (1 ^ i1 ^ s, 1 ^ i2 ^ s);
    let imm10 = (o >> 12 & 0x3ff) as u16;
    let imm11 = (o >> 1 & 0x7ff) as u16;
    // For blx the low bit of the second halfword is clear and bit 1 of the offset is not encoded.
    let imm11 = if kind == 0xc000 { imm11 & 0x7fe } else { imm11 };
    (
        0xf000 | (s as u16) << 10 | imm10,
        kind | (j1 as u16) << 13 | (j2 as u16) << 11 | imm11,
    )
}
const BL: u16 = 0xd000;
const BW: u16 = 0x9000;
const BLX: u16 = 0xc000;

fn cond_branch(cond: u16, offset: i32) -> (u16, u16) {
    let o = offset as u32;
    let (s, j2, j1) = (o >> 20 & 1, o >> 19 & 1, o >> 18 & 1);
    let imm6 = (o >> 12 & 0x3f) as u16;
    let imm11 = (o >> 1 & 0x7ff) as u16;
    (
        0xf000 | (s as u16) << 10 | cond << 6 | imm6,
        0x8000 | (j1 as u16) << 13 | (j2 as u16) << 11 | imm11,
    )
}

fn modified(op: u16, s: bool, rn: u16, rd: u16, imm12: u16) -> (u16, u16) {
    (
        0xf000 | (imm12 >> 11 & 1) << 10 | op << 5 | u16::from(s) << 4 | rn,
        (imm12 >> 8 & 7) << 12 | rd << 8 | (imm12 & 0xff),
    )
}

fn plain(kind: u16, rn: u16, rd: u16, imm12: u16) -> (u16, u16) {
    (
        0xf200 | (imm12 >> 11 & 1) << 10 | kind << 4 | rn,
        (imm12 >> 8 & 7) << 12 | rd << 8 | (imm12 & 0xff),
    )
}

fn go(pair: (u16, u16), setup: impl Fn(&mut Cpu)) -> Cpu {
    run(&[pair.0, pair.1], BASE, setup)
}

#[test]
fn bl_sets_lr_with_the_thumb_bit_and_reaches_both_directions() {
    let c = go(long_branch(BL, 0x1000), |_| {});
    assert_eq!((c.r[15], c.r[14]), (BASE + 4 + 0x1000, (BASE + 4) | 1));
    let c = go(long_branch(BL, -0x2000), |_| {});
    assert_eq!(c.r[15], BASE + 4 - 0x2000);
    // The extremes of the 25-bit signed offset.
    assert_eq!(
        go(long_branch(BL, 0x00ff_fffe), |_| {}).r[15],
        BASE + 4 + 0x00ff_fffe
    );
    assert_eq!(
        go(long_branch(BL, -0x0100_0000), |_| {}).r[15],
        BASE + 4 - 0x0100_0000
    );
    // An odd mix of the J bits: offsets whose bits 23 and 22 differ from the sign.
    for off in [0x0080_0002, 0x0040_0004, -0x0080_0002, -0x0040_0004, 2, -2] {
        assert_eq!(
            go(long_branch(BL, off), |_| {}).r[15],
            BASE.wrapping_add(4).wrapping_add(off as u32),
            "{off:#x}"
        );
    }
}

#[test]
fn b_w_does_not_touch_lr_and_blx_switches_to_arm_state() {
    let c = go(long_branch(BW, 0x40), |c| c.r[14] = 7);
    assert_eq!((c.r[15], c.r[14], c.thumb), (BASE + 4 + 0x40, 7, true));
    // blx: the target is word aligned from the instruction's pc (here BASE + 2, so Align(BASE + 6, 4) = BASE + 4).
    let (h, l) = long_branch(BLX, 0x100);
    let c = run(&[0, h, l], BASE + 2, |_| {});
    // The first halfword is a 16-bit instruction we do not execute: start at the second one.
    let _ = c;
    let mut m = Memory::new();
    m.map(BASE, 0x1000).unwrap();
    m.write_u16(BASE + 2, h).unwrap();
    m.write_u16(BASE + 4, l).unwrap();
    let mut c = Cpu::new(BASE + 2);
    c.step(&mut m).unwrap();
    assert_eq!(
        (c.r[15], c.r[14], c.thumb),
        (BASE + 4 + 0x100, (BASE + 6) | 1, false)
    );
}

#[test]
fn conditional_wide_branches_use_a_21_bit_offset() {
    // beq.w: taken with Z, not taken without; the offset reaches +-1 MiB.
    for off in [0x100, -0x100, 0x000f_fffe, -0x0010_0000, 0x0004_0002] {
        let taken = go(cond_branch(0, off), |c| c.z = true);
        assert_eq!(
            taken.r[15],
            BASE.wrapping_add(4).wrapping_add(off as u32),
            "{off:#x}"
        );
    }
    let not_taken = go(cond_branch(0, 0x100), |_| {});
    assert_eq!(not_taken.r[15], BASE + 4);
    // bne.w and bgt.w spot checks of the condition field.
    assert_eq!(go(cond_branch(1, 8), |_| {}).r[15], BASE + 12);
    assert_eq!(
        go(cond_branch(0xc, 8), |c| c.n = true).r[15],
        BASE + 4,
        "gt: not when n != v"
    );
    assert_eq!(
        go(cond_branch(0xc, 8), |c| (c.n, c.v) = (true, true)).r[15],
        BASE + 12
    );
}

#[test]
fn modified_immediates_expand_by_the_manual_rules() {
    // mov.w r0, #imm12 (orr with rn = pc) for each form of the encoding.
    let mov = |imm12| go(modified(2, true, 15, 0, imm12), |_| {});
    assert_eq!(mov(0x0ab).r[0], 0x0000_00ab);
    assert_eq!(mov(0x1ab).r[0], 0x00ab_00ab);
    assert_eq!(mov(0x2ab).r[0], 0xab00_ab00);
    assert_eq!(mov(0x3ab).r[0], 0xabab_abab);
    // Rotated: 0xab with bit 7 forced, rotated right by 9 (imm12[11:7] = 9): 0xab ror 9 = 0x5580_0000.
    let c = mov(0x4ab);
    assert_eq!(c.r[0], 0x5580_0000);
    assert!(!c.c, "carry out is bit 31 of the result");
    // imm12 = 0x880: rotation imm12[11:7] = 0b10001 = 17 of 0x80 moves bit 7 to bit 22.
    assert_eq!(mov(0x880).r[0], 0x0040_0000);
}

#[test]
fn arithmetic_with_modified_immediates_sets_flags_when_asked() {
    let r = go(modified(8, false, 2, 1, 0x1ab), |c| c.r[2] = 0x0100_0000);
    assert_eq!(r.r[1], 0x0100_0000 + 0x00ab_00ab);
    assert_eq!(
        (r.n, r.z, r.c, r.v),
        (false, false, false, false),
        "add without s: flags untouched"
    );
    let r = go(modified(8, true, 2, 1, 0x0ff), |c| c.r[2] = 0xffff_ff01);
    assert_eq!(
        (r.r[1], r.c, r.z),
        (0, true, true),
        "adds: 0xffffff01 + 0xff carries out to zero"
    );
    // cmp.w r2, #5 = sub with rd = pc and s set: flags only.
    let r = go(modified(13, true, 2, 15, 5), |c| c.r[2] = 3);
    assert_eq!((r.r[2], r.n, r.c, r.z, r.v), (3, true, false, false, false));
    // cmn.w r2, #1
    let r = go(modified(8, true, 2, 15, 1), |c| c.r[2] = 0xffff_ffff);
    assert_eq!((r.r[2], r.z, r.c), (0xffff_ffff, true, true));
    // rsb.w r1, r2, #10 = 10 - r2
    let r = go(modified(14, false, 2, 1, 10), |c| c.r[2] = 3);
    assert_eq!(r.r[1], 7);
    // adc / sbc use the carry flag.
    let r = go(modified(10, false, 2, 1, 1), |c| {
        c.r[2] = 5;
        c.c = true;
    });
    assert_eq!(r.r[1], 7);
    let r = go(modified(11, false, 2, 1, 1), |c| {
        c.r[2] = 5;
        c.c = false;
    });
    assert_eq!(r.r[1], 3, "sbc with carry clear: 5 - 1 - 1");
    // sub with sp as destination: sub.w sp, sp, #8
    let r = go(modified(13, false, 13, 13, 8), |c| c.r[13] = 0x100);
    assert_eq!(r.r[13], 0xf8);
}

#[test]
fn logical_operations_take_the_carry_from_the_immediate_only_when_it_is_rotated() {
    // ands r1, r2, #0x4ab-form (rotated): carry = bit 31 of the expanded value.
    let r = go(modified(0, true, 2, 1, 0x4ab), |c| {
        c.r[2] = 0xffff_ffff;
        c.c = true;
        c.v = true;
    });
    assert_eq!(
        (r.r[1], r.c, r.v),
        (0x5580_0000, false, true),
        "rotated immediate: carry becomes bit 31 (0); v unchanged"
    );
    let r = go(modified(0, true, 2, 1, 0x0ab), |c| {
        c.r[2] = 0xffff_ffff;
        c.c = true;
    });
    assert!(r.c, "unrotated immediate leaves the carry alone");
    // tst.w, teq.w (rd = pc, s set): flags only.
    let r = go(modified(0, true, 2, 15, 0x0f0), |c| c.r[2] = 0x0f);
    assert_eq!((r.r[2], r.z), (0x0f, true));
    let r = go(modified(4, true, 2, 15, 0x0ff), |c| c.r[2] = 0xff);
    assert!(r.z, "teq of equal values");
    // bic, orr, orn, eor, mvn
    assert_eq!(
        go(modified(1, false, 2, 1, 0x0f0), |c| c.r[2] = 0xff).r[1],
        0x0f
    );
    assert_eq!(
        go(modified(2, false, 2, 1, 0x0f0), |c| c.r[2] = 0x0f).r[1],
        0xff
    );
    assert_eq!(
        go(modified(3, false, 2, 1, 0x0f0), |c| c.r[2] = 0x0f).r[1],
        0xffff_ff0f
    );
    assert_eq!(
        go(modified(4, false, 2, 1, 0x0f0), |c| c.r[2] = 0xff).r[1],
        0x0f
    );
    assert_eq!(
        go(modified(3, false, 15, 1, 0x0f0), |_| {}).r[1],
        0xffff_ff0f,
        "mvn.w: orn with rn = pc"
    );
    let r = go(modified(2, true, 15, 1, 0x000), |c| c.c = true);
    assert_eq!((r.r[1], r.z, r.c), (0, true, true), "movs.w #0 sets Z");
}

#[test]
fn plain_immediates_movw_movt_addw_subw() {
    // movw r0, #0x1234: imm4 = 1 in the rn field, imm12 = i:imm3:imm8 = 0x234.
    let r = go(plain(4, 1, 0, 0x234), |_| {});
    assert_eq!(r.r[0], 0x1234);
    let r = go(plain(12, 0xa, 0, 0x3cd), |c| c.r[0] = 0x1234);
    // imm16 = imm4:imm12 = 0xa:0x3cd = 0xa3cd
    assert_eq!(r.r[0], 0xa3cd_1234);
    let r = go(plain(12, 0, 0, 0xfff), |c| c.r[0] = 0xdead_beef);
    assert_eq!(r.r[0], 0x0fff_beef, "movt keeps the low half");
    // addw / subw: 12-bit immediate, flags untouched.
    let r = go(plain(0, 3, 4, 0xfff), |c| {
        c.r[3] = 1;
        c.z = true;
    });
    assert_eq!((r.r[4], r.z), (0x1000, true));
    let r = go(plain(10, 3, 4, 0x800), |c| c.r[3] = 0x10);
    assert_eq!(r.r[4], 0x10u32.wrapping_sub(0x800));
}

#[test]
fn bitfield_instructions() {
    // Encoders: lsb = imm3:imm2, msb/widthm1 in the low five bits of the second halfword.
    let bf = |kind: u16, rn: u16, rd: u16, lsb: u16, top: u16| {
        (
            0xf200 | kind << 4 | rn,
            (lsb >> 2) << 12 | rd << 8 | (lsb & 3) << 6 | top,
        )
    };
    // ubfx r0, r1, #4, #8 (widthm1 = 7)
    assert_eq!(go(bf(28, 1, 0, 4, 7), |c| c.r[1] = 0x1234_5678).r[0], 0x67);
    // sbfx r0, r1, #4, #8 of 0x58f.. field 0x8f: sign extended
    assert_eq!(
        go(bf(20, 1, 0, 4, 7), |c| c.r[1] = 0x1234_58f0).r[0],
        0xffff_ff8f
    );
    assert_eq!(
        go(bf(20, 1, 0, 4, 7), |c| c.r[1] = 0x1234_5870).r[0],
        0xffff_ff87,
        "field 0x87 has its top bit set"
    );
    assert_eq!(go(bf(20, 1, 0, 4, 7), |c| c.r[1] = 0x1234_5470).r[0], 0x47);
    // bfi r0, r1, #8, #8 (msb = 15)
    assert_eq!(
        go(bf(22, 1, 0, 8, 15), |c| {
            c.r[0] = 0xffff_ffff;
            c.r[1] = 0x1234_5612;
        })
        .r[0],
        0xffff_12ff
    );
    // bfc r0, #8, #8 (rn = pc)
    assert_eq!(
        go(bf(22, 15, 0, 8, 15), |c| c.r[0] = 0xffff_ffff).r[0],
        0xffff_00ff
    );
    // Full width: ubfx r0, r1, #0, #32
    assert_eq!(
        go(bf(28, 1, 0, 0, 31), |c| c.r[1] = 0xdead_beef).r[0],
        0xdead_beef
    );
}

#[test]
fn a_rejected_blx_encoding_leaves_lr_and_pc_alone() {
    // `blx` with bit 0 of the second halfword set is not a valid encoding.
    let (h, l) = long_branch(BLX, 0x100);
    let mut m = Memory::new();
    m.map(BASE, 0x1000).unwrap();
    m.write_u16(BASE, h).unwrap();
    m.write_u16(BASE + 2, l | 1).unwrap();
    let mut c = Cpu::new(BASE);
    c.r[14] = 0x1234;
    assert!(c.step(&mut m).is_err());
    assert_eq!((c.r[14], c.r[15], c.thumb), (0x1234, BASE, true));
}
