//! NEON data processing and single-element `vld1`/`vst1`. Encoders follow the ARMv7-A encoding diagrams; expected
//! values are worked out by hand from the instruction descriptions.
use cpu::{Cpu, Error};
use loader::Memory;

const BASE: u32 = 0x8100_0000;
const DATA: u32 = BASE + 0x800;

fn try_run(
    code: [u16; 2],
    prepare: impl Fn(&mut Memory, &mut Cpu),
) -> (Cpu, Memory, Result<(), Error>) {
    let mut m = Memory::new();
    m.map(BASE, 0x1000).unwrap();
    m.write_u16(BASE, code[0]).unwrap();
    m.write_u16(BASE + 2, code[1]).unwrap();
    let mut c = Cpu::new(BASE);
    prepare(&mut m, &mut c);
    let r = c.step(&mut m);
    (c, m, r)
}

fn run(code: [u16; 2], prepare: impl Fn(&mut Memory, &mut Cpu)) -> (Cpu, Memory) {
    let (c, m, r) = try_run(code, prepare);
    r.unwrap();
    assert_eq!(c.r[15], BASE + 4);
    (c, m)
}

fn d(c: &Cpu, n: usize) -> u64 {
    u64::from(c.s[2 * n]) | u64::from(c.s[2 * n + 1]) << 32
}
fn set(c: &mut Cpu, n: usize, v: u64) {
    c.s[2 * n] = v as u32;
    c.s[2 * n + 1] = (v >> 32) as u32;
}
fn setf(c: &mut Cpu, n: usize, v: [f32; 2]) {
    c.s[2 * n] = v[0].to_bits();
    c.s[2 * n + 1] = v[1].to_bits();
}
fn getf(c: &Cpu, n: usize) -> [f32; 2] {
    [f32::from_bits(c.s[2 * n]), f32::from_bits(c.s[2 * n + 1])]
}

/// Three registers of the same length: `1111 001 U 0 D size Vn | Vd op N Q M b4 Vm`.
fn three(u: u16, size: u16, op: u16, b4: u16, q: u16, (vd, vn, vm): (u16, u16, u16)) -> [u16; 2] {
    [
        0xef00 | u << 12 | (vd >> 4) << 6 | size << 4 | (vn & 0xf),
        (vd & 0xf) << 12
            | op << 8
            | (vn >> 4) << 7
            | q << 6
            | (vm >> 4) << 5
            | b4 << 4
            | (vm & 0xf),
    ]
}

/// Runs a three-register instruction on d1 = `n`, d2 = `m`, d0 = `acc` and returns d0.
fn on_d(code: [u16; 2], acc: u64, n: u64, m: u64) -> u64 {
    let (c, _) = run(code, |_, c| {
        set(c, 0, acc);
        set(c, 1, n);
        set(c, 2, m);
    });
    d(&c, 0)
}

const REGS: (u16, u16, u16) = (0, 1, 2);

#[test]
fn vext_takes_bytes_from_the_pair() {
    // vext.8 d0, d1, d2, #3
    let code = [0xefb1, 3 << 8 | 2];
    assert_eq!(
        on_d(code, 0, 0x0807_0605_0403_0201, 0x1817_1615_1413_1211),
        0x1312_1108_0706_0504
    );
    // vext.8 q0, q1, q2, #3
    let (c, _) = run([0xefb2, 0x0344], |_, c| {
        set(c, 2, 0x0807_0605_0403_0201);
        set(c, 3, 0x100f_0e0d_0c0b_0a09);
        set(c, 4, 0x1817_1615_1413_1211);
        set(c, 5, 0x201f_1e1d_1c1b_1a19);
    });
    assert_eq!(
        (d(&c, 0), d(&c, 1)),
        (0x0b0a_0908_0706_0504, 0x1312_1110_0f0e_0d0c)
    );
    // #8 on a doubleword is unpredictable.
    let (c, _, r) = try_run([0xefb1, 8 << 8 | 2], |_, c| set(c, 0, 7));
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    assert_eq!((d(&c, 0), c.r[15]), (7, BASE));
}

#[test]
fn bitwise_operations() {
    let (n, m, acc) = (
        0xff00_ff00_ff00_ff00,
        0x0ff0_0ff0_0ff0_0ff0,
        0xaaaa_aaaa_aaaa_aaaa,
    );
    // (u, size, expected)
    for (u, size, expected) in [
        (0, 0, 0x0f00_0f00_0f00_0f00), // vand
        (0, 1, 0xf000_f000_f000_f000), // vbic
        (0, 2, 0xfff0_fff0_fff0_fff0), // vorr
        (0, 3, 0xff0f_ff0f_ff0f_ff0f), // vorn
        (1, 0, 0xf0f0_f0f0_f0f0_f0f0), // veor
        (1, 1, 0xaf50_af50_af50_af50), // vbsl
        (1, 2, 0xaf0a_af0a_af0a_af0a), // vbit
        (1, 3, 0xfaa0_faa0_faa0_faa0), // vbif
    ] {
        assert_eq!(
            on_d(three(u, size, 1, 1, 0, REGS), acc, n, m),
            expected,
            "u={u} size={size}"
        );
    }
}

