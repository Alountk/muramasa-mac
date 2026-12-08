//! `sceGxm`, the object model: initialisation, memory mapping, contexts, render targets, surfaces, sync objects and
//! scenes. Nothing is drawn yet; the objects exist so the engine's set-up code runs, and the scenes it records are
//! what the renderer will later consume.
//!
//! Handles (contexts, render targets, sync objects) are addresses in a small zeroed region of guest memory, so a
//! stray read of one by the game finds zeros instead of faulting. Surfaces are filled into the guest's own
//! structures with a layout of ours (the game only passes them back, and it stays inside their size). A colour
//! surface: 1 when enabled, format, type, width, height, stride in pixels, data address, output register size. A
//! depth-stencil surface (0x14 bytes): format, type, stride in samples, depth address, stencil address.
use crate::draw::ColourTarget;
use crate::{Error, Kernel, Res};
use loader::Memory;
use std::collections::HashMap;

pub const SCE_GXM_INITIALIZE: u32 = 0xb0f1_e4ec;
pub const SCE_GXM_TERMINATE: u32 = 0xb627_de66;
pub const SCE_GXM_MAP_MEMORY: u32 = 0xc61e_34fc;
pub const SCE_GXM_UNMAP_MEMORY: u32 = 0x828c_68e8;
pub const SCE_GXM_MAP_VERTEX_USSE_MEMORY: u32 = 0xfa43_7510;
pub const SCE_GXM_UNMAP_VERTEX_USSE_MEMORY: u32 = 0x0991_34f5;
pub const SCE_GXM_MAP_FRAGMENT_USSE_MEMORY: u32 = 0x0084_02c6;
pub const SCE_GXM_UNMAP_FRAGMENT_USSE_MEMORY: u32 = 0x80cc_edbb;
pub const SCE_GXM_CREATE_CONTEXT: u32 = 0xe84c_e5b4;
pub const SCE_GXM_DESTROY_CONTEXT: u32 = 0xeddc_5fb2;
pub const SCE_GXM_CREATE_RENDER_TARGET: u32 = 0x207a_f96b;
pub const SCE_GXM_DESTROY_RENDER_TARGET: u32 = 0x0b94_c50a;
pub const SCE_GXM_SYNC_OBJECT_CREATE: u32 = 0x6a60_13e1;
pub const SCE_GXM_SYNC_OBJECT_DESTROY: u32 = 0x889a_e88c;
pub const SCE_GXM_COLOR_SURFACE_INIT: u32 = 0xed0f_6e25;
pub const SCE_GXM_DEPTH_STENCIL_SURFACE_INIT: u32 = 0xca9d_41d1;
pub const SCE_GXM_BEGIN_SCENE: u32 = 0x8734_ff4e;
pub const SCE_GXM_END_SCENE: u32 = 0xfe30_0e2f;
pub const SCE_GXM_FINISH: u32 = 0x0733_d8ae;
pub const SCE_GXM_PAD_HEARTBEAT: u32 = 0x3d25_fce9;
pub const SCE_GXM_DISPLAY_QUEUE_ADD_ENTRY: u32 = 0xec5c_26b5;
pub const SCE_GXM_DISPLAY_QUEUE_FINISH: u32 = 0xb98c_5b0d;

pub const ERR_UNINITIALIZED: u32 = 0x805b_0000;
pub const ERR_ALREADY_INITIALIZED: u32 = 0x805b_0001;
pub const ERR_INVALID_VALUE: u32 = 0x805b_0003;

/// Where the handle region lives, and the spacing of the handles in it.
const HANDLES: u32 = 0x6000_0000;
const HANDLES_SIZE: u32 = 0x1_0000;
const HANDLE_STRIDE: u32 = 0x40;
/// `SceGxmInitializeParams.parameterBufferSize` must be at least this (the header says so).
const MIN_PARAMETER_BUFFER: u32 = 0x4_0000;

#[derive(Debug)]
struct Target {
    width: u16,
    height: u16,
}

/// A scene between `sceGxmBeginScene` and `sceGxmEndScene`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    pub context: u32,
    pub target: u32,
    pub color_surface: u32,
    pub depth_stencil: u32,
    /// The sync object the scene's fragment work signals (0 for none): the one a display-queue entry names as its
    /// `newBuffer` when the scene drew the frame.
    pub fragment_sync: u32,
}

