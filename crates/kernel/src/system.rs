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
pub const SCE_NGS_SYSTEM_GET_REQUIRED_MEMORY_SIZE: u32 = 0x6ce8_b36f;
pub const SCE_NGS_RACK_GET_REQUIRED_MEMORY_SIZE: u32 = 0x4773_18c0;

/// The clock of `sceRtcGetCurrentTick`: microseconds since 0001-01-01. The console starts at a fixed date so that
/// runs repeat exactly; 2024-01-01 is 63_839_664_000 seconds after the epoch of that count.
const RTC_START_TICK: u64 = 63_839_664_000 * 1_000_000;
/// The size the audio engine is told it needs for a system or a rack. Audio is not built yet: these calls only
/// have to succeed so the engine goes on starting up.
const NGS_PLACEHOLDER_SIZE: u32 = 0x1000;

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
        [a0, a1, a2]: [u32; 3],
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
            // `sceRtcGetCurrentTick(SceRtcTick *tick)`.
            SCE_RTC_GET_CURRENT_TICK => {
                let tick = RTC_START_TICK + self.now_us();
                memory
                    .write(a0, &tick.to_le_bytes())
                    .map_err(Error::Memory)?;
                Res::Ret(0)
            }
            // `sceNgsSystemGetRequiredMemorySize(params, uint32_t *size)`.
            SCE_NGS_SYSTEM_GET_REQUIRED_MEMORY_SIZE => {
                write(memory, a1, NGS_PLACEHOLDER_SIZE)?;
                Res::Ret(0)
            }
            // `sceNgsRackGetRequiredMemorySize(system, description, uint32_t *size)`.
            SCE_NGS_RACK_GET_REQUIRED_MEMORY_SIZE => {
                write(memory, a2, NGS_PLACEHOLDER_SIZE)?;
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
            | SCE_SYSMODULE_IS_LOADED
            | SCE_APP_UTIL_DRM_OPEN
            | SCE_COREDUMP_REGISTER_COREDUMP_HANDLER => Res::Ret(0),
            _ => return Ok(None),
        }))
    }
}
