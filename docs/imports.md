# Functions and variables the game imports, by library

The import table of `app0_patched/eboot.bin.elf` (33 libraries, 295 functions, 4 variables), read with the `sce` crate
and resolved to names by NID. The table is our own measurement; the names come from the public NID database of
vitasdk/vita-headers (`db/360`, firmware 3.60, commit `c00157c2abd6dfa05c126e7f2f4efb29e8431ba6`, 2026-11-11), which is
MIT-licensed (notice at the end). `?` means the database has no name for that NID.

| Library | Library NID | Functions | Variables | Named |
|---|---|---|---|---|
| `SceRtcUser` | `0x6704D3C6` | 2 | 0 | 2 of 2 |
| `SceGxm` | `0xF76B66BD` | 67 | 0 | 67 of 67 |
| `SceTouch` | `0x3E4F4A81` | 4 | 0 | 4 of 4 |
| `SceNpManager` | `0xD8835093` | 9 | 0 | 9 of 9 |
| `SceAppUtil` | `0x48E01D74` | 10 | 0 | 10 of 10 |
| `SceCommonDialog` | `0xE537816C` | 19 | 0 | 19 of 19 |
| `SceAudio` | `0x438BB957` | 5 | 0 | 5 of 5 |
| `SceDisplayUser` | `0x4FAACD11` | 1 | 0 | 1 of 1 |
| `SceDisplay` | `0x5ED8F994` | 2 | 0 | 2 of 2 |
| `SceNgs` | `0xB01598D9` | 32 | 0 | 32 of 32 |
| `SceSysmodule` | `0x03FCF19D` | 3 | 0 | 3 of 3 |
| `SceCtrl` | `0xD197E3C7` | 2 | 0 | 2 of 2 |
| `ScePower` | `0x1082DA7F` | 1 | 0 | 1 of 1 |
| `SceNet` | `0x6BF8B2A2` | 3 | 0 | 3 of 3 |
| `SceNetCtl` | `0xC6083AE1` | 12 | 0 | 12 of 12 |
| `SceNpUtility` | `0x7B47D9CF` | 2 | 0 | 2 of 2 |
| `SceNpBasic` | `0x605BA760` | 5 | 0 | 5 of 5 |
| `SceNpTrophy` | `0x4332C10D` | 8 | 0 | 8 of 8 |
| `SceNetAdhocMatching` | `0x00962A4A` | 10 | 0 | 10 of 10 |
| `SceHttp` | `0xE8F15CDE` | 2 | 0 | 2 of 2 |
| `SceSsl` | `0xCAF5F2E9` | 2 | 0 | 2 of 2 |
| `SceAppMgrUser` | `0xA6605D6F` | 2 | 0 | 2 of 2 |
| `SceCoredump` | `0xA143A77F` | 1 | 0 | 1 of 1 |
| `SceCoredumpNounlink` | `0x2646E9D8` | 1 | 0 | 1 of 1 |
| `SceLibc` | `0xBE43BB07` | 33 | 3 | 36 of 36 |
| `SceLibm` | `0xCDAE3C7D` | 11 | 0 | 11 of 11 |
| `SceLibstdcxx` | `0xF7629240` | 4 | 1 | 5 of 5 |
| `SceLibKernel` | `0xCAE9ACE6` | 24 | 0 | 24 of 24 |
| `SceIofilemgr` | `0xF2FF276E` | 3 | 0 | 3 of 3 |
| `SceProcessmgr` | `0x2DD91812` | 1 | 0 | 1 of 1 |
| `SceSysmem` | `0x37FE725A` | 3 | 0 | 3 of 3 |
| `SceThreadmgr` | `0x859A24B1` | 10 | 0 | 10 of 10 |
| `SceThreadmgrCoredumpTime` | `0x5E8D0E22` | 1 | 0 | 1 of 1 |

Named: **299 of 299**.

## `SceRtcUser`

Library NID `0x6704D3C6`.

