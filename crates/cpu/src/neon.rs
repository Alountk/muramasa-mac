//! NEON (Advanced SIMD) data processing, written from the ARM Architecture Reference Manual (ARMv7-A, section
//! A7.4). Registers are the same 64 words as VFP's: `Dn` is words `2n` and `2n + 1`, `Qn` is `D(2n)` and `D(2n+1)`.
//! Only the forms listed in [`Cpu::neon_data`] exist; anything else is reported as not implemented.

use crate::{Cpu, Error};
use loader::Memory;

impl Cpu {
    /// Doubleword register `n` (0..32) as a 64-bit value.
    pub(crate) fn dreg(&self, n: usize) -> u64 {
        u64::from(self.s[2 * n]) | u64::from(self.s[2 * n + 1]) << 32
    }

    pub(crate) fn set_dreg(&mut self, n: usize, v: u64) {
        self.s[2 * n] = v as u32;
        self.s[2 * n + 1] = (v >> 32) as u32;
    }

    /// `n` doublewords starting at `first` as 128-bit value (`n` is 1 or 2).
    fn vreg(&self, first: usize, quad: bool) -> u128 {
        let lo = u128::from(self.dreg(first));
        if quad {
            lo | u128::from(self.dreg(first + 1)) << 64
        } else {
            lo
        }
    }

    fn set_vreg(&mut self, first: usize, quad: bool, v: u128) {
        self.set_dreg(first, v as u64);
        if quad {
            self.set_dreg(first + 1, (v >> 64) as u64);
        }
    }

    /// Executes the NEON data-processing instruction whose halfwords are `h` and `l` (`h` is `0xef..` or `0xff..`).
    /// Returns the next pc, or `None` for a form that is not implemented or is unpredictable (nothing changed).
    ///
    /// Implemented: `vext`, the bitwise three-register operations, and in the three-register group integer `vadd`, `vsub`,
    /// `vtst`, `vceq`, `vmla`, `vmls`, `vmul`, `vcgt`, `vcge`, `vmax`, `vmin` and single-precision `vadd`, `vsub`, `vabd`,
    /// `vmla`, `vmls`, `vmul`, `vceq`, `vcge`, `vcgt`, `vmax`, `vmin`.
    pub(crate) fn neon_data(&mut self, h: u16, l: u16) -> Option<u32> {
        let next = self.r[15].wrapping_add(4);
        let (u, a, b, c) = (h >> 12 & 1, h >> 3 & 0x1f, l >> 8 & 0xf, l >> 4 & 0xf);
        let d = usize::from(h >> 6 & 1);
        let (vn, vd, vm) = (
            usize::from(h & 0xf),
            usize::from(l >> 12),
            usize::from(l & 0xf),
        );
        let (n, m) = (usize::from(l >> 7 & 1), usize::from(l >> 5 & 1));
        let quad = l >> 6 & 1 != 0;
        let (rd, rn, rm) = (d << 4 | vd, n << 4 | vn, m << 4 | vm);
        let _ = (u, b);
        if a & 0b10110 == 0b10110 && c & 1 == 0 && u == 0 {
            // vext.8 Vd, Vn, Vm, #imm4: bytes imm .. imm + width of Vm:Vn.
            let imm = u32::from(b);
            if !quad && imm > 7 || quad && (rd & 1 != 0 || rn & 1 != 0 || rm & 1 != 0) {
                return None;
            }
            let bytes = if quad { 16 } else { 8 };
            let low = self.vreg(rn, quad);
            let high = self.vreg(rm, quad);
            let shifted = if imm == 0 {
                low
            } else {
                low >> (imm * 8) | high << (bytes * 8 - imm * 8)
            };
            let mask = if quad {
                u128::MAX
            } else {
                u128::from(u64::MAX)
            };
            self.set_vreg(rd, quad, shifted & mask);
            return Some(next);
        }
        if a & 0b10000 == 0 && b == 1 && c & 1 == 1 {
            // Bitwise operations on three registers: vand, vbic, vorr, vorn (U = 0); veor, vbsl, vbit, vbif (U = 1).
            if quad && (rd & 1 != 0 || rn & 1 != 0 || rm & 1 != 0) {
                return None;
            }
            let size = h >> 4 & 3;
            let (x, y, dst) = (
                self.vreg(rn, quad),
                self.vreg(rm, quad),
                self.vreg(rd, quad),
            );
            let result = match (u, size) {
                (0, 0) => x & y,
                (0, 1) => x & !y,
                (0, 2) => x | y,
                (0, _) => x | !y,
                (_, 0) => x ^ y,
                // vbsl: the destination selects between Vn and Vm; vbit inserts Vn where Vm is set; vbif where clear.
                (_, 1) => dst & x | !dst & y,
                (_, 2) => dst & !y | x & y,
                (_, _) => dst & y | x & !y,
            };
            self.set_vreg(rd, quad, result);
            return Some(next);
        }
        if a & 0b10111 == 0b10000 && c & 0b1001 == 1 {
            return self.neon_modified_immediate(h, l);
        }
        if a & 0b10000 != 0 && a & 0b10110 != 0b10110 && c & 0b0101 == 0b0100 {
            return self.neon_by_scalar(h, l);
        }
        if a & 0b10000 != 0 && (a & 0b00111 != 0 || l >> 7 & 1 == 1) && c & 1 == 1 {
            return self.neon_shift_immediate(h, l);
        }
        if a & 0b10110 == 0b10110 && b == 12 && c & 0b1001 == 0 && u == 1 {
            // vdup.<size> Vd, Dm[x]: one lane of Dm in every lane of Dd or Qd.
            let imm4 = h & 0xf;
            let (bits, index) = if imm4 & 1 == 1 {
                (8u32, u32::from(imm4 >> 1))
            } else if imm4 & 3 == 2 {
                (16, u32::from(imm4 >> 2))
            } else if imm4 & 7 == 4 {
                (32, u32::from(imm4 >> 3))
            } else {
                return None;
            };
            if quad && rd & 1 != 0 {
                return None;
            }
            let lane_mask = (1u64 << bits) - 1;
            let element = u128::from(self.dreg(rm) >> (index * bits) & lane_mask);
            let mut value = 0u128;
            for i in 0..128 / bits {
                value |= element << (i * bits);
            }
            let width_mask = if quad {
                u128::MAX
            } else {
                u128::from(u64::MAX)
            };
            self.set_vreg(rd, quad, value & width_mask);
            return Some(next);
        }
        if a & 0b10110 == 0b10110 && c & 1 == 0 && u == 1 && l >> 11 & 1 == 0 {
            return self.neon_two_misc(h, l);
        }
        if a & 0b10000 == 0 && !matches!(b, 1) {
            return self.neon_three_same(h, l, (u, b, c));
        }
        None
    }

