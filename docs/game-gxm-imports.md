# sceGxm functions imported by Muramasa Rebirth (PCSE00240)

The 67 `SceGxm` functions the game's executable imports directly. This is the whole graphics surface the game
asks of the system: there is no scissor/region clip, no instancing and no blend setter (blending travels inside
the fragment program that the shader patcher creates).

Source: the NIDs were measured from the game's own executable (see `SOURCES.md`) and named with
`db/360/SceGxm.yml` (firmware 3.60) from vitasdk/vita-headers, MIT licence.

## Lifecycle and context (7)

- `sceGxmCreateContext`
- `sceGxmDestroyContext`
- `sceGxmDisplayQueueFinish`
- `sceGxmFinish`
- `sceGxmInitialize`
- `sceGxmPadHeartbeat`
- `sceGxmTerminate`

## Scenes, render targets, surfaces (9)

- `sceGxmBeginScene`
- `sceGxmColorSurfaceInit`
- `sceGxmCreateRenderTarget`
- `sceGxmDepthStencilSurfaceInit`
- `sceGxmDestroyRenderTarget`
- `sceGxmDisplayQueueAddEntry`
- `sceGxmEndScene`
- `sceGxmSyncObjectCreate`
- `sceGxmSyncObjectDestroy`

## Memory mapping (6)

- `sceGxmMapFragmentUsseMemory`
- `sceGxmMapMemory`
- `sceGxmMapVertexUsseMemory`
- `sceGxmUnmapFragmentUsseMemory`
- `sceGxmUnmapMemory`
- `sceGxmUnmapVertexUsseMemory`

## Shaders and programs (14)

- `sceGxmProgramGetParameter`
- `sceGxmProgramGetParameterCount`
- `sceGxmProgramParameterGetResourceIndex`
- `sceGxmSetFragmentProgram`
- `sceGxmSetVertexProgram`
- `sceGxmShaderPatcherCreate`
- `sceGxmShaderPatcherCreateFragmentProgram`
- `sceGxmShaderPatcherCreateVertexProgram`
- `sceGxmShaderPatcherDestroy`
- `sceGxmShaderPatcherGetProgramFromId`
- `sceGxmShaderPatcherRegisterProgram`
- `sceGxmShaderPatcherReleaseFragmentProgram`
- `sceGxmShaderPatcherReleaseVertexProgram`
- `sceGxmShaderPatcherUnregisterProgram`

## Draw and fixed-function state (16)

- `sceGxmDraw`
- `sceGxmReserveFragmentDefaultUniformBuffer`
- `sceGxmReserveVertexDefaultUniformBuffer`
- `sceGxmSetBackPolygonMode`
- `sceGxmSetCullMode`
- `sceGxmSetFragmentTexture`
- `sceGxmSetFrontDepthFunc`
- `sceGxmSetFrontDepthWriteEnable`
- `sceGxmSetFrontPointLineWidth`
- `sceGxmSetFrontPolygonMode`
- `sceGxmSetFrontStencilFunc`
- `sceGxmSetFrontStencilRef`
- `sceGxmSetUniformDataF`
- `sceGxmSetVertexStream`
- `sceGxmSetViewport`
- `sceGxmSetViewportEnable`

## Textures (15)

- `sceGxmTextureGetFormat`
- `sceGxmTextureGetHeight`
- `sceGxmTextureGetWidth`
- `sceGxmTextureInitCube`
- `sceGxmTextureInitCubeArbitrary`
- `sceGxmTextureInitLinear`
- `sceGxmTextureInitSwizzled`
- `sceGxmTextureInitSwizzledArbitrary`
- `sceGxmTextureSetMagFilter`
- `sceGxmTextureSetMinFilter`
- `sceGxmTextureSetMipFilter`
- `sceGxmTextureSetMipmapCount`
- `sceGxmTextureSetPalette`
- `sceGxmTextureSetUAddrMode`
- `sceGxmTextureSetVAddrMode`
