//! Memory blocks: `sceKernelAllocMemBlock`, `sceKernelGetMemBlockBase` and the GXM mapping stub, called the way the
//! CPU does it (arguments in registers, return through `lr`).
use cpu::Cpu;
use kernel::{Error, Kernel};
use loader::Memory;

const STACK: u32 = 0x7000_0000;

fn setup() -> (Kernel, Cpu, Memory) {
    let mut memory = Memory::new();
    memory.map(STACK, 0x1000).unwrap();
    let mut cpu = Cpu::new(0);
    cpu.r[14] = 0x8100_0101; // return to Thumb code at 0x81000100
    (Kernel::new(), cpu, memory)
}

fn alloc(k: &mut Kernel, cpu: &mut Cpu, m: &mut Memory, size: u32) -> Result<u32, Error> {
    cpu.r[2] = size;
    k.call(kernel::SCE_KERNEL_ALLOC_MEM_BLOCK, cpu, m)?;
    Ok(cpu.r[0])
}

#[test]
fn allocating_maps_a_zeroed_block_and_returns_to_the_caller() {
    let (mut k, mut cpu, mut m) = setup();
    let uid = alloc(&mut k, &mut cpu, &mut m, 0x4000).unwrap();
    assert_ne!(uid, 0);
    assert_eq!((cpu.r[15], cpu.thumb), (0x8100_0100, true));
    let block = k.block(uid).unwrap();
    assert_eq!(block.size, 0x4000);
    assert_eq!(m.read_u32(block.base).unwrap(), 0);
    m.write_u32(block.base + block.size - 4, 7).unwrap();
}

#[test]
fn sizes_round_up_and_blocks_never_overlap() {
    let (mut k, mut cpu, mut m) = setup();
    let a = alloc(&mut k, &mut cpu, &mut m, 1).unwrap();
    let b = alloc(&mut k, &mut cpu, &mut m, 0x20_0001).unwrap();
    assert_ne!(a, b);
    let (a, b) = (k.block(a).unwrap(), k.block(b).unwrap());
    assert_eq!((a.size, b.size), (0x1000, 0x20_1000));
    assert!(a.base + a.size <= b.base);
}

#[test]
fn a_default_kernel_is_a_new_one_and_options_are_refused() {
    let (_, mut cpu, mut m) = setup();
    let mut k = Kernel::default();
    let uid = alloc(&mut k, &mut cpu, &mut m, 0x1000).unwrap();
    assert_ne!((uid, k.block(uid).unwrap().base), (0, 0));
    cpu.r[2] = 0x1000;
    cpu.r[3] = 0x6000_0000; // a non-null options pointer
    assert!(matches!(
        k.call(kernel::SCE_KERNEL_ALLOC_MEM_BLOCK, &mut cpu, &mut m),
        Err(Error::BadArgument { .. })
    ));
}

#[test]
fn the_base_is_stored_through_the_pointer() {
    let (mut k, mut cpu, mut m) = setup();
    let uid = alloc(&mut k, &mut cpu, &mut m, 0x1000).unwrap();
    cpu.r[0] = uid;
    cpu.r[1] = STACK + 8;
    k.call(kernel::SCE_KERNEL_GET_MEM_BLOCK_BASE, &mut cpu, &mut m)
        .unwrap();
    assert_eq!(cpu.r[0], 0);
    assert_eq!(m.read_u32(STACK + 8).unwrap(), k.block(uid).unwrap().base);
}

#[test]
fn bad_calls_change_nothing() {
    let (mut k, mut cpu, mut m) = setup();
    let before = cpu.clone();
    // A zero-sized and an overflowing allocation, an unknown uid, an unmapped output pointer.
    assert_eq!(
        alloc(&mut k, &mut cpu, &mut m, 0),
        Err(Error::BadArgument {
            nid: kernel::SCE_KERNEL_ALLOC_MEM_BLOCK
        })
    );
    assert_eq!(
        alloc(&mut k, &mut cpu, &mut m, u32::MAX),
        Err(Error::BadArgument {
            nid: kernel::SCE_KERNEL_ALLOC_MEM_BLOCK
        })
    );
    cpu.r[2] = before.r[2];
    cpu.r[0] = 0xdead;
    cpu.r[1] = STACK;
    assert!(matches!(
        k.call(kernel::SCE_KERNEL_GET_MEM_BLOCK_BASE, &mut cpu, &mut m),
        Err(Error::BadArgument { .. })
    ));
    let uid = alloc(&mut k, &mut cpu, &mut m, 0x1000).unwrap();
    cpu.r[0] = uid;
    cpu.r[1] = 0x10;
    cpu.r[15] = 0x1234;
    assert!(matches!(
        k.call(kernel::SCE_KERNEL_GET_MEM_BLOCK_BASE, &mut cpu, &mut m),
        Err(Error::Memory(_))
    ));
    assert_eq!(
        cpu.r[15], 0x1234,
        "a failed call does not return to the caller"
    );
}

