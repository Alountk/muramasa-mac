//! Files over the user's directories: `sceIoOpen`, `Read`, `Pread`, `Lseek`, `Close` and `Getstat`, called the way
//! the CPU does it (arguments in registers, the rest on the stack).
use cpu::Cpu;
use kernel::*;
use loader::Memory;
use std::path::PathBuf;

const STACK: u32 = 0x7000_0000;
const BUF: u32 = STACK + 0x400;
const NAME: u32 = STACK + 0x100;

struct Rig {
    kernel: Kernel,
    cpu: Cpu,
    memory: Memory,
    dir: PathBuf,
}

impl Rig {
    fn new(tag: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("muramasa-files-{tag}-{}", std::process::id()));
        let (base, patch) = (dir.join("app"), dir.join("patch"));
        std::fs::create_dir_all(base.join("sub")).unwrap();
        std::fs::create_dir_all(&patch).unwrap();
        std::fs::write(base.join("a.bin"), b"0123456789").unwrap();
        std::fs::write(base.join("both.txt"), b"base").unwrap();
        std::fs::write(patch.join("both.txt"), b"patched").unwrap();
        std::fs::write(dir.join("secret.txt"), b"outside").unwrap();
        let mut memory = Memory::new();
        memory.map(STACK, 0x1000).unwrap();
        let mut cpu = Cpu::new(0);
        cpu.r[13] = STACK + 0x800;
        cpu.r[14] = 0x8100_0101;
        let mut kernel = Kernel::new();
        kernel.mount("app0", vec![patch, base]);
        Rig {
            kernel,
            cpu,
            memory,
            dir,
        }
    }

    fn call(&mut self, nid: u32, regs: [u32; 4], stack: &[u32]) -> (u32, u32) {
        for (i, w) in stack.iter().enumerate() {
            self.memory
                .write_u32(self.cpu.r[13] + 4 * i as u32, *w)
                .unwrap();
        }
        self.cpu.r[..4].copy_from_slice(&regs);
        self.kernel
            .call(nid, &mut self.cpu, &mut self.memory)
            .unwrap();
        (self.cpu.r[0], self.cpu.r[1])
    }

    fn open(&mut self, path: &str, flags: u32) -> u32 {
        self.memory.write(NAME, path.as_bytes()).unwrap();
        self.memory.write_u8(NAME + path.len() as u32, 0).unwrap();
        self.call(SCE_IO_OPEN, [NAME, flags, 0, 0], &[]).0
    }

    fn text(&self, len: usize) -> Vec<u8> {
        self.memory.read(BUF, len).unwrap().to_vec()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn one_file_of_a_device_can_be_replaced_by_another() {
    let mut r = Rig::new("replace");
    let other = r.dir.join("other.txt");
    std::fs::write(&other, b"translated").unwrap();
    r.kernel.replace_file("app0:both.txt", other.clone());
    let fd = r.open("app0:/both.txt", 1);
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 100, 0], &[]).0, 10);
    assert_eq!(r.text(10), b"translated");
    // Only that file: the others are the device's own.
    let fd = r.open("app0:/a.bin", 1);
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 100, 0], &[]).0, 10);
    assert_eq!(r.text(10), b"0123456789");
    // A replacement that is gone leaves the device's file.
    std::fs::remove_file(other).unwrap();
    let fd = r.open("app0:/both.txt", 1);
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 100, 0], &[]).0, 7);
    assert_eq!(r.text(7), b"patched");
}

#[test]
fn a_file_opens_reads_and_closes() {
    let mut r = Rig::new("read");
    let fd = r.open("app0:/a.bin", 1);
    assert!(fd < 0x8000_0000, "a descriptor, not an error: {fd:#x}");
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 4, 0], &[]).0, 4);
    assert_eq!(r.text(4), b"0123");
    // The read moved the position: the next one continues.
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 100, 0], &[]).0, 6);
    assert_eq!(r.text(6), b"456789");
    assert_eq!(
        r.call(SCE_IO_READ, [fd, BUF, 4, 0], &[]).0,
        0,
        "end of file"
    );
    assert_eq!(r.call(SCE_IO_CLOSE, [fd, 0, 0, 0], &[]).0, 0);
    // A closed descriptor is bad (SCE_ERROR_ERRNO_EBADF).
    assert_eq!(r.call(SCE_IO_CLOSE, [fd, 0, 0, 0], &[]).0, 0x8001_0009);
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 4, 0], &[]).0, 0x8001_0009);
}

#[test]
fn pread_takes_its_offset_from_the_stack_and_leaves_the_position_alone() {
    let mut r = Rig::new("pread");
    let fd = r.open("app0:/a.bin", 1);
    // The 64-bit offset 3 sits in the first two stack words.
    assert_eq!(r.call(SCE_IO_PREAD, [fd, BUF, 4, 0], &[3, 0]).0, 4);
    assert_eq!(r.text(4), b"3456");
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 2, 0], &[]).0, 2);
    assert_eq!(r.text(2), b"01", "pread did not move the position");
    // An offset past the end reads nothing.
    assert_eq!(r.call(SCE_IO_PREAD, [fd, BUF, 4, 0], &[100, 0]).0, 0);
}