| # | NID | Name |
|---|---|---|
| 0 | `0x0572EDDC` | `sceRtcGetCurrentClockLocalTime` |
| 1 | `0x23F79274` | `sceRtcGetCurrentTick` |

## `SceGxm`

Library NID `0xF76B66BD`.

| # | NID | Name |
|---|---|---|
| 0 | `0x008402C6` | `sceGxmMapFragmentUsseMemory` |
| 1 | `0x05032658` | `sceGxmShaderPatcherCreate` |
| 2 | `0x06752183` | `sceGxmSetFrontPointLineWidth` |
| 3 | `0x06FF9151` | `sceGxmProgramGetParameter` |
| 4 | `0x0733D8AE` | `sceGxmFinish` |
| 5 | `0x099134F5` | `sceGxmUnmapVertexUsseMemory` |
| 6 | `0x0B94C50A` | `sceGxmDestroyRenderTarget` |
| 7 | `0x11DC8DC9` | `sceGxmTextureInitCube` |
| 8 | `0x126A3EB3` | `sceGxmTextureGetWidth` |
| 9 | `0x126CDAA3` | `sceGxmTextureSetVAddrMode` |
| 10 | `0x14BD831F` | `sceGxmSetFrontDepthFunc` |
| 11 | `0x1CA9FE0B` | `sceGxmTextureSetMipFilter` |
| 12 | `0x207AF96B` | `sceGxmCreateRenderTarget` |
| 13 | `0x29C34DF5` | `sceGxmSetFragmentTexture` |
| 14 | `0x2B528462` | `sceGxmShaderPatcherRegisterProgram` |
| 15 | `0x31FF8ABD` | `sceGxmSetVertexProgram` |
| 16 | `0x3D25FCE9` | `sceGxmPadHeartbeat` |
| 17 | `0x3EB3380B` | `sceGxmSetViewport` |
| 18 | `0x416764E3` | `sceGxmTextureSetMinFilter` |
| 19 | `0x4281763E` | `sceGxmTextureSetUAddrMode` |
| 20 | `0x4811AECB` | `sceGxmTextureInitLinear` |
| 21 | `0x4ED2E49D` | `sceGxmShaderPatcherCreateFragmentProgram` |
| 22 | `0x5420A086` | `sceGxmTextureGetHeight` |
| 23 | `0x5C79D59A` | `sceGxmProgramParameterGetResourceIndex` |
| 24 | `0x5DBFBA2C` | `sceGxmTextureInitSwizzledArbitrary` |
| 25 | `0x65DD0C84` | `sceGxmSetUniformDataF` |
| 26 | `0x6A6013E1` | `sceGxmSyncObjectCreate` |
| 27 | `0x7B1FABB6` | `sceGxmReserveFragmentDefaultUniformBuffer` |
| 28 | `0x80CCEDBB` | `sceGxmUnmapFragmentUsseMemory` |
| 29 | `0x814F61EB` | `sceGxmSetViewportEnable` |
| 30 | `0x828C68E8` | `sceGxmUnmapMemory` |
| 31 | `0x8734FF4E` | `sceGxmBeginScene` |
| 32 | `0x889AE88C` | `sceGxmSyncObjectDestroy` |
| 33 | `0x895DF2E9` | `sceGxmSetVertexStream` |
| 34 | `0x8FA6FE44` | `sceGxmSetFrontStencilRef` |
| 35 | `0x97118913` | `sceGxmReserveVertexDefaultUniformBuffer` |
| 36 | `0xA949A803` | `sceGxmShaderPatcherGetProgramFromId` |
| 37 | `0xAC1FF2DA` | `sceGxmShaderPatcherReleaseVertexProgram` |
| 38 | `0xAD2F48D9` | `sceGxmSetFragmentProgram` |
| 39 | `0xB0F1E4EC` | `sceGxmInitialize` |
| 40 | `0xB627DE66` | `sceGxmTerminate` |
| 41 | `0xB7BBA6D5` | `sceGxmShaderPatcherCreateVertexProgram` |
| 42 | `0xB8645A9A` | `sceGxmSetFrontStencilFunc` |
| 43 | `0xB98C5B0D` | `sceGxmDisplayQueueFinish` |
| 44 | `0xBC059AFC` | `sceGxmDraw` |
| 45 | `0xBE2743D1` | `sceGxmShaderPatcherReleaseFragmentProgram` |
| 46 | `0xC61E34FC` | `sceGxmMapMemory` |
| 47 | `0xCA9D41D1` | `sceGxmDepthStencilSurfaceInit` |
| 48 | `0xD2DC4643` | `sceGxmTextureSetMipmapCount` |
| 49 | `0xD572D547` | `sceGxmTextureInitSwizzled` |
| 50 | `0xD5D5FCCD` | `sceGxmProgramGetParameterCount` |
| 51 | `0xDD6AABFA` | `sceGxmTextureSetPalette` |
| 52 | `0xE1CA72AE` | `sceGxmSetCullMode` |
| 53 | `0xE3DF5E3B` | `sceGxmTextureInitCubeArbitrary` |
| 54 | `0xE84CE5B4` | `sceGxmCreateContext` |
| 55 | `0xE868D2B3` | `sceGxmTextureGetFormat` |
| 56 | `0xEAA5B100` | `sceGxmShaderPatcherDestroy` |
| 57 | `0xEC5C26B5` | `sceGxmDisplayQueueAddEntry` |
| 58 | `0xED0F6E25` | `sceGxmColorSurfaceInit` |
| 59 | `0xEDDC5FB2` | `sceGxmDestroyContext` |
| 60 | `0xF103AF8A` | `sceGxmShaderPatcherUnregisterProgram` |
| 61 | `0xF32CBF34` | `sceGxmSetFrontDepthWriteEnable` |
| 62 | `0xF66EC6FE` | `sceGxmSetBackPolygonMode` |
| 63 | `0xFA437510` | `sceGxmMapVertexUsseMemory` |
| 64 | `0xFA695FD7` | `sceGxmTextureSetMagFilter` |
| 65 | `0xFD93209D` | `sceGxmSetFrontPolygonMode` |
| 66 | `0xFE300E2F` | `sceGxmEndScene` |

