//! Executable memory for generated AArch64 code, written from Apple's public documentation of `MAP_JIT`,
//! `pthread_jit_write_protect_np` and `sys_icache_invalidate`. Apple Silicon only: a page mapped with `MAP_JIT` is
//! writable or executable for the calling thread, never both at once, and the instruction cache has to be told about
//! new code.

mod emit;

use cpu::Cpu;
use emit::*;
use loader::Memory;
use std::collections::HashMap;
use std::mem::offset_of;
use std::ptr::NonNull;

extern "C" {
    fn pthread_jit_write_protect_np(enabled: libc::c_int);
    fn sys_icache_invalidate(start: *mut libc::c_void, len: libc::size_t);
}

/// A bump-allocated area of executable memory. Code is appended with [`CodeArea::append`] and never moved or freed
/// until the area is dropped, so a returned address stays valid for the area's life.
pub struct CodeArea {
    base: NonNull<u8>,
    size: usize,
    used: usize,
}

// The area is only written through `&mut self`, and the code in it is run by whoever holds the addresses.
unsafe impl Send for CodeArea {}

impl CodeArea {
    /// Maps `size` bytes (rounded up to whole pages). `None` when the system refuses.
    pub fn new(size: usize) -> Option<CodeArea> {
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let size = size.div_ceil(page) * page;
        // SAFETY: an anonymous private mapping; the result is checked.
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
                libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_JIT,
                -1,
                0,
            )
        };
        if p == libc::MAP_FAILED {
            return None;
        }
        Some(CodeArea {
            base: NonNull::new(p.cast())?,
            size,
            used: 0,
        })
    }

    /// Forgets all code; every address handed out before is invalid afterwards.
    pub fn reset(&mut self) {
        self.used = 0;
    }

    /// Bytes still free.
    pub fn free(&self) -> usize {
        self.size - self.used
    }

    /// Copies `words` (AArch64 instructions) into the area and returns the address of the first. `None` when it
    /// does not fit.
    pub fn append(&mut self, words: &[u32]) -> Option<*const u8> {
        let len = words.len() * 4;
        if len > self.free() {
            return None;
        }
        // SAFETY: the range lies inside the mapping; write protection is off only around the copy, and the cache
        // is invalidated before the code can run.
        unsafe {
            let at = self.base.as_ptr().add(self.used);
            pthread_jit_write_protect_np(0);
            std::ptr::copy_nonoverlapping(words.as_ptr().cast::<u8>(), at, len);
            pthread_jit_write_protect_np(1);
            sys_icache_invalidate(at.cast(), len);
            self.used += len;
            Some(at)
        }
    }
}

impl Drop for CodeArea {
    fn drop(&mut self) {
        // SAFETY: the mapping made in `new`, unmapped once.
        unsafe { libc::munmap(self.base.as_ptr().cast(), self.size) };
    }
}

/// The most guest instructions in a block.
pub const MAX_BLOCK: usize = 32;

/// The most blocks kept (a block that is not worth translating is kept too, as a note not to try again); past it
/// everything is dropped and made again as needed, so the cache cannot grow with the guest's code.
const MAX_BLOCKS: usize = 1 << 16;

/// What a block's code is called with: the CPU and the guest memory.
type BlockFn = extern "C" fn(*mut Cpu, *mut Memory) -> u32;

struct Block {
    /// `None`: not worth translating, the interpreter runs it.
    entry: Option<BlockFn>,
}

/// Hashes a guest address (or page number): a multiplication, where the standard hasher spends a SipHash.
#[derive(Default)]
struct AddressHasher(u64);

impl std::hash::Hasher for AddressHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn write_u32(&mut self, v: u32) {
        self.0 = (u64::from(v) ^ self.0).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 ^= self.0 >> 29;
    }
}

type Map<V> = HashMap<u32, V, std::hash::BuildHasherDefault<AddressHasher>>;

/// What the translated code's calls into Rust need besides the CPU and the memory.
struct Shared {
    /// The first error an interpreted instruction raised; `run` hands it to the caller.
    error: Option<cpu::Error>,
    /// Counters for `MURAMASA_JIT_STATS` (kept only when `profile` is set): blocks entered, guest instructions run in
    /// them, instructions interpreted inside blocks, loads and stores done by helpers.
    profile: bool,
    blocks: u64,
    instructions: u64,
    interpreted: u64,
    /// The interpreted instructions by class (first halfword, low bits masked).
    classes: HashMap<u16, u64>,
}

/// The dynamic recompiler: translates guest basic blocks to AArch64 and runs them.
pub struct Jit {
    area: CodeArea,
    blocks: Map<Block>,
    /// The blocks made from each watched 4 KiB page of guest code, to drop them when the page is written.
    page_blocks: Map<Vec<u32>>,
    shared: Box<Shared>,
    /// The caller's account of which addresses blocks must avoid; a change flushes every block.
    epoch: u64,
    /// The guest memory the blocks were made from.
    memory_id: u64,
}

/// Runs one instruction the translation has no native form for, through the interpreter. 1: carry on with the
/// next instruction of the block; 2: executed, but the block must end (a branch, an IT block begun, the block's own
/// code written); 0: it failed, and the error waits in `Shared` for `Jit::run` to report.
extern "C" fn step_one(
    cpu: *mut Cpu,
    mem: *mut Memory,
    pc: u32,
    next: u32,
    shared: *mut Shared,
) -> u32 {
    // SAFETY: the block was called with a live, exclusive CPU and memory, and its own `Shared` (owned by the `Jit`)
    // outlives the call.
    let (cpu, mem, shared) = unsafe { (&mut *cpu, &mut *mem, &mut *shared) };
    cpu.r[15] = pc;
    if shared.profile {
        shared.interpreted += 1;
        let op = mem.fetch_u16(pc).unwrap_or(0);
        let class = if op >> 11 >= 0b11101 {
            op & 0xffc0
        } else {
            op & 0xff00
        };
        *shared.classes.entry(class).or_default() += 1;
    }
    match cpu.step(mem) {
        Ok(()) if cpu.r[15] == next && cpu.it == 0 && cpu.thumb => {
            // An instruction that wrote guest code ends the block: the rest may be stale.
            if mem.code_written() {
                2
            } else {
                1
            }
        }
        Ok(()) => 2,
        Err(e) => {
            shared.error = Some(e);
            0
        }
    }
}

/// Offset of guest register `r` in the `Cpu` (Rust is free to reorder fields).
/// Memory access sizes and kinds the translated code asks the helpers for: 0 `u8`, 1 `u16`, 2 `u32`, 3 `i8`, 4 `i16`.
const BYTE: u32 = 0;
const HALF: u32 = 1;
const WORD: u32 = 2;
const SBYTE: u32 = 3;
const SHALF: u32 = 4;

/// Reads for translated code: the value in the low 32 bits, 0 in the high 32; or 1 in the high 32 when the access
/// failed, with the interpreter's error left in `Shared`.
extern "C" fn load(mem: *mut Memory, address: u32, kind: u32, shared: *mut Shared, pc: u32) -> u64 {
    // SAFETY: the block was called with a live memory and owns its `Shared`.
    let (mem, shared) = unsafe { (&*mem, &mut *shared) };
    let value = match kind {
        BYTE => mem.read_u8(address).map(u32::from),
        HALF => mem.read_u16(address).map(u32::from),
        WORD => mem.read_u32(address),
        SBYTE => mem.read_u8(address).map(|v| v as i8 as i32 as u32),
        _ => mem.read_u16(address).map(|v| v as i16 as i32 as u32),
    };
    match value {
        Ok(v) => u64::from(v),
        Err(_) => {
            shared.error = Some(cpu::Error::Access { pc, address });
            1 << 32
        }
    }
}

/// Writes for translated code. High 32 bits of the result: 0 done; 1 failed (error in `Shared`); 2 done, and the
/// store reached the block's own code, so the block ends.
extern "C" fn store(
    mem: *mut Memory,
    address: u32,
    value: u32,
    kind: u32,
    shared: *mut Shared,
    pc: u32,
) -> u64 {
    // SAFETY: as for `load`.
    let (mem, shared) = unsafe { (&mut *mem, &mut *shared) };
    let done = match kind {
        BYTE => mem.write_u8(address, value as u8),
        HALF => mem.write_u16(address, value as u16),
        _ => mem.write_u32(address, value),
    };
    if done.is_err() {
        shared.error = Some(cpu::Error::Access { pc, address });
        return 1 << 32;
    }
    // A store into guest code ends the block: the rest may be stale.
    if mem.code_written() {
        2 << 32
    } else {
        0
    }
}

/// Bit of `words`'s `count_store` argument that makes it a store.
const STORE_WORDS: u32 = 1 << 8;

/// `registers`' flag for a store; the low 16 bits are the register list.
const STORE_REGISTERS: u32 = 1 << 16;
/// What `registers` returns when a load of the pc would leave Thumb state: nothing has been changed, and the
/// interpreter takes the instruction.
const NOT_THUMB: u64 = 3 << 32;

/// `ldm`/`stm`/`push`/`pop` as the interpreter does them: the listed core registers in ascending order at ascending
/// addresses from `address`; a failed load changes no register, stores go in order; core register `base` (16: none)
/// gets `written_back` once every access was done. A loaded pc is returned in the low 32 bits.
extern "C" fn registers(
    mem: *mut Memory,
    address: u32,
    regs: *mut u32,
    list_store: u32,
    shared: *mut Shared,
    pc: u32,
    base: u32,
    written_back: u32,
) -> u64 {
    let (list, store) = (list_store & 0xffff, list_store & STORE_REGISTERS != 0);
    // SAFETY: as for `store`; `regs` points at the CPU's 16 core registers, which the block owns while it runs.
    let (mem, shared, regs) = unsafe {
        (
            &mut *mem,
            &mut *shared,
            std::slice::from_raw_parts_mut(regs, 16),
        )
    };
    let mut loaded = [0u32; 16];
    let mut at = address;
    for n in (0..16).filter(|n| list >> n & 1 != 0) {
        let done = if store {
            mem.write_u32(at, regs[n])
        } else {
            mem.read_u32(at).map(|v| loaded[n] = v)
        };
        if done.is_err() {
            shared.error = Some(cpu::Error::Access { pc, address: at });
            return 1 << 32;
        }
        at = at.wrapping_add(4);
    }
    if !store {
        if list >> 15 & 1 != 0 && loaded[15] & 1 == 0 {
            return NOT_THUMB;
        }
        for n in (0..15).filter(|n| list >> n & 1 != 0) {
            regs[n] = loaded[n];
        }
    }
    if let Some(slot) = regs.get_mut(base as usize) {
        *slot = written_back;
    }
    if store && mem.code_written() {
        2 << 32
    } else {
        u64::from(loaded[15])
    }
}

/// Moves `count` words (the low byte of `count_store`) between memory at `address` and `regs` (VFP registers in the
/// CPU), loading unless `STORE_WORDS` is set: `vldr`, `vstr`, `vldm`, `vstm`. A load changes no register unless every
/// word was read; a store writes the words in order and stops at the first that fails. When the instruction completes,
/// `base` (a core register in the CPU, or null) gets `written_back`. The result is as `store`'s.
extern "C" fn words(
    mem: *mut Memory,
    address: u32,
    regs: *mut u32,
    count_store: u32,
    shared: *mut Shared,
    pc: u32,
    base: *mut u32,
    written_back: u32,
) -> u64 {
    let count = (count_store & 0xff) as usize;
    // SAFETY: as for `store`; `regs` points at `count` words of the CPU's VFP registers, which the block owns while it
    // runs, and the translation checked that they are inside the register file.
    let (mem, shared, regs) = unsafe {
        (
            &mut *mem,
            &mut *shared,
            std::slice::from_raw_parts_mut(regs, count),
        )
    };
    let mut loaded = [0u32; 64];
    for (k, slot) in loaded.iter_mut().take(count).enumerate() {
        let at = address.wrapping_add(4 * k as u32);
        let done = if count_store & STORE_WORDS != 0 {
            mem.write_u32(at, regs[k])
        } else {
            mem.read_u32(at).map(|v| *slot = v)
        };
        if done.is_err() {
            shared.error = Some(cpu::Error::Access { pc, address: at });
            return 1 << 32;
        }
    }
    if count_store & STORE_WORDS == 0 {
        regs.copy_from_slice(&loaded[..count]);
    }
    if !base.is_null() {
        // SAFETY: `base` points at a core register of the same CPU, apart from the VFP registers.
        unsafe { *base = written_back };
    }
    if count_store & STORE_WORDS != 0 && mem.code_written() {
        2 << 32
    } else {
        0
    }
}

