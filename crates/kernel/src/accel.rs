//! Native versions of a few small routines the game itself contains (its own statically linked copies of the
//! byte and word copy and fill loops), which the interpreter spent about two fifths of the start-up running.
//!
//! A routine is replaced only when the guest's code at its address is, halfword for halfword, the code that was
//! read to write the replacement (`Routine::code`); any other build of the game keeps interpreting it. The
//! replacement leaves the registers, the flags and the memory as the loop would have, and charges the virtual clock
//! the instructions the loop would have taken, so the game's timing is the one of the interpreted run.

use crate::System;
use cpu::Cpu;

/// What a routine does, with its arguments in `r0`-`r2` as the instructions read them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `r0` bytes cleared: `r1` bytes of zero at `r0` (`strb r2, [r0], #1` with `r2 = 0`).
    ZeroBytes,
    /// `r2` bytes copied from `r1` to `r0` one at a time, last byte left in `r3`.
    CopyBytes,
    /// `r2` words of `r1` stored from `r0` on.
    FillWords,
    /// `r1` words of zero stored from `r0` on.
    ZeroWords,
    /// `r2` words copied from `r1` to `r0`, last word left in `r3`.
    CopyWords,
}

/// One routine: where it starts, and its instructions (Thumb halfwords) from there to the `bx lr` that ends it.
pub(crate) struct Routine {
    pub entry: u32,
    pub code: &'static [u16],
    pub kind: Kind,
    /// Instructions of the loop body (the interpreter's cost of one element), for the virtual clock.
    pub per_element: u64,
    /// Where the loop starts, in bytes from the entry (after `movs` and `cbz`, or `cbz`).
    pub loop_head: u32,
}

pub(crate) const ROUTINES: &[Routine] = &[
    // movs r2,#0; cbz r1,end; L: subs r1,#1; strb.w r2,[r0],#1; bne L; end: bx lr
    Routine {
        entry: 0x8124_a028,
        code: &[0x2200, 0xb119, 0x3901, 0xf800, 0x2b01, 0xd1fb, 0x4770],
        kind: Kind::ZeroBytes,
        per_element: 3,
        loop_head: 4,
    },
    // cbz r2,end; L: ldrb.w r3,[r1],#1; subs r2,#1; strb.w r3,[r0],#1; bne L; end: bx lr
    Routine {
        entry: 0x8124_a036,
        code: &[
            0xb12a, 0xf811, 0x3b01, 0x3a01, 0xf800, 0x3b01, 0xd1f9, 0x4770,
        ],
        kind: Kind::CopyBytes,
        per_element: 4,
        loop_head: 2,
    },
    // cbz r2,end; L: subs r2,#1; str.w r1,[r0],#4; bne L; end: bx lr
    Routine {
        entry: 0x8124_a046,
        code: &[0xb11a, 0x3a01, 0xf840, 0x1b04, 0xd1fb, 0x4770],
        kind: Kind::FillWords,
        per_element: 3,
        loop_head: 2,
    },
    // movs r2,#0; cbz r1,end; L: subs r1,#1; str.w r2,[r0],#4; bne L; end: bx lr
    Routine {
        entry: 0x8124_a052,
        code: &[0x2200, 0xb119, 0x3901, 0xf840, 0x2b04, 0xd1fb, 0x4770],
        kind: Kind::ZeroWords,
        per_element: 3,
        loop_head: 4,
    },
    // cbz r2,end; L: ldr.w r3,[r1],#4; subs r2,#1; str.w r3,[r0],#4; bne L; end: bx lr
    Routine {
        entry: 0x8124_a060,
        code: &[
            0xb12a, 0xf851, 0x3b04, 0x3a01, 0xf840, 0x3b04, 0xd1f9, 0x4770,
        ],
        kind: Kind::CopyWords,
        per_element: 4,
        loop_head: 2,
    },
];

