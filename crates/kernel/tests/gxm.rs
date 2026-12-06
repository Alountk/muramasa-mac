//! `sceGxm` objects: lifecycle, memory mapping, contexts, render targets, surfaces, sync objects and scenes.
use cpu::Cpu;
use kernel::*;
use loader::Memory;

const STACK: u32 = 0x7000_0000;
const SP: u32 = STACK + 0x800;
const P: u32 = STACK + 0x100; // scratch parameter blocks
const OUT: u32 = STACK + 0x400;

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

    fn call(&mut self, nid: u32, regs: [u32; 4], stack: &[u32]) -> u32 {
        for (i, w) in stack.iter().enumerate() {
            self.memory.write_u32(SP + 4 * i as u32, *w).unwrap();
        }
        let mut cpu = Cpu::new(0);
        cpu.r[..4].copy_from_slice(&regs);
        cpu.r[13] = SP;
        cpu.r[14] = 0x8100_0101;
        self.kernel.call(nid, &mut cpu, &mut self.memory).unwrap();
        cpu.r[0]
    }

    /// Initialises with the minimum parameter buffer.
    fn init(&mut self) {
        // flags, pending count, callback, callback data size, parameter buffer size (at +16)
        for (i, w) in [0, 2, 0x8100_0001, 0x10, 0x4_0000].iter().enumerate() {
            self.memory.write_u32(P + 4 * i as u32, *w).unwrap();
        }
        assert_eq!(self.call(SCE_GXM_INITIALIZE, [P, 0, 0, 0], &[]), 0);
    }

    fn context(&mut self) -> u32 {
        self.memory.write(P, &[0; 0x2c]).unwrap();
        assert_eq!(self.call(SCE_GXM_CREATE_CONTEXT, [P, OUT, 0, 0], &[]), 0);
        self.memory.read_u32(OUT).unwrap()
    }

    fn target(&mut self, width: u16, height: u16) -> u32 {
        self.memory.write_u32(P, 0).unwrap();
        self.memory.write_u16(P + 4, width).unwrap();
        self.memory.write_u16(P + 6, height).unwrap();
        assert_eq!(
            self.call(SCE_GXM_CREATE_RENDER_TARGET, [P, OUT, 0, 0], &[]),
            0
        );
        self.memory.read_u32(OUT).unwrap()
    }
}

#[test]
fn nothing_works_before_initialisation_and_it_happens_once() {
    let mut r = Rig::new();
    assert_eq!(
        r.call(SCE_GXM_MAP_MEMORY, [0x8000_0000, 0x1000, 3, 0], &[]),
        0x805b_0000
    );
    assert_eq!(r.call(SCE_GXM_TERMINATE, [0; 4], &[]), 0x805b_0000);
    r.init();
    assert!(r.kernel.gxm().is_initialized());
    assert_eq!(r.call(SCE_GXM_INITIALIZE, [P, 0, 0, 0], &[]), 0x805b_0001);
    assert_eq!(r.call(SCE_GXM_TERMINATE, [0; 4], &[]), 0);
    assert!(!r.kernel.gxm().is_initialized());
}

#[test]
fn a_parameter_buffer_below_the_minimum_is_invalid() {
    let mut r = Rig::new();
    r.memory.write_u32(P + 16, 0x1_0000).unwrap();
    assert_eq!(r.call(SCE_GXM_INITIALIZE, [P, 0, 0, 0], &[]), 0x805b_0003);
    assert!(!r.kernel.gxm().is_initialized());
}

#[test]
fn memory_is_mapped_and_unmapped_by_its_base() {
    let mut r = Rig::new();
    r.init();
    assert_eq!(
        r.call(SCE_GXM_MAP_MEMORY, [0xa000_0000, 0x10_0000, 3, 0], &[]),
        0
    );
    assert_eq!(r.call(SCE_GXM_UNMAP_MEMORY, [0xa000_0000, 0, 0, 0], &[]), 0);
    assert_eq!(
        r.call(SCE_GXM_UNMAP_MEMORY, [0xa000_0000, 0, 0, 0], &[]),
        0x805b_0003
    );
}