/// A modified immediate (the manual's `ThumbExpandImm`): the value and the carry it makes (`None`: the flag stays).
fn expand_immediate(imm12: u32) -> (u32, Option<bool>) {
    let byte = imm12 & 0xff;
    if imm12 >> 10 == 0 {
        let value = match imm12 >> 8 & 3 {
            0 => byte,
            1 => byte << 16 | byte,
            2 => byte << 24 | byte << 8,
            _ => byte * 0x0101_0101,
        };
        (value, None)
    } else {
        let value = (0x80 | (imm12 & 0x7f)).rotate_right(imm12 >> 7);
        (value, Some(value >> 31 != 0))
    }
}

fn reg(r: u32) -> u32 {
    R + 4 * r
}

/// A guest instruction the translation does not run itself, or one that ends a block.
enum Form {
    /// Translated: the code was emitted.
    Native,
    /// Translated and the block ends here.
    Last,
    /// Not translated: ask the interpreter.
    Interpret,
}

struct Compiler<'a> {
    asm: Asm,
    pc: u32,
    /// The length in bytes of the instruction being translated.
    len: u32,
    /// Instructions emitted so far in this block (the index of the one being translated).
    k: u32,
    exit: usize,
    stubs: Vec<(usize, u32)>,
    mem: &'a Memory,
    shared: *mut Shared,
    /// Exit stubs of memory accesses: failure label, end-of-block label, the pc and index of the instruction.
    access_stubs: Vec<(usize, usize, u32, u32, u32)>,
}

/// Where a load or store reads or writes.
#[derive(Clone, Copy)]
enum Address {
    /// A guest register plus a constant.
    Offset(u32, u32),
    /// A guest register minus a constant.
    OffsetDown(u32, u32),
    /// A guest register plus another shifted left by a constant.
    Register(u32, u32, u32),
    /// A constant address.
    Constant(u32),
}

const N: u32 = offset_of!(Cpu, n) as u32;
const Z: u32 = offset_of!(Cpu, z) as u32;
const C: u32 = offset_of!(Cpu, c) as u32;
const V: u32 = offset_of!(Cpu, v) as u32;
const R: u32 = offset_of!(Cpu, r) as u32;
const PC: u32 = R + 4 * 15;
const S: u32 = offset_of!(Cpu, s) as u32;
const FPSCR: u32 = offset_of!(Cpu, fpscr) as u32;

