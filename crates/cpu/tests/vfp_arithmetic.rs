//! VFP data processing. Encoders follow the encoding diagrams (`1110 1110 p D q r Vn | Vd 101 sz N op M 0 Vm`);
//! expected values are worked out by hand (bit patterns written out where the exact encoding matters).
use cpu::{Cpu, Error};
use loader::Memory;

const BASE: u32 = 0x8100_0000;

fn try_run(code: [u16; 2], prepare: impl Fn(&mut Cpu)) -> (Cpu, Result<(), Error>) {
    let mut m = Memory::new();
    m.map(BASE, 0x1000).unwrap();
    m.write_u16(BASE, code[0]).unwrap();
    m.write_u16(BASE + 2, code[1]).unwrap();
    let mut c = Cpu::new(BASE);
    prepare(&mut c);
    let r = c.step(&mut m);
    (c, r)
}

fn run(code: [u16; 2], prepare: impl Fn(&mut Cpu)) -> Cpu {
    let (c, r) = try_run(code, prepare);
    r.unwrap();
    assert_eq!(c.r[15], BASE + 4);
    c
}

/// Splits register number `n` into (Vx, X): singles are `Vx:X`, doubles `X:Vx`.
fn split(double: bool, n: u16) -> (u16, u16) {
    if double {
        (n & 0xf, n >> 4)
    } else {
        (n >> 1, n & 1)
    }
}

/// Three-register operation: `pqr` are bits 23, 21, 20 of the instruction.
fn dp(pqr: (u16, u16, u16), op: u16, double: bool, d: u16, n: u16, m: u16) -> [u16; 2] {
    let (vd, dd) = split(double, d);
    let (vn, nn) = split(double, n);
    let (vm, mm) = split(double, m);
    let (p, q, r) = pqr;
    [
        0xee00 | p << 7 | dd << 6 | q << 5 | r << 4 | vn,
        vd << 12 | 0x0a00 | u16::from(double) << 8 | nn << 7 | op << 6 | mm << 5 | vm,
    ]
}

const MLA: (u16, u16, u16) = (0, 0, 0);
const NML: (u16, u16, u16) = (0, 0, 1);
const MUL: (u16, u16, u16) = (0, 1, 0);
const ADD: (u16, u16, u16) = (0, 1, 1);
const DIV: (u16, u16, u16) = (1, 0, 0);

/// The "other" operations: `opc2` in the Vn field, `bit7` is the op bit above bit 6 (always set).
fn ext(opc2: u16, bit7: u16, double: bool, d: u16, m: u16, double_source: bool) -> [u16; 2] {
    let (vd, dd) = split(double, d);
    let (vm, mm) = split(double_source, m);
    // sz is the size of the destination for integer to float, of the source otherwise.
    let sz = if opc2 == 8 { double } else { double_source };
    [
        0xeeb0 | dd << 6 | opc2,
        vd << 12 | 0x0a00 | u16::from(sz) << 8 | bit7 << 7 | 1 << 6 | mm << 5 | vm,
    ]
}

fn f(c: &Cpu, i: usize) -> f32 {
    f32::from_bits(c.s[i])
}

fn d(c: &Cpu, i: usize) -> f64 {
    f64::from_bits(u64::from(c.s[2 * i]) | u64::from(c.s[2 * i + 1]) << 32)
}

fn set_d(c: &mut Cpu, i: usize, v: f64) {
    let b = v.to_bits();
    c.s[2 * i] = b as u32;
    c.s[2 * i + 1] = (b >> 32) as u32;
}

#[test]
fn single_add_sub_mul_div() {
    let prepare = |c: &mut Cpu| {
        c.s[1] = 1.5f32.to_bits();
        c.s[2] = 2.25f32.to_bits();
    };
    assert_eq!(f(&run(dp(ADD, 0, false, 0, 1, 2), prepare), 0), 3.75);
    assert_eq!(f(&run(dp(ADD, 1, false, 0, 1, 2), prepare), 0), -0.75);
    assert_eq!(f(&run(dp(MUL, 0, false, 0, 1, 2), prepare), 0), 3.375);
    assert_eq!(f(&run(dp(MUL, 1, false, 0, 1, 2), prepare), 0), -3.375);
    let c = run(dp(DIV, 0, false, 0, 2, 1), prepare);
    assert_eq!(f(&c, 0), 1.5);
    // 1.5 / 0 = +inf
    let c = run(dp(DIV, 0, false, 0, 1, 3), prepare);
    assert_eq!(f(&c, 0), f32::INFINITY);
}

