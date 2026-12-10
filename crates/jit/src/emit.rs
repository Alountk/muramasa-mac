//! AArch64 instruction encodings (A64, 32-bit forms) the translator emits, written from Arm's public A64 instruction
//! set reference. Registers are numbers; 31 is `wzr`/`xzr` where an operand allows it, `sp` where the base of an
//! address does.

pub const X19: u32 = 19;
pub const X20: u32 = 20;
pub const X16: u32 = 16;

/// Condition codes (the same numbers as the guest's, so a guest condition field is a host condition).
pub const EQ: u32 = 0;
pub const NE: u32 = 1;
pub const CS: u32 = 2;
pub const MI: u32 = 4;
pub const VS: u32 = 6;

pub fn ldr(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset.is_multiple_of(4) && offset / 4 < 4096);
    0xb940_0000 | (offset / 4) << 10 | rn << 5 | rt
}
pub fn str(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset.is_multiple_of(4) && offset / 4 < 4096);
    0xb900_0000 | (offset / 4) << 10 | rn << 5 | rt
}
pub fn ldrb(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset < 4096);
    0x3940_0000 | offset << 10 | rn << 5 | rt
}
pub fn strb(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset < 4096);
    0x3900_0000 | offset << 10 | rn << 5 | rt
}
pub fn movz(rd: u32, imm: u32, shift16: u32) -> u32 {
    0x5280_0000 | shift16 << 21 | (imm & 0xffff) << 5 | rd
}
pub fn movk(rd: u32, imm: u32, shift16: u32) -> u32 {
    0x7280_0000 | shift16 << 21 | (imm & 0xffff) << 5 | rd
}
pub fn movz_x(rd: u32, imm: u64, shift16: u32) -> u32 {
    0xd280_0000 | shift16 << 21 | ((imm as u32) & 0xffff) << 5 | rd
}
pub fn movk_x(rd: u32, imm: u64, shift16: u32) -> u32 {
    0xf280_0000 | shift16 << 21 | ((imm as u32) & 0xffff) << 5 | rd
}
/// `mov wd, wm`.
pub fn mov_w(rd: u32, rm: u32) -> u32 {
    0x2a00_03e0 | rm << 16 | rd
}
/// `mov xd, xm`.
pub fn mov_x(rd: u32, rm: u32) -> u32 {
    0xaa00_03e0 | rm << 16 | rd
}
/// `add xd, xn, #imm` (64-bit, no flags).
pub fn add_x_imm(rd: u32, rn: u32, imm: u32) -> u32 {
    debug_assert!(imm < 4096);
    0x9100_0000 | imm << 10 | rn << 5 | rd
}
pub fn adds_imm(rd: u32, rn: u32, imm: u32) -> u32 {
    0x3100_0000 | imm << 10 | rn << 5 | rd
}
/// `add wd, wn, #imm` (no flags).
pub fn adds_imm_nf(rd: u32, rn: u32, imm: u32) -> u32 {
    0x1100_0000 | imm << 10 | rn << 5 | rd
}
/// `sub wd, wn, #imm` (no flags).
pub fn sub_imm(rd: u32, rn: u32, imm: u32) -> u32 {
    0x5100_0000 | imm << 10 | rn << 5 | rd
}
pub fn subs_imm(rd: u32, rn: u32, imm: u32) -> u32 {
    0x7100_0000 | imm << 10 | rn << 5 | rd
}
pub fn add_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x0b00_0000 | rm << 16 | rn << 5 | rd
}
/// `add wd, wn, wm, lsr #n`.
pub fn add_reg_lsr(rd: u32, rn: u32, rm: u32, n: u32) -> u32 {
    0x0b40_0000 | rm << 16 | n << 10 | rn << 5 | rd
}
/// `add wd, wn, wm, lsl #n`.
pub fn add_reg_lsl(rd: u32, rn: u32, rm: u32, n: u32) -> u32 {
    0x0b00_0000 | rm << 16 | n << 10 | rn << 5 | rd
}
pub fn sub_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x4b00_0000 | rm << 16 | rn << 5 | rd
}
/// `orn wd, wn, wm`.
pub fn orn_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x2a20_0000 | rm << 16 | rn << 5 | rd
}
pub fn adds_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x2b00_0000 | rm << 16 | rn << 5 | rd
}
pub fn subs_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x6b00_0000 | rm << 16 | rn << 5 | rd
}
pub fn and_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x0a00_0000 | rm << 16 | rn << 5 | rd
}
pub fn orr_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x2a00_0000 | rm << 16 | rn << 5 | rd
}
pub fn eor_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x4a00_0000 | rm << 16 | rn << 5 | rd
}
/// `bic wd, wn, wm`.
pub fn bic_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x0a20_0000 | rm << 16 | rn << 5 | rd
}
/// `mvn wd, wm`.
pub fn mvn(rd: u32, rm: u32) -> u32 {
    0x2a20_03e0 | rm << 16 | rd
}
/// `tst wn, wm` (`ands wzr, wn, wm`).
pub fn tst(rn: u32, rm: u32) -> u32 {
    0x6a00_001f | rm << 16 | rn << 5
}
/// `orr wd, wn, wm, lsl #n`.
pub fn orr_lsl(rd: u32, rn: u32, rm: u32, n: u32) -> u32 {
    0x2a00_0000 | rm << 16 | n << 10 | rn << 5 | rd
}
pub fn lsl_imm(rd: u32, rn: u32, n: u32) -> u32 {
    0x5300_0000 | ((32 - n) & 31) << 16 | (31 - n) << 10 | rn << 5 | rd
}
pub fn lsr_imm(rd: u32, rn: u32, n: u32) -> u32 {
    0x5300_0000 | n << 16 | 31 << 10 | rn << 5 | rd
}
pub fn asr_imm(rd: u32, rn: u32, n: u32) -> u32 {
    0x1300_0000 | n << 16 | 31 << 10 | rn << 5 | rd
}
/// `ubfx wd, wn, #lsb, #1`.
pub fn bit(rd: u32, rn: u32, lsb: u32) -> u32 {
    0x5300_0000 | lsb << 16 | lsb << 10 | rn << 5 | rd
}
/// `cset wd, cond`.
pub fn cset(rd: u32, cond: u32) -> u32 {
    0x1a9f_07e0 | (cond ^ 1) << 12 | rd
}
/// `lsr xd, xn, #32`.
pub fn lsr_x32(rd: u32, rn: u32) -> u32 {
    0xd340_0000 | 32 << 16 | 63 << 10 | rn << 5 | rd
}
pub fn msr_nzcv(rt: u32) -> u32 {
    0xd51b_4200 | rt
}
pub fn blr(rn: u32) -> u32 {
    0xd63f_0000 | rn << 5
}
pub const RET: u32 = 0xd65f_03c0;
/// `stp x29, x30, [sp, #-32]!`.
pub const PROLOGUE_1: u32 = 0xa9be_7bfd;
/// `stp x19, x20, [sp, #16]`.
pub const PROLOGUE_2: u32 = 0xa901_53f3;
/// `ldp x19, x20, [sp, #16]`.
pub const EPILOGUE_1: u32 = 0xa941_53f3;
/// `ldp x29, x30, [sp], #32`.
pub const EPILOGUE_2: u32 = 0xa8c2_7bfd;