#[test]
fn integer_arithmetic() {
    let (n, m) = (0x7f80_ff01_0203_0405, 0x0101_0101_0101_0101);
    // vadd.i8 / vsub.i8
    assert_eq!(
        on_d(three(0, 0, 8, 0, 0, REGS), 0, n, m),
        0x8081_0002_0304_0506
    );
    assert_eq!(
        on_d(three(1, 0, 8, 0, 0, REGS), 0, n, m),
        0x7e7f_fe00_0102_0304
    );
    // vadd.i32 wraps per lane
    assert_eq!(
        on_d(
            three(0, 2, 8, 0, 0, REGS),
            0,
            0xffff_ffff_0000_0001,
            0x0000_0002_ffff_ffff
        ),
        0x0000_0001_0000_0000
    );
    // vmul.i16
    assert_eq!(
        on_d(
            three(0, 1, 9, 1, 0, REGS),
            0,
            0x0003_ffff_0100_0002,
            0x0004_0002_0100_8000
        ),
        0x000c_fffe_0000_0000
    );
    // vmla.i32 / vmls.i32 on d0 = [10, 20], n = [3, 5], m = [4, 6]
    let (acc, n, m) = (20 << 32 | 10, 5 << 32 | 3, 6 << 32 | 4);
    assert_eq!(on_d(three(0, 2, 9, 0, 0, REGS), acc, n, m), 50 << 32 | 22);
    assert_eq!(
        on_d(three(1, 2, 9, 0, 0, REGS), acc, n, m),
        0xffff_fff6_ffff_fffe
    );
}

#[test]
fn quad_registers_work_on_both_halves_and_odd_numbers_are_refused() {
    // vadd.i32 q0, q1, q2
    let (c, _) = run(three(0, 2, 8, 0, 1, (0, 2, 4)), |_, c| {
        set(c, 2, 1);
        set(c, 3, 2);
        set(c, 4, 10);
        set(c, 5, 20);
    });
    assert_eq!((d(&c, 0), d(&c, 1)), (11, 22));
    let (c, _, r) = try_run(three(0, 2, 8, 0, 1, (1, 2, 4)), |_, c| set(c, 1, 5));
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    assert_eq!((d(&c, 1), c.r[15]), (5, BASE));
}

#[test]
fn comparisons_and_extrema() {
    // vceq.i8 and vtst.i8
    assert_eq!(
        on_d(
            three(1, 0, 8, 1, 0, REGS),
            0,
            0x0102_0304_0506_0708,
            0x0100_0304_0000_0708
        ),
        0xff00_ffff_0000_ffff
    );
    assert_eq!(
        on_d(
            three(0, 0, 8, 1, 0, REGS),
            0,
            0x0ff0_0ff0_0ff0_0ff0,
            0xf0f0_0f0f_00ff_1101
        ),
        0x00ff_ff00_00ff_ff00
    );
    // vcgt / vcge, signed and unsigned
    let (n, m) = (0x0180_0000_0000_0000, 0x8001_0000_0000_0000);
    assert_eq!(
        on_d(three(0, 0, 3, 0, 0, REGS), 0, n, m),
        0xff00_0000_0000_0000
    );
    assert_eq!(
        on_d(three(1, 0, 3, 0, 0, REGS), 0, n, m),
        0x00ff_0000_0000_0000
    );
    assert_eq!(
        on_d(three(0, 0, 3, 1, 0, REGS), 0, n, m),
        0xff00_ffff_ffff_ffff
    );
    // vmax / vmin on s16 lanes, and vmax.u16
    let (n, m) = (0x8000_0001_ffff_0005, 0x7fff_0000_0001_0005);
    assert_eq!(
        on_d(three(0, 1, 6, 0, 0, REGS), 0, n, m),
        0x7fff_0001_0001_0005
    );
    assert_eq!(
        on_d(three(0, 1, 6, 1, 0, REGS), 0, n, m),
        0x8000_0000_ffff_0005
    );
    assert_eq!(
        on_d(three(1, 1, 6, 0, 0, REGS), 0, n, m),
        0x8000_0001_ffff_0005
    );
}

