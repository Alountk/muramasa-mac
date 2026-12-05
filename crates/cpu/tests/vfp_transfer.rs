//! VFP register transfers: `vmov` with a core register, `vmrs`/`vmsr`, `vldr`/`vstr`, `vldm`/`vstm`, `vpush`/`vpop`.
//! Encoders follow the encoding diagrams; expected values are worked out by hand.
use cpu::{Cpu, Error};
use loader::Memory;

const BASE: u32 = 0x8100_0000;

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
    (c, m)
}

/// `vmov Sn, Rt` (`to_core` false) or `vmov Rt, Sn`.
fn vmov(to_core: bool, sn: u16, rt: u16) -> [u16; 2] {
    [
        0xee00 | u16::from(to_core) << 4 | sn >> 1,
        rt << 12 | 0x0a10 | (sn & 1) << 7,
    ]
}

/// The (Vd, D) fields for register number `n` of the given width.
fn vd(double: bool, n: u16) -> (u16, u16) {
    if double {
        (n & 0xf, n >> 4)
    } else {
        (n >> 1, n & 1)
    }
}

fn vldr(load: bool, double: bool, n: u16, rn: u16, up: bool, imm8: u16) -> [u16; 2] {
    let (v, d) = vd(double, n);
    [
        0xed00 | u16::from(up) << 7 | d << 6 | u16::from(load) << 4 | rn,
        v << 12 | 0x0a00 | u16::from(double) << 8 | imm8,
    ]
}

/// `vldm`/`vstm` with P, U, W as given.
fn vldm(puw: (bool, bool, bool), load: bool, double: bool, n: u16, rn: u16, imm8: u16) -> [u16; 2] {
    let (v, d) = vd(double, n);
    let (p, u, w) = puw;
    [
        0xec00
            | u16::from(p) << 8
            | u16::from(u) << 7
            | d << 6
            | u16::from(w) << 5
            | u16::from(load) << 4
            | rn,
        v << 12 | 0x0a00 | u16::from(double) << 8 | imm8,
    ]
}

#[test]
fn vmov_moves_a_word_between_a_core_register_and_a_single() {
    let (c, _) = run(vmov(false, 3, 1), |_, c| c.r[1] = 0x3f80_0000);
    assert_eq!(c.s[3], 0x3f80_0000);
    let (c, _) = run(vmov(true, 7, 2), |_, c| c.s[7] = 0x1234);
    assert_eq!(c.r[2], 0x1234);
    assert_eq!(c.r[15], BASE + 4);
}

#[test]
fn vmsr_and_vmrs_move_fpscr_and_vmrs_pc_sets_the_flags() {
    let (c, _) = run([0xeee1, 0x0a10], |_, c| c.r[0] = 0x0300_0000);
    assert_eq!(c.fpscr, 0x0300_0000);
    let (c, _) = run([0xeef1, 0x1a10], |_, c| c.fpscr = 0x0300_0000);
    assert_eq!(c.r[1], 0x0300_0000);
    let (c, _) = run([0xeef1, 0xfa10], |_, c| c.fpscr = 0xa000_0000);
    assert_eq!((c.n, c.z, c.c, c.v), (true, false, true, false));
}

#[test]
fn vldr_and_vstr_move_singles_and_doubles() {
    // vldr s1, [r0, #8]
    let (c, _) = run(vldr(true, false, 1, 0, true, 2), |m, c| {
        c.r[0] = BASE + 0x100;
        m.write_u32(BASE + 0x108, 0xdead_beef).unwrap();
    });
    assert_eq!(c.s[1], 0xdead_beef);
    // vldr d17, [r0, #4]: low word first, into s34 and s35
    let (c, _) = run(vldr(true, true, 17, 0, true, 1), |m, c| {
        c.r[0] = BASE + 0x100;
        m.write_u32(BASE + 0x104, 1).unwrap();
        m.write_u32(BASE + 0x108, 2).unwrap();
    });
    assert_eq!((c.s[34], c.s[35]), (1, 2));
    // vstr s5, [r0, #-4]
    let (_, m) = run(vldr(false, false, 5, 0, false, 1), |_, c| {
        c.r[0] = BASE + 0x100;
        c.s[5] = 9;
    });
    assert_eq!(m.read_u32(BASE + 0xfc).unwrap(), 9);
}

#[test]
fn vldr_literal_uses_the_aligned_pc() {
    // vldr s0, [pc, #8]: pc reads BASE + 4.
    let (c, _) = run(vldr(true, false, 0, 15, true, 2), |m, _| {
        m.write_u32(BASE + 12, 77).unwrap();
    });
    assert_eq!(c.s[0], 77);
}

#[test]
fn vldm_and_vpush_move_blocks_and_write_back() {
    // vldmia r0!, {s2-s4}
    let (c, _) = run(vldm((false, true, true), true, false, 2, 0, 3), |m, c| {
        c.r[0] = BASE + 0x100;
        for k in 0..3 {
            m.write_u32(BASE + 0x100 + 4 * k, 10 + k).unwrap();
        }
    });
    assert_eq!(&c.s[2..5], &[10, 11, 12]);
    assert_eq!(c.r[0], BASE + 0x10c);
    // vpush {d8, d9} = vstmdb sp!, {d8-d9}: four words below sp.
    let (c, m) = run(vldm((true, false, true), false, true, 8, 13, 4), |_, c| {
        c.r[13] = BASE + 0x100;
        c.s[16..20].copy_from_slice(&[1, 2, 3, 4]);
    });
    assert_eq!(c.r[13], BASE + 0xf0);
    assert_eq!(
        [0, 4, 8, 12].map(|o| m.read_u32(BASE + 0xf0 + o).unwrap()),
        [1, 2, 3, 4]
    );
    // vpop {d8, d9} = vldmia sp!, {d8-d9}
    let (c, _) = run(vldm((false, true, true), true, true, 8, 13, 4), |m, c| {
        c.r[13] = BASE + 0xf0;
        for k in 0..4 {
            m.write_u32(BASE + 0xf0 + 4 * k, 5 + k).unwrap();
        }
    });
    assert_eq!((&c.s[16..20], c.r[13]), (&[5, 6, 7, 8][..], BASE + 0x100));
}

#[test]
fn a_faulting_vector_load_leaves_the_registers_alone() {
    // vldr d0, [r0] with the second word past the region.
    let (c, _, r) = try_run(vldr(true, true, 0, 0, true, 0), |_, c| {
        c.r[0] = BASE + 0xffc;
        c.s[0] = 0x55;
    });
    assert!(matches!(r, Err(Error::Access { address, .. }) if address == BASE + 0x1000));
    assert_eq!((c.s[0], c.r[15]), (0x55, BASE));
}

#[test]
fn unsupported_forms_are_refused_without_effect() {
    for code in [
        vldr(false, false, 0, 15, true, 0),                // vstr literal
        vldm((false, true, false), true, false, 0, 0, 0),  // no registers
        vldm((false, true, false), true, true, 0, 0, 3),   // odd count of words for doubles
        vldm((false, true, false), true, true, 0, 0, 34),  // more than 16 doubles
        vldm((false, true, false), true, false, 30, 0, 4), // runs past s31
        vldm((false, false, true), true, false, 0, 0, 2),  // not a defined mode
        vmov(true, 1, 15),                                 // vmov pc, s1
    ] {
        let (c, _, r) = try_run(code, |_, c| c.r[0] = BASE + 0x100);
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
        assert_eq!((c.r[0], c.r[15]), (BASE + 0x100, BASE));
    }
}
