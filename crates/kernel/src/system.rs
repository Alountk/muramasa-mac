//! The system services around the game: process information, module loading, controller and power set-up,
//! network and online-service initialisation, application utilities. The game runs offline and alone, so most of
//! these only have to succeed; the ones that answer a question give the answer of a console in its default state.
use crate::{Error, Kernel, Res};
use loader::Memory;

pub const SCE_KERNEL_GET_STDIN: u32 = 0xc172_7f59;
pub const SCE_KERNEL_GET_STDOUT: u32 = 0xe5aa_625c;
pub const SCE_KERNEL_GET_STDERR: u32 = 0xfa5e_3ada;
pub const SCE_KERNEL_GET_PROCESS_ID: u32 = 0x9dcb_4b7a;
pub const SCE_FIOS_OVERLAY_GET_LIST02: u32 = 0x1dd8_08d1;
pub const SCE_ULOBJ_REGISTER_LIBULT_PROTOCOL_REVISION: u32 = 0x50f2_f2aa;
pub const SCE_SYSMODULE_LOAD_MODULE: u32 = 0x79a0_160a;
pub const SCE_CTRL_SET_SAMPLING_MODE: u32 = 0xa497_b150;
pub const SCE_POWER_SET_CONFIGURATION_MODE: u32 = 0x3ce1_87b6;
pub const SCE_NET_INIT: u32 = 0xeb03_e265;
pub const SCE_NET_CTL_INIT: u32 = 0x495c_a1db;
pub const SCE_NET_CTL_INET_GET_STATE: u32 = 0x6d26_ac68;
pub const SCE_NET_CTL_INET_GET_INFO: u32 = 0xb26d_07f3;
pub const SCE_NP_INIT: u32 = 0x04d9_f484;
pub const SCE_NP_BASIC_INIT: u32 = 0xefb9_1a99;
pub const SCE_NP_TROPHY_INIT: u32 = 0x3451_6838;
pub const SCE_NP_TROPHY_CREATE_CONTEXT: u32 = 0xc49f_d33f;
pub const SCE_APP_UTIL_INIT: u32 = 0xdaff_e671;
pub const SCE_APP_UTIL_SYSTEM_PARAM_GET_INT: u32 = 0x5dfb_9ca0;
pub const SCE_COMMON_DIALOG_SET_CONFIG_PARAM: u32 = 0xbecd_35c8;
pub const SCE_COREDUMP_REGISTER_COREDUMP_HANDLER: u32 = 0x031d_c61e;
pub const SCE_RTC_GET_CURRENT_TICK: u32 = 0x23f7_9274;
pub const SCE_SYSMODULE_IS_LOADED: u32 = 0x5309_9b7a;
pub const SCE_APP_UTIL_DRM_OPEN: u32 = 0x2db7_be3b;
pub const SCE_KERNEL_POWER_TICK: u32 = 0x2252_890c;
pub const SCE_TOUCH_SET_SAMPLING_STATE: u32 = 0x1b9c_5d14;
pub const SCE_TOUCH_ENABLE_TOUCH_FORCE: u32 = 0xb183_70c2;
pub const SCE_TOUCH_GET_PANEL_INFO: u32 = 0x10a2_ca25;
pub const SCE_RTC_GET_CURRENT_CLOCK_LOCAL_TIME: u32 = 0x0572_eddc;
pub const SCE_NP_TROPHY_UNLOCK_TROPHY: u32 = 0xb397_aa24;
pub const SCE_NP_TROPHY_CREATE_HANDLE: u32 = 0x4ebc_6977;
pub const SCE_NP_TROPHY_DESTROY_HANDLE: u32 = 0xff14_2071;
pub const SCE_NP_TROPHY_GET_TROPHY_UNLOCK_STATE: u32 = 0xc8d2_a4de;
pub const SCE_APP_UTIL_SAVE_DATA_SLOT_GET_PARAM: u32 = 0x93f0_d89f;
/// `SCE_APPUTIL_ERROR_SAVEDATA_SLOT_NOT_FOUND`.
pub use crate::savedata::ERR_SAVE_SLOT_NOT_FOUND;
/// The only trophy handle: there is one context, one handle.
const TROPHY_HANDLE: u32 = 1;
pub const SCE_NP_TROPHY_SETUP_DIALOG_INIT: u32 = 0x9e2c_02c9;
pub const SCE_NP_TROPHY_SETUP_DIALOG_GET_STATUS: u32 = 0xc3a5_9547;
pub const SCE_NP_TROPHY_SETUP_DIALOG_GET_RESULT: u32 = 0xe370_69d5;
pub const SCE_NP_TROPHY_SETUP_DIALOG_TERM: u32 = 0xa810_82dd;
pub const SCE_NP_TROPHY_SETUP_DIALOG_ABORT: u32 = 0xdc34_6979;
pub const SCE_COMMON_DIALOG_UPDATE: u32 = 0x9053_0f2f;
pub const SCE_APP_MGR_GET_APP_STATE: u32 = 0x5e86_319a;
/// Largest `SceAppMgrAppState` a caller may name (the public structure is 0x80 bytes).
const APP_STATE_MAX: u32 = 0x1000;