fn float_op(
    u: u16,
    size: u16,
    op: u16,
    b4: u16,
    acc: [f32; 2],
    n: [f32; 2],
    m: [f32; 2],
) -> [f32; 2] {
    let (c, _) = run(three(u, size, op, b4, 0, REGS), |_, c| {
        setf(c, 0, acc);
        setf(c, 1, n);
        setf(c, 2, m);
    });
    getf(&c, 0)
}

#[test]
fn single_precision_arithmetic() {
    let (n, m, acc) = ([1.5, -2.0], [0.5, 3.0], [10.0, 10.0]);
    assert_eq!(float_op(0, 0, 13, 0, acc, n, m), [2.0, 1.0]); // vadd
    assert_eq!(float_op(0, 2, 13, 0, acc, n, m), [1.0, -5.0]); // vsub
    assert_eq!(float_op(1, 0, 13, 1, acc, n, m), [0.75, -6.0]); // vmul
    assert_eq!(float_op(1, 2, 13, 0, acc, n, m), [1.0, 5.0]); // vabd
    assert_eq!(float_op(0, 0, 13, 1, acc, n, m), [10.75, 4.0]); // vmla
    assert_eq!(float_op(0, 2, 13, 1, acc, n, m), [9.25, 16.0]); // vmls
    assert_eq!(float_op(0, 0, 15, 0, acc, n, m), [1.5, 3.0]); // vmax
    assert_eq!(float_op(0, 2, 15, 0, acc, n, m), [0.5, -2.0]); // vmin
    assert_eq!(float_op(1, 0, 13, 0, acc, n, m), [-0.5, 3.5]); // vpadd
    assert_eq!(float_op(1, 0, 15, 0, acc, n, m), [1.5, 3.0]); // vpmax: [max(n0, n1), max(m0, m1)]
    assert_eq!(float_op(0, 0, 15, 1, acc, [2.0; 2], [3.0; 2]), [-4.0; 2]); // vrecps: 2 - n * m
    assert_eq!(float_op(0, 2, 15, 1, acc, [2.0; 2], [3.0; 2]), [-1.5; 2]); // vrsqrts: (3 - n * m) / 2
                                                                           // Comparisons give all-ones or zero.
    let bits = |v: [f32; 2]| v.map(f32::to_bits);
    assert_eq!(
        bits(float_op(0, 0, 14, 0, acc, [1.0, 2.0], [1.0, 3.0])),
        [u32::MAX, 0]
    ); // vceq
    assert_eq!(bits(float_op(1, 0, 14, 0, acc, n, m)), [u32::MAX, 0]); // vcge
    assert_eq!(
        bits(float_op(1, 2, 14, 0, acc, [1.0, 2.0], [1.0, 1.0])),
        [0, u32::MAX]
    ); // vcgt
       // vmax of a NaN is the default NaN.
    assert_eq!(
        float_op(0, 0, 15, 0, acc, [f32::NAN, 1.0], [1.0, 1.0])[0].to_bits(),
        0x7fc0_0000
    );
    // Double-precision size bits and the polynomial multiply are not part of this group.
    let (_, _, r) = try_run(three(0, 1, 13, 0, 0, REGS), |_, _| {});
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    let (_, _, r) = try_run(three(1, 0, 9, 1, 0, REGS), |_, _| {});
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
}

/// Two registers, miscellaneous: `1111 0011 1 D 11 size A | Vd 0 B Q M 0 Vm` (`B` is bits 10:7).
fn misc(size: u16, a: u16, b: u16, q: u16, (vd, vm): (u16, u16)) -> [u16; 2] {
    [
        0xffb0 | (vd >> 4) << 6 | size << 2 | a,
        (vd & 0xf) << 12 | b << 7 | q << 6 | (vm >> 4) << 5 | (vm & 0xf),
    ]
}

#[test]
fn estimates_follow_the_manual_for_one() {
    let go = |b, x: f32| {
        let (c, _) = run(misc(2, 3, b, 0, (0, 1)), |_, c| setf(c, 1, [x, x]));
        c.s[0]
    };
    assert_eq!(go(0b1010, 1.0), 0x3f7f_8000); // vrecpe
    assert_eq!(go(0b1010, 2.0), 0x3eff_8000);
    assert_eq!(go(0b1010, f32::INFINITY), 0);
    assert_eq!(go(0b1010, 0.0), 0x7f80_0000);
    assert_eq!(go(0b1011, 1.0), 0x3f7f_8000); // vrsqrte
    assert_eq!(go(0b1011, -1.0), 0x7fc0_0000);
    assert_eq!(go(0b1011, 0.0), 0x7f80_0000);
}