## `SceTouch`

Library NID `0x3E4F4A81`.

| # | NID | Name |
|---|---|---|
| 0 | `0x10A2CA25` | `sceTouchGetPanelInfo` |
| 1 | `0x169A1D58` | `sceTouchRead` |
| 2 | `0x1B9C5D14` | `sceTouchSetSamplingState` |
| 3 | `0xB18370C2` | `sceTouchEnableTouchForce` |

## `SceNpManager`

Library NID `0xD8835093`.

| # | NID | Name |
|---|---|---|
| 0 | `0x04D9F484` | `sceNpInit` |
| 1 | `0x19E40AE1` | `sceNpTerm` |
| 2 | `0x3C94B4B4` | `sceNpManagerGetNpId` |
| 3 | `0x44239C35` | `sceNpRegisterServiceStateCallback` |
| 4 | `0x54060DF6` | `sceNpGetServiceState` |
| 5 | `0x60C575B1` | `sceNpManagerGetChatRestrictionFlag` |
| 6 | `0xAF0073B2` | `sceNpManagerGetContentRatingFlag` |
| 7 | `0xD9E6E56C` | `sceNpUnregisterServiceStateCallback` |
| 8 | `0xFE835967` | `sceNpManagerGetAccountRegion` |

## `SceAppUtil`

Library NID `0x48E01D74`.

| # | NID | Name |
|---|---|---|
| 0 | `0x2DB7BE3B` | `sceAppUtilDrmOpen` |
| 1 | `0x5DFB9CA0` | `sceAppUtilSystemParamGetInt` |
| 2 | `0x607647BA` | `sceAppUtilSaveDataDataSave` |
| 3 | `0x6A140498` | `sceAppUtilDrmClose` |
| 4 | `0x85FA94EE` | `sceAppUtilStoreBrowse` |
| 5 | `0x93F0D89F` | `sceAppUtilSaveDataSlotGetParam` |
| 6 | `0xB220B00B` | `sceAppUtilShutdown` |
| 7 | `0xD1C6AB8E` | `sceAppUtilSaveDataDataRemove` |
| 8 | `0xDAFFE671` | `sceAppUtilInit` |
| 9 | `0xEE0DBED9` | `sceAppUtilReceiveAppEvent` |

