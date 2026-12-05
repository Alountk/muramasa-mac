//! `SceGxmTexture` descriptors: initialisation, validation, getters and setters.
use cpu::Cpu;
use kernel::*;
use loader::Memory;

const STACK: u32 = 0x7000_0000;
const TEX: u32 = STACK + 0x100;
const DATA: u32 = 0x7000_0200;
const UBC3_ABGR: u32 = 0x8700_0000;
const A8B8G8R8: u32 = 0x0c00_0000;

struct Rig {
    kernel: Kernel,
    memory: Memory,
}

impl Rig {
    fn new() -> Rig {
        let mut memory = Memory::new();
        memory.map(STACK, 0x1000).unwrap();
        Rig {
            kernel: Kernel::new(),
            memory,
        }
    }

    fn call(&mut self, nid: u32, regs: [u32; 4], stack: [u32; 2]) -> u32 {
        let mut cpu = Cpu::new(0);
        cpu.r[..4].copy_from_slice(&regs);
        cpu.r[13] = STACK + 0x800;
        self.memory.write_u32(cpu.r[13], stack[0]).unwrap();
        self.memory.write_u32(cpu.r[13] + 4, stack[1]).unwrap();
        cpu.r[14] = 0x8100_0101;
        self.kernel.call(nid, &mut cpu, &mut self.memory).unwrap();
        cpu.r[0]
    }

    fn init(&mut self, nid: u32, data: u32, format: u32, w: u32, h: u32, mips: u32) -> u32 {
        self.call(nid, [TEX, data, format, w], [h, mips])
    }

    fn words(&self) -> Vec<u32> {
        (0..4)
            .map(|i| self.memory.read_u32(TEX + 4 * i).unwrap())
            .collect()
    }
}

#[test]
fn linear_texture_reports_what_it_was_built_with() {
    let mut r = Rig::new();
    assert_eq!(
        r.init(SCE_GXM_TEXTURE_INIT_LINEAR, DATA, UBC3_ABGR, 1024, 512, 1),
        0
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_GET_WIDTH, [TEX, 0, 0, 0], [0, 0]),
        1024
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_GET_HEIGHT, [TEX, 0, 0, 0], [0, 0]),
        512
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_GET_FORMAT, [TEX, 0, 0, 0], [0, 0]),
        UBC3_ABGR
    );
    assert_eq!(r.words()[2], DATA, "the data address is word 2");
}

#[test]
fn format_roundtrips_for_plain_and_compressed_formats() {
    let mut r = Rig::new();
    for format in [A8B8G8R8, UBC3_ABGR, 0x0c00_3000, 0x8500_2000] {
        assert_eq!(
            r.init(SCE_GXM_TEXTURE_INIT_LINEAR, DATA, format, 16, 16, 1),
            0
        );
        assert_eq!(
            r.call(SCE_GXM_TEXTURE_GET_FORMAT, [TEX, 0, 0, 0], [0, 0]),
            format
        );
    }
}

#[test]
fn swizzled_and_cube_need_powers_of_two_and_cubes_are_square() {
    let mut r = Rig::new();
    assert_eq!(
        r.init(SCE_GXM_TEXTURE_INIT_SWIZZLED, DATA, A8B8G8R8, 256, 64, 1),
        0
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_GET_WIDTH, [TEX, 0, 0, 0], [0, 0]),
        256
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_GET_HEIGHT, [TEX, 0, 0, 0], [0, 0]),
        64
    );
    assert_eq!(
        r.init(SCE_GXM_TEXTURE_INIT_SWIZZLED, DATA, A8B8G8R8, 100, 64, 1),
        ERR_INVALID_VALUE
    );
    assert_eq!(
        r.init(SCE_GXM_TEXTURE_INIT_CUBE, DATA, A8B8G8R8, 64, 32, 1),
        ERR_INVALID_VALUE
    );
    assert_eq!(
        r.init(SCE_GXM_TEXTURE_INIT_CUBE, DATA, A8B8G8R8, 64, 64, 1),
        0
    );
    assert_eq!(
        r.init(
            SCE_GXM_TEXTURE_INIT_SWIZZLED_ARBITRARY,
            DATA,
            A8B8G8R8,
            100,
            60,
            1
        ),
        0
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_GET_WIDTH, [TEX, 0, 0, 0], [0, 0]),
        100
    );
}

