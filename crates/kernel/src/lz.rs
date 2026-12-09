//! A native version of the decompression routine the game itself contains (at `0x81269bf0`), which the interpreter
//! spent about three quarters of its time in whenever the game loaded something.
//!
//! The routine decodes in place, backwards: it reads a bit stream from the end of its input and writes the output
//! from its end down to its start. A symbol is a flag bit followed by either a byte (flag 0) or a copy (flag 1): a
//! 13-bit distance and a length coded in a 2-bit, a 3-bit, a 5-bit and then a chain of 8-bit fields (a field of all
//! ones asks for the next). The input is read a byte at a time into a bit accumulator while fewer than 25 bits are
//! left.
//!
//! The replacement is the routine's instructions translated one for one, so that registers, memory and the cost on
//! the virtual clock are what the interpreted run would give:
//! - it is used only when the guest's code at the routine is, byte for byte, the code it was written from
//!   (`CODE_HASH`); any other build of the game keeps interpreting it;
//! - a call is replaced from its first instruction (the frame the routine builds on the stack is built here) and
//!   continues, symbol by symbol, as far as what is left of the thread's time slice allows; it then leaves the CPU
//!   at the second instruction of the decoding loop, where the interpreter would be after a symbol, with the state
//!   in the frame and the registers the loop reads;
//! - a symbol is decoded from reads alone and checked before anything is written: one that would touch memory that
//!   is not mapped, the routine's own code or its stack frame is left, with nothing done, to the interpreter, which
//!   faults or smears exactly as it would have.
//!
//! The instruction counts of each path were read off the code and are checked by the tests against the interpreter.

use crate::System;
use cpu::Cpu;

/// Where the routine starts.
pub(crate) const ENTRY: u32 = 0x8126_9bf0;
/// The end of the routine's code (the `pop` that returns, `0x81269e3c`, is the last instruction).
const END: u32 = 0x8126_9e40;
/// The second instruction of the decoding loop: the interpreter is here after each symbol, with the output position
/// in `r2`, and a run cut short by the end of a time slice leaves the CPU here.
pub(crate) const RESUME: u32 = 0x8126_9c20;
/// The first instruction of the decoding loop, which loads the output position into `r2`.
const HEAD: u32 = 0x8126_9c1e;
/// FNV-1a (64 bits) of the routine's 592 bytes in the build the replacement was written from.
const CODE_HASH: u64 = 0xe9b9_ac15_edda_5252;
/// The table the routine indexes by the number of bits it holds: entry `n` is the flag bit, `1 << (n - 1)`.
const MASKS: u32 = 0x8142_a460;
/// The frame the routine builds: 0x1c bytes of locals and the seven registers it saves.
const FRAME: u32 = 0x1c + 28;

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// A logical shift right by a register: only its low byte counts, and 32 or more gives zero.
fn lsr(x: u32, by: u32) -> u32 {
    let by = by & 0xff;
    if by >= 32 {
        0
    } else {
        x >> by
    }
}

/// Where the decoder is between two symbols.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stream {
    /// The output position: the next byte is written just below it.
    cur: u32,
    /// The input position: the next byte read is the one just below it.
    src: u32,
    /// How many bits of `acc` are valid.
    bits: i32,
    acc: u32,
}

/// What a symbol does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Symbol {
    /// One byte, stored below the output position.
    Literal(u8),
    /// `len` bytes copied from just below `from` to just below the output position, one at a time, last first.
    Copy { from: u32, len: u32 },
    /// The routine gives up (the output would catch up with the input): it returns zero.
    Fail,
}

/// A symbol decoded but not applied.
struct Decoded {
    symbol: Symbol,
    after: Stream,
    /// Instructions the interpreter runs from the start of the symbol to the next symbol or the end.
    cost: u64,
}

/// Instructions of the unrolled copy of 3 to 7 bytes, from the jump to the next symbol's loop test.
const SHORT_COPY: [u64; 5] = [8, 11, 13, 15, 17];

impl System {
    /// Whether the guest's code at the routine is exactly the code the replacement was written from.
    pub(crate) fn decompressor_matches(&self) -> bool {
        self.memory
            .read(ENTRY, (END - ENTRY) as usize)
            .is_ok_and(|code| fnv1a(code) == CODE_HASH)
    }

