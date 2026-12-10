//! Interpreter for the game's 32-bit ARM code, written from the public ARM Architecture Reference Manual (ARMv7-A).
//! Thumb state only so far, and only the 16-bit data-processing and branch-exchange forms listed in [`Cpu::step`];
//! everything else stops with [`Error::Unimplemented`] rather than guessing.
//!
//! Not modelled yet: ARM state, `svc`, exclusive accesses, NEON, the fused VFP operations, and parts of Thumb-2 (see the tests for what is covered).
//! Loads and stores of one word or halfword may be unaligned (as with `SCTLR.A` clear); `ldm`/`stm`/`push`/`pop`
//! are not checked for alignment either.

use loader::Memory;

mod neon;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The instruction at `pc` (first halfword in `opcode`) is not implemented, or the CPU is in ARM state.
    Unimplemented { pc: u32, opcode: u16 },
    /// Instruction fetch failed.
    Fetch(loader::Error),
    /// A load or store at `address` failed (unmapped memory). Nothing the instruction would have written is
    /// guaranteed to be unwritten for `push`/`stm` that partly succeeded.
    Access { pc: u32, address: u32 },
}

/// Registers and flags. `r[15]` is the address of the instruction about to execute; instructions that read the PC see
/// that address plus 4, as in Thumb state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cpu {
    pub r: [u32; 16],
    pub n: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
    pub thumb: bool,
    /// The VFP/NEON register file as 32-bit words: `s[n]` is `Sn`, and `Dn` is `s[2n]` (low) and `s[2n + 1]`.
    pub s: [u32; 64],
    /// The floating-point status and control register.
    pub fpscr: u32,
    /// The IT block state (`ITSTATE`): the condition in bits 7:4 and the remaining-block mask in bits 3:0; 0 outside a
    /// block.
    pub it: u8,
    /// The exclusive monitor: the address of the last `ldrex` that has not been cleared. With one thread of execution
    /// this models the local and global monitors alike.
    pub exclusive: Option<u32>,
}

/// `x + y + carry_in` with the carry and signed-overflow outputs (the manual's `AddWithCarry`).
pub fn add_with_carry(x: u32, y: u32, carry_in: bool) -> (u32, bool, bool) {
    let unsigned = u64::from(x) + u64::from(y) + u64::from(carry_in);
    let signed = i64::from(x as i32) + i64::from(y as i32) + i64::from(carry_in);
    let result = unsigned as u32;
    (
        result,
        u64::from(result) != unsigned,
        i64::from(result as i32) != signed,
    )
}

/// Result and carry of a shift of `value` by `amount` (already reduced as the instruction requires: for the
/// register forms, the low byte of the register). `carry` is the flag before the shift.
fn shift(kind: u16, value: u32, amount: u32, carry: bool) -> (u32, bool) {
    match kind {
        // LSL
        0 => match amount {
            0 => (value, carry),
            1..=31 => (value << amount, value >> (32 - amount) & 1 != 0),
            32 => (0, value & 1 != 0),
            _ => (0, false),
        },
        // LSR
        1 => match amount {
            0 => (value, carry),
            1..=31 => (value >> amount, value >> (amount - 1) & 1 != 0),
            32 => (0, value >> 31 != 0),
            _ => (0, false),
        },
        // ASR
        2 => match amount {
            0 => (value, carry),
            1..=31 => (
                ((value as i32) >> amount) as u32,
                value >> (amount - 1) & 1 != 0,
            ),
            _ => (((value as i32) >> 31) as u32, value >> 31 != 0),
        },
        // ROR
        _ => match amount {
            0 => (value, carry),
            _ => {
                let rotated = value.rotate_right(amount & 31);
                (rotated, rotated >> 31 != 0)
            }
        },
    }
}

/// The manual's `ThumbExpandImm_C`: the 12-bit modified immediate and its carry out.
fn expand_immediate(imm12: u32, carry: bool) -> (u32, bool) {
    let byte = imm12 & 0xff;
    if imm12 >> 10 == 0 {
        let value = match imm12 >> 8 & 3 {
            0 => byte,
            1 => byte << 16 | byte,
            2 => byte << 24 | byte << 8,
            _ => byte * 0x0101_0101,
        };
        (value, carry)
    } else {
        let value = (0x80 | (imm12 & 0x7f)).rotate_right(imm12 >> 7);
        (value, value >> 31 != 0)
    }
}

/// A VFP floating-point format: single (one word) or double (two words, low first).
trait Fp:
    Copy
    + PartialOrd
    + std::ops::Add<Output = Self>
    + std::ops::Sub<Output = Self>
    + std::ops::Mul<Output = Self>
    + std::ops::Div<Output = Self>
    + std::ops::Neg<Output = Self>
{
    const ZERO: Self;
    fn get(s: &[u32; 64], i: usize) -> Self;
    fn put(self, s: &mut [u32; 64], i: usize);
    fn sqrt(self) -> Self;
    fn abs(self) -> Self;
    fn is_nan(self) -> bool;
    /// A NaN with its quiet bit clear.
    fn is_signaling(self) -> bool;
    /// The value with its quiet bit set.
    fn quieted(self) -> Self;
}

/// The NaN a two-operand operation returns when an operand is one (the manual's `FPProcessNaNs`, without default NaNs):
/// the first signaling NaN made quiet, else the first quiet NaN. `None` when neither is a NaN. Rust leaves the choice
/// between two NaN operands to the compiler, which may swap the operands of a commutative operation.
fn process_nans<T: Fp>(a: T, b: T) -> Option<T> {
    if a.is_signaling() {
        Some(a.quieted())
    } else if b.is_signaling() {
        Some(b.quieted())
    } else if a.is_nan() {
        Some(a)
    } else if b.is_nan() {
        Some(b)
    } else {
        None
    }
}

impl Fp for f32 {
    const ZERO: f32 = 0.0;
    fn get(s: &[u32; 64], i: usize) -> f32 {
        f32::from_bits(s[i])
    }
    fn put(self, s: &mut [u32; 64], i: usize) {
        s[i] = self.to_bits();
    }
    fn sqrt(self) -> f32 {
        f32::sqrt(self)
    }
    fn abs(self) -> f32 {
        f32::abs(self)
    }
    fn is_nan(self) -> bool {
        f32::is_nan(self)
    }
    fn is_signaling(self) -> bool {
        self.is_nan() && self.to_bits() & 0x0040_0000 == 0
    }
    fn quieted(self) -> f32 {
        f32::from_bits(self.to_bits() | 0x0040_0000)
    }
}

impl Fp for f64 {
    const ZERO: f64 = 0.0;
    fn get(s: &[u32; 64], i: usize) -> f64 {
        f64::from_bits(u64::from(s[i]) | u64::from(s[i + 1]) << 32)
    }
    fn put(self, s: &mut [u32; 64], i: usize) {
        let bits = self.to_bits();
        s[i] = bits as u32;
        s[i + 1] = (bits >> 32) as u32;
    }
    fn sqrt(self) -> f64 {
        f64::sqrt(self)
    }
    fn abs(self) -> f64 {
        f64::abs(self)
    }
    fn is_nan(self) -> bool {
        f64::is_nan(self)
    }
    fn is_signaling(self) -> bool {
        self.is_nan() && self.to_bits() & 0x0008_0000_0000_0000 == 0
    }
    fn quieted(self) -> f64 {
        f64::from_bits(self.to_bits() | 0x0008_0000_0000_0000)
    }
}

/// The manual's `VFPExpandImm`: the 8-bit immediate of `vmov.f32`/`vmov.f64` as the bits of a float.
pub fn vfp_immediate(imm8: u32, double: bool) -> u64 {
    let sign = u64::from(imm8 >> 7);
    let b6 = u64::from(imm8 >> 6 & 1);
    let low = u64::from(imm8 & 0x3f);
    if double {
        sign << 63 | (b6 ^ 1) << 62 | (if b6 == 1 { 0xff } else { 0 }) << 54 | low << 48
    } else {
        sign << 31 | (b6 ^ 1) << 30 | (if b6 == 1 { 0x1f } else { 0 }) << 25 | low << 19
    }
}

impl Cpu {
    /// A CPU about to run `pc`, in Thumb state, with all registers zero and all flags clear.
    pub fn new(pc: u32) -> Cpu {
        let mut r = [0; 16];
        r[15] = pc;
        Cpu {
            r,
            n: false,
            z: false,
            c: false,
            v: false,
            thumb: true,
            s: [0; 64],
            fpscr: 0,
            it: 0,
            exclusive: None,
        }
    }

    fn read(&self, n: usize) -> u32 {
        if n == 15 {
            self.r[15].wrapping_add(4)
        } else {
            self.r[n]
        }
    }

    fn set_nz(&mut self, v: u32) {
        self.n = v >> 31 != 0;
        self.z = v == 0;
    }