## `SceCommonDialog`

Library NID `0xE537816C`.

| # | NID | Name |
|---|---|---|
| 0 | `0x19192C8B` | `sceSaveDataDialogContinue` |
| 1 | `0x2192A10A` | `sceSaveDataDialogTerm` |
| 2 | `0x6C49924B` | `sceSaveDataDialogFinish` |
| 3 | `0x6E258046` | `sceSaveDataDialogGetStatus` |
| 4 | `0x755FF270` | `sceMsgDialogInit` |
| 5 | `0x8027292A` | `sceNetCheckDialogGetStatus` |
| 6 | `0x81ACF695` | `sceMsgDialogTerm` |
| 7 | `0x8BE51C15` | `sceNetCheckDialogTerm` |
| 8 | `0x90530F2F` | `sceCommonDialogUpdate` |
| 9 | `0x9E2C02C9` | `sceNpTrophySetupDialogInit` |
| 10 | `0xA38A4A0D` | `sceNetCheckDialogInit` |
| 11 | `0xA81082DD` | `sceNpTrophySetupDialogTerm` |
| 12 | `0xB05FCE9E` | `sceNetCheckDialogGetResult` |
| 13 | `0xBA0542CA` | `sceSaveDataDialogGetSubStatus` |
| 14 | `0xBB3BFC89` | `sceMsgDialogGetResult` |
| 15 | `0xBECD35C8` | `sceCommonDialogSetConfigParam` |
| 16 | `0xBF5248FA` | `sceSaveDataDialogInit` |
| 17 | `0xC3A59547` | `sceNpTrophySetupDialogGetStatus` |
| 18 | `0xE37069D5` | `sceNpTrophySetupDialogGetResult` |

## `SceAudio`

Library NID `0x438BB957`.

| # | NID | Name |
|---|---|---|
| 0 | `0x02DB3F5F` | `sceAudioOutOutput` |
| 1 | `0x12FB1767` | `sceAudioOutGetAdopt` |
| 2 | `0x5BC341E4` | `sceAudioOutOpenPort` |
| 3 | `0x64167F11` | `sceAudioOutSetVolume` |
| 4 | `0x69E2E6B5` | `sceAudioOutReleasePort` |

## `SceDisplayUser`

Library NID `0x4FAACD11`.

| # | NID | Name |
|---|---|---|
| 0 | `0x7A410B64` | `sceDisplaySetFrameBuf` |

## `SceDisplay`

Library NID `0x5ED8F994`.

| # | NID | Name |
|---|---|---|
| 0 | `0x5795E898` | `sceDisplayWaitVblankStart` |
| 1 | `0x78B41B92` | `sceDisplayWaitVblankStartCB` |

## `SceNgs`

Library NID `0xB01598D9`.