    /// Three registers of the same length, the arithmetic, comparison and floating-point operations.
    fn neon_three_same(&mut self, h: u16, l: u16, (u, b, c): (u16, u16, u16)) -> Option<u32> {
        let next = self.r[15].wrapping_add(4);
        let (d, n, m) = (h >> 6 & 1, l >> 7 & 1, l >> 5 & 1);
        let quad = l >> 6 & 1 != 0;
        let rd = usize::from(d) << 4 | usize::from(l >> 12);
        let rn = usize::from(n) << 4 | usize::from(h & 0xf);
        let rm = usize::from(m) << 4 | usize::from(l & 0xf);
        if quad && (rd & 1 != 0 || rn & 1 != 0 || rm & 1 != 0) {
            return None;
        }
        let size = h >> 4 & 3;
        let (x, y, acc) = (
            self.vreg(rn, quad),
            self.vreg(rm, quad),
            self.vreg(rd, quad),
        );
        let bits = 8u32 << size;
        // Only the integer add/subtract (and their 64-bit forms) accept size 3; the other integer groups are UNDEFINED.
        if size == 3 && matches!((b, c & 1), (3 | 6 | 9, _) | (8, 1)) {
            return None;
        }
        let result = match (b, c & 1) {
            // vadd / vsub
            (8, 0) => lanes(x, y, bits, quad, |a, b| {
                if u == 0 {
                    a.wrapping_add(b)
                } else {
                    a.wrapping_sub(b)
                }
            }),
            // vtst / vceq
            (8, 1) => lanes(x, y, bits, quad, |a, b| {
                let hit = if u == 0 { a & b != 0 } else { a == b };
                if hit {
                    u64::MAX
                } else {
                    0
                }
            }),
            // vmla / vmls (integer)
            (9, 0) => {
                let product = lanes(x, y, bits, quad, u64::wrapping_mul);
                lanes(acc, product, bits, quad, |a, b| {
                    if u == 0 {
                        a.wrapping_add(b)
                    } else {
                        a.wrapping_sub(b)
                    }
                })
            }
            // vmul (integer; the polynomial form, U = 1, is not implemented)
            (9, 1) if u == 0 => lanes(x, y, bits, quad, u64::wrapping_mul),
            // vcgt / vcge (signed for U = 0, unsigned for U = 1)
            (3, _) => lanes_signed(x, y, bits, quad, u == 0, |a, b| {
                let hit = if c & 1 == 0 { a > b } else { a >= b };
                if hit {
                    u64::MAX
                } else {
                    0
                }
            }),
            // vmax / vmin
            (6, _) => lanes_signed(x, y, bits, quad, u == 0, |a, b| {
                let pick = if c & 1 == 0 { a.max(b) } else { a.min(b) };
                pick as u64
            }),
            // Floating point, single precision only (size bit 0 must be clear).
            (13..=15, _) if size & 1 == 0 => {
                let (lhs, rhs) = (f32_lanes(x), f32_lanes(y));
                let accum = f32_lanes(acc);
                let sub = size >> 1 & 1 != 0;
                if u == 1 && c & 1 == 0 && (b == 13 && !sub || b == 15) {
                    // vpadd.f32, vpmax.f32, vpmin.f32: operate on adjacent pairs of Vn, then of Vm (doublewords only).
                    if quad {
                        return None;
                    }
                    let pair = |p: f32, q: f32| match (b, sub) {
                        (13, _) => std_bits(p + q),
                        (_, false) => fmax(p, q),
                        (_, true) => fmin(p, q),
                    };
                    let out = [pair(lhs[0], lhs[1]), pair(rhs[0], rhs[1]), 0, 0];
                    self.set_vreg(rd, false, from_f32_lanes(out, false));
                    return Some(next);
                }
                let mut out = [0u32; 4];
                let count = if quad { 4 } else { 2 };
                for i in 0..count {
                    let (p, q, r) = (lhs[i], rhs[i], accum[i]);
                    let bits_of = std_bits;
                    out[i] = match (b, c & 1, u) {
                        (13, 0, 0) => bits_of(if sub { p - q } else { p + q }),
                        (13, 0, 1) if sub => bits_of((p - q).abs()),
                        (13, 1, 0) => {
                            let product = mul(p, q);
                            bits_of(if sub { r - product } else { r + product })
                        }
                        (13, 1, 1) if !sub => bits_of(mul(p, q)),
                        (14, 0, 0) if !sub => mask(p == q),
                        (14, 0, 1) => mask(if sub { p > q } else { p >= q }),
                        (15, 1, 0) => {
                            // vrecps (size<1> = 0): 2 - p * q; vrsqrts: (3 - p * q) / 2; infinity times zero is exact.
                            let zero_inf =
                                p.is_infinite() && q == 0.0 || q.is_infinite() && p == 0.0;
                            if sub {
                                std_bits(if zero_inf {
                                    1.5
                                } else {
                                    (3.0 - mul(p, q)) / 2.0
                                })
                            } else {
                                std_bits(if zero_inf { 2.0 } else { 2.0 - mul(p, q) })
                            }
                        }
                        (15, 0, 0) => {
                            if sub {
                                fmin(p, q)
                            } else {
                                fmax(p, q)
                            }
                        }
                        _ => return None,
                    };
                }
                from_f32_lanes(out, quad)
            }
            _ => return None,
        };
        self.set_vreg(rd, quad, result);
        Some(next)
    }