    fn set_flags(&mut self, (v, c, o): (u32, bool, bool)) -> u32 {
        self.set_nz(v);
        self.c = c;
        self.v = o;
        v
    }

    fn condition(&self, cond: u16) -> bool {
        match cond {
            0x0 => self.z,
            0x1 => !self.z,
            0x2 => self.c,
            0x3 => !self.c,
            0x4 => self.n,
            0x5 => !self.n,
            0x6 => self.v,
            0x7 => !self.v,
            0x8 => self.c && !self.z,
            0x9 => !self.c || self.z,
            0xa => self.n == self.v,
            0xb => self.n != self.v,
            0xc => !self.z && self.n == self.v,
            _ => self.z || self.n != self.v,
        }
    }

    /// Executes the instruction at `pc` and moves to the next one.
    ///
    /// Implemented (16-bit Thumb, outside an IT block): shift by immediate (`lsls`, `lsrs`, `asrs`), add and subtract
    /// register or 3-bit immediate, move/compare/add/subtract 8-bit immediate, the sixteen register ALU operations
    /// (`ands` .. `mvns`), `add`/`cmp`/`mov` on high registers, `bx` and `blx` register; `ldr` literal, the load and
    /// store forms (register, immediate and SP-relative offsets, byte, halfword and word, signed loads), `adr`,
    /// `add rd, sp, #imm`, `add`/`sub sp, #imm`, `push`, `pop`, `ldm`, `stm`, `cbz`/`cbnz`, conditional and
    /// unconditional `b`.
    pub fn step(&mut self, memory: &mut Memory) -> Result<(), Error> {
        if self.it == 0 {
            return self.execute(memory);
        }
        // Inside an IT block: run the instruction only when its condition holds, then advance the block state.
        let pc = self.r[15];
        let op = memory.fetch_u16(pc).map_err(Error::Fetch)?;
        if op & 0xff00 == 0xbf00 && op & 0xf != 0 {
            return Err(Error::Unimplemented { pc, opcode: op }); // `it` inside an IT block, skipped or not
        }
        let cond = u16::from(self.it >> 4);
        if cond == 0xe || self.condition(cond) {
            // 16-bit data processing does not set the flags inside an IT block, except the comparisons.
            let alu =
                op >> 11 == 0b01000 && op >> 10 & 1 == 0 && !matches!(op >> 6 & 0xf, 8 | 10 | 11);
            let sets_flags = matches!(op >> 11, 0b00000..=0b00100 | 0b00110 | 0b00111) || alu;
            let saved = (self.n, self.z, self.c, self.v);
            self.execute(memory)?;
            if sets_flags {
                (self.n, self.z, self.c, self.v) = saved;
            }
        } else {
            let length = if op >> 11 >= 0b11101 { 4 } else { 2 };
            self.r[15] = pc.wrapping_add(length);
        }
        self.it = if self.it & 7 == 0 {
            0
        } else {
            self.it & 0xe0 | (self.it << 1) & 0x1f
        };
        Ok(())
    }

    /// Executes the instruction at `pc` unconditionally (the IT block logic is in [`Cpu::step`]).
    fn execute(&mut self, memory: &mut Memory) -> Result<(), Error> {
        let pc = self.r[15];
        let unimplemented = |opcode| Error::Unimplemented { pc, opcode };
        let access = |address: u32| move |_| Error::Access { pc, address };
        if !self.thumb {
            return Err(unimplemented(0));
        }
        let op = memory.fetch_u16(pc).map_err(Error::Fetch)?;
        if op >> 11 >= 0b11101 {
            // First halfword of a 32-bit Thumb-2 instruction.
            let second = memory.fetch_u16(pc.wrapping_add(2)).map_err(Error::Fetch)?;
            self.r[15] = self.step32(memory, op, second)?;
            return Ok(());
        }
        let (rd, rm3) = (usize::from(op & 7), usize::from(op >> 3 & 7));
        let mut next = pc.wrapping_add(2);
        match op >> 11 {
            // lsls, lsrs, asrs rd, rm, #imm5
            0b00000..=0b00010 => {
                let kind = op >> 11;
                let mut imm = u32::from(op >> 6 & 0x1f);
                if imm == 0 && kind != 0 {
                    imm = 32; // `lsr #0` and `asr #0` encode a shift by 32
                }
                let (v, c) = shift(kind, self.r[rm3], imm, self.c);
                self.c = c;
                self.set_nz(v);
                self.r[rd] = v;
            }
            // adds/subs rd, rn, rm | #imm3
            0b00011 => {
                let operand = if op >> 10 & 1 != 0 {
                    u32::from(op >> 6 & 7)
                } else {
                    self.r[usize::from(op >> 6 & 7)]
                };
                let result = if op >> 9 & 1 != 0 {
                    add_with_carry(self.r[rm3], !operand, true)
                } else {
                    add_with_carry(self.r[rm3], operand, false)
                };
                self.r[rd] = self.set_flags(result);
            }
            // movs, cmp, adds, subs rdn, #imm8
            0b00100..=0b00111 => {
                let rdn = usize::from(op >> 8 & 7);
                let imm = u32::from(op & 0xff);
                match op >> 11 & 3 {
                    0 => {
                        self.set_nz(imm);
                        self.r[rdn] = imm;
                    }
                    1 => {
                        let r = add_with_carry(self.r[rdn], !imm, true);
                        self.set_flags(r);
                    }
                    2 => self.r[rdn] = self.set_flags(add_with_carry(self.r[rdn], imm, false)),
                    _ => self.r[rdn] = self.set_flags(add_with_carry(self.r[rdn], !imm, true)),
                }
            }
            0b01000 if op >> 10 & 1 == 0 => self.alu(op, rd, rm3),
            0b01000 => {
                // Special data instructions and branch exchange.
                let rm = usize::from(op >> 3 & 0xf);
                let rdn = usize::from(op & 7 | (op >> 7 & 1) << 3);
                match op >> 8 & 3 {
                    0 => {
                        let v = self.read(rdn).wrapping_add(self.read(rm));
                        if rdn == 15 {
                            next = v & !1;
                        } else {
                            self.r[rdn] = v;
                        }
                    }
                    1 => {
                        let r = add_with_carry(self.read(rdn), !self.read(rm), true);
                        self.set_flags(r);
                    }
                    2 => {
                        let v = self.read(rm);
                        if rdn == 15 {
                            next = v & !1;
                        } else {
                            self.r[rdn] = v;
                        }
                    }
                    _ => {
                        let target = self.read(rm);
                        if op >> 7 & 1 != 0 {
                            self.r[14] = pc.wrapping_add(2) | 1; // blx: return address, Thumb bit set
                        }
                        self.thumb = target & 1 != 0;
                        next = target & !1;
                    }
                }
            }
            // ldr rt, [pc, #imm8 * 4]
            0b01001 => {
                let address = (pc.wrapping_add(4) & !3).wrapping_add(u32::from(op & 0xff) * 4);
                let rt = usize::from(op >> 8 & 7);
                self.r[rt] = memory.read_u32(address).map_err(access(address))?;
            }
            // Load and store, register offset.
            0b01010 | 0b01011 => {
                let address = self.r[rm3].wrapping_add(self.r[usize::from(op >> 6 & 7)]);
                self.load_store(memory, op >> 9 & 7, rd, address, access(address))?;
            }
            // Load and store, immediate offset (word, byte), then halfword.
            0b01100..=0b01111 => {
                let word = op >> 12 & 1 == 0;
                let address =
                    self.r[rm3].wrapping_add(u32::from(op >> 6 & 0x1f) * if word { 4 } else { 1 });
                let load = op >> 11 & 1;
                let kind = match (word, load) {
                    (true, 0) => 0,
                    (true, _) => 4,
                    (false, 0) => 2,
                    (false, _) => 6,
                };
                self.load_store(memory, kind, rd, address, access(address))?;
            }
            0b10000 | 0b10001 => {
                let address = self.r[rm3].wrapping_add(u32::from(op >> 6 & 0x1f) * 2);
                let kind = if op >> 11 & 1 == 0 { 1 } else { 5 };
                self.load_store(memory, kind, rd, address, access(address))?;
            }
            // str/ldr rt, [sp, #imm8 * 4]
            0b10010 | 0b10011 => {
                let address = self.r[13].wrapping_add(u32::from(op & 0xff) * 4);
                let kind = if op >> 11 & 1 == 0 { 0 } else { 4 };
                self.load_store(
                    memory,
                    kind,
                    usize::from(op >> 8 & 7),
                    address,
                    access(address),
                )?;
            }
            // adr rd, label | add rd, sp, #imm8 * 4
            0b10100 => {
                self.r[usize::from(op >> 8 & 7)] =
                    (pc.wrapping_add(4) & !3).wrapping_add(u32::from(op & 0xff) * 4)
            }
            0b10101 => {
                self.r[usize::from(op >> 8 & 7)] = self.r[13].wrapping_add(u32::from(op & 0xff) * 4)
            }
            // Miscellaneous 16-bit instructions.
            0b10110 | 0b10111 => match op >> 8 & 0xf {
                // sxth, sxtb, uxth, uxtb rd, rm
                0x2 => {
                    let v = self.r[rm3];
                    self.r[rd] = match op >> 6 & 3 {
                        0 => v as u16 as i16 as i32 as u32,
                        1 => v as u8 as i8 as i32 as u32,
                        2 => v & 0xffff,
                        _ => v & 0xff,
                    };
                }
                // rev, rev16, revsh rd, rm
                0xa => {
                    let v = self.r[rm3];
                    self.r[rd] = match op >> 6 & 3 {
                        0 => v.swap_bytes(),
                        1 => (v & 0x00ff_00ff) << 8 | (v >> 8) & 0x00ff_00ff,
                        3 => (v as u16).swap_bytes() as i16 as i32 as u32,
                        _ => return Err(unimplemented(op)),
                    };
                }
                // it, and the hints nop, yield, sev
                0xf => {
                    if op & 0xf != 0 {
                        // `it` inside an IT block is unpredictable; so is `it al` with an else slot,
                        // and a condition of 0b1111 never executes.
                        let firstcond = op >> 4 & 0xf;
                        if self.it != 0
                            || firstcond == 0xf
                            || (firstcond == 0xe && (op & 0xf).count_ones() != 1)
                        {
                            return Err(unimplemented(op));
                        }
                        self.it = (op & 0xff) as u8;
                    } else if !matches!(op >> 4 & 0xf, 0 | 1 | 4) {
                        return Err(unimplemented(op));
                    }
                }
                0x0 => {
                    let delta = u32::from(op & 0x7f) * 4;
                    self.r[13] = if op >> 7 & 1 == 0 {
                        self.r[13].wrapping_add(delta)
                    } else {
                        self.r[13].wrapping_sub(delta)
                    };
                }
                // cbz / cbnz rn, label (forward only)
                0x1 | 0x3 | 0x9 | 0xb => {
                    let nonzero = op >> 11 & 1 != 0;
                    if (self.r[rd] != 0) == nonzero {
                        next = pc.wrapping_add(4).wrapping_add(
                            u32::from(op >> 9 & 1) << 6 | u32::from(op >> 3 & 0x1f) << 1,
                        );
                    }
                }
                // push {list, lr?}
                0x4 | 0x5 => {
                    let mut list = u32::from(op & 0xff);
                    if op >> 8 & 1 != 0 {
                        list |= 1 << 14;
                    }
                    let mut address = self.r[13].wrapping_sub(4 * list.count_ones());
                    let new_sp = address;
                    for n in (0..16).filter(|n| list >> n & 1 != 0) {
                        memory
                            .write_u32(address, self.r[n])
                            .map_err(access(address))?;
                        address = address.wrapping_add(4);
                    }
                    self.r[13] = new_sp;
                }
                // pop {list, pc?}
                0xc | 0xd => {
                    let mut list = u32::from(op & 0xff);
                    if op >> 8 & 1 != 0 {
                        list |= 1 << 15;
                    }
                    let mut address = self.r[13];
                    let mut loaded = [0u32; 16];
                    for n in (0..16).filter(|n| list >> n & 1 != 0) {
                        loaded[n] = memory.read_u32(address).map_err(access(address))?;
                        address = address.wrapping_add(4);
                    }
                    if list >> 15 & 1 != 0 && loaded[15] & 3 == 2 {
                        return Err(unimplemented(op)); // an ARM-state target must be word aligned
                    }
                    for n in (0..15).filter(|n| list >> n & 1 != 0) {
                        self.r[n] = loaded[n];
                    }
                    self.r[13] = address;
                    if list >> 15 & 1 != 0 {
                        self.thumb = loaded[15] & 1 != 0;
                        next = loaded[15] & !1;
                    }
                }
                _ => return Err(unimplemented(op)),
            },
            // stmia / ldmia rn!, {list}
            0b11000 | 0b11001 => {
                let rn = usize::from(op >> 8 & 7);
                let list = u32::from(op & 0xff);
                let load = op >> 11 & 1 != 0;
                let mut address = self.r[rn];
                // Loads go through a temporary so a fault part-way leaves every register as it was.
                let mut loaded = [0u32; 8];
                for n in (0..8).filter(|n| list >> n & 1 != 0) {
                    if load {
                        loaded[n] = memory.read_u32(address).map_err(access(address))?;
                    } else {
                        memory
                            .write_u32(address, self.r[n])
                            .map_err(access(address))?;
                    }
                    address = address.wrapping_add(4);
                }
                if load {
                    for n in (0..8).filter(|n| list >> n & 1 != 0) {
                        self.r[n] = loaded[n];
                    }
                }
                // The base is written back, except by a load that already has it in its list.
                if !(load && list >> rn & 1 != 0) {
                    self.r[rn] = address;
                }
            }
            // b<cond> label (cond 0xe is undefined, 0xf is svc)
            0b11010 | 0b11011 => {
                let cond = op >> 8 & 0xf;
                if cond >= 0xe {
                    return Err(unimplemented(op));
                }
                if self.condition(cond) {
                    next = pc
                        .wrapping_add(4)
                        .wrapping_add((i32::from(op as u8 as i8) * 2) as u32);
                }
            }
            // b label
            0b11100 => {
                let offset = ((i32::from(op & 0x7ff) << 21) >> 20) as u32;
                next = pc.wrapping_add(4).wrapping_add(offset);
            }
            _ => return Err(unimplemented(op)),
        }
        self.r[15] = next;
        Ok(())
    }

