//! Files: the guest sees devices (`app0:`, ...) and gets file descriptors; the host maps each device to directories
//! of the user's own game dump. Read-only for now: the game's data is only ever read.
use crate::{Error, Kernel, Res};
use loader::Memory;
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Component, Path, PathBuf};

/// `SCE_ERROR_ERRNO_*`: the system's error base plus the POSIX errno. The public headers do not list them: the
/// base `0x80010000` is an assumption recorded in docs/SOURCES.md.
const ERRNO: u32 = 0x8001_0000;
pub const ERR_NOENT: u32 = ERRNO + 2;
pub const ERR_BADF: u32 = ERRNO + 9;
pub const ERR_ACCES: u32 = ERRNO + 13;
pub const ERR_ISDIR: u32 = ERRNO + 21;
pub const ERR_INVAL: u32 = ERRNO + 22;

const O_WRITE_BITS: u32 = 0x0002 | 0x0100 | 0x0200 | 0x0400; // WRONLY | APPEND | CREAT | TRUNC
const MAX_PATH: u32 = 1024;
const FIRST_FD: u32 = 0x2000_0000;
const SCE_S_IFDIR: u32 = 0o010000;
const SCE_S_IFREG: u32 = 0o020000;
const SCE_SO_IFDIR: u32 = 0x10;
const SCE_SO_IFREG: u32 = 0x20;
const STAT_SIZE: u32 = 0x58;

/// Device names mapped to host directories, searched in order: a file found in an earlier directory hides the same
/// file in a later one (the game's patch over its base content).
#[derive(Debug, Default)]
pub struct Vfs {
    mounts: HashMap<String, Vec<PathBuf>>,
    /// Single files read from elsewhere, by device and path in it.
    replaced: HashMap<(String, PathBuf), PathBuf>,
}

