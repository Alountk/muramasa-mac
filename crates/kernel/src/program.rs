//! `sceGxmProgram*` queries: how many parameters a registered GXP program declares and where they are.
//!
//! Stateless: everything is read from the program's bytes in guest memory, using the layout the `gxp` crate
//! measured (docs/gxp-programs.md). A parameter handle is the guest address of its 16-byte table entry, as the
//! SDK's `const SceGxmProgramParameter *` implies, so the game can also read it directly.
use crate::{Error, Res};
use loader::Memory;

pub const SCE_GXM_PROGRAM_GET_PARAMETER_COUNT: u32 = 0xd5d5_fccd;
pub const SCE_GXM_PROGRAM_GET_PARAMETER: u32 = 0x06ff_9151;
pub const SCE_GXM_PROGRAM_PARAMETER_GET_RESOURCE_INDEX: u32 = 0x5c79_d59a;

/// Largest program accepted; the samples are under 700 bytes.
const MAX_PROGRAM: usize = 0x10_0000;

/// The header and the parameter table's location for the program at `at`, or `None` if it is not a program or the
/// table does not fit inside it.
fn table(memory: &Memory, at: u32) -> Result<Option<(u32, u32)>, Error> {
    let Ok(header_bytes) = memory.read(at, gxp::HEADER_WORDS * 4) else {
        return Ok(None);
    };
    let Ok(header) = gxp::Header::parse(header_bytes) else {
        return Ok(None);
    };
    let size = header.size as usize;
    if !(gxp::HEADER_WORDS * 4..=MAX_PROGRAM).contains(&size) {
        return Ok(None);
    }
    let Ok(bytes) = memory.read(at, size) else {
        return Ok(None);
    };
    // The table and every name must fit inside the program.
    if !gxp::parameters_are_valid(bytes) {
        return Ok(None);
    }
    let Some(start) = header.parameters_offset() else {
        return Ok(None);
    };
    Ok(Some((start as u32, header.parameter_count())))
}

/// The program calls; `None` when `nid` is not one of them.
pub(crate) fn program_call(
    nid: u32,
    [a0, a1]: [u32; 2],
    memory: &Memory,
) -> Result<Option<Res>, Error> {
    let ret = |v: u32| Ok(Some(Res::Ret(v)));
    match nid {
        // `unsigned int sceGxmProgramGetParameterCount(const SceGxmProgram *program)`: 0 for anything that is not a
        // program.
        SCE_GXM_PROGRAM_GET_PARAMETER_COUNT => ret(table(memory, a0)?.map_or(0, |t| t.1)),
        // `const SceGxmProgramParameter *sceGxmProgramGetParameter(program, unsigned int index)`: null when the
        // program is invalid or the index is out of range.
        SCE_GXM_PROGRAM_GET_PARAMETER => {
            let Some((start, count)) = table(memory, a0)? else {
                return ret(0);
            };
            if a1 >= count {
                return ret(0);
            }
            let entry = a0
                .checked_add(start)
                .and_then(|p| p.checked_add(a1 * gxp::PARAMETER_SIZE as u32));
            ret(entry.unwrap_or(0))
        }
        // `unsigned int sceGxmProgramParameterGetResourceIndex(const SceGxmProgramParameter *parameter)`: the
        // entry's fourth word.
        SCE_GXM_PROGRAM_PARAMETER_GET_RESOURCE_INDEX => {
            let at = a0.checked_add(12).ok_or(Error::BadArgument { nid })?;
            ret(memory.read_u32(at).map_err(Error::Memory)?)
        }
        _ => Ok(None),
    }
}