| # | NID | Name |
|---|---|---|
| 0 | `0x0A92E4EC` | `sceNgsRackInit` |
| 1 | `0x0E291AAD` | `sceNgsVoiceKill` |
| 2 | `0x14EF65A0` | `sceNgsVoiceDefGetAtrac9Voice` |
| 3 | `0x24E909A8` | `sceNgsVoiceSetModuleCallback` |
| 4 | `0x3D46D8A7` | `sceNgsVoiceUnlockParams` |
| 5 | `0x477318C0` | `sceNgsRackGetRequiredMemorySize` |
| 6 | `0x4A25BEBC` | `sceNgsSystemRelease` |
| 7 | `0x4CBE08F3` | `sceNgsVoiceGetParamsOutOfRange` |
| 8 | `0x4D705E3E` | `sceNgsVoiceDefGetDelayBuss` |
| 9 | `0x54CFB981` | `sceNgsVoiceResume` |
| 10 | `0x5551410D` | `sceNgsVoiceGetInfo` |
| 11 | `0x5C71FE09` | `sceNgsModuleGetNumPresets` |
| 12 | `0x684F080C` | `sceNgsSystemUpdate` |
| 13 | `0x6CE8B36F` | `sceNgsSystemGetRequiredMemorySize` |
| 14 | `0x79A121D1` | `sceNgsVoiceDefGetMasterBuss` |
| 15 | `0x98703DBC` | `sceNgsPatchGetInfo` |
| 16 | `0x9AB87E71` | `sceNgsVoiceBypassModule` |
| 17 | `0x9DCF50F5` | `sceNgsVoiceDefGetReverbBuss` |
| 18 | `0xA0F5402D` | `sceNgsVoicePatchSetVolumesMatrix` |
| 19 | `0xAAD90DEB` | `sceNgsVoiceDefGetDistortionBuss` |
| 20 | `0xAB6BEF8F` | `sceNgsVoiceLockParams` |
| 21 | `0xBB13373D` | `sceNgsVoiceKeyOff` |
| 22 | `0xC58298A7` | `sceNgsModuleGetPreset` |
| 23 | `0xC9B8C0B4` | `sceNgsVoiceGetStateData` |
| 24 | `0xD0C9AE5A` | `sceNgsPatchRemoveRouting` |
| 25 | `0xD668B49C` | `sceNgsPatchCreateRouting` |
| 26 | `0xD7786E99` | `sceNgsVoicePause` |
| 27 | `0xDD5CA10B` | `sceNgsRackRelease` |
| 28 | `0xE9B572B7` | `sceNgsVoiceDefGetTemplate1` |
| 29 | `0xED14CF4A` | `sceNgsSystemInit` |
| 30 | `0xFA0A0F34` | `sceNgsVoicePlay` |
| 31 | `0xFE1A98E9` | `sceNgsRackGetVoiceHandle` |

## `SceSysmodule`

Library NID `0x03FCF19D`.

| # | NID | Name |
|---|---|---|
| 0 | `0x31D87805` | `sceSysmoduleUnloadModule` |
| 1 | `0x53099B7A` | `sceSysmoduleIsLoaded` |
| 2 | `0x79A0160A` | `sceSysmoduleLoadModule` |

## `SceCtrl`

Library NID `0xD197E3C7`.

| # | NID | Name |
|---|---|---|
| 0 | `0x67E7AB83` | `sceCtrlReadBufferPositive` |
| 1 | `0xA497B150` | `sceCtrlSetSamplingMode` |

## `ScePower`

Library NID `0x1082DA7F`.

| # | NID | Name |
|---|---|---|
| 0 | `0x3CE187B6` | `scePowerSetConfigurationMode` |

## `SceNet`

Library NID `0x6BF8B2A2`.

| # | NID | Name |
|---|---|---|
| 0 | `0x98839B74` | `sceNetInetNtop` |
| 1 | `0xEA3CC286` | `sceNetTerm` |
| 2 | `0xEB03E265` | `sceNetInit` |

## `SceNetCtl`

Library NID `0xC6083AE1`.

| # | NID | Name |
|---|---|---|
| 0 | `0x0961A561` | `sceNetCtlAdhocGetState` |
| 1 | `0x495CA1DB` | `sceNetCtlInit` |
| 2 | `0x6D26AC68` | `sceNetCtlInetGetState` |
| 3 | `0x7118C99D` | `sceNetCtlAdhocGetInAddr` |
| 4 | `0xA4471E10` | `sceNetCtlAdhocUnregisterCallback` |
| 5 | `0xB26D07F3` | `sceNetCtlInetGetInfo` |
| 6 | `0xCD188648` | `sceNetCtlTerm` |
| 7 | `0xD0C3BF3F` | `sceNetCtlInetUnregisterCallback` |
| 8 | `0xDFFC3ED4` | `sceNetCtlCheckCallback` |
| 9 | `0xEAEE6185` | `sceNetCtlInetRegisterCallback` |
| 10 | `0xED43B79A` | `sceNetCtlAdhocDisconnect` |
| 11 | `0xFFA9D594` | `sceNetCtlAdhocRegisterCallback` |