    /// NEON `vld1`/`vst1` of a single element: to or from one lane, or (`vld1`) replicated to every lane of one or two
    /// doubleword registers. `vld2` .. `vld4` are not implemented. Returns the next pc.
    pub(crate) fn neon_load_store_lane(
        &mut self,
        memory: &mut Memory,
        h: u16,
        l: u16,
    ) -> Result<u32, Error> {
        let pc = self.r[15];
        let unimplemented = Error::Unimplemented { pc, opcode: h };
        let access = |address: u32| move |_| Error::Access { pc, address };
        let (rn, rm) = (usize::from(h & 0xf), usize::from(l & 0xf));
        let load = h >> 5 & 1 != 0;
        let d = usize::from(h >> 6 & 1) << 4 | usize::from(l >> 12);
        if rn == 15 || l >> 8 & 3 != 0 {
            return Err(unimplemented); // pc as the base, or vld2 .. vld4
        }
        let base = self.r[rn];
        let size_bytes;
        if l >> 10 & 3 == 3 {
            // vld1 to all lanes: size in bits 7:6, T (bit 5) selects one or two registers.
            let size = l >> 6 & 3;
            if !load || size == 3 || (size == 0 && l >> 4 & 1 != 0) {
                return Err(unimplemented);
            }
            let regs = if l >> 5 & 1 != 0 { 2 } else { 1 };
            if d + regs > 32 {
                return Err(unimplemented);
            }
            size_bytes = 1u32 << size;
            if l >> 4 & 1 == 1 && base & (size_bytes - 1) != 0 {
                return Err(Error::Access { pc, address: base }); // `:16` / `:32` on a misaligned address
            }
            let value = match size_bytes {
                1 => u64::from(memory.read_u8(base).map_err(access(base))?) * 0x0101_0101_0101_0101,
                2 => {
                    u64::from(memory.read_u16(base).map_err(access(base))?) * 0x0001_0001_0001_0001
                }
                _ => {
                    u64::from(memory.read_u32(base).map_err(access(base))?) * 0x0000_0001_0000_0001
                }
            };
            for k in 0..regs {
                self.set_dreg(d + k, value);
            }
        } else {
            let size = l >> 10 & 3;
            // index_align: where the lane is, and (for 16- and 32-bit) the alignment bits that must be zero or 'a'.
            let (index, ok) = match size {
                0 => (usize::from(l >> 5 & 7), l >> 4 & 1 == 0),
                1 => (usize::from(l >> 6 & 3), l >> 5 & 1 == 0),
                2 => (usize::from(l >> 7 & 1), matches!(l >> 4 & 7, 0 | 3)),
                _ => return Err(unimplemented),
            };
            if !ok {
                return Err(unimplemented);
            }
            size_bytes = 1u32 << size;
            // An explicit alignment (`:16`, `:32`) faults when the address is not aligned that much.
            let aligned = match size {
                1 => l >> 4 & 1 == 1,
                2 => l >> 4 & 3 == 3,
                _ => false,
            };
            if aligned && base & (size_bytes - 1) != 0 {
                return Err(Error::Access { pc, address: base });
            }
            let bits = 8 * size_bytes;
            let shift = (index as u32) * bits;
            let lane_mask = if bits == 64 {
                u64::MAX
            } else {
                (1u64 << bits) - 1
            };
            let current = self.dreg(d);
            if load {
                let v = match size_bytes {
                    1 => u64::from(memory.read_u8(base).map_err(access(base))?),
                    2 => u64::from(memory.read_u16(base).map_err(access(base))?),
                    _ => u64::from(memory.read_u32(base).map_err(access(base))?),
                };
                self.set_dreg(d, current & !(lane_mask << shift) | v << shift);
            } else {
                let v = current >> shift & lane_mask;
                match size_bytes {
                    1 => memory.write_u8(base, v as u8).map_err(access(base))?,
                    2 => memory.write_u16(base, v as u16).map_err(access(base))?,
                    _ => memory.write_u32(base, v as u32).map_err(access(base))?,
                }
            }
        }
        if rm != 15 {
            let step = if rm == 13 { size_bytes } else { self.r[rm] };
            self.r[rn] = base.wrapping_add(step);
        }
        Ok(pc.wrapping_add(4))
    }

