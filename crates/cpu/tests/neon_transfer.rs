//! NEON/VFP moves between core registers and vector registers (`vdup`, `vmov` to and from a lane, `vmov` of two
//! core registers) and `vld1`/`vst1` of whole registers. Encoders follow the encoding diagrams.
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
    assert_eq!(c.r[15], BASE + 4);
    (c, m)
}

/// `vdup.<size> Dd|Qd, Rt` with B, E as in the diagram (8: B=1,E=0; 16: B=0,E=1; 32: B=0,E=0).
fn vdup(b: u16, e: u16, q: u16, reg: u16, rt: u16) -> [u16; 2] {
    [
        0xee80 | b << 6 | q << 5 | (reg & 0xf),
        rt << 12 | 0x0b10 | (reg >> 4) << 7 | e << 5,
    ]
}

#[test]
fn vdup_fills_every_lane() {
    let (c, _) = run(vdup(1, 0, 0, 3, 1), |_, c| c.r[1] = 0x1234);
    assert_eq!(&c.s[6..8], &[0x3434_3434; 2]);
    let (c, _) = run(vdup(0, 1, 1, 4, 1), |_, c| c.r[1] = 0xabcd);
    assert_eq!(&c.s[8..12], &[0xabcd_abcd; 4]);
    let (c, _) = run(vdup(0, 0, 0, 1, 2), |_, c| c.r[2] = 0xdead_beef);
    assert_eq!(&c.s[2..4], &[0xdead_beef; 2]);
    // The upper bank: d17.
    let (c, _) = run(vdup(0, 0, 0, 17, 2), |_, c| c.r[2] = 7);
    assert_eq!(&c.s[34..36], &[7, 7]);
}

#[test]
fn vdup_refuses_odd_quad_registers_and_both_size_bits() {
    for code in [
        vdup(0, 0, 1, 3, 1),
        vdup(1, 1, 0, 0, 1),
        vdup(0, 0, 0, 0, 15),
    ] {
        let (c, _, r) = try_run(code, |_, c| c.s[0] = 5);
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
        assert_eq!((c.s[0], c.r[15]), (5, BASE));
    }
}

#[test]
fn vmov_to_a_lane_changes_only_that_lane() {
    // vmov.32 d0[1], r1
    let (c, _) = run([0xee20, 0x1b10], |_, c| {
        c.r[1] = 0x1111_2222;
        c.s[0] = 0xaaaa_aaaa;
    });
    assert_eq!((c.s[0], c.s[1]), (0xaaaa_aaaa, 0x1111_2222));
    // vmov.16 d0[3], r1: the upper half of word 1
    let (c, _) = run([0xee20, 0x1b70], |_, c| {
        c.r[1] = 0xffff_1234;
        c.s[1] = 0x5555_6666;
    });
    assert_eq!(c.s[1], 0x1234_6666);
    // vmov.8 d0[5], r1: byte 1 of word 1
    let (c, _) = run([0xee60, 0x1b30], |_, c| {
        c.r[1] = 0xab;
        c.s[1] = 0x1122_3344;
    });
    assert_eq!(c.s[1], 0x1122_ab44);
}

#[test]
fn vmov_from_a_lane_extends_by_u() {
    // vmov.s8 / vmov.u8 r2, d0[5]
    let prepare = |_: &mut Memory, c: &mut Cpu| c.s[1] = 0x0000_8000;
    assert_eq!(run([0xee70, 0x2b30], prepare).0.r[2], 0xffff_ff80);
    assert_eq!(run([0xeef0, 0x2b30], prepare).0.r[2], 0x80);
    // vmov.32 r2, d0[1]
    assert_eq!(run([0xee30, 0x2b10], prepare).0.r[2], 0x8000);
}