    /// One load or store of the register-offset family: `kind` is 0 `str`, 1 `strh`, 2 `strb`, 3 `ldrsb`, 4 `ldr`,
    /// 5 `ldrh`, 6 `ldrb`, 7 `ldrsh`.
    fn load_store(
        &mut self,
        memory: &mut Memory,
        kind: u16,
        rt: usize,
        address: u32,
        fail: impl Fn(loader::Error) -> Error,
    ) -> Result<(), Error> {
        match kind {
            0 => memory.write_u32(address, self.r[rt]),
            1 => memory.write_u16(address, self.r[rt] as u16),
            2 => memory.write_u8(address, self.r[rt] as u8),
            _ => {
                self.r[rt] = match kind {
                    3 => memory.read_u8(address).map(|v| v as i8 as i32 as u32),
                    4 => memory.read_u32(address),
                    5 => memory.read_u16(address).map(u32::from),
                    6 => memory.read_u8(address).map(u32::from),
                    _ => memory.read_u16(address).map(|v| v as i16 as i32 as u32),
                }
                .map_err(&fail)?;
                return Ok(());
            }
        }
        .map_err(fail)
    }

    /// A 32-bit Thumb-2 instruction (`h` and `l` are its two halfwords); returns the next pc.
    fn step32(&mut self, memory: &mut Memory, h: u16, l: u16) -> Result<u32, Error> {
        let pc = self.r[15];
        let unimplemented = Error::Unimplemented { pc, opcode: h };
        if h & 0xef00 == 0xef00 {
            return self.neon_data(h, l).ok_or(unimplemented);
        }
        if h & 0xff90 == 0xf900 {
            return self.neon_load_store(memory, h, l);
        }
        if h & 0xff90 == 0xf980 {
            return self.neon_load_store_lane(memory, h, l);
        }
        if h & 0xfe00 == 0xf800 {
            return self.load_store32(memory, h, l);
        }
        if h == 0xf3bf && l & 0xff00 == 0x8f00 && matches!(l >> 4 & 0xf, 2 | 4 | 5 | 6) {
            // clrex, dsb, dmb, isb. Barriers order memory between threads; one thread needs nothing.
            if l >> 4 & 0xf == 2 {
                self.exclusive = None;
            }
            return Ok(self.r[15].wrapping_add(4));
        }
        if h & 0xffe0 == 0xe840 || h & 0xffe0 == 0xe8c0 && l & 0x0f00 == 0x0f00 {
            return self.exclusive32(memory, h, l);
        }
        if h & 0xfe00 == 0xe800 {
            return self.transfer32(memory, h, l);
        }
        if h & 0xfe00 == 0xfa00 {
            return self.register32(h, l).ok_or(unimplemented);
        }
        if h & 0xff00 == 0xee00 && l & 0x0e10 == 0x0a00 {
            return self.vfp_data(h, l).ok_or(unimplemented);
        }
        if (h & 0xfe00 == 0xec00 || h & 0xff00 == 0xee00) && l & 0x0e00 == 0x0a00 {
            return self.vfp_transfer(memory, h, l);
        }
        let (h32, l32) = (u32::from(h), u32::from(l));
        let next = pc.wrapping_add(4);
        let op1 = h >> 11 & 3;
        if op1 == 2 && l >> 15 == 1 {
            return self.branch32(h, l, pc).ok_or(unimplemented);
        }
        let (rn, rd) = ((h32 & 0xf) as usize, (l32 >> 8 & 0xf) as usize);
        let set_flags = h >> 4 & 1 != 0;
        let shifted = h & 0xfe00 == 0xea00 && l >> 15 == 0;
        if shifted || (op1 == 2 && l >> 15 == 0 && h >> 9 & 1 == 0) {
            // Data processing, shifted register or modified immediate: both share the operation table.
            let (imm, carry) = if shifted {
                let rm = (l32 & 0xf) as usize;
                if rm == 13 || rm == 15 {
                    return Err(unimplemented);
                }
                let amount = (l32 >> 12 & 7) << 2 | (l32 >> 6 & 3);
                let kind = l >> 4 & 3;
                let value = self.r[rm];
                match (kind, amount) {
                    // ror #0 is rrx: rotate right through the carry flag.
                    (3, 0) => (value >> 1 | u32::from(self.c) << 31, value & 1 != 0),
                    // lsr/asr #0 encode a shift by 32.
                    (1 | 2, 0) => shift(kind, value, 32, self.c),
                    _ => shift(kind, value, amount, self.c),
                }
            } else {
                let imm12 = (h32 >> 10 & 1) << 11 | (l32 >> 12 & 7) << 8 | (l32 & 0xff);
                expand_immediate(imm12, self.c)
            };
            let a = if rn == 15 { 0 } else { self.r[rn] };
            let op = h >> 5 & 0xf;
            // Operations whose destination is the PC with S set are the flag-only forms (tst, teq, cmn, cmp).
            let test = rd == 15 && set_flags;
            if (rd == 15 && !test) || rd == 13 && !matches!(op, 8 | 13) {
                return Err(unimplemented);
            }
            if rn == 15 && !matches!(op, 2 | 3) {
                return Err(unimplemented);
            }
            let logical = |this: &mut Cpu, v: u32| {
                if set_flags {
                    this.set_nz(v);
                    this.c = carry;
                }
                if !test {
                    this.r[rd] = v;
                }
            };
            match op {
                0 => logical(self, a & imm),
                1 => logical(self, a & !imm),
                2 => logical(self, if rn == 15 { imm } else { a | imm }),
                3 => logical(self, if rn == 15 { !imm } else { a | !imm }),
                4 => logical(self, a ^ imm),
                8 | 10 | 11 | 13 | 14 => {
                    let r = match op {
                        8 => add_with_carry(a, imm, false),
                        10 => add_with_carry(a, imm, self.c),
                        11 => add_with_carry(a, !imm, self.c),
                        13 => add_with_carry(a, !imm, true),
                        _ => add_with_carry(!a, imm, true),
                    };
                    if set_flags {
                        self.set_flags(r);
                    }
                    if !test {
                        self.r[rd] = r.0;
                    }
                }
                _ => return Err(unimplemented),
            }
            return Ok(next);
        }
        if op1 == 2 && l >> 15 == 0 {
            // Data processing, plain binary immediate.
            let imm12 = (h32 >> 10 & 1) << 11 | (l32 >> 12 & 7) << 8 | (l32 & 0xff);
            let kind = h >> 4 & 0x1f;
            match kind {
                // addw / subw (rn = pc is `adr`, not implemented)
                0 | 10 if rn != 15 && rd != 15 => {
                    let a = self.r[rn];
                    self.r[rd] = if kind == 0 {
                        a.wrapping_add(imm12)
                    } else {
                        a.wrapping_sub(imm12)
                    };
                }
                // movw / movt
                4 | 12 if rd != 15 && rd != 13 => {
                    let imm16 = (h32 & 0xf) << 12 | imm12;
                    self.r[rd] = if kind == 4 {
                        imm16
                    } else {
                        self.r[rd] & 0xffff | imm16 << 16
                    };
                }
                // sbfx / bfi, bfc / ubfx
                20 | 22 | 28 if rd != 15 && rd != 13 => {
                    let lsb = (l32 >> 12 & 7) << 2 | (l32 >> 6 & 3);
                    let top = l32 & 0x1f;
                    match kind {
                        22 => {
                            // bfi rd, rn, #lsb, #width (rn = 15 means bfc)
                            if top < lsb {
                                return Err(unimplemented);
                            }
                            let width = top - lsb + 1;
                            let mask = (u32::MAX >> (32 - width)) << lsb;
                            let source = if rn == 15 { 0 } else { self.r[rn] };
                            self.r[rd] = self.r[rd] & !mask | (source << lsb) & mask;
                        }
                        _ => {
                            let width = top + 1;
                            if lsb + width > 32 || rn == 15 || rn == 13 {
                                return Err(unimplemented);
                            }
                            let field = (self.r[rn] >> lsb) & (u32::MAX >> (32 - width));
                            self.r[rd] = if kind == 28 {
                                field
                            } else {
                                (((field << (32 - width)) as i32) >> (32 - width)) as u32
                            };
                        }
                    }
                }
                _ => return Err(unimplemented),
            }
            return Ok(next);
        }
        Err(unimplemented)
    }