#[test]
fn shader_code_memory_gets_distinct_offsets() {
    let mut r = Rig::new();
    r.init();
    assert_eq!(
        r.call(
            SCE_GXM_MAP_VERTEX_USSE_MEMORY,
            [0xa010_0000, 0x1000, OUT, 0],
            &[]
        ),
        0
    );
    let first = r.memory.read_u32(OUT).unwrap();
    assert_eq!(
        r.call(
            SCE_GXM_MAP_FRAGMENT_USSE_MEMORY,
            [0xa020_0000, 0x2000, OUT, 0],
            &[]
        ),
        0
    );
    assert_eq!(r.memory.read_u32(OUT).unwrap(), first + 0x1000);
    assert_eq!(
        r.call(
            SCE_GXM_UNMAP_VERTEX_USSE_MEMORY,
            [0xa010_0000, 0, 0, 0],
            &[]
        ),
        0
    );
    assert_eq!(
        r.call(
            SCE_GXM_UNMAP_FRAGMENT_USSE_MEMORY,
            [0xa010_0000, 0, 0, 0],
            &[]
        ),
        0x805b_0003
    );
}

#[test]
fn objects_get_distinct_readable_handles_and_can_be_destroyed_once() {
    let mut r = Rig::new();
    r.init();
    let ctx = r.context();
    let rt = r.target(960, 544);
    assert_eq!(r.call(SCE_GXM_SYNC_OBJECT_CREATE, [OUT, 0, 0, 0], &[]), 0);
    let sync = r.memory.read_u32(OUT).unwrap();
    assert!(ctx != rt && rt != sync && ctx != sync);
    // A stray read of a handle finds zeros, not a fault.
    assert_eq!(r.memory.read_u32(ctx).unwrap(), 0);
    assert_eq!(r.kernel.gxm().target_size(rt), Some((960, 544)));
    assert_eq!(r.call(SCE_GXM_DESTROY_CONTEXT, [ctx, 0, 0, 0], &[]), 0);
    assert_eq!(
        r.call(SCE_GXM_DESTROY_CONTEXT, [ctx, 0, 0, 0], &[]),
        0x805b_0003
    );
    assert_eq!(r.call(SCE_GXM_DESTROY_RENDER_TARGET, [rt, 0, 0, 0], &[]), 0);
    assert_eq!(r.call(SCE_GXM_SYNC_OBJECT_DESTROY, [sync, 0, 0, 0], &[]), 0);
    assert_eq!(
        r.call(SCE_GXM_SYNC_OBJECT_DESTROY, [sync, 0, 0, 0], &[]),
        0x805b_0003
    );
}

#[test]
fn a_render_target_needs_a_size() {
    let mut r = Rig::new();
    r.init();
    r.memory.write(P, &[0; 0x14]).unwrap();
    assert_eq!(
        r.call(SCE_GXM_CREATE_RENDER_TARGET, [P, OUT, 0, 0], &[]),
        0x805b_0003
    );
}

#[test]
fn surfaces_record_what_the_game_gave_them() {
    let mut r = Rig::new();
    r.init();
    let surface = STACK + 0x600;
    // format, type, scale mode in r1..r3; output register size, width, height, stride, data on the stack.
    r.call(
        SCE_GXM_COLOR_SURFACE_INIT,
        [surface, 0x8000_0000, 0, 0],
        &[1, 960, 544, 1024, 0xa100_0000],
    );
    let words: Vec<u32> = (0..8)
        .map(|i| r.memory.read_u32(surface + 4 * i).unwrap())
        .collect();
    assert_eq!(words, [1, 0x8000_0000, 0, 960, 544, 1024, 0xa100_0000, 1]);
    let depth = STACK + 0x700;
    // The surface is 0x14 bytes: the word after it is not ours to write.
    r.memory.write_u32(depth + 0x14, 0x5eed).unwrap();
    r.call(
        SCE_GXM_DEPTH_STENCIL_SURFACE_INIT,
        [depth, 4, 0, 1024],
        &[0xa200_0000, 0xa210_0000],
    );
    let words: Vec<u32> = (0..5)
        .map(|i| r.memory.read_u32(depth + 4 * i).unwrap())
        .collect();
    assert_eq!(words, [4, 0, 1024, 0xa200_0000, 0xa210_0000]);
    assert_eq!(r.memory.read_u32(depth + 0x14).unwrap(), 0x5eed);
}