/// The hook index of the decompression routine (see `lz`): after the small loops of `ROUTINES`.
pub(crate) const DECOMPRESSOR: usize = ROUTINES.len();

impl System {
    /// Whether the guest's code at the routine's entry is exactly the code the replacement was written from.
    fn matches(&self, r: &Routine) -> bool {
        self.memory
            .read(r.entry, r.code.len() * 2)
            .is_ok_and(|bytes| {
                bytes
                    .chunks_exact(2)
                    .zip(r.code)
                    .all(|(b, &h)| u16::from_le_bytes([b[0], b[1]]) == h)
            })
    }

    /// Registers the replacement of every known routine whose code the guest holds unchanged.
    pub(crate) fn install_accelerators(&mut self) {
        self.jit_epoch += 1;
        if self.decompressor_matches() {
            let page = (crate::lz::ENTRY >> 12) as usize;
            self.hook_pages[page >> 6] |= 1 << (page & 63);
            self.hooks.insert(crate::lz::ENTRY, DECOMPRESSOR);
            // A run cut short by the end of a time slice goes on from the decoding loop.
            self.hooks.insert(crate::lz::RESUME, DECOMPRESSOR);
        }
        for (i, r) in ROUTINES.iter().enumerate() {
            if self.matches(r) {
                let page = (r.entry >> 12) as usize;
                self.hook_pages[page >> 6] |= 1 << (page & 63);
                self.hooks.insert(r.entry, i);
                // A loop cut short by the end of a time slice goes on from its first instruction.
                self.hooks.insert(r.entry + r.loop_head, i);
            }
        }
    }