impl Compiler<'_> {
    fn load(&mut self, w: u32, r: u32) {
        self.asm.emit(ldr(w, X19, reg(r)));
    }
    fn store(&mut self, w: u32, r: u32) {
        self.asm.emit(str(w, X19, reg(r)));
    }
    /// Stores the host's N, Z, C and V into the guest's flags.
    fn store_nzcv(&mut self) {
        for (cond, at) in [(MI, N), (EQ, Z), (CS, C), (VS, V)] {
            self.asm.emit(cset(9, cond));
            self.asm.emit(strb(9, X19, at));
        }
    }
    /// Stores N and Z of the host's flags (a logical operation leaves C and V alone).
    fn store_nz(&mut self) {
        for (cond, at) in [(MI, N), (EQ, Z)] {
            self.asm.emit(cset(9, cond));
            self.asm.emit(strb(9, X19, at));
        }
    }
    /// Ends the block with the guest pc `next` after `count` instructions.
    fn leave(&mut self, next: u32, count: u32) {
        self.asm.mov32(8, next);
        self.asm.emit(str(8, X19, PC));
        self.asm.mov32(0, count);
        self.asm.branch(Kind::B, self.exit, 0);
    }
    /// The host's NZCV from the guest's flags.
    fn flags_to_host(&mut self) {
        self.asm.emit(ldrb(8, X19, N));
        self.asm.emit(lsl_imm(8, 8, 31));
        for (at, shift) in [(Z, 30), (C, 29), (V, 28)] {
            self.asm.emit(ldrb(9, X19, at));
            self.asm.emit(orr_lsl(8, 8, 9, shift));
        }
        self.asm.emit(msr_nzcv(8));
    }

    /// Translates the instruction at `self.pc` whose first halfword is `op`, or says it cannot.
    fn native(&mut self, op: u16) -> Form {
        let op = u32::from(op);
        let (rd, rm3) = (op & 7, op >> 3 & 7);
        match op >> 11 {
            // lsls, lsrs, asrs rd, rm, #imm5
            kind @ 0..=2 => {
                let mut imm = op >> 6 & 0x1f;
                if imm == 0 && kind != 0 {
                    imm = 32;
                }
                self.load(8, rm3);
                match (kind, imm) {
                    (0, 0) => {}
                    (0, n) => {
                        self.asm.emit(bit(9, 8, 32 - n));
                        self.asm.emit(strb(9, X19, C));
                        self.asm.emit(lsl_imm(8, 8, n));
                    }
                    (1, 32) => {
                        self.asm.emit(bit(9, 8, 31));
                        self.asm.emit(strb(9, X19, C));
                        self.asm.emit(movz(8, 0, 0));
                    }
                    (1, n) => {
                        self.asm.emit(bit(9, 8, n - 1));
                        self.asm.emit(strb(9, X19, C));
                        self.asm.emit(lsr_imm(8, 8, n));
                    }
                    (_, 32) => {
                        self.asm.emit(bit(9, 8, 31));
                        self.asm.emit(strb(9, X19, C));
                        self.asm.emit(asr_imm(8, 8, 31));
                    }
                    (_, n) => {
                        self.asm.emit(bit(9, 8, n - 1));
                        self.asm.emit(strb(9, X19, C));
                        self.asm.emit(asr_imm(8, 8, n));
                    }
                }
                self.asm.emit(tst(8, 8));
                self.store_nz();
                self.store(8, rd);
                Form::Native
            }
            // adds/subs rd, rn, rm | #imm3
            3 => {
                self.load(8, rm3);
                let sub = op >> 9 & 1 != 0;
                if op >> 10 & 1 != 0 {
                    let imm = op >> 6 & 7;
                    self.asm.emit(if sub {
                        subs_imm(8, 8, imm)
                    } else {
                        adds_imm(8, 8, imm)
                    });
                } else {
                    self.load(9, op >> 6 & 7);
                    self.asm.emit(if sub {
                        subs_reg(8, 8, 9)
                    } else {
                        adds_reg(8, 8, 9)
                    });
                }
                self.store_nzcv();
                self.store(8, rd);
                Form::Native
            }
            // movs, cmp, adds, subs rdn, #imm8
            4..=7 => {
                let rdn = op >> 8 & 7;
                let imm = op & 0xff;
                match op >> 11 & 3 {
                    0 => {
                        self.asm.emit(movz(8, imm, 0));
                        self.asm.emit(strb(31, X19, N));
                        self.asm.emit(movz(9, u32::from(imm == 0), 0));
                        self.asm.emit(strb(9, X19, Z));
                        self.store(8, rdn);
                    }
                    1 => {
                        self.load(8, rdn);
                        self.asm.emit(subs_imm(31, 8, imm));
                        self.store_nzcv();
                    }
                    kind => {
                        self.load(8, rdn);
                        self.asm.emit(if kind == 2 {
                            adds_imm(8, 8, imm)
                        } else {
                            subs_imm(8, 8, imm)
                        });
                        self.store_nzcv();
                        self.store(8, rdn);
                    }
                }
                Form::Native
            }
            // The register ALU group: the forms that need only the host's flags.
            8 if op >> 10 & 1 == 0 => {
                let sub_op = op >> 6 & 0xf;
                // Shifts by register, `adcs`, `sbcs`, `rors`, `muls`: the interpreter does these.
                if matches!(sub_op, 0x2..=0x7 | 0xd) {
                    return Form::Interpret;
                }
                self.load(8, rd);
                self.load(9, rm3);
                match sub_op {
                    0x0 | 0x1 | 0xc | 0xe => {
                        self.asm.emit(match sub_op {
                            0x0 => and_reg(8, 8, 9),
                            0x1 => eor_reg(8, 8, 9),
                            0xc => orr_reg(8, 8, 9),
                            _ => bic_reg(8, 8, 9),
                        });
                        self.asm.emit(tst(8, 8));
                        self.store_nz();
                        self.store(8, rd);
                    }
                    0xf => {
                        self.asm.emit(mvn(8, 9));
                        self.asm.emit(tst(8, 8));
                        self.store_nz();
                        self.store(8, rd);
                    }
                    0x8 => {
                        self.asm.emit(tst(8, 9));
                        self.store_nz();
                    }
                    0x9 => {
                        self.asm.emit(subs_reg(8, 31, 9));
                        self.store_nzcv();
                        self.store(8, rd);
                    }
                    0xa | 0xb => {
                        self.asm.emit(if sub_op == 0xa {
                            subs_reg(31, 8, 9)
                        } else {
                            adds_reg(31, 8, 9)
                        });
                        self.store_nzcv();
                    }
                    _ => unreachable!("filtered above"),
                }
                Form::Native
            }
            // add, cmp, mov with high registers, none of them the pc.
            8 if matches!(op >> 8 & 3, 0..=2) => {
                let rm = op >> 3 & 0xf;
                let rdn = op & 7 | (op >> 7 & 1) << 3;
                if rm == 15 || rdn == 15 {
                    return Form::Interpret;
                }
                match op >> 8 & 3 {
                    0 => {
                        self.load(8, rdn);
                        self.load(9, rm);
                        self.asm.emit(add_reg(8, 8, 9));
                        self.store(8, rdn);
                    }
                    1 => {
                        self.load(8, rdn);
                        self.load(9, rm);
                        self.asm.emit(subs_reg(31, 8, 9));
                        self.store_nzcv();
                    }
                    _ => {
                        self.load(8, rm);
                        self.store(8, rdn);
                    }
                }
                Form::Native
            }
            // ldr rt, [pc, #imm8 * 4]
            0b01001 => {
                let address = (self.pc.wrapping_add(4) & !3).wrapping_add((op & 0xff) * 4);
                self.load_op(WORD, op >> 8 & 7, Address::Constant(address));
                Form::Native
            }
            // Load and store, register offset.
            0b01010 | 0b01011 => {
                let address = Address::Register(rm3, op >> 6 & 7, 0);
                match op >> 9 & 7 {
                    0 => self.store_op(WORD, rd, address),
                    1 => self.store_op(HALF, rd, address),
                    2 => self.store_op(BYTE, rd, address),
                    3 => self.load_op(SBYTE, rd, address),
                    4 => self.load_op(WORD, rd, address),
                    5 => self.load_op(HALF, rd, address),
                    6 => self.load_op(BYTE, rd, address),
                    _ => self.load_op(SHALF, rd, address),
                }
                Form::Native
            }
            // Load and store, immediate offset: word, byte, halfword.
            0b01100..=0b10001 => {
                let imm = op >> 6 & 0x1f;
                let load = op >> 11 & 1 != 0;
                let (kind, scale) = match op >> 12 {
                    6 => (WORD, 4),
                    7 => (BYTE, 1),
                    _ => (HALF, 2),
                };
                let address = Address::Offset(rm3, imm * scale);
                if load {
                    self.load_op(kind, rd, address);
                } else {
                    self.store_op(kind, rd, address);
                }
                Form::Native
            }
            // str/ldr rt, [sp, #imm8 * 4]
            0b10010 | 0b10011 => {
                let address = Address::Offset(13, (op & 0xff) * 4);
                if op >> 11 & 1 == 0 {
                    self.store_op(WORD, op >> 8 & 7, address);
                } else {
                    self.load_op(WORD, op >> 8 & 7, address);
                }
                Form::Native
            }
            // adr rd, label | add rd, sp, #imm8 * 4
            0b10100 => {
                let value = (self.pc.wrapping_add(4) & !3).wrapping_add((op & 0xff) * 4);
                self.asm.mov32(8, value);
                self.store(8, op >> 8 & 7);
                Form::Native
            }
            0b10101 => {
                self.load(8, 13);
                self.asm.emit(adds_imm_nf(8, 8, (op & 0xff) * 4));
                self.store(8, op >> 8 & 7);
                Form::Native
            }
            // add sp, sp, #imm7 * 4 | sub sp, sp, #imm7 * 4
            0b10110 if op >> 8 & 0xf == 0 => {
                self.load(8, 13);
                let imm = (op & 0x7f) * 4;
                self.asm.emit(if op >> 7 & 1 == 0 {
                    adds_imm_nf(8, 8, imm)
                } else {
                    sub_imm(8, 8, imm)
                });
                self.store(8, 13);
                Form::Native
            }
            // bx rm | blx rm, to a Thumb address (anything else is the interpreter's)
            0b01000
                if op >> 10 & 1 == 1 && op >> 8 & 3 == 3 && op & 7 == 0 && op >> 3 & 0xf != 15 =>
            {
                let rm = op >> 3 & 0xf;
                self.load(8, rm);
                let arm = self.asm.label();
                self.asm.branch(Kind::Tbz(0), arm, 8);
                if op >> 7 & 1 != 0 {
                    self.asm.mov32(9, self.pc.wrapping_add(2) | 1);
                    self.store(9, 14);
                }
                self.asm.mov32(9, !1);
                self.asm.emit(and_reg(8, 8, 9));
                self.asm.emit(str(8, X19, PC));
                self.asm.mov32(0, self.k + 1);
                self.asm.branch(Kind::B, self.exit, 0);
                // Not a Thumb target: nothing has been done; the interpreter takes this instruction.
                self.asm.bind(arm);
                self.leave(self.pc, self.k);
                Form::Last
            }
            // b label
            0b11100 => {
                let offset = ((((op & 0x7ff) as i32) << 21) >> 20) as u32;
                let target = self.pc.wrapping_add(4).wrapping_add(offset);
                self.leave(target, self.k + 1);
                Form::Last
            }
            // b<cond> label
            0b11010 | 0b11011 => {
                let cond = op >> 8 & 0xf;
                if cond >= 0xe {
                    return Form::Interpret;
                }
                let target = self
                    .pc
                    .wrapping_add(4)
                    .wrapping_add(((op as u8 as i8) as i32 * 2) as u32);
                self.flags_to_host();
                let taken = self.asm.label();
                self.asm.branch(Kind::Cond(cond), taken, 0);
                self.leave(self.pc.wrapping_add(2), self.k + 1);
                self.asm.bind(taken);
                self.leave(target, self.k + 1);
                Form::Last
            }
            // cbz / cbnz rn, label
            0b10110 | 0b10111 if matches!(op >> 8 & 0xf, 0x1 | 0x3 | 0x9 | 0xb) => {
                let target = self
                    .pc
                    .wrapping_add(4)
                    .wrapping_add((op >> 9 & 1) << 6 | (op >> 3 & 0x1f) << 1);
                self.load(8, rd);
                let taken = self.asm.label();
                let kind = if op >> 11 & 1 != 0 {
                    Kind::Cbnz
                } else {
                    Kind::Cbz
                };
                self.asm.branch(kind, taken, 8);
                self.leave(self.pc.wrapping_add(2), self.k + 1);
                self.asm.bind(taken);
                self.leave(target, self.k + 1);
                Form::Last
            }
            // sxth, sxtb, uxth, uxtb rd, rm
            0b10110 if op >> 8 & 0xf == 2 => {
                let extend =
                    [0x1300_3c00, 0x1300_1c00, 0x5300_3c00, 0x5300_1c00][(op >> 6 & 3) as usize];
                self.load(8, rm3);
                self.asm.emit(extend | 8 << 5 | 8);
                self.store(8, rd);
                Form::Native
            }
            // push {list, lr?}
            0b10110 if op >> 9 & 3 == 2 => {
                let list = op & 0xff | (op >> 8 & 1) << 14;
                let delta = 4 * list.count_ones();
                self.registers_op(
                    true,
                    list,
                    Address::OffsetDown(13, delta),
                    Some((13, delta, false)),
                )
            }
            // pop {list, pc?}
            0b10111 if op >> 9 & 3 == 2 => {
                let list = op & 0xff | (op >> 8 & 1) << 15;
                let delta = 4 * list.count_ones();
                self.registers_op(false, list, Address::Offset(13, 0), Some((13, delta, true)))
            }
            // stmia / ldmia rn!, {list}: a load with the base in its list does not write it back.
            0b11000 | 0b11001 => {
                let (rn, list, load) = (op >> 8 & 7, op & 0xff, op >> 11 & 1 != 0);
                let write_back = !(load && list >> rn & 1 != 0);
                self.registers_op(
                    !load,
                    list,
                    Address::Offset(rn, 0),
                    write_back.then_some((rn, 4 * list.count_ones(), true)),
                )
            }
            _ => Form::Interpret,
        }
    }

    /// A load of `kind` from `[base register + offset]` into `rt` (`base` is a guest register, or `None` for the
    /// constant address `constant`).
    fn load_op(&mut self, kind: u32, rt: u32, address: Address) {
        self.load_op_back(kind, rt, address, None);
    }

    /// A load, and when `write_back` is given its base register `rn` moved by `delta` (up or down) once the load
    /// succeeded; the loaded register is written last, so it wins when it is the base as well.
    fn load_op_back(
        &mut self,
        kind: u32,
        rt: u32,
        address: Address,
        write_back: Option<(u32, u32, bool)>,
    ) {
        self.address(address);
        self.asm.mov_x_from(0, X20);
        self.asm.mov32(2, kind);
        self.asm.mov64(3, self.shared as usize as u64);
        self.asm.mov32(4, self.pc);
        self.asm.mov64(X16, load as *const () as usize as u64);
        self.asm.emit(blr(X16));
        self.after_access();
        if let Some((rn, delta, up)) = write_back {
            self.move_base(rn, delta, up);
        }
        self.store(0, rt);
    }

    fn store_op(&mut self, kind: u32, rt: u32, address: Address) {
        self.store_op_back(kind, rt, address, None);
    }

    /// A store, and when `write_back` is given its base moved once the store succeeded: before a store into the
    /// block's own code ends the block, so that exit sees it too.
    fn store_op_back(
        &mut self,
        kind: u32,
        rt: u32,
        address: Address,
        write_back: Option<(u32, u32, bool)>,
    ) {
        self.address(address);
        self.load(2, rt);
        self.asm.mov_x_from(0, X20);
        self.asm.mov32(3, kind);
        self.asm.mov64(4, self.shared as usize as u64);
        self.asm.mov32(5, self.pc);
        self.asm.mov64(X16, store as *const () as usize as u64);
        self.asm.emit(blr(X16));
        if let Some((rn, delta, up)) = write_back {
            let failed = self.asm.label();
            self.asm.emit(lsr_x32(9, 0));
            self.asm.emit(subs_imm(31, 9, 1));
            self.asm.branch(Kind::Cond(EQ), failed, 0);
            self.move_base(rn, delta, up);
            self.asm.bind(failed);
        }
        self.after_access();
    }

    /// Guest register `rn` plus or minus `delta`; uses `w8`.
    fn move_base(&mut self, rn: u32, delta: u32, up: bool) {
        self.load(8, rn);
        self.asm.emit(if up {
            adds_imm_nf(8, 8, delta)
        } else {
            sub_imm(8, 8, delta)
        });
        self.store(8, rn);
    }

    /// `ldm`/`stm`/`push`/`pop` through `registers`; `write_back` is the base register, the distance and whether it
    /// grows. A load of the pc ends the block, at the loaded address when it is a Thumb one; otherwise the block
    /// leaves before the instruction, which the interpreter then takes.
    fn registers_op(
        &mut self,
        store: bool,
        list: u32,
        address: Address,
        write_back: Option<(u32, u32, bool)>,
    ) -> Form {
        match write_back {
            Some((rn, delta, up)) => {
                self.load(7, rn);
                self.asm.emit(if up {
                    adds_imm_nf(7, 7, delta)
                } else {
                    sub_imm(7, 7, delta)
                });
                self.asm.mov32(6, rn);
            }
            None => self.asm.mov32(6, 16),
        }
        self.address(address);
        self.asm.mov_x_from(0, X20);
        self.asm.emit(add_x_imm(2, X19, R));
        self.asm
            .mov32(3, list | if store { STORE_REGISTERS } else { 0 });
        self.asm.mov64(4, self.shared as usize as u64);
        self.asm.mov32(5, self.pc);
        self.asm.mov64(X16, registers as *const () as usize as u64);
        self.asm.emit(blr(X16));
        if store || list >> 15 & 1 == 0 {
            self.after_access();
            return Form::Native;
        }
        self.asm.emit(lsr_x32(9, 0));
        self.asm.emit(subs_imm(31, 9, (NOT_THUMB >> 32) as u32));
        let thumb = self.asm.label();
        self.asm.branch(Kind::Cond(NE), thumb, 0);
        self.leave(self.pc, self.k);
        self.asm.bind(thumb);
        self.after_access();
        self.asm.mov32(9, !1);
        self.asm.emit(and_reg(8, 0, 9));
        self.asm.emit(str(8, X19, PC));
        self.asm.mov32(0, self.k + 1);
        self.asm.branch(Kind::B, self.exit, 0);
        Form::Last
    }

    /// `ldm`/`stm` (increment after, decrement before; `push.w`/`pop.w`), with the interpreter's limits.
    fn multiple32(&mut self, h: u32, l: u32) -> Form {
        let (rn, load, wback) = (h & 0xf, h >> 4 & 1 != 0, h >> 5 & 1 != 0);
        let (p, u) = (h >> 8 & 1 != 0, h >> 7 & 1 != 0);
        let count = l.count_ones();
        let bad_list = count < 2
            || l >> 13 & 1 != 0
            || (l >> 15 & 1 != 0 && (!load || l >> 14 & 1 != 0))
            || (wback && l >> rn & 1 != 0);
        if p == u || rn == 15 || bad_list {
            return Form::Interpret;
        }
        let address = if u {
            Address::Offset(rn, 0)
        } else {
            Address::OffsetDown(rn, 4 * count)
        };
        self.registers_op(!load, l, address, wback.then_some((rn, 4 * count, u)))
    }

    /// Moves `count` words between `address` and the VFP registers from word `first` of `Cpu::s` on; with
    /// `write_back` (a guest register and what to add to it, or subtract with `false`), the register is updated when the
    /// instruction completes.
    fn words_op(
        &mut self,
        store: bool,
        first: u32,
        count: u32,
        address: Address,
        write_back: Option<(u32, u32, bool)>,
    ) {
        match write_back {
            Some((rn, delta, up)) => {
                self.load(7, rn);
                self.asm.emit(if up {
                    adds_imm_nf(7, 7, delta)
                } else {
                    sub_imm(7, 7, delta)
                });
                self.asm.emit(add_x_imm(6, X19, reg(rn)));
            }
            None => self.asm.mov64(6, 0),
        }
        self.address(address);
        self.asm.mov_x_from(0, X20);
        self.asm.emit(add_x_imm(2, X19, S + 4 * first));
        self.asm
            .mov32(3, count | if store { STORE_WORDS } else { 0 });
        self.asm.mov64(4, self.shared as usize as u64);
        self.asm.mov32(5, self.pc);
        self.asm.mov64(X16, words as *const () as usize as u64);
        self.asm.emit(blr(X16));
        self.after_access();
    }

    /// `vldr`, `vstr`, `vldm`, `vstm` (`vpush` and `vpop` among them), with the interpreter's limits: what it
    /// refuses is left to it.
    fn vfp_memory(&mut self, h: u32, l: u32) -> Form {
        let (rn, load, double) = (h & 0xf, h >> 4 & 1 != 0, l >> 8 & 1 != 0);
        let (d, vd) = (h >> 6 & 1, l >> 12);
        let first = if double {
            (d << 4 | vd) * 2
        } else {
            vd << 1 | d
        };
        let (p, u, w) = (h >> 8 & 1 != 0, h >> 7 & 1 != 0, h >> 5 & 1 != 0);
        let imm = l & 0xff;
        let limit = if double { 64 } else { 32 };
        if p && !w {
            let words = if double { 2 } else { 1 };
            if first + words > limit || (!load && rn == 15) {
                return Form::Interpret;
            }
            let address = if rn == 15 {
                let base = self.pc.wrapping_add(4) & !3;
                Address::Constant(if u {
                    base.wrapping_add(imm * 4)
                } else {
                    base.wrapping_sub(imm * 4)
                })
            } else if u {
                Address::Offset(rn, imm * 4)
            } else {
                Address::OffsetDown(rn, imm * 4)
            };
            self.words_op(!load, first, words, address, None);
            return Form::Native;
        }
        // Increment after, or decrement before with write-back.
        if p == u || (p && !w) || rn == 15 {
            return Form::Interpret;
        }
        if imm == 0 || (double && (!imm.is_multiple_of(2) || imm > 32)) || first + imm > limit {
            return Form::Interpret;
        }
        let start = if u {
            Address::Offset(rn, 0)
        } else {
            Address::OffsetDown(rn, 4 * imm)
        };
        self.words_op(!load, first, imm, start, w.then_some((rn, 4 * imm, u)));
        Form::Native
    }

    /// Loads VFP register word `index` (a single, or the double starting there) into host register `fp`; `x10`
    /// holds the address of `Cpu::s`.
    fn fp_load(&mut self, fp: u32, index: u32, double: bool) {
        self.asm.emit(if double {
            ldr_d(fp, 10, 4 * index)
        } else {
            ldr_s(fp, 10, 4 * index)
        });
    }
    fn fp_store(&mut self, fp: u32, index: u32, double: bool) {
        self.asm.emit(if double {
            str_d(fp, 10, 4 * index)
        } else {
            str_s(fp, 10, 4 * index)
        });
    }

    /// VFP data processing, as `Cpu::vfp_data` does it: the same host operations in the same order, so the results
    /// are the same bits. What the interpreter refuses by the encoding is left to it; what it refuses because of
    /// FPSCR's modes is checked when the code runs, and the instruction then goes to the interpreter.
    fn vfp_data(&mut self, h: u32, l: u32) -> Form {
        let double = l >> 8 & 1 != 0;
        let (p, q, r, s) = (h >> 7 & 1, h >> 5 & 1, h >> 4 & 1, l >> 6 & 1);
        let index =
            |double: bool, v: u32, x: u32| if double { (x << 4 | v) * 2 } else { v << 1 | x };
        let d = index(double, l >> 12, h >> 6 & 1);
        let n = index(double, h & 0xf, l >> 7 & 1);
        let m = index(double, l & 0xf, l >> 5 & 1);
        let (opc2, bit7) = (h & 0xf, l >> 7 & 1 != 0);
        let other = p == 1 && q == 1 && r == 1;
        // What the interpreter accepts (the modes apart).
        let accepted = if !other {
            matches!((p, q, r), (0, _, _)) || (p, q, r, l >> 6 & 1) == (1, 0, 0, 0)
        } else if s == 0 {
            l & 0xe0 == 0
        } else {
            match opc2 {
                0 | 1 | 4 | 8 | 12 | 13 => true,
                5 => l & 0xf == 0 && l >> 5 & 1 == 0,
                7 => bit7,
                _ => false,
            }
        };
        if !accepted {
            return Form::Interpret;
        }
        self.asm.emit(ldr(9, X19, FPSCR));
        self.asm.emit(tst_fpscr_modes(9));
        let (slow, done) = (self.asm.label(), self.asm.label());
        self.asm.branch(Kind::Cond(NE), slow, 0);
        self.asm.emit(add_x_imm(10, X19, S));
        if !other {
            let op = l >> 6 & 1 != 0;
            self.fp_load(1, n, double);
            self.fp_load(2, m, double);
            match (p, q, r) {
                (0, 0, negate_acc) => {
                    // vmla, vmls, vnmla, vnmls: (-)acc +/- x * y, rounded twice
                    self.fp_load(0, d, double);
                    if negate_acc == 1 {
                        self.asm.emit(fp1(FNEG, double, 0, 0));
                    }
                    // FPAdd(acc, product) or FPAdd(acc, FPNeg(product)): the order of the operands picks the NaN.
                    self.asm.emit(fp2(FMUL, double, 3, 1, 2));
                    if op {
                        self.asm.emit(fp1(FNEG, double, 3, 3));
                    }
                    self.asm.emit(fp2(FADD, double, 0, 0, 3));
                }
                (0, 1, 0) => {
                    self.asm.emit(fp2(FMUL, double, 0, 1, 2));
                    if op {
                        self.asm.emit(fp1(FNEG, double, 0, 0));
                    }
                }
                (0, 1, 1) => self
                    .asm
                    .emit(fp2(if op { FSUB } else { FADD }, double, 0, 1, 2)),
                _ => self.asm.emit(fp2(FDIV, double, 0, 1, 2)),
            }
            self.fp_store(0, d, double);
        } else if s == 0 {
            let imm8 = (h & 0xf) << 4 | (l & 0xf);
            let bits = cpu::vfp_immediate(imm8, double);
            self.asm.mov32(8, bits as u32);
            self.asm.emit(str(8, X19, S + 4 * d));
            if double {
                self.asm.mov32(8, (bits >> 32) as u32);
                self.asm.emit(str(8, X19, S + 4 * (d + 1)));
            }
        } else {
            match (opc2, bit7) {
                (0, false) => {
                    self.fp_load(0, m, double);
                    self.fp_store(0, d, double);
                }
                (0 | 1, _) => {
                    let op = match (opc2, bit7) {
                        (0, _) => FABS,
                        (_, false) => FNEG,
                        _ => FSQRT,
                    };
                    self.fp_load(1, m, double);
                    self.asm.emit(fp1(op, double, 0, 1));
                    self.fp_store(0, d, double);
                }
                (4 | 5, _) => {
                    self.fp_load(0, d, double);
                    if opc2 == 5 {
                        self.asm.emit(fcmp_zero(double, 0));
                    } else {
                        self.fp_load(1, m, double);
                        self.asm.emit(fcmp(double, 0, 1));
                    }
                    // The comparison's NZCV goes to FPSCR's top four bits.
                    self.asm.emit(mrs_nzcv(9));
                    self.asm.emit(lsr_imm(9, 9, 28));
                    self.asm.emit(ldr(8, X19, FPSCR));
                    self.asm.emit(bfi(8, 9, 28, 4));
                    self.asm.emit(str(8, X19, FPSCR));
                }
                _ => {
                    let (vd, d1, vm, m1) = (l >> 12, h >> 6 & 1, l & 0xf, l >> 5 & 1);
                    let (single_d, single_m) = (index(false, vd, d1), index(false, vm, m1));
                    let (double_d, double_m) = (index(true, vd, d1), index(true, vm, m1));
                    match opc2 {
                        7 => {
                            if double {
                                self.fp_load(1, double_m, true);
                                self.asm.emit(fcvt_to_single(0, 1));
                                self.fp_store(0, single_d, false);
                            } else {
                                self.fp_load(1, single_m, false);
                                self.asm.emit(fcvt_to_double(0, 1));
                                self.fp_store(0, double_d, true);
                            }
                        }
                        8 => {
                            self.asm.emit(ldr(8, X19, S + 4 * single_m));
                            self.asm.emit(cvtf(bit7, double, 0, 8));
                            if double {
                                self.fp_store(0, double_d, true);
                            } else {
                                self.fp_store(0, single_d, false);
                            }
                        }
                        _ => {
                            // To an integer, through a double: rounded to nearest unless bit 7 asks toward zero.
                            if double {
                                self.fp_load(1, double_m, true);
                            } else {
                                self.fp_load(1, single_m, false);
                                self.asm.emit(fcvt_to_double(1, 1));
                            }
                            if !bit7 {
                                self.asm.emit(frintn_d(1, 1));
                            }
                            self.asm.emit(fcvtz_d(opc2 == 13, 8, 1));
                            self.asm.emit(str(8, X19, S + 4 * single_d));
                        }
                    }
                }
            }
        }
        self.asm.branch(Kind::B, done, 0);
        self.asm.bind(slow);
        self.interpret(4);
        self.asm.bind(done);
        Form::Native
    }

    /// Loads guest doubleword `first` (and the next one when `quad`) into host vector register `v`; `x10` holds the
    /// address of `Cpu::s`.
    fn vector_load(&mut self, v: u32, first: u32, quad: bool) {
        self.asm.emit(if quad {
            ldr_q(v, 10, 8 * first)
        } else {
            ldr_d(v, 10, 8 * first)
        });
    }
    fn vector_store(&mut self, v: u32, first: u32, quad: bool) {
        self.asm.emit(if quad {
            str_q(v, 10, 8 * first)
        } else {
            str_d(v, 10, 8 * first)
        });
    }

    /// NEON data processing the host does the same way: single-precision `vadd`, `vsub`, `vmul`, `vmla`, `vmls`
    /// (also by a scalar) and the bitwise operations. Floating point runs under the standard FPSCR value, as Advanced
    /// SIMD does whatever FPSCR holds: the host's FPCR gets flush-to-zero and default NaN for the instruction (round
    /// to nearest), then its own value back. Everything else is the interpreter's.
    fn neon(&mut self, h: u32, l: u32) -> Form {
        let (u, a, b, c) = (h >> 12 & 1, h >> 3 & 0x1f, l >> 8 & 0xf, l >> 4 & 0xf);
        let quad = l >> 6 & 1 != 0;
        let rd = (h >> 6 & 1) << 4 | l >> 12;
        let rn = (l >> 7 & 1) << 4 | (h & 0xf);
        let rm = (l >> 5 & 1) << 4 | (l & 0xf);
        let misaligned = quad && (rd | rn | rm) & 1 != 0;
        let size = h >> 4 & 3;
        if a & 0b10110 == 0b10110 && c & 1 == 0 && u == 0 {
            return Form::Interpret; // vext
        }
        if a & 0b10000 == 0 && b == 1 && c & 1 == 1 {
            if misaligned {
                return Form::Interpret;
            }
            let op =
                [[VAND, VBIC, VORR, VORN], [VEOR, VBSL, VBIT, VBIF]][u as usize][size as usize];
            self.asm.emit(add_x_imm(10, X19, S));
            self.vector_load(1, rn, quad);
            self.vector_load(2, rm, quad);
            self.vector_load(0, rd, quad);
            // vbsl, vbit, vbif read the destination as well; the host's bsl, bit, bif are the same selections.
            self.asm.emit(vec3(op, quad, 0, 1, 2));
            self.vector_store(0, rd, quad);
            return Form::Native;
        }
        if a & 0b10111 == 0b10000 && c & 0b1001 == 1 {
            return Form::Interpret; // modified immediate
        }
        if a & 0b10000 != 0 && a & 0b10110 != 0b10110 && c & 0b0101 == 0b0100 {
            // By a scalar: the float forms (vmla, vmls, vmul .f32) only. The Q bit sits where U does elsewhere.
            let quad = h >> 12 & 1 != 0;
            let opcode = l >> 8 & 0xf;
            let rn = (l >> 7 & 1) << 4 | (h & 0xf);
            if quad && (rd | rn) & 1 != 0 || size != 2 || !matches!(opcode, 1 | 5 | 9) {
                return Form::Interpret;
            }
            let (scalar, index) = (l & 0xf, l >> 5 & 1);
            self.fpcr_standard();
            self.vector_load(1, rn, quad);
            self.vector_load(2, scalar, false);
            self.asm.emit(vfmul_element(quad, 3, 1, 2, index));
            match opcode >> 2 {
                0 | 1 => {
                    self.vector_load(0, rd, quad);
                    let op = if opcode >> 2 == 0 { VFADD } else { VFSUB };
                    self.asm.emit(vec3(op, quad, 0, 0, 3));
                    self.vector_store(0, rd, quad);
                }
                _ => self.vector_store(3, rd, quad),
            }
            self.fpcr_restore();
            return Form::Native;
        }
        // Three registers of the same length, single precision: vadd/vsub, vmla/vmls (U = 0), vmul (U = 1).
        let sub = size >> 1 & 1 != 0;
        let float = a & 0b10000 == 0 && b == 13 && size & 1 == 0 && (u == 0 || c & 1 == 1 && !sub);
        if !float || misaligned {
            return Form::Interpret;
        }
        self.fpcr_standard();
        self.vector_load(1, rn, quad);
        self.vector_load(2, rm, quad);
        match (c & 1, u) {
            (0, _) => {
                self.asm
                    .emit(vec3(if sub { VFSUB } else { VFADD }, quad, 0, 1, 2));
                self.vector_store(0, rd, quad);
            }
            (_, 0) => {
                // The product is rounded (and flushed) before the accumulation: not fused.
                self.asm.emit(vec3(VFMUL, quad, 3, 1, 2));
                self.vector_load(0, rd, quad);
                self.asm
                    .emit(vec3(if sub { VFSUB } else { VFADD }, quad, 0, 0, 3));
                self.vector_store(0, rd, quad);
            }
            _ => {
                self.asm.emit(vec3(VFMUL, quad, 0, 1, 2));
                self.vector_store(0, rd, quad);
            }
        }
        self.fpcr_restore();
        Form::Native
    }

    /// Saves the host's FPCR in `x11` and sets the standard FPSCR value's modes (flush-to-zero, default NaN, round to
    /// nearest); `x10` gets the address of `Cpu::s`.
    fn fpcr_standard(&mut self) {
        self.asm.emit(mrs_fpcr(11));
        self.asm.mov32(12, 0x0300_0000);
        self.asm.emit(msr_fpcr(12));
        self.asm.emit(add_x_imm(10, X19, S));
    }
    fn fpcr_restore(&mut self) {
        self.asm.emit(msr_fpcr(11));
    }

    /// `vmov Sn, Rt`, `vmov Rt, Sn`, `vmsr fpscr, Rt`, `vmrs Rt, fpscr` and `vmrs APSR_nzcv, fpscr`; the lane
    /// moves and `vdup` are the interpreter's.
    fn vfp_move(&mut self, h: u32, l: u32) -> Form {
        let rt = l >> 12;
        let to_core = h >> 4 & 1 != 0;
        if l & 0x0f7f == 0x0a10 && h & 0xffe0 == 0xee00 {
            if matches!(rt, 13 | 15) {
                return Form::Interpret;
            }
            let sn = (h & 0xf) << 1 | (l >> 7 & 1);
            if to_core {
                self.asm.emit(ldr(8, X19, S + 4 * sn));
                self.store(8, rt);
            } else {
                self.load(8, rt);
                self.asm.emit(str(8, X19, S + 4 * sn));
            }
            return Form::Native;
        }
        if l & 0x0fff == 0x0a10 && h & 0xffef == 0xeee1 {
            match (to_core, rt) {
                (false, 13 | 15) | (true, 13) => return Form::Interpret,
                (false, _) => {
                    self.load(8, rt);
                    self.asm.emit(str(8, X19, FPSCR));
                }
                (true, 15) => {
                    self.asm.emit(ldr(8, X19, FPSCR));
                    for (at, which) in [(N, 31), (Z, 30), (C, 29), (V, 28)] {
                        self.asm.emit(bit(9, 8, which));
                        self.asm.emit(strb(9, X19, at));
                    }
                }
                (true, _) => {
                    self.asm.emit(ldr(8, X19, FPSCR));
                    self.store(8, rt);
                }
            }
            return Form::Native;
        }
        Form::Interpret
    }

    /// Puts the address in `w1`.
    fn address(&mut self, address: Address) {
        match address {
            Address::Offset(base, imm) => {
                self.load(1, base);
                if imm != 0 {
                    self.asm.emit(adds_imm_nf(1, 1, imm));
                }
            }
            Address::OffsetDown(base, imm) => {
                self.load(1, base);
                if imm != 0 {
                    self.asm.emit(sub_imm(1, 1, imm));
                }
            }
            Address::Register(base, index, shift) => {
                self.load(1, base);
                self.load(9, index);
                self.asm.emit(add_reg_lsl(1, 1, 9, shift));
            }
            Address::Constant(c) => self.asm.mov32(1, c),
        }
    }

    /// After a helper: a failure leaves the block with the error; a store into the block's own code ends it.
    fn after_access(&mut self) {
        self.asm.emit(lsr_x32(9, 0));
        let carry_on = self.asm.label();
        self.asm.branch(Kind::Cbz, carry_on, 9);
        let (fail, ends) = (self.asm.label(), self.asm.label());
        self.asm.emit(subs_imm(31, 9, 1));
        self.asm.branch(Kind::Cond(EQ), fail, 0);
        self.asm.branch(Kind::B, ends, 0);
        self.access_stubs
            .push((fail, ends, self.pc, self.k, self.len));
        self.asm.bind(carry_on);
    }

    /// Translates the 32-bit instruction at `self.pc` (halfwords `h`, `l`), or says it cannot.
    fn native32(&mut self, h: u16, l: u16) -> Form {
        let (h32, l32) = (u32::from(h), u32::from(l));
        // NEON data processing, as the interpreter routes it.
        if h & 0xef00 == 0xef00 {
            return self.neon(h32, l32);
        }
        let (rn, rd) = (h32 & 0xf, l32 >> 8 & 0xf);
        // Load and store with a 12-bit offset or a register offset (the other forms, with write-back, are the
        // interpreter's).
        if h & 0xfe00 == 0xf800 {
            let (signed, imm12_form, size, load) = (
                h >> 8 & 1 != 0,
                h >> 7 & 1 != 0,
                h >> 5 & 3,
                h >> 4 & 1 != 0,
            );
            let rt = l32 >> 12;
            if size == 3 || (signed && (!load || size == 2)) || rt == 15 {
                return Form::Interpret;
            }
            let mut write_back = None;
            let address = if rn == 15 {
                // Only the literal loads; the interpreter refuses a store relative to the pc.
                if !load {
                    return Form::Interpret;
                }
                let base = self.pc.wrapping_add(4) & !3;
                let imm12 = l32 & 0xfff;
                Address::Constant(if imm12_form {
                    base.wrapping_add(imm12)
                } else {
                    base.wrapping_sub(imm12)
                })
            } else if imm12_form {
                Address::Offset(rn, l32 & 0xfff)
            } else if l >> 6 & 0x3f == 0 && !matches!(l & 0xf, 13 | 15) {
                Address::Register(rn, l32 & 0xf, l32 >> 4 & 3)
            } else if l >> 11 & 1 != 0 {
                // An 8-bit offset, before (P) or after the access, added (U) or taken away, written back (W).
                let (p, u, w) = (l >> 10 & 1 != 0, l >> 9 & 1 != 0, l >> 8 & 1 != 0);
                if !w && (u || !p) {
                    return Form::Interpret; // unprivileged form, or another instruction
                }
                let imm8 = l32 & 0xff;
                if w {
                    write_back = Some((rn, imm8, u));
                }
                match (p, u) {
                    (false, _) => Address::Offset(rn, 0),
                    (true, true) => Address::Offset(rn, imm8),
                    (true, false) => Address::OffsetDown(rn, imm8),
                }
            } else {
                return Form::Interpret;
            };
            let kind = match (size, signed) {
                (0, false) => BYTE,
                (0, true) => SBYTE,
                (1, false) => HALF,
                (1, true) => SHALF,
                _ => WORD,
            };
            if load {
                self.load_op_back(kind, rt, address, write_back);
            } else {
                self.store_op_back(kind, rt, address, write_back);
            }
            return Form::Native;
        }
        // ldm / stm (the 0xe8xx/0xe9xx forms with bit 6 clear; srs and rfe are refused there as p == u)
        if h & 0xfe40 == 0xe800 {
            return self.multiple32(h32, l32);
        }
        // VFP data processing, and the transfers between core and VFP registers or FPSCR.
        if h & 0xff00 == 0xee00 && l & 0x0e10 == 0x0a00 {
            return self.vfp_data(h32, l32);
        }
        if h & 0xff00 == 0xee00 && l & 0x0e10 == 0x0a10 {
            return self.vfp_move(h32, l32);
        }
        // VFP loads and stores (coprocessors 10 and 11); the transfers between two core registers and a VFP
        // register are the interpreter's.
        if h & 0xfe00 == 0xec00 && l & 0x0e00 == 0x0a00 && h & 0xffe0 != 0xec40 {
            return self.vfp_memory(h32, l32);
        }
        // The barrier instructions are not branches.
        if h == 0xf3bf {
            return Form::Interpret;
        }
        let op1 = h >> 11 & 3;
        if op1 == 2 && l >> 15 == 1 {
            return self.branch32(h32, l32);
        }
        if op1 == 2 && l >> 15 == 0 {
            let imm12 = (h32 >> 10 & 1) << 11 | (l32 >> 12 & 7) << 8 | (l32 & 0xff);
            if h >> 9 & 1 == 0 {
                return self.modified_immediate(h32, l32, imm12);
            }
            // Plain binary immediate: addw, subw, movw, movt.
            return match h >> 4 & 0x1f {
                kind @ (0 | 10) if rn != 15 && rd != 15 => {
                    self.load(8, rn);
                    self.asm.emit(if kind == 0 {
                        adds_imm_nf(8, 8, imm12)
                    } else {
                        sub_imm(8, 8, imm12)
                    });
                    self.store(8, rd);
                    Form::Native
                }
                4 if rd != 15 && rd != 13 => {
                    self.asm.mov32(8, (h32 & 0xf) << 12 | imm12);
                    self.store(8, rd);
                    Form::Native
                }
                12 if rd != 15 && rd != 13 => {
                    // movt: the high half from the instruction, the low half kept.
                    let imm16 = (h32 & 0xf) << 12 | imm12;
                    self.load(8, rd);
                    self.asm.emit(movk(8, imm16, 1));
                    self.store(8, rd);
                    Form::Native
                }
                _ => Form::Interpret,
            };
        }
        Form::Interpret
    }

    /// `b.w`, `b<cond>.w` and `bl` (not `blx`, which changes state).
    fn branch32(&mut self, h: u32, l: u32) -> Form {
        let (s, j1, j2) = (h >> 10 & 1, l >> 13 & 1, l >> 11 & 1);
        let sign = |value: u32, bits: u32| ((value << (32 - bits)) as i32 >> (32 - bits)) as u32;
        let base = self.pc.wrapping_add(4);
        match (l >> 14 & 1, l >> 12 & 1) {
            (0, 0) => {
                let cond = h >> 6 & 0xf;
                if cond >= 0xe {
                    return Form::Interpret;
                }
                let offset = sign(
                    s << 20 | j2 << 19 | j1 << 18 | (h & 0x3f) << 12 | (l & 0x7ff) << 1,
                    21,
                );
                self.flags_to_host();
                let taken = self.asm.label();
                self.asm.branch(Kind::Cond(cond), taken, 0);
                self.leave(base, self.k + 1);
                self.asm.bind(taken);
                self.leave(base.wrapping_add(offset), self.k + 1);
                Form::Last
            }
            (link, 1) => {
                let (i1, i2) = (1 ^ (j1 ^ s), 1 ^ (j2 ^ s));
                let offset = sign(
                    s << 24 | i1 << 23 | i2 << 22 | (h & 0x3ff) << 12 | (l & 0x7ff) << 1,
                    25,
                );
                if link == 1 {
                    self.asm.mov32(9, base | 1);
                    self.store(9, 14);
                }
                self.leave(base.wrapping_add(offset), self.k + 1);
                Form::Last
            }
            _ => Form::Interpret,
        }
    }

    /// Data processing with a modified immediate: the operations with the host's own forms.
    fn modified_immediate(&mut self, h: u32, l: u32, imm12: u32) -> Form {
        let (rn, rd) = (h & 0xf, l >> 8 & 0xf);
        let set_flags = h >> 4 & 1 != 0;
        let op = h >> 5 & 0xf;
        let test = rd == 15 && set_flags;
        // What the interpreter refuses, or does not do the plain way, is its.
        if !matches!(op, 0 | 1 | 2 | 3 | 4 | 8 | 13 | 14)
            || (test && !matches!(op, 0 | 4 | 8 | 13))
            || (rd == 15 && !test)
            || (rd == 13 && !matches!(op, 8 | 13))
            || (rn == 15 && !matches!(op, 2 | 3))
        {
            return Form::Interpret;
        }
        let (imm, carry) = expand_immediate(imm12);
        self.asm.mov32(9, imm);
        if rn != 15 {
            self.load(8, rn);
        }
        match op {
            0 | 1 | 2 | 3 | 4 => {
                let move_form = rn == 15;
                match (op, move_form) {
                    (2, true) => self.asm.emit(mov_w(8, 9)),
                    (3, true) => self.asm.emit(mvn(8, 9)),
                    (0, _) => self.asm.emit(and_reg(8, 8, 9)),
                    (1, _) => self.asm.emit(bic_reg(8, 8, 9)),
                    (2, _) => self.asm.emit(orr_reg(8, 8, 9)),
                    (3, _) => self.asm.emit(orn_reg(8, 8, 9)),
                    _ => self.asm.emit(eor_reg(8, 8, 9)),
                }
                if set_flags {
                    self.asm.emit(tst(8, 8));
                    self.store_nz();
                    if let Some(c) = carry {
                        self.asm.emit(movz(9, u32::from(c), 0));
                        self.asm.emit(strb(9, X19, C));
                    }
                }
            }
            _ => {
                // add, sub, rsb (`cmn` and `cmp` are the flag-only forms of add and sub).
                let rev = op == 14;
                let (a, b) = if rev { (9, 8) } else { (8, 9) };
                let word = match (op, set_flags) {
                    (8, false) => add_reg(8, a, b),
                    (8, true) => adds_reg(if test { 31 } else { 8 }, a, b),
                    (_, false) => sub_reg(8, a, b),
                    (_, true) => subs_reg(if test { 31 } else { 8 }, a, b),
                };
                self.asm.emit(word);
                if set_flags {
                    self.store_nzcv();
                }
            }
        }
        if !test {
            self.store(8, rd);
        }
        Form::Native
    }

    /// Emits a call to the interpreter for the instruction at `self.pc`, `length` bytes long.
    fn interpret(&mut self, length: u32) {
        self.asm.emit(mov_x(0, X19));
        self.asm.emit(mov_x(1, X20));
        self.asm.mov32(2, self.pc);
        self.asm.mov32(3, self.pc.wrapping_add(length));
        self.asm.mov64(4, self.shared as usize as u64);
        self.asm.mov64(X16, step_one as *const () as usize as u64);
        self.asm.emit(blr(X16));
        // 1 carries on; anything else leaves the block with the count of instructions executed.
        self.asm.emit(subs_imm(31, 0, 1));
        let stub = self.asm.label();
        self.asm.branch(Kind::Cond(NE), stub, 0);
        self.stubs.push((stub, self.k));
    }
}

