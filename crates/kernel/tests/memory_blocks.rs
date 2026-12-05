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
