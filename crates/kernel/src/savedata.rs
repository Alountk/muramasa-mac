//! Save data: `savedata0:` stands for a host directory, and `sceAppUtilSaveData*` write, remove and describe what the
//! game keeps there.
//!
//! Layout of the host directory: `files/` is what the game sees as `savedata0:` (read with the ordinary file calls),
//! `slots/<id>.param` holds the slot parameters the game stored with its last save of that slot. The structures are
//! the ones of the public vitasdk header `psp2/apputil.h`; the 64-bit offset of a file item is taken at an 8-byte
//! boundary, as the ARM EABI places it.

use crate::{Error, Kernel, Res};
use loader::Memory;
use std::path::{Component, Path, PathBuf};

pub const SCE_APP_UTIL_SAVE_DATA_DATA_SAVE: u32 = 0x6076_47ba;
pub const SCE_APP_UTIL_SAVE_DATA_DATA_REMOVE: u32 = 0xd1c6_ab8e;

/// `SCE_APPUTIL_ERROR_*`.
pub const ERR_NOT_MOUNTED: u32 = 0x8010_0604;
pub const ERR_PARAMETER: u32 = 0x8010_0600;
pub const ERR_SAVE_NO_SPACE_FS: u32 = 0x8010_0643;
pub const ERR_SAVE_SLOT_NOT_FOUND: u32 = 0x8010_0641;

/// `sizeof(SceAppUtilSaveDataSlotParam)`.
pub const SLOT_PARAM_SIZE: usize = 0x34c;
/// `sizeof(SceAppUtilSaveDataFile)` and `sizeof(SceAppUtilSaveDataRemoveItem)`.
const FILE_ITEM_SIZE: u32 = 0x40;
const REMOVE_ITEM_SIZE: u32 = 0x2c;
/// `SCE_APPUTIL_SAVEDATA_DATA_SAVE_MODE_DIRECTORY`.
const MODE_DIRECTORY: u32 = 2;
const MAX_ITEMS: u32 = 256;
const MAX_FILE: u32 = 64 << 20;
const MAX_PATH: usize = 256;
/// The mount point the game is told about, as the console reports it.
const MOUNT_POINT: &[u8] = b"savedata0:";