#[test]
fn multiply_accumulate_family() {
    // s0 = 1, s1 = 2, s2 = 3: the product is 6.
    let prepare = |c: &mut Cpu| {
        c.s[0] = 1f32.to_bits();
        c.s[1] = 2f32.to_bits();
        c.s[2] = 3f32.to_bits();
    };
    assert_eq!(f(&run(dp(MLA, 0, false, 0, 1, 2), prepare), 0), 7.0); // vmla
    assert_eq!(f(&run(dp(MLA, 1, false, 0, 1, 2), prepare), 0), -5.0); // vmls
    assert_eq!(f(&run(dp(NML, 1, false, 0, 1, 2), prepare), 0), -7.0); // vnmla
    assert_eq!(f(&run(dp(NML, 0, false, 0, 1, 2), prepare), 0), 5.0); // vnmls
}

#[test]
fn double_arithmetic_uses_register_pairs() {
    let c = run(dp(ADD, 0, true, 17, 1, 2), |c| {
        set_d(c, 1, 1.25);
        set_d(c, 2, 2.5);
    });
    assert_eq!(d(&c, 17), 3.75);
    let c = run(dp(MUL, 0, true, 0, 3, 4), |c| {
        set_d(c, 3, 1.5);
        set_d(c, 4, -4.0);
    });
    assert_eq!(d(&c, 0), -6.0);
}

#[test]
fn vmov_immediate_expands_the_eight_bit_float() {
    // [h, l] = vmov.f32 s0, #imm8: imm4H in h, imm4L in l.
    let imm = |imm8: u16, double: bool| {
        [
            0xeeb0 | imm8 >> 4,
            0x0a00 | u16::from(double) << 8 | (imm8 & 0xf),
        ]
    };
    assert_eq!(run(imm(0x70, false), |_| {}).s[0], 0x3f80_0000); // 1.0
    assert_eq!(run(imm(0x00, false), |_| {}).s[0], 0x4000_0000); // 2.0
    assert_eq!(run(imm(0xf0, false), |_| {}).s[0], 0xbf80_0000); // -1.0
    let c = run(imm(0x70, true), |_| {});
    assert_eq!((c.s[0], c.s[1]), (0, 0x3ff0_0000)); // 1.0 as a double
}

#[test]
fn vmov_vabs_vneg_vsqrt() {
    let prepare = |c: &mut Cpu| c.s[1] = (-9.0f32).to_bits();
    assert_eq!(f(&run(ext(0, 0, false, 0, 1, false), prepare), 0), -9.0);
    assert_eq!(f(&run(ext(0, 1, false, 0, 1, false), prepare), 0), 9.0);
    assert_eq!(f(&run(ext(1, 0, false, 0, 1, false), prepare), 0), 9.0);
    let c = run(ext(1, 1, false, 0, 1, false), |c| c.s[1] = 9.0f32.to_bits());
    assert_eq!(f(&c, 0), 3.0);
}

#[test]
fn vcmp_sets_the_fpscr_flags() {
    let flags = |a: f32, b: f32| {
        let c = run(ext(4, 0, false, 0, 1, false), |c| {
            c.s[0] = a.to_bits();
            c.s[1] = b.to_bits();
            c.fpscr = 0x0000_00ff;
        });
        assert_eq!(c.fpscr & 0x0fff_ffff, 0xff, "only the flag bits change");
        c.fpscr >> 28
    };
    assert_eq!(flags(1.0, 2.0), 0b1000); // less
    assert_eq!(flags(2.0, 2.0), 0b0110); // equal
    assert_eq!(flags(3.0, 2.0), 0b0010); // greater
    assert_eq!(flags(f32::NAN, 2.0), 0b0011); // unordered
                                              // vcmp s0, #0.0
    let c = run(ext(5, 0, false, 0, 0, false), |c| {
        c.s[0] = (-1f32).to_bits()
    });
    assert_eq!(c.fpscr >> 28, 0b1000);
}