#[test]
fn compare_with_zero_abs_and_neg() {
    let on = |size, b, v: u64| {
        let (c, _) = run(misc(size, 1, b, 0, (0, 1)), |_, c| set(c, 1, v));
        d(&c, 0)
    };
    let v = 0xffff_ffff_0000_0000; // s32 lanes [0, -1]
    assert_eq!(on(2, 0b0000, v), 0); // vcgt #0
    assert_eq!(on(2, 0b0001, v), 0x0000_0000_ffff_ffff); // vcge #0
    assert_eq!(on(2, 0b0010, v), 0x0000_0000_ffff_ffff); // vceq #0
    assert_eq!(on(2, 0b0011, v), u64::MAX); // vcle #0
    assert_eq!(on(2, 0b0100, v), 0xffff_ffff_0000_0000); // vclt #0
    assert_eq!(on(1, 0b0110, 0xffff_8000_0001_fffe), 0x0001_8000_0001_0002); // vabs.s16
    assert_eq!(on(1, 0b0111, 0xffff_8000_0001_fffe), 0x0001_8000_ffff_0002); // vneg.s16
    let f = |b, x: [f32; 2]| {
        let (c, _) = run(misc(2, 1, b, 0, (0, 1)), |_, c| setf(c, 1, x));
        getf(&c, 0)
    };
    assert_eq!(f(0b1110, [-1.5, 2.0]), [1.5, 2.0]); // vabs.f32
    assert_eq!(f(0b1111, [1.0, -2.0]), [-1.0, 2.0]); // vneg.f32
}

#[test]
fn swaps_and_permutations() {
    let (a, b) = (0x0706_0504_0302_0100, 0x1716_1514_1312_1110);
    let both = |opc: u16| {
        let (c, _) = run(misc(0, 2, opc, 0, (0, 1)), |_, c| {
            set(c, 0, a);
            set(c, 1, b);
        });
        (d(&c, 0), d(&c, 1))
    };
    assert_eq!(both(0), (b, a)); // vswp
    assert_eq!(both(1), (0x1606_1404_1202_1000, 0x1707_1505_1303_1101)); // vtrn.8
    assert_eq!(both(2), (0x1614_1210_0604_0200, 0x1715_1311_0705_0301)); // vuzp.8
    assert_eq!(both(3), (0x1303_1202_1101_1000, 0x1707_1606_1505_1404)); // vzip.8
                                                                         // The same register twice is unpredictable.
    let (_, _, r) = try_run(misc(0, 2, 1, 0, (1, 1)), |_, _| {});
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
}

/// `vdup.<imm4> Vd, Dm[x]`: `1111 0011 1 D 11 imm4 | Vd 11000 Q M 0 Vm`.
fn vdup_scalar(imm4: u16, q: u16, (vd, vm): (u16, u16)) -> [u16; 2] {
    [
        0xffb0 | (vd >> 4) << 6 | imm4,
        (vd & 0xf) << 12 | 0x0c00 | q << 6 | (vm >> 4) << 5 | (vm & 0xf),
    ]
}

#[test]
fn vdup_from_a_scalar() {
    let (c, _) = run(vdup_scalar(7, 0, (0, 1)), |_, c| {
        set(c, 1, 0x0807_0605_0403_0201)
    });
    assert_eq!(d(&c, 0), 0x0404_0404_0404_0404);
    let (c, _) = run(vdup_scalar(0xc, 1, (0, 2)), |_, c| {
        set(c, 2, 0x1111_1111_2222_2222)
    });
    assert_eq!(
        (d(&c, 0), d(&c, 1)),
        (0x1111_1111_1111_1111, 0x1111_1111_1111_1111)
    );
    let (c, _) = run(vdup_scalar(0x6, 0, (0, 1)), |_, c| {
        set(c, 1, 0xaaaa_bbbb_cccc_dddd)
    });
    assert_eq!(d(&c, 0), 0xcccc_cccc_cccc_cccc); // 16-bit lane 1
    let (_, _, r) = try_run(vdup_scalar(0, 0, (0, 1)), |_, _| {});
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
}

/// One register and a modified immediate: `1111 001 i 1 D 000 imm3 | Vd cmode 0 Q op 1 imm4`.
fn immediate(cmode: u16, op: u16, q: u16, imm8: u16, vd: u16) -> [u16; 2] {
    [
        0xef80 | (imm8 >> 7) << 12 | (vd >> 4) << 6 | (imm8 >> 4 & 7),
        (vd & 0xf) << 12 | cmode << 8 | q << 6 | op << 5 | 0x10 | (imm8 & 0xf),
    ]
}