#[test]
fn bad_arguments_are_refused_and_leave_the_descriptor_alone() {
    let mut r = Rig::new();
    r.init(SCE_GXM_TEXTURE_INIT_LINEAR, DATA, A8B8G8R8, 8, 8, 1);
    let before = r.words();
    for (data, w, h, mips) in [
        (DATA + 4, 8, 8, 1),
        (DATA, 0, 8, 1),
        (DATA, 8, 4097, 1),
        (DATA, 8, 8, 0),
        (DATA, 8, 8, 14),
    ] {
        assert_eq!(
            r.init(SCE_GXM_TEXTURE_INIT_LINEAR, data, A8B8G8R8, w, h, mips),
            ERR_INVALID_VALUE
        );
        assert_eq!(r.words(), before);
    }
    assert_eq!(
        r.init(SCE_GXM_TEXTURE_INIT_LINEAR, DATA, A8B8G8R8, 4096, 4096, 13),
        0,
        "the largest allowed"
    );
}

#[test]
fn setters_change_only_their_field() {
    let mut r = Rig::new();
    r.init(SCE_GXM_TEXTURE_INIT_LINEAR, DATA, UBC3_ABGR, 64, 32, 1);
    let base = r.words();
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_SET_U_ADDR_MODE, [TEX, 2, 0, 0], [0, 0]),
        0
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_SET_V_ADDR_MODE, [TEX, 3, 0, 0], [0, 0]),
        0
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_SET_MAG_FILTER, [TEX, 1, 0, 0], [0, 0]),
        0
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_SET_MIN_FILTER, [TEX, 1, 0, 0], [0, 0]),
        0
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_SET_MIP_FILTER, [TEX, 0x200, 0, 0], [0, 0]),
        0
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_SET_MIPMAP_COUNT, [TEX, 5, 0, 0], [0, 0]),
        0
    );
    let w = r.words();
    assert_eq!(w[0] >> 6 & 7, 2);
    assert_eq!(w[0] >> 3 & 7, 3);
    assert_eq!(w[0] >> 12 & 3, 1);
    assert_eq!(w[0] >> 10 & 3, 1);
    assert_eq!(w[0] >> 9 & 1, 1);
    assert_eq!(w[0] >> 17 & 15, 5);
    assert_eq!(
        (w[1], w[2], w[3]),
        (base[1], base[2], base[3]),
        "other words untouched"
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_GET_WIDTH, [TEX, 0, 0, 0], [0, 0]),
        64
    );
    assert_eq!(
        r.call(SCE_GXM_TEXTURE_SET_MIP_FILTER, [TEX, 0, 0, 0], [0, 0]),
        0
    );
    assert_eq!(r.words()[0] >> 9 & 1, 0);
}

#[test]
fn setters_refuse_out_of_range_values_without_changing_anything() {
    let mut r = Rig::new();
    r.init(SCE_GXM_TEXTURE_INIT_LINEAR, DATA, A8B8G8R8, 8, 8, 1);
    let before = r.words();
    for (nid, v) in [
        (SCE_GXM_TEXTURE_SET_U_ADDR_MODE, 8),
        (SCE_GXM_TEXTURE_SET_V_ADDR_MODE, 8),
        (SCE_GXM_TEXTURE_SET_MAG_FILTER, 4),
        (SCE_GXM_TEXTURE_SET_MIN_FILTER, 4),
        (SCE_GXM_TEXTURE_SET_MIP_FILTER, 0x100),
        (SCE_GXM_TEXTURE_SET_MIPMAP_COUNT, 0),
        (SCE_GXM_TEXTURE_SET_MIPMAP_COUNT, 14),
        (SCE_GXM_TEXTURE_SET_PALETTE, DATA + 4),
    ] {
        assert_eq!(
            r.call(nid, [TEX, v, 0, 0], [0, 0]),
            ERR_INVALID_VALUE,
            "{nid:#x} {v:#x}"
        );
        assert_eq!(r.words(), before);
    }
}