    /// The `0xe8xx`/`0xe9xx` group: `ldm`/`stm` (increment after, decrement before: `pop.w`/`push.w` with sp),
    /// `ldrd`/`strd` and `tbb`/`tbh`. Exclusive accesses, `srs` and `rfe` are not implemented. Forms the manual calls
    /// unpredictable are refused before any access. Returns the next pc.
    fn transfer32(&mut self, memory: &mut Memory, h: u16, l: u16) -> Result<u32, Error> {
        let pc = self.r[15];
        let unimplemented = Error::Unimplemented { pc, opcode: h };
        let access = |address: u32| move |_| Error::Access { pc, address };
        let next = pc.wrapping_add(4);
        let (rn, load, wback) = (usize::from(h & 0xf), h >> 4 & 1 != 0, h >> 5 & 1 != 0);
        let (p, u) = (h >> 8 & 1 != 0, h >> 7 & 1 != 0);
        if h >> 6 & 1 == 0 {
            // ldm / stm: only ia (op 01) and db (op 10).
            if p == u || rn == 15 {
                return Err(unimplemented);
            }
            let list = u32::from(l);
            let count = list.count_ones();
            let bad_list = count < 2
                || list >> 13 & 1 != 0
                // pc cannot be stored, and cannot be loaded together with lr
                || (list >> 15 & 1 != 0 && (!load || list >> 14 & 1 != 0))
                || (wback && list >> rn & 1 != 0);
            if bad_list {
                return Err(unimplemented);
            }
            let mut address = if u {
                self.r[rn]
            } else {
                self.r[rn].wrapping_sub(4 * count)
            };
            let new_base = if u {
                self.r[rn].wrapping_add(4 * count)
            } else {
                address
            };
            let mut loaded = [0u32; 16];
            for n in (0..16).filter(|n| list >> n & 1 != 0) {
                if load {
                    loaded[n] = memory.read_u32(address).map_err(access(address))?;
                } else {
                    memory
                        .write_u32(address, self.r[n])
                        .map_err(access(address))?;
                }
                address = address.wrapping_add(4);
            }
            let mut next = next;
            if load && list >> 15 & 1 != 0 && loaded[15] & 3 == 2 {
                return Err(unimplemented); // an ARM-state target must be word aligned
            }
            if load {
                for n in (0..15).filter(|n| list >> n & 1 != 0) {
                    self.r[n] = loaded[n];
                }
                if list >> 15 & 1 != 0 {
                    self.thumb = loaded[15] & 1 != 0;
                    next = loaded[15] & !1;
                }
            }
            if wback {
                self.r[rn] = new_base;
            }
            return Ok(next);
        }
        if p || wback {
            // ldrd / strd (immediate): Rt, Rt2 and an 8-bit word offset.
            let (rt, rt2) = (usize::from(l >> 12), usize::from(l >> 8 & 0xf));
            let imm = u32::from(l & 0xff) * 4;
            let literal = rn == 15;
            if matches!(rt, 13 | 15)
                || matches!(rt2, 13 | 15)
                || (load && rt == rt2)
                || (literal && (!load || wback))
                || (wback && (rn == rt || rn == rt2))
            {
                return Err(unimplemented);
            }
            let base = if literal { next & !3 } else { self.r[rn] };
            let offset_address = if u {
                base.wrapping_add(imm)
            } else {
                base.wrapping_sub(imm)
            };
            let address = if p { offset_address } else { base };
            if load {
                let first = memory.read_u32(address).map_err(access(address))?;
                let at = address.wrapping_add(4);
                let second = memory.read_u32(at).map_err(access(at))?;
                self.r[rt] = first;
                self.r[rt2] = second;
            } else {
                memory
                    .write_u32(address, self.r[rt])
                    .map_err(access(address))?;
                let at = address.wrapping_add(4);
                memory.write_u32(at, self.r[rt2]).map_err(access(at))?;
            }
            if wback {
                self.r[rn] = offset_address;
            }
            return Ok(next);
        }
        if h & 0xfff0 == 0xe8d0 && l & 0xffe0 == 0xf000 {
            // tbb / tbh: a branch forward by a table entry.
            let rm = usize::from(l & 0xf);
            if rn == 13 || rm == 13 || rm == 15 {
                return Err(unimplemented);
            }
            let base = self.read(rn);
            let entry = if l >> 4 & 1 != 0 {
                let address = base.wrapping_add(self.r[rm].wrapping_mul(2));
                u32::from(memory.read_u16(address).map_err(access(address))?)
            } else {
                let address = base.wrapping_add(self.r[rm]);
                u32::from(memory.read_u8(address).map_err(access(address))?)
            };
            return Ok(next.wrapping_add(entry * 2));
        }
        Err(unimplemented)
    }