## `SceNpUtility`

Library NID `0x7B47D9CF`.

| # | NID | Name |
|---|---|---|
| 0 | `0x0158B61B` | `sceNpLookupTerm` |
| 1 | `0x9246A673` | `sceNpLookupInit` |

## `SceNpBasic`

Library NID `0x605BA760`.

| # | NID | Name |
|---|---|---|
| 0 | `0x050AE072` | `sceNpBasicUnregisterHandler` |
| 1 | `0x20146AEC` | `sceNpBasicCheckCallback` |
| 2 | `0x26E6E048` | `sceNpBasicRegisterHandler` |
| 3 | `0x389BCB3B` | `sceNpBasicTerm` |
| 4 | `0xEFB91A99` | `sceNpBasicInit` |

## `SceNpTrophy`

Library NID `0x4332C10D`.

| # | NID | Name |
|---|---|---|
| 0 | `0x34516838` | `sceNpTrophyInit` |
| 1 | `0x4EBC6977` | `sceNpTrophyCreateHandle` |
| 2 | `0x56F5CBA5` | `sceNpTrophyDestroyContext` |
| 3 | `0xB397AA24` | `sceNpTrophyUnlockTrophy` |
| 4 | `0xBFE0F28F` | `sceNpTrophyTerm` |
| 5 | `0xC49FD33F` | `sceNpTrophyCreateContext` |
| 6 | `0xC8D2A4DE` | `sceNpTrophyGetTrophyUnlockState` |
| 7 | `0xFF142071` | `sceNpTrophyDestroyHandle` |

## `SceNetAdhocMatching`

Library NID `0x00962A4A`.

| # | NID | Name |
|---|---|---|
| 0 | `0x04FF010C` | `sceNetAdhocMatchingCancelTarget` |
| 1 | `0x63ABB632` | `sceNetAdhocMatchingStop` |
| 2 | `0x659D4B04` | `sceNetAdhocMatchingSetHelloOpt` |
| 3 | `0x6E195CD1` | `sceNetAdhocMatchingTerm` |
| 4 | `0x7BAD7EA2` | `sceNetAdhocMatchingCreate` |
| 5 | `0x7BCDD889` | `sceNetAdhocMatchingDelete` |
| 6 | `0x83C0E435` | `sceNetAdhocMatchingSendData` |
| 7 | `0x8E0E0EAE` | `sceNetAdhocMatchingInit` |
| 8 | `0x9A6B1D0F` | `sceNetAdhocMatchingSelectTarget` |
| 9 | `0xF13E17BE` | `sceNetAdhocMatchingStart` |

## `SceHttp`

Library NID `0xE8F15CDE`.

| # | NID | Name |
|---|---|---|
| 0 | `0x214926D9` | `sceHttpInit` |
| 1 | `0xC9076666` | `sceHttpTerm` |

## `SceSsl`

Library NID `0xCAF5F2E9`.

| # | NID | Name |
|---|---|---|
| 0 | `0x03CE6E3A` | `sceSslTerm` |
| 1 | `0x3C733316` | `sceSslInit` |

## `SceAppMgrUser`

Library NID `0xA6605D6F`.

| # | NID | Name |
|---|---|---|
| 0 | `0x10B5765F` | `sceAppMgrReceiveSystemEvent` |
| 1 | `0x5E86319A` | `_sceAppMgrGetAppState` |

## `SceCoredump`

Library NID `0xA143A77F`.

| # | NID | Name |
|---|---|---|
| 0 | `0x031DC61E` | `sceCoredumpRegisterCoredumpHandler` |

## `SceCoredumpNounlink`

Library NID `0x2646E9D8`.

