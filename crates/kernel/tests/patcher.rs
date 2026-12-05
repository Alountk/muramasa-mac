//! The shader patcher's object model: registered programs and the vertex and fragment programs built from them.
use cpu::Cpu;
use kernel::*;
use loader::Memory;

const STACK: u32 = 0x7000_0000;
const PARAMS: u32 = STACK + 0x100;
const OUT: u32 = STACK + 0x200;
const PROGRAM: u32 = STACK + 0x300;
const ATTRS: u32 = STACK + 0x500;
const SP: u32 = STACK + 0x800;

struct Rig {
    kernel: Kernel,
    memory: Memory,
}

impl Rig {
    /// A rig with GXM initialised and one valid GXP header in memory.
    fn new() -> Rig {
        let mut memory = Memory::new();
        memory.map(STACK, 0x1000).unwrap();
        memory.map(0x7001_0000, 0x4000).unwrap();
        let mut r = Rig {
            kernel: Kernel::new(),
            memory,
        };
        // sceGxmInitialize reads the parameter-buffer size at +16.
        r.memory.write_u32(PARAMS + 16, 0x10_0000).unwrap();
        assert_eq!(r.call(SCE_GXM_INITIALIZE, [PARAMS, 0, 0, 0], &[]), 0);
        r.memory.write(PROGRAM, b"GXP\0").unwrap();
        r.memory.write_u32(PROGRAM + 4, 0x0200_0501).unwrap();
        r.memory.write_u32(PROGRAM + 8, 0x100).unwrap();
        r
    }

    fn call(&mut self, nid: u32, regs: [u32; 4], stack: &[u32]) -> u32 {
        let mut cpu = Cpu::new(0);
        cpu.r[..4].copy_from_slice(&regs);
        cpu.r[13] = SP;
        for (i, w) in stack.iter().enumerate() {
            self.memory.write_u32(SP + 4 * i as u32, *w).unwrap();
        }
        cpu.r[14] = 0x8100_0101;
        self.kernel.call(nid, &mut cpu, &mut self.memory).unwrap();
        cpu.r[0]
    }

    fn patcher(&mut self) -> u32 {
        assert_eq!(
            self.call(SCE_GXM_SHADER_PATCHER_CREATE, [PARAMS, OUT, 0, 0], &[]),
            0
        );
        self.memory.read_u32(OUT).unwrap()
    }

    fn register(&mut self, patcher: u32) -> u32 {
        assert_eq!(
            self.call(
                SCE_GXM_SHADER_PATCHER_REGISTER_PROGRAM,
                [patcher, PROGRAM, OUT, 0],
                &[]
            ),
            0
        );
        self.memory.read_u32(OUT).unwrap()
    }

    fn vertex(&mut self, patcher: u32, id: u32) -> u32 {
        let r = self.call(
            SCE_GXM_SHADER_PATCHER_CREATE_VERTEX_PROGRAM,
            [patcher, id, ATTRS, 1],
            &[ATTRS, 1, OUT],
        );
        assert_eq!(r, 0);
        self.memory.read_u32(OUT).unwrap()
    }

    fn fragment(&mut self, patcher: u32, id: u32) -> u32 {
        let r = self.call(
            SCE_GXM_SHADER_PATCHER_CREATE_FRAGMENT_PROGRAM,
            [patcher, id, 0, 0],
            &[0, 0, OUT],
        );
        assert_eq!(r, 0);
        self.memory.read_u32(OUT).unwrap()
    }
}

#[test]
fn the_patcher_needs_gxm_to_be_initialised() {
    let mut r = Rig::new();
    r.call(SCE_GXM_TERMINATE, [0; 4], &[]);
    assert_eq!(
        r.call(SCE_GXM_SHADER_PATCHER_CREATE, [PARAMS, OUT, 0, 0], &[]),
        ERR_UNINITIALIZED
    );
}

#[test]
fn a_registered_program_can_be_found_by_its_id() {
    let mut r = Rig::new();
    let patcher = r.patcher();
    let id = r.register(patcher);
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_GET_PROGRAM_FROM_ID,
            [id, 0, 0, 0],
            &[]
        ),
        PROGRAM
    );
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_GET_PROGRAM_FROM_ID,
            [id + 0x40, 0, 0, 0],
            &[]
        ),
        0
    );
    assert_ne!(id, patcher);
}

