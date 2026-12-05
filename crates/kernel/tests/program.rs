//! `sceGxmProgram*` queries over a synthetic GXP program in guest memory.
use cpu::Cpu;
use kernel::*;
use loader::Memory;

const BASE: u32 = 0x7000_0000;
const PROGRAM: u32 = BASE + 0x100;

/// A program of the measured layout with two attributes and a uniform (and an 8-byte prefix).
fn program() -> Vec<u8> {
    let entries = [
        ("_aPosition", 0x400u32, 0u32),
        ("_aColor", 0x400, 4),
        ("_wvp", 0xe401, 16),
    ];
    let mut b = vec![0u8; 0x70];
    b[0..4].copy_from_slice(b"GXP\0");
    let mut table = vec![0u8; 8];
    let mut names = Vec::new();
    let names_at = 8 + 16 * entries.len();
    for (i, (name, category, resource)) in entries.iter().enumerate() {
        let entry_at = 8 + 16 * i;
        for w in [
            (names_at + names.len() - entry_at) as u32,
            *category,
            1,
            *resource,
        ] {
            table.extend(w.to_le_bytes());
        }
        names.extend(name.as_bytes());
        names.push(0);
    }
    b.extend(table);
    b.extend(names);
    let size = b.len() as u32;
    for (word, v) in [(2, size), (6, 0x1000_0000), (9, 3), (26, 0x70 - 0x68)] {
        b[word * 4..word * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

struct Rig {
    kernel: Kernel,
    memory: Memory,
}

impl Rig {
    fn new() -> Rig {
        let mut memory = Memory::new();
        memory.map(BASE, 0x1000).unwrap();
        memory.write(PROGRAM, &program()).unwrap();
        Rig {
            kernel: Kernel::new(),
            memory,
        }
    }

    fn call(&mut self, nid: u32, a0: u32, a1: u32) -> u32 {
        let mut cpu = Cpu::new(0);
        cpu.r[0] = a0;
        cpu.r[1] = a1;
        cpu.r[13] = BASE + 0x800;
        cpu.r[14] = 0x8100_0101;
        self.kernel.call(nid, &mut cpu, &mut self.memory).unwrap();
        cpu.r[0]
    }
}

#[test]
fn the_count_and_each_parameter_come_from_the_program() {
    let mut r = Rig::new();
    assert_eq!(r.call(SCE_GXM_PROGRAM_GET_PARAMETER_COUNT, PROGRAM, 0), 3);
    let start = PROGRAM + 0x70 + 8;
    for i in 0..3 {
        assert_eq!(
            r.call(SCE_GXM_PROGRAM_GET_PARAMETER, PROGRAM, i),
            start + 16 * i
        );
    }
    assert_eq!(
        r.call(SCE_GXM_PROGRAM_GET_PARAMETER, PROGRAM, 3),
        0,
        "past the last one"
    );
}

#[test]
fn the_resource_index_is_read_from_the_entry() {
    let mut r = Rig::new();
    let indices: Vec<u32> = (0..3)
        .map(|i| {
            let p = r.call(SCE_GXM_PROGRAM_GET_PARAMETER, PROGRAM, i);
            r.call(SCE_GXM_PROGRAM_PARAMETER_GET_RESOURCE_INDEX, p, 0)
        })
        .collect();
    assert_eq!(indices, [0, 4, 16]);
}

#[test]
fn something_that_is_not_a_program_has_no_parameters() {
    let mut r = Rig::new();
    r.memory.write(PROGRAM, b"NOPE").unwrap();
    assert_eq!(r.call(SCE_GXM_PROGRAM_GET_PARAMETER_COUNT, PROGRAM, 0), 0);
    assert_eq!(r.call(SCE_GXM_PROGRAM_GET_PARAMETER, PROGRAM, 0), 0);
    // And an unmapped address is also just "nothing", not a stop.
    assert_eq!(
        r.call(SCE_GXM_PROGRAM_GET_PARAMETER_COUNT, 0x4000_0000, 0),
        0
    );
}

#[test]
fn a_table_that_does_not_fit_in_the_program_is_refused() {
    let mut r = Rig::new();
    // Claim ten parameters: the table would run past the program's declared size.
    r.memory.write_u32(PROGRAM + 9 * 4, 10).unwrap();
    assert_eq!(r.call(SCE_GXM_PROGRAM_GET_PARAMETER_COUNT, PROGRAM, 0), 0);
    assert_eq!(r.call(SCE_GXM_PROGRAM_GET_PARAMETER, PROGRAM, 0), 0);
}

#[test]
fn queries_work_before_gxm_is_initialised() {
    // The program is plain data: nothing here needs sceGxmInitialize.
    let mut r = Rig::new();
    assert_eq!(r.call(SCE_GXM_PROGRAM_GET_PARAMETER_COUNT, PROGRAM, 0), 3);
}