    /// Two registers and a shift amount: `vshr`, `vsra`, `vsri`, `vshl`, `vsli`, `vshrn` and `vshll` (`vmovl` is
    /// `vshll` by zero). The rounding and saturating variants are not implemented.
    fn neon_shift_immediate(&mut self, h: u16, l: u16) -> Option<u32> {
        let next = self.r[15].wrapping_add(4);
        let u = h >> 12 & 1;
        let imm6 = u32::from(h & 0x3f);
        let (opcode, wide_l) = (l >> 8 & 0xf, l >> 7 & 1);
        let quad = l >> 6 & 1 != 0;
        let rd = usize::from(h >> 6 & 1) << 4 | usize::from(l >> 12);
        let rm = usize::from(l >> 5 & 1) << 4 | usize::from(l & 0xf);
        // Element size in bits, and the left and right shift amounts the immediate encodes.
        let (bits, left, right) = if wide_l == 1 {
            (64u32, imm6, 64 - imm6)
        } else if imm6 >> 3 == 1 {
            (8, imm6 - 8, 16 - imm6)
        } else if imm6 >> 4 == 1 {
            (16, imm6 - 16, 32 - imm6)
        } else if imm6 >> 5 == 1 {
            (32, imm6 - 32, 64 - imm6)
        } else {
            return None;
        };
        let signed = u == 0;
        let mask_of = |b: u32| if b == 64 { u64::MAX } else { (1u64 << b) - 1 };
        let extend = |raw: u64, b: u32| -> i64 { ((raw << (64 - b)) as i64) >> (64 - b) };
        match opcode {
            0 | 1 | 4 | 5 => {
                if quad && (rd & 1 != 0 || rm & 1 != 0) || (opcode == 4 && u == 0) {
                    return None;
                }
                let lane_mask = mask_of(bits);
                let (x, acc) = (self.vreg(rm, quad), self.vreg(rd, quad));
                let mut out = 0u128;
                for i in 0..(if quad { 128 } else { 64 }) / bits {
                    let raw = (x >> (i * bits)) as u64 & lane_mask;
                    let kept = (acc >> (i * bits)) as u64 & lane_mask;
                    let shifted_right = if signed {
                        (extend(raw, bits) >> right.min(63)) as u64
                    } else if right >= 64 {
                        0
                    } else {
                        raw >> right
                    };
                    let value = match opcode {
                        0 => shifted_right,
                        1 => kept.wrapping_add(shifted_right),
                        // vsri: the shifted-right Vm in the low bits, the top `right` bits of Vd kept.
                        4 => {
                            let low = if right >= 64 { 0 } else { raw >> right };
                            let keep = if right >= bits {
                                lane_mask
                            } else {
                                lane_mask & !(lane_mask >> right)
                            };
                            kept & keep | low
                        }
                        5 if u == 0 => raw << left,
                        _ => (raw << left) | kept & ((1u64 << left) - 1),
                    };
                    out |= u128::from(value & lane_mask) << (i * bits);
                }
                self.set_vreg(rd, quad, out);
                Some(next)
            }
            // vshrn: Qm to Dd, the lanes `bits` wide in the result and twice that in the source.
            8 if u == 0 && wide_l == 0 && !quad && rm & 1 == 0 => {
                let source = bits * 2;
                let x = self.vreg(rm, true);
                let mut out = 0u64;
                for i in 0..128 / source {
                    let v = (x >> (i * source)) as u64 & mask_of(source);
                    out |= ((v >> right) & mask_of(bits)) << (i * bits);
                }
                self.set_dreg(rd, out);
                Some(next)
            }
            // vshll / vmovl: Dm to Qd, the lanes twice as wide.
            10 if wide_l == 0 && !quad && rd & 1 == 0 => {
                let wide = bits * 2;
                let x = self.dreg(rm);
                let mut out = 0u128;
                for i in 0..64 / bits {
                    let raw = x >> (i * bits) & mask_of(bits);
                    let v = if signed {
                        extend(raw, bits) as u64
                    } else {
                        raw
                    };
                    out |= u128::from((v << left) & mask_of(wide)) << (i * wide);
                }
                self.set_vreg(rd, true, out);
                Some(next)
            }
            _ => None,
        }
    }