#[test]
fn registering_something_that_is_not_a_program_is_refused() {
    let mut r = Rig::new();
    let patcher = r.patcher();
    r.memory.write(PROGRAM, b"NOPE").unwrap();
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_REGISTER_PROGRAM,
            [patcher, PROGRAM, OUT, 0],
            &[]
        ),
        ERR_INVALID_VALUE
    );
    assert_eq!(r.kernel.patchers().live_objects(), 1, "only the patcher");
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_REGISTER_PROGRAM,
            [patcher + 0x40, PROGRAM, OUT, 0],
            &[]
        ),
        ERR_INVALID_VALUE,
        "unknown patcher"
    );
}

#[test]
fn programs_are_built_from_a_registered_id_and_released_by_reference_count() {
    let mut r = Rig::new();
    let patcher = r.patcher();
    let id = r.register(patcher);
    let (v, f) = (r.vertex(patcher, id), r.fragment(patcher, id));
    assert_ne!(v, f);
    assert_eq!(r.kernel.patchers().live_objects(), 4);
    // A vertex program is not released as a fragment one, nor through another patcher.
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_RELEASE_FRAGMENT_PROGRAM,
            [patcher, v, 0, 0],
            &[]
        ),
        ERR_INVALID_VALUE
    );
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_RELEASE_VERTEX_PROGRAM,
            [patcher + 0x40, v, 0, 0],
            &[]
        ),
        ERR_INVALID_VALUE
    );
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_RELEASE_VERTEX_PROGRAM,
            [patcher, v, 0, 0],
            &[]
        ),
        0
    );
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_RELEASE_VERTEX_PROGRAM,
            [patcher, v, 0, 0],
            &[]
        ),
        ERR_INVALID_VALUE
    );
    assert_eq!(r.kernel.patchers().live_objects(), 3);
}

#[test]
fn building_needs_an_id_of_the_same_patcher_and_a_sane_description() {
    let mut r = Rig::new();
    let (a, b) = (r.patcher(), r.patcher());
    let id = r.register(a);
    let make = |r: &mut Rig, patcher, id, count, streams| {
        r.call(
            SCE_GXM_SHADER_PATCHER_CREATE_VERTEX_PROGRAM,
            [patcher, id, ATTRS, count],
            &[ATTRS, streams, OUT],
        )
    };
    assert_eq!(
        make(&mut r, b, id, 1, 1),
        ERR_INVALID_VALUE,
        "an id of another patcher"
    );
    assert_eq!(
        make(&mut r, a, id + 0x40, 1, 1),
        ERR_INVALID_VALUE,
        "an unknown id"
    );
    assert_eq!(
        make(&mut r, a, id, 17, 1),
        ERR_INVALID_VALUE,
        "too many attributes"
    );
    assert_eq!(
        make(&mut r, a, id, 1, 5),
        ERR_INVALID_VALUE,
        "too many streams"
    );
    assert_eq!(
        r.kernel.patchers().live_objects(),
        3,
        "the refusals built nothing"
    );
}

#[test]
fn unregistering_waits_for_the_programs_built_from_it() {
    let mut r = Rig::new();
    let patcher = r.patcher();
    let id = r.register(patcher);
    let v = r.vertex(patcher, id);
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_UNREGISTER_PROGRAM,
            [patcher, id, 0, 0],
            &[]
        ),
        ERR_INVALID_VALUE
    );
    r.call(
        SCE_GXM_SHADER_PATCHER_RELEASE_VERTEX_PROGRAM,
        [patcher, v, 0, 0],
        &[],
    );
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_UNREGISTER_PROGRAM,
            [patcher, id, 0, 0],
            &[]
        ),
        0
    );
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_GET_PROGRAM_FROM_ID,
            [id, 0, 0, 0],
            &[]
        ),
        0
    );
    assert_eq!(r.kernel.patchers().live_objects(), 1);
}

#[test]
fn destroying_a_patcher_takes_everything_with_it_and_handles_are_reused() {
    let mut r = Rig::new();
    for _ in 0..600 {
        let patcher = r.patcher();
        let id = r.register(patcher);
        r.vertex(patcher, id);
        r.fragment(patcher, id);
        assert_eq!(
            r.call(SCE_GXM_SHADER_PATCHER_DESTROY, [patcher, 0, 0, 0], &[]),
            0
        );
    }
    assert_eq!(r.kernel.patchers().live_objects(), 0);
}

#[test]
fn force_unregister_ends_the_programs_built_from_the_id() {
    let mut r = Rig::new();
    let patcher = r.patcher();
    let id = r.register(patcher);
    r.vertex(patcher, id);
    assert_eq!(
        r.call(
            SCE_GXM_SHADER_PATCHER_FORCE_UNREGISTER_PROGRAM,
            [patcher, id, 0, 0],
            &[]
        ),
        0
    );
    assert_eq!(r.kernel.patchers().live_objects(), 1);
}
