//! Exclusive accesses (`ldrex`/`strex` and the byte and halfword forms), `clrex` and the memory barriers.
//! Encodings follow the encoding diagrams of the ARMv7-A manual.
use cpu::{Cpu, Error};
use loader::Memory;

const BASE: u32 = 0x8100_0000;
const DATA: u32 = BASE + 0x800;

fn run(
    codes: &[[u16; 2]],
    prepare: impl Fn(&mut Memory, &mut Cpu),
) -> (Cpu, Memory, Result<(), Error>) {
    let mut m = Memory::new();
    m.map(BASE, 0x1000).unwrap();
    for (i, code) in codes.iter().enumerate() {
        m.write_u16(BASE + 8 * i as u32, code[0]).unwrap();
        m.write_u16(BASE + 8 * i as u32 + 2, code[1]).unwrap();
    }
    let mut c = Cpu::new(BASE);
    prepare(&mut m, &mut c);
    let mut result = Ok(());
    for i in 0..codes.len() {
        c.r[15] = BASE + 8 * i as u32;
        result = c.step(&mut m);
        if result.is_err() {
            break;
        }
    }
    (c, m, result)
}

fn ldrex(rt: u16, rn: u16, imm8: u16) -> [u16; 2] {
    [0xe850 | rn, rt << 12 | 0x0f00 | imm8]
}
fn strex(rd: u16, rt: u16, rn: u16, imm8: u16) -> [u16; 2] {
    [0xe840 | rn, rt << 12 | rd << 8 | imm8]
}
const CLREX: [u16; 2] = [0xf3bf, 0x8f2f];

#[test]
fn strex_stores_only_while_the_monitor_holds_the_address() {
    let (c, m, r) = run(
        &[ldrex(1, 0, 0), strex(2, 3, 0, 0), strex(4, 3, 0, 0)],
        |m, c| {
            c.r[0] = DATA;
            c.r[3] = 0xdead_beef;
            m.write_u32(DATA, 0x1234).unwrap();
        },
    );
    r.unwrap();
    assert_eq!(c.r[1], 0x1234);
    assert_eq!(c.r[2], 0, "the first strex succeeds");
    assert_eq!(c.r[4], 1, "the monitor is cleared by the first strex");
    assert_eq!(m.read_u32(DATA).unwrap(), 0xdead_beef);
}

#[test]
fn strex_without_ldrex_or_after_clrex_fails_and_stores_nothing() {
    for codes in [
        vec![strex(2, 3, 0, 0)],
        vec![ldrex(1, 0, 0), CLREX, strex(2, 3, 0, 0)],
    ] {
        let (c, m, r) = run(&codes, |m, c| {
            c.r[0] = DATA;
            c.r[3] = 9;
            m.write_u32(DATA, 5).unwrap();
        });
        r.unwrap();
        assert_eq!(c.r[2], 1);
        assert_eq!(m.read_u32(DATA).unwrap(), 5);
    }
}

#[test]
fn strex_to_another_address_fails() {
    let (c, m, r) = run(&[ldrex(1, 0, 0), strex(2, 3, 0, 1)], |_, c| {
        c.r[0] = DATA;
        c.r[3] = 9;
    });
    r.unwrap();
    assert_eq!(c.r[2], 1);
    assert_eq!(m.read_u32(DATA + 4).unwrap(), 0);
}

#[test]
fn byte_and_halfword_forms_use_their_own_width() {
    // ldrexb r1, [r0]; strexb r2, r3, [r0]
    let (c, m, r) = run(&[[0xe8d0, 0x1f4f], [0xe8c0, 0x3f42]], |m, c| {
        c.r[0] = DATA + 1;
        c.r[3] = 0xffff_ff7e;
        m.write_u32(DATA, 0x1122_3344).unwrap();
    });
    r.unwrap();
    assert_eq!((c.r[1], c.r[2]), (0x33, 0));
    assert_eq!(m.read_u32(DATA).unwrap(), 0x1122_7e44);
    // ldrexh r1, [r0]; strexh r2, r3, [r0]
    let (c, m, r) = run(&[[0xe8d0, 0x1f5f], [0xe8c0, 0x3f52]], |m, c| {
        c.r[0] = DATA + 2;
        c.r[3] = 0xabcd_ef01;
        m.write_u32(DATA, 0x1122_3344).unwrap();
    });
    r.unwrap();
    assert_eq!((c.r[1], c.r[2]), (0x1122, 0));
    assert_eq!(m.read_u32(DATA).unwrap(), 0xef01_3344);
}

#[test]
fn unpredictable_and_misaligned_forms_stop_before_any_effect() {
    // strex with rd == rn, ldrex into pc, ldrex from pc.
    for code in [strex(0, 3, 0, 0), ldrex(15, 0, 0), ldrex(1, 15, 0)] {
        let (c, _, r) = run(&[code], |_, c| c.r[0] = DATA);
        assert!(matches!(r, Err(Error::Unimplemented { .. })), "{code:x?}");
        assert_eq!(c.exclusive, None);
    }
    let (c, _, r) = run(&[ldrex(1, 0, 0)], |_, c| c.r[0] = DATA + 2);
    assert!(matches!(r, Err(Error::Access { address, .. }) if address == DATA + 2));
    assert_eq!(c.exclusive, None);
}

#[test]
fn barriers_only_advance_the_pc() {
    for second in [0x8f4f, 0x8f5f, 0x8f6f] {
        let (c, _, r) = run(
            &[ldrex(1, 0, 0), [0xf3bf, second], strex(2, 3, 0, 0)],
            |_, c| c.r[0] = DATA,
        );
        r.unwrap();
        assert_eq!(c.r[2], 0, "{second:#x} keeps the monitor");
    }
}