#[test]
fn modified_immediates() {
    let on = |code: [u16; 2], old: u64| {
        let (c, _) = run(code, |_, c| set(c, 0, old));
        d(&c, 0)
    };
    assert_eq!(on(immediate(0, 0, 0, 0xab, 0), 5), 0x0000_00ab_0000_00ab); // vmov.i32
    assert_eq!(on(immediate(2, 0, 0, 0xab, 0), 5), 0x0000_ab00_0000_ab00);
    assert_eq!(on(immediate(4, 0, 0, 0xab, 0), 5), 0x00ab_0000_00ab_0000);
    assert_eq!(on(immediate(6, 0, 0, 0xab, 0), 5), 0xab00_0000_ab00_0000);
    assert_eq!(on(immediate(8, 0, 0, 0xab, 0), 5), 0x00ab_00ab_00ab_00ab); // vmov.i16
    assert_eq!(on(immediate(10, 0, 0, 0xab, 0), 5), 0xab00_ab00_ab00_ab00);
    assert_eq!(on(immediate(12, 0, 0, 0xab, 0), 5), 0x0000_abff_0000_abff);
    assert_eq!(on(immediate(13, 0, 0, 0xab, 0), 5), 0x00ab_ffff_00ab_ffff);
    assert_eq!(on(immediate(14, 0, 0, 0xab, 0), 5), 0xabab_abab_abab_abab); // vmov.i8
    assert_eq!(on(immediate(14, 1, 0, 0xa5, 0), 5), 0xff00_ff00_00ff_00ff); // vmov.i64
    assert_eq!(on(immediate(0, 1, 0, 0xab, 0), 5), 0xffff_ff54_ffff_ff54); // vmvn.i32
    assert_eq!(
        on(immediate(1, 0, 0, 0x0f, 0), 0x1000_0000_2000_0000),
        0x1000_000f_2000_000f
    ); // vorr.i32
    assert_eq!(
        on(immediate(1, 1, 0, 0x0f, 0), 0x1000_00ff_2000_00ff),
        0x1000_00f0_2000_00f0
    ); // vbic.i32
    assert_eq!(on(immediate(15, 0, 0, 0x70, 0), 5), 0x3f80_0000_3f80_0000); // vmov.f32 #1.0
    assert_eq!(on(immediate(15, 0, 0, 0xf0, 0), 5), 0xbf80_0000_bf80_0000); // #-1.0
    let (c, _) = run(immediate(0, 0, 1, 0x7, 2), |_, _| {});
    assert_eq!(
        (d(&c, 2), d(&c, 3)),
        (0x0000_0007_0000_0007, 0x0000_0007_0000_0007)
    );
}

/// Two registers and a shift amount: `1111 001 U 1 D imm6 | Vd opcode L Q M 1 Vm`.
fn shift(u: u16, imm6: u16, opcode: u16, q: u16, (vd, vm): (u16, u16)) -> [u16; 2] {
    [
        0xef80 | u << 12 | (vd >> 4) << 6 | imm6,
        (vd & 0xf) << 12 | opcode << 8 | q << 6 | (vm >> 4) << 5 | 0x10 | (vm & 0xf),
    ]
}

#[test]
fn shifts_by_immediate() {
    let on = |code: [u16; 2], acc: u64, v: u64| {
        let (c, _) = run(code, |_, c| {
            set(c, 0, acc);
            set(c, 1, v);
        });
        d(&c, 0)
    };
    let v = 0x0000_0000_0000_80f8;
    assert_eq!(on(shift(1, 13, 0, 0, (0, 1)), 0, v), 0x0000_0000_0000_101f); // vshr.u8 #3
    assert_eq!(on(shift(0, 13, 0, 0, (0, 1)), 0, v), 0x0000_0000_0000_f0ff); // vshr.s8 #3
    assert_eq!(on(shift(1, 13, 1, 0, (0, 1)), 1, v), 0x0000_0000_0000_1020); // vsra.u8 #3
    assert_eq!(
        on(shift(0, 37, 5, 0, (0, 1)), 0, 0x8000_0000_0000_0001),
        0x0000_0000_0000_0020
    ); // vshl.i32 #5
    assert_eq!(
        on(shift(1, 36, 5, 0, (0, 1)), 0xffff_ffff_ffff_ffff, 1),
        0x0000_000f_0000_001f
    ); // vsli.32 #4
    assert_eq!(
        on(shift(1, 60, 4, 0, (0, 1)), 0xffff_ffff_ffff_ffff, 0x100),
        0xf000_0000_f000_0010
    ); // vsri.32 #4
}

