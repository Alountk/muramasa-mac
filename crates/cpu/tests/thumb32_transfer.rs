//! 32-bit Thumb-2 multiple and paired transfers and table branches. Encoders follow the encoding diagrams
//! (`1110 100 P U S W L Rn`); expected values are worked out by hand.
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

/// `ldm`/`stm` increment-after (`ia`) or decrement-before.
fn multiple(increment: bool, load: bool, wback: bool, rn: u16, list: u16) -> [u16; 2] {
    let mode = if increment { 0x0080 } else { 0x0100 };
    [
        0xe800 | mode | u16::from(wback) << 5 | u16::from(load) << 4 | rn,
        list,
    ]
}

/// `ldrd`/`strd` (immediate, word offset `imm8`).
fn dual(
    (p, u, w): (bool, bool, bool),
    load: bool,
    rn: u16,
    rt: u16,
    rt2: u16,
    imm8: u16,
) -> [u16; 2] {
    [
        0xe840
            | u16::from(p) << 8
            | u16::from(u) << 7
            | u16::from(w) << 5
            | u16::from(load) << 4
            | rn,
        rt << 12 | rt2 << 8 | imm8,
    ]
}

#[test]
fn push_w_stores_the_list_below_sp() {
    let (c, m) = run(
        multiple(false, false, true, 13, 1 << 4 | 1 << 5 | 1 << 14),
        |_, c| {
            c.r[13] = BASE + 0x100;
            c.r[4] = 1;
            c.r[5] = 2;
            c.r[14] = 3;
        },
    );
    assert_eq!(c.r[13], BASE + 0xf4);
    assert_eq!(
        [0xf4, 0xf8, 0xfc].map(|o| m.read_u32(BASE + o).unwrap()),
        [1, 2, 3]
    );
    assert_eq!(c.r[15], BASE + 4);
}

#[test]
fn pop_w_with_pc_selects_the_state_from_bit_zero() {
    for (target, thumb) in [(BASE + 0x201, true), (BASE + 0x200, false)] {
        let (c, _) = run(multiple(true, true, true, 13, 1 << 4 | 1 << 15), |m, c| {
            c.r[13] = BASE + 0xf4;
            m.write_u32(BASE + 0xf4, 7).unwrap();
            m.write_u32(BASE + 0xf8, target).unwrap();
        });
        assert_eq!((c.r[4], c.r[13]), (7, BASE + 0xfc));
        assert_eq!((c.r[15], c.thumb), (BASE + 0x200, thumb));
    }
}

#[test]
fn ldmia_without_writeback_and_stmdb_without_writeback() {
    let (c, _) = run(multiple(true, true, false, 0, 1 << 1 | 1 << 2), |m, c| {
        c.r[0] = BASE + 0x80;
        m.write_u32(BASE + 0x80, 11).unwrap();
        m.write_u32(BASE + 0x84, 22).unwrap();
    });
    assert_eq!((c.r[0], c.r[1], c.r[2]), (BASE + 0x80, 11, 22));
    let (c, m) = run(multiple(false, false, false, 0, 1 << 1 | 1 << 2), |_, c| {
        c.r[0] = BASE + 0x88;
        c.r[1] = 5;
        c.r[2] = 6;
    });
    assert_eq!(c.r[0], BASE + 0x88);
    assert_eq!(m.read_u32(BASE + 0x80).unwrap(), 5);
    assert_eq!(m.read_u32(BASE + 0x84).unwrap(), 6);
}

#[test]
fn a_faulting_load_leaves_the_registers_alone() {
    // The first word is the last in the region; the second is unmapped.
    let (c, _, r) = try_run(multiple(true, true, true, 0, 1 << 1 | 1 << 2), |_, c| {
        c.r[0] = BASE + 0xffc;
        c.r[1] = 0xaaaa;
    });
    assert!(matches!(r, Err(Error::Access { address, .. }) if address == BASE + 0x1000));
    assert_eq!((c.r[0], c.r[1], c.r[15]), (BASE + 0xffc, 0xaaaa, BASE));
}

#[test]
fn unpredictable_multiples_are_refused_without_effect() {
    for code in [
        multiple(true, true, true, 0, 1 << 0 | 1 << 1), // base in the list with write-back
        multiple(true, true, false, 0, 1 << 1),         // one register
        multiple(true, false, false, 0, 1 << 1 | 1 << 15), // store of pc
        multiple(true, true, false, 0, 1 << 1 | 1 << 13), // sp in the list
        multiple(true, true, false, 15, 1 << 1 | 1 << 2), // base pc
    ] {
        let (c, _, r) = try_run(code, |_, c| c.r[0] = BASE + 0x80);
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
        assert_eq!((c.r[0], c.r[15]), (BASE + 0x80, BASE));
    }
}