impl Jit {
    /// `None` when the system gives no executable memory.
    pub fn new() -> Option<Jit> {
        Some(Jit {
            area: CodeArea::new(8 << 20)?,
            blocks: Map::default(),
            page_blocks: Map::default(),
            shared: Box::new(Shared {
                error: None,
                profile: std::env::var_os("MURAMASA_JIT_STATS").is_some(),
                blocks: 0,
                instructions: 0,
                interpreted: 0,
                classes: HashMap::new(),
            }),
            epoch: 0,
            memory_id: 0,
        })
    }

    /// What the translated code has done so far, when `MURAMASA_JIT_STATS` is set: blocks entered, instructions run in
    /// them, instructions interpreted inside them, and the most interpreted classes of instruction.
    pub fn stats(&self) -> Option<String> {
        let s = &*self.shared;
        if !s.profile {
            return None;
        }
        let mut classes: Vec<_> = s.classes.iter().collect();
        classes.sort_by(|a, b| b.1.cmp(a.1));
        let top: Vec<String> = classes
            .iter()
            .take(24)
            .map(|(c, n)| format!("{c:04x}:{n}"))
            .collect();
        Some(format!(
            "jit: {} blocks, {} instructions ({:.1} a block), {} interpreted ({:.0} %); top interpreted {}",
            s.blocks,
            s.instructions,
            s.instructions as f64 / s.blocks.max(1) as f64,
            s.interpreted,
            100.0 * s.interpreted as f64 / s.instructions.max(1) as f64,
            top.join(" ")
        ))
    }