/// The device of a guest path such as `app0:/data/a.bin`, and the path in it. Paths that climb out of their device
/// (`..`) are nothing.
fn split(guest: &str) -> Option<(String, PathBuf)> {
    let (device, rest) = guest.split_once(':')?;
    let mut relative = PathBuf::new();
    for part in Path::new(rest.trim_start_matches('/')).components() {
        match part {
            Component::Normal(p) => relative.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some((device.to_string(), relative))
}

impl Vfs {
    /// With `trace_libc` set, one line per `memcpy`, `strlen` or `strcasecmp` call: arguments and the first bytes
    /// of the two pointer arguments, to stderr.
    pub(crate) fn trace_libc_call(nid: u32, cpu: &cpu::Cpu, memory: &Memory) {
        let name = match nid {
            0x7205_bfdb => "memcpy",
            0x8aec_c873 => "strlen",
            0x184c_4b07 => "strcasecmp",
            _ => return,
        };
        let show = |at: u32| -> String {
            match memory.read(at, 24) {
                Ok(b) => b
                    .iter()
                    .map(|&c| {
                        if (32..127).contains(&c) {
                            c as char
                        } else {
                            '.'
                        }
                    })
                    .collect(),
                Err(_) => "<unreadable>".to_string(),
            }
        };
        // A diagnostic never stops the emulation: a failed write to stderr is ignored.
        let _ = writeln!(
            std::io::stderr(),
            "libc {name}({:#x}, {:#x}, {:#x}) a0={:?} a1={:?}",
            cpu.r[0],
            cpu.r[1],
            cpu.r[2],
            show(cpu.r[0]),
            show(cpu.r[1])
        );
    }

    /// Makes `device` (for example `app0`) stand for `roots`.
    pub fn mount(&mut self, device: &str, roots: Vec<PathBuf>) {
        self.mounts.insert(device.to_string(), roots);
    }

    /// Reads the host file `with` wherever `guest` (such as `app0:data.bin`) is asked for, while `with` is there.
    pub fn replace_file(&mut self, guest: &str, with: PathBuf) {
        if let Some(key) = split(guest) {
            self.replaced.insert(key, with);
        }
    }

    /// The host path of a guest path such as `app0:/data/a.bin`, if it exists. Paths that climb out of their
    /// device (`..`) resolve to nothing.
    fn resolve(&self, guest: &str) -> Option<PathBuf> {
        let key = split(guest)?;
        if let Some(with) = self.replaced.get(&key).filter(|with| with.is_file()) {
            return Some(with.clone());
        }
        let (device, relative) = key;
        self.mounts.get(&device)?.iter().find_map(|root| {
            // Symbolic links must not lead out of the mounted directory.
            let root = root.canonicalize().ok()?;
            let found = root.join(&relative).canonicalize().ok()?;
            found.starts_with(&root).then_some(found)
        })
    }
}

#[derive(Debug)]
struct Open {
    file: File,
    position: u64,
}

/// The open files of the guest.
#[derive(Debug, Default)]
pub struct Files {
    open: HashMap<u32, Open>,
    next: u32,
}

fn path_at(memory: &Memory, mut address: u32) -> Result<String, Error> {
    let mut bytes = Vec::new();
    while bytes.len() < MAX_PATH as usize {
        match memory.read_u8(address).map_err(Error::Memory)? {
            0 => break,
            b => bytes.push(b),
        }
        address = address.wrapping_add(1);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn date_time(memory: &mut Memory, at: u32, time: std::time::SystemTime) -> Result<(), Error> {
    // The guest only needs a plausible, stable stamp: seconds since the epoch folded into a date.
    let secs = time
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (mut year, mut left) = (1970u32, days);
    loop {
        let len = if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
            366
        } else {
            365
        };
        if left < len {
            break;
        }
        left -= len;
        year += 1;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let months = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 0;
    while left >= months[month] {
        left -= months[month];
        month += 1;
    }
    let fields = [
        year as u16,
        month as u16 + 1,
        left as u16 + 1,
        (rem / 3600) as u16,
        (rem % 3600 / 60) as u16,
        (rem % 60) as u16,
    ];
    for (i, f) in fields.iter().enumerate() {
        memory
            .write_u16(at + 2 * i as u32, *f)
            .map_err(Error::Memory)?;
    }
    memory.write_u32(at + 12, 0).map_err(Error::Memory)
}

impl Kernel {
    /// With `trace_io` set, prints one line to stderr for a path-taking call: what it was, the path and the result.
    pub(crate) fn trace_path_call(&self, what: &str, path: u32, result: &Res, memory: &Memory) {
        if !self.trace_io {
            return;
        }
        let name = path_at(memory, path).unwrap_or_else(|_| "<unreadable>".into());
        let result = match result {
            Res::Ret(v) => format!("{v:#x}"),
            _ => "(blocks)".to_string(),
        };
        let _ = writeln!(std::io::stderr(), "io {what} {name:?} -> {result}");
    }

    /// Makes `device` (for example `app0`) stand for the host directories `roots`, first match wins.
    pub fn mount(&mut self, device: &str, roots: Vec<PathBuf>) {
        self.vfs.mount(device, roots);
    }

    /// Reads the host file `with` wherever the game asks for `guest`, while `with` is there: one file of a mounted
    /// device replaced (a translation's), the rest left as they are.
    pub fn replace_file(&mut self, guest: &str, with: PathBuf) {
        self.vfs.replace_file(guest, with);
    }

    /// `SceUID sceIoOpen(const char *file, int flags, SceMode mode)`.
    pub(crate) fn io_open(&mut self, path: u32, flags: u32, memory: &Memory) -> Result<Res, Error> {
        let name = path_at(memory, path)?;
        if flags & O_WRITE_BITS != 0 {
            return Ok(Res::Ret(ERR_ACCES)); // nothing is writable yet
        }
        let Some(host) = self.vfs.resolve(&name) else {
            return Ok(Res::Ret(ERR_NOENT));
        };
        if host.is_dir() {
            return Ok(Res::Ret(ERR_ISDIR));
        }
        let Ok(file) = File::open(&host) else {
            return Ok(Res::Ret(ERR_NOENT));
        };
        let fd = FIRST_FD + self.files.next;
        self.files.next += 1;
        self.files.open.insert(fd, Open { file, position: 0 });
        Ok(Res::Ret(fd))
    }

    /// `int sceIoClose(SceUID fd)`.
    pub(crate) fn io_close(&mut self, fd: u32) -> Res {
        Res::Ret(if self.files.open.remove(&fd).is_some() {
            0
        } else {
            ERR_BADF
        })
    }

    /// `SceSSize sceIoRead(fd, buf, size)` when `at` is `None`, `sceIoPread(fd, buf, size, offset)` otherwise.
    pub(crate) fn io_read(
        &mut self,
        fd: u32,
        buffer: u32,
        size: u32,
        at: Option<u64>,
        memory: &mut Memory,
    ) -> Result<Res, Error> {
        let Some(open) = self.files.open.get_mut(&fd) else {
            return Ok(Res::Ret(ERR_BADF));
        };
        let mut data = vec![0u8; size.min(1 << 24) as usize];
        // The position is ours, not the host file's: nothing moves until the guest has its bytes.
        let read = open.file.read_at(&mut data, at.unwrap_or(open.position));
        let Ok(n) = read else {
            return Ok(Res::Ret(ERR_INVAL));
        };
        memory.write(buffer, &data[..n]).map_err(Error::Memory)?;
        if at.is_none() {
            open.position += n as u64;
        }
        Ok(Res::Ret(n as u32))
    }

    /// `SceOff sceIoLseek(SceUID fd, SceOff offset, int whence)`.
    pub(crate) fn io_lseek(&mut self, fd: u32, offset: i64, whence: u32) -> Res {
        let Some(open) = self.files.open.get_mut(&fd) else {
            return Res::Ret64(u64::from(ERR_BADF) | 0xffff_ffff_0000_0000);
        };
        let target = match whence {
            0 => Some(offset),
            1 => i64::try_from(open.position)
                .ok()
                .and_then(|p| p.checked_add(offset)),
            2 => open
                .file
                .metadata()
                .ok()
                .and_then(|m| i64::try_from(m.len()).ok())
                .and_then(|end| end.checked_add(offset)),
            _ => None,
        };
        match target.and_then(|t| u64::try_from(t).ok()) {
            Some(position) => {
                open.position = position;
                Res::Ret64(position)
            }
            None => Res::Ret64(u64::from(ERR_INVAL) | 0xffff_ffff_0000_0000),
        }
    }

    /// `int sceIoGetstat(const char *file, SceIoStat *stat)`.
    pub(crate) fn io_getstat(
        &mut self,
        path: u32,
        out: u32,
        memory: &mut Memory,
    ) -> Result<Res, Error> {
        let name = path_at(memory, path)?;
        let Some(meta) = self
            .vfs
            .resolve(&name)
            .and_then(|p| std::fs::metadata(p).ok())
        else {
            return Ok(Res::Ret(ERR_NOENT));
        };
        memory
            .write(out, &[0; STAT_SIZE as usize])
            .map_err(Error::Memory)?;
        let dir = meta.is_dir();
        let (mode, attr) = if dir {
            (SCE_S_IFDIR | 0o555, SCE_SO_IFDIR)
        } else {
            (SCE_S_IFREG | 0o444, SCE_SO_IFREG)
        };
        memory.write_u32(out, mode).map_err(Error::Memory)?;
        memory.write_u32(out + 4, attr).map_err(Error::Memory)?;
        memory
            .write(out + 8, &(if dir { 0 } else { meta.len() }).to_le_bytes())
            .map_err(Error::Memory)?;
        let stamp = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        for field in [0x10, 0x20, 0x30] {
            date_time(memory, out + field, stamp)?;
        }
        Ok(Res::Ret(0))
    }
}