#[test]
fn palette_address_is_kept_and_does_not_disturb_the_rest() {
    let mut r = Rig::new();
    r.init(SCE_GXM_TEXTURE_INIT_LINEAR, DATA, 0x9500_0000, 8, 8, 1);
    let before = r.words();
    assert_eq!(
        r.call(
            SCE_GXM_TEXTURE_SET_PALETTE,
            [TEX, 0x7000_0400, 0, 0],
            [0, 0]
        ),
        0
    );
    let w = r.words();
    assert_eq!(w[3] & 0x03ff_ffff, 0x7000_0400 >> 6);
    assert_eq!(w[3] >> 26, before[3] >> 26, "the format bits stay");
    assert_eq!((w[0], w[1], w[2]), (before[0], before[1], before[2]));
}

#[test]
fn texture_calls_work_before_gxm_is_initialised() {
    // No sceGxmInitialize anywhere in this file: the descriptor is plain data.
    let mut r = Rig::new();
    assert_eq!(
        r.init(SCE_GXM_TEXTURE_INIT_LINEAR, DATA, A8B8G8R8, 4, 4, 1),
        0
    );
}

#[test]
fn wrapping_addresses_are_refused() {
    let mut r = Rig::new();
    let mut cpu = Cpu::new(0);
    cpu.r[0] = 0xffff_fffc;
    cpu.r[13] = STACK + 0x800;
    cpu.r[14] = 0x8100_0101;
    assert!(r
        .kernel
        .call(SCE_GXM_TEXTURE_GET_WIDTH, &mut cpu, &mut r.memory)
        .is_err());
}

#[test]
fn a_descriptor_that_straddles_the_end_of_memory_is_left_alone() {
    let mut r = Rig::new();
    // Only the first 8 bytes of the descriptor are mapped.
    let edge = STACK + 0x1000 - 8;
    r.memory.write_u32(edge, 0x1111_1111).unwrap();
    r.memory.write_u32(edge + 4, 0x2222_2222).unwrap();
    let mut cpu = Cpu::new(0);
    cpu.r[..4].copy_from_slice(&[edge, DATA, A8B8G8R8, 8]);
    cpu.r[13] = STACK + 0x800;
    r.memory.write_u32(cpu.r[13], 8).unwrap();
    r.memory.write_u32(cpu.r[13] + 4, 1).unwrap();
    cpu.r[14] = 0x8100_0101;
    assert!(r
        .kernel
        .call(SCE_GXM_TEXTURE_INIT_LINEAR, &mut cpu, &mut r.memory)
        .is_err());
    assert_eq!(r.memory.read_u32(edge).unwrap(), 0x1111_1111);
    assert_eq!(r.memory.read_u32(edge + 4).unwrap(), 0x2222_2222);
}

#[test]
fn getters_do_not_care_about_the_stack_pointer() {
    let mut r = Rig::new();
    r.init(SCE_GXM_TEXTURE_INIT_LINEAR, DATA, A8B8G8R8, 8, 8, 1);
    let mut cpu = Cpu::new(0);
    cpu.r[0] = TEX;
    cpu.r[13] = 0xffff_fff8;
    cpu.r[14] = 0x8100_0101;
    r.kernel
        .call(SCE_GXM_TEXTURE_GET_WIDTH, &mut cpu, &mut r.memory)
        .unwrap();
    assert_eq!(cpu.r[0], 8);
}