/// A branch whose target is filled in when the label is known.
#[derive(Clone, Copy)]
pub enum Kind {
    B,
    Cond(u32),
    Cbz,
    /// `tbz` of a bit below 32.
    Tbz(u32),
    Cbnz,
}

pub struct Asm {
    pub code: Vec<u32>,
    fixups: Vec<(usize, Kind, usize, u32)>,
    labels: Vec<Option<usize>>,
}

impl Asm {
    pub fn new() -> Asm {
        Asm {
            code: Vec::new(),
            fixups: Vec::new(),
            labels: Vec::new(),
        }
    }
    pub fn emit(&mut self, word: u32) {
        self.code.push(word);
    }
    pub fn label(&mut self) -> usize {
        self.labels.push(None);
        self.labels.len() - 1
    }
    pub fn bind(&mut self, label: usize) {
        self.labels[label] = Some(self.code.len());
    }
    /// A branch to `label` (`reg` is the register of a `cbz`/`cbnz`).
    pub fn branch(&mut self, kind: Kind, label: usize, reg: u32) {
        self.fixups.push((self.code.len(), kind, label, reg));
        self.code.push(0);
    }
    /// `mov xd, xm`.
    pub fn mov_x_from(&mut self, rd: u32, rm: u32) {
        self.emit(mov_x(rd, rm));
    }
    /// Loads a 32-bit constant.
    pub fn mov32(&mut self, rd: u32, value: u32) {
        self.emit(movz(rd, value & 0xffff, 0));
        if value >> 16 != 0 {
            self.emit(movk(rd, value >> 16, 1));
        }
    }
    /// Loads a 64-bit constant.
    pub fn mov64(&mut self, rd: u32, value: u64) {
        self.emit(movz_x(rd, value, 0));
        for shift in 1..4 {
            if (value >> (16 * shift)) & 0xffff != 0 {
                self.emit(movk_x(rd, value >> (16 * shift), shift));
            }
        }
    }
    /// Resolves every branch; the code is final after this.
    pub fn finish(mut self) -> Vec<u32> {
        for &(at, kind, label, reg) in &self.fixups {
            let target = self.labels[label].expect("unbound label");
            let delta = target as i64 - at as i64;
            self.code[at] = match kind {
                Kind::B => 0x1400_0000 | (delta as u32 & 0x03ff_ffff),
                Kind::Cond(c) => 0x5400_0000 | (delta as u32 & 0x7_ffff) << 5 | c,
                Kind::Tbz(bit) => 0x3600_0000 | bit << 19 | (delta as u32 & 0x3fff) << 5 | reg,
                Kind::Cbz => 0x3400_0000 | (delta as u32 & 0x7_ffff) << 5 | reg,
                Kind::Cbnz => 0x3500_0000 | (delta as u32 & 0x7_ffff) << 5 | reg,
            };
        }
        self.code
    }
}