    /// Two registers and a scalar: `vmla`, `vmls` and `vmul` of a vector by one lane of a doubleword register
    /// (integer 16- and 32-bit, and `f32`). The long and saturating forms are not implemented.
    fn neon_by_scalar(&mut self, h: u16, l: u16) -> Option<u32> {
        let next = self.r[15].wrapping_add(4);
        let quad = h >> 12 & 1 != 0; // the Q bit sits where U does elsewhere
        let (size, opcode) = (h >> 4 & 3, l >> 8 & 0xf);
        let rd = usize::from(h >> 6 & 1) << 4 | usize::from(l >> 12);
        let rn = usize::from(l >> 7 & 1) << 4 | usize::from(h & 0xf);
        if quad && (rd & 1 != 0 || rn & 1 != 0) {
            return None;
        }
        let (scalar_reg, index) = match size {
            1 => (
                usize::from(l & 7),
                usize::from(l >> 5 & 1) << 1 | usize::from(l >> 3 & 1),
            ),
            2 => (usize::from(l & 0xf), usize::from(l >> 5 & 1)),
            _ => return None,
        };
        let float = opcode & 1 == 1;
        if float && size != 2 || !matches!(opcode, 0 | 1 | 4 | 5 | 8 | 9) {
            return None;
        }
        let bits = if size == 1 { 16 } else { 32 };
        let lane = self.dreg(scalar_reg) >> (index as u32 * bits) & ((1u64 << bits) - 1);
        let (x, acc) = (self.vreg(rn, quad), self.vreg(rd, quad));
        let result = if float {
            let scalar = fz(f32::from_bits(lane as u32));
            let (inputs, accum) = (f32_lanes(x), f32_lanes(acc));
            let mut out = [0u32; 4];
            for i in 0..(if quad { 4 } else { 2 }) {
                let product = mul(inputs[i], scalar);
                out[i] = match opcode >> 2 {
                    0 => std_bits(accum[i] + product),
                    1 => std_bits(accum[i] - product),
                    _ => std_bits(product),
                };
            }
            from_f32_lanes(out, quad)
        } else {
            let product = lanes(x, 0, bits, quad, |v, _| v.wrapping_mul(lane));
            match opcode >> 2 {
                0 => lanes(acc, product, bits, quad, u64::wrapping_add),
                1 => lanes(acc, product, bits, quad, u64::wrapping_sub),
                _ => product,
            }
        };
        self.set_vreg(rd, quad, result);
        Some(next)
    }

    /// One register and a modified immediate: `vmov`, `vmvn`, `vorr` and `vbic` with an immediate.
    fn neon_modified_immediate(&mut self, h: u16, l: u16) -> Option<u32> {
        let next = self.r[15].wrapping_add(4);
        let imm8 = u64::from(h >> 12 & 1) << 7 | u64::from(h & 7) << 4 | u64::from(l & 0xf);
        let (cmode, op) = (l >> 8 & 0xf, l >> 5 & 1);
        let quad = l >> 6 & 1 != 0;
        let rd = usize::from(h >> 6 & 1) << 4 | usize::from(l >> 12);
        if quad && rd & 1 != 0 {
            return None;
        }
        let rep32 = |v: u64| v | v << 32;
        let rep16 = |v: u64| rep32(v | v << 16);
        // The manual's AdvSIMDExpandImm.
        let imm = match cmode >> 1 {
            0 => rep32(imm8),
            1 => rep32(imm8 << 8),
            2 => rep32(imm8 << 16),
            3 => rep32(imm8 << 24),
            4 => rep16(imm8),
            5 => rep16(imm8 << 8),
            6 if cmode & 1 == 0 => rep32(imm8 << 8 | 0xff),
            6 => rep32(imm8 << 16 | 0xffff),
            _ if cmode & 1 == 0 && op == 0 => imm8 * 0x0101_0101_0101_0101,
            _ if cmode & 1 == 0 => (0..8).fold(0u64, |acc, i| {
                acc | if imm8 >> i & 1 != 0 {
                    0xffu64 << (8 * i)
                } else {
                    0
                }
            }),
            _ if op == 0 => {
                // vmov.f32: the 8-bit float, replicated.
                let sign = imm8 >> 7;
                let b6 = imm8 >> 6 & 1;
                let bits = sign << 31
                    | (b6 ^ 1) << 30
                    | (if b6 == 1 { 0x1f } else { 0 }) << 25
                    | (imm8 & 0x3f) << 19;
                rep32(bits)
            }
            _ => return None,
        };
        let value = u128::from(imm) | u128::from(imm) << 64;
        let width_mask = if quad {
            u128::MAX
        } else {
            u128::from(u64::MAX)
        };
        let old = self.vreg(rd, quad);
        let logic = cmode & 1 == 1 && cmode < 12;
        let result = match (logic, op) {
            (true, 0) => old | value,
            (true, _) => old & !value,
            (false, 0) => value,
            // op = 1 is `vmvn` except for cmode 1110, where it selects the 64-bit byte-mask form of `vmov`.
            (false, _) if cmode == 14 => value,
            (false, _) => !value,
        };
        self.set_vreg(rd, quad, result & width_mask);
        Some(next)
    }

