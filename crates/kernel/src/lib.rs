//! The system layer: our own implementations of the functions the game imports from the console's operating
//! system, answered when the CPU arrives at an import stub. Behaviour follows the public prototypes of the
//! vitasdk headers (names, signatures and error codes only) and what the game is observed to need; nothing here is
//! derived from another emulator's code.
//!
//! Functions are looked up by NID (see `docs/imports.md`). A NID with no implementation is an error
//! ([`Error::Unhandled`]) rather than a silent success, so the first thing the game needs and we lack is visible.
//!
//! Threads are cooperative and deterministic (see the `sched` module): blocking calls park the calling thread and
//! the scheduler runs another.

mod accel;
mod audio;
mod ctrl;
mod draw;
mod gxm;
mod io;
mod lz;
mod ngs;
mod ngs_hevag;
mod ngs_hevag_table;
mod ngs_reverb;
mod ngs_voice;
mod patcher;
mod program;
mod savedata;
mod sched;
mod sync;
mod system;
mod texture;

use cpu::Cpu;
use loader::{Import, Loaded, Memory};
use sce::Module;
use sched::{State, Thread, Wait, MAIN_PRIORITY};
use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::io::Write;
use sync::{EventFlag, LwCond, MutexKind, MutexState};

pub use audio::*;
pub use ctrl::*;
pub use draw::*;
pub use gxm::*;
pub use io::Vfs;
pub use ngs::*;
pub use patcher::*;
pub use program::*;
pub use savedata::{
    ERR_NOT_MOUNTED, ERR_PARAMETER, ERR_SAVE_NO_SPACE_FS, SCE_APP_UTIL_SAVE_DATA_DATA_REMOVE,
    SCE_APP_UTIL_SAVE_DATA_DATA_SAVE, SLOT_PARAM_SIZE,
};
pub use sched::{
    EXIT_SENTINEL, GUEST_RETURN_SENTINEL, SLICE_STEPS, STARVATION_SLICES, STEPS_PER_US, VBLANK_US,
};
pub use system::*;
pub use texture::*;

pub const SCE_KERNEL_ALLOC_MEM_BLOCK: u32 = 0xb9d5_ebde;
pub const SCE_KERNEL_GET_MEM_BLOCK_BASE: u32 = 0xb8ef_5818;
pub const SCE_KERNEL_GET_PROCESS_PARAM: u32 = 0x2be3_e066;
pub const SCE_KERNEL_GET_TLS_ADDR: u32 = 0xb295_eb61;
pub const SCE_KERNEL_GET_THREAD_ID: u32 = 0x0fb9_72f9;
pub const SCE_KERNEL_CREATE_LW_MUTEX: u32 = 0xda6e_c8ef;
pub const SCE_KERNEL_DELETE_LW_MUTEX: u32 = 0x244e_76d2;
pub const SCE_KERNEL_LOCK_LW_MUTEX: u32 = 0x46e7_be7b;
pub const SCE_KERNEL_LOCK_LW_MUTEX_CB: u32 = 0x3148_c6b6;
pub const SCE_KERNEL_TRY_LOCK_LW_MUTEX: u32 = 0xa6a2_c915;
pub const SCE_KERNEL_UNLOCK_LW_MUTEX: u32 = 0x91fa_6614;
pub const SCE_KERNEL_UNLOCK_LW_MUTEX2: u32 = 0x120a_fc8c;
pub const SCE_KERNEL_CREATE_LW_COND: u32 = 0x48c7_eae6;
pub const SCE_KERNEL_DELETE_LW_COND: u32 = 0x721f_6cb3;
pub const SCE_KERNEL_SIGNAL_LW_COND: u32 = 0x3ac6_3b9a;
pub const SCE_KERNEL_SIGNAL_LW_COND_ALL: u32 = 0xe524_1a0c;
pub const SCE_KERNEL_WAIT_LW_COND: u32 = 0xe187_8282;
pub const SCE_KERNEL_WAIT_LW_COND_CB: u32 = 0x8fa5_4b07;
pub const SCE_KERNEL_CREATE_THREAD: u32 = 0xc5c1_1ee7;
pub const SCE_KERNEL_START_THREAD: u32 = 0xf08d_e149;
pub const SCE_KERNEL_EXIT_THREAD: u32 = 0x0c8a_38e1;
pub const SCE_KERNEL_EXIT_DELETE_THREAD: u32 = 0x1d17_decf;
pub const SCE_KERNEL_DELETE_THREAD: u32 = 0x1bbd_e3d9;
pub const SCE_KERNEL_DELAY_THREAD: u32 = 0x4b67_5d05;
pub const SCE_KERNEL_DELAY_THREAD_CB: u32 = 0x9c01_80e1;
pub const SCE_KERNEL_WAIT_THREAD_END: u32 = 0xddb3_95a9;
pub const SCE_KERNEL_WAIT_THREAD_END_CB: u32 = 0xc549_41ed;
pub const SCE_KERNEL_CHANGE_THREAD_PRIORITY: u32 = 0xbd01_39f2;
pub const SCE_KERNEL_GET_THREAD_CPU_AFFINITY_MASK2: u32 = 0x8c57_ac2a;
pub const SCE_KERNEL_CREATE_MUTEX: u32 = 0xed53_334a;
pub const SCE_KERNEL_DELETE_MUTEX: u32 = 0xcb78_710d;
pub const SCE_KERNEL_LOCK_MUTEX: u32 = 0x1d8d_7945;
pub const SCE_KERNEL_LOCK_MUTEX_CB: u32 = 0x2bda_a524;
pub const SCE_KERNEL_TRY_LOCK_MUTEX: u32 = 0x72fc_1f54;
pub const SCE_KERNEL_UNLOCK_MUTEX: u32 = 0x1a37_2ec8;
pub const SCE_KERNEL_CREATE_EVENT_FLAG: u32 = 0x8516_d040;
pub const SCE_KERNEL_DELETE_EVENT_FLAG: u32 = 0x5840_162c;
pub const SCE_KERNEL_SET_EVENT_FLAG: u32 = 0xec94_dff7;
pub const SCE_KERNEL_CLEAR_EVENT_FLAG: u32 = 0x4cb8_7ca7;
pub const SCE_KERNEL_POLL_EVENT_FLAG: u32 = 0x1fbb_0fe1;
pub const SCE_KERNEL_WAIT_EVENT_FLAG: u32 = 0x83c0_e2af;
pub const SCE_KERNEL_WAIT_EVENT_FLAG_CB: u32 = 0xe737_b1df;
pub const SCE_KERNEL_GET_PROCESS_TIME_WIDE: u32 = 0xb110_c123;
pub const SCE_KERNEL_GET_PROCESS_TIME_LOW: u32 = 0xe9f9_73b1;
pub const SCE_KERNEL_GET_SYSTEM_TIME_WIDE: u32 = 0xf4ee_4fa9;
pub const SCE_DISPLAY_WAIT_VBLANK_START: u32 = 0x5795_e898;
pub const SCE_DISPLAY_WAIT_VBLANK_START_CB: u32 = 0x78b4_1b92;
pub const SCE_CLIB_MEMSET: u32 = 0x6329_80d7;
pub const SCE_IO_OPEN: u32 = 0x6c60_ac61;
pub const SCE_IO_CLOSE: u32 = 0xc70b_8886;
pub const SCE_IO_READ: u32 = 0xfdb3_2293;
pub const SCE_IO_PREAD: u32 = 0x5231_5ad7;
pub const SCE_IO_LSEEK: u32 = 0x99ba_173e;
pub const SCE_IO_GETSTAT: u32 = 0xbca5_b623;