    /// Runs the routine hooked at the pc natively, as far as `budget` instructions (what is left of the time slice)
    /// allow. When the loop does not fit, the CPU is left inside the loop, where the interpreter would be after that
    /// many instructions, and the thread switch comes at the instruction where the interpreted run would have had
    /// it. `None` when it cannot be replaced for this call (Thumb state off, inside an IT block, an odd return
    /// address, a range that is not mapped, overlaps itself or the routine): the interpreter then runs it.
    pub(crate) fn run_hook(&mut self, cpu: &mut Cpu, which: usize, budget: u64) -> Option<u64> {
        if which == DECOMPRESSOR {
            return self.run_decompressor(cpu, budget);
        }
        let routine = &ROUTINES[which];
        // The code may have been written since the hook was installed: the interpreter runs what is there now.
        if !self.matches(routine) {
            return None;
        }
        if !cpu.thumb || cpu.it != 0 || cpu.r[14] & 1 == 0 {
            return None;
        }
        let zeroing = matches!(routine.kind, Kind::ZeroBytes | Kind::ZeroWords);
        // The instructions before the loop (`movs`, `cbz`) and the `bx lr` after it.
        let fixed: u64 = if zeroing { 3 } else { 2 };
        let (dst, a1, a2) = (cpu.r[0], cpu.r[1], cpu.r[2]);
        let (count, unit) = match routine.kind {
            Kind::ZeroBytes => (a1, 1u32),
            Kind::CopyBytes => (a2, 1),
            Kind::FillWords | Kind::CopyWords => (a2, 4),
            Kind::ZeroWords => (a1, 4),
        };
        // `subs #1` then reads a positive value at every step.
        if count >= 0x8000_0000 {
            return None;
        }
        // Resumed inside the loop (after a slice ended there): no prefix to run, and it must look as the prefix left it.
        let at_head = cpu.r[15] != routine.entry;
        if at_head && (count == 0 || (zeroing && cpu.r[2] != 0)) {
            return None;
        }
        if count == 0 {
            if zeroing {
                // `movs r2, #0` ran before the `cbz` that leaves.
                cpu.r[2] = 0;
                (cpu.n, cpu.z) = (false, true);
            }
            cpu.r[15] = cpu.r[14] & !1;
            return Some(fixed);
        }
        // Elements that fit: the prefix and the loop, but not the `bx lr` unless the whole loop fits.
        let prefix = if at_head { 0 } else { fixed - 1 };
        let fit = budget.checked_sub(prefix)? / routine.per_element;
        let done = u64::from(count).min(fit);
        // The `bx lr` of a loop that fits to its last element must fit too: else one element is left to the interpreter.
        let done = if done == u64::from(count) && budget < prefix + done * routine.per_element + 1 {
            done - 1
        } else {
            done
        };
        if done == 0 {
            return None;
        }
        let whole = done == u64::from(count);
        let done32 = done as u32;
        let bytes = done32 * unit;
        let end = u64::from(dst) + u64::from(bytes);
        // An unmapped destination is the interpreter's to fault on, before anything is allocated.
        self.memory.read(dst, bytes as usize).ok()?;
        // A store into the routine's own code changes what the loop does while it runs.
        let code_end = u64::from(routine.entry) + 2 * routine.code.len() as u64;
        if u64::from(dst) < code_end && u64::from(routine.entry) < end {
            return None;
        }
        let mut last = None;
        match routine.kind {
            Kind::ZeroBytes | Kind::ZeroWords => self.memory.fill(dst, 0, bytes).ok()?,
            Kind::FillWords => {
                let word = a1.to_le_bytes();
                let data: Vec<u8> = word.iter().copied().cycle().take(bytes as usize).collect();
                self.memory.write(dst, &data).ok()?;
            }
            Kind::CopyBytes | Kind::CopyWords => {
                let src_end = u64::from(a1) + u64::from(bytes);
                // Overlapping ranges make the loop smear: the interpreter does that.
                if u64::from(a1) < end && u64::from(dst) < src_end {
                    return None;
                }
                let data = self.memory.read(a1, bytes as usize).ok()?.to_vec();
                self.memory.write(dst, &data).ok()?;
                last = data.chunks_exact(unit as usize).next_back().map(|c| {
                    let mut w = [0u8; 4];
                    w[..c.len()].copy_from_slice(c);
                    u32::from_le_bytes(w)
                });
            }
        }
        // The registers after `done` iterations, and the flags of the last `subs #1`.
        let left = count - done32;
        cpu.r[0] = dst.wrapping_add(bytes);
        match routine.kind {
            Kind::ZeroBytes | Kind::ZeroWords => {
                cpu.r[1] = left;
                cpu.r[2] = 0;
            }
            Kind::CopyBytes | Kind::CopyWords => {
                cpu.r[1] = a1.wrapping_add(bytes);
                cpu.r[2] = left;
                cpu.r[3] = last.unwrap_or(cpu.r[3]);
            }
            Kind::FillWords => cpu.r[2] = left,
        }
        (cpu.n, cpu.z, cpu.c, cpu.v) = (false, left == 0, true, false);
        if whole {
            // `bx lr`.
            cpu.r[15] = cpu.r[14] & !1;
            Some(prefix + done * routine.per_element + 1)
        } else {
            // Inside the loop, at its first instruction.
            cpu.r[15] = routine.entry + routine.loop_head;
            Some(prefix + done * routine.per_element)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RETURN_SENTINEL;

    const DATA: u32 = 0x7000_0000;

    /// A system holding the routines' code at their addresses and a data area, with or without the replacements.
    fn system(hooked: bool) -> System {
        let mut s = System::new();
        s.memory.map(0x8124_a000, 0x1000).unwrap();
        for r in ROUTINES {
            let bytes: Vec<u8> = r.code.iter().flat_map(|h| h.to_le_bytes()).collect();
            s.memory.write(r.entry, &bytes).unwrap();
        }
        s.memory.map(DATA, 0x4000).unwrap();
        let pattern: Vec<u8> = (0..0x4000u32).map(|i| (i * 7 + 3) as u8).collect();
        s.memory.write(DATA, &pattern).unwrap();
        if hooked {
            s.install_accelerators();
            assert_eq!(s.hooks.len(), 2 * ROUTINES.len());
        }
        s
    }

    /// Runs the routine at `entry` with `args` until it returns; the registers, flags and memory afterwards.
    fn run(hooked: bool, entry: u32, args: [u32; 3]) -> (Vec<u32>, [bool; 4], u32, Vec<u8>) {
        let mut s = system(hooked);
        let mut cpu = Cpu::new(entry);
        cpu.thumb = true;
        cpu.r[0..3].copy_from_slice(&args);
        cpu.r[3] = 0xdead_beef;
        cpu.r[14] = RETURN_SENTINEL | 1;
        // Flags a loop that runs zero times must leave alone.
        (cpu.n, cpu.z, cpu.c, cpu.v) = (true, false, false, true);
        let mut steps = 0;
        while cpu.r[15] != RETURN_SENTINEL {
            s.step(&mut cpu).unwrap();
            steps += 1;
            assert!(steps < 1_000_000);
        }
        let memory = s.memory.read(DATA, 0x4000).unwrap().to_vec();
        (
            cpu.r[0..4].to_vec(),
            [cpu.n, cpu.z, cpu.c, cpu.v],
            cpu.r[15],
            memory,
        )
    }

    #[test]
    fn every_replacement_leaves_what_the_interpreted_loop_leaves() {
        let (dst, src) = (DATA + 0x100, DATA + 0x2000);
        for r in ROUTINES {
            for n in [0u32, 1, 2, 7, 64, 513] {
                // Arguments as each routine reads them: (dst, count, _) or (dst, src or value, count).
                let args = match r.kind {
                    Kind::ZeroBytes | Kind::ZeroWords => [dst, n, 0],
                    Kind::FillWords => [dst, 0x1234_5678, n],
                    Kind::CopyBytes | Kind::CopyWords => [dst, src, n],
                };
                assert_eq!(
                    run(true, r.entry, args),
                    run(false, r.entry, args),
                    "{:?} with {n}",
                    r.kind
                );
            }
        }
    }

    #[test]
    fn a_routine_run_in_slices_ends_as_the_interpreted_loop_does() {
        let (dst, src) = (DATA + 0x100, DATA + 0x2000);
        for r in ROUTINES {
            let args = match r.kind {
                Kind::ZeroBytes | Kind::ZeroWords => [dst, 300, 0],
                Kind::FillWords => [dst, 0x1234_5678, 300],
                Kind::CopyBytes | Kind::CopyWords => [dst, src, 300],
            };
            let mut s = system(true);
            let mut cpu = Cpu::new(r.entry);
            cpu.thumb = true;
            cpu.r[0..3].copy_from_slice(&args);
            cpu.r[3] = 0xdead_beef;
            cpu.r[14] = RETURN_SENTINEL | 1;
            // Each slice runs 100 instructions natively, then the interpreter runs the next 5 where the hook leaves.
            let mut guard = 0;
            while cpu.r[15] != RETURN_SENTINEL {
                if let Some(&which) = s.hooks.get(&cpu.r[15]) {
                    s.run_hook(&mut cpu, which, 100).unwrap();
                }
                for _ in 0..5 {
                    if cpu.r[15] == RETURN_SENTINEL || s.hooks.contains_key(&cpu.r[15]) {
                        break;
                    }
                    cpu.step(&mut s.memory).unwrap();
                }
                guard += 1;
                assert!(guard < 10_000);
            }
            let sliced = (
                cpu.r[0..4].to_vec(),
                [cpu.n, cpu.z, cpu.c, cpu.v],
                s.memory.read(DATA, 0x4000).unwrap().to_vec(),
            );
            let (regs, flags, _, memory) = run(false, r.entry, args);
            assert_eq!(sliced, (regs, flags, memory), "{:?}", r.kind);
        }
    }

    #[test]
    fn overlapping_copies_are_left_to_the_interpreter() {
        for r in ROUTINES
            .iter()
            .filter(|r| matches!(r.kind, Kind::CopyBytes | Kind::CopyWords))
        {
            // The destination starts inside the source: the loop smears the first bytes over the rest.
            let args = [DATA + 0x104, DATA + 0x100, 40];
            assert_eq!(
                run(true, r.entry, args),
                run(false, r.entry, args),
                "{:?}",
                r.kind
            );
        }
    }

    #[test]
    fn a_store_into_the_routine_itself_and_an_arm_state_call_are_interpreted() {
        let mut s = system(true);
        let mut cpu = Cpu::new(0x8124_a028);
        cpu.thumb = true;
        cpu.r[0] = 0x8124_a034;
        cpu.r[1] = 1;
        cpu.r[14] = RETURN_SENTINEL | 1;
        assert!(s.run_hook(&mut cpu, 0, u64::MAX).is_none());
        cpu.r[0] = DATA;
        cpu.thumb = false;
        assert!(s.run_hook(&mut cpu, 0, u64::MAX).is_none());
    }

    #[test]
    fn a_loop_longer_than_the_time_slice_left_stops_inside_the_loop() {
        // The charge never passes the budget: a loop that fits but for its `bx lr` stops one element short.
        let mut s = system(true);
        let mut cpu = Cpu::new(0x8124_a046);
        cpu.thumb = true;
        cpu.r[0] = DATA;
        cpu.r[2] = 10;
        cpu.r[14] = RETURN_SENTINEL | 1;
        // `cbz` + 10 * 3 + `bx` = 32 instructions: 31 leave the last element and the `bx`.
        let cost = s.run_hook(&mut cpu, 2, 31).unwrap();
        assert!(cost <= 31);
        assert_eq!((cpu.r[2], cpu.r[15]), (1, 0x8124_a048));

        let mut s = system(true);
        let mut cpu = Cpu::new(0x8124_a028);
        cpu.thumb = true;
        cpu.r[0] = DATA;
        cpu.r[1] = 100;
        cpu.r[14] = RETURN_SENTINEL | 1;
        assert!(s.run_hook(&mut cpu, 0, 2).is_none());
        assert!(s.run_hook(&mut cpu, 0, 400).is_some());
    }

    #[test]
    fn code_written_after_the_install_is_interpreted() {
        let mut s = system(true);
        // `movs r2, #1` instead of `#0`: the loop now fills with ones.
        s.memory
            .write(0x8124_a028, &0x2201u16.to_le_bytes())
            .unwrap();
        let mut cpu = Cpu::new(0x8124_a028);
        cpu.thumb = true;
        cpu.r[0] = DATA;
        cpu.r[1] = 4;
        cpu.r[14] = RETURN_SENTINEL | 1;
        while cpu.r[15] != RETURN_SENTINEL {
            s.step(&mut cpu).unwrap();
        }
        assert_eq!(s.memory.read(DATA, 4).unwrap(), [1, 1, 1, 1]);
    }

    #[test]
    fn an_unmapped_destination_faults_in_the_interpreter_without_a_big_allocation() {
        let mut s = system(true);
        let mut cpu = Cpu::new(0x8124_a046);
        cpu.thumb = true;
        cpu.r[0] = 0x1000_0000;
        cpu.r[2] = 0x3fff_ffff;
        cpu.r[14] = RETURN_SENTINEL | 1;
        assert!(s.run_hook(&mut cpu, 2, u64::MAX).is_none());
    }

    #[test]
    fn a_routine_whose_code_differs_is_not_replaced() {
        let mut s = system(false);
        s.memory
            .write(0x8124_a028, &0x2201u16.to_le_bytes())
            .unwrap();
        s.install_accelerators();
        assert!(!s.hooks.contains_key(&0x8124_a028));
        assert!(s.hooks.contains_key(&0x8124_a036));
    }
}