    /// Drops every block and the code made for them.
    fn flush(&mut self) {
        self.blocks.clear();
        self.page_blocks.clear();
        self.area.reset();
    }

    /// Translates the block at `pc`. `avoid(pc)` says an address the block must stop in front of (it holds a
    /// native routine or an import stub, which the caller handles).
    fn compile(
        &mut self,
        pc: u32,
        memory: &mut Memory,
        avoid: &dyn Fn(u32) -> bool,
    ) -> Option<Block> {
        let mut halfwords = 0u32;
        let mut c = Compiler {
            asm: Asm::new(),
            pc,
            len: 2,
            k: 0,
            exit: 0,
            stubs: Vec::new(),
            mem: memory,
            shared: &mut *self.shared,
            access_stubs: Vec::new(),
        };
        c.exit = c.asm.label();
        c.asm.emit(PROLOGUE_1);
        c.asm.emit(PROLOGUE_2);
        c.asm.emit(mov_x(X19, 0));
        c.asm.emit(mov_x(X20, 1));
        let mut ended = false;
        while (c.k as usize) < MAX_BLOCK && !ended {
            // A block never wraps past the last guest address: its code is one linear interval.
            if c.k > 0 && (avoid(c.pc) || c.pc < pc) {
                break;
            }
            let op = c.mem.fetch_u16(c.pc).ok()?;
            let length = if op >> 11 >= 0b11101 { 4 } else { 2 };
            let second = if length == 4 {
                c.mem.fetch_u16(c.pc.wrapping_add(2)).ok()?
            } else {
                0
            };
            halfwords += length / 2;
            c.len = length;
            let form = if length == 2 {
                c.native(op)
            } else {
                c.native32(op, second)
            };
            match form {
                Form::Native => {}
                Form::Last => ended = true,
                Form::Interpret => c.interpret(length),
            }
            c.pc = c.pc.wrapping_add(length);
            c.k += 1;
            // An instruction the interpreter ran may have branched: its exit stub copes.
        }
        if !ended {
            let (next, count) = (c.pc, c.k);
            c.leave(next, count);
        }
        // The shared exit: restore and return; `w0` holds the instruction count.
        let exit = c.exit;
        c.asm.bind(exit);
        c.asm.emit(EPILOGUE_1);
        c.asm.emit(EPILOGUE_2);
        c.asm.emit(RET);
        // The memory accesses' stubs: leaving with the error (the instruction did not complete), or after a store
        // that reached the block's own code (it completed; the next pc is the next instruction's).
        for (fail, ends, pc, k, len) in std::mem::take(&mut c.access_stubs) {
            c.asm.bind(fail);
            c.asm.mov32(8, pc);
            c.asm.emit(str(8, X19, PC));
            c.asm.mov32(0, k);
            c.asm.branch(Kind::B, exit, 0);
            c.asm.bind(ends);
            c.asm.mov32(8, pc.wrapping_add(len));
            c.asm.emit(str(8, X19, PC));
            c.asm.mov32(0, k + 1);
            c.asm.branch(Kind::B, exit, 0);
        }
        // The interpreter stubs: `w0` is 0 (not executed) or 2 (executed, and the block ends).
        for (label, k) in std::mem::take(&mut c.stubs) {
            c.asm.bind(label);
            c.asm.mov32(1, k);
            c.asm.emit(add_reg_lsr(0, 1, 0, 1));
            c.asm.branch(Kind::B, exit, 0);
        }
        let words = c.asm.finish();
        // The pages the block's guest code is on are watched: a write to one drops the block.
        let last = pc.wrapping_add(2 * halfwords.max(1) - 1);
        let entry = if halfwords < 2 {
            None
        } else {
            let at = self.area.append(&words)?;
            // SAFETY: `at` is the start of the code just generated for the `BlockFn` signature.
            Some(unsafe { std::mem::transmute::<*const u8, BlockFn>(at) })
        };
        let pages = [pc >> 12, last >> 12];
        for (i, &page) in pages.iter().enumerate() {
            if i == 1 && pages[0] == page {
                break;
            }
            memory.watch_code(page << 12);
            self.page_blocks.entry(page).or_default().push(pc);
        }
        Some(Block { entry })
    }