| # | NID | Name |
|---|---|---|
| 0 | `0xDF335DCF` | `sceCoredumpWriteUserData` |

## `SceLibc`

Library NID `0xBE43BB07`.

| # | NID | Name |
|---|---|---|
| 0 | `0x0D5200CB` | `strstr` |
| 1 | `0x1434FA46` | `strcat` |
| 2 | `0x184C4B07` | `strcasecmp` |
| 3 | `0x1B58FA3B` | `strcmp` |
| 4 | `0x20FE0FFF` | `abort` |
| 5 | `0x2F3E5B16` | `memchr` |
| 6 | `0x33B83B70` | `__cxa_atexit` |
| 7 | `0x4ED1056F` | `__cxa_guard_release` |
| 8 | `0x54F87EAC` | `_sceLdTlsRegisterModuleInfo` |
| 9 | `0x6DC1F0D8` | `memset` |
| 10 | `0x7205BFDB` | `memcpy` |
| 11 | `0x7449B359` | `sprintf` |
| 12 | `0x7747F6D7` | `memcmp` |
| 13 | `0x826BBBAF` | `exit` |
| 14 | `0x85B924B7` | `strcpy` |
| 15 | `0x8AECC873` | `strlen` |
| 16 | `0x8E5A06C5` | `abs` |
| 17 | `0x9A004680` | `printf` |
| 18 | `0x9F87712D` | `strncpy` |
| 19 | `0xA1BFF606` | `snprintf` |
| 20 | `0xA7CBE4A6` | `qsort` |
| 21 | `0xAF5C218D` | `memmove` |
| 22 | `0xBF94193B` | `_Stod` |
| 23 | `0xBFE02B3A` | `__cxa_set_dso_handle_main` |
| 24 | `0xC0883865` | `rand` |
| 25 | `0xD0310E31` | `__cxa_guard_acquire` |
| 26 | `0xE0C79764` | `fprintf` |
| 27 | `0xE4299DCB` | `strncmp` |
| 28 | `0xE71C5CDE` | `_Stoul` |
| 29 | `0xEC585241` | `sscanf` |
| 30 | `0xEDC939E1` | `__aeabi_atexit` |
| 31 | `0xFBA69BC2` | `strncat` |
| 32 | `0xFE83F2E4` | `vsnprintf` |
| var 0 | `0x36878958` | `_Touptab` |
| var 1 | `0xD662E07C` | `_Tolotab` |
| var 2 | `0xDDF9BB09` | `_Stderr` |

## `SceLibm`

Library NID `0xCDAE3C7D`.

| # | NID | Name |
|---|---|---|
| 0 | `0x1CD8F88E` | `fmodf` |
| 1 | `0x27EAB8C1` | `acosf` |
| 2 | `0x4E09DD53` | `atan2f` |
| 3 | `0x56473BC7` | `expf` |
| 4 | `0x67E99979` | `_Log` |
| 5 | `0x6DEA815A` | `powf` |
| 6 | `0x75348906` | `fabsf` |
| 7 | `0x798587E4` | `fmod` |
| 8 | `0x93FC85ED` | `_FSinx` |
| 9 | `0xBA3F6937` | `sqrtf` |
| 10 | `0xD5BD8D5C` | `_FLog` |

## `SceLibstdcxx`

Library NID `0xF7629240`.

| # | NID | Name |
|---|---|---|
| 0 | `0x0AE71DC3` | `_ZnwjRKSt9nothrow_t` |
| 1 | `0x0FC144B2` | `_ZSt11_Xbad_allocv` |
| 2 | `0x2F6A7265` | `_ZSt14_Xlength_errorPKc` |
| 3 | `0x553E56BD` | `_ZSt14_Xout_of_rangePKc` |
| var 0 | `0xBFEF56B5` | `_ZSt7nothrow` |

## `SceLibKernel`

Library NID `0xCAE9ACE6`.

