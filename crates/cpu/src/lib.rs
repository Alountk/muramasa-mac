//! Interpreter for the game's 32-bit ARM code, written from the public ARM Architecture Reference Manual (ARMv7-A).
//! Thumb state only so far, and only the 16-bit data-processing and branch-exchange forms listed in [`Cpu::step`];
//! everything else stops with [`Error::Unimplemented`] rather than guessing.
//!
//! Not modelled yet: the IT block (flag setting inside one differs), ARM state, 32-bit Thumb-2, `svc`, VFP and NEON.
//! Loads and stores of one word or halfword may be unaligned (as with `SCTLR.A` clear); `ldm`/`stm`/`push`/`pop`
//! are not checked for alignment either.

use loader::Memory;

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
        let pc = self.r[15];
        let unimplemented = |opcode| Error::Unimplemented { pc, opcode };
        let access = |address: u32| move |_| Error::Access { pc, address };
        if !self.thumb {
            return Err(unimplemented(0));
        }
        let op = memory.read_u16(pc).map_err(Error::Fetch)?;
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