    /// Exclusive loads and stores: `ldrex`, `strex` and the byte and halfword forms. Returns the next pc.
    fn exclusive32(&mut self, memory: &mut Memory, h: u16, l: u16) -> Result<u32, Error> {
        let pc = self.r[15];
        let unimplemented = Error::Unimplemented { pc, opcode: h };
        let access = |address: u32| move |_| Error::Access { pc, address };
        let rn = usize::from(h & 0xf);
        let rt = usize::from(l >> 12);
        // (size in bytes, store, status register, offset)
        let (size, store, rd, offset) = if h & 0xfff0 == 0xe840 {
            (4, true, usize::from(l >> 8 & 0xf), u32::from(l & 0xff) * 4)
        } else if h & 0xfff0 == 0xe850 {
            if l & 0x0f00 != 0x0f00 {
                return Err(unimplemented);
            }
            (4, false, 0, u32::from(l & 0xff) * 4)
        } else {
            // 0xe8d0 group: bits 7:4 are 0100 (byte) or 0101 (halfword); bits 3:0 are Rd for stores, 1111 for loads.
            let size = match l >> 4 & 0xf {
                4 => 1,
                5 => 2,
                _ => return Err(unimplemented),
            };
            if h >> 4 & 1 == 0 {
                (size, true, usize::from(l & 0xf), 0)
            } else if l & 0xf == 0xf {
                (size, false, 0, 0)
            } else {
                return Err(unimplemented);
            }
        };
        if rn == 15
            || rt == 13
            || rt == 15
            || store && (rd == 13 || rd == 15 || rd == rn || rd == rt)
        {
            return Err(unimplemented);
        }
        let address = self.r[rn].wrapping_add(offset);
        if address & (size - 1) != 0 {
            return Err(Error::Access { pc, address }); // exclusives must be naturally aligned
        }
        if store {
            let value = self.r[rt];
            let held = self.exclusive.take() == Some(address);
            if held {
                match size {
                    1 => memory.write_u8(address, value as u8),
                    2 => memory.write_u16(address, value as u16),
                    _ => memory.write_u32(address, value),
                }
                .map_err(access(address))?;
            }
            self.r[rd] = u32::from(!held);
        } else {
            self.r[rt] = match size {
                1 => u32::from(memory.read_u8(address).map_err(access(address))?),
                2 => u32::from(memory.read_u16(address).map_err(access(address))?),
                _ => memory.read_u32(address).map_err(access(address))?,
            };
            self.exclusive = Some(address);
        }
        Ok(pc.wrapping_add(4))
    }

    /// VFP register transfers: `vmov` between a core register and a single, `vmrs`/`vmsr` of FPSCR, `vldr`/`vstr`
    /// and `vldm`/`vstm` (`vpush`/`vpop` when the base is sp), single and double. Arithmetic is not implemented yet.
    /// Returns the next pc.
    fn vfp_transfer(&mut self, memory: &mut Memory, h: u16, l: u16) -> Result<u32, Error> {
        let pc = self.r[15];
        let unimplemented = Error::Unimplemented { pc, opcode: h };
        let access = |address: u32| move |_| Error::Access { pc, address };
        let next = pc.wrapping_add(4);
        let (rn, load) = (usize::from(h & 0xf), h >> 4 & 1 != 0);
        let double = l >> 8 & 1 != 0;
        let (d, vd) = (usize::from(h >> 6 & 1), usize::from(l >> 12));
        // The first register: Sd = Vd:D for singles, Dd = D:Vd (as a word index, 2 * Dd) for doubles.
        let first = if double {
            (d << 4 | vd) * 2
        } else {
            vd << 1 | d
        };
        if h & 0xff00 == 0xee00 {
            let rt = usize::from(l >> 12);
            if h & 0xff90 == 0xee80 && l & 0x0f5f == 0x0b10 {
                // vdup.8/.16/.32 Dd or Qd, Rt: the core register's low byte, halfword or word in every lane.
                let (b, e, q) = (h >> 6 & 1, l >> 5 & 1, h >> 5 & 1);
                let reg = usize::from(l >> 7 & 1) << 4 | usize::from(h & 0xf);
                if matches!(rt, 13 | 15) || (b == 1 && e == 1) || (q == 1 && reg & 1 != 0) {
                    return Err(unimplemented);
                }
                let v = self.r[rt];
                let word = match (b, e) {
                    (1, 0) => (v & 0xff) * 0x0101_0101,
                    (0, 1) => (v & 0xffff) * 0x0001_0001,
                    _ => v,
                };
                let words = if q == 1 { 4 } else { 2 };
                self.s[reg * 2..reg * 2 + words].fill(word);
                return Ok(next);
            }
            if l & 0x0f1f == 0x0b10 {
                // vmov Dd[x], Rt (bit 20 clear) / vmov Rt, Dn[x] (bit 20 set): one lane of a doubleword register.
                let from_scalar = h >> 4 & 1 != 0;
                let (opc1, opc2) = (h >> 5 & 3, l >> 5 & 3);
                let reg = usize::from(l >> 7 & 1) << 4 | usize::from(h & 0xf);
                // (lane size in bits, lane index)
                let (bits, lane) = match (opc1 >> 1, opc2) {
                    (1, _) => (8usize, usize::from(opc1 & 1) << 2 | usize::from(opc2)),
                    (0, 1 | 3) => (16, usize::from(opc1 & 1) << 1 | usize::from(opc2 >> 1)),
                    (0, 0) => (32, usize::from(opc1 & 1)),
                    _ => return Err(unimplemented),
                };
                let unsigned = h >> 7 & 1 != 0;
                if matches!(rt, 13 | 15)
                    || (from_scalar && bits == 32 && unsigned)
                    || (!from_scalar && h >> 7 & 1 != 0)
                {
                    return Err(unimplemented);
                }
                let word = reg * 2 + lane * bits / 32;
                let shift = (lane * bits % 32) as u32;
                let mask = if bits == 32 {
                    u32::MAX
                } else {
                    (1u32 << bits) - 1
                };
                if from_scalar {
                    let field = self.s[word] >> shift & mask;
                    self.r[rt] = match (bits, unsigned) {
                        (8, false) => field as u8 as i8 as i32 as u32,
                        (16, false) => field as u16 as i16 as i32 as u32,
                        _ => field,
                    };
                } else {
                    self.s[word] = self.s[word] & !(mask << shift) | (self.r[rt] & mask) << shift;
                }
                return Ok(next);
            }
            if l & 0x0f7f == 0x0a10 && h & 0xffe0 == 0xee00 {
                // vmov Sn, Rt / vmov Rt, Sn
                let sn = usize::from(h & 0xf) << 1 | usize::from(l >> 7 & 1);
                if matches!(rt, 13 | 15) {
                    return Err(unimplemented);
                }
                if h >> 4 & 1 != 0 {
                    self.r[rt] = self.s[sn];
                } else {
                    self.s[sn] = self.r[rt];
                }
                return Ok(next);
            }
            if l & 0x0fff == 0x0a10 && h & 0xffef == 0xeee1 && rn == 1 {
                // vmsr fpscr, Rt / vmrs Rt, fpscr (rt = 15: the flags go to APSR)
                if h >> 4 & 1 == 0 {
                    if matches!(rt, 13 | 15) {
                        return Err(unimplemented);
                    }
                    self.fpscr = self.r[rt];
                } else if rt == 15 {
                    let f = self.fpscr;
                    (self.n, self.z, self.c, self.v) = (
                        f >> 31 & 1 != 0,
                        f >> 30 & 1 != 0,
                        f >> 29 & 1 != 0,
                        f >> 28 & 1 != 0,
                    );
                } else if rt != 13 {
                    self.r[rt] = self.fpscr;
                } else {
                    return Err(unimplemented);
                }
                return Ok(next);
            }
            return Err(unimplemented);
        }
        if h & 0xffe0 == 0xec40 && l & 0x00d0 == 0x0010 {
            // vmov Rt, Rt2, Dm / vmov Dm, Rt, Rt2 (and the two-singles form): a doubleword in two core registers.
            let (rt, rt2) = (usize::from(l >> 12), rn);
            if matches!(rt, 13 | 15) || matches!(rt2, 13 | 15) || (load && rt == rt2) {
                return Err(unimplemented);
            }
            let m = usize::from(l >> 5 & 1);
            let first = if double {
                (m << 4 | usize::from(l & 0xf)) * 2
            } else {
                usize::from(l & 0xf) << 1 | m
            };
            // A pair of singles must both be in the 32-single bank; a doubleword may be any of the 32 doubles.
            if first + 2 > if double { 64 } else { 32 } {
                return Err(unimplemented);
            }
            if load {
                self.r[rt] = self.s[first];
                self.r[rt2] = self.s[first + 1];
            } else {
                self.s[first] = self.r[rt];
                self.s[first + 1] = self.r[rt2];
            }
            return Ok(next);
        }
        let (p, u, w) = (h >> 8 & 1 != 0, h >> 7 & 1 != 0, h >> 5 & 1 != 0);
        let imm = u32::from(l & 0xff);
        let base = if rn == 15 { next & !3 } else { self.r[rn] };
        let words = if double { 2 } else { 1 };
        // Sixteen singles are addressable, thirty-two with D32 doubles: at most 32 or 64 words.
        let limit = if double { 64 } else { 32 };
        if p && !w {
            // vldr / vstr
            if first + words > limit || (!load && rn == 15) {
                return Err(unimplemented);
            }
            let address = if u {
                base.wrapping_add(imm * 4)
            } else {
                base.wrapping_sub(imm * 4)
            };
            let mut loaded = [0u32; 2];
            for (k, slot) in loaded.iter_mut().take(words).enumerate() {
                let at = address.wrapping_add(4 * k as u32);
                if load {
                    *slot = memory.read_u32(at).map_err(access(at))?;
                } else {
                    memory
                        .write_u32(at, self.s[first + k])
                        .map_err(access(at))?;
                }
            }
            if load {
                self.s[first..first + words].copy_from_slice(&loaded[..words]);
            }
            return Ok(next);
        }
        // vldm / vstm: increment after (p = 0, u = 1) or decrement before (p = 1, u = 0, write-back).
        if p == u || (p && !w) || rn == 15 {
            return Err(unimplemented);
        }
        let count = imm as usize;
        if count == 0
            || (double && (!count.is_multiple_of(2) || count > 32))
            || first + count > limit
        {
            return Err(unimplemented);
        }
        let start = if u { base } else { base.wrapping_sub(4 * imm) };
        let mut loaded = [0u32; 64];
        for (k, slot) in loaded.iter_mut().take(count).enumerate() {
            let at = start.wrapping_add(4 * k as u32);
            if load {
                *slot = memory.read_u32(at).map_err(access(at))?;
            } else {
                memory
                    .write_u32(at, self.s[first + k])
                    .map_err(access(at))?;
            }
        }
        if load {
            self.s[first..first + count].copy_from_slice(&loaded[..count]);
        }
        if w {
            self.r[rn] = if u { base.wrapping_add(4 * imm) } else { start };
        }
        Ok(next)
    }

