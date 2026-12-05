//! The system layer: our own implementations of the functions the game imports from the console's operating
//! system, answered when the CPU arrives at an import stub. Behaviour follows the public prototypes of the
//! vitasdk headers (names and signatures only) and what the game is observed to need; nothing here is derived
//! from another emulator's code.
//!
//! Functions are looked up by NID (see `docs/imports.md`). A NID with no implementation is an error
//! ([`Error::Unhandled`]) rather than a silent success, so the first thing the game needs and we lack is visible.

use cpu::Cpu;
use loader::{Import, Loaded, Memory};
use sce::Module;
use std::collections::HashMap;

pub const SCE_KERNEL_ALLOC_MEM_BLOCK: u32 = 0xb9d5_ebde;
pub const SCE_KERNEL_GET_MEM_BLOCK_BASE: u32 = 0xb8ef_5818;
pub const SCE_GXM_MAP_MEMORY: u32 = 0xc61e_34fc;
pub const SCE_KERNEL_GET_PROCESS_PARAM: u32 = 0x2be3_e066;
pub const SCE_KERNEL_GET_TLS_ADDR: u32 = 0xb295_eb61;
pub const SCE_KERNEL_GET_THREAD_ID: u32 = 0x0fb9_72f9;
pub const SCE_KERNEL_CREATE_LW_MUTEX: u32 = 0xda6e_c8ef;
pub const SCE_KERNEL_DELETE_LW_MUTEX: u32 = 0x244e_76d2;
pub const SCE_KERNEL_LOCK_LW_MUTEX: u32 = 0x46e7_be7b;
pub const SCE_KERNEL_TRY_LOCK_LW_MUTEX: u32 = 0xa6a2_c915;
pub const SCE_KERNEL_UNLOCK_LW_MUTEX: u32 = 0x91fa_6614;
pub const SCE_KERNEL_UNLOCK_LW_MUTEX2: u32 = 0x120a_fc8c;
pub const SCE_KERNEL_CREATE_LW_COND: u32 = 0x48c7_eae6;
pub const SCE_KERNEL_DELETE_LW_COND: u32 = 0x721f_6cb3;
pub const SCE_KERNEL_SIGNAL_LW_COND: u32 = 0x3ac6_3b9a;
pub const SCE_KERNEL_SIGNAL_LW_COND_ALL: u32 = 0xe524_1a0c;

/// The id the single guest thread has until threads are modelled.
const MAIN_THREAD_ID: u32 = 0x4001_0001;
/// Bytes of thread-local storage handed out per key (the real size comes from the module and is not decoded yet).
const TLS_SIZE: u32 = 0x1_0000;

/// "PSP2" as the second word of the process parameter block.
const PROCESS_PARAM_MAGIC: u32 = 0x3250_5350;