#[test]
fn narrowing_and_widening_shifts() {
    // vshrn.i16 d0, q1, #4
    let (c, _) = run(shift(0, 12, 8, 0, (0, 2)), |_, c| {
        set(c, 2, 0x1234_5678_9abc_def0);
        set(c, 3, 0x0000_ffff_0010_0f0f);
    });
    assert_eq!(d(&c, 0), 0x00ff_01f0_2367_abef);
    // vmovl.u8 q0, d2 and vmovl.s8
    let (c, _) = run(shift(1, 8, 10, 0, (0, 2)), |_, c| {
        set(c, 2, 0x0807_0605_0403_0201)
    });
    assert_eq!(
        (d(&c, 0), d(&c, 1)),
        (0x0004_0003_0002_0001, 0x0008_0007_0006_0005)
    );
    let (c, _) = run(shift(0, 8, 10, 0, (0, 2)), |_, c| set(c, 2, 0x80));
    assert_eq!(d(&c, 0), 0xff80);
}

/// By scalar: `1111 001 Q 1 D size Vn | Vd 0 op 0 F N 1 M 0 Vm`.
fn by_scalar(
    q: u16,
    size: u16,
    op: u16,
    f: u16,
    (vd, vn, vm): (u16, u16, u16),
    m: u16,
) -> [u16; 2] {
    [
        0xef80 | q << 12 | (vd >> 4) << 6 | size << 4 | vn,
        (vd & 0xf) << 12 | op << 10 | f << 8 | 0x40 | m << 5 | vm,
    ]
}

#[test]
fn operations_by_a_scalar() {
    // vmul.i32 d0, d1, d2[1]
    let (c, _) = run(by_scalar(0, 2, 2, 0, (0, 1, 2), 1), |_, c| {
        set(c, 1, 6 << 32 | 5);
        set(c, 2, 4 << 32 | 3);
    });
    assert_eq!(d(&c, 0), 24 << 32 | 20);
    // vmla.f32 and vmls.f32 with the scalar 0.5
    for (op, expected) in [(0, [2.0, 2.5]), (1, [0.0, -0.5])] {
        let (c, _) = run(by_scalar(0, 2, op, 1, (0, 1, 2), 1), |_, c| {
            setf(c, 0, [1.0, 1.0]);
            setf(c, 1, [2.0, 3.0]);
            setf(c, 2, [9.0, 0.5]);
        });
        assert_eq!(getf(&c, 0), expected);
    }
}

#[test]
fn single_element_loads_and_stores() {
    // vld1.32 {d0[1]}, [r0]
    let (c, _) = run([0xf9a0, 0x0880 | 0xf], |m, c| {
        c.r[0] = DATA;
        m.write_u32(DATA, 0xcafe_f00d).unwrap();
        set(c, 0, 0x1111_1111_2222_2222);
    });
    assert_eq!(d(&c, 0), 0xcafe_f00d_2222_2222);
    // vld1.8 {d0[3]}, [r0]!
    let (c, _) = run([0xf9a0, 0x0060 | 0xd], |m, c| {
        c.r[0] = DATA;
        m.write_u8(DATA, 0xee).unwrap();
    });
    assert_eq!((d(&c, 0), c.r[0]), (0x0000_0000_ee00_0000, DATA + 1));
    // vst1.16 {d0[2]}, [r0], r1
    let (c, m) = run([0xf980, 0x0400 | 2 << 6 | 1], |_, c| {
        c.r[0] = DATA;
        c.r[1] = 8;
        set(c, 0, 0x0000_abcd_0000_0000);
    });
    assert_eq!((m.read_u16(DATA).unwrap(), c.r[0]), (0xabcd, DATA + 8));
    // Destination in the upper bank: d17.
    let (c, _) = run([0xf9e0, 0x0880 | 0x1000 | 0xf], |m, c| {
        c.r[0] = DATA;
        m.write_u32(DATA, 7).unwrap();
    });
    assert_eq!(d(&c, 17), 7 << 32);
}

#[test]
fn single_element_to_all_lanes() {
    // vld1.32 {d0}, [r0]; vld1.32 {d0, d1}, [r0]!; vld1.16 {d0}, [r0]
    let (c, _) = run([0xf9a0, 0x0c8f], |m, c| {
        c.r[0] = DATA;
        m.write_u32(DATA, 0x1234_5678).unwrap();
    });
    assert_eq!(d(&c, 0), 0x1234_5678_1234_5678);
    let (c, _) = run([0xf9a0, 0x0cad], |m, c| {
        c.r[0] = DATA;
        m.write_u32(DATA, 0x1234_5678).unwrap();
    });
    assert_eq!(
        (d(&c, 0), d(&c, 1), c.r[0]),
        (0x1234_5678_1234_5678, 0x1234_5678_1234_5678, DATA + 4)
    );
    let (c, _) = run([0xf9a0, 0x0c4f], |m, c| {
        c.r[0] = DATA;
        m.write_u16(DATA, 0xbeef).unwrap();
    });
    assert_eq!(d(&c, 0), 0xbeef_beef_beef_beef);
    // pc as the base, and the vld2 .. vld4 forms, stay unimplemented.
    for code in [[0xf9af, 0x0c8f], [0xf9a0, 0x0d8f]] {
        let (_, _, r) = try_run(code, |_, c| c.r[0] = DATA);
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
    }
}