#[derive(Debug, Default)]
pub struct Gxm {
    initialized: bool,
    /// The handle region is mapped (once, for the life of the process).
    handles_mapped: bool,
    /// Handle slots handed out so far (the high-water mark) and slots given back, to be reused.
    slots_used: u32,
    free_slots: Vec<u32>,
    contexts: Vec<u32>,
    targets: HashMap<u32, Target>,
    syncs: Vec<u32>,
    /// Memory the game mapped for the GPU: base, size, attributes.
    mapped: Vec<(u32, u32, u32)>,
    vertex_usse: Vec<(u32, u32, u32)>,
    fragment_usse: Vec<(u32, u32, u32)>,
    next_usse_offset: u32,
    scene: Option<Scene>,
    /// Scenes ended so far, in order.
    pub finished_scenes: Vec<Scene>,
    /// How many display-queue entries were added.
    pub presented: u32,
    /// The sync object the latest display-queue entry names as its `newBuffer`: the `fragment_sync` of the scene
    /// that drew the frame it shows.
    pub last_presented: u32,
}

impl Gxm {
    /// Whether `context` is a live context handle.
    pub(crate) fn has_context(&self, context: u32) -> bool {
        self.contexts.contains(&context)
    }

    /// The context whose scene is being recorded.
    pub(crate) fn scene_context(&self) -> Option<u32> {
        self.scene.as_ref().map(|s| s.context)
    }

    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// The size in pixels of a render target.
    pub fn target_size(&self, target: u32) -> Option<(u16, u16)> {
        self.targets.get(&target).map(|t| (t.width, t.height))
    }
}

impl Kernel {
    /// The handle the next object would get, without taking it: a call that fails later leaves nothing behind.
    fn gxm_next_handle(&self) -> Result<u32, Error> {
        let slot = match self.gxm.free_slots.last() {
            Some(&slot) => slot,
            None if (self.gxm.slots_used + 1) * HANDLE_STRIDE <= HANDLES_SIZE => {
                self.gxm.slots_used
            }
            None => {
                return Err(Error::BadArgument {
                    nid: SCE_GXM_CREATE_CONTEXT,
                })
            }
        };
        Ok(HANDLES + slot * HANDLE_STRIDE)
    }

    /// Takes the handle [`Self::gxm_next_handle`] returned.
    fn gxm_take_handle(&mut self) {
        if self.gxm.free_slots.pop().is_none() {
            self.gxm.slots_used += 1;
        }
    }

    /// Gives a handle's slot back for reuse.
    fn gxm_release_handle(&mut self, handle: u32) {
        self.gxm.free_slots.push((handle - HANDLES) / HANDLE_STRIDE);
    }

    fn word(memory: &Memory, at: u32) -> Result<u32, Error> {
        memory.read_u32(at).map_err(Error::Memory)
    }