/// The id the main thread (the one the caller's CPU starts as) has.
const MAIN_THREAD_ID: u32 = 0x4001_0001;
/// Bytes of thread-local storage handed out per key and thread (the real size comes from the module and is not
/// decoded yet).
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
    /// Every thread waits and none has a deadline: nothing can ever run again.
    Deadlock,
}

/// What a kernel call decided for the calling thread.
pub(crate) enum Res {
    /// Return this value in `r0`.
    Ret(u32),
    /// Return a 64-bit value in `r0` (low) and `r1` (high).
    Ret64(u64),
    /// Wait on the key, for at most the given microseconds; the call runs again when the thread wakes.
    Block(Wait, Option<u64>),
    /// The thread ends with this status; the flag asks for its record to be deleted too.
    Exit(i32, bool),
    /// Call the guest function `function` (a library callback) with `data` copied onto the thread's stack and its
    /// address in `r0`. When the function returns, the thread's registers come back as they were at the stub and the
    /// kernel call runs again, with `resume` (what it still had to do) handed back to that one run.
    CallGuest {
        function: u32,
        data: Vec<u8>,
        resume: Option<ngs::Resume>,
    },
}

/// How a kernel call ended for the calling thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// The call returned to its caller.
    Done,
    /// The thread must wait; its pc stays at the stub and the call runs again when it wakes.
    Blocked,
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
    /// The host directories behind the guest's devices, and the files opened through them.
    pub vfs: io::Vfs,
    /// Print every `sceIoOpen` and `sceIoGetstat` (path and result) to stderr; a diagnostic aid.
    pub trace_io: bool,
    /// Print the string and memory-copy calls of the C library with the start of their pointer arguments to stderr;
    /// a diagnostic aid.
    pub trace_libc: bool,
    /// How many times each import has been called, by NID, when this is `Some`; a diagnostic aid.
    pub call_counts: Option<HashMap<u32, u64>>,
    /// Where the game's save data is kept on the host, once the player has said.
    pub(crate) save_root: Option<std::path::PathBuf>,
    /// For each thread, the vertical blank whose controller sample its last `sceCtrlReadBufferPositive` took.
    pub(crate) ctrl_read_blank: HashMap<u32, u64>,
    /// Buttons held at given times of virtual time; the controller reports none outside these windows.
    pub pad_script: Vec<PadPress>,
    /// Buttons held right now by a live source (a window's keyboard); added to the script's.
    pub live_buttons: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
    /// Where a live controller's sticks are: left X and Y, right X and Y, a byte each from the lowest, 0x80 at rest.
    pub live_sticks: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
    /// Writes the live buttons as a pad script when this is `Some`; a diagnostic aid.
    pub pad_record: Option<PadRecorder>,
    files: io::Files,
    gxm: gxm::Gxm,
    draws: draw::Draws,
    /// The trophy set-up dialog has been initialised.
    trophy_dialog: bool,
    /// The trophies unlocked, one bit each (bit n of the byte n / 8), as `sceNpTrophyGetTrophyUnlockState` shows
    /// them; kept in `trophies.bin` of the save folder when there is one.
    trophies: [u8; 16],
    /// The set has a trophy that is not in `trophies.bin` yet.
    trophies_unsaved: bool,
    ngs: ngs::Ngs,
    /// Per thread, the registers saved at each kernel call that is calling a guest function, innermost last.
    guest_calls: HashMap<u32, Vec<(Cpu, Option<ngs::Resume>)>>,
    /// Per thread, what a kernel call whose guest call just returned still has to do, for its run again.
    resuming: HashMap<u32, ngs::Resume>,
    audio: audio::AudioOut,
    patchers: patcher::Patchers,
    /// Address of the executable's process parameter block (`sceKernelGetProcessParam`), once it is loaded.
    process_param: Option<u32>,
    /// Thread-local storage area per thread and `sceKernelGetTLSAddr` key.
    tls: HashMap<(u32, u32), u32>,
    /// Lightweight mutexes by the address of their work area, mutexes by uid.
    lw_mutexes: HashMap<u32, MutexState>,
    mutexes: HashMap<u32, MutexState>,
    event_flags: HashMap<u32, EventFlag>,
    lw_conds: HashMap<u32, LwCond>,
    blocks: HashMap<u32, Block>,
    /// Address ranges (base, span) of released blocks, reused before the region grows.
    free_ranges: Vec<(u32, u32)>,
    /// Blocks whose memory is released at the next chance (when guest memory is at hand).
    to_free: Vec<u32>,
    next_uid: u32,
    next_base: u32,
    /// Every thread; the one at `current` is running and its registers live in the caller's CPU.
    threads: Vec<Thread>,
    current: usize,
    /// Instructions executed so far (virtual time is derived from it), and when the running slice began.
    steps: u64,
    /// Virtual time, in [`sched::SHARE_UNIT`]ths of an instruction: an instruction counts the whole unit when one thread
    /// runs, and a share of it while several run on the console's cores at once (`share`).
    clock: u128,
    share: u64,
    slice_start: u64,
    need_switch: bool,
}