#[test]
fn an_unknown_import_is_reported_not_answered() {
    let (mut k, mut cpu, mut m) = setup();
    cpu.r[0] = 5;
    assert_eq!(
        k.call(0x1234_5678, &mut cpu, &mut m),
        Err(Error::Unhandled { nid: 0x1234_5678 })
    );
    assert_eq!((cpu.r[0], cpu.r[15]), (5, 0));
}

#[test]
fn gxm_map_memory_succeeds() {
    let (mut k, mut cpu, mut m) = setup();
    cpu.r[0] = 0x6000_0000;
    k.call(kernel::SCE_GXM_MAP_MEMORY, &mut cpu, &mut m)
        .unwrap();
    assert_eq!(cpu.r[0], 0);
}

#[test]
fn tls_areas_are_per_key_zeroed_and_stable() {
    let (mut k, mut cpu, mut m) = setup();
    let mut tls = |key: u32| {
        cpu.r[0] = key;
        k.call(kernel::SCE_KERNEL_GET_TLS_ADDR, &mut cpu, &mut m)
            .unwrap();
        cpu.r[0]
    };
    let (a, b) = (tls(0), tls(1));
    assert_ne!(a, b);
    assert_eq!(tls(0), a);
    assert_eq!(m.read_u32(a).unwrap(), 0);
}

#[test]
fn lightweight_mutexes_count_and_unknown_ones_are_refused() {
    let (mut k, mut cpu, mut m) = setup();
    let mut call = |nid: u32, r: [u32; 4]| {
        cpu.r[..4].copy_from_slice(&r);
        k.call(nid, &mut cpu, &mut m).map(|_| cpu.r[0])
    };
    let work = STACK + 0x40;
    // An unknown mutex is reported to the guest as SCE_KERNEL_ERROR_UNKNOWN_LW_MUTEX_ID, not as a host error.
    assert_eq!(
        call(kernel::SCE_KERNEL_LOCK_LW_MUTEX, [work, 1, 0, 0]),
        Ok(0x8002_8181)
    );
    assert_eq!(
        call(kernel::SCE_KERNEL_CREATE_LW_MUTEX, [work, 0, 0, 0]),
        Ok(0)
    );
    assert_eq!(
        call(kernel::SCE_KERNEL_LOCK_LW_MUTEX, [work, 1, 0, 0]),
        Ok(0)
    );
    assert_eq!(
        call(kernel::SCE_KERNEL_TRY_LOCK_LW_MUTEX, [work, 1, 0, 0]),
        Ok(0)
    );
    assert_eq!(
        call(kernel::SCE_KERNEL_UNLOCK_LW_MUTEX, [work, 2, 0, 0]),
        Ok(0)
    );
    assert_eq!(
        call(kernel::SCE_KERNEL_DELETE_LW_MUTEX, [work, 0, 0, 0]),
        Ok(0)
    );
    assert_eq!(
        call(kernel::SCE_KERNEL_UNLOCK_LW_MUTEX, [work, 1, 0, 0]),
        Ok(0x8002_8181)
    );
}

#[test]
fn the_main_thread_has_an_id_and_conditions_signal_nobody() {
    let (mut k, mut cpu, mut m) = setup();
    k.call(kernel::SCE_KERNEL_GET_THREAD_ID, &mut cpu, &mut m)
        .unwrap();
    assert_ne!(cpu.r[0], 0);
    for nid in [
        kernel::SCE_KERNEL_CREATE_LW_COND,
        kernel::SCE_KERNEL_SIGNAL_LW_COND,
        kernel::SCE_KERNEL_SIGNAL_LW_COND_ALL,
        kernel::SCE_KERNEL_DELETE_LW_COND,
    ] {
        cpu.r[0] = STACK + 0x80; // the condition's work area
        k.call(nid, &mut cpu, &mut m).unwrap();
        assert_eq!(cpu.r[0], 0);
    }
    // Signalling a condition that does not exist (any more) is an error code for the guest.
    cpu.r[0] = STACK + 0x80;
    k.call(kernel::SCE_KERNEL_SIGNAL_LW_COND, &mut cpu, &mut m)
        .unwrap();
    assert_eq!(cpu.r[0], 0x8002_81c1);
}

#[test]
fn memset_checks_the_range_before_touching_anything() {
    let (mut k, mut cpu, mut m) = setup();
    cpu.r[..4].copy_from_slice(&[STACK + 0x100, 0xab, 0x10, 0]);
    k.call(kernel::SCE_CLIB_MEMSET, &mut cpu, &mut m).unwrap();
    assert_eq!(
        (cpu.r[0], m.read_u8(STACK + 0x10f).unwrap()),
        (STACK + 0x100, 0xab)
    );
    // A huge length over unmapped memory is an error, not an allocation of that size.
    cpu.r[..4].copy_from_slice(&[STACK + 0x100, 0xcd, 0xffff_ff00, 0]);
    assert!(matches!(
        k.call(kernel::SCE_CLIB_MEMSET, &mut cpu, &mut m),
        Err(Error::Memory(_))
    ));
    assert_eq!(m.read_u8(STACK + 0x100).unwrap(), 0xab);
}