#[test]
fn lseek_uses_the_register_pair_and_returns_the_new_position_in_two_registers() {
    let mut r = Rig::new("lseek");
    let fd = r.open("app0:/a.bin", 1);
    // Seek to the end: offset 0 in r2:r3, whence 2 on the stack; the file is 10 bytes long.
    assert_eq!(r.call(SCE_IO_LSEEK, [fd, 0, 0, 0], &[2]), (10, 0));
    assert_eq!(r.call(SCE_IO_LSEEK, [fd, 0, 3, 0], &[0]), (3, 0));
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 2, 0], &[]).0, 2);
    assert_eq!(r.text(2), b"34");
    // Relative to the current position (now 5), backwards by 2 (a 64-bit -2).
    assert_eq!(
        r.call(SCE_IO_LSEEK, [fd, 0, 0xffff_fffe, 0xffff_ffff], &[1]),
        (3, 0)
    );
    // Before the start of the file is invalid (SCE_ERROR_ERRNO_EINVAL, as a 64-bit negative).
    assert_eq!(
        r.call(SCE_IO_LSEEK, [fd, 0, 0xffff_ff00, 0xffff_ffff], &[0]),
        (0x8001_0016, 0xffff_ffff)
    );
}

#[test]
fn a_patch_directory_hides_the_same_file_in_the_base() {
    let mut r = Rig::new("overlay");
    let fd = r.open("app0:/both.txt", 1);
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 16, 0], &[]).0, 7);
    assert_eq!(r.text(7), b"patched");
}

#[test]
fn missing_files_unknown_devices_and_escapes_are_not_found() {
    let mut r = Rig::new("missing");
    for path in [
        "app0:/nope.bin",
        "ux0:/a.bin",
        "app0:/../secret.txt",
        "app0:/sub/../../secret.txt",
        "a.bin",
    ] {
        assert_eq!(r.open(path, 1), 0x8001_0002, "{path}");
    }
    // A directory is not a file (SCE_ERROR_ERRNO_EISDIR).
    assert_eq!(r.open("app0:/sub", 1), 0x8001_0015);
}

#[test]
fn files_cannot_be_opened_for_writing_yet() {
    let mut r = Rig::new("write");
    // WRONLY, CREAT|WRONLY and TRUNC|WRONLY are refused (SCE_ERROR_ERRNO_EACCES) and create nothing.
    for flags in [2, 0x202, 0x402] {
        assert_eq!(r.open("app0:/new.bin", flags), 0x8001_000d, "{flags:#x}");
    }
    assert!(!r.dir.join("app/new.bin").exists());
}

#[test]
fn getstat_fills_the_stat_block() {
    let mut r = Rig::new("stat");
    r.memory.write(NAME, b"app0:/a.bin\0").unwrap();
    assert_eq!(r.call(SCE_IO_GETSTAT, [NAME, BUF, 0, 0], &[]).0, 0);
    let word = |at: u32| r.memory.read_u32(BUF + at).unwrap();
    assert_eq!(word(0) & 0o170000, 0o020000, "a regular file");
    assert_eq!(word(4), 0x20);
    assert_eq!((word(8), word(12)), (10, 0), "its size");
    assert!(
        r.memory.read_u16(BUF + 0x20).unwrap() >= 2024,
        "a plausible year"
    );
    // A directory has the directory bits, and a missing file is an error that touches nothing.
    r.memory.write(NAME, b"app0:/sub\0").unwrap();
    assert_eq!(r.call(SCE_IO_GETSTAT, [NAME, BUF, 0, 0], &[]).0, 0);
    assert_eq!(r.memory.read_u32(BUF).unwrap() & 0o170000, 0o010000);
    r.memory.write(NAME, b"app0:/none\0").unwrap();
    assert_eq!(
        r.call(SCE_IO_GETSTAT, [NAME, BUF, 0, 0], &[]).0,
        0x8001_0002
    );
}

#[test]
fn a_symbolic_link_cannot_lead_out_of_the_mounted_directory() {
    let mut r = Rig::new("symlink");
    std::os::unix::fs::symlink(r.dir.join("secret.txt"), r.dir.join("app/leak")).unwrap();
    std::os::unix::fs::symlink(r.dir.join("app/a.bin"), r.dir.join("app/inside")).unwrap();
    assert_eq!(r.open("app0:/leak", 1), 0x8001_0002);
    // A link that stays inside the directory is fine.
    let fd = r.open("app0:/inside", 1);
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 2, 0], &[]).0, 2);
}

#[test]
fn failed_calls_leave_the_file_position_where_it_was() {
    let mut r = Rig::new("position");
    let fd = r.open("app0:/a.bin", 1);
    assert_eq!(r.call(SCE_IO_LSEEK, [fd, 0, 2, 0], &[0]), (2, 0));
    // A read into unmapped memory fails without consuming the file.
    r.cpu.r[..4].copy_from_slice(&[fd, 0xdead_0000, 4, 0]);
    assert!(r
        .kernel
        .call(SCE_IO_READ, &mut r.cpu, &mut r.memory)
        .is_err());
    // A seek before the start (end-relative, -11 on a ten-byte file) is rejected and moves nothing.
    assert_eq!(
        r.call(SCE_IO_LSEEK, [fd, 0, 0xffff_fff5, 0xffff_ffff], &[2]),
        (0x8001_0016, 0xffff_ffff)
    );
    assert_eq!(r.call(SCE_IO_READ, [fd, BUF, 2, 0], &[]).0, 2);
    assert_eq!(r.text(2), b"23");
}
