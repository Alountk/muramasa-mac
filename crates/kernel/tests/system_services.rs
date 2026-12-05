//! The system services around the game, called the way the CPU does it.
use cpu::Cpu;
use kernel::*;
use loader::Memory;

const STACK: u32 = 0x7000_0000;
const OUT: u32 = STACK + 0x100;

fn call(nid: u32, a0: u32, a1: u32, memory: &mut Memory) -> u32 {
    let mut cpu = Cpu::new(0);
    cpu.r[0] = a0;
    cpu.r[1] = a1;
    cpu.r[14] = 0x8100_0101;
    cpu.r[13] = STACK + 0x800;
    Kernel::new().call(nid, &mut cpu, memory).unwrap();
    cpu.r[0]
}

fn memory() -> Memory {
    let mut m = Memory::new();
    m.map(STACK, 0x1000).unwrap();
    m
}

#[test]
fn the_standard_streams_and_the_process_have_distinct_handles() {
    let mut m = memory();
    let ids = [
        SCE_KERNEL_GET_STDIN,
        SCE_KERNEL_GET_STDOUT,
        SCE_KERNEL_GET_STDERR,
        SCE_KERNEL_GET_PROCESS_ID,
    ]
    .map(|nid| call(nid, 0, 0, &mut m));
    for (i, a) in ids.iter().enumerate() {
        assert!(*a != 0 && *a < 0x8000_0000);
        assert!(ids[i + 1..].iter().all(|b| a != b));
    }
}

#[test]
fn an_american_console_with_the_cross_button_to_enter() {
    let mut m = memory();
    assert_eq!(call(SCE_APP_UTIL_SYSTEM_PARAM_GET_INT, 1, OUT, &mut m), 0);
    assert_eq!(
        m.read_u32(OUT).unwrap(),
        1,
        "SCE_SYSTEM_PARAM_LANG_ENGLISH_US"
    );
    assert_eq!(call(SCE_APP_UTIL_SYSTEM_PARAM_GET_INT, 2, OUT, &mut m), 0);
    assert_eq!(
        m.read_u32(OUT).unwrap(),
        1,
        "SCE_SYSTEM_PARAM_ENTER_BUTTON_CROSS"
    );
    // Any other parameter reads as zero.
    m.write_u32(OUT, 99).unwrap();
    assert_eq!(call(SCE_APP_UTIL_SYSTEM_PARAM_GET_INT, 7, OUT, &mut m), 0);
    assert_eq!(m.read_u32(OUT).unwrap(), 0);
}

#[test]
fn the_network_is_disconnected_and_a_trophy_context_exists() {
    let mut m = memory();
    m.write_u32(OUT, 5).unwrap();
    assert_eq!(call(SCE_NET_CTL_INET_GET_STATE, OUT, 0, &mut m), 0);
    assert_eq!(m.read_u32(OUT).unwrap(), 0);
    assert_eq!(call(SCE_NP_TROPHY_CREATE_CONTEXT, OUT, 0, &mut m), 0);
    assert_eq!(m.read_u32(OUT).unwrap(), 1);
}

#[test]
fn initialisation_calls_succeed() {
    let mut m = memory();
    for nid in [
        SCE_SYSMODULE_LOAD_MODULE,
        SCE_NET_INIT,
        SCE_NET_CTL_INIT,
        SCE_NP_INIT,
        SCE_NP_BASIC_INIT,
        SCE_NP_TROPHY_INIT,
        SCE_APP_UTIL_INIT,
        SCE_CTRL_SET_SAMPLING_MODE,
        SCE_POWER_SET_CONFIGURATION_MODE,
        SCE_COMMON_DIALOG_SET_CONFIG_PARAM,
        SCE_COREDUMP_REGISTER_COREDUMP_HANDLER,
        SCE_FIOS_OVERLAY_GET_LIST02,
        SCE_ULOBJ_REGISTER_LIBULT_PROTOCOL_REVISION,
        SCE_SYSMODULE_IS_LOADED,
        SCE_APP_UTIL_DRM_OPEN,
    ] {
        assert_eq!(call(nid, 0, 0, &mut m), 0, "{nid:#x}");
    }
}

#[test]
fn a_bad_output_pointer_is_an_error_not_a_write() {
    let mut m = memory();
    let mut cpu = Cpu::new(0);
    cpu.r[0] = 1;
    cpu.r[1] = 0xdead_0000;
    assert!(matches!(
        Kernel::new().call(SCE_APP_UTIL_SYSTEM_PARAM_GET_INT, &mut cpu, &mut m),
        Err(Error::Memory(_))
    ));
}

#[test]
fn the_clock_starts_at_a_fixed_date_and_the_audio_engine_gets_a_size() {
    let mut m = memory();
    assert_eq!(call(SCE_RTC_GET_CURRENT_TICK, OUT, 0, &mut m), 0);
    let tick = u64::from_le_bytes(m.read(OUT, 8).unwrap().try_into().unwrap());
    // 2024-01-01 in microseconds since year 1, plus the little virtual time that has passed.
    assert!(
        (63_839_664_000_000_000..63_839_664_100_000_000).contains(&tick),
        "{tick}"
    );
    m.write_u32(OUT, 0).unwrap();
    let mut cpu = Cpu::new(0);
    cpu.r[1] = OUT;
    cpu.r[14] = 0x8100_0101;
    Kernel::new()
        .call(SCE_NGS_SYSTEM_GET_REQUIRED_MEMORY_SIZE, &mut cpu, &mut m)
        .unwrap();
    assert_ne!(m.read_u32(OUT).unwrap(), 0);
    m.write_u32(OUT, 0).unwrap();
    let mut cpu = Cpu::new(0);
    cpu.r[2] = OUT;
    cpu.r[14] = 0x8100_0101;
    Kernel::new()
        .call(SCE_NGS_RACK_GET_REQUIRED_MEMORY_SIZE, &mut cpu, &mut m)
        .unwrap();
    assert_ne!(m.read_u32(OUT).unwrap(), 0);
}

#[test]
fn the_application_state_has_no_pending_events() {
    let mut m = memory();
    m.write(OUT, &[0xaa; 0x90]).unwrap();
    assert_eq!(call(SCE_APP_MGR_GET_APP_STATE, OUT, 0x80, &mut m), 0);
    assert_eq!(m.read(OUT, 0x80).unwrap(), &[0; 0x80]);
    assert_eq!(
        m.read(OUT + 0x80, 0x10).unwrap(),
        &[0xaa; 0x10],
        "only the named size is written"
    );
}