#[test]
fn float_to_integer_truncates_and_saturates() {
    let to_int = |signed: bool, v: f32| {
        run(
            ext(if signed { 13 } else { 12 }, 1, false, 0, 1, false),
            |c| c.s[1] = v.to_bits(),
        )
        .s[0]
    };
    assert_eq!(to_int(true, 2.9), 2);
    assert_eq!(to_int(true, -2.9), -2i32 as u32);
    assert_eq!(to_int(false, -2.9), 0);
    assert_eq!(to_int(true, f32::NAN), 0);
    assert_eq!(to_int(true, 3e10), i32::MAX as u32);
    assert_eq!(to_int(false, 3e10), u32::MAX);
}

#[test]
fn integer_to_float_and_between_precisions() {
    let c = run(ext(8, 1, false, 0, 1, false), |c| c.s[1] = -3i32 as u32);
    assert_eq!(f(&c, 0), -3.0);
    // unsigned 0xffffffff rounds to 2^32 (0x4f800000)
    let c = run(ext(8, 0, false, 0, 1, false), |c| c.s[1] = u32::MAX);
    assert_eq!(c.s[0], 0x4f80_0000);
    // vcvt.f64.s32 d1, s2
    let c = run(ext(8, 1, true, 1, 2, false), |c| c.s[2] = -7i32 as u32);
    assert_eq!(d(&c, 1), -7.0);
    // vcvt.f32.f64 s0, d1 and vcvt.f64.f32 d2, s0
    let c = run(ext(7, 1, false, 0, 1, true), |c| set_d(c, 1, 0.5));
    assert_eq!(f(&c, 0), 0.5);
    let c = run(ext(7, 1, true, 2, 0, false), |c| c.s[0] = 0.25f32.to_bits());
    assert_eq!(d(&c, 2), 0.25);
}

#[test]
fn modes_and_forms_that_are_not_modelled_are_refused_without_effect() {
    // A non-default rounding mode, flush-to-zero, default-NaN mode, and the fused multiply-add (p q r = 1 1 0).
    for (code, fpscr) in [
        (dp(ADD, 0, false, 0, 1, 2), 1 << 22),
        (dp(ADD, 0, false, 0, 1, 2), 1 << 24),
        (dp(ADD, 0, false, 0, 1, 2), 1 << 25),
        (dp((1, 1, 0), 0, false, 0, 1, 2), 0),
    ] {
        let (c, r) = try_run(code, |c| {
            c.fpscr = fpscr;
            c.s[0] = 0x1234;
        });
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
        assert_eq!((c.s[0], c.r[15]), (0x1234, BASE));
    }
}

#[test]
fn a_nan_operand_comes_out_as_the_console_picks_it() {
    // The manual's FPProcessNaNs: the first signaling NaN (made quiet), else the first quiet NaN; the order is that
    // of the operands, not the one the host compiler chose for a commutative operation.
    let (quiet_a, quiet_b) = (0x7fc0_0001u32, 0xffc0_0002u32);
    let (signaling_b, nan) = (0x7f80_0003u32, |s: &[u32; 64], i: usize| s[i]);
    // vadd.f32 s0, s1, s2 with two quiet NaNs: the first.
    let c = run(dp(ADD, 0, false, 0, 1, 2), |c| {
        (c.s[1], c.s[2]) = (quiet_a, quiet_b)
    });
    assert_eq!(nan(&c.s, 0), quiet_a);
    // A quiet first and a signaling second: the signaling one, made quiet.
    let c = run(dp(MUL, 0, false, 0, 1, 2), |c| {
        (c.s[1], c.s[2]) = (quiet_a, signaling_b)
    });
    assert_eq!(nan(&c.s, 0), signaling_b | 0x0040_0000);
    // vmls.f32 s0, s1, s2: acc + -(x * y); the product's NaN is negated before the addition picks it.
    let c = run(dp(MLA, 1, false, 0, 1, 2), |c| {
        (c.s[0], c.s[1], c.s[2]) = (1.0f32.to_bits(), quiet_a, 2.0f32.to_bits())
    });
    assert_eq!(nan(&c.s, 0), quiet_a ^ 0x8000_0000);
    // vadd.f64 d0, d1, d2 with two quiet NaNs: the first, all 64 bits.
    let c = run(dp(ADD, 0, true, 0, 1, 2), |c| {
        (c.s[2], c.s[3], c.s[4], c.s[5]) = (5, 0x7ff8_0000, 6, 0xfff8_0000)
    });
    assert_eq!((c.s[0], c.s[1]), (5, 0x7ff8_0000));
}