#[test]
fn explicit_alignment_faults_on_a_misaligned_address() {
    // vld1.16 {d0[1]}, [r0:16] and vld1.32 {d0[]}, [r0:32] at odd and half-aligned addresses.
    for (code, address) in [
        ([0xf9a0, 0x0410 | 1 << 6 | 0xf], DATA + 1),
        ([0xf9a0, 0x0c9f], DATA + 2),
    ] {
        let (c, _, r) = try_run(code, |_, c| {
            c.r[0] = address;
            set(c, 0, 5);
        });
        assert!(
            matches!(r, Err(Error::Access { address: a, .. }) if a == address),
            "{code:x?}"
        );
        assert_eq!((d(&c, 0), c.r[0], c.r[15]), (5, address, BASE));
    }
    // The same encodings are fine when aligned.
    run([0xf9a0, 0x0410 | 1 << 6 | 0xf], |_, c| c.r[0] = DATA + 2);
}

#[test]
fn sixty_four_bit_shifts_with_a_small_immediate() {
    // vshr.u64 d0, d1, #64: L = 1, imm6 = 0, the result is zero.
    assert_eq!(
        on_d(shift_l(1, 0, 0, (0, 1)), 7, 0xffff_ffff_ffff_ffff, 0),
        0
    );
    // vshr.u64 #63 keeps the top bit.
    assert_eq!(on_d(shift_l(1, 1, 0, (0, 1)), 7, 1 << 63, 0), 1);
}

fn shift_l(u: u16, imm6: u16, opcode: u16, (vd, vm): (u16, u16)) -> [u16; 2] {
    let mut code = shift(u, imm6, opcode, 0, (vd, vm));
    code[1] |= 1 << 7;
    code
}

#[test]
fn integer_groups_that_are_undefined_for_64_bit_lanes_are_refused() {
    // vmla.i64 (size 3), vmul, vmax, vcgt and vceq with size 3.
    for code in [
        three(0, 3, 9, 0, 0, REGS),
        three(0, 3, 9, 1, 0, REGS),
        three(0, 3, 6, 0, 0, REGS),
        three(0, 3, 3, 0, 0, REGS),
        three(1, 3, 8, 1, 0, REGS),
    ] {
        let (c, _, r) = try_run(code, |_, c| set(c, 0, 9));
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
        assert_eq!((d(&c, 0), c.r[15]), (9, BASE));
    }
    // vadd.i64 is defined.
    assert_eq!(on_d(three(0, 3, 8, 0, 0, REGS), 0, 1, 2), 3);
}

#[test]
fn advanced_simd_flushes_denormals_and_uses_the_default_nan() {
    let tiny = f32::from_bits(1);
    // vadd.f32: a denormal input is flushed to zero.
    let (c, _) = run(three(0, 0, 13, 0, 0, REGS), |_, c| {
        setf(c, 1, [tiny, 1.0]);
        setf(c, 2, [0.0, 1.0]);
    });
    assert_eq!((c.s[0], c.s[1]), (0, 2.0f32.to_bits()));
    // vceq.f32 of a denormal against zero is true.
    let (c, _) = run(three(0, 0, 14, 0, 0, REGS), |_, c| {
        setf(c, 1, [tiny, 1.0]);
        setf(c, 2, [0.0, 1.0]);
    });
    assert_eq!((c.s[0], c.s[1]), (u32::MAX, u32::MAX));
    // A NaN operand gives the default NaN, whatever its payload.
    let (c, _) = run(three(0, 0, 13, 0, 0, REGS), |_, c| {
        c.s[2] = 0x7fc1_2345;
        c.s[3] = 0;
        setf(c, 2, [f32::from_bits(0x7fc1_2345), 0.0]);
        setf(c, 1, [1.0, 0.0]);
    });
    assert_eq!(c.s[0], 0x7fc0_0000);
    // vrecpe.f32 of a denormal flushes it, so the result is infinity.
    let (c, _) = run(misc(2, 3, 0b1010, 0, (0, 1)), |_, c| {
        setf(c, 1, [f32::from_bits(0x0040_0000); 2])
    });
    assert_eq!(c.s[0], 0x7f80_0000);
    // vabs.f32 is a bit operation and keeps a denormal's magnitude.
    let (c, _) = run(misc(2, 1, 0b1110, 0, (0, 1)), |_, c| {
        setf(c, 1, [f32::from_bits(0x8000_0001); 2])
    });
    assert_eq!(c.s[0], 1);
}