    /// Decodes the symbol at `s` from reads alone. `None` when a read cannot be done, or when the symbol already costs
    /// more than `limit` instructions (a long chain of all-ones fields is not scanned to its end): the interpreter
    /// takes over.
    fn decode_symbol(
        &self,
        s: Stream,
        a_flag: u32,
        zero: u32,
        first: bool,
        limit: u64,
    ) -> Option<Decoded> {
        let mut cost: u64 = if first { 5 } else { 4 };
        let (mut src, mut bits, mut acc) = (s.src, s.bits, s.acc);
        if bits <= 0x18 {
            loop {
                src = src.wrapping_sub(1);
                let byte = self.memory.read_u8(src).ok()?;
                bits += 8;
                acc = (acc << 8) | u32::from(byte);
                cost += 6;
                if bits > 0x18 {
                    break;
                }
                if cost > limit {
                    return None;
                }
            }
        }
        cost += 8;
        let mask = self
            .memory
            .read_u32(MASKS.wrapping_add((bits as u32).wrapping_mul(4)))
            .ok()?;
        let cur = s.cur;
        if acc & mask == 0 {
            // A literal: the flag bit and eight bits of data.
            cost += 3;
            if a_flag == 1 {
                cost += 3;
                if cur.wrapping_sub(1) < src {
                    return Some(Decoded {
                        symbol: Symbol::Fail,
                        after: Stream {
                            src,
                            bits,
                            acc,
                            ..s
                        },
                        cost: cost + 8,
                    });
                }
            }
            let byte = lsr(acc, (bits - 9) as u32) as u8;
            return Some(Decoded {
                symbol: Symbol::Literal(byte),
                after: Stream {
                    cur: cur.wrapping_sub(1),
                    src,
                    bits: bits - 9,
                    acc,
                },
                cost: cost + 6 + 4,
            });
        }
        // A copy: a 13-bit distance, then the length.
        cost += 11;
        let n = bits as u32;
        let offset = lsr(acc, n.wrapping_sub(14)) & 0x1fff;
        let code = lsr(acc, n.wrapping_sub(16)) & 3;
        let mut left = n.wrapping_sub(16);
        let (mut base, mut field) = (zero, code);
        let (mut src, mut acc) = (src, acc);
        if code == 3 {
            cost += 6;
            left = n.wrapping_sub(19);
            let code = lsr(acc, left) & 7;
            (base, field) = (3, code);
            if code == 7 {
                cost += 6;
                left = n.wrapping_sub(24);
                let code = lsr(acc, left) & 0x1f;
                (base, field) = (10, code);
                if code == 0x1f {
                    // A byte more, then 8-bit fields for as long as they are all ones.
                    cost += 12;
                    let byte = self.memory.read_u8(src.wrapping_sub(1)).ok()?;
                    let grown = (acc << 8) | u32::from(byte);
                    acc = grown;
                    src = src.wrapping_sub(1);
                    let found = lsr(grown, left) & 0xff;
                    (base, field) = (0x29, found);
                    if found == 0xff {
                        base = 0x128;
                        cost += 11;
                        let mut shifted = grown << 8;
                        let mut at = src.wrapping_sub(1);
                        loop {
                            let byte = self.memory.read_u8(at).ok()?;
                            let word = u32::from(byte) | shifted;
                            let found = lsr(word, left) & 0xff;
                            if found != 0xff {
                                cost += 2;
                                (acc, src, field) = (word, at, found);
                                break;
                            }
                            base = base.wrapping_add(0xff);
                            cost += 12;
                            if cost > limit {
                                return None;
                            }
                            shifted = word << 8;
                            at = at.wrapping_sub(1);
                        }
                    }
                }
            }
        }
        let extra = base.wrapping_add(field);
        let len = extra.wrapping_add(3);
        cost += 5;
        if a_flag == 1 {
            cost += 3;
            if cur.wrapping_sub(len) < src {
                return Some(Decoded {
                    symbol: Symbol::Fail,
                    after: Stream {
                        cur,
                        src,
                        bits: left as i32,
                        acc,
                    },
                    cost: cost + 7,
                });
            }
        }
        cost += 5;
        let from = cur.wrapping_add(offset).wrapping_add(3);
        let mut new_cur = cur;
        if extra > 4 {
            cost += 4;
            // `from - len` not below `from`: nothing is copied (a length that wraps).
            if from > from.wrapping_sub(len) {
                cost += 4 * u64::from(len) + 1;
                new_cur = cur.wrapping_sub(len);
            }
        } else {
            cost += 2 + SHORT_COPY[extra as usize];
            new_cur = cur.wrapping_sub(len);
        }
        Some(Decoded {
            symbol: Symbol::Copy {
                from,
                len: if new_cur == cur { 0 } else { len },
            },
            after: Stream {
                cur: new_cur,
                src,
                bits: left as i32,
                acc,
            },
            cost: cost + 4,
        })
    }
}