    /// VFP data processing (single and double): `vmla`, `vmls`, `vnmla`, `vnmls`, `vmul`, `vnmul`, `vadd`, `vsub`,
    /// `vdiv`, `vmov` (immediate and register), `vabs`, `vneg`, `vsqrt`, `vcmp`/`vcmpe` and the conversions `vcvt`
    /// (float to integer, integer to float, single to double and back). Rounding is to nearest even (a different
    /// FPSCR rounding mode is refused), nothing is flushed to zero, NaNs are not made default NaNs (FPSCR.DN is refused) and no exception flags are set. The fused
    /// multiply-adds are not implemented. Returns the next pc, or `None` for anything else.
    fn vfp_data(&mut self, h: u16, l: u16) -> Option<u32> {
        let next = self.r[15].wrapping_add(4);
        let double = l >> 8 & 1 != 0;
        if self.fpscr >> 22 & 3 != 0 || self.fpscr >> 24 & 3 != 0 {
            return None; // a rounding mode, flush-to-zero or default-NaN mode we do not model
        }
        let (p, q, r, s) = (h >> 7 & 1, h >> 5 & 1, h >> 4 & 1, l >> 6 & 1);
        if p == 1 && q == 1 && r == 1 {
            let opc2 = h & 0xf;
            if s == 0 {
                // vmov immediate
                if l & 0xe0 != 0 {
                    return None;
                }
                let imm8 = u32::from(h & 0xf) << 4 | u32::from(l & 0xf);
                let d = usize::from(h >> 6 & 1);
                let bits = vfp_immediate(imm8, double);
                if double {
                    let i = (d << 4 | usize::from(l >> 12)) * 2;
                    self.s[i] = bits as u32;
                    self.s[i + 1] = (bits >> 32) as u32;
                } else {
                    self.s[usize::from(l >> 12) << 1 | d] = bits as u32;
                }
                return Some(next);
            }
            let ok = match opc2 {
                0..=1 | 4 | 5 => {
                    if double {
                        self.vfp_unary::<f64>(h, l)
                    } else {
                        self.vfp_unary::<f32>(h, l)
                    }
                }
                7 | 8 | 12 | 13 => self.vfp_convert(h, l),
                _ => false,
            };
            return ok.then_some(next);
        }
        let ok = if double {
            self.vfp_binary::<f64>(h, l)
        } else {
            self.vfp_binary::<f32>(h, l)
        };
        ok.then_some(next)
    }

    /// Word index of register `v:x` (`x:v` for doubles) in `s`.
    fn vfp_index(double: bool, v: u16, x: u16) -> usize {
        if double {
            usize::from(x << 4 | v) * 2
        } else {
            usize::from(v << 1 | x)
        }
    }

    /// Three-operand arithmetic: opc1 = `p q r` (bits 23, 21, 20 of the instruction), op = bit 6.
    fn vfp_binary<T: Fp>(&mut self, h: u16, l: u16) -> bool {
        let double = l >> 8 & 1 != 0;
        let d = Cpu::vfp_index(double, l >> 12, h >> 6 & 1);
        let n = Cpu::vfp_index(double, h & 0xf, l >> 7 & 1);
        let m = Cpu::vfp_index(double, l & 0xf, l >> 5 & 1);
        let (x, y, acc) = (T::get(&self.s, n), T::get(&self.s, m), T::get(&self.s, d));
        let op = l >> 6 & 1 != 0;
        // The manual's FPAdd, FPSub, FPMul, FPDiv: NaN operands as the console picks them, then the IEEE operation.
        let add = |a: T, b: T| process_nans(a, b).unwrap_or_else(|| a + b);
        let sub = |a: T, b: T| process_nans(a, b).unwrap_or_else(|| a - b);
        let mul = |a: T, b: T| process_nans(a, b).unwrap_or_else(|| a * b);
        let div = |a: T, b: T| process_nans(a, b).unwrap_or_else(|| a / b);
        let result = match (h >> 7 & 1, h >> 5 & 1, h >> 4 & 1) {
            // vmla, vmls: acc + (+/-)(x * y), rounded twice (not fused)
            (0, 0, 0) => {
                let product = mul(x, y);
                add(acc, if op { -product } else { product })
            }
            // vnmls, vnmla: -acc + (+/-)(x * y)
            (0, 0, 1) => {
                let product = mul(x, y);
                add(-acc, if op { -product } else { product })
            }
            // vmul, vnmul
            (0, 1, 0) => {
                let product = mul(x, y);
                if op {
                    -product
                } else {
                    product
                }
            }
            // vadd, vsub
            (0, 1, 1) => {
                if op {
                    sub(x, y)
                } else {
                    add(x, y)
                }
            }
            (1, 0, 0) if !op => div(x, y),
            _ => return false,
        };
        result.put(&mut self.s, d);
        true
    }

