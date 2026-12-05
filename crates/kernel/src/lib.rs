//! The system layer: our own implementations of the functions the game imports from the console's operating
//! system, answered when the CPU arrives at an import stub. Behaviour follows the public prototypes of the
//! vitasdk headers (names and signatures only) and what the game is observed to need; nothing here is derived
//! from another emulator's code.
//!
//! Functions are looked up by NID (see `docs/imports.md`). A NID with no implementation is an error
//! ([`Error::Unhandled`]) rather than a silent success, so the first thing the game needs and we lack is visible.

use cpu::Cpu;
use loader::Memory;
use std::collections::HashMap;

pub const SCE_KERNEL_ALLOC_MEM_BLOCK: u32 = 0xb9d5_ebde;
pub const SCE_KERNEL_GET_MEM_BLOCK_BASE: u32 = 0xb8ef_5818;
pub const SCE_GXM_MAP_MEMORY: u32 = 0xc61e_34fc;

/// Where memory blocks are placed, and the alignment of each (a megabyte keeps the large-page types simple).
const BLOCK_REGION: u32 = 0x6000_0000;
const BLOCK_ALIGN: u32 = 0x10_0000;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// No implementation for this NID yet.
    Unhandled { nid: u32 },
    /// The arguments of a call are not acceptable (nothing was changed).
    BadArgument { nid: u32 },
    /// Guest memory could not be read or written.
    Memory(loader::Error),
}

/// A memory block handed out by `sceKernelAllocMemBlock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub base: u32,
    pub size: u32,
}

#[derive(Debug)]
pub struct Kernel {
    blocks: HashMap<u32, Block>,
    next_uid: u32,
    next_base: u32,
}

impl Default for Kernel {
    fn default() -> Kernel {
        Kernel::new()
    }
}

impl Kernel {
    pub fn new() -> Kernel {
        Kernel {
            blocks: HashMap::new(),
            next_uid: 0x1000,
            next_base: BLOCK_REGION,
        }
    }

    /// The block behind a uid, if any.
    pub fn block(&self, uid: u32) -> Option<Block> {
        self.blocks.get(&uid).copied()
    }

    /// Runs the import `nid` for a CPU that has just arrived at its stub: arguments are in `r0`-`r3` (then the
    /// stack), the result goes to `r0`, and execution resumes at the caller (`lr`). On error nothing has changed.
    pub fn call(&mut self, nid: u32, cpu: &mut Cpu, memory: &mut Memory) -> Result<(), Error> {
        let result = match nid {
            SCE_KERNEL_ALLOC_MEM_BLOCK => self.alloc_mem_block(nid, cpu.r[2], cpu.r[3], memory)?,
            SCE_KERNEL_GET_MEM_BLOCK_BASE => {
                self.get_mem_block_base(nid, cpu.r[0], cpu.r[1], memory)?
            }
            // There is no GPU yet: mapping memory for it always succeeds.
            SCE_GXM_MAP_MEMORY => 0,
            _ => return Err(Error::Unhandled { nid }),
        };
        cpu.r[0] = result;
        cpu.thumb = cpu.r[14] & 1 != 0;
        cpu.r[15] = cpu.r[14] & !1;
        Ok(())
    }

    /// `SceUID sceKernelAllocMemBlock(const char *name, SceKernelMemBlockType type, SceSize size, opt)`: maps a
    /// fresh zeroed block of `size` bytes (rounded up to 4 KiB) and returns its uid. The type is not consulted and a
    /// non-null `opt` is refused.
    fn alloc_mem_block(
        &mut self,
        nid: u32,
        size: u32,
        options: u32,
        memory: &mut Memory,
    ) -> Result<u32, Error> {
        if options != 0 {
            return Err(Error::BadArgument { nid }); // the options (a fixed address, alignment) are not supported
        }
        let size = size
            .checked_add(0xfff)
            .map(|s| s & !0xfff)
            .filter(|s| *s != 0)
            .ok_or(Error::BadArgument { nid })?;
        let base = self.next_base;
        let next = base
            .checked_add(size)
            .and_then(|end| end.checked_add(BLOCK_ALIGN - 1))
            .map(|end| end & !(BLOCK_ALIGN - 1))
            .ok_or(Error::BadArgument { nid })?;
        memory.map(base, size).map_err(Error::Memory)?;
        let uid = self.next_uid;
        self.next_uid += 1;
        self.next_base = next;
        self.blocks.insert(uid, Block { base, size });
        Ok(uid)
    }

    /// `int sceKernelGetMemBlockBase(SceUID uid, void **base)`: stores the block's address at `*base`.
    fn get_mem_block_base(
        &mut self,
        nid: u32,
        uid: u32,
        out: u32,
        memory: &mut Memory,
    ) -> Result<u32, Error> {
        let block = self.block(uid).ok_or(Error::BadArgument { nid })?;
        memory.write_u32(out, block.base).map_err(Error::Memory)?;
        Ok(0)
    }
}