/// Whether a frame at `frame` would overlap the routine's code.
fn overlaps_code(frame: u32) -> bool {
    u64::from(frame) < u64::from(END) && u64::from(ENTRY) < u64::from(frame) + u64::from(FRAME)
}

impl System {
    /// Applies a decoded symbol's effect on memory, `None` (and nothing written) when it cannot be done natively: a
    /// range that is not mapped, or one that reaches the routine's own code or its stack frame.
    /// Whether `len` bytes from `lo` overlap the live frame, whose words the native run holds outside guest memory.
    fn touches_frame(&self, lo: u32, len: u32, frame: u32) -> bool {
        let (f, e) = (u64::from(frame), u64::from(frame) + u64::from(FRAME));
        u64::from(lo) < e && f < u64::from(lo) + u64::from(len)
    }

    fn apply_symbol(&mut self, symbol: Symbol, cur: u32, frame: u32) -> Option<()> {
        let hits = |lo: u32, len: u32| {
            let end = u64::from(lo) + u64::from(len);
            let touches = |a: u64, b: u64| u64::from(lo) < b && a < end;
            // Full-width exclusive ends: a frame may end at the top of the address space.
            touches(u64::from(ENTRY), u64::from(END))
                || touches(u64::from(frame), u64::from(frame) + u64::from(FRAME))
        };
        match symbol {
            Symbol::Fail => Some(()),
            Symbol::Literal(byte) => {
                let at = cur.wrapping_sub(1);
                if hits(at, 1) {
                    return None;
                }
                self.memory.write_u8(at, byte).ok()
            }
            Symbol::Copy { len: 0, .. } => Some(()),
            Symbol::Copy { from, len } => {
                let (low_dst, low_src) = (cur.checked_sub(len)?, from.checked_sub(len)?);
                self.memory.read(low_dst, len as usize).ok()?;
                self.memory.read(low_src, len as usize).ok()?;
                // The source is read from guest memory the native decoder has not synchronised: not the frame.
                if hits(low_dst, len) || self.touches_frame(low_src, len, frame) {
                    return None;
                }
                // One byte at a time, the last first, as the routine does: a copy that overlaps itself smears.
                for i in 1..=len {
                    let byte = self.memory.read_u8(from - i).ok()?;
                    self.memory.write_u8(cur - i, byte).ok()?;
                }
                Some(())
            }
        }
    }

