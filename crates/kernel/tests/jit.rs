//! Translated blocks behind `System::enable_jit` must not change what the driving loops promise.

use cpu::Cpu;
use kernel::{System, SystemError, SCE_KERNEL_GET_PROCESS_TIME_WIDE};

const CODE: u32 = 0x8100_0000;

fn system() -> System {
    let mut s = System::new();
    s.memory.map(CODE, 0x1000).unwrap();
    s.memory.map(0x2000_0000, 0x1000).unwrap();
    // movs r0, #7 ; movs r1, #1 ; movs r2, #2 ; bx lr
    s.memory
        .write(CODE, &[0x07, 0x20, 0x01, 0x21, 0x02, 0x22, 0x70, 0x47])
        .unwrap();
    s
}

fn call(s: &mut System, max_steps: u64) -> Result<u32, SystemError> {
    let mut cpu = Cpu::new(0);
    cpu.r[13] = 0x2000_0800;
    s.call(&mut cpu, CODE | 1, &[], max_steps, |_, _| {})
}

#[test]
fn a_step_budget_counts_instructions_with_the_jit_on() {
    let mut plain = system();
    let mut jitted = system();
    assert!(jitted.enable_jit());
    // Too small for a block: the interpreter runs, and the limit is hit after the same instructions.
    for max in [1, 2, 3] {
        let a = call(&mut plain, max);
        let b = call(&mut jitted, max);
        assert!(matches!(a, Err(SystemError::StepLimit)), "{a:?}");
        assert!(matches!(b, Err(SystemError::StepLimit)), "{b:?}");
    }
    // Room enough: the same answer.
    assert_eq!(call(&mut plain, 1000).unwrap(), 7);
    assert_eq!(call(&mut jitted, 1000).unwrap(), 7);
}

#[test]
fn a_block_that_fails_reports_the_interpreters_error() {
    let mut s = system();
    assert!(s.enable_jit());
    // ldr r0, [r1] with r1 unmapped, after a few plain instructions.
    s.memory
        .write(CODE, &[0x01, 0x21, 0x02, 0x22, 0x03, 0x23, 0x08, 0x68])
        .unwrap();
    s.memory.write(CODE + 8, &[0x70, 0x47]).unwrap();
    let mut cpu = Cpu::new(0);
    cpu.r[13] = 0x2000_0800;
    // r1 is 1 (from `movs r1, #1`): address 1 is unmapped.
    let e = s
        .call(&mut cpu, CODE | 1, &[], 1000, |_, _| {})
        .unwrap_err();
    assert!(
        matches!(e, SystemError::Cpu(cpu::Error::Access { address: 1, .. })),
        "{e:?}"
    );
}

#[test]
fn an_import_after_a_block_counts_as_one_instruction() {
    let mut s = System::new();
    s.memory.map(CODE, 0x1000).unwrap();
    s.memory.map(0x2000_0000, 0x1000).unwrap();
    let stub = 0x9000_0000;
    s.register_import(stub, "Test", SCE_KERNEL_GET_PROCESS_TIME_WIDE);
    assert!(s.enable_jit());
    // Thirty-one `movs r0, #7`, then `bx r3`: a block of 32 that ends at the import's stub.
    let mut code: Vec<u8> = (0..31).flat_map(|_| [0x07, 0x20]).collect();
    code.extend([0x18, 0x47]);
    s.memory.write(CODE, &code).unwrap();
    let mut cpu = Cpu::new(CODE);
    cpu.thumb = true;
    cpu.r[3] = stub | 1;
    cpu.r[13] = 0x2000_0800;
    cpu.r[14] = CODE | 1;
    s.step(&mut cpu).unwrap();
    assert_eq!(s.last_step_instructions(), 32);
    s.step(&mut cpu).unwrap(); // the import
    assert_eq!(s.last_step_instructions(), 1);
}
