//! 32-bit Thumb-2 data processing with a shifted register operand (encoding T2 of each operation). The encoder
//! follows the diagram: `1110 101 op S Rn | 0 imm3 Rd imm2 type Rm`; expected values are worked out by hand.
use cpu::{Cpu, Error};
use loader::Memory;

const BASE: u32 = 0x8100_0000;
const AND: u16 = 0;
const BIC: u16 = 1;
const ORR: u16 = 2;
const ORN: u16 = 3;
const EOR: u16 = 4;
const PKH: u16 = 6;
const ADD: u16 = 8;
const ADC: u16 = 10;
const SUB: u16 = 13;
const RSB: u16 = 14;
const LSL: u16 = 0;
const LSR: u16 = 1;
const ASR: u16 = 2;
const ROR: u16 = 3;

fn enc(op: u16, s: bool, rn: u16, rd: u16, rm: u16, kind: u16, amount: u16) -> [u16; 2] {
    [
        0xea00 | op << 5 | u16::from(s) << 4 | rn,
        (amount >> 2) << 12 | rd << 8 | (amount & 3) << 6 | kind << 4 | rm,
    ]
}

fn try_run(code: [u16; 2], setup: impl Fn(&mut Cpu)) -> (Cpu, Result<(), Error>) {
    let mut m = Memory::new();
    m.map(BASE, 0x1000).unwrap();
    m.write_u16(BASE, code[0]).unwrap();
    m.write_u16(BASE + 2, code[1]).unwrap();
    let mut c = Cpu::new(BASE);
    setup(&mut c);
    let r = c.step(&mut m);
    (c, r)
}

fn run(code: [u16; 2], setup: impl Fn(&mut Cpu)) -> Cpu {
    let (c, r) = try_run(code, setup);
    r.unwrap();
    c
}

fn flags(c: &Cpu) -> (bool, bool, bool, bool) {
    (c.n, c.z, c.c, c.v)
}

#[test]
fn add_with_lsl() {
    let c = run(enc(ADD, false, 1, 0, 2, LSL, 4), |c| {
        c.r[1] = 1;
        c.r[2] = 3;
    });
    assert_eq!(c.r[0], 49);
    assert_eq!(c.r[15], BASE + 4);
}

#[test]
fn lsr_zero_means_shift_by_32() {
    let c = run(enc(ORR, true, 1, 0, 2, LSR, 0), |c| {
        c.r[1] = 0x10;
        c.r[2] = 0x8000_0000;
    });
    assert_eq!(c.r[0], 0x10);
    assert_eq!(flags(&c), (false, false, true, false));
}

#[test]
fn mov_asr_zero_means_shift_by_32() {
    let c = run(enc(ORR, true, 15, 0, 2, ASR, 0), |c| c.r[2] = 0x8000_0000);
    assert_eq!(c.r[0], 0xffff_ffff);
    assert_eq!(flags(&c), (true, false, true, false));
}

#[test]
fn ror_zero_is_rrx() {
    let c = run(enc(ORR, true, 15, 0, 2, ROR, 0), |c| {
        c.r[2] = 3;
        c.c = true;
    });
    assert_eq!(c.r[0], 0x8000_0001);
    assert_eq!(flags(&c), (true, false, true, false));
}

#[test]
fn mvn_lsl() {
    let c = run(enc(ORN, false, 15, 0, 2, LSL, 8), |c| c.r[2] = 0xff);
    assert_eq!(c.r[0], 0xffff_00ff);
}

#[test]
fn cmp_asr() {
    // cmp r1, r2, asr #1: 5 - 5.
    let c = run(enc(SUB, true, 1, 15, 2, ASR, 1), |c| {
        c.r[1] = 5;
        c.r[2] = 10;
    });
    assert_eq!(flags(&c), (false, true, true, false));
    assert_eq!(c.r[15], BASE + 4);
}

#[test]
fn sub_ror() {
    let c = run(enc(SUB, false, 1, 0, 2, ROR, 8), |c| {
        c.r[1] = 0x0100_0005;
        c.r[2] = 1;
    });
    assert_eq!(c.r[0], 5);
}

#[test]
fn ands_takes_the_shifter_carry() {
    let c = run(enc(AND, true, 1, 0, 2, LSL, 1), |c| {
        c.r[1] = 0xffff_ffff;
        c.r[2] = 0x8000_0001;
    });
    assert_eq!(c.r[0], 2);
    assert_eq!(flags(&c), (false, false, true, false));
}

#[test]
fn rsb_and_adc() {
    let c = run(enc(RSB, false, 1, 0, 2, LSL, 2), |c| {
        c.r[1] = 5;
        c.r[2] = 3;
    });
    assert_eq!(c.r[0], 7);
    let c = run(enc(ADC, false, 1, 0, 2, LSL, 1), |c| {
        c.r[1] = 1;
        c.r[2] = 2;
        c.c = true;
    });
    assert_eq!(c.r[0], 6);
}

#[test]
fn teq_with_no_shift_keeps_carry() {
    let c = run(enc(EOR, true, 1, 15, 2, LSL, 0), |c| {
        c.r[1] = 9;
        c.r[2] = 9;
        c.c = true;
    });
    assert_eq!(flags(&c), (false, true, true, false));
}

#[test]
fn bic_and_eor() {
    let c = run(enc(BIC, false, 1, 0, 2, LSR, 4), |c| {
        c.r[1] = 0xff;
        c.r[2] = 0xf0;
    });
    assert_eq!(c.r[0], 0xf0);
    let c = run(enc(EOR, false, 1, 0, 2, LSL, 4), |c| {
        c.r[1] = 0xff;
        c.r[2] = 0xf;
    });
    assert_eq!(c.r[0], 0xff ^ 0xf0);
}

#[test]
fn unsupported_forms_are_refused_without_effect() {
    // pkhbt is not implemented; sp and pc as the shifted register are unpredictable.
    for code in [
        enc(PKH, false, 1, 0, 2, LSL, 4),
        enc(ADD, false, 1, 0, 13, LSL, 0),
        enc(ADD, false, 1, 0, 15, LSL, 0),
    ] {
        let (c, r) = try_run(code, |c| c.r[0] = 0x1234);
        assert!(matches!(r, Err(Error::Unimplemented { .. })));
        assert_eq!((c.r[0], c.r[15]), (0x1234, BASE));
    }
}