    /// Runs the block at the guest pc in `cpu` (Thumb state, outside an IT block, which the caller checked), and
    /// returns the number of guest instructions it executed (0 when the interpreter has to run this instruction)
    /// and the error that ended it, if an instruction failed. `epoch` names the caller's current idea of which
    /// addresses `avoid` refuses; when it changes, every block is made again.
    pub fn run(
        &mut self,
        cpu: &mut Cpu,
        memory: &mut Memory,
        epoch: u64,
        avoid: &dyn Fn(u32) -> bool,
    ) -> (u32, Option<cpu::Error>) {
        // Blocks belong to the memory they were made from: another one starts again.
        if epoch != self.epoch || memory.id() != self.memory_id {
            self.epoch = epoch;
            self.memory_id = memory.id();
            self.flush();
        }
        if memory.code_written() {
            let (pages, everything) = memory.take_code_writes();
            if everything {
                self.flush();
            }
            for page in pages {
                for pc in self.page_blocks.remove(&page).unwrap_or_default() {
                    self.blocks.remove(&pc);
                }
            }
        }
        let pc = cpu.r[15];
        if !self.blocks.contains_key(&pc) {
            if self.area.free() < 64 * 1024 || self.blocks.len() >= MAX_BLOCKS {
                self.flush();
            }
            let Some(block) = self.compile(pc, memory, avoid) else {
                return (0, None);
            };
            self.blocks.insert(pc, block);
        }
        match self.blocks[&pc].entry {
            Some(entry) => {
                let n = entry(cpu, memory);
                if self.shared.profile {
                    self.shared.blocks += 1;
                    self.shared.instructions += u64::from(n);
                }
                (n, self.shared.error.take())
            }
            None => (0, None),
        }
    }