    /// Two-operand forms: `vmov`, `vabs`, `vneg`, `vsqrt` (opc2 0 and 1) and `vcmp` (opc2 4 and 5).
    fn vfp_unary<T: Fp>(&mut self, h: u16, l: u16) -> bool {
        let double = l >> 8 & 1 != 0;
        let d = Cpu::vfp_index(double, l >> 12, h >> 6 & 1);
        let m = Cpu::vfp_index(double, l & 0xf, l >> 5 & 1);
        let (opc2, bit7) = (h & 0xf, l >> 7 & 1 != 0);
        let x = T::get(&self.s, m);
        match (opc2, bit7) {
            (0, false) => x.put(&mut self.s, d),
            (0, true) => x.abs().put(&mut self.s, d),
            (1, false) => (-x).put(&mut self.s, d),
            (1, true) => x.sqrt().put(&mut self.s, d),
            (4 | 5, _) => {
                // vcmp Dd, Dm / vcmp Dd, #0.0 (the E bit only matters for exceptions)
                let a = T::get(&self.s, d);
                let b = if opc2 == 5 {
                    if l & 0xf != 0 || l >> 5 & 1 != 0 {
                        return false;
                    }
                    T::ZERO
                } else {
                    x
                };
                let flags: u32 = if a.is_nan() || b.is_nan() {
                    0b0011
                } else if a == b {
                    0b0110
                } else if a < b {
                    0b1000
                } else {
                    0b0010
                };
                self.fpscr = self.fpscr & 0x0fff_ffff | flags << 28;
            }
            _ => return false,
        }
        true
    }

    /// `vcvt`: opc2 7 is single/double, 8 is integer to float, 12 and 13 are float to unsigned and signed integer.
    fn vfp_convert(&mut self, h: u16, l: u16) -> bool {
        let double = l >> 8 & 1 != 0;
        let (opc2, bit7) = (h & 0xf, l >> 7 & 1 != 0);
        let d1 = h >> 6 & 1;
        let (vd, vm, m1) = (l >> 12, l & 0xf, l >> 5 & 1);
        let single_d = Cpu::vfp_index(false, vd, d1);
        let single_m = Cpu::vfp_index(false, vm, m1);
        let double_d = Cpu::vfp_index(true, vd, d1);
        let double_m = Cpu::vfp_index(true, vm, m1);
        match opc2 {
            7 if bit7 => {
                if double {
                    (f64::get(&self.s, double_m) as f32).put(&mut self.s, single_d);
                } else {
                    f64::from(f32::get(&self.s, single_m)).put(&mut self.s, double_d);
                }
            }
            8 => {
                let word = self.s[single_m];
                match (double, bit7) {
                    (true, true) => f64::from(word as i32).put(&mut self.s, double_d),
                    (true, false) => f64::from(word).put(&mut self.s, double_d),
                    (false, true) => (word as i32 as f32).put(&mut self.s, single_d),
                    (false, false) => (word as f32).put(&mut self.s, single_d),
                }
            }
            12 | 13 => {
                let value = if double {
                    f64::get(&self.s, double_m)
                } else {
                    f64::from(f32::get(&self.s, single_m))
                };
                // Bit 7 selects rounding toward zero; otherwise FPSCR's mode, which is nearest here.
                let value = if bit7 { value } else { value.round_ties_even() };
                self.s[single_d] = if opc2 == 13 {
                    value as i32 as u32
                } else {
                    value as u32
                };
            }
            _ => return false,
        }
        true
    }

    /// The `0xfaxx`/`0xfbxx` group: shifts by a register, sign and zero extension (with optional add), `rev`, `rev16`,
    /// `revsh`, `rbit`, `clz`, `mul`, `mla`, `mls`, the long multiplies and `sdiv`/`udiv` (division by zero gives 0).
    /// The parallel add/subtract, saturating and 16-bit extension forms are not implemented. Returns the next pc, or
    /// `None` for an unsupported or unpredictable form (nothing has been changed then).
    fn register32(&mut self, h: u16, l: u16) -> Option<u32> {
        let next = self.r[15].wrapping_add(4);
        let (rn, rd, rm) = (
            usize::from(h & 0xf),
            usize::from(l >> 8 & 0xf),
            usize::from(l & 0xf),
        );
        let (op1, op2) = (h >> 4 & 0xf, l >> 4 & 0xf);
        let plain = |r: usize| !matches!(r, 13 | 15);
        if h & 0xff00 == 0xfa00 {
            if l & 0xf000 != 0xf000 && !(op1 & 8 == 0 && op2 & 8 != 0) {
                return None;
            }
            if op1 & 8 == 0 && op2 == 0 {
                // lsl, lsr, asr, ror rd, rn, rm
                if !(plain(rd) && plain(rn) && plain(rm)) {
                    return None;
                }
                let (value, carry) = shift(op1 >> 1 & 3, self.r[rn], self.r[rm] & 0xff, self.c);
                self.r[rd] = value;
                if op1 & 1 != 0 {
                    self.set_nz(value);
                    self.c = carry;
                }
            } else if op1 & 8 == 0 && op2 & 0xc == 8 {
                // sxtah, uxtah, sxtab, uxtab and the forms without an addend (rn = pc)
                if !(plain(rd) && plain(rm)) || rn == 13 || l >> 12 != 0xf {
                    return None;
                }
                let value = self.r[rm].rotate_right(u32::from(op2 & 3) * 8);
                let extended = match op1 {
                    0 => value as u16 as i16 as i32 as u32,
                    1 => value & 0xffff,
                    4 => value as u8 as i8 as i32 as u32,
                    5 => value & 0xff,
                    _ => return None,
                };
                let addend = if rn == 15 { 0 } else { self.r[rn] };
                self.r[rd] = addend.wrapping_add(extended);
            } else if op1 & 0xc == 8 && op2 & 0xc == 8 && rn == rm && plain(rd) && plain(rm) {
                let v = self.r[rm];
                self.r[rd] = match (op1, op2) {
                    (9, 8) => v.swap_bytes(),
                    (9, 9) => (v & 0x00ff_00ff) << 8 | (v >> 8) & 0x00ff_00ff,
                    (9, 10) => v.reverse_bits(),
                    (9, 11) => (v as u16).swap_bytes() as i16 as i32 as u32,
                    (11, 8) => v.leading_zeros(),
                    _ => return None,
                };
            } else {
                return None;
            }
            return Some(next);
        }
        if h & 0xff00 != 0xfb00 {
            return None;
        }
        let (ra, rdlo, rdhi) = (
            usize::from(l >> 12),
            usize::from(l >> 12),
            usize::from(l >> 8 & 0xf),
        );
        let (a, b) = (self.r[rn], self.r[rm]);
        match (op1, op2) {
            (0, 0 | 1)
                if plain(rd) && plain(rn) && plain(rm) && ra != 13 && (op2 == 0 || ra != 15) =>
            {
                let product = a.wrapping_mul(b);
                self.r[rd] = match (op2, ra) {
                    (0, 15) => product,
                    (0, _) => product.wrapping_add(self.r[ra]),
                    _ => self.r[ra].wrapping_sub(product),
                };
            }
            (0x9 | 0xb, 0xf) if plain(rd) && plain(rn) && plain(rm) && l >> 12 == 0xf => {
                self.r[rd] = match (op1, b) {
                    (_, 0) => 0,
                    (9, _) => (a as i32).wrapping_div(b as i32) as u32,
                    _ => a / b,
                };
            }
            (0x8 | 0xa | 0xc | 0xe, 0)
                if plain(rdlo) && plain(rdhi) && rdlo != rdhi && plain(rn) && plain(rm) =>
            {
                let signed = op1 & 2 == 0;
                let product = if signed {
                    i64::from(a as i32).wrapping_mul(i64::from(b as i32)) as u64
                } else {
                    u64::from(a) * u64::from(b)
                };
                let accumulated = if op1 >= 0xc {
                    product.wrapping_add(u64::from(self.r[rdhi]) << 32 | u64::from(self.r[rdlo]))
                } else {
                    product
                };
                self.r[rdlo] = accumulated as u32;
                self.r[rdhi] = (accumulated >> 32) as u32;
            }
            _ => return None,
        }
        Some(next)
    }

    /// NEON `vld1`/`vst1` of whole registers (one to four doublewords), with optional write-back. The element size and
    /// the alignment hint do not matter for these: memory order is register byte order. The structure forms
    /// (`vld2` .. `vld4`) and the single-lane forms are not implemented. Returns the next pc.
    fn neon_load_store(&mut self, memory: &mut Memory, h: u16, l: u16) -> Result<u32, Error> {
        let pc = self.r[15];
        let unimplemented = Error::Unimplemented { pc, opcode: h };
        let access = |address: u32| move |_| Error::Access { pc, address };
        let (rn, rm) = (usize::from(h & 0xf), usize::from(l & 0xf));
        let load = h >> 5 & 1 != 0;
        let regs = match l >> 8 & 0xf {
            7 => 1,
            10 => 2,
            6 => 3,
            2 => 4,
            _ => return Err(unimplemented),
        };
        let first = usize::from(h >> 6 & 1) << 4 | usize::from(l >> 12);
        // The alignment hint: 0 none, otherwise 8, 16 or 32 bytes (what each size of transfer allows differs).
        let align = match (l >> 4 & 3, regs) {
            (0, _) => 1,
            (1, _) => 8,
            (2, 2 | 4) => 16,
            (3, 4) => 32,
            _ => return Err(unimplemented),
        };
        if rn == 15 || first + regs > 32 {
            return Err(unimplemented);
        }
        let base = self.r[rn];
        if !base.is_multiple_of(align) {
            return Err(Error::Access { pc, address: base }); // an alignment fault
        }
        let mut loaded = [0u32; 8];
        for (k, slot) in loaded.iter_mut().take(regs * 2).enumerate() {
            let at = base.wrapping_add(4 * k as u32);
            if load {
                *slot = memory.read_u32(at).map_err(access(at))?;
            } else {
                memory
                    .write_u32(at, self.s[first * 2 + k])
                    .map_err(access(at))?;
            }
        }
        if load {
            self.s[first * 2..first * 2 + regs * 2].copy_from_slice(&loaded[..regs * 2]);
        }
        let size = 8 * regs as u32;
        if rm != 15 {
            self.r[rn] = base.wrapping_add(if rm == 13 { size } else { self.r[rm] });
        }
        Ok(pc.wrapping_add(4))
    }