    /// The `sceGxm` calls handled here; `None` when `nid` is not one of them. `stack` is the caller's stack
    /// pointer (the fifth and later arguments).
    pub(crate) fn gxm_call(
        &mut self,
        nid: u32,
        [a0, a1, a2, a3]: [u32; 4],
        stack: u32,
        memory: &mut Memory,
    ) -> Result<Option<Res>, Error> {
        let arg = |memory: &Memory, n: u32| Self::word(memory, stack + 4 * n);
        let ret = |v: u32| Ok(Some(Res::Ret(v)));
        let gxm_nids = [
            SCE_GXM_INITIALIZE,
            SCE_GXM_TERMINATE,
            SCE_GXM_MAP_MEMORY,
            SCE_GXM_UNMAP_MEMORY,
            SCE_GXM_MAP_VERTEX_USSE_MEMORY,
            SCE_GXM_UNMAP_VERTEX_USSE_MEMORY,
            SCE_GXM_MAP_FRAGMENT_USSE_MEMORY,
            SCE_GXM_UNMAP_FRAGMENT_USSE_MEMORY,
            SCE_GXM_CREATE_CONTEXT,
            SCE_GXM_DESTROY_CONTEXT,
            SCE_GXM_CREATE_RENDER_TARGET,
            SCE_GXM_DESTROY_RENDER_TARGET,
            SCE_GXM_SYNC_OBJECT_CREATE,
            SCE_GXM_SYNC_OBJECT_DESTROY,
            SCE_GXM_COLOR_SURFACE_INIT,
            SCE_GXM_DEPTH_STENCIL_SURFACE_INIT,
            SCE_GXM_BEGIN_SCENE,
            SCE_GXM_END_SCENE,
            SCE_GXM_FINISH,
            SCE_GXM_PAD_HEARTBEAT,
            SCE_GXM_DISPLAY_QUEUE_ADD_ENTRY,
            SCE_GXM_DISPLAY_QUEUE_FINISH,
        ];
        if !gxm_nids.contains(&nid) {
            return Ok(None);
        }
        match nid {
            // `int sceGxmInitialize(const SceGxmInitializeParams *params)`.
            SCE_GXM_INITIALIZE => {
                if self.gxm.initialized {
                    return ret(ERR_ALREADY_INITIALIZED);
                }
                if Self::word(memory, a0 + 16)? < MIN_PARAMETER_BUFFER {
                    return ret(ERR_INVALID_VALUE);
                }
                if !self.gxm.handles_mapped {
                    memory.map(HANDLES, HANDLES_SIZE).map_err(Error::Memory)?;
                    self.gxm.handles_mapped = true;
                }
                self.gxm.initialized = true;
                return ret(0);
            }
            SCE_GXM_TERMINATE => {
                let was = self.gxm.initialized;
                // Everything is destroyed with the library; only the handle region stays mapped.
                self.gxm = Gxm {
                    handles_mapped: self.gxm.handles_mapped,
                    ..Gxm::default()
                };
                self.patchers_reset();
                self.draw_reset();
                return ret(if was { 0 } else { ERR_UNINITIALIZED });
            }
            _ => {}
        }
        if !self.gxm.initialized {
            return ret(ERR_UNINITIALIZED);
        }
        match nid {
            // `int sceGxmMapMemory(void *base, SceSize size, SceGxmMemoryAttribFlags attr)`.
            SCE_GXM_MAP_MEMORY => {
                self.gxm.mapped.push((a0, a1, a2));
                ret(0)
            }
            SCE_GXM_UNMAP_MEMORY => {
                let before = self.gxm.mapped.len();
                self.gxm.mapped.retain(|&(base, _, _)| base != a0);
                ret(if self.gxm.mapped.len() < before {
                    0
                } else {
                    ERR_INVALID_VALUE
                })
            }
            // `int sceGxmMapVertexUsseMemory(void *base, SceSize size, unsigned int *offset)`, and the fragment one.
            SCE_GXM_MAP_VERTEX_USSE_MEMORY | SCE_GXM_MAP_FRAGMENT_USSE_MEMORY => {
                let offset = self.gxm.next_usse_offset;
                memory.write_u32(a2, offset).map_err(Error::Memory)?;
                self.gxm.next_usse_offset = offset.saturating_add(a1);
                let entry = (a0, a1, offset);
                if nid == SCE_GXM_MAP_VERTEX_USSE_MEMORY {
                    self.gxm.vertex_usse.push(entry);
                } else {
                    self.gxm.fragment_usse.push(entry);
                }
                ret(0)
            }
            SCE_GXM_UNMAP_VERTEX_USSE_MEMORY | SCE_GXM_UNMAP_FRAGMENT_USSE_MEMORY => {
                let list = if nid == SCE_GXM_UNMAP_VERTEX_USSE_MEMORY {
                    &mut self.gxm.vertex_usse
                } else {
                    &mut self.gxm.fragment_usse
                };
                let before = list.len();
                list.retain(|&(base, _, _)| base != a0);
                ret(if list.len() < before {
                    0
                } else {
                    ERR_INVALID_VALUE
                })
            }
            // `int sceGxmCreateContext(const SceGxmContextParams *params, SceGxmContext **context)`.
            SCE_GXM_CREATE_CONTEXT => {
                Self::word(memory, a0)?; // the parameters must be readable
                let handle = self.gxm_next_handle()?;
                memory.write_u32(a1, handle).map_err(Error::Memory)?;
                self.gxm_take_handle();
                self.gxm.contexts.push(handle);
                ret(0)
            }
            SCE_GXM_DESTROY_CONTEXT => {
                let before = self.gxm.contexts.len();
                self.gxm.contexts.retain(|&c| c != a0);
                if self.gxm.contexts.len() == before {
                    return ret(ERR_INVALID_VALUE);
                }
                // A scene the context had open ends with it, so a later context that reuses the handle cannot end it.
                if self.gxm.scene.as_ref().is_some_and(|sc| sc.context == a0) {
                    self.gxm.scene = None;
                }
                self.draw_forget(a0);
                self.gxm_release_handle(a0);
                ret(0)
            }
            // `int sceGxmCreateRenderTarget(const SceGxmRenderTargetParams *params, SceGxmRenderTarget **rt)`:
            // the width and height are the halfwords at offsets 4 and 6.
            SCE_GXM_CREATE_RENDER_TARGET => {
                let (width, height) = (
                    memory.read_u16(a0 + 4).map_err(Error::Memory)?,
                    memory.read_u16(a0 + 6).map_err(Error::Memory)?,
                );
                if width == 0 || height == 0 {
                    return ret(ERR_INVALID_VALUE);
                }
                let handle = self.gxm_next_handle()?;
                memory.write_u32(a1, handle).map_err(Error::Memory)?;
                self.gxm_take_handle();
                self.gxm.targets.insert(handle, Target { width, height });
                ret(0)
            }
            SCE_GXM_DESTROY_RENDER_TARGET => {
                if self.gxm.targets.remove(&a0).is_none() {
                    return ret(ERR_INVALID_VALUE);
                }
                self.gxm_release_handle(a0);
                ret(0)
            }
            // `int sceGxmSyncObjectCreate(SceGxmSyncObject **syncObject)`.
            SCE_GXM_SYNC_OBJECT_CREATE => {
                let handle = self.gxm_next_handle()?;
                memory.write_u32(a0, handle).map_err(Error::Memory)?;
                self.gxm_take_handle();
                self.gxm.syncs.push(handle);
                ret(0)
            }
            SCE_GXM_SYNC_OBJECT_DESTROY => {
                let before = self.gxm.syncs.len();
                self.gxm.syncs.retain(|&s| s != a0);
                if self.gxm.syncs.len() == before {
                    return ret(ERR_INVALID_VALUE);
                }
                self.gxm_release_handle(a0);
                ret(0)
            }
            // `sceGxmColorSurfaceInit(surface, format, type, scaleMode, outputRegisterSize, width, height,
            // strideInPixels, data)`: five arguments are on the stack.
            SCE_GXM_COLOR_SURFACE_INIT => {
                let words = [
                    1,
                    a1,
                    a2,
                    arg(memory, 1)?,
                    arg(memory, 2)?,
                    arg(memory, 3)?,
                    arg(memory, 4)?,
                    arg(memory, 0)?,
                ];
                let _ = a3;
                for (i, w) in words.iter().enumerate() {
                    memory
                        .write_u32(a0 + 4 * i as u32, *w)
                        .map_err(Error::Memory)?;
                }
                ret(0)
            }
            // `sceGxmDepthStencilSurfaceInit(surface, format, type, strideInSamples, depthData, stencilData)`.
            SCE_GXM_DEPTH_STENCIL_SURFACE_INIT => {
                let words = [a1, a2, a3, arg(memory, 0)?, arg(memory, 1)?];
                for (i, w) in words.iter().enumerate() {
                    memory
                        .write_u32(a0 + 4 * i as u32, *w)
                        .map_err(Error::Memory)?;
                }
                ret(0)
            }
            // `sceGxmBeginScene(context, flags, renderTarget, validRegion, vertexSync, fragmentSync, colorSurface,
            // depthStencil)`.
            SCE_GXM_BEGIN_SCENE => {
                if !self.gxm.contexts.contains(&a0)
                    || !self.gxm.targets.contains_key(&a2)
                    || self.gxm.scene.is_some()
                {
                    return ret(ERR_INVALID_VALUE);
                }
                self.draw_begin_scene();
                self.gxm.scene = Some(Scene {
                    context: a0,
                    target: a2,
                    color_surface: arg(memory, 2)?,
                    depth_stencil: arg(memory, 3)?,
                    fragment_sync: arg(memory, 1)?,
                });
                ret(0)
            }
            SCE_GXM_END_SCENE => match self.gxm.scene.take() {
                Some(scene) if scene.context == a0 => {
                    // The colour surface `sceGxmColorSurfaceInit` filled: format is its word 1; width, height, stride and
                    // data are its words 3 to 6. A scene without a readable surface has no buffer to be kept under.
                    let word = |n: u32| memory.read_u32(scene.color_surface + 4 * n).ok();
                    let target = (scene.color_surface != 0)
                        .then(|| {
                            Some(ColourTarget {
                                format: word(1)?,
                                width: word(3)?,
                                height: word(4)?,
                                stride: word(5)?,
                                data: word(6)?,
                            })
                        })
                        .flatten()
                        .filter(|t| t.data != 0);
                    self.draw_end_scene(
                        (scene.fragment_sync != 0).then_some(scene.fragment_sync),
                        target,
                    );
                    self.gxm.finished_scenes.push(scene);
                    ret(0)
                }
                other => {
                    self.gxm.scene = other;
                    ret(ERR_INVALID_VALUE)
                }
            },
            // `sceGxmDisplayQueueAddEntry(oldBuffer, newBuffer, callbackData)`.
            SCE_GXM_DISPLAY_QUEUE_ADD_ENTRY => {
                self.gxm.presented += 1;
                self.gxm.last_presented = a1;
                ret(0)
            }
            SCE_GXM_FINISH | SCE_GXM_PAD_HEARTBEAT | SCE_GXM_DISPLAY_QUEUE_FINISH => ret(0),
            _ => unreachable!("the NID list above and this match agree"),
        }
    }

    /// The scene being recorded, if any, and the scenes ended so far.
    pub fn gxm(&self) -> &Gxm {
        &self.gxm
    }
}