    /// Two registers, miscellaneous: compare with zero, `vabs`, `vneg`, `vcvt` between f32 and 32-bit integers,
    /// `vrecpe.f32` and `vrsqrte.f32` so far.
    fn neon_two_misc(&mut self, h: u16, l: u16) -> Option<u32> {
        let next = self.r[15].wrapping_add(4);
        let (opc1, size, opc2) = (h & 3, h >> 2 & 3, l >> 7 & 0xf);
        let quad = l >> 6 & 1 != 0;
        let rd = usize::from(h >> 6 & 1) << 4 | usize::from(l >> 12);
        let rm = usize::from(l >> 5 & 1) << 4 | usize::from(l & 0xf);
        if quad && (rd & 1 != 0 || rm & 1 != 0) {
            return None;
        }
        if opc1 == 2 && opc2 <= 3 {
            // vswp (size 0 only), vtrn, vuzp, vzip: permutations of two registers.
            let swap = opc2 == 0;
            if swap && size != 0 || size == 3 || (!quad && size == 2 && opc2 >= 2) {
                return None;
            }
            let (a, b) = (self.vreg(rd, quad), self.vreg(rm, quad));
            if rd == rm {
                return None; // unpredictable
            }
            let bits = 8u32 << size;
            let count = (if quad { 128 } else { 64 }) / bits;
            let elem = |v: u128, i: u32| (v >> (i * bits)) & ((1u128 << bits) - 1);
            let put = |v: u128, i: u32, x: u128| v | x << (i * bits);
            let (mut na, mut nb) = (0u128, 0u128);
            match opc2 {
                0 => (na, nb) = (b, a),
                1 => {
                    // vtrn: odd elements of Vd swap with even elements of Vm.
                    for i in 0..count {
                        let (x, y) = (elem(a, i), elem(b, i));
                        if i & 1 == 0 {
                            na = put(na, i, x);
                            nb = put(nb, i, elem(a, i + 1));
                        } else {
                            na = put(na, i, elem(b, i - 1));
                            nb = put(nb, i, y);
                        }
                    }
                }
                2 => {
                    // vuzp: even-indexed elements of Vm:Vd go to Vd, odd-indexed to Vm.
                    for i in 0..count {
                        let (even, odd) = (2 * i, 2 * i + 1);
                        let pick = |k: u32| {
                            if k < count {
                                elem(a, k)
                            } else {
                                elem(b, k - count)
                            }
                        };
                        na = put(na, i, pick(even));
                        nb = put(nb, i, pick(odd));
                    }
                }
                _ => {
                    // vzip: interleave Vd and Vm; the first half of the result goes to Vd, the second to Vm.
                    for i in 0..count {
                        let k = 2 * i;
                        let pick = |k: u32| {
                            if k & 1 == 0 {
                                elem(a, k / 2)
                            } else {
                                elem(b, k / 2)
                            }
                        };
                        let (lo, hi) = (pick(k), pick(k + 1));
                        let put_pair = |v: u128, base: u32| put(put(v, base, lo), base + 1, hi);
                        if k < count {
                            na = put_pair(na, k);
                        } else {
                            nb = put_pair(nb, k - count);
                        }
                    }
                }
            }
            self.set_vreg(rd, quad, na);
            self.set_vreg(rm, quad, nb);
            return Some(next);
        }
        if opc1 == 3 && size == 2 && opc2 >> 2 == 3 {
            // vcvt between f32 and 32-bit integers, by `opc2 & 3`: 0 s32 to f32, 1 u32 to f32, 2 f32 to s32, 3 f32
            // to u32. The float-to-integer conversions round toward zero and saturate, and a NaN gives 0.
            let x = self.vreg(rm, quad);
            let mut out = [0u32; 4];
            for (i, slot) in out.iter_mut().enumerate().take(if quad { 4 } else { 2 }) {
                let raw = (x >> (32 * i)) as u32;
                *slot = match opc2 & 3 {
                    0 => (raw as i32 as f32).to_bits(),
                    1 => (raw as f32).to_bits(),
                    2 => f32::from_bits(raw) as i32 as u32,
                    _ => f32::from_bits(raw) as u32,
                };
            }
            self.set_vreg(rd, quad, from_f32_lanes(out, quad));
            return Some(next);
        }
        if opc1 == 1 && opc2 & 7 != 5 {
            // vcgt, vcge, vceq, vcle, vclt (against zero), vabs and vneg: integer lanes, or f32 when opc2<3> is set.
            let float = opc2 >> 3 & 1 != 0;
            if float && size != 2 || !float && size == 3 {
                return None;
            }
            let x = self.vreg(rm, quad);
            let bits = if float { 32 } else { 8u32 << size };
            let op = opc2 & 7;
            let result = if float {
                let mut out = [0u32; 4];
                for (slot, raw) in out
                    .iter_mut()
                    .zip([0, 32, 64, 96].map(|s| (x >> s) as u32))
                    .take(if quad { 4 } else { 2 })
                {
                    let v = fz(f32::from_bits(raw));
                    *slot = match op {
                        0 => mask(v > 0.0),
                        1 => mask(v >= 0.0),
                        2 => mask(v == 0.0),
                        3 => mask(v <= 0.0),
                        4 => mask(v < 0.0),
                        6 => raw & 0x7fff_ffff,
                        7 => raw ^ 0x8000_0000,
                        _ => return None,
                    };
                }
                from_f32_lanes(out, quad)
            } else {
                if op == 5 {
                    return None;
                }
                lanes_signed(x, 0, bits, quad, true, |a, _| match op {
                    0 => u64::MAX * u64::from(a > 0),
                    1 => u64::MAX * u64::from(a >= 0),
                    2 => u64::MAX * u64::from(a == 0),
                    3 => u64::MAX * u64::from(a <= 0),
                    4 => u64::MAX * u64::from(a < 0),
                    6 => a.unsigned_abs() as u64,
                    _ => (-a) as u64,
                })
            };
            self.set_vreg(rd, quad, result);
            return Some(next);
        }
        if opc1 == 3 && size == 2 && matches!(opc2, 0b1010 | 0b1011) {
            let estimate = if opc2 == 0b1010 {
                recip_estimate_f32
            } else {
                rsqrt_estimate_f32
            };
            let input = f32_lanes(self.vreg(rm, quad));
            let count = if quad { 4 } else { 2 };
            let mut out = [0u32; 4];
            for i in 0..count {
                out[i] = estimate(input[i].to_bits());
            }
            self.set_vreg(rd, quad, from_f32_lanes(out, quad));
            return Some(next);
        }
        None
    }
}

