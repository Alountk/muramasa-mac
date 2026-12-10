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
/// Loads and stores of a floating-point register: single (`s`) or double (`d`), at an offset scaled by the size.
pub fn ldr_s(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset.is_multiple_of(4) && offset / 4 < 4096);
    0xbd40_0000 | (offset / 4) << 10 | rn << 5 | rt
}
pub fn str_s(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset.is_multiple_of(4) && offset / 4 < 4096);
    0xbd00_0000 | (offset / 4) << 10 | rn << 5 | rt
}
pub fn ldr_d(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset.is_multiple_of(8) && offset / 8 < 4096);
    0xfd40_0000 | (offset / 8) << 10 | rn << 5 | rt
}
pub fn str_d(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset.is_multiple_of(8) && offset / 8 < 4096);
    0xfd00_0000 | (offset / 8) << 10 | rn << 5 | rt
}
/// The precision bit of the floating-point data-processing encodings: set for double.
pub fn fp_type(double: bool) -> u32 {
    u32::from(double) << 22
}
/// Two-operand floating-point arithmetic `op dd, dn, dm`.
pub const FMUL: u32 = 0x1e20_0800;
pub const FDIV: u32 = 0x1e20_1800;
pub const FADD: u32 = 0x1e20_2800;
pub const FSUB: u32 = 0x1e20_3800;
pub fn fp2(op: u32, double: bool, rd: u32, rn: u32, rm: u32) -> u32 {
    op | fp_type(double) | rm << 16 | rn << 5 | rd
}
/// One-operand floating-point operations `op dd, dn`.
pub const FABS: u32 = 0x1e20_c000;
pub const FNEG: u32 = 0x1e21_4000;
pub const FSQRT: u32 = 0x1e21_c000;
pub fn fp1(op: u32, double: bool, rd: u32, rn: u32) -> u32 {
    op | fp_type(double) | rn << 5 | rd
}
/// `fcmp dn, dm`, or `fcmp dn, #0.0`.
pub fn fcmp(double: bool, rn: u32, rm: u32) -> u32 {
    0x1e20_2000 | fp_type(double) | rm << 16 | rn << 5
}
pub fn fcmp_zero(double: bool, rn: u32) -> u32 {
    0x1e20_2008 | fp_type(double) | rn << 5
}
/// `fcvt dd, sn` and `fcvt sd, dn`.
pub fn fcvt_to_double(rd: u32, rn: u32) -> u32 {
    0x1e22_c000 | rn << 5 | rd
}
pub fn fcvt_to_single(rd: u32, rn: u32) -> u32 {
    0x1e62_4000 | rn << 5 | rd
}
/// `frintn dd, dn` (to nearest, ties to even).
pub fn frintn_d(rd: u32, rn: u32) -> u32 {
    0x1e64_4000 | rn << 5 | rd
}
/// `fcvtzs wd, dn` and `fcvtzu wd, dn` (toward zero, saturating, NaN to 0).
pub fn fcvtz_d(signed: bool, rd: u32, rn: u32) -> u32 {
    (if signed { 0x1e78_0000 } else { 0x1e79_0000 }) | rn << 5 | rd
}
/// `scvtf` / `ucvtf` from a 32-bit register to a single or a double.
pub fn cvtf(signed: bool, double: bool, rd: u32, rn: u32) -> u32 {
    0x1e22_0000 | u32::from(!signed) << 16 | fp_type(double) | rn << 5 | rd
}
/// `mrs xt, nzcv`.
pub fn mrs_nzcv(rt: u32) -> u32 {
    0xd53b_4200 | rt
}
/// `bfi wd, wn, #lsb, #width`.
pub fn bfi(rd: u32, rn: u32, lsb: u32, width: u32) -> u32 {
    0x3300_0000 | ((32 - lsb) % 32) << 16 | (width - 1) << 10 | rn << 5 | rd
}
/// `tst wn, #0x03c00000`: FPSCR's rounding mode, flush-to-zero and default-NaN bits.
pub fn tst_fpscr_modes(rn: u32) -> u32 {
    0x720a_0c1f | rn << 5
}
/// Loads and stores of a 128-bit vector register at an offset scaled by 16.
pub fn ldr_q(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset.is_multiple_of(16) && offset / 16 < 4096);
    0x3dc0_0000 | (offset / 16) << 10 | rn << 5 | rt
}
pub fn str_q(rt: u32, rn: u32, offset: u32) -> u32 {
    debug_assert!(offset.is_multiple_of(16) && offset / 16 < 4096);
    0x3d80_0000 | (offset / 16) << 10 | rn << 5 | rt
}
/// Vector operations on two registers, `op vd, vn, vm`: on the low 64 bits (`.2s`, `.8b`) or on all 128 (`quad`).
pub const VFADD: u32 = 0x0e20_d400;
pub const VFSUB: u32 = 0x0ea0_d400;
pub const VFMUL: u32 = 0x2e20_dc00;
pub const VAND: u32 = 0x0e20_1c00;
pub const VBIC: u32 = 0x0e60_1c00;
pub const VORR: u32 = 0x0ea0_1c00;
pub const VORN: u32 = 0x0ee0_1c00;
pub const VEOR: u32 = 0x2e20_1c00;
pub const VBSL: u32 = 0x2e60_1c00;
pub const VBIT: u32 = 0x2ea0_1c00;
pub const VBIF: u32 = 0x2ee0_1c00;
pub fn vec3(op: u32, quad: bool, rd: u32, rn: u32, rm: u32) -> u32 {
    op | u32::from(quad) << 30 | rm << 16 | rn << 5 | rd
}
/// `fmul vd.4s, vn.4s, vm.s[index]` (or `.2s`).
pub fn vfmul_element(quad: bool, rd: u32, rn: u32, rm: u32, index: u32) -> u32 {
    debug_assert!(index < 4 && rm < 16);
    0x0f80_9000
        | u32::from(quad) << 30
        | (index & 1) << 21
        | (index >> 1) << 11
        | rm << 16
        | rn << 5
        | rd
}
/// `mrs xt, fpcr` and `msr fpcr, xt`.
pub fn mrs_fpcr(rt: u32) -> u32 {
    0xd53b_4400 | rt
}
pub fn msr_fpcr(rt: u32) -> u32 {
    0xd51b_4400 | rt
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