    /// Single loads and stores with a 32-bit encoding (`ldr`/`str`, `ldrh`/`strh`, `ldrb`/`strb`, `ldrsh`, `ldrsb`)
    /// in their immediate (12-bit and 8-bit with indexing and write-back), literal and register-offset forms.
    /// Returns the next pc. Preload hints (`pld`, `pli`) do nothing. The unprivileged forms (`ldrt` ..) are not implemented.
    fn load_store32(&mut self, memory: &mut Memory, h: u16, l: u16) -> Result<u32, Error> {
        let pc = self.r[15];
        let unimplemented = Error::Unimplemented { pc, opcode: h };
        let (signed, imm12_form, size, load) = (
            h >> 8 & 1 != 0,
            h >> 7 & 1 != 0,
            h >> 5 & 3,
            h >> 4 & 1 != 0,
        );
        let rn = usize::from(h & 0xf);
        let rt = usize::from(l >> 12);
        if size == 3 || (signed && (!load || size == 2)) {
            return Err(unimplemented);
        }
        // The register-offset form is `0000 00 imm2 Rm` in the second halfword; Rm = sp or pc is unpredictable.
        let register_form = rn != 15 && !imm12_form && l >> 6 & 0x3f == 0;
        let rm_unsupported = register_form && matches!(l & 0xf, 13 | 15);
        if rt == 15 && load && size <= 1 && !rm_unsupported {
            // `pld`, `pldw`, `pli` and the unallocated hints beside them: no architectural effect, never fault.
            return Ok(pc.wrapping_add(4));
        }
        if rt == 15 && (!load || size != 2) {
            return Err(unimplemented); // a preload hint (or an unpredictable store), decided before any access
        }
        let l32 = u32::from(l);
        let base = if rn == 15 {
            pc.wrapping_add(4) & !3
        } else {
            self.r[rn]
        };
        // (address, new base if written back)
        let (address, writeback) = if rn == 15 && load {
            // Literal: U is bit 7 of the first halfword.
            let imm12 = l32 & 0xfff;
            (
                if imm12_form {
                    base.wrapping_add(imm12)
                } else {
                    base.wrapping_sub(imm12)
                },
                None,
            )
        } else if rn == 15 {
            return Err(unimplemented);
        } else if imm12_form {
            (base.wrapping_add(l32 & 0xfff), None)
        } else if l >> 11 & 1 != 0 {
            let (p, u, w) = (l >> 10 & 1 != 0, l >> 9 & 1 != 0, l >> 8 & 1 != 0);
            if !w && (u || !p) {
                return Err(unimplemented); // unprivileged form, or another instruction
            }
            let offset = if u {
                base.wrapping_add(l32 & 0xff)
            } else {
                base.wrapping_sub(l32 & 0xff)
            };
            (if p { offset } else { base }, w.then_some(offset))
        } else if l >> 6 & 0x1f == 0 {
            let rm = usize::from(l & 0xf);
            if rm == 15 || rm == 13 {
                return Err(unimplemented);
            }
            (base.wrapping_add(self.r[rm] << (l >> 4 & 3)), None)
        } else {
            return Err(unimplemented);
        };
        if load {
            let value = match (size, signed) {
                (0, false) => memory.read_u8(address).map(u32::from),
                (0, true) => memory.read_u8(address).map(|v| v as i8 as i32 as u32),
                (1, false) => memory.read_u16(address).map(u32::from),
                (1, true) => memory.read_u16(address).map(|v| v as i16 as i32 as u32),
                _ => memory.read_u32(address),
            }
            .map_err(|_| Error::Access { pc, address })?;
            if let Some(b) = writeback {
                self.r[rn] = b;
            }
            if rt == 15 {
                self.thumb = value & 1 != 0;
                return Ok(value & !1);
            }
            self.r[rt] = value;
        } else {
            let value = self.r[rt];
            match size {
                0 => memory.write_u8(address, value as u8),
                1 => memory.write_u16(address, value as u16),
                _ => memory.write_u32(address, value),
            }
            .map_err(|_| Error::Access { pc, address })?;
            if let Some(b) = writeback {
                self.r[rn] = b;
            }
        }
        Ok(pc.wrapping_add(4))
    }

    /// Branches with a 32-bit encoding (`l` has bit 15 set): `b.w`, conditional `b.w`, `bl`, `blx`. `None` when the
    /// encoding is something else (hints, `msr`, `udf`, ...).
    fn branch32(&mut self, h: u16, l: u16, pc: u32) -> Option<u32> {
        let (h32, l32) = (u32::from(h), u32::from(l));
        let (s, j1, j2) = (h32 >> 10 & 1, l32 >> 13 & 1, l32 >> 11 & 1);
        let sign = |value: u32, bits: u32| ((value << (32 - bits)) as i32 >> (32 - bits)) as u32;
        let base = pc.wrapping_add(4);
        match (l >> 14 & 1, l >> 12 & 1) {
            // b<cond>.w
            (0, 0) => {
                let cond = h >> 6 & 0xf;
                if cond >= 0xe {
                    return None;
                }
                let offset = sign(
                    s << 20 | j2 << 19 | j1 << 18 | (h32 & 0x3f) << 12 | (l32 & 0x7ff) << 1,
                    21,
                );
                Some(if self.condition(cond) {
                    base.wrapping_add(offset)
                } else {
                    base
                })
            }
            // b.w, bl, blx
            (link, thumb) => {
                let (i1, i2) = (1 ^ (j1 ^ s), 1 ^ (j2 ^ s));
                let low = if link == 1 && thumb == 0 {
                    (l32 & 0x7fe) << 1
                } else {
                    (l32 & 0x7ff) << 1
                };
                let offset = sign(
                    s << 24 | i1 << 23 | i2 << 22 | (h32 & 0x3ff) << 12 | low,
                    25,
                );
                // `blx` needs bit 0 of the second halfword clear; refuse before anything is written.
                if link == 1 && thumb == 0 && l32 & 1 != 0 {
                    return None;
                }
                if link == 1 {
                    self.r[14] = base | 1;
                }
                if thumb == 1 || link == 0 {
                    return Some(base.wrapping_add(offset));
                }
                self.thumb = false;
                Some((base & !3).wrapping_add(offset))
            }
        }
    }

    fn alu(&mut self, op: u16, rd: usize, rm: usize) {
        let (a, b) = (self.r[rd], self.r[rm]);
        match op >> 6 & 0xf {
            0x0 => self.logic(rd, a & b),
            0x1 => self.logic(rd, a ^ b),
            kind @ (0x2 | 0x3 | 0x4 | 0x7) => {
                let kind = match kind {
                    0x2 => 0,
                    0x3 => 1,
                    0x4 => 2,
                    _ => 3,
                };
                let (v, c) = shift(kind, a, b & 0xff, self.c);
                self.c = c;
                self.logic(rd, v);
            }
            0x5 => self.r[rd] = self.set_flags(add_with_carry(a, b, self.c)),
            0x6 => self.r[rd] = self.set_flags(add_with_carry(a, !b, self.c)),
            0x8 => self.set_nz(a & b),
            0x9 => self.r[rd] = self.set_flags(add_with_carry(!b, 0, true)),
            0xa => {
                self.set_flags(add_with_carry(a, !b, true));
            }
            0xb => {
                self.set_flags(add_with_carry(a, b, false));
            }
            0xc => self.logic(rd, a | b),
            0xd => self.logic(rd, a.wrapping_mul(b)),
            0xe => self.logic(rd, a & !b),
            _ => self.logic(rd, !b),
        }
    }

    /// Writes `v` and sets N and Z (C and V unchanged beyond what the caller set).
    fn logic(&mut self, rd: usize, v: u32) {
        self.set_nz(v);
        self.r[rd] = v;
    }
}
