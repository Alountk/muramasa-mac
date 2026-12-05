//! `System::call` runs a guest function to its return without disturbing the caller's CPU state.
use cpu::Cpu;
use kernel::System;

const CODE: u32 = 0x8100_0000;

#[test]
fn a_call_starts_outside_an_it_block_and_restores_the_callers_state() {
    let mut system = System::new();
    system.memory.map(CODE, 0x1000).unwrap();
    // movs r0, #1; bx lr
    system.memory.write_u16(CODE, 0x2001).unwrap();
    system.memory.write_u16(CODE + 2, 0x4770).unwrap();
    let mut cpu = Cpu::new(0x8100_0800);
    // Paused after `it eq` with Z clear: the next instruction would be skipped.
    cpu.it = 0x08;
    cpu.z = true; // the callee's movs clears Z; the caller's pending EQ slot needs it back
    cpu.r[0] = 99;
    cpu.r[14] = 0x1234_5679;
    let result = system
        .call(&mut cpu, CODE | 1, &[], 100, |_, _| {})
        .unwrap();
    assert_eq!(result, 1);
    assert_eq!(
        (cpu.it, cpu.r[15], cpu.r[14], cpu.thumb),
        (0x08, 0x8100_0800, 0x1234_5679, true)
    );
}

#[test]
fn after_a_failed_call_the_cpu_stays_where_the_callee_stopped() {
    let mut system = System::new();
    system.memory.map(CODE, 0x1000).unwrap();
    system.memory.write_u16(CODE, 0x2001).unwrap(); // movs r0, #1
    system.memory.write_u16(CODE + 2, 0x4770).unwrap();
    let mut cpu = Cpu::new(0x8100_0800);
    cpu.z = true;
    let r = system.call(&mut cpu, CODE | 1, &[], 1, |_, _| {});
    assert_eq!(r, Err(kernel::SystemError::StepLimit));
    assert_eq!((cpu.r[15], cpu.r[0], cpu.z), (CODE + 2, 1, false));
}