impl Default for Kernel {
    fn default() -> Kernel {
        Kernel::new()
    }
}

impl Kernel {
    pub fn new() -> Kernel {
        let main = Thread::new(
            MAIN_THREAD_ID,
            "main",
            MAIN_PRIORITY,
            Block { base: 0, size: 0 },
            State::Running,
        );
        Kernel {
            exports: HashMap::new(),
            vfs: io::Vfs::default(),
            trace_io: false,
            trace_libc: false,
            call_counts: None,
            save_root: None,
            ctrl_read_blank: HashMap::new(),
            pad_script: Vec::new(),
            live_buttons: None,
            live_sticks: None,
            pad_record: None,
            files: io::Files::default(),
            gxm: gxm::Gxm::default(),
            ngs: ngs::Ngs::default(),
            guest_calls: HashMap::new(),
            resuming: HashMap::new(),
            audio: audio::AudioOut::default(),
            patchers: patcher::Patchers::default(),
            draws: draw::Draws::default(),
            trophy_dialog: false,
            trophies: [0; 16],
            trophies_unsaved: false,
            process_param: None,
            tls: HashMap::new(),
            lw_mutexes: HashMap::new(),
            mutexes: HashMap::new(),
            event_flags: HashMap::new(),
            lw_conds: HashMap::new(),
            blocks: HashMap::new(),
            free_ranges: Vec::new(),
            to_free: Vec::new(),
            next_uid: 0x1000,
            next_base: BLOCK_REGION,
            threads: vec![main],
            current: 0,
            steps: 0,
            clock: 0,
            share: sched::SHARE_UNIT,
            slice_start: 0,
            need_switch: false,
        }
    }

    pub(crate) fn new_uid(&mut self) -> u32 {
        let uid = self.next_uid;
        self.next_uid += 1;
        uid
    }