/// A path the guest gave, as a path under `files/`: without the device, and with nothing that climbs out.
fn inside(files: &Path, guest: &str) -> Option<PathBuf> {
    let rest = guest.strip_prefix("savedata0:").unwrap_or(guest);
    let mut path = files.to_path_buf();
    let mut any = false;
    for part in Path::new(rest.trim_start_matches('/')).components() {
        match part {
            Component::Normal(p) => {
                path.push(p);
                any = true;
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    any.then_some(path)
}

fn c_string(memory: &Memory, mut at: u32) -> Result<Option<String>, Error> {
    let mut bytes = Vec::new();
    loop {
        match memory.read_u8(at).map_err(Error::Memory)? {
            0 => return Ok(String::from_utf8(bytes).ok()),
            b if bytes.len() < MAX_PATH => bytes.push(b),
            _ => return Ok(None),
        }
        at = at.wrapping_add(1);
    }
}

impl Kernel {
    /// Records trophy `id` as unlocked, and keeps the set with the save data when there is a folder for it.
    pub(crate) fn unlock_trophy(&mut self, id: u32) {
        let Some(byte) = self.trophies.get_mut(id as usize / 8) else {
            return;
        };
        let bit = 1 << (id % 8);
        if *byte & bit == 0 {
            *byte |= bit;
            self.trophies_unsaved = true;
        }
        // A set that could not be written is written by the next unlock, of the same trophy or another.
        if self.trophies_unsaved {
            if let Some(root) = &self.save_root {
                let (file, temporary) = (root.join("trophies.bin"), root.join("trophies.bin.new"));
                // Through a temporary file, so that the set kept is never half written.
                let written = std::fs::write(&temporary, self.trophies)
                    .and_then(|()| std::fs::rename(&temporary, &file));
                match written {
                    Ok(()) => self.trophies_unsaved = false,
                    Err(e) => eprintln!("-- cannot keep the trophies: {e}"),
                }
            }
        }
    }

    /// Keeps the game's save data under `root` (created when needed) and makes `savedata0:` read from it.
    pub fn set_save_root(&mut self, root: PathBuf) -> std::io::Result<()> {
        std::fs::create_dir_all(root.join("files"))?;
        std::fs::create_dir_all(root.join("slots"))?;
        // A file that is not there is no trophies; one that is there and cannot be read is an error, so that the
        // next unlock does not write over it.
        match std::fs::read(root.join("trophies.bin")) {
            Ok(kept) if kept.len() == self.trophies.len() => self.trophies.copy_from_slice(&kept),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        self.mount("savedata0", vec![root.join("files")]);
        self.save_root = Some(root);
        Ok(())
    }

    /// Fails with the memory error the write would, before anything has changed: an output pointer of zero is absent.
    fn check_mount_point(memory: &Memory, at: u32) -> Result<(), Error> {
        if at != 0 {
            memory.read(at, 16).map_err(Error::Memory)?;
        }
        Ok(())
    }

    fn write_mount_point(memory: &mut Memory, at: u32) -> Result<(), Error> {
        if at == 0 {
            return Ok(());
        }
        let mut point = [0u8; 16];
        point[..MOUNT_POINT.len()].copy_from_slice(MOUNT_POINT);
        memory.write(at, &point).map_err(Error::Memory)
    }

    fn slot_file(&self, id: u32) -> Option<PathBuf> {
        Some(
            self.save_root
                .as_ref()?
                .join("slots")
                .join(format!("{id}.param")),
        )
    }

    /// `sceAppUtilSaveDataSlotGetParam(slotId, param, mountPoint)`: the parameters of the slot as the game last saved
    /// them, or "slot not found" while it has none.
    pub(crate) fn save_slot_get_param(
        &self,
        slot: u32,
        param: u32,
        mount_point: u32,
        memory: &mut Memory,
    ) -> Result<Res, Error> {
        let Some(stored) = self
            .slot_file(slot)
            .and_then(|p| std::fs::read(p).ok())
            .filter(|b| b.len() == SLOT_PARAM_SIZE)
        else {
            return Ok(Res::Ret(ERR_SAVE_SLOT_NOT_FOUND));
        };
        if param != 0 {
            memory.read(param, SLOT_PARAM_SIZE).map_err(Error::Memory)?;
        }
        Self::check_mount_point(memory, mount_point)?;
        if param != 0 {
            memory.write(param, &stored).map_err(Error::Memory)?;
        }
        Self::write_mount_point(memory, mount_point)?;
        Ok(Res::Ret(0))
    }

    /// `sceAppUtilSaveDataDataSave(slot, files, fileNum, mountPoint, requiredSizeKB)`. Everything the call names is
    /// read and checked before the first byte is written. Without a save directory nothing can be mounted.
    pub(crate) fn save_data_save(
        &mut self,
        [slot, files, count, mount_point]: [u32; 4],
        memory: &mut Memory,
    ) -> Result<Res, Error> {
        let Some(root) = self.save_root.clone() else {
            return Ok(Res::Ret(ERR_NOT_MOUNTED));
        };
        if slot == 0 || count > MAX_ITEMS || (count > 0 && files == 0) {
            return Ok(Res::Ret(ERR_PARAMETER));
        }
        Self::check_mount_point(memory, mount_point)?;
        let id = memory.read_u32(slot).map_err(Error::Memory)?;
        let slot_param = memory.read_u32(slot + 4).map_err(Error::Memory)?;
        let param = if slot_param != 0 {
            Some(
                memory
                    .read(slot_param, SLOT_PARAM_SIZE)
                    .map_err(Error::Memory)?
                    .to_vec(),
            )
        } else {
            None
        };
        // (host path, data, offset, directory)
        let mut items = Vec::new();
        for i in 0..count {
            let at = files + i * FILE_ITEM_SIZE;
            let name = c_string(memory, memory.read_u32(at).map_err(Error::Memory)?)?;
            let (buf, size) = (
                memory.read_u32(at + 4).map_err(Error::Memory)?,
                memory.read_u32(at + 8).map_err(Error::Memory)?,
            );
            let offset = u64::from(memory.read_u32(at + 0x10).map_err(Error::Memory)?)
                | u64::from(memory.read_u32(at + 0x14).map_err(Error::Memory)?) << 32;
            let mode = memory.read_u32(at + 0x18).map_err(Error::Memory)?;
            let Some(path) = name.and_then(|n| inside(&root.join("files"), &n)) else {
                return Ok(Res::Ret(ERR_PARAMETER));
            };
            if mode == MODE_DIRECTORY {
                items.push((path, Vec::new(), 0, true));
                continue;
            }
            if size > MAX_FILE || offset > u64::from(MAX_FILE) {
                return Ok(Res::Ret(ERR_PARAMETER));
            }
            let data = memory
                .read(buf, size as usize)
                .map_err(Error::Memory)?
                .to_vec();
            items.push((path, data, offset, false));
        }
        for (path, data, offset, directory) in items {
            let done = if directory {
                std::fs::create_dir_all(&path)
            } else {
                write_at(&path, &data, offset)
            };
            if done.is_err() {
                return Ok(Res::Ret(ERR_SAVE_NO_SPACE_FS));
            }
        }
        if let (Some(param), Some(file)) = (param, self.slot_file(id)) {
            if std::fs::write(file, param).is_err() {
                return Ok(Res::Ret(ERR_SAVE_NO_SPACE_FS));
            }
        }
        Self::write_mount_point(memory, mount_point)?;
        Ok(Res::Ret(0))
    }

    /// `sceAppUtilSaveDataDataRemove(slot, files, fileNum, mountPoint)`: files and directories that are not there are
    /// already removed.
    pub(crate) fn save_data_remove(
        &mut self,
        [slot, files, count, mount_point]: [u32; 4],
        memory: &mut Memory,
    ) -> Result<Res, Error> {
        let Some(root) = self.save_root.clone() else {
            return Ok(Res::Ret(ERR_NOT_MOUNTED));
        };
        if slot == 0 || count > MAX_ITEMS || (count > 0 && files == 0) {
            return Ok(Res::Ret(ERR_PARAMETER));
        }
        Self::check_mount_point(memory, mount_point)?;
        let mut paths = Vec::new();
        for i in 0..count {
            let at = files + i * REMOVE_ITEM_SIZE;
            let name = c_string(memory, memory.read_u32(at).map_err(Error::Memory)?)?;
            let Some(path) = name.and_then(|n| inside(&root.join("files"), &n)) else {
                return Ok(Res::Ret(ERR_PARAMETER));
            };
            paths.push(path);
        }
        for path in paths {
            let gone = match std::fs::symlink_metadata(&path) {
                Ok(m) if m.is_dir() => std::fs::remove_dir_all(&path),
                Ok(_) => std::fs::remove_file(&path),
                Err(_) => Ok(()),
            };
            if gone.is_err() {
                return Ok(Res::Ret(ERR_SAVE_NO_SPACE_FS));
            }
        }
        Self::write_mount_point(memory, mount_point)?;
        Ok(Res::Ret(0))
    }
}

/// Writes `data` at `offset` of the file, creating it and its directories when needed.
fn write_at(path: &Path, data: &[u8], offset: u64) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.write_all_at(data, offset)
}