fn mask(hit: bool) -> u32 {
    if hit {
        u32::MAX
    } else {
        0
    }
}

/// NEON `vmax`/`vmin` on floats: a NaN operand gives the default NaN.
fn fmax(a: f32, b: f32) -> u32 {
    if a.is_nan() || b.is_nan() {
        DEFAULT_NAN
    } else if a == 0.0 && b == 0.0 {
        a.to_bits() & b.to_bits() // +0 wins over -0
    } else {
        (if a > b { a } else { b }).to_bits()
    }
}

fn fmin(a: f32, b: f32) -> u32 {
    if a.is_nan() || b.is_nan() {
        DEFAULT_NAN
    } else if a == 0.0 && b == 0.0 {
        a.to_bits() | b.to_bits() // -0 wins over +0
    } else {
        (if a < b { a } else { b }).to_bits()
    }
}

/// The four single-precision lanes of `v` with denormal inputs flushed to zero: Advanced SIMD always runs with the
/// standard FPSCR value (FZ = 1, DN = 1, round to nearest), whatever the guest put in FPSCR.
fn f32_lanes(v: u128) -> [f32; 4] {
    [0, 32, 64, 96].map(|s| fz(f32::from_bits((v >> s) as u32)))
}

/// Flushes a denormal to a zero of the same sign.
fn fz(v: f32) -> f32 {
    if v.is_subnormal() {
        f32::from_bits(v.to_bits() & 0x8000_0000)
    } else {
        v
    }
}

/// A product under the standard FPSCR value: flush-to-zero looks at the exact result, before rounding (the manual's
/// `FPRoundBase`), so a product just below the smallest normal that would round up to it is still a zero. The
/// product of two singles is exact as a double.
fn mul(p: f32, q: f32) -> f32 {
    let exact = f64::from(p) * f64::from(q);
    if exact != 0.0 && exact.abs() < f64::from(f32::MIN_POSITIVE) {
        if exact < 0.0 {
            -0.0
        } else {
            0.0
        }
    } else {
        fz(p * q)
    }
}

/// The bits of a result under the standard FPSCR value: denormals flushed, any NaN the default NaN.
fn std_bits(v: f32) -> u32 {
    if v.is_nan() {
        DEFAULT_NAN
    } else {
        fz(v).to_bits()
    }
}

fn from_f32_lanes(bits: [u32; 4], quad: bool) -> u128 {
    let count = if quad { 4 } else { 2 };
    bits.iter()
        .take(count)
        .enumerate()
        .fold(0, |acc, (i, &w)| acc | u128::from(w) << (32 * i))
}

