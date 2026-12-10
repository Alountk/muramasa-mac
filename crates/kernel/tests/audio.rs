//! The null audio output: ports, validation, and the pacing of `sceAudioOutOutput` in virtual time.
use cpu::Cpu;
use kernel::*;

const CODE: u32 = 0x8100_0000;
const DATA: u32 = 0x8100_2000;
const STACK: u32 = 0x7000_0000;
const RET: u32 = CODE + 0x700;
const STUBS: u32 = 0x8200_0000;
const NIDS: &[u32] = &[
    SCE_AUDIO_OUT_OPEN_PORT,
    SCE_AUDIO_OUT_RELEASE_PORT,
    SCE_AUDIO_OUT_OUTPUT,
    SCE_AUDIO_OUT_SET_VOLUME,
    SCE_AUDIO_OUT_GET_ADOPT,
    SCE_KERNEL_GET_PROCESS_TIME_WIDE,
];

fn stub(nid: u32) -> u32 {
    STUBS + 16 * NIDS.iter().position(|&n| n == nid).unwrap() as u32
}

struct Rig {
    system: System,
    cpu: Cpu,
}

impl Rig {
    fn new() -> Rig {
        let mut system = System::new();
        system.memory.map(CODE, 0x1000).unwrap();
        system.memory.map(DATA, 0x1_0000).unwrap();
        system.memory.map(STACK, 0x1_0000).unwrap();
        for &nid in NIDS {
            system.register_import(stub(nid), "Test", nid);
        }
        let mut cpu = Cpu::new(CODE);
        cpu.r[13] = STACK + 0x1_0000 - 8;
        Rig { system, cpu }
    }

    fn invoke(&mut self, nid: u32, args: [u32; 4]) -> u32 {
        self.cpu.r[..4].copy_from_slice(&args);
        self.cpu.r[14] = RET | 1;
        self.cpu.r[15] = stub(nid);
        for _ in 0..2_000_000 {
            self.system.step(&mut self.cpu).unwrap();
            if self.cpu.r[15] == RET {
                return self.cpu.r[0];
            }
        }
        panic!("the call did not finish");
    }

    fn open(&mut self, kind: u32, len: u32, freq: u32, mode: u32) -> u32 {
        self.invoke(SCE_AUDIO_OUT_OPEN_PORT, [kind, len, freq, mode])
    }

    fn now(&mut self) -> u64 {
        self.invoke(SCE_KERNEL_GET_PROCESS_TIME_WIDE, [0; 4]);
        u64::from(self.cpu.r[0]) | u64::from(self.cpu.r[1]) << 32
    }
}

#[test]
fn a_main_port_opens_with_a_handle_and_closes() {
    let mut r = Rig::new();
    let port = r.open(0, 256, 48000, 1);
    assert!((port as i32) >= 0, "{port:#x}");
    assert_eq!(r.system.kernel.audio().open_ports(), 1);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_RELEASE_PORT, [port, 0, 0, 0]), 0);
    assert_eq!(r.system.kernel.audio().open_ports(), 0);
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_RELEASE_PORT, [port, 0, 0, 0]),
        ERR_AUDIO_NOT_OPENED
    );
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_RELEASE_PORT, [99, 0, 0, 0]),
        ERR_AUDIO_INVALID_PORT
    );
}

#[test]
fn opening_checks_type_size_rate_and_format() {
    let mut r = Rig::new();
    assert_eq!(
        r.open(3, 256, 48000, 1),
        ERR_AUDIO_INVALID_PORT_TYPE,
        "compressed voice is not for games"
    );
    assert_eq!(
        r.open(0, 100, 48000, 1),
        ERR_AUDIO_INVALID_SIZE,
        "not a multiple of 64"
    );
    assert_eq!(r.open(0, 0, 48000, 1), ERR_AUDIO_INVALID_SIZE);
    assert_eq!(
        r.open(0, 65536, 48000, 1),
        ERR_AUDIO_INVALID_SIZE,
        "above the maximum"
    );
    assert_eq!(
        r.open(0, 256, 44100, 1),
        ERR_AUDIO_INVALID_SAMPLE_FREQ,
        "MAIN needs 48000"
    );
    assert!(r.open(1, 256, 44100, 1) as i32 >= 0, "BGM accepts 44100");
    assert_eq!(r.open(1, 256, 44184, 1), ERR_AUDIO_INVALID_SAMPLE_FREQ);
    assert_eq!(r.open(0, 256, 48000, 2), ERR_AUDIO_INVALID_FORMAT);
    assert_eq!(
        r.system.kernel.audio().open_ports(),
        1,
        "only the valid BGM port is open"
    );
}