    /// Runs the routine from its first instruction, or on from the decoding loop where a run was cut short, as far
    /// as `budget` instructions (what is left of the time slice) allow; the instructions run, or `None` when the
    /// interpreter has to run this call (not Thumb, inside an IT block, an odd return address, an unmapped frame,
    /// or no symbol to decode natively).
    pub(crate) fn run_decompressor(&mut self, cpu: &mut Cpu, budget: u64) -> Option<u64> {
        // A memory watch reports each store that changes the watched bytes: left to the interpreter.
        if self.watch.is_some() || !cpu.thumb || cpu.it != 0 || !self.decompressor_matches() {
            return None;
        }
        let entering = cpu.r[15] == ENTRY;
        let (frame, x, end, a_flag, zero);
        let (mut stream, mut cost, mut first);
        if entering {
            if cpu.r[14] & 1 == 0 {
                return None;
            }
            let sp = cpu.r[13];
            let produced = self.memory.read_u32(sp).ok()?;
            let (src_base, src_len, dst) = (cpu.r[1], cpu.r[2], cpu.r[3]);
            let stop = dst.wrapping_add(produced);
            let a = u32::from(dst >= src_base);
            // Up to the loop's first instruction, and the way out when there is nothing to produce.
            let prologue = 17 + 2 * u64::from(a);
            let empty = stop == dst;
            if prologue + if empty { 5 } else { 0 } > budget {
                return None;
            }
            frame = sp.wrapping_sub(FRAME);
            if overlaps_code(frame) {
                return None;
            }
            let mut bytes = [0u8; FRAME as usize];
            let words = [0, dst, stop, stop, 0, a, 0];
            for (i, w) in words.iter().enumerate() {
                bytes[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
            }
            let saved = [
                cpu.r[4], cpu.r[5], cpu.r[6], cpu.r[7], cpu.r[8], cpu.r[9], cpu.r[14],
            ];
            for (i, w) in saved.iter().enumerate() {
                bytes[0x1c + 4 * i..0x20 + 4 * i].copy_from_slice(&w.to_le_bytes());
            }
            self.memory.write(frame, &bytes).ok()?;
            (x, end, a_flag, zero) = (dst, stop, a, 0);
            stream = Stream {
                cur: stop,
                src: src_base.wrapping_add(src_len),
                bits: 0,
                acc: 0,
            };
            cpu.r[13] = frame;
            (cost, first) = (prologue, true);
            if empty {
                self.leave_decompressor(cpu, frame, end, end)?;
                return Some(cost + 5);
            }
        } else {
            frame = cpu.r[13];
            // Everything after the first symbol is written must succeed: the whole frame is one mapped range that
            // does not reach the routine's code.
            if overlaps_code(frame) || self.memory.read(frame, FRAME as usize).is_err() {
                return None;
            }
            x = self.memory.read_u32(frame.wrapping_add(4)).ok()?;
            end = self.memory.read_u32(frame.wrapping_add(8)).ok()?;
            a_flag = self.memory.read_u32(frame.wrapping_add(0x14)).ok()?;
            zero = self.memory.read_u32(frame).ok()?;
            stream = Stream {
                cur: cpu.r[2],
                src: cpu.r[3],
                bits: cpu.r[4] as i32,
                acc: self.memory.read_u32(frame.wrapping_add(0x10)).ok()?,
            };
            (cost, first) = (0, false);
        }
        // The bit count of a real run is 0 to 32 here; anything else is a guest branch into the loop with
        // registers of its own: left to the interpreter, which gives the scheduler its turn between instructions.
        if !(0..=32).contains(&stream.bits) {
            return None;
        }
        let mut symbols = 0u32;
        loop {
            let Some(decoded) =
                self.decode_symbol(stream, a_flag, zero, first, budget.saturating_sub(cost))
            else {
                break;
            };
            let leaving = match decoded.symbol {
                Symbol::Fail => true,
                _ => decoded.after.cur == x,
            };
            // The way out after the last symbol: `b`, the load and subtraction of the result, `add sp`, `pop`.
            let way_out = if leaving && decoded.symbol != Symbol::Fail {
                6
            } else {
                0
            };
            // Compressed bytes consumed by the symbol: not the frame either.
            let read = stream.src.wrapping_sub(decoded.after.src);
            if cost + decoded.cost + way_out > budget
                || decoded.after.src > stream.src
                || self.touches_frame(decoded.after.src, read, frame)
                || self
                    .apply_symbol(decoded.symbol, stream.cur, frame)
                    .is_none()
            {
                break;
            }
            cost += decoded.cost + way_out;
            stream = decoded.after;
            first = false;
            symbols += 1;
            if leaving {
                let cur = if decoded.symbol == Symbol::Fail {
                    end
                } else {
                    stream.cur
                };
                self.leave_decompressor(cpu, frame, end, cur)?;
                return Some(cost);
            }
        }
        if !entering && symbols == 0 {
            return None;
        }
        // Between two symbols: the state the loop reads is in the frame and in `r2`-`r4`.
        self.memory
            .write_u32(frame.wrapping_add(0xc), stream.cur)
            .ok()?;
        self.memory
            .write_u32(frame.wrapping_add(0x10), stream.acc)
            .ok()?;
        (cpu.r[2], cpu.r[3], cpu.r[4]) = (stream.cur, stream.src, stream.bits as u32);
        cpu.r[15] = if symbols == 0 { HEAD } else { RESUME };
        Some(cost)
    }

    /// The routine's last instructions: the result (`end - cur`, which sets the flags), the registers it saved
    /// popped back, and the return to the address it was called from.
    fn leave_decompressor(&mut self, cpu: &mut Cpu, frame: u32, end: u32, cur: u32) -> Option<()> {
        let saved = self.memory.read(frame.wrapping_add(0x1c), 28).ok()?;
        let word = |i: usize| u32::from_le_bytes(saved[4 * i..4 * i + 4].try_into().unwrap());
        let words: Vec<u32> = (0..7).map(word).collect();
        cpu.r[4..=9].copy_from_slice(&words[..6]);
        let (result, borrow) = end.overflowing_sub(cur);
        cpu.r[0] = result;
        cpu.r[1] = cur;
        (cpu.n, cpu.z) = (result >> 31 != 0, result == 0);
        (cpu.c, cpu.v) = (!borrow, ((end ^ cur) & (end ^ result)) >> 31 != 0);
        cpu.r[13] = frame.wrapping_add(FRAME);
        cpu.thumb = words[6] & 1 != 0;
        cpu.r[15] = words[6] & !1;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RETURN_SENTINEL;

    const DATA: u32 = 0x7000_0000;
    const DATA_SIZE: u32 = 0x4_0000;
    const STACK: u32 = 0x7100_0000;

    /// The game's executable, for the routine's own code and its table: `MURAMASA_GAME_ELF=path`. Without it the
    /// tests that need the code return at once (the repository does not hold the game).
    fn game() -> Option<Vec<u8>> {
        let path = std::env::var_os("MURAMASA_GAME_ELF")?;
        Some(std::fs::read(&path).unwrap_or_else(|e| panic!("MURAMASA_GAME_ELF {path:?}: {e}")))
    }

    /// Bytes of the executable's loaded segments at guest address `va`.
    fn guest(elf: &[u8], va: u32, len: usize) -> Vec<u8> {
        let word = |at: usize| u32::from_le_bytes(elf[at..at + 4].try_into().unwrap());
        let phoff = word(0x1c) as usize;
        let count = u16::from_le_bytes([elf[0x2c], elf[0x2d]]) as usize;
        for i in 0..count {
            let h = phoff + 32 * i;
            let (offset, vaddr, filesz) = (word(h + 4), word(h + 8), word(h + 16));
            if word(h) == 1
                && va >= vaddr
                && u64::from(va) + len as u64 <= u64::from(vaddr) + u64::from(filesz)
            {
                let at = (offset + (va - vaddr)) as usize;
                return elf[at..at + len].to_vec();
            }
        }
        panic!("{va:#x} is not in a loaded segment");
    }

    fn system(elf: &[u8], hooked: bool) -> System {
        let mut s = System::new();
        s.memory.map(0x8126_9000, 0x1000).unwrap();
        s.memory
            .write(ENTRY, &guest(elf, ENTRY, (END - ENTRY) as usize))
            .unwrap();
        s.memory.map(0x8142_a000, 0x1000).unwrap();
        s.memory.write(MASKS, &guest(elf, MASKS, 160)).unwrap();
        s.memory.map(DATA, DATA_SIZE).unwrap();
        s.memory.map(STACK, 0x1000).unwrap();
        if hooked {
            s.install_accelerators();
            assert!(s.hooks.contains_key(&ENTRY) && s.hooks.contains_key(&RESUME));
        }
        s
    }

    /// A call: input of `src_len` bytes at `src`, `produced` bytes of output at `dst`.
    #[derive(Clone, Debug)]
    struct Call {
        src: u32,
        src_len: u32,
        dst: u32,
        produced: u32,
        input: Vec<u8>,
        fill: Vec<u8>,
    }

    #[derive(Debug, PartialEq)]
    struct Outcome {
        regs: Vec<u32>,
        flags: [bool; 4],
        pc: u32,
        thumb: bool,
        steps: u64,
        memory: Vec<u8>,
    }

    #[derive(Debug, PartialEq)]
    enum Ended {
        Returned(Box<Outcome>),
        Fault,
        TooLong,
    }

    fn kind(e: &Ended) -> &'static str {
        match e {
            Ended::Returned(_) => "returned",
            Ended::Fault => "faulted",
            Ended::TooLong => "ran too long",
        }
    }

    fn run(elf: &[u8], hooked: bool, call: &Call) -> Ended {
        let mut s = system(elf, hooked);
        s.memory.write(DATA, &call.fill).unwrap();
        s.memory.write(call.src, &call.input).unwrap();
        let sp = STACK + 0x800;
        s.memory.write_u32(sp, call.produced).unwrap();
        let mut cpu = Cpu::new(ENTRY);
        cpu.thumb = true;
        cpu.r[0] = 0xdead_0000;
        cpu.r[1] = call.src;
        cpu.r[2] = call.src_len;
        cpu.r[3] = call.dst;
        for r in 4..12 {
            cpu.r[r] = 0x1111_1111 * (r as u32);
        }
        cpu.r[13] = sp;
        cpu.r[14] = RETURN_SENTINEL | 1;
        let mut guard = 0u64;
        while cpu.r[15] != RETURN_SENTINEL {
            if s.step(&mut cpu).is_err() {
                return Ended::Fault;
            }
            guard += 1;
            if guard > 1_500_000 {
                return Ended::TooLong;
            }
        }
        Ended::Returned(Box::new(Outcome {
            // r1-r3 and r12 are scratch registers: a caller cannot rely on them.
            regs: [&cpu.r[0..1], &cpu.r[4..12], &cpu.r[13..14]].concat(),
            flags: [cpu.n, cpu.z, cpu.c, cpu.v],
            pc: cpu.r[15],
            thumb: cpu.thumb,
            steps: s.kernel.steps,
            memory: s.memory.read(DATA, DATA_SIZE as usize).unwrap().to_vec(),
        }))
    }

    /// What differs between two outcomes, short enough to read.
    fn differences(a: &Outcome, b: &Outcome) -> String {
        let mut out = String::new();
        if a.regs != b.regs {
            out += &format!("regs {:x?} against {:x?}; ", a.regs, b.regs);
        }
        if (a.flags, a.pc, a.thumb) != (b.flags, b.pc, b.thumb) {
            out += &format!(
                "flags/pc {:?} against {:?}; ",
                (a.flags, a.pc),
                (b.flags, b.pc)
            );
        }
        if a.steps != b.steps {
            out += &format!("steps {} against {}; ", a.steps, b.steps);
        }
        let diff: Vec<usize> = (0..a.memory.len())
            .filter(|&i| a.memory[i] != b.memory[i])
            .collect();
        if !diff.is_empty() {
            out += &format!(
                "{} bytes of memory differ, first at +{:#x}; ",
                diff.len(),
                diff[0]
            );
        }
        out
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// A random call: a stream of bytes (some of them all ones, to reach the long length codes) and an output area
    /// that is apart from the input or catches up with it.
    fn random_call(rng: &mut Rng, max_out: u64) -> Call {
        let src_len = 4 + rng.below(300) as u32;
        let ones = rng.below(4);
        let input: Vec<u8> = (0..src_len)
            .map(|_| match ones {
                0 => rng.next() as u8,
                1 => {
                    if rng.below(3) == 0 {
                        0xff
                    } else {
                        rng.next() as u8
                    }
                }
                2 => 0x80 | rng.next() as u8,
                _ => (rng.next() as u8) & 0x7f,
            })
            .collect();
        let src = DATA + 0x2000 + rng.below(0x1000) as u32;
        let produced = rng.below(max_out) as u32;
        let dst = match rng.below(3) {
            0 => src + src_len + rng.below(0x40) as u32,
            1 => DATA + 0x100 + rng.below(0x800) as u32,
            // In place: the output ends within reach of the input.
            _ => src.saturating_sub(produced.saturating_sub(rng.below(u64::from(src_len)) as u32)),
        };
        let fill: Vec<u8> = (0..DATA_SIZE).map(|_| rng.next() as u8).collect();
        Call {
            src,
            src_len,
            dst,
            produced,
            input,
            fill,
        }
    }

    #[test]
    fn the_replacement_leaves_what_the_interpreted_routine_leaves() {
        let Some(elf) = game() else { return };
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut compared, mut returned, mut fails) = (0, 0, 0);
        for _ in 0..1500 {
            let call = random_call(&mut rng, 400);
            let reference = run(&elf, false, &call);
            if reference == Ended::TooLong {
                continue;
            }
            let replaced = run(&elf, true, &call);
            match (&reference, &replaced) {
                (Ended::Fault, Ended::Fault) => {}
                (Ended::Returned(a), Ended::Returned(b)) => {
                    assert!(
                        a == b,
                        "{} for src {:#x}+{} dst {:#x} produced {}",
                        differences(a, b),
                        call.src,
                        call.src_len,
                        call.dst,
                        call.produced
                    );
                    returned += 1;
                    fails += usize::from(a.regs[0] == 0);
                }
                _ => panic!(
                    "{} against {} for src {:#x}+{} dst {:#x} produced {}",
                    kind(&reference),
                    kind(&replaced),
                    call.src,
                    call.src_len,
                    call.dst,
                    call.produced
                ),
            }
            compared += 1;
        }
        assert!(compared > 1000 && returned > 100, "{compared} {returned}");
        assert!(fails > 0, "no call ended in the routine's give-up path");
    }

    /// The bits of a stream, first to last.
    struct Bits(Vec<bool>);
    impl Bits {
        fn put(&mut self, value: u32, count: u32) {
            for i in (0..count).rev() {
                self.0.push(value >> i & 1 != 0);
            }
        }
        /// A symbol as the routine decodes it: a literal, or a copy of `len` (3 or more) bytes from `distance`.
        fn literal(&mut self, byte: u8) {
            self.put(0, 1);
            self.put(u32::from(byte), 8);
        }
        fn copy(&mut self, distance: u32, len: u32) {
            self.put(1, 1);
            self.put(distance, 13);
            let extra = len - 3;
            match extra {
                0..=2 => self.put(extra, 2),
                3..=9 => {
                    self.put(3, 2);
                    self.put(extra - 3, 3);
                }
                10..=40 => {
                    self.put(3, 2);
                    self.put(7, 3);
                    self.put(extra - 10, 5);
                }
                _ => {
                    self.put(3, 2);
                    self.put(7, 3);
                    self.put(31, 5);
                    let mut rest = extra - 41;
                    while rest >= 0xff {
                        self.put(0xff, 8);
                        rest -= 0xff;
                    }
                    self.put(rest, 8);
                }
            }
        }
        /// The stream as bytes, the first byte of the stream last (the routine reads from the end).
        fn bytes(&self) -> Vec<u8> {
            let mut bytes: Vec<u8> = self
                .0
                .chunks(8)
                .map(|c| (0..8).fold(0u8, |b, i| b << 1 | u8::from(*c.get(i).unwrap_or(&false))))
                .collect();
            // Room for the bytes the routine reads ahead of the symbols it needs.
            bytes.extend([0u8; 8]);
            bytes.reverse();
            bytes
        }
    }

    #[test]
    fn streams_that_use_every_length_code_are_replaced_exactly() {
        let Some(elf) = game() else { return };
        let mut rng = Rng(0xfeed_beef_1234_5678);
        let mut longest = 0;
        for _ in 0..400 {
            let mut bits = Bits(Vec::new());
            let mut produced = 0u32;
            for _ in 0..1 + rng.below(12) {
                if rng.below(3) == 0 {
                    bits.literal(rng.next() as u8);
                    produced += 1;
                } else {
                    // Lengths over every code: 3-5, 6-12, 13-43 and 44 on, with chains of all-ones bytes.
                    let len = match rng.below(5) {
                        0 => 3 + rng.below(3),
                        1 => 6 + rng.below(7),
                        2 => 13 + rng.below(31),
                        3 => 44 + rng.below(260),
                        _ => 44 + 255 * (1 + rng.below(3)) + rng.below(300),
                    } as u32;
                    bits.copy(rng.below(0x2000) as u32, len);
                    produced += len;
                    longest = longest.max(len);
                }
            }
            let input = bits.bytes();
            let src = DATA + 0x2000;
            let call = Call {
                src,
                src_len: input.len() as u32,
                dst: DATA + 0x8000,
                produced,
                input,
                fill: (0..DATA_SIZE).map(|_| rng.next() as u8).collect(),
            };
            let reference = run(&elf, false, &call);
            if reference == Ended::TooLong {
                continue;
            }
            match (&reference, &run(&elf, true, &call)) {
                (Ended::Returned(a), Ended::Returned(b)) => {
                    assert!(a == b, "{}", differences(a, b));
                }
                (a, b) => assert_eq!(kind(a), kind(b)),
            }
        }
        assert!(longest > 296, "no chain of all-ones fields was built");
    }

    #[test]
    fn a_long_call_run_in_slices_ends_as_the_interpreted_one_does() {
        let Some(elf) = game() else { return };
        let mut rng = Rng(0x1234_5678_9abc_def1);
        for _ in 0..12 {
            // Tens of thousands of instructions: more than one time slice.
            let mut call = random_call(&mut rng, 6000);
            call.produced = 3000 + rng.below(3000) as u32;
            call.input = (0..4000).map(|_| (rng.next() as u8) & 0x7f).collect();
            call.src_len = 4000;
            call.src = DATA + 0x3000;
            call.dst = DATA + 0x100;
            let reference = run(&elf, false, &call);
            if reference == Ended::TooLong {
                continue;
            }
            match (&reference, &run(&elf, true, &call)) {
                (Ended::Returned(a), Ended::Returned(b)) => {
                    assert!(a == b, "{}", differences(a, b));
                }
                (a, b) => assert_eq!(kind(a), kind(b)),
            }
        }
    }

    #[test]
    fn code_that_differs_is_not_replaced() {
        let Some(elf) = game() else { return };
        let mut s = system(&elf, false);
        s.memory.write(ENTRY + 8, &[0xff]).unwrap();
        s.install_accelerators();
        assert!(!s.hooks.contains_key(&ENTRY));
        assert!(!s.hooks.contains_key(&RESUME));
    }

    /// One literal and nothing else as a call: its input, with room to read ahead.
    fn one_literal_call(dst: u32) -> Call {
        let mut bits = Bits(Vec::new());
        bits.literal(0x5a);
        let input = bits.bytes();
        Call {
            src: DATA + 0x2000,
            src_len: input.len() as u32,
            dst,
            produced: 1,
            input,
            fill: vec![0; DATA_SIZE as usize],
        }
    }

    /// A hooked system with a call ready at the routine's entry, not yet run.
    fn ready(elf: &[u8], call: &Call) -> (System, Cpu) {
        let mut s = system(elf, true);
        s.memory.write(call.src, &call.input).unwrap();
        let sp = STACK + 0x800;
        s.memory.write_u32(sp, call.produced).unwrap();
        let mut cpu = Cpu::new(ENTRY);
        cpu.thumb = true;
        (cpu.r[1], cpu.r[2], cpu.r[3]) = (call.src, call.src_len, call.dst);
        cpu.r[13] = sp;
        cpu.r[14] = RETURN_SENTINEL | 1;
        (s, cpu)
    }

    #[test]
    fn the_hooks_run_the_routine_natively() {
        // The equivalence tests pass whatever the hooks do, if they decline every call: this one does not.
        let Some(elf) = game() else { return };
        let call = one_literal_call(DATA + 0x8000);
        let (mut s, mut cpu) = ready(&elf, &call);
        let before = s.kernel.steps;
        s.step(&mut cpu).unwrap();
        assert!(s.kernel.steps - before > 20, "the call was interpreted");
        assert_eq!(s.memory.read_u8(DATA + 0x8000).unwrap(), 0x5a);
        assert_eq!(cpu.r[15], RETURN_SENTINEL);
        // Cut short: the first slice leaves the CPU in the loop, the second goes on from there.
        let (mut s, mut cpu) = ready(&elf, &call);
        let first = s.run_decompressor(&mut cpu, 30).unwrap();
        assert!(first <= 30 && cpu.r[15] == HEAD, "{first} {:#x}", cpu.r[15]);
        let more = s.run_decompressor(&mut cpu, 200).unwrap();
        assert!(more > 0 && cpu.r[15] == RETURN_SENTINEL);
        assert_eq!(s.memory.read_u8(DATA + 0x8000).unwrap(), 0x5a);
    }

    #[test]
    fn a_memory_watch_or_a_frame_over_the_code_keeps_the_call_interpreted() {
        let Some(elf) = game() else { return };
        let call = one_literal_call(DATA + 0x8000);
        let (mut s, mut cpu) = ready(&elf, &call);
        s.set_watch(Some(DATA + 0x8000));
        assert!(s.run_decompressor(&mut cpu, 10_000).is_none());
        s.set_watch(None);
        // A frame that would overwrite the routine's last instruction.
        cpu.r[13] = END - 8 + FRAME;
        assert!(s.run_decompressor(&mut cpu, 10_000).is_none());
        cpu.r[13] = STACK + 0x800;
        assert!(s.run_decompressor(&mut cpu, 10_000).is_some());
    }

    #[test]
    fn a_long_chain_of_length_fields_is_not_scanned_past_the_budget() {
        // Needs only the table, which is known: entry `n` is `1 << (n - 1)`.
        let mut s = System::new();
        s.memory.map(MASKS & !0xfff, 0x1000).unwrap();
        let table: Vec<u8> = (0..40u32)
            .flat_map(|n| (if n == 0 { 0 } else { 1u32 << (n - 1).min(31) }).to_le_bytes())
            .collect();
        s.memory.write(MASKS, &table).unwrap();
        s.memory.map(DATA, DATA_SIZE).unwrap();
        // A copy whose length asks for a hundred all-ones fields.
        let mut bits = Bits(Vec::new());
        bits.copy(5, 41 + 255 * 100 + 3);
        let input = bits.bytes();
        s.memory.write(DATA + 0x2000, &input).unwrap();
        let start = Stream {
            cur: DATA + 0x20000,
            src: DATA + 0x2000 + input.len() as u32,
            bits: 0,
            acc: 0,
        };
        let whole = s.decode_symbol(start, 0, 0, true, u64::MAX).unwrap();
        assert!(whole.cost > 1200);
        assert!(s.decode_symbol(start, 0, 0, true, 300).is_none());
    }

    #[test]
    fn a_stream_read_from_the_live_frame_is_left_to_the_interpreter() {
        let Some(elf) = game() else { return };
        let mut call = one_literal_call(DATA + 0x8000);
        let sp = STACK + 0x800;
        // The compressed bytes end inside the frame the call builds.
        call.src = sp - FRAME - 1;
        let (mut s, mut cpu) = ready(&elf, &call);
        s.memory.write(call.src, &call.input).unwrap();
        s.run_decompressor(&mut cpu, 10_000);
        assert_eq!(
            s.memory.read_u8(DATA + 0x8000).unwrap(),
            0,
            "decoded from the frame"
        );
    }

    #[test]
    fn a_bit_count_no_run_leaves_keeps_the_resume_interpreted() {
        let Some(elf) = game() else { return };
        let call = one_literal_call(DATA + 0x8000);
        let (mut s, mut cpu) = ready(&elf, &call);
        s.run_decompressor(&mut cpu, 30).unwrap();
        assert_eq!(cpu.r[15], HEAD);
        cpu.r[4] = i32::MIN as u32;
        assert!(s.run_decompressor(&mut cpu, 10_000).is_none());
    }
}