    /// A summary of every thread for diagnostics: uid, name, priority and a description of its state.
    pub fn thread_summary(&self) -> Vec<(u32, String, i32, String)> {
        self.threads
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let running = if i == self.current { " (current)" } else { "" };
                (
                    t.uid,
                    t.name.clone(),
                    t.priority,
                    format!("{:?}{running}", t.state),
                )
            })
            .collect()
    }

    /// Whether a thread switch has been asked for (a call woke or blocked a thread).
    pub fn switch_pending(&self) -> bool {
        self.need_switch
    }

    /// Makes the functions a loaded module exports available to every import with the same NID. A NID exported
    /// twice keeps the first.
    pub fn link(&mut self, loaded: &Loaded) {
        for &(nid, address) in &loaded.exports {
            self.exports.entry(nid).or_insert(address);
        }
    }

    /// The address a loaded module exports `nid` at, if any.
    pub fn export_address(&self, nid: u32) -> Option<u32> {
        self.exports.get(&nid).copied()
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

    /// The timeout argument of a blocking call: a pointer to microseconds, or null for no limit.
    fn timeout_at(memory: &Memory, pointer: u32) -> Result<Option<u64>, Error> {
        if pointer == 0 {
            return Ok(None);
        }
        let us = memory.read_u32(pointer).map_err(Error::Memory)?;
        Ok(Some(u64::from(us)))
    }

    /// Offers the call to each service in turn; `None` when none of them knows `nid`.
    fn service_call(
        &mut self,
        nid: u32,
        args: [u32; 4],
        sp: u32,
        fp: [u32; 6],
        memory: &mut Memory,
    ) -> Result<Option<Res>, Error> {
        let [a0, a1, a2, _] = args;
        if let Some(res) = self.gxm_call(nid, args, sp, memory)? {
            return Ok(Some(res));
        }
        if let Some(res) = self.draw_call(nid, args, sp, fp, memory)? {
            return Ok(Some(res));
        }
        if let Some(res) = self.patcher_call(nid, args, sp, memory)? {
            return Ok(Some(res));
        }
        if let Some(res) = texture::texture_call(nid, args, sp, memory)? {
            return Ok(Some(res));
        }
        if let Some(res) = program::program_call(nid, [a0, a1], memory)? {
            return Ok(Some(res));
        }
        if let Some(res) = self.ngs_call(nid, args, memory)? {
            return Ok(Some(res));
        }
        if let Some(res) = self.audio_call(nid, args, memory)? {
            return Ok(Some(res));
        }
        if let Some(res) = self.ctrl_call(nid, [a0, a1, a2], memory)? {
            return Ok(Some(res));
        }
        self.system_call(nid, args, memory)
    }

    /// Runs the import `nid` for the thread whose registers are in `cpu` (which has just arrived at the stub):
    /// arguments are in `r0`-`r3` (then the stack), the result goes to `r0`, and execution resumes at the caller
    /// (`lr`). A call that must wait leaves the pc at the stub and the thread blocked ([`Flow::Blocked`]); it runs
    /// again when the thread wakes. On error nothing has changed.
    pub fn call(&mut self, nid: u32, cpu: &mut Cpu, memory: &mut Memory) -> Result<Flow, Error> {
        if self.trace_libc {
            io::Vfs::trace_libc_call(nid, cpu, memory);
        }
        if let Some(counts) = &mut self.call_counts {
            *counts.entry(nid).or_default() += 1;
        }
        if let Some(&address) = self.exports.get(&nid) {
            // A loaded module provides this function: continue in its code, with `lr` still the caller's.
            cpu.thumb = address & 1 != 0;
            cpu.r[15] = address & !1;
            return Ok(Flow::Done);
        }
        self.release(memory);
        let [a0, a1, a2, a3] = [cpu.r[0], cpu.r[1], cpu.r[2], cpu.r[3]];
        // The fifth argument of a call is the first word on the stack.
        let a4 = || memory.read_u32(cpu.r[13]).map_err(Error::Memory);
        let res = match nid {
            SCE_KERNEL_ALLOC_MEM_BLOCK => Res::Ret(self.alloc_mem_block(nid, a2, a3, memory)?),
            SCE_KERNEL_GET_MEM_BLOCK_BASE => {
                Res::Ret(self.get_mem_block_base(nid, a0, a1, memory)?)
            }
            // `const void *sceKernelGetProcessParam(void)`: the executable's parameter block (null before one is known).
            SCE_KERNEL_GET_PROCESS_PARAM => Res::Ret(self.process_param.unwrap_or(0)),
            // `void *sceKernelGetTLSAddr(int key)`: a zeroed area per thread and key.
            SCE_KERNEL_GET_TLS_ADDR => Res::Ret(self.tls_addr(nid, a0, memory)?),
            SCE_KERNEL_GET_THREAD_ID => Res::Ret(self.cur_uid()),
            SCE_IO_OPEN => {
                let res = self.io_open(a0, a1, memory)?;
                self.trace_path_call("open", a0, &res, memory);
                res
            }
            SCE_IO_CLOSE => self.io_close(a0),
            SCE_IO_READ => self.io_read(a0, a1, a2, None, memory)?,
            // The 64-bit offset does not fit the remaining register, so it is on the stack.
            SCE_IO_PREAD => {
                let offset = u64::from(a4()?)
                    | u64::from(memory.read_u32(cpu.r[13] + 4).map_err(Error::Memory)?) << 32;
                self.io_read(a0, a1, a2, Some(offset), memory)?
            }
            // The offset takes the aligned pair r2:r3; `whence` is the first word on the stack.
            SCE_IO_LSEEK => {
                let offset = (u64::from(a3) << 32 | u64::from(a2)) as i64;
                self.io_lseek(a0, offset, a4()?)
            }
            SCE_IO_GETSTAT => {
                let res = self.io_getstat(a0, a1, memory)?;
                self.trace_path_call("getstat", a0, &res, memory);
                res
            }
            // `int sceKernelCreateLwMutex(work, name, attr, initCount, opt)`: the work area is ours to ignore.
            SCE_KERNEL_CREATE_LW_MUTEX => self.mutex_create(MutexKind::Lw, a0, a3),
            SCE_KERNEL_DELETE_LW_MUTEX => self.mutex_delete(MutexKind::Lw, a0),
            SCE_KERNEL_LOCK_LW_MUTEX | SCE_KERNEL_LOCK_LW_MUTEX_CB => {
                let timeout = Self::timeout_at(memory, a2)?;
                self.mutex_lock(MutexKind::Lw, a0, a1, timeout, false)
            }
            SCE_KERNEL_TRY_LOCK_LW_MUTEX => self.mutex_lock(MutexKind::Lw, a0, a1, None, true),
            SCE_KERNEL_UNLOCK_LW_MUTEX | SCE_KERNEL_UNLOCK_LW_MUTEX2 => {
                self.mutex_unlock(MutexKind::Lw, a0, a1)
            }
            SCE_KERNEL_CREATE_LW_COND => self.lw_cond_create(a0, a3),
            SCE_KERNEL_DELETE_LW_COND => self.lw_cond_delete(a0),
            SCE_KERNEL_SIGNAL_LW_COND => self.lw_cond_signal(a0, false),
            SCE_KERNEL_SIGNAL_LW_COND_ALL => self.lw_cond_signal(a0, true),
            SCE_KERNEL_WAIT_LW_COND | SCE_KERNEL_WAIT_LW_COND_CB => {
                let timeout = Self::timeout_at(memory, a1)?;
                self.lw_cond_wait(a0, timeout)
            }
            // `SceUID sceKernelCreateMutex(name, attr, initCount, opt)`.
            SCE_KERNEL_CREATE_MUTEX => {
                let uid = self.new_uid();
                self.mutex_create(MutexKind::Normal, uid, a2);
                Res::Ret(uid)
            }
            SCE_KERNEL_DELETE_MUTEX => self.mutex_delete(MutexKind::Normal, a0),
            SCE_KERNEL_LOCK_MUTEX | SCE_KERNEL_LOCK_MUTEX_CB => {
                let timeout = Self::timeout_at(memory, a2)?;
                self.mutex_lock(MutexKind::Normal, a0, a1, timeout, false)
            }
            SCE_KERNEL_TRY_LOCK_MUTEX => self.mutex_lock(MutexKind::Normal, a0, a1, None, true),
            SCE_KERNEL_UNLOCK_MUTEX => self.mutex_unlock(MutexKind::Normal, a0, a1),
            // `SceUID sceKernelCreateEventFlag(name, attr, bits, opt)`.
            SCE_KERNEL_CREATE_EVENT_FLAG => self.evf_create(a2),
            SCE_KERNEL_DELETE_EVENT_FLAG => self.evf_delete(a0),
            SCE_KERNEL_SET_EVENT_FLAG => self.evf_set(a0, a1),
            SCE_KERNEL_CLEAR_EVENT_FLAG => self.evf_clear(a0, a1),
            SCE_KERNEL_POLL_EVENT_FLAG => self.evf_wait(a0, (a1, a2, a3), None, true, memory)?,
            SCE_KERNEL_WAIT_EVENT_FLAG | SCE_KERNEL_WAIT_EVENT_FLAG_CB => {
                let timeout = Self::timeout_at(memory, a4()?)?;
                self.evf_wait(a0, (a1, a2, a3), timeout, false, memory)?
            }
            SCE_KERNEL_CREATE_THREAD => self.create_thread(nid, cpu, memory)?,
            SCE_KERNEL_START_THREAD => self.start_thread((a0, a1, a2), memory)?,
            SCE_KERNEL_EXIT_THREAD => Res::Exit(a0 as i32, false),
            SCE_KERNEL_EXIT_DELETE_THREAD => Res::Exit(a0 as i32, true),
            SCE_KERNEL_DELETE_THREAD => self.delete_thread(a0),
            SCE_KERNEL_DELAY_THREAD | SCE_KERNEL_DELAY_THREAD_CB => {
                self.delay_thread(u64::from(a0))
            }
            SCE_KERNEL_WAIT_THREAD_END | SCE_KERNEL_WAIT_THREAD_END_CB => {
                let timeout = Self::timeout_at(memory, a2)?;
                self.wait_thread_end(a0, a1, timeout, memory)?
            }
            SCE_KERNEL_CHANGE_THREAD_PRIORITY => self.change_priority(a0, a1),
            // The affinity is not modelled: every thread may run anywhere.
            SCE_KERNEL_GET_THREAD_CPU_AFFINITY_MASK2 => Res::Ret(0),
            SCE_KERNEL_GET_PROCESS_TIME_WIDE | SCE_KERNEL_GET_SYSTEM_TIME_WIDE => {
                Res::Ret64(self.now_us())
            }
            SCE_KERNEL_GET_PROCESS_TIME_LOW => Res::Ret(self.now_us() as u32),
            SCE_DISPLAY_WAIT_VBLANK_START | SCE_DISPLAY_WAIT_VBLANK_START_CB => self.wait_vblank(),
            // `void *sceClibMemset(void *dst, int c, SceSize len)`.
            SCE_CLIB_MEMSET => {
                memory.fill(a0, a1 as u8, a2).map_err(Error::Memory)?;
                Res::Ret(a0)
            }
            // The service groups, in turn: the first one that knows `nid` answers.
            _ => {
                let args = [a0, a1, a2, a3];
                let sp = cpu.r[13];
                let mut fp = [0; 6];
                fp.copy_from_slice(&cpu.s[..6]);
                let answer = self.service_call(nid, args, sp, fp, memory)?;
                answer.ok_or(Error::Unhandled { nid })?
            }
        };
        match res {
            Res::Ret(v) => cpu.r[0] = v,
            Res::Ret64(v) => {
                cpu.r[0] = v as u32;
                cpu.r[1] = (v >> 32) as u32;
            }
            Res::Block(key, timeout) => {
                let now = self.now_us();
                let thread = self.cur();
                thread.state = State::Waiting(key);
                if thread.deadline.is_none() {
                    thread.deadline = timeout.map(|t| now.saturating_add(t));
                }
                self.need_switch = true;
                return Ok(Flow::Blocked);
            }
            Res::Exit(status, delete) => {
                self.exit_current(status, delete);
                return Ok(Flow::Done);
            }
            Res::CallGuest {
                function,
                data,
                resume,
            } => {
                let saved = cpu.clone();
                let sp = cpu.r[13].wrapping_sub(data.len() as u32 + 7) & !7;
                memory.write(sp, &data).map_err(Error::Memory)?;
                self.guest_calls
                    .entry(self.cur_uid())
                    .or_default()
                    .push((saved, resume));
                cpu.r[0] = sp;
                cpu.r[13] = sp;
                cpu.r[14] = GUEST_RETURN_SENTINEL | 1;
                cpu.it = 0;
                cpu.thumb = function & 1 != 0;
                cpu.r[15] = function & !1;
                return Ok(Flow::Done);
            }
        }
        self.finish_wait();
        cpu.thumb = cpu.r[14] & 1 != 0;
        cpu.r[15] = cpu.r[14] & !1;
        Ok(Flow::Done)
    }

    /// How many guest calls ([`Res::CallGuest`]) are waiting for their function to return, all threads together.
    pub fn guest_calls_pending(&self) -> usize {
        self.guest_calls.values().map(Vec::len).sum()
    }

    /// How many guest calls the thread `uid` has waiting for their function to return.
    pub(crate) fn guest_call_depth(&self, uid: u32) -> usize {
        self.guest_calls.get(&uid).map_or(0, Vec::len)
    }

    /// A thread ended or was deleted: its guest calls will never return, and what they had left goes too.
    pub(crate) fn drop_guest_calls(&mut self, uid: u32) {
        self.guest_calls.remove(&uid);
        self.resuming.remove(&uid);
    }

    /// A guest function called by [`Res::CallGuest`] returned: the thread's registers come back as they were at the
    /// stub, so the kernel call runs again. False when the thread made no such call (a stray return to the sentinel).
    pub(crate) fn guest_call_returned(&mut self, cpu: &mut Cpu) -> bool {
        let uid = self.cur_uid();
        let Some((saved, resume)) = self.guest_calls.get_mut(&uid).and_then(|calls| calls.pop())
        else {
            return false;
        };
        if self
            .guest_calls
            .get(&uid)
            .is_some_and(|calls| calls.is_empty())
        {
            self.guest_calls.remove(&uid);
        }
        // The registers are the stub's, but the exclusive monitor stays as it is now: a reservation cleared while the
        // callback ran (by a thread switch) must not come back.
        let exclusive = cpu.exclusive;
        *cpu = saved;
        cpu.exclusive = exclusive;
        if let Some(resume) = resume {
            self.resuming.insert(uid, resume);
        }
        true
    }

    /// `SceUID sceKernelAllocMemBlock(const char *name, SceKernelMemBlockType type, SceSize size, opt)`: maps a
    /// fresh zeroed block of `size` bytes (rounded up to 4 KiB) and returns its uid. The type is not consulted and a
    /// non-null `opt` is refused.
    pub(crate) fn alloc_mem_block(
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
        let span = Self::span_of(size).ok_or(Error::BadArgument { nid })?;
        let reused = self.free_ranges.iter().position(|&(_, s)| s >= span);
        let base = match reused {
            Some(i) => {
                let (base, free) = self.free_ranges[i];
                if free == span {
                    self.free_ranges.remove(i);
                } else {
                    self.free_ranges[i] = (base + span, free - span);
                }
                base
            }
            None => {
                let base = self.next_base;
                base.checked_add(span).ok_or(Error::BadArgument { nid })?;
                base
            }
        };
        memory.map(base, size).map_err(Error::Memory)?;
        if reused.is_none() {
            self.next_base = base + span;
        }
        let uid = self.new_uid();
        self.blocks.insert(uid, Block { base, size });
        Ok(uid)
    }

    /// The address space a block of `size` bytes takes: its size rounded up to the block alignment.
    fn span_of(size: u32) -> Option<u32> {
        size.checked_add(BLOCK_ALIGN - 1)
            .map(|s| s & !(BLOCK_ALIGN - 1))
    }

    /// Unmaps the blocks queued by thread deletion and makes their address ranges available again.
    pub fn release(&mut self, memory: &mut Memory) {
        for uid in std::mem::take(&mut self.to_free) {
            if let Some(block) = self.blocks.remove(&uid) {
                memory.unmap(block.base);
                if let Some(span) = Self::span_of(block.size) {
                    self.free_ranges.push((block.base, span));
                }
            }
        }
    }

    /// The thread-local area for `key` of the running thread, mapped on first use.
    fn tls_addr(&mut self, nid: u32, key: u32, memory: &mut Memory) -> Result<u32, Error> {
        let slot = (self.cur_uid(), key);
        if let Some(&base) = self.tls.get(&slot) {
            return Ok(base);
        }
        let uid = self.alloc_mem_block(nid, TLS_SIZE, 0, memory)?;
        let base = self.blocks[&uid].base;
        self.tls.insert(slot, base);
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
    /// The code called an import that made the thread wait; it runs again, and is reported again, when the thread
    /// wakes. Another thread runs meanwhile.
    Blocked { library: String, nid: u32 },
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

/// A hasher for guest addresses: the table of stubs is looked up on every instruction, and the default hasher
/// (SipHash) cost more than the instruction itself. Addresses are 32-bit and not attacker-chosen keys here.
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
        self.0 = u64::from(v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

/// The guest memory, the kernel and the table of import stubs: everything the CPU runs against.
pub struct System {
    pub memory: Memory,
    pub kernel: Kernel,
    stubs: HashMap<u32, Import, BuildHasherDefault<AddressHasher>>,
    /// One bit per 4 KiB page of the guest address space: set when the page holds an import stub. Every instruction
    /// asks whether the pc is a stub, and almost all pcs are on pages that hold none, so the table is only
    /// consulted for the pages that do.
    stub_pages: Vec<u64>,
    /// Natively replaced routines of the game (`accel`): the index into `accel::ROUTINES` by entry address, and
    /// one bit per 4 KiB page that holds an entry, so the common pcs never reach the table.
    hooks: HashMap<u32, usize, BuildHasherDefault<AddressHasher>>,
    hook_pages: Vec<u64>,
    /// The dynamic recompiler, when it is switched on ([`System::enable_jit`]).
    jit: Option<jit::Jit>,
    /// Changes whenever the addresses translated blocks must stop in front of (stubs, native routines) change.
    jit_epoch: u64,
    /// How many instructions the driving loop (`call`, `run_thread`) can still afford this step; a block longer
    /// than that is not used, so a step budget counts instructions as it did with the interpreter.
    step_room: u64,
    /// How many instructions the last `step` executed (a translated block runs several).
    last_steps: u64,
    /// Imported variables whose exporting module is not loaded yet.
    pending_variables: Vec<loader::VariableImport>,
    next_module_base: u32,
    /// Answer imports the kernel lacks with 0 (reported as [`Event::Unhandled`]) instead of stopping. For surveys
    /// of what the game needs; the results are not trustworthy.
    pub lenient: bool,
    /// Print the instruction that changes the 8 bytes at this guest address, with their old and new values (and the
    /// registers); a diagnostic aid, slow.
    watch: Option<u32>,
    watch_last: [u8; 8],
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
            stubs: HashMap::default(),
            stub_pages: vec![0; 1 << 14],
            hooks: HashMap::default(),
            hook_pages: vec![0; 1 << 14],
            jit: None,
            jit_epoch: 0,
            step_room: u64::MAX,
            last_steps: 1,
            pending_variables: Vec::new(),
            next_module_base: MODULE_REGION,
            lenient: false,
            watch: None,
            watch_last: [0; 8],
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
            self.add_stub(i.stub, i.clone());
        }
        self.kernel.link(&loaded);
        self.pending_variables
            .extend(loaded.variable_imports.iter().cloned());
        self.bind_variables()?;
        if !relocatable {
            self.kernel.find_process_param(&loaded, &self.memory);
            self.install_accelerators();
        }
        Ok(loaded)
    }

    /// Points every pending imported variable whose NID some loaded module exports at that variable, by writing its
    /// address into the importer's slot. The rest stay pending for a module loaded later.
    fn bind_variables(&mut self) -> Result<(), loader::Error> {
        let mut still = Vec::new();
        let mut failure = None;
        let mut todo = std::mem::take(&mut self.pending_variables).into_iter();
        for import in todo.by_ref() {
            match self.kernel.export_address(import.nid) {
                Some(address) => {
                    if let Err(e) = loader::bind_variable(&mut self.memory, &import, address) {
                        // The failing import is dropped and reported; the ones not visited stay pending.
                        failure = Some(e);
                        break;
                    }
                }
                None => still.push(import),
            }
        }
        still.extend(todo);
        self.pending_variables = still;
        failure.map_or(Ok(()), Err)
    }

    /// The imported variables nothing exports (yet); for diagnostics.
    pub fn unbound_variables(&self) -> &[loader::VariableImport] {
        &self.pending_variables
    }

    /// Starts (or with `None` stops) reporting every change to the 8 bytes at `address` on stderr, with the
    /// instruction or kernel call that made it. The bytes' current value is the starting point.
    pub fn set_watch(&mut self, address: Option<u32>) {
        self.watch = address;
        if let Some(at) = address {
            if let Ok(now) = self.memory.read(at, 8) {
                self.watch_last.copy_from_slice(now);
            }
        }
    }

    #[inline(always)]
    fn check_watch(&mut self, cpu: &Cpu, what: &str, pc: u32) {
        if self.watch.is_some() {
            self.report_watch(cpu, what, pc);
        }
    }

    #[cold]
    fn report_watch(&mut self, cpu: &Cpu, what: &str, pc: u32) {
        let Some(at) = self.watch else { return };
        let Ok(now) = self.memory.read(at, 8) else {
            return;
        };
        if now != self.watch_last {
            let _ = writeln!(
                std::io::stderr(),
                "watch {at:#x}: {:02x?} -> {now:02x?} by {what} at {pc:#x} (r0-r3 {:#x} {:#x} {:#x} {:#x}, lr {:#x})",
                self.watch_last, cpu.r[0], cpu.r[1], cpu.r[2], cpu.r[3], cpu.r[14]
            );
            self.watch_last.copy_from_slice(now);
        }
    }

    /// The import whose stub is at `address`, if any.
    pub fn import_at(&self, address: u32) -> Option<&Import> {
        self.stubs.get(&address)
    }

    /// Registers an import stub by hand (the loader does it for real modules); for tests of the kernel calls.
    pub fn register_import(&mut self, stub: u32, library: &str, nid: u32) {
        self.add_stub(
            stub,
            Import {
                library: library.to_string(),
                nid,
                stub,
            },
        );
    }

    fn add_stub(&mut self, address: u32, import: Import) {
        let page = (address >> 12) as usize;
        self.stub_pages[page >> 6] |= 1 << (page & 63);
        self.stubs.insert(address, import);
        self.jit_epoch += 1;
    }

    /// The translator's counters, when `MURAMASA_JIT_STATS` is set.
    pub fn jit_stats(&self) -> Option<String> {
        self.jit.as_ref().and_then(|j| j.stats())
    }

    /// How many instructions the last [`System::step`] executed: 1, or more when it ran a translated block.
    pub fn last_step_instructions(&self) -> u64 {
        self.last_steps
    }

    /// Switches the dynamic recompiler on: guest code outside the native routines runs as translated blocks.
    /// `false` when the system gives no executable memory (the interpreter goes on alone).
    pub fn enable_jit(&mut self) -> bool {
        self.jit = jit::Jit::new();
        self.jit.is_some()
    }

    /// The import stub at `pc`, if the page it is on holds any.
    #[inline(always)]
    fn stub_at(&self, pc: u32) -> Option<&Import> {
        let page = (pc >> 12) as usize;
        if self.stub_pages[page >> 6] >> (page & 63) & 1 == 0 {
            return None;
        }
        self.stubs.get(&pc)
    }

    /// Runs one instruction, or one import call when the CPU stands at an import stub, and switches threads when
    /// the call or the time slice asks for it. `cpu` always holds the running thread's registers.
    pub fn step(&mut self, cpu: &mut Cpu) -> Result<Event, SystemError> {
        // Per dispatch, before any early return: what the driving loop may still spend, and what this step costs.
        let room = std::mem::replace(&mut self.step_room, u64::MAX);
        self.last_steps = 1;
        if cpu.r[15] == EXIT_SENTINEL {
            // A thread's entry function returned: `r0` is its exit status.
            self.kernel.exit_current(cpu.r[0] as i32, false);
            self.kernel.reschedule(cpu).map_err(SystemError::Kernel)?;
            self.kernel.release(&mut self.memory);
            return Ok(Event::Executed);
        }
        if cpu.r[15] == GUEST_RETURN_SENTINEL {
            if !self.kernel.guest_call_returned(cpu) {
                return Err(SystemError::Kernel(Error::BadArgument { nid: 0 }));
            }
            return Ok(Event::Executed);
        }
        let stub = cpu.r[15];
        if let Some(import) = self.stub_at(stub) {
            let (library, nid) = (import.library.clone(), import.nid);
            let args = [cpu.r[0], cpu.r[1], cpu.r[2], cpu.r[3]];
            let flow = match self.kernel.call(nid, cpu, &mut self.memory) {
                Ok(flow) => flow,
                Err(Error::Unhandled { .. }) if self.lenient => {
                    cpu.r[0] = 0;
                    cpu.thumb = cpu.r[14] & 1 != 0;
                    cpu.r[15] = cpu.r[14] & !1;
                    return Ok(Event::Unhandled { library, nid, args });
                }
                Err(e) => return Err(SystemError::Kernel(e)),
            };
            self.check_watch(cpu, "the kernel call", stub);
            if self.kernel.switch_pending() {
                self.kernel.reschedule(cpu).map_err(SystemError::Kernel)?;
                self.kernel.release(&mut self.memory);
            }
            return Ok(match flow {
                Flow::Done => Event::Called { library, nid, args },
                Flow::Blocked => Event::Blocked { library, nid },
            });
        }
        let page = (cpu.r[15] >> 12) as usize;
        if self.hook_pages[page >> 6] >> (page & 63) & 1 != 0 {
            if let Some(&which) = self.hooks.get(&cpu.r[15]) {
                let entry = cpu.r[15];
                if let Some(cost) = self.run_hook(cpu, which, self.kernel.slice_left()) {
                    self.check_watch(cpu, "a native routine", entry);
                    // The loop's instructions go on the virtual clock as if they had run.
                    if self.kernel.advance(cost) && cpu.r[15] != RETURN_SENTINEL {
                        self.kernel.reschedule(cpu).map_err(SystemError::Kernel)?;
                    }
                    return Ok(Event::Executed);
                }
            }
        }
        // Translated blocks: only where the interpreter would run plain instructions for a whole block, and with
        // the slice long enough that the scheduler sees the same boundaries as with the interpreter.
        if self.watch.is_none()
            && cpu.thumb
            && cpu.it == 0
            && self.kernel.slice_left().min(room) >= jit::MAX_BLOCK as u64
        {
            if let Some(jit) = self.jit.as_mut() {
                let (stubs, stub_pages, hooks) = (&self.stubs, &self.stub_pages, &self.hooks);
                let avoid = |pc: u32| {
                    let page = (pc >> 12) as usize;
                    stub_pages[page >> 6] >> (page & 63) & 1 != 0 && stubs.contains_key(&pc)
                        || hooks.contains_key(&pc)
                        || pc == EXIT_SENTINEL
                        || pc == GUEST_RETURN_SENTINEL
                        || pc == RETURN_SENTINEL
                };
                // Blocks one after another, while the slice and the caller's room still hold a whole one: between
                // them nothing of the kernel's can be due (calls and hooks are avoided addresses).
                let budget = self.kernel.slice_left().min(room);
                let (n, failure) =
                    jit.run_chain(cpu, &mut self.memory, self.jit_epoch, &avoid, budget);
                if n > 0 || failure.is_some() {
                    self.last_steps = n.max(1);
                    let due = self.kernel.advance(n);
                    // An instruction that failed is the interpreter's failure, reported as it would have been.
                    if let Some(e) = failure {
                        return Err(SystemError::Cpu(e));
                    }
                    if due && cpu.r[15] != RETURN_SENTINEL {
                        self.kernel.reschedule(cpu).map_err(SystemError::Kernel)?;
                    }
                    return Ok(Event::Executed);
                }
            }
        }
        let before = cpu.r[15];
        cpu.step(&mut self.memory).map_err(SystemError::Cpu)?;
        self.check_watch(cpu, "the instruction", before);
        // A return to `RETURN_SENTINEL` belongs to the `call` loop: the switch stays pending for the next step.
        if self.kernel.tick() && cpu.r[15] != RETURN_SENTINEL {
            self.kernel.reschedule(cpu).map_err(SystemError::Kernel)?;
        }
        Ok(Event::Executed)
    }

    /// Runs `entry` (Thumb bit included) with `args` in `r0`-`r3` as a thread of its own, the way the console runs
    /// a module's start function, and returns the thread's exit status (what it passes to `sceKernelExitThread`, or
    /// its return value). The calling thread waits for it; every other thread runs meanwhile. At most `max_steps`
    /// instructions run; `on_event` sees every step. On an error nothing is undone, so the state can be inspected.
    pub fn run_thread(
        &mut self,
        cpu: &mut Cpu,
        entry: u32,
        args: &[u32],
        max_steps: u64,
        on_event: impl FnMut(&Cpu, &Event),
    ) -> Result<i32, SystemError> {
        self.run_thread_observed(cpu, entry, args, max_steps, on_event, |_| {})
    }

    /// Like [`System::run_thread`], and after every step `on_step` sees the whole system (memory and kernel), for
    /// observers that need to read guest state while the thread runs, such as a periodic screenshot.
    pub fn run_thread_observed(
        &mut self,
        cpu: &mut Cpu,
        entry: u32,
        args: &[u32],
        max_steps: u64,
        mut on_event: impl FnMut(&Cpu, &Event),
        mut on_step: impl FnMut(&System),
    ) -> Result<i32, SystemError> {
        let caller = self.kernel.cur_uid_public();
        let uid = self
            .kernel
            .spawn_thread(entry, args, &mut self.memory)
            .map_err(SystemError::Kernel)?;
        self.kernel.wait_for_thread(uid);
        self.kernel.reschedule(cpu).map_err(SystemError::Kernel)?;
        self.kernel.release(&mut self.memory);
        let mut steps = 0;
        while self.kernel.cur_uid_public() != caller {
            if steps == max_steps {
                return Err(SystemError::StepLimit);
            }
            self.step_room = max_steps - steps;
            let event = self.step(cpu)?;
            on_event(cpu, &event);
            on_step(self);
            steps += self.last_steps;
        }
        let status = self.kernel.reap_thread(uid);
        self.kernel.release(&mut self.memory);
        Ok(status)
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
            self.step_room = max_steps - steps;
            let event = self.step(cpu)?;
            on_event(cpu, &event);
            steps += self.last_steps;
        }
        let result = cpu.r[0];
        let (lr, pc, thumb, it, flags) = saved;
        (cpu.r[14], cpu.r[15], cpu.thumb, cpu.it) = (lr, pc, thumb, it);
        [cpu.n, cpu.z, cpu.c, cpu.v] = flags;
        Ok(result)
    }
}