#[test]
fn there_are_eight_ports_and_a_released_one_is_reused() {
    let mut r = Rig::new();
    let ports: Vec<u32> = (0..8).map(|_| r.open(1, 64, 48000, 0)).collect();
    assert_eq!(ports, (0..8).collect::<Vec<u32>>());
    assert_eq!(r.open(1, 64, 48000, 0), ERR_AUDIO_PORT_FULL);
    r.invoke(SCE_AUDIO_OUT_RELEASE_PORT, [3, 0, 0, 0]);
    assert_eq!(r.open(1, 64, 48000, 0), 3);
}

#[test]
fn output_lasts_as_long_as_the_buffer_would_play() {
    let mut r = Rig::new();
    let port = r.open(0, 512, 48000, 1);
    assert!((port as i32) >= 0, "{port:#x}");
    let before = r.now();
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, DATA, 0, 0]), 0);
    let took = r.now() - before;
    // 512 frames at 48 kHz is 10 666 us.
    assert!((10_666..11_700).contains(&took), "{took}");
    // A null buffer waits for queued audio, and nothing is queued: it returns at once.
    let before = r.now();
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, 0, 0, 0]), 0);
    assert!(r.now() - before < 1_000);
}

#[test]
fn output_refuses_closed_ports_and_unreadable_buffers() {
    let mut r = Rig::new();
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_OUTPUT, [0, DATA, 0, 0]),
        ERR_AUDIO_NOT_OPENED
    );
    let port = r.open(0, 256, 48000, 1);
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, 0x4000_0000, 0, 0]),
        ERR_AUDIO_INVALID_POINTER
    );
    // A stereo buffer of 256 frames is 1024 bytes: one that ends before that is refused.
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, DATA + 0x1_0000 - 512, 0, 0]),
        ERR_AUDIO_INVALID_POINTER
    );
}

#[test]
fn volume_is_checked_and_applies_to_the_chosen_channels() {
    let mut r = Rig::new();
    let port = r.open(0, 256, 48000, 1);
    r.system.memory.write_u32(DATA, 1000).unwrap();
    r.system.memory.write_u32(DATA + 4, 2000).unwrap();
    assert_eq!(r.invoke(SCE_AUDIO_OUT_SET_VOLUME, [port, 3, DATA, 0]), 0);
    r.system.memory.write_u32(DATA, 40000).unwrap();
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_SET_VOLUME, [port, 3, DATA, 0]),
        ERR_AUDIO_INVALID_VOLUME
    );
    r.system.memory.write_u32(DATA, (-1i32) as u32).unwrap();
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_SET_VOLUME, [port, 3, DATA, 0]),
        ERR_AUDIO_INVALID_VOLUME
    );
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_SET_VOLUME, [port + 1, 3, DATA, 0]),
        ERR_AUDIO_NOT_OPENED
    );
}

#[test]
fn main_counts_as_adopted_only_while_no_main_port_is_open() {
    let mut r = Rig::new();
    assert_eq!(r.invoke(SCE_AUDIO_OUT_GET_ADOPT, [0, 0, 0, 0]), 1);
    let port = r.open(0, 256, 48000, 1);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_GET_ADOPT, [0, 0, 0, 0]), 0);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_GET_ADOPT, [1, 0, 0, 0]), 0);
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_GET_ADOPT, [3, 0, 0, 0]),
        ERR_AUDIO_INVALID_PORT_TYPE
    );
    r.invoke(SCE_AUDIO_OUT_RELEASE_PORT, [port, 0, 0, 0]);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_GET_ADOPT, [0, 0, 0, 0]), 1);
}

/// Writes `samples` at `DATA` as little-endian 16-bit values.
fn write_samples(r: &mut Rig, samples: &[i16]) {
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    r.system.memory.write(DATA, &bytes).unwrap();
}

#[test]
fn output_hands_its_samples_scaled_by_the_port_volume_to_a_listener() {
    let mut r = Rig::new();
    r.system.kernel.listen_audio(true);
    let port = r.open(0, 64, 48000, 1);
    // Left at half volume (Q15), right left at full.
    r.system.memory.write_u32(DATA + 0x8000, 16384).unwrap();
    assert_eq!(
        r.invoke(SCE_AUDIO_OUT_SET_VOLUME, [port, 1, DATA + 0x8000, 0]),
        0
    );
    let mut samples = vec![0i16; 128];
    samples[..4].copy_from_slice(&[1000, -2000, i16::MAX, i16::MIN]);
    write_samples(&mut r, &samples);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, DATA, 0, 0]), 0);
    let blocks = r.system.kernel.take_audio();
    assert_eq!(blocks.len(), 1);
    let b = &blocks[0];
    assert_eq!((b.freq, b.channels, b.samples.len()), (48000, 2, 128));
    assert_eq!(&b.samples[..4], &[500, -2000, 16383, i16::MIN]);
    // Taken once: nothing is left.
    assert!(r.system.kernel.take_audio().is_empty());
}