/// The clock of `sceRtcGetCurrentTick`: microseconds since 0001-01-01. The console starts at a fixed date so that
/// runs repeat exactly; 2024-01-01 is 63_839_664_000 seconds after the epoch of that count.
const RTC_START_TICK: u64 = 63_839_664_000 * 1_000_000;
/// Handles of the standard streams and of the process, in a range of their own.
const STD_BASE: u32 = 0x0f00_0000;
const PROCESS_ID: u32 = 0x0f00_1000;
/// The handle every created trophy context gets: there is only one, and it earns nothing.
const TROPHY_CONTEXT: u32 = 1;
/// `SCE_SYSTEM_PARAM_ID_LANG` and `SCE_SYSTEM_PARAM_ID_ENTER_BUTTON` with the values of an American console
/// (`SCE_SYSTEM_PARAM_LANG_ENGLISH_US`, `SCE_SYSTEM_PARAM_ENTER_BUTTON_CROSS`).
const PARAM_LANG: u32 = 1;
const PARAM_ENTER_BUTTON: u32 = 2;
const LANG_ENGLISH_US: u32 = 1;
const ENTER_BUTTON_CROSS: u32 = 1;

impl Kernel {
    /// The calls that need no state of their own; `None` when `nid` is not one of them.
    pub(crate) fn system_call(
        &mut self,
        nid: u32,
        [a0, a1, a2, a3]: [u32; 4],
        memory: &mut Memory,
    ) -> Result<Option<Res>, Error> {
        let write = |memory: &mut Memory, at: u32, value: u32| {
            memory.write_u32(at, value).map_err(Error::Memory)
        };
        Ok(Some(match nid {
            SCE_KERNEL_GET_STDIN => Res::Ret(STD_BASE),
            SCE_KERNEL_GET_STDOUT => Res::Ret(STD_BASE + 1),
            SCE_KERNEL_GET_STDERR => Res::Ret(STD_BASE + 2),
            SCE_KERNEL_GET_PROCESS_ID => Res::Ret(PROCESS_ID),
            // `sceNetCtlInetGetState(int *state)`: 0 is "disconnected".
            SCE_NET_CTL_INET_GET_STATE => {
                write(memory, a0, 0)?;
                Res::Ret(0)
            }
            // `sceNpTrophyCreateContext(SceNpTrophyContext *context, ...)`.
            SCE_NP_TROPHY_CREATE_CONTEXT => {
                write(memory, a0, TROPHY_CONTEXT)?;
                Res::Ret(0)
            }
            // `sceAppUtilSystemParamGetInt(int paramId, int *value)`.
            SCE_APP_UTIL_SYSTEM_PARAM_GET_INT => {
                let value = match a0 {
                    PARAM_LANG => LANG_ENGLISH_US,
                    PARAM_ENTER_BUTTON => ENTER_BUTTON_CROSS,
                    _ => 0,
                };
                write(memory, a1, value)?;
                Res::Ret(0)
            }
            // `_sceAppMgrGetAppState(SceAppMgrAppState *state, SceSize size, ...)`: no system or application events
            // are pending and no overlay is shown, which is an all-zero structure.
            SCE_APP_MGR_GET_APP_STATE if a1 <= APP_STATE_MAX => {
                memory
                    .write(a0, &vec![0; a1 as usize])
                    .map_err(Error::Memory)?;
                Res::Ret(0)
            }
            SCE_KERNEL_POWER_TICK
            | SCE_TOUCH_SET_SAMPLING_STATE
            | SCE_TOUCH_ENABLE_TOUCH_FORCE
            | SCE_NP_TROPHY_DESTROY_HANDLE => Res::Ret(0),
            // `sceTouchGetPanelInfo(port, SceTouchPanelInfo *info)`: the active area and display area of the front
            // (port 0) or rear (port 1) panel, then the force range.
            SCE_TOUCH_GET_PANEL_INFO if a0 <= 1 => {
                let max_y: i16 = if a0 == 0 { 1087 } else { 889 };
                let mut info = [0u8; 48];
                for (i, v) in [0i16, 0, 1919, max_y, 0, 0, 1919, max_y].iter().enumerate() {
                    info[2 * i..2 * i + 2].copy_from_slice(&v.to_le_bytes());
                }
                (info[16], info[17]) = (1, 128);
                memory.write(a1, &info).map_err(Error::Memory)?;
                Res::Ret(0)
            }
            // `sceRtcGetCurrentClockLocalTime(SceDateTime *time)`: the console's fixed start date plus virtual time.
            SCE_RTC_GET_CURRENT_CLOCK_LOCAL_TIME => {
                let us = RTC_START_TICK + self.now_us();
                memory.write(a0, &date_time_at(us)).map_err(Error::Memory)?;
                Res::Ret(0)
            }
            // `sceNpTrophyCreateHandle(SceNpTrophyHandle *handle)`.
            SCE_NP_TROPHY_CREATE_HANDLE => {
                write(memory, a0, TROPHY_HANDLE)?;
                Res::Ret(0)
            }
            // `sceNpTrophyGetTrophyUnlockState(context, handle, flags, uint32_t *count)`: the flag array (128 bits)
            // has a bit for each trophy unlocked, and the count is how many.
            SCE_NP_TROPHY_GET_TROPHY_UNLOCK_STATE => {
                // Both outputs are checked before either is written.
                memory.read(a2, 16).map_err(Error::Memory)?;
                memory.read(a3, 4).map_err(Error::Memory)?;
                memory.write(a2, &self.trophies).map_err(Error::Memory)?;
                let count: u32 = self.trophies.iter().map(|b| b.count_ones()).sum();
                write(memory, a3, count)?;
                Res::Ret(0)
            }
            // `sceNpTrophyUnlockTrophy(context, handle, trophyId, SceNpTrophyId *platinumId)`: the trophy is
            // kept; this game's set has no platinum trophy, which is `-1`. An id past the 128 the state holds is
            // accepted and not recorded.
            SCE_NP_TROPHY_UNLOCK_TROPHY => {
                if a3 != 0 {
                    memory.read(a3, 4).map_err(Error::Memory)?;
                    write(memory, a3, u32::MAX)?;
                }
                self.unlock_trophy(a2);
                Res::Ret(0)
            }
            // `sceAppUtilSaveDataSlotGetParam(slotId, param, mountPoint)`: there is no save data yet.
            SCE_APP_UTIL_SAVE_DATA_SLOT_GET_PARAM => {
                self.save_slot_get_param(a0, a1, a2, memory)?
            }
            // `sceAppUtilSaveDataDataSave` and `...DataRemove`: see `savedata`.
            crate::savedata::SCE_APP_UTIL_SAVE_DATA_DATA_SAVE => {
                self.save_data_save([a0, a1, a2, a3], memory)?
            }
            crate::savedata::SCE_APP_UTIL_SAVE_DATA_DATA_REMOVE => {
                self.save_data_remove([a0, a1, a2, a3], memory)?
            }
            // The trophy set-up dialog opens and is finished at once: the console shows nothing to a game that has
            // no trophies to install. `SceCommonDialogStatus`: 0 none, 2 finished.
            SCE_NP_TROPHY_SETUP_DIALOG_INIT => {
                self.trophy_dialog = true;
                Res::Ret(0)
            }
            SCE_NP_TROPHY_SETUP_DIALOG_GET_STATUS => {
                Res::Ret(if self.trophy_dialog { 2 } else { 0 })
            }
            // `sceNpTrophySetupDialogGetResult(result)`: only the first word of the result, the common dialog result
            // `SCE_COMMON_DIALOG_RESULT_OK` (0), is written; the rest of the structure is not described publicly.
            SCE_NP_TROPHY_SETUP_DIALOG_GET_RESULT if self.trophy_dialog => {
                write(memory, a0, 0)?;
                Res::Ret(0)
            }
            SCE_NP_TROPHY_SETUP_DIALOG_TERM | SCE_NP_TROPHY_SETUP_DIALOG_ABORT => {
                self.trophy_dialog = false;
                Res::Ret(0)
            }
            // `sceRtcGetCurrentTick(SceRtcTick *tick)`.
            SCE_RTC_GET_CURRENT_TICK => {
                let tick = RTC_START_TICK + self.now_us();
                memory
                    .write(a0, &tick.to_le_bytes())
                    .map_err(Error::Memory)?;
                Res::Ret(0)
            }
            SCE_FIOS_OVERLAY_GET_LIST02
            | SCE_ULOBJ_REGISTER_LIBULT_PROTOCOL_REVISION
            | SCE_SYSMODULE_LOAD_MODULE
            | SCE_CTRL_SET_SAMPLING_MODE
            | SCE_POWER_SET_CONFIGURATION_MODE
            | SCE_NET_INIT
            | SCE_NET_CTL_INIT
            | SCE_NET_CTL_INET_GET_INFO
            | SCE_NP_INIT
            | SCE_NP_BASIC_INIT
            | SCE_NP_TROPHY_INIT
            | SCE_APP_UTIL_INIT
            | SCE_COMMON_DIALOG_SET_CONFIG_PARAM
            | SCE_COMMON_DIALOG_UPDATE
            | SCE_SYSMODULE_IS_LOADED
            | SCE_APP_UTIL_DRM_OPEN
            | SCE_COREDUMP_REGISTER_COREDUMP_HANDLER => Res::Ret(0),
            _ => return Ok(None),
        }))
    }
}

/// `SceDateTime` for a count of microseconds since 0001-01-01 (proleptic Gregorian calendar): six 16-bit fields,
/// 2 bytes of padding are not part of it, then the microseconds as a 32-bit word.
fn date_time_at(ticks: u64) -> [u8; 16] {
    let seconds = ticks / 1_000_000;
    let days = seconds / 86_400;
    // Days since 0001-01-01 to a civil date: shift to days since 0000-03-01 and use 400-year eras.
    let z = days + 306;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let m = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * m + 2) / 5 + 1;
    let (month, year) = if m < 10 { (m + 3, 0) } else { (m - 9, 1) };
    let year = year_of_era + era * 400 + year;
    let in_day = seconds % 86_400;
    let fields = [
        year,
        month,
        day,
        in_day / 3600,
        in_day % 3600 / 60,
        in_day % 60,
    ];
    let mut out = [0u8; 16];
    for (i, v) in fields.iter().enumerate() {
        out[2 * i..2 * i + 2].copy_from_slice(&(*v as u16).to_le_bytes());
    }
    out[12..16].copy_from_slice(&((ticks % 1_000_000) as u32).to_le_bytes());
    out
}
