//! The game's save data, asked for the way the CPU does it: `sceAppUtilSaveData*` over a host directory that the game
//! then reads as `savedata0:`.
use cpu::Cpu;
use kernel::*;
use loader::Memory;
use std::path::PathBuf;

const STACK: u32 = 0x7000_0000;
const DATA: u32 = 0x7000_0200;

struct Harness {
    kernel: Kernel,
    memory: Memory,
    dir: PathBuf,
    cursor: u32,
}

impl Harness {
    fn new(name: &str, mounted: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("muramasa-save-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut kernel = Kernel::new();
        if mounted {
            kernel.set_save_root(dir.clone()).unwrap();
        }
        let mut memory = Memory::new();
        memory.map(STACK, 0x10000).unwrap();
        Harness {
            kernel,
            memory,
            dir,
            cursor: DATA,
        }
    }

    fn call(&mut self, nid: u32, args: [u32; 4]) -> u32 {
        let mut cpu = Cpu::new(0);
        cpu.r[..4].copy_from_slice(&args);
        cpu.r[14] = 0x8100_0101;
        cpu.r[13] = STACK + 0x800;
        self.kernel.call(nid, &mut cpu, &mut self.memory).unwrap();
        cpu.r[0]
    }

    /// Puts `bytes` in guest memory and returns where.
    fn put(&mut self, bytes: &[u8]) -> u32 {
        let at = self.cursor;
        self.memory.write(at, bytes).unwrap();
        self.cursor += (bytes.len() as u32 + 15) & !15;
        at
    }

    fn text(&mut self, s: &str) -> u32 {
        self.put(&[s.as_bytes(), &[0]].concat())
    }

    /// `SceAppUtilSaveDataFileSlot` for `id`, with `param` if given.
    fn slot(&mut self, id: u32, param: Option<&[u8]>) -> u32 {
        let param = param.map_or(0, |p| self.put(p));
        let mut slot = [0u8; 0x28];
        slot[..4].copy_from_slice(&id.to_le_bytes());
        slot[4..8].copy_from_slice(&param.to_le_bytes());
        self.put(&slot)
    }

    /// `SceAppUtilSaveDataFile`: the 64-bit offset sits at 0x10, the mode at 0x18.
    fn file(&mut self, path: &str, data: &[u8], offset: u64, mode: u32) -> Vec<u8> {
        let (path, buf) = (self.text(path), self.put(data));
        let mut item = [0u8; 0x40];
        item[0..4].copy_from_slice(&path.to_le_bytes());
        item[4..8].copy_from_slice(&buf.to_le_bytes());
        item[8..12].copy_from_slice(&(data.len() as u32).to_le_bytes());
        item[0x10..0x18].copy_from_slice(&offset.to_le_bytes());
        item[0x18..0x1c].copy_from_slice(&mode.to_le_bytes());
        item.to_vec()
    }

    fn save(&mut self, slot: u32, items: &[Vec<u8>], mount: u32) -> u32 {
        let files = self.put(&items.concat());
        self.call(
            SCE_APP_UTIL_SAVE_DATA_DATA_SAVE,
            [slot, files, items.len() as u32, mount],
        )
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_slot_is_not_found_until_the_game_has_saved_it() {
    let mut h = Harness::new("notfound", true);
    let out = h.put(&[0xee; SLOT_PARAM_SIZE]);
    assert_eq!(
        h.call(SCE_APP_UTIL_SAVE_DATA_SLOT_GET_PARAM, [0, out, 0, 0]),
        ERR_SAVE_SLOT_NOT_FOUND
    );
    assert_eq!(h.memory.read_u8(out).unwrap(), 0xee, "nothing is written");
}

#[test]
fn a_save_writes_the_file_the_slot_parameters_and_the_mount_point() {
    let mut h = Harness::new("save", true);
    let param: Vec<u8> = (0..SLOT_PARAM_SIZE).map(|i| i as u8).collect();
    let slot = h.slot(3, Some(&param));
    let item = h.file("save.dat", b"hello", 0, 0);
    let mount = h.put(&[0xff; 16]);
    assert_eq!(h.save(slot, &[item], mount), 0);
    assert_eq!(
        std::fs::read(h.dir.join("files/save.dat")).unwrap(),
        b"hello"
    );
    assert_eq!(h.memory.read(mount, 16).unwrap(), b"savedata0:\0\0\0\0\0\0");
    // The slot now reads back as the game stored it, with the mount point.
    let out = h.put(&[0; SLOT_PARAM_SIZE]);
    let mount2 = h.put(&[0xff; 16]);
    assert_eq!(
        h.call(SCE_APP_UTIL_SAVE_DATA_SLOT_GET_PARAM, [3, out, mount2, 0]),
        0
    );
    assert_eq!(h.memory.read(out, SLOT_PARAM_SIZE).unwrap(), &param[..]);
    assert_eq!(
        h.memory.read(mount2, 16).unwrap(),
        b"savedata0:\0\0\0\0\0\0"
    );
    // Another slot is still empty.
    assert_eq!(
        h.call(SCE_APP_UTIL_SAVE_DATA_SLOT_GET_PARAM, [4, out, 0, 0]),
        ERR_SAVE_SLOT_NOT_FOUND
    );
}

#[test]
fn a_file_is_written_at_its_offset_and_the_rest_is_kept() {
    let mut h = Harness::new("offset", true);
    let slot = h.slot(0, None);
    let first = h.file("a.bin", b"abcdefgh", 0, 0);
    assert_eq!(h.save(slot, &[first], 0), 0);
    let second = h.file("a.bin", b"XY", 3, 0);
    assert_eq!(h.save(slot, &[second], 0), 0);
    assert_eq!(
        std::fs::read(h.dir.join("files/a.bin")).unwrap(),
        b"abcXYfgh"
    );
}

#[test]
fn directories_are_made_and_files_can_go_inside_them() {
    let mut h = Harness::new("dirs", true);
    let slot = h.slot(0, None);
    let dir = h.file("sub", b"", 0, 2);
    let file = h.file("sub/inner.bin", b"1", 0, 0);
    assert_eq!(h.save(slot, &[dir, file], 0), 0);
    assert_eq!(
        std::fs::read(h.dir.join("files/sub/inner.bin")).unwrap(),
        b"1"
    );
}

#[test]
fn a_path_that_climbs_out_refuses_the_whole_call_before_anything_is_written() {
    let mut h = Harness::new("escape", true);
    let slot = h.slot(0, Some(&[1; SLOT_PARAM_SIZE]));
    let good = h.file("ok.bin", b"x", 0, 0);
    let bad = h.file("../escaped.bin", b"y", 0, 0);
    assert_eq!(h.save(slot, &[good, bad], 0), ERR_PARAMETER);
    assert!(!h.dir.join("files/ok.bin").exists());
    assert!(!h.dir.join("escaped.bin").exists());
    assert!(!h.dir.join("slots/0.param").exists(), "no slot either");
}

#[test]
fn without_a_save_directory_nothing_is_mounted() {
    let mut h = Harness::new("unmounted", false);
    let slot = h.slot(0, None);
    let item = h.file("a.bin", b"x", 0, 0);
    assert_eq!(h.save(slot, &[item], 0), ERR_NOT_MOUNTED);
}

#[test]
fn a_removed_file_is_gone_and_removing_what_is_not_there_is_fine() {
    let mut h = Harness::new("remove", true);
    let slot = h.slot(0, None);
    let item = h.file("gone.bin", b"x", 0, 0);
    assert_eq!(h.save(slot, &[item], 0), 0);
    // `SceAppUtilSaveDataRemoveItem` is 0x2c bytes: the path first.
    let mut items = Vec::new();
    for name in ["gone.bin", "never-there.bin"] {
        let path = h.text(name);
        let mut item = [0u8; 0x2c];
        item[..4].copy_from_slice(&path.to_le_bytes());
        items.extend_from_slice(&item);
    }
    let files = h.put(&items);
    assert_eq!(
        h.call(SCE_APP_UTIL_SAVE_DATA_DATA_REMOVE, [slot, files, 2, 0]),
        0
    );
    assert!(!h.dir.join("files/gone.bin").exists());
}

#[test]
fn what_the_game_saved_reads_back_as_savedata0() {
    let mut h = Harness::new("readback", true);
    let slot = h.slot(0, None);
    let item = h.file("data.bin", b"payload", 0, 0);
    assert_eq!(h.save(slot, &[item], 0), 0);
    let path = h.text("savedata0:/data.bin");
    let fd = h.call(SCE_IO_OPEN, [path, 0, 0, 0]);
    assert!(fd < 0x8000_0000, "opened: {fd:#x}");
    let buf = h.put(&[0; 16]);
    assert_eq!(h.call(SCE_IO_READ, [fd, buf, 16, 0]), 7);
    assert_eq!(h.memory.read(buf, 7).unwrap(), b"payload");
}

#[test]
fn an_unmapped_output_pointer_fails_before_any_file_changes() {
    let mut h = Harness::new("preflight", true);
    let slot = h.slot(0, Some(&[1; SLOT_PARAM_SIZE]));
    let item = h.file("a.bin", b"x", 0, 0);
    let files = h.put(&item);
    let mut cpu = Cpu::new(0);
    cpu.r[..4].copy_from_slice(&[slot, files, 1, 0x1234_0000]);
    cpu.r[14] = 0x8100_0101;
    cpu.r[13] = STACK + 0x800;
    let result = h
        .kernel
        .call(SCE_APP_UTIL_SAVE_DATA_DATA_SAVE, &mut cpu, &mut h.memory);
    assert!(
        result.is_err(),
        "the unmapped mount point is a memory error"
    );
    assert!(!h.dir.join("files/a.bin").exists());
    assert!(!h.dir.join("slots/0.param").exists());
    // The same for the slot read: the parameters are not written when the mount point cannot be.
    let saved = h.file("b.bin", b"y", 0, 0);
    assert_eq!(h.save(slot, &[saved], 0), 0);
    let out = h.put(&[0xee; SLOT_PARAM_SIZE]);
    let mut cpu = Cpu::new(0);
    cpu.r[..4].copy_from_slice(&[0, out, 0x1234_0000, 0]);
    cpu.r[14] = 0x8100_0101;
    cpu.r[13] = STACK + 0x800;
    assert!(h
        .kernel
        .call(
            SCE_APP_UTIL_SAVE_DATA_SLOT_GET_PARAM,
            &mut cpu,
            &mut h.memory
        )
        .is_err());
    assert_eq!(h.memory.read_u8(out).unwrap(), 0xee);
}

#[test]
fn an_unlocked_trophy_is_accepted_shown_as_unlocked_and_kept_with_the_saves() {
    let mut h = Harness::new("trophy", true);
    let out = h.put(&[0xaa; 32]);
    assert_eq!(h.call(SCE_NP_TROPHY_UNLOCK_TROPHY, [1, 1, 5, out]), 0);
    assert_eq!(
        h.memory.read_u32(out).unwrap(),
        u32::MAX,
        "no platinum trophy"
    );
    assert_eq!(
        h.call(SCE_NP_TROPHY_UNLOCK_TROPHY, [1, 1, 5, 0]),
        0,
        "twice is fine"
    );
    assert_eq!(h.call(SCE_NP_TROPHY_UNLOCK_TROPHY, [1, 1, 70, 0]), 0);
    let (flags, count) = (out + 16, out + 8);
    assert_eq!(
        h.call(SCE_NP_TROPHY_GET_TROPHY_UNLOCK_STATE, [1, 1, flags, count]),
        0
    );
    assert_eq!(h.memory.read_u32(count).unwrap(), 2);
    let bits = h.memory.read(flags, 16).unwrap();
    assert_eq!(
        (bits[0], bits[8]),
        (1 << 5, 1 << 6),
        "bit n of the array is trophy n"
    );
    // A later run with the same save folder still has them.
    let mut again = Kernel::new();
    again.set_save_root(h.dir.clone()).unwrap();
    let mut cpu = Cpu::new(0);
    cpu.r[..4].copy_from_slice(&[1, 1, flags, count]);
    cpu.r[14] = 0x8100_0101;
    cpu.r[13] = STACK + 0x800;
    again
        .call(
            SCE_NP_TROPHY_GET_TROPHY_UNLOCK_STATE,
            &mut cpu,
            &mut h.memory,
        )
        .unwrap();
    assert_eq!(h.memory.read_u32(count).unwrap(), 2, "kept");
    let _ = std::fs::remove_dir_all(&h.dir);
}

#[test]
fn a_trophy_beyond_the_128_the_state_holds_is_accepted_and_not_recorded() {
    let mut h = Harness::new("trophy-far", true);
    let out = h.put(&[0; 32]);
    assert_eq!(h.call(SCE_NP_TROPHY_UNLOCK_TROPHY, [1, 1, 500, 0]), 0);
    assert_eq!(
        h.call(SCE_NP_TROPHY_GET_TROPHY_UNLOCK_STATE, [1, 1, out + 16, out]),
        0
    );
    assert_eq!(h.memory.read_u32(out).unwrap(), 0);
    let _ = std::fs::remove_dir_all(&h.dir);
}

#[test]
fn a_trophy_that_could_not_be_written_is_written_by_the_next_unlock_of_it() {
    let mut h = Harness::new("trophy-retry", true);
    // Something in the way of the temporary file the set is written through.
    std::fs::create_dir(h.dir.join("trophies.bin.new")).unwrap();
    assert_eq!(h.call(SCE_NP_TROPHY_UNLOCK_TROPHY, [1, 1, 3, 0]), 0);
    assert!(!h.dir.join("trophies.bin").exists());
    std::fs::remove_dir(h.dir.join("trophies.bin.new")).unwrap();
    assert_eq!(h.call(SCE_NP_TROPHY_UNLOCK_TROPHY, [1, 1, 3, 0]), 0);
    assert_eq!(
        std::fs::read(h.dir.join("trophies.bin")).unwrap()[0],
        1 << 3
    );
    assert!(
        !h.dir.join("trophies.bin.new").exists(),
        "no temporary file is left"
    );
    let _ = std::fs::remove_dir_all(&h.dir);
}

#[test]
fn a_set_that_cannot_be_read_is_not_taken_for_an_empty_one() {
    let dir = std::env::temp_dir().join(format!("muramasa-save-unreadable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("trophies.bin")).unwrap();
    assert!(Kernel::new().set_save_root(dir.clone()).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