#[test]
fn a_scene_is_recorded_between_begin_and_end() {
    let mut r = Rig::new();
    r.init();
    let ctx = r.context();
    let rt = r.target(960, 544);
    let (color, depth) = (STACK + 0x600, STACK + 0x700);
    // flags, render target, valid region in r1..r3; vertex sync, fragment sync, colour, depth on the stack.
    let begin = |r: &mut Rig| r.call(SCE_GXM_BEGIN_SCENE, [ctx, 0, rt, 0], &[0, 0, color, depth]);
    assert_eq!(begin(&mut r), 0);
    assert_eq!(begin(&mut r), 0x805b_0003, "a scene is already open");
    assert_eq!(
        r.call(SCE_GXM_END_SCENE, [ctx ^ 0x40, 0, 0, 0], &[]),
        0x805b_0003,
        "another context"
    );
    assert_eq!(r.call(SCE_GXM_END_SCENE, [ctx, 0, 0, 0], &[]), 0);
    assert_eq!(
        r.kernel.gxm().finished_scenes,
        [Scene {
            context: ctx,
            target: rt,
            color_surface: color,
            depth_stencil: depth,
            fragment_sync: 0
        }]
    );
    assert_eq!(
        r.call(SCE_GXM_END_SCENE, [ctx, 0, 0, 0], &[]),
        0x805b_0003,
        "nothing open"
    );
}

#[test]
fn presenting_and_waiting_succeed() {
    let mut r = Rig::new();
    r.init();
    assert_eq!(
        r.call(SCE_GXM_DISPLAY_QUEUE_ADD_ENTRY, [0, 0, 0, 0], &[]),
        0
    );
    assert_eq!(r.kernel.gxm().presented, 1);
    for nid in [
        SCE_GXM_FINISH,
        SCE_GXM_DISPLAY_QUEUE_FINISH,
        SCE_GXM_PAD_HEARTBEAT,
    ] {
        assert_eq!(r.call(nid, [0; 4], &[]), 0);
    }
}

#[test]
fn handle_slots_are_reused_after_destruction() {
    let mut r = Rig::new();
    r.init();
    let first = r.context();
    // Far more create/destroy cycles than the region has slots.
    for _ in 0..3000 {
        let ctx = r.context();
        assert_eq!(r.call(SCE_GXM_DESTROY_CONTEXT, [ctx, 0, 0, 0], &[]), 0);
    }
    let live = r.context();
    assert_ne!(live, first, "live handles stay distinct");
    // Terminating destroys everything and a new initialisation starts clean.
    assert_eq!(r.call(SCE_GXM_TERMINATE, [0; 4], &[]), 0);
    r.init();
    assert_eq!(
        r.call(SCE_GXM_DESTROY_CONTEXT, [first, 0, 0, 0], &[]),
        0x805b_0003
    );
    assert_eq!(r.context(), first, "the slots start over");
}

#[test]
fn a_failed_output_write_does_not_consume_a_handle() {
    let mut r = Rig::new();
    r.init();
    r.memory.write(P, &[0; 0x2c]).unwrap();
    let mut cpu = Cpu::new(0);
    cpu.r[..2].copy_from_slice(&[P, 0xdead_0000]);
    cpu.r[13] = SP;
    cpu.r[14] = 0x8100_0101;
    assert!(matches!(
        r.kernel
            .call(SCE_GXM_CREATE_CONTEXT, &mut cpu, &mut r.memory),
        Err(Error::Memory(_))
    ));
    // The first handle of a clean library is the start of the handle region: the failed call took nothing.
    let a = r.context();
    let mut clean = Rig::new();
    clean.init();
    assert_eq!(a, clean.context());
    r.call(SCE_GXM_DESTROY_CONTEXT, [a, 0, 0, 0], &[]);
    assert_eq!(r.context(), a, "a released slot is reused");
}

#[test]
fn a_destroyed_contexts_scene_cannot_be_ended_through_a_reused_handle() {
    let mut r = Rig::new();
    r.init();
    let old = r.context();
    let rt = r.target(960, 544);
    let (color, depth) = (STACK + 0x600, STACK + 0x700);
    assert_eq!(
        r.call(SCE_GXM_BEGIN_SCENE, [old, 0, rt, 0], &[0, 0, color, depth]),
        0
    );
    assert_eq!(r.call(SCE_GXM_DESTROY_CONTEXT, [old, 0, 0, 0], &[]), 0);
    let new = r.context();
    assert_eq!(new, old, "the handle is reused");
    assert_eq!(r.call(SCE_GXM_END_SCENE, [new, 0, 0, 0], &[]), 0x805b_0003);
    assert!(r.kernel.gxm().finished_scenes.is_empty());
}