#[test]
fn strd_with_an_offset() {
    let (c, m) = run(dual((true, true, false), false, 0, 1, 2, 2), |_, c| {
        c.r[0] = BASE + 0x100;
        c.r[1] = 0x11;
        c.r[2] = 0x22;
    });
    assert_eq!(c.r[0], BASE + 0x100);
    assert_eq!(m.read_u32(BASE + 0x108).unwrap(), 0x11);
    assert_eq!(m.read_u32(BASE + 0x10c).unwrap(), 0x22);
}

#[test]
fn ldrd_post_indexed_and_pre_indexed() {
    // ldrd r1, r2, [r0], #-8: read at r0, then r0 -= 8.
    let (c, _) = run(dual((false, false, true), true, 0, 1, 2, 2), |m, c| {
        c.r[0] = BASE + 0x100;
        m.write_u32(BASE + 0x100, 5).unwrap();
        m.write_u32(BASE + 0x104, 6).unwrap();
    });
    assert_eq!((c.r[1], c.r[2], c.r[0]), (5, 6, BASE + 0xf8));
    // ldrd r1, r2, [r0, #4]!
    let (c, _) = run(dual((true, true, true), true, 0, 1, 2, 1), |m, c| {
        c.r[0] = BASE + 0x100;
        m.write_u32(BASE + 0x104, 8).unwrap();
        m.write_u32(BASE + 0x108, 9).unwrap();
    });
    assert_eq!((c.r[1], c.r[2], c.r[0]), (8, 9, BASE + 0x104));
}

#[test]
fn ldrd_literal_uses_the_aligned_pc() {
    // pc reads as BASE + 4; plus 8.
    let (c, _) = run(dual((true, true, false), true, 15, 1, 2, 2), |m, _| {
        m.write_u32(BASE + 12, 0x33).unwrap();
        m.write_u32(BASE + 16, 0x44).unwrap();
    });
    assert_eq!((c.r[1], c.r[2]), (0x33, 0x44));
}

#[test]
fn unpredictable_pairs_are_refused_without_effect() {
    for code in [
        dual((true, true, false), true, 0, 1, 1, 0), // same register twice
        dual((true, true, false), false, 0, 13, 1, 0), // sp
        dual((true, true, true), true, 0, 0, 1, 0),  // base written back and loaded
        dual((true, true, false), false, 15, 1, 2, 0), // strd literal
    ] {
        let (c, _, r) = try_run(code, |_, c| c.r[0] = BASE + 0x100);
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
        assert_eq!((c.r[0], c.r[1], c.r[15]), (BASE + 0x100, 0, BASE));
    }
}

#[test]
fn tbb_branches_by_a_byte_table() {
    // tbb [pc, r1] with r1 = 2: the table follows the instruction; entry 3 -> target = pc + 4 + 2 * 3.
    let (c, _) = run([0xe8df, 0xf001], |m, c| {
        c.r[1] = 2;
        m.write_u8(BASE + 4, 1).unwrap();
        m.write_u8(BASE + 5, 2).unwrap();
        m.write_u8(BASE + 6, 3).unwrap();
    });
    assert_eq!(c.r[15], BASE + 4 + 6);
}

#[test]
fn tbh_branches_by_a_halfword_table() {
    let (c, _) = run([0xe8d0, 0xf011], |m, c| {
        c.r[0] = BASE + 0x100;
        c.r[1] = 1;
        m.write_u16(BASE + 0x102, 0x20).unwrap();
    });
    assert_eq!(c.r[15], BASE + 4 + 0x40);
}

#[test]
fn exclusive_accesses_are_not_implemented() {
    // strex r0, r1, [r2]
    let (c, _, r) = try_run([0xe842, 0x1000], |_, c| c.r[15] = BASE);
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    assert_eq!(c.r[15], BASE);
}

#[test]
fn a_misaligned_arm_target_and_an_sp_table_base_are_refused_without_effect() {
    // pop.w {r4, pc} whose loaded pc has bits [1:0] = 10.
    let (c, _, r) = try_run(multiple(true, true, true, 13, 1 << 4 | 1 << 15), |m, c| {
        c.r[13] = BASE + 0xf4;
        m.write_u32(BASE + 0xf4, 7).unwrap();
        m.write_u32(BASE + 0xf8, BASE + 0x202).unwrap();
    });
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    assert_eq!((c.r[4], c.r[13], c.r[15]), (0, BASE + 0xf4, BASE));
    // tbb [sp, r0]
    let (c, _, r) = try_run([0xe8dd, 0xf000], |_, c| c.r[13] = BASE + 0x100);
    assert!(matches!(r, Err(Error::Unimplemented { .. })));
    assert_eq!(c.r[15], BASE);
}