/// Applies `f` to each pair of `bits`-wide lanes (zero-extended); results are truncated back to the lane width.
fn lanes(x: u128, y: u128, bits: u32, quad: bool, f: impl Fn(u64, u64) -> u64) -> u128 {
    let count = (if quad { 128 } else { 64 }) / bits;
    let lane_mask = if bits == 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    };
    (0..count).fold(0u128, |acc, i| {
        let shift = i * bits;
        let (a, b) = (
            (x >> shift) as u64 & lane_mask,
            (y >> shift) as u64 & lane_mask,
        );
        acc | u128::from(f(a, b) & lane_mask) << shift
    })
}

/// Like [`lanes`] but the lanes are sign-extended when `signed` (for comparisons and maxima).
fn lanes_signed(
    x: u128,
    y: u128,
    bits: u32,
    quad: bool,
    signed: bool,
    f: impl Fn(i128, i128) -> u64,
) -> u128 {
    let count = (if quad { 128 } else { 64 }) / bits;
    let lane_mask = if bits == 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    };
    (0..count).fold(0u128, |acc, i| {
        let shift = i * bits;
        let widen = |v: u128| {
            let raw = (v >> shift) as u64 & lane_mask;
            if signed {
                i128::from((raw << (64 - bits)) as i64 >> (64 - bits))
            } else {
                i128::from(raw)
            }
        };
        acc | u128::from(f(widen(x), widen(y)) & lane_mask) << shift
    })
}

/// The manual's `RecipEstimate`: 9-bit input in 256..511, result in 256..511.
fn recip_estimate(input: u32) -> u32 {
    let a = input * 2 + 1;
    let b = (1 << 19) / a;
    b.div_ceil(2)
}

/// The manual's `RecipSqrtEstimate`: 9-bit input in 128..511, result in 256..511.
fn rsqrt_estimate(input: u32) -> u32 {
    let a = if input < 256 {
        input * 2 + 1
    } else {
        ((input >> 1 << 1) + 1) * 2
    };
    let mut b = 512u64;
    while u64::from(a) * (b + 1) * (b + 1) < 1 << 28 {
        b += 1;
    }
    b.div_ceil(2) as u32
}

const DEFAULT_NAN: u32 = 0x7fc0_0000;

/// `FPRecipEstimate` for a single, bits in and out. Denormal inputs are flushed by the caller (Advanced SIMD runs
/// with FZ = 1), so a denormal never reaches it here.
fn recip_estimate_f32(bits: u32) -> u32 {
    let (sign, exp, frac) = (
        bits & 0x8000_0000,
        (bits >> 23 & 0xff) as i32,
        bits & 0x7f_ffff,
    );
    if exp == 0xff {
        return if frac != 0 { bits | 0x40_0000 } else { sign };
    }
    if exp == 0 && frac == 0 {
        return sign | 0x7f80_0000;
    }
    if exp == 0 && frac >> 22 == 0 {
        return sign | 0x7f80_0000; // too small: overflows to infinity
    }
    // Denormals are normalised first so the top fraction bit is the leading one.
    let (exp, frac) = if exp == 0 {
        if frac >> 21 & 1 == 0 {
            (-1, (frac & 0x1f_ffff) << 2)
        } else {
            (0, (frac & 0x3f_ffff) << 1)
        }
    } else {
        (exp, frac)
    };
    let scaled = 0x100 | frac >> 15;
    let mut result_exp = 253 - exp;
    let estimate = recip_estimate(scaled);
    let mut fraction = (estimate & 0xff) << 15;
    if result_exp == 0 {
        fraction = 0x40_0000 | fraction >> 1;
    } else if result_exp == -1 {
        fraction = 0x20_0000 | fraction >> 2;
        result_exp = 0;
    }
    sign | (result_exp as u32) << 23 | fraction
}

/// `FPRSqrtEstimate` for a single.
fn rsqrt_estimate_f32(bits: u32) -> u32 {
    let (sign, exp, frac) = (
        bits & 0x8000_0000,
        (bits >> 23 & 0xff) as i32,
        bits & 0x7f_ffff,
    );
    if exp == 0xff && frac != 0 {
        return bits | 0x40_0000;
    }
    if exp == 0 && frac == 0 {
        return sign | 0x7f80_0000;
    }
    if sign != 0 {
        return DEFAULT_NAN;
    }
    if exp == 0xff {
        return 0;
    }
    let (exp, frac) = if exp == 0 {
        // Normalise a denormal.
        let shift = frac.leading_zeros() - 8;
        (1 - shift as i32, (frac << shift) & 0x7f_ffff)
    } else {
        (exp, frac)
    };
    let scaled = if exp & 1 == 0 {
        0x100 | frac >> 15
    } else {
        0x80 | frac >> 16
    };
    let result_exp = (380 - exp) / 2;
    let estimate = rsqrt_estimate(scaled);
    (result_exp as u32) << 23 | (estimate & 0xff) << 15
}