#[test]
fn zero_times_infinity_in_the_newton_steps() {
    let inf = f32::INFINITY;
    assert_eq!(
        float_op(0, 0, 15, 1, [0.0; 2], [0.0, inf], [inf, 0.0]),
        [2.0; 2]
    ); // vrecps
    assert_eq!(
        float_op(0, 2, 15, 1, [0.0; 2], [0.0, inf], [inf, 0.0]),
        [1.5; 2]
    ); // vrsqrts
}

#[test]
fn extrema_of_signed_zeros() {
    let (pz, nz) = (0.0f32, -0.0f32);
    assert_eq!(
        float_op(0, 0, 15, 0, [1.0; 2], [pz, nz], [nz, pz]).map(f32::to_bits),
        [0, 0]
    ); // vmax: +0
    assert_eq!(
        float_op(0, 2, 15, 0, [1.0; 2], [pz, nz], [nz, pz]).map(f32::to_bits),
        [0x8000_0000; 2]
    ); // vmin: -0
}

/// `vcvt.<dt>.<dt>` between f32 and 32-bit integers: `1111 1111 1 D 11 10 11 Vd | 0 11 op Q M 0 Vm`, `op` in 0..=3
/// for s32 to f32, u32 to f32, f32 to s32 and f32 to u32.
fn vcvt(op: u16, q: u16, vd: u16, vm: u16) -> [u16; 2] {
    [
        0xffbb | (vd >> 4) << 6,
        (vd & 0xf) << 12 | 0x600 | op << 7 | q << 6 | (vm >> 4) << 5 | (vm & 0xf),
    ]
}

#[test]
fn vcvt_float_to_integer_truncates_saturates_and_maps_nan_to_zero() {
    // The encoding the game uses: vcvt.s32.f32 d1, d1.
    assert_eq!(vcvt(2, 0, 1, 1), [0xffbb, 0x1701]);
    let (c, _) = run(vcvt(2, 0, 1, 1), |_, c| setf(c, 1, [1.9, -2.7]));
    assert_eq!(d(&c, 1), u64::from((-2i32) as u32) << 32 | 1);
    let (c, _) = run(vcvt(2, 0, 0, 1), |_, c| setf(c, 1, [f32::NAN, 3.0e9]));
    assert_eq!(
        d(&c, 0),
        u64::from(i32::MAX as u32) << 32,
        "NaN is 0, a large value saturates"
    );
    // Unsigned: a negative value saturates at 0 and a large one at the maximum.
    let (c, _) = run(vcvt(3, 0, 0, 1), |_, c| setf(c, 1, [-5.5, 5.0e9]));
    assert_eq!(d(&c, 0), u64::from(u32::MAX) << 32);
}

#[test]
fn vcvt_integer_to_float_rounds_to_nearest_and_works_on_four_lanes() {
    let (c, _) = run(vcvt(0, 0, 0, 1), |_, c| {
        set(c, 1, u64::from((-3i32) as u32) << 32 | 7)
    });
    assert_eq!(getf(&c, 0), [7.0, -3.0]);
    let (c, _) = run(vcvt(1, 0, 0, 1), |_, c| {
        set(c, 1, u64::from(u32::MAX) << 32 | 1)
    });
    assert_eq!(
        getf(&c, 0),
        [1.0, 4_294_967_296.0],
        "u32::MAX rounds to 2^32"
    );
    // q registers: vcvt.f32.s32 q0, q1 converts four lanes.
    let (c, _) = run(vcvt(0, 1, 0, 2), |_, c| {
        set(c, 2, 1 | 2 << 32);
        set(c, 3, 3 | 4 << 32);
    });
    assert_eq!(getf(&c, 0), [1.0, 2.0]);
    assert_eq!(getf(&c, 1), [3.0, 4.0]);
}

#[test]
fn a_product_just_under_the_smallest_normal_is_flushed_before_rounding() {
    // vmul.f32 d0, d1, d2: 0x00800000 * 0x3f7fffff is just under the smallest normal and would round up to it;
    // flush-to-zero looks at the exact product, so the lane is zero. Times one it stays the smallest normal.
    let code = three(1, 0, 13, 1, 0, REGS);
    let lanes = |hi: u32, lo: u32| u64::from(hi) << 32 | u64::from(lo);
    assert_eq!(
        on_d(
            code,
            0,
            lanes(0x0080_0000, 0x8080_0000),
            lanes(0x3f7f_ffff, 0x3f7f_ffff)
        ),
        lanes(0, 0x8000_0000)
    );
    assert_eq!(
        on_d(
            code,
            0,
            lanes(0x0080_0000, 0x8080_0000),
            lanes(0x3f80_0000, 0x3f80_0000)
        ),
        lanes(0x0080_0000, 0x8080_0000)
    );
}