/// Where memory blocks are placed, and the alignment of each (a megabyte keeps the large-page types simple).
const BLOCK_REGION: u32 = 0xa000_0000;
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
    /// Functions exported by loaded modules, by NID: an import with one of these NIDs runs the module's code.
    exports: HashMap<u32, u32>,
    /// Address of the executable's process parameter block (`sceKernelGetProcessParam`), once it is loaded.
    process_param: Option<u32>,
    /// Thread-local storage area per `sceKernelGetTLSAddr` key.
    tls: HashMap<u32, u32>,
    /// Lock count of each lightweight mutex, by the address of its work area.
    lw_mutexes: HashMap<u32, u32>,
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
            exports: HashMap::new(),
            process_param: None,
            tls: HashMap::new(),
            lw_mutexes: HashMap::new(),
            blocks: HashMap::new(),
            next_uid: 0x1000,
            next_base: BLOCK_REGION,
        }
    }

    /// Makes the functions a loaded module exports available to every import with the same NID. A NID exported
    /// twice keeps the first.
    pub fn link(&mut self, loaded: &Loaded) {
        for &(nid, address) in &loaded.exports {
            self.exports.entry(nid).or_insert(address);
        }
    }

    /// Records the executable's process parameter block, found as the exported variable whose block carries the
    /// `PSP2` magic in its second word.
    pub fn find_process_param(&mut self, loaded: &Loaded, memory: &Memory) {
        self.process_param = loaded
            .exports
            .iter()
            .map(|&(_, address)| address)
            .find(|&a| {
                memory
                    .read_u32(a.wrapping_add(4))
                    .is_ok_and(|w| w == PROCESS_PARAM_MAGIC)
            });
    }

    /// The block behind a uid, if any.
    pub fn block(&self, uid: u32) -> Option<Block> {
        self.blocks.get(&uid).copied()
    }

    /// Runs the import `nid` for a CPU that has just arrived at its stub: arguments are in `r0`-`r3` (then the
    /// stack), the result goes to `r0`, and execution resumes at the caller (`lr`). On error nothing has changed.
    pub fn call(&mut self, nid: u32, cpu: &mut Cpu, memory: &mut Memory) -> Result<(), Error> {
        if let Some(&address) = self.exports.get(&nid) {
            // A loaded module provides this function: continue in its code, with `lr` still the caller's.
            cpu.thumb = address & 1 != 0;
            cpu.r[15] = address & !1;
            return Ok(());
        }
        let result = match nid {
            SCE_KERNEL_ALLOC_MEM_BLOCK => self.alloc_mem_block(nid, cpu.r[2], cpu.r[3], memory)?,
            SCE_KERNEL_GET_MEM_BLOCK_BASE => {
                self.get_mem_block_base(nid, cpu.r[0], cpu.r[1], memory)?
            }
            // There is no GPU yet: mapping memory for it always succeeds.
            SCE_GXM_MAP_MEMORY => 0,
            // `const void *sceKernelGetProcessParam(void)`: the executable's parameter block (null before one is known).
            SCE_KERNEL_GET_PROCESS_PARAM => self.process_param.unwrap_or(0),
            // `void *sceKernelGetTLSAddr(int key)`: a zeroed area per key (one thread, so one area).
            SCE_KERNEL_GET_TLS_ADDR => self.tls_addr(nid, cpu.r[0], memory)?,
            SCE_KERNEL_GET_THREAD_ID => MAIN_THREAD_ID,
            // `int sceKernelCreateLwMutex(work, name, attr, initCount, opt)`: the work area is ours to ignore.
            SCE_KERNEL_CREATE_LW_MUTEX => {
                self.lw_mutexes.insert(cpu.r[0], cpu.r[3]);
                0
            }
            SCE_KERNEL_DELETE_LW_MUTEX => {
                self.lw_mutexes.remove(&cpu.r[0]);
                0
            }
            // One thread never waits: locking always succeeds and counts.
            SCE_KERNEL_LOCK_LW_MUTEX | SCE_KERNEL_TRY_LOCK_LW_MUTEX => {
                let count = self
                    .lw_mutexes
                    .get_mut(&cpu.r[0])
                    .ok_or(Error::BadArgument { nid })?;
                *count = count.saturating_add(cpu.r[1]);
                0
            }
            SCE_KERNEL_UNLOCK_LW_MUTEX | SCE_KERNEL_UNLOCK_LW_MUTEX2 => {
                let count = self
                    .lw_mutexes
                    .get_mut(&cpu.r[0])
                    .ok_or(Error::BadArgument { nid })?;
                *count = count.saturating_sub(cpu.r[1]);
                0
            }
            // Condition variables: with one thread there is never a waiter to wake.
            SCE_KERNEL_CREATE_LW_COND
            | SCE_KERNEL_DELETE_LW_COND
            | SCE_KERNEL_SIGNAL_LW_COND
            | SCE_KERNEL_SIGNAL_LW_COND_ALL => 0,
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

    /// The thread-local area for `key`, mapped on first use.
    fn tls_addr(&mut self, nid: u32, key: u32, memory: &mut Memory) -> Result<u32, Error> {
        if let Some(&base) = self.tls.get(&key) {
            return Ok(base);
        }
        let uid = self.alloc_mem_block(nid, TLS_SIZE, 0, memory)?;
        let base = self.blocks[&uid].base;
        self.tls.insert(key, base);
        Ok(base)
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

/// What one step of the [`System`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// One instruction ran.
    Executed,
    /// The code called an import (now answered by the kernel or redirected into the module that exports it).
    /// `args` are `r0`-`r3` as the caller left them, before the call changed anything.
    Called {
        library: String,
        nid: u32,
        args: [u32; 4],
    },
    /// Only with [`System::lenient`]: an import the kernel does not implement was answered with 0.
    Unhandled {
        library: String,
        nid: u32,
        args: [u32; 4],
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum SystemError {
    Cpu(cpu::Error),
    Kernel(Error),
    /// A function called with [`System::call`] did not return within the step limit.
    StepLimit,
}

/// The guest memory, the kernel and the table of import stubs: everything the CPU runs against.
pub struct System {
    pub memory: Memory,
    pub kernel: Kernel,
    stubs: HashMap<u32, Import>,
    next_module_base: u32,
    /// Answer imports the kernel lacks with 0 (reported as [`Event::Unhandled`]) instead of stopping. For surveys
    /// of what the game needs; the results are not trustworthy.
    pub lenient: bool,
}

/// Where a function called with [`System::call`] returns to: never mapped, recognised by the address.
const RETURN_SENTINEL: u32 = 0xffff_fff0;
/// Where the first relocatable module is placed, and the granule between modules.
const MODULE_REGION: u32 = 0x8200_0000;
const MODULE_ALIGN: u32 = 0x10_0000;

impl Default for System {
    fn default() -> System {
        System::new()
    }
}

impl System {
    pub fn new() -> System {
        System {
            memory: Memory::new(),
            kernel: Kernel::new(),
            stubs: HashMap::new(),
            next_module_base: MODULE_REGION,
            lenient: false,
        }
    }

    /// Loads a module (the executable at its own addresses, or a relocatable one at the next free base), registers
    /// its import stubs and links its exports. Returns what the loader placed.
    pub fn load(&mut self, module: &Module, relocatable: bool) -> Result<Loaded, loader::Error> {
        let base = relocatable.then_some(self.next_module_base);
        let loaded = loader::load(&mut self.memory, module, base)?;
        if let Some(b) = base {
            let end = loaded
                .bases
                .iter()
                .zip(&module.segments)
                .map(|(&at, s)| u64::from(at) + u64::from(s.mem_size))
                .max()
                .unwrap_or(u64::from(b));
            let next = (end + u64::from(MODULE_ALIGN) - 1) & !(u64::from(MODULE_ALIGN) - 1);
            self.next_module_base = u32::try_from(next).map_err(|_| loader::Error::BadRegion)?;
        }
        for i in &loaded.imports {
            self.stubs.insert(i.stub, i.clone());
        }
        self.kernel.link(&loaded);
        if !relocatable {
            self.kernel.find_process_param(&loaded, &self.memory);
        }
        Ok(loaded)
    }

    /// Runs one instruction, or one import call when the CPU stands at an import stub.
    pub fn step(&mut self, cpu: &mut Cpu) -> Result<Event, SystemError> {
        if let Some(import) = self.stubs.get(&cpu.r[15]) {
            let (library, nid) = (import.library.clone(), import.nid);
            let args = [cpu.r[0], cpu.r[1], cpu.r[2], cpu.r[3]];
            return match self.kernel.call(nid, cpu, &mut self.memory) {
                Ok(()) => Ok(Event::Called { library, nid, args }),
                Err(Error::Unhandled { .. }) if self.lenient => {
                    cpu.r[0] = 0;
                    cpu.thumb = cpu.r[14] & 1 != 0;
                    cpu.r[15] = cpu.r[14] & !1;
                    Ok(Event::Unhandled { library, nid, args })
                }
                Err(e) => Err(SystemError::Kernel(e)),
            };
        }
        cpu.step(&mut self.memory).map_err(SystemError::Cpu)?;
        Ok(Event::Executed)
    }

    /// Calls the function at `address` (Thumb bit included) with up to four arguments and runs until it returns,
    /// for at most `max_steps` steps; `cpu` keeps its stack pointer; its pc, lr, Thumb state, IT state and flags are restored when the function returns. On an error nothing is restored: the CPU stays where the callee stopped, so the failure can be inspected. Returns `r0`. `on_event` sees every step.
    pub fn call(
        &mut self,
        cpu: &mut Cpu,
        address: u32,
        args: &[u32],
        max_steps: u64,
        mut on_event: impl FnMut(&Cpu, &Event),
    ) -> Result<u32, SystemError> {
        let saved = (
            cpu.r[14],
            cpu.r[15],
            cpu.thumb,
            cpu.it,
            [cpu.n, cpu.z, cpu.c, cpu.v],
        );
        cpu.it = 0; // the callee starts outside any IT block
        for (i, a) in args.iter().take(4).enumerate() {
            cpu.r[i] = *a;
        }
        cpu.r[14] = RETURN_SENTINEL | 1;
        cpu.thumb = address & 1 != 0;
        cpu.r[15] = address & !1;
        let mut steps = 0;
        while cpu.r[15] != RETURN_SENTINEL {
            if steps == max_steps {
                return Err(SystemError::StepLimit);
            }
            let event = self.step(cpu)?;
            on_event(cpu, &event);
            steps += 1;
        }
        let result = cpu.r[0];
        let (lr, pc, thumb, it, flags) = saved;
        (cpu.r[14], cpu.r[15], cpu.thumb, cpu.it) = (lr, pc, thumb, it);
        [cpu.n, cpu.z, cpu.c, cpu.v] = flags;
        Ok(result)
    }
}