#[test]
fn two_core_registers_move_a_doubleword_or_two_singles() {
    // vmov d1, r2, r3 and back with vmov r4, r5, d1
    let (c, _) = run([0xec43, 0x2b11], |_, c| {
        c.r[2] = 7;
        c.r[3] = 9;
    });
    assert_eq!((c.s[2], c.s[3]), (7, 9));
    let (c, _) = run([0xec55, 0x4b11], |_, c| {
        c.s[2] = 11;
        c.s[3] = 12;
    });
    assert_eq!((c.r[4], c.r[5]), (11, 12));
    // vmov s2, s3, r0, r1
    let (c, _) = run([0xec41, 0x0a11], |_, c| {
        c.r[0] = 21;
        c.r[1] = 22;
    });
    assert_eq!((c.s[2], c.s[3]), (21, 22));
    // A pair of singles may not start at s31, a doubleword may be d31.
    let (_, _, r) = try_run([0xec41, 0x0a3f], |_, _| {});
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    let (c, _) = run([0xec43, 0x2b3f], |_, c| {
        c.r[2] = 1;
        c.r[3] = 2;
    });
    assert_eq!((c.s[62], c.s[63]), (1, 2));
    // The same register twice on a load, and sp, are refused.
    for code in [[0xec54, 0x4b11], [0xec4d, 0x2b11]] {
        let (_, _, r) = try_run(code, |_, _| {});
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
    }
}

#[test]
fn vst1_and_vld1_move_whole_registers_and_write_back() {
    // vst1.8 {d0, d1}, [r0]!
    let (c, m) = run([0xf900, 0x0a0d], |_, c| {
        c.r[0] = BASE + 0x100;
        c.s[0..4].copy_from_slice(&[1, 2, 3, 4]);
    });
    assert_eq!(c.r[0], BASE + 0x110);
    assert_eq!(
        [0, 4, 8, 12].map(|o| m.read_u32(BASE + 0x100 + o).unwrap()),
        [1, 2, 3, 4]
    );
    // vld1.32 {d2}, [r1] (no write-back)
    let (c, _) = run([0xf921, 0x270f], |m, c| {
        c.r[1] = BASE + 0x200;
        m.write_u32(BASE + 0x200, 5).unwrap();
        m.write_u32(BASE + 0x204, 6).unwrap();
    });
    assert_eq!((c.s[4], c.s[5], c.r[1]), (5, 6, BASE + 0x200));
    // vld1.8 {d0, d1, d2}, [r1], r2: post-index by a register
    let (c, _) = run([0xf921, 0x0602], |m, c| {
        c.r[1] = BASE + 0x200;
        c.r[2] = 0x40;
        for k in 0..6 {
            m.write_u32(BASE + 0x200 + 4 * k, 100 + k).unwrap();
        }
    });
    assert_eq!(&c.s[0..6], &[100, 101, 102, 103, 104, 105]);
    assert_eq!(c.r[1], BASE + 0x240);
}

#[test]
fn a_faulting_vld1_changes_nothing() {
    let (c, _, r) = try_run([0xf921, 0x0a0f], |_, c| {
        c.r[1] = BASE + 0xff8; // the second doubleword is past the region
        c.s[0] = 0x77;
    });
    assert!(matches!(r, Err(Error::Access { .. })));
    assert_eq!((c.s[0], c.r[15]), (0x77, BASE));
}

#[test]
fn structure_loads_are_not_implemented() {
    // vld2.8 {d0, d1}, [r1]
    let (c, _, r) = try_run([0xf921, 0x080f], |_, _| {});
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    assert_eq!(c.r[15], BASE);
}

#[test]
fn the_alignment_hint_is_checked_and_the_post_index_may_be_the_base() {
    // vld1.8 {d0}, [r1:64]: faults when r1 is not 8-byte aligned, works when it is.
    let prepare = |at: u32| move |_: &mut Memory, c: &mut Cpu| c.r[1] = at;
    let (c, _, r) = try_run([0xf921, 0x071f], prepare(BASE + 0x101));
    assert!(matches!(r, Err(Error::Access { address, .. }) if address == BASE + 0x101));
    assert_eq!((c.r[15], c.s[0]), (BASE, 0));
    run([0xf921, 0x071f], prepare(BASE + 0x108));
    // :128 and :256 are only for two and four registers; :128 on one register is undefined.
    let (_, _, r) = try_run([0xf921, 0x072f], prepare(BASE + 0x100));
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    run([0xf921, 0x0a2f], prepare(BASE + 0x110));
    // Two registers have no :256 hint (it is reserved), four do.
    let (_, _, r) = try_run([0xf921, 0x0a3f], prepare(BASE + 0x120));
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    run([0xf921, 0x023f], prepare(BASE + 0x120));
    // vld1.8 {d0}, [r1], r1: the write-back adds the original value to itself.
    let (c, _) = run([0xf921, 0x0701], prepare(BASE + 0x200));
    assert_eq!(c.r[1], (BASE + 0x200).wrapping_mul(2));
}