#[test]
fn a_mono_port_hands_one_channel() {
    let mut r = Rig::new();
    r.system.kernel.listen_audio(true);
    let port = r.open(2, 64, 22050, 0);
    write_samples(&mut r, &[7; 64]);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, DATA, 0, 0]), 0);
    let blocks = r.system.kernel.take_audio();
    assert_eq!(
        (blocks[0].freq, blocks[0].channels, blocks[0].samples.len()),
        (22050, 1, 64)
    );
    assert!(blocks[0].samples.iter().all(|&s| s == 7));
}

#[test]
fn without_a_listener_nothing_is_kept() {
    let mut r = Rig::new();
    let port = r.open(0, 64, 48000, 1);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, DATA, 0, 0]), 0);
    assert!(r.system.kernel.take_audio().is_empty());
}

#[test]
fn a_listener_that_falls_behind_keeps_only_the_latest_second() {
    let mut r = Rig::new();
    r.system.kernel.listen_audio(true);
    let port = r.open(0, 4800, 48000, 1);
    for i in 0..15i16 {
        write_samples(&mut r, &[i; 2]);
        assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, DATA, 0, 0]), 0);
    }
    let blocks = r.system.kernel.take_audio();
    // Ten blocks of 0.1 s: the first five were dropped, oldest first.
    assert_eq!(blocks.len(), 10);
    assert_eq!(blocks[0].samples[0], 5);
    assert_eq!(blocks[9].samples[0], 14);
}

#[test]
fn a_block_longer_than_a_second_keeps_its_latest_second() {
    let mut r = Rig::new();
    r.system.kernel.listen_audio(true);
    // The largest buffer a MAIN port takes: 65 472 frames, 1.364 s at 48 kHz.
    let port = r.open(0, 65472, 48000, 1);
    let mut samples = vec![0i16; 2 * 65472];
    // The last frame is marked, on both sides.
    samples[2 * 65471] = 9;
    samples[2 * 65471 + 1] = -9;
    // 256 KiB: past the rig's data area.
    const BIG: u32 = 0x8300_0000;
    r.system.memory.map(BIG, 0x4_0000).unwrap();
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    r.system.memory.write(BIG, &bytes).unwrap();
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, BIG, 0, 0]), 0);
    let blocks = r.system.kernel.take_audio();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].samples.len(), 2 * 48000);
    assert_eq!(&blocks[0].samples[2 * 47999..], &[9, -9]);
}

#[test]
fn each_block_names_the_port_it_came_from() {
    let mut r = Rig::new();
    r.system.kernel.listen_audio(true);
    let first = r.open(0, 64, 48000, 1);
    let second = r.open(1, 64, 48000, 1);
    write_samples(&mut r, &[0i16; 128]);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [first, DATA, 0, 0]), 0);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [second, DATA, 0, 0]), 0);
    let ports: Vec<u32> = r
        .system
        .kernel
        .take_audio()
        .iter()
        .map(|b| b.port)
        .collect();
    assert_eq!(ports, vec![first, second]);
}

#[test]
fn a_listener_that_stops_through_a_shared_reference_keeps_nothing_more() {
    let mut r = Rig::new();
    r.system.kernel.listen_audio(true);
    let port = r.open(0, 64, 48000, 1);
    write_samples(&mut r, &[0i16; 128]);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, DATA, 0, 0]), 0);
    // The player holds the system only to read it when its device stops.
    let kernel = &r.system.kernel;
    kernel.listen_audio(false);
    assert!(kernel.take_audio().is_empty());
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [port, DATA, 0, 0]), 0);
    assert!(r.system.kernel.take_audio().is_empty());
}

#[test]
fn a_handle_opened_again_is_a_new_opening() {
    let mut r = Rig::new();
    r.system.kernel.listen_audio(true);
    write_samples(&mut r, &[0i16; 128]);
    let first = r.open(0, 64, 48000, 1);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [first, DATA, 0, 0]), 0);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_RELEASE_PORT, [first, 0, 0, 0]), 0);
    let again = r.open(0, 64, 48000, 1);
    assert_eq!(again, first);
    assert_eq!(r.invoke(SCE_AUDIO_OUT_OUTPUT, [again, DATA, 0, 0]), 0);
    let blocks = r.system.kernel.take_audio();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].port, blocks[1].port);
    assert_ne!(blocks[0].opening, blocks[1].opening);
}