    /// Runs blocks one after another, as [`Jit::run`] runs one, never more than `budget` instructions: a block
    /// starts only while a whole one still fits in what is left (none when `budget` is under [`MAX_BLOCK`]), so a caller that keeps time slices by instruction counts sees
    /// the same boundaries. Stops at an error, at an address to avoid, out of Thumb state or inside an IT block, and
    /// where no block can be made. Returns the instructions run and the error of the one that failed.
    pub fn run_chain(
        &mut self,
        cpu: &mut Cpu,
        memory: &mut Memory,
        epoch: u64,
        avoid: &dyn Fn(u32) -> bool,
        budget: u64,
    ) -> (u64, Option<cpu::Error>) {
        let mut total = 0u64;
        // The same conditions before the first block as before every other: nothing runs when one fails.
        while budget.saturating_sub(total) >= MAX_BLOCK as u64
            && cpu.thumb
            && cpu.it == 0
            && !avoid(cpu.r[15])
        {
            let (n, failure) = self.run(cpu, memory, epoch, avoid);
            total += u64::from(n);
            if failure.is_some() || n == 0 {
                return (total, failure);
            }
        }
        (total, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_code_runs() {
        let mut area = CodeArea::new(4096).expect("executable memory");
        // add w0, w0, #5 ; ret
        let f = area.append(&[0x1100_1400, 0xd65f_03c0]).unwrap();
        let f: extern "C" fn(u32) -> u32 = unsafe { std::mem::transmute(f) };
        assert_eq!(f(37), 42);
    }

    #[test]
    fn a_full_area_refuses() {
        // The page is 16 KiB here and 4 KiB elsewhere: ask the area.
        let mut area = CodeArea::new(4096).unwrap();
        let words = area.free() / 4;
        assert!(area.append(&vec![0xd65f_03c0; words + 1]).is_none());
        assert!(area.append(&vec![0xd65f_03c0; words]).is_some());
        assert!(area.append(&[0xd65f_03c0]).is_none());
    }

    const CODE: u32 = 0x8100_0000;
    const DATA: u32 = 0x2000_0000;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 16) as u32
        }
        fn below(&mut self, n: u32) -> u32 {
            self.next() % n
        }
        fn value(&mut self) -> u32 {
            match self.below(6) {
                0 => 0,
                1 => 0xffff_ffff,
                2 => 0x8000_0000,
                3 => 0x7fff_ffff,
                4 => self.below(40),
                _ => self.next(),
            }
        }
    }

    /// A random 16-bit instruction, mostly of the forms the translation runs itself.
    fn instruction(rng: &mut Rng) -> Vec<u16> {
        let r = rng.next() as u16;
        // The 32-bit forms with a native translation, and the 16-bit ones added with them.
        if rng.below(5) == 0 {
            let (rn, i, imm3) = (
                rng.below(16) as u16,
                (rng.below(2) as u16) << 10,
                (rng.below(8) as u16) << 12,
            );
            let (imm8, rd) = ((r & 0xff) as u16, (rng.below(16) as u16) << 8);
            let bit = |rng: &mut Rng| rng.below(2) as u16;
            return match rng.below(21) {
                17 | 18 => {
                    // NEON three registers of the same length: float add/sub/mul/mla and their neighbours
                    let b = [13u16, 13, 13, 1, 8, 9, 14, 15][rng.below(8) as usize];
                    let (u, d, size, vn) =
                        (bit(rng), bit(rng), rng.below(4) as u16, rng.below(8) as u16);
                    let (vd, n, q, m, c, vm) = (
                        rng.below(8) as u16,
                        bit(rng),
                        bit(rng),
                        bit(rng),
                        bit(rng),
                        rng.below(8) as u16,
                    );
                    vec![
                        0xef00 | u << 12 | d << 6 | size << 4 | vn,
                        vd << 12 | b << 8 | n << 7 | q << 6 | m << 5 | c << 4 | vm,
                    ]
                }
                19 => {
                    // NEON by a scalar
                    let opcode = [1u16, 5, 9, 0, 4, 8][rng.below(6) as usize];
                    let size = [2u16, 2, 1, 0][rng.below(4) as usize];
                    vec![
                        0xef80 | bit(rng) << 12 | bit(rng) << 6 | size << 4 | rng.below(8) as u16,
                        (rng.below(8) as u16) << 12
                            | opcode << 8
                            | bit(rng) << 7
                            | 1 << 6
                            | bit(rng) << 5
                            | rng.below(16) as u16,
                    ]
                }
                20 => {
                    // NEON bitwise
                    vec![
                        0xef00
                            | bit(rng) << 12
                            | bit(rng) << 6
                            | (rng.below(4) as u16) << 4
                            | rng.below(8) as u16,
                        (rng.below(8) as u16) << 12
                            | 0x0110
                            | bit(rng) << 7
                            | bit(rng) << 6
                            | bit(rng) << 5
                            | rng.below(8) as u16,
                    ]
                }
                14 => {
                    // push / pop, sometimes with lr / pc
                    let list = rng.below(512) as u16;
                    vec![if rng.below(2) == 0 { 0xb400 } else { 0xbc00 } | list]
                }
                15 => {
                    // stmia / ldmia rn!, {list}, the base sometimes in the list
                    let list = rng.below(256) as u16;
                    vec![0xc000 | (rng.below(2) as u16) << 11 | (rng.below(4) as u16) << 8 | list]
                }
                16 => {
                    // ldm / stm: every P/U/W, a base that points at data (or not), lists with pc, lr, sp
                    let rn = [0u16, 1, 2, 3, 13, 14, 15, 5][rng.below(8) as usize];
                    let list = rng.next() as u16 & if rng.below(2) == 0 { 0x40ff } else { 0xffff };
                    vec![
                        0xe800
                            | (rng.below(2) as u16) << 8
                            | (rng.below(2) as u16) << 7
                            | (rng.below(2) as u16) << 5
                            | (rng.below(2) as u16) << 4
                            | rn,
                        list,
                    ]
                }
                10..=12 => {
                    // VFP data processing: every opc1, and opc2 for the "other" group
                    let (p, q, r) = (
                        rng.below(2) as u16,
                        rng.below(2) as u16,
                        rng.below(2) as u16,
                    );
                    let (d, n, op, m) = (
                        rng.below(2) as u16,
                        rng.below(2) as u16,
                        rng.below(2) as u16,
                        rng.below(2) as u16,
                    );
                    let vn = if p == 1 && q == 1 && r == 1 {
                        [0u16, 1, 4, 5, 7, 8, 12, 13, 2, 15][rng.below(10) as usize]
                    } else {
                        rng.below(16) as u16
                    };
                    let vm = if rng.below(3) == 0 {
                        0
                    } else {
                        rng.below(16) as u16
                    };
                    vec![
                        0xee00 | p << 7 | d << 6 | q << 5 | r << 4 | vn,
                        (rng.below(16) as u16) << 12
                            | 0x0a00
                            | (rng.below(2) as u16) << 8
                            | n << 7
                            | op << 6
                            | m << 5
                            | vm,
                    ]
                }
                13 => {
                    // vmov between core and single registers, vmsr, vmrs
                    let rt = (rng.below(16) as u16) << 12;
                    match rng.below(4) {
                        0 | 1 => vec![
                            0xee00 | (rng.below(2) as u16) << 4 | rng.below(16) as u16,
                            rt | 0x0a10 | (rng.below(2) as u16) << 7,
                        ],
                        2 => vec![0xeef1, [0xfa10, rt | 0x0a10][rng.below(2) as usize]],
                        _ => vec![0xeee1, rt | 0x0a10],
                    }
                }
                8 | 9 => {
                    // VFP loads and stores: vldr/vstr, and vldm/vstm in every P, U, W combination (some refused)
                    let (d, load, double) = (
                        rng.below(2) as u16,
                        rng.below(2) as u16,
                        rng.below(2) as u16,
                    );
                    let vd = (rng.below(16) as u16) << 12;
                    if rng.below(2) == 0 {
                        let u = rng.below(2) as u16;
                        vec![
                            0xed00 | u << 7 | d << 6 | load << 4 | rn,
                            vd | 0x0a00 | double << 8 | rng.below(48) as u16,
                        ]
                    } else {
                        let (p, u, w) = match rng.below(5) {
                            0 | 1 => (0, 1, rng.below(2) as u16),
                            2 | 3 => (1, 0, 1),
                            _ => (
                                rng.below(2) as u16,
                                rng.below(2) as u16,
                                rng.below(2) as u16,
                            ),
                        };
                        let count = rng.below(18) as u16;
                        vec![
                            0xec00 | p << 8 | u << 7 | d << 6 | w << 5 | load << 4 | rn,
                            vd | 0x0a00 | double << 8 | count,
                        ]
                    }
                }
                0..=2 => {
                    // data processing, modified immediate
                    let (op, s_bit) = (
                        [0u16, 1, 2, 3, 4, 8, 10, 11, 13, 14, 5][rng.below(11) as usize],
                        (rng.below(2) as u16) << 4,
                    );
                    vec![0xf000 | i | op << 5 | s_bit | rn, imm3 | rd | imm8]
                }
                3 => {
                    // addw, subw, movw, movt
                    let kind = [0u16, 10, 4, 12, 20][rng.below(5) as usize];
                    vec![0xf200 | i | kind << 4 | rn, imm3 | rd | imm8]
                }
                4 | 5 => {
                    // ldr/str .w: imm12, register offset, literal
                    let (signed, size, load) = (
                        (rng.below(4) == 0) as u16,
                        rng.below(3) as u16,
                        rng.below(2) as u16,
                    );
                    let rt = (rng.below(16) as u16) << 12;
                    if rng.below(3) == 0 {
                        // an 8-bit offset, indexed before or after, written back or not; the base is a register
                        // that points at data, or lr (at the code)
                        let rn = [0u16, 1, 2, 3, 13, 14][rng.below(6) as usize];
                        return vec![
                            0xf800 | signed << 8 | size << 5 | load << 4 | rn,
                            rt | 0x0800 | (rng.below(8) as u16) << 8 | (r & 0xff),
                        ];
                    }
                    if rng.below(3) == 0 {
                        vec![
                            0xf800 | signed << 8 | size << 5 | load << 4 | rn,
                            rt | (rng.below(4) as u16) << 4 | rng.below(16) as u16,
                        ]
                    } else {
                        vec![
                            0xf800 | signed << 8 | 0x80 | size << 5 | load << 4 | rn,
                            rt | (r & 0xfff),
                        ]
                    }
                }
                6 => {
                    // bl, b.w, b<cond>.w
                    match rng.below(3) {
                        0 => vec![0xf000 | (r & 0x7ff), 0xd000 | (rng.next() as u16 & 0x2fff)],
                        1 => vec![0xf000 | (r & 0x7ff), 0x9000 | (rng.next() as u16 & 0x2fff)],
                        _ => vec![
                            0xf000 | (rng.below(14) as u16) << 6 | (r & 0x43f),
                            0x8000 | (rng.next() as u16 & 0x2fff),
                        ],
                    }
                }
                _ => vec![[0x4700u16, 0x4780][rng.below(2) as usize] | (rng.below(16) as u16) << 3],
            };
        }
        let op = match rng.below(24) {
            23 => 0xb200 | r & 0x00ff, // sxth, sxtb, uxth, uxtb
            0..=2 => r & 0x07ff | (rng.below(3) as u16) << 11, // shifts by immediate
            3 | 4 => 0x1800 | r & 0x07ff, // adds/subs
            5..=7 => 0x2000 | r & 0x1fff, // mov/cmp/add/sub imm8
            8 | 9 => 0x4000 | r & 0x03ff, // register ALU group
            10 => 0x4400 | r & 0x02ff, // high registers (some are the pc)
            11 => 0x6000 | r & 0x1fff, // ldr/str, imm5
            12 => 0xb000 | r & 0x0fff, // misc: sp adjust, cbz, push/pop, it ...
            13 => return vec![0xf240 | r & 0xf, r & 0x0fff], // movw
            14 => 0xd000 | (r & 0x00ff) | (rng.below(14) as u16) << 8, // b<cond>
            16 => 0x5000 | r & 0x0fff, // load/store, register offset
            17 => 0x8000 | r & 0x1fff, // halfword and sp-relative
            18 => 0x4800 | r & 0x07ff, // ldr literal
            19 => 0xb000 | r & 0x00ff, // add/sub sp
            20 => 0xa000 | r & 0x0fff, // adr, add rd, sp
            15 => 0xb100 | r & 0x0eff | (rng.below(2) as u16) << 11, // cbz/cbnz
            _ => 0xe000 | r & 0x07ff,  // b
        };
        vec![op]
    }

    fn machine(rng: &mut Rng, program: &[u16]) -> (Cpu, Memory) {
        let mut memory = Memory::new();
        memory.map(CODE, 0x1000).unwrap();
        memory.map(DATA, 0x1000).unwrap();
        let bytes: Vec<u8> = program.iter().flat_map(|h| h.to_le_bytes()).collect();
        memory.write(CODE, &bytes).unwrap();
        // Data with high bits set, so the sign-extending loads show.
        let data: Vec<u8> = (0..0x1000).map(|_| rng.next() as u8).collect();
        memory.write(DATA, &data).unwrap();
        let mut cpu = Cpu::new(CODE);
        cpu.thumb = true;
        for r in 0..13 {
            cpu.r[r] = rng.value();
        }
        // Point some registers into the data area so loads and stores succeed.
        for r in 0..4 {
            if rng.below(2) == 0 {
                cpu.r[r] = DATA + 0x100 + 4 * rng.below(32);
            }
        }
        // Small values, so `bx` sees every combination of the two low bits.
        for r in 4..8 {
            if rng.below(2) == 0 {
                cpu.r[r] = rng.below(8);
            }
        }
        cpu.r[13] = DATA + 0x800;
        cpu.r[14] = CODE | 1;
        for word in cpu.s.iter_mut() {
            *word = match rng.below(7) {
                // ordinary floats and doubles, so the arithmetic is not all NaNs and denormals
                0 | 1 => ((rng.below(4000) as f32 - 2000.0) / 8.0).to_bits(),
                // denormals and the smallest normals, either sign: where flush-to-zero shows
                2 => rng.below(0x0180_0000) | rng.below(2) << 31,
                // just around one: times the smallest normals, products round across the boundary
                3 => (0x3f7f_fff0 + rng.below(32)) | rng.below(2) << 31,
                _ => rng.value(),
            };
        }
        // Sometimes a rounding, flush-to-zero or default-NaN mode the interpreter refuses.
        // The comparison flags at the top are random, for `vmrs APSR_nzcv`.
        cpu.fpscr = if rng.below(8) == 0 {
            rng.value()
        } else {
            rng.below(16) << 28
        };
        (cpu.n, cpu.z, cpu.c, cpu.v) = (
            rng.below(2) == 1,
            rng.below(2) == 1,
            rng.below(2) == 1,
            rng.below(2) == 1,
        );
        (cpu, memory)
    }

    /// Everything the two runs must agree on.
    fn same(a: &(Cpu, Memory), b: &(Cpu, Memory)) -> Result<(), String> {
        if a.0 != b.0 {
            return Err(format!(
                "cpu\n  interpreter {:x?}\n  translation {:x?}",
                a.0, b.0
            ));
        }
        if a.1.read(DATA, 0x1000).unwrap() != b.1.read(DATA, 0x1000).unwrap() {
            return Err("data memory".into());
        }
        Ok(())
    }

    #[test]
    fn blocks_leave_what_the_interpreter_leaves() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut jit = Jit::new().expect("executable memory");
        let (mut ran, mut instructions) = (0, 0);
        for round in 0..4000 {
            let mut program = Vec::new();
            for _ in 0..1 + rng.below(30) {
                program.extend(instruction(&mut rng));
            }
            program.push(0xe7fe); // b . : the end, if nothing branched away
            let seed = rng.next();
            let mut a = machine(&mut Rng(u64::from(seed) | 1), &program);
            let mut b = machine(&mut Rng(u64::from(seed) | 1), &program);
            let (count, failure) = jit.run(&mut b.0, &mut b.1, 0, &|_| false);
            if count == 0 && failure.is_none() {
                continue;
            }
            ran += 1;
            instructions += count;
            for _ in 0..count {
                a.0.step(&mut a.1)
                    .expect("the interpreter failed inside the block");
            }
            // The instruction that failed fails the same way for the interpreter.
            if let Some(e) = failure {
                let got = a.0.step(&mut a.1).expect_err("the interpreter went on");
                assert_eq!(
                    format!("{got:?}"),
                    format!("{e:?}"),
                    "program {program:04x?}"
                );
            }
            if let Err(why) = same(&a, &b) {
                panic!("round {round}, {count} instructions, program {program:04x?}: {why}");
            }
        }
        assert!(
            ran > 1500 && instructions > 6000,
            "{ran} blocks, {instructions} instructions"
        );
    }

    #[test]
    fn a_float_becomes_an_integer_rounded_to_nearest_unless_toward_zero_is_asked() {
        let mut jit = Jit::new().unwrap();
        // vcvtr.s32.f32 s0, s2 (FPSCR's rounding: nearest) and vcvt.s32.f32 s0, s2 (toward zero); then b .
        for (second, expected) in [(0x0a41u16, [3, -3]), (0x0ac1, [2, -2])] {
            for (value, want) in [2.75f32, -2.75].into_iter().zip(expected) {
                let mut m = machine(&mut Rng(3), &[0xeebd, second, 0xe7fe]);
                m.0.fpscr = 0;
                m.0.s[2] = value.to_bits();
                assert_eq!(jit.run(&mut m.0, &mut m.1, 0, &|_| false).0, 2);
                assert_eq!(m.0.s[0] as i32, want, "{second:04x} of {value}");
            }
        }
    }

    #[test]
    fn a_load_into_its_own_written_back_base_leaves_the_loaded_value() {
        let mut jit = Jit::new().unwrap();
        // ldr.w r0, [r0, #4]! ; b .
        let mut m = machine(&mut Rng(5), &[0xf850, 0x0f04, 0xe7fe]);
        m.0.r[0] = DATA + 0x100;
        let loaded = m.1.read_u32(DATA + 0x104).unwrap();
        assert_eq!(jit.run(&mut m.0, &mut m.1, 0, &|_| false).0, 2);
        assert_eq!(m.0.r[0], loaded);
    }

    #[test]
    fn a_chain_runs_what_the_interpreter_runs_and_stops_where_it_must() {
        let mut jit = Jit::new().unwrap();
        // movs r0, #1 ; b next ; (next:) adds r0, #1 ; b next  — a loop of two blocks after the first
        let program = [0x2001, 0xe7ff, 0x3001, 0xe7fd];
        for budget in [0u64, 31, 32, 33, 100, 1000] {
            let mut a = machine(&mut Rng(9), &program);
            let mut b = machine(&mut Rng(9), &program);
            let (n, failure) = jit.run_chain(&mut b.0, &mut b.1, 0, &|_| false, budget);
            assert!(failure.is_none());
            // Never past the budget: under one whole block, nothing runs.
            assert!(n <= budget, "{n} of {budget}");
            assert_eq!(n == 0, budget < MAX_BLOCK as u64, "{n} of {budget}");
            for _ in 0..n {
                a.0.step(&mut a.1).unwrap();
            }
            same(&a, &b).unwrap();
        }
        // An address to avoid ends the chain in front of it, the first one included.
        let mut m = machine(&mut Rng(9), &program);
        let (n, _) = jit.run_chain(&mut m.0, &mut m.1, 0, &|pc| pc == CODE + 4, 1000);
        assert_eq!((n, m.0.r[15]), (2, CODE + 4));
        let (n, _) = jit.run_chain(&mut m.0, &mut m.1, 0, &|pc| pc == CODE + 4, 1000);
        assert_eq!((n, m.0.r[15]), (0, CODE + 4));
        // Nothing runs outside Thumb state or inside an IT block either.
        for (thumb, it) in [(false, 0), (true, 0x08)] {
            let mut m = machine(&mut Rng(9), &program);
            (m.0.thumb, m.0.it) = (thumb, it);
            assert_eq!(jit.run_chain(&mut m.0, &mut m.1, 0, &|_| false, 1000).0, 0);
        }
    }

    #[test]
    fn a_block_notices_that_its_code_changed() {
        let mut jit = Jit::new().unwrap();
        let mut rng = Rng(7);
        // movs r0, #1 ; movs r1, #2 ; movs r2, #3 ; b .
        let program = vec![0x2001, 0x2102, 0x2203, 0xe7fe];
        let mut m = machine(&mut rng, &program);
        assert_eq!(jit.run(&mut m.0, &mut m.1, 0, &|_| false).0, 4);
        assert_eq!(m.0.r[2], 3);
        // The guest writes its code through the memory (a store, a file read): movs r2, #0x63
        m.1.write(CODE + 4, &0x2263u16.to_le_bytes()).unwrap();
        m.0.r[15] = CODE;
        jit.run(&mut m.0, &mut m.1, 0, &|_| false);
        assert_eq!(m.0.r[2], 0x63);
    }

    #[test]
    fn a_block_stops_in_front_of_an_avoided_address() {
        let mut jit = Jit::new().unwrap();
        let mut rng = Rng(9);
        let program = vec![0x2001, 0x2102, 0x2203, 0x2304, 0xe7fe];
        let mut m = machine(&mut rng, &program);
        let n = jit.run(&mut m.0, &mut m.1, 0, &|pc| pc == CODE + 4).0;
        assert_eq!((n, m.0.r[15]), (2, CODE + 4));
        assert_eq!(m.0.r[1], 2);
    }

    #[test]
    fn a_store_into_the_blocks_own_code_ends_the_block() {
        let mut jit = Jit::new().unwrap();
        let mut rng = Rng(11);
        // strh r1, [r0, r2] ; movs r3, #1 ; b .   with the store changing the second instruction to movs r3, #0x63
        let program = [0x5281, 0x2301, 0xe7fe];
        let mut m = machine(&mut rng, &program);
        (m.0.r[0], m.0.r[1], m.0.r[2]) = (CODE + 2, 0x2363, 0);
        let mut i = machine(&mut Rng(11), &program);
        (i.0.r[0], i.0.r[1], i.0.r[2]) = (CODE + 2, 0x2363, 0);
        let (n, e) = jit.run(&mut m.0, &mut m.1, 0, &|_| false);
        assert!(e.is_none() && n >= 1);
        for _ in 0..n {
            i.0.step(&mut i.1).unwrap();
        }
        assert_eq!(i.0, m.0);
        // Going on from where the block stopped gives the interpreter's result.
        while m.0.r[15] != CODE + 4 {
            m.0.step(&mut m.1).unwrap();
            i.0.step(&mut i.1).unwrap();
        }
        assert_eq!((m.0.r[3], i.0.r[3]), (0x63, 0x63));
    }

    #[test]
    fn a_failing_instruction_reports_its_error_even_if_it_changed_memory() {
        let mut jit = Jit::new().unwrap();
        // stmia r0!, {r1, r2} over its own two bytes, the second store falling off the mapped region.
        let mut memory = Memory::new();
        memory.map(CODE, 4).unwrap();
        memory.write(CODE, &[0x06, 0xc0, 0xfe, 0xe7]).unwrap();
        let mut cpu = Cpu::new(CODE);
        cpu.thumb = true;
        (cpu.r[0], cpu.r[1], cpu.r[2]) = (CODE, 0x2007_2007, 0x2007_2007);
        let (n, e) = jit.run(&mut cpu, &mut memory, 0, &|_| false);
        let mut reference_memory = Memory::new();
        reference_memory.map(CODE, 4).unwrap();
        reference_memory
            .write(CODE, &[0x06, 0xc0, 0xfe, 0xe7])
            .unwrap();
        let mut reference = Cpu::new(CODE);
        reference.thumb = true;
        (reference.r[0], reference.r[1], reference.r[2]) = (CODE, 0x2007_2007, 0x2007_2007);
        let want = reference.step(&mut reference_memory).unwrap_err();
        assert_eq!((n, format!("{:?}", e.unwrap())), (0, format!("{want:?}")));
    }

    #[test]
    fn a_new_epoch_makes_the_blocks_again() {
        let mut jit = Jit::new().unwrap();
        let program = [0x2001, 0x2102, 0x2203, 0xe7fe];
        let mut m = machine(&mut Rng(5), &program);
        assert_eq!(jit.run(&mut m.0, &mut m.1, 0, &|_| false).0, 4);
        // The same epoch keeps the cached block, which ignores the new boundary...
        m.0.r[15] = CODE;
        assert_eq!(jit.run(&mut m.0, &mut m.1, 0, &|pc| pc == CODE + 4).0, 4);
        // ...a new one does not.
        m.0.r[15] = CODE;
        assert_eq!(jit.run(&mut m.0, &mut m.1, 1, &|pc| pc == CODE + 4).0, 2);
    }

    #[test]
    fn the_cache_does_not_grow_without_bound() {
        let mut jit = Jit::new().unwrap();
        let mut memory = Memory::new();
        // A region of `b .` at every halfword: each pc is a block of one instruction, not worth translating.
        let size = 2 * (MAX_BLOCKS as u32 + 1000);
        memory.map(CODE, size).unwrap();
        let bytes: Vec<u8> = (0..size / 2)
            .flat_map(|_| 0xe7fe_u16.to_le_bytes())
            .collect();
        memory.write(CODE, &bytes).unwrap();
        for i in 0..size / 2 {
            let mut cpu = Cpu::new(CODE + 2 * i);
            cpu.thumb = true;
            jit.run(&mut cpu, &mut memory, 0, &|_| false);
            assert!(jit.blocks.len() <= MAX_BLOCKS);
        }
    }

    #[test]
    fn a_block_does_not_wrap_past_the_last_guest_address() {
        let build = || {
            let mut memory = Memory::new();
            memory.map(0xffff_fffc, 4).unwrap();
            memory.map(0, 4).unwrap();
            memory
                .write(0xffff_fffc, &[0x81, 0x52, 0x01, 0x23])
                .unwrap(); // strh r1, [r0, r2] ; movs r3, #1
            memory.write(0, &[0x01, 0x24, 0xfe, 0xe7]).unwrap(); // movs r4, #1 ; b .
            let mut cpu = Cpu::new(0xffff_fffc);
            cpu.thumb = true;
            // The store changes the instruction at 0 into `movs r4, #0x63`.
            (cpu.r[0], cpu.r[1], cpu.r[2]) = (0, 0x2463, 0);
            (cpu, memory)
        };
        let mut jit = Jit::new().unwrap();
        let (mut a, mut ma) = build();
        let (mut b, mut mb) = build();
        let (n, e) = jit.run(&mut a, &mut ma, 0, &|_| false);
        assert!(e.is_none());
        for _ in 0..n {
            b.step(&mut mb).unwrap();
        }
        assert_eq!(a, b);
        // Going on one instruction at a time gives the interpreter's result for the wrapped instruction too.
        for _ in 0..3 {
            a.step(&mut ma).unwrap();
            b.step(&mut mb).unwrap();
        }
        assert_eq!((a.r[4], b.r[4]), (0x63, 0x63));
    }

    #[test]
    fn blocks_do_not_outlive_the_memory_they_were_made_from() {
        let mut jit = Jit::new().unwrap();
        let mut a = machine(&mut Rng(3), &[0x2001, 0x2102, 0x2203, 0xe7fe]);
        assert_eq!(jit.run(&mut a.0, &mut a.1, 0, &|_| false).0, 4);
        // Another image with other code at the same address, the same epoch.
        let mut b = machine(&mut Rng(3), &[0x2009, 0x2102, 0x2203, 0xe7fe]);
        jit.run(&mut b.0, &mut b.1, 0, &|_| false);
        assert_eq!(b.0.r[0], 9);
    }
}