| # | NID | Name |
|---|---|---|
| 0 | `0x0FB972F9` | `sceKernelGetThreadId` |
| 1 | `0x120AFC8C` | `sceKernelUnlockLwMutex2` |
| 2 | `0x1D8D7945` | `sceKernelLockMutex` |
| 3 | `0x1FBB0FE1` | `sceKernelPollEventFlag` |
| 4 | `0x244E76D2` | `sceKernelDeleteLwMutex` |
| 5 | `0x3148C6B6` | `sceKernelLockLwMutexCB` |
| 6 | `0x4373B548` | `__sce_aeabi_idiv0` |
| 7 | `0x52315AD7` | `sceIoPread` |
| 8 | `0x632980D7` | `sceClibMemset` |
| 9 | `0x6C60AC61` | `sceIoOpen` |
| 10 | `0x8516D040` | `sceKernelCreateEventFlag` |
| 11 | `0x8C57AC2A` | `sceKernelGetThreadCpuAffinityMask2` |
| 12 | `0x99BA173E` | `sceIoLseek` |
| 13 | `0xB110C123` | `sceKernelGetProcessTimeWide` |
| 14 | `0xBCA5B623` | `sceIoGetstat` |
| 15 | `0xC54941ED` | `sceKernelWaitThreadEndCB` |
| 16 | `0xC5C11EE7` | `sceKernelCreateThread` |
| 17 | `0xDA6EC8EF` | `sceKernelCreateLwMutex` |
| 18 | `0xDDB395A9` | `sceKernelWaitThreadEnd` |
| 19 | `0xE20ED0F3` | `sceIoRemove` |
| 20 | `0xE737B1DF` | `sceKernelWaitEventFlagCB` |
| 21 | `0xED53334A` | `sceKernelCreateMutex` |
| 22 | `0xF08DE149` | `sceKernelStartThread` |
| 23 | `0xFB235848` | `__sce_aeabi_ldiv0` |

## `SceIofilemgr`

Library NID `0xF2FF276E`.

| # | NID | Name |
|---|---|---|
| 0 | `0x34EFD876` | `sceIoWrite` |
| 1 | `0xC70B8886` | `sceIoClose` |
| 2 | `0xFDB32293` | `sceIoRead` |

## `SceProcessmgr`

Library NID `0x2DD91812`.

| # | NID | Name |
|---|---|---|
| 0 | `0x2252890C` | `sceKernelPowerTick` |

## `SceSysmem`

Library NID `0x37FE725A`.

| # | NID | Name |
|---|---|---|
| 0 | `0xA91E15EE` | `sceKernelFreeMemBlock` |
| 1 | `0xB8EF5818` | `sceKernelGetMemBlockBase` |
| 2 | `0xB9D5EBDE` | `sceKernelAllocMemBlock` |

## `SceThreadmgr`

Library NID `0x859A24B1`.

| # | NID | Name |
|---|---|---|
| 0 | `0x15129174` | `sceKernelChangeThreadCpuAffinityMask` |
| 1 | `0x1A372EC8` | `sceKernelUnlockMutex` |
| 2 | `0x1BBDE3D9` | `sceKernelDeleteThread` |
| 3 | `0x4B675D05` | `sceKernelDelayThread` |
| 4 | `0x4CB87CA7` | `sceKernelClearEventFlag` |
| 5 | `0x5840162C` | `sceKernelDeleteEventFlag` |
| 6 | `0x9C0180E1` | `sceKernelDelayThreadCB` |
| 7 | `0xBD0139F2` | `sceKernelChangeThreadPriority` |
| 8 | `0xCB78710D` | `sceKernelDeleteMutex` |
| 9 | `0xEC94DFF7` | `sceKernelSetEventFlag` |

## `SceThreadmgrCoredumpTime`

Library NID `0x5E8D0E22`.

| # | NID | Name |
|---|---|---|
| 0 | `0x0C8A38E1` | `sceKernelExitThread` |

## Licence of the names

The names above are reproduced from vitasdk/vita-headers (`db/360`), under this licence:

> Copyright 2017 vitasdk
> 
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
> 
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
> 
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
