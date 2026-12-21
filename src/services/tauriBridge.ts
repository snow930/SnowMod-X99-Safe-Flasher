import type {
  ArtifactView,
  BiosLogoInfo,
  BiosModifyResult,
  BiosRomInfo,
  BiosSetupInfo,
  FlasherSnapshot,
  GateError,
  GithubMirrorInfo,
  GuardActionResult,
  LatestReleaseInfo,
  Manifest,
  MicrocodeStatus,
  MirrorProbeResult,
  OperationProgress,
  RuntimeEnvStatus,
  SetupEditRequest,
  SystemGuardStatus,
  TurboSampleResult,
  VariantDownloadProgress,
} from '../types/session';

interface TauriGlobal {
  core?: {
    invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
  };
  event?: {
    listen: <T>(
      event: string,
      handler: (event: { payload: T }) => void
    ) => Promise<() => void>;
  };
}

function getTauriInvoke() {
  const w = window as unknown as { __TAURI__?: TauriGlobal };
  return w.__TAURI__?.core?.invoke ?? null;
}

export function isNativeTauriRuntime(): boolean {
  return getTauriInvoke() !== null;
}

function requireInvoke() {
  const invoke = getTauriInvoke();
  if (!invoke) throw { code: 'not_tauri', message: '此功能需要在 SnowMod 助手的 Tauri 桌面应用中运行' } as GateError;
  return invoke;
}

export async function invokeGetSnapshot(): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('get_snapshot');
}

export async function invokeProbeHardware(): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('probe_hardware');
}

export async function invokeInspectRomFile(path: string): Promise<ArtifactView> {
  return requireInvoke()<ArtifactView>('inspect_rom_file', { path });
}

export async function invokeBindArtifact(path: string): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('bind_artifact', { path });
}

export async function invokePickFirmwareFile(): Promise<string | null> {
  return requireInvoke()<string | null>('pick_firmware_file');
}

export async function invokeSetFlashMode(mode: 'BIOS_ONLY' | 'FULL'): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('set_flash_mode', { mode });
}

export async function invokeSetFidOverride(acknowledged: boolean): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('set_fid_override', { acknowledged });
}

export async function invokeBackupOriginalBios(generateRestoreBat: boolean): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('backup_original_bios', { generateRestoreBat });
}

export async function invokeArmFlash(typedFid: string, powerConfirmed: boolean): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('arm_flash', { typedFid, powerConfirmed });
}

export async function invokeExecuteGuardedFlash(): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('execute_guarded_flash');
}

export async function invokeResetSession(): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('reset_session');
}

export async function invokeCheckRuntimeEnv(): Promise<RuntimeEnvStatus> {
  return requireInvoke()<RuntimeEnvStatus>('check_runtime_env');
}

export async function invokeRelaunchAsAdmin(): Promise<void> {
  return requireInvoke()<void>('relaunch_as_admin');
}

export async function invokeGetSystemGuardStatus(): Promise<SystemGuardStatus> {
  return requireInvoke()<SystemGuardStatus>('get_system_guard_status');
}

export async function invokeDisableVbsTemporarily(): Promise<GuardActionResult> {
  return requireInvoke()<GuardActionResult>('disable_vbs_temporarily');
}

export async function invokeRestoreVbsFromSnapshot(): Promise<GuardActionResult> {
  return requireInvoke()<GuardActionResult>('restore_vbs_from_snapshot');
}

export async function invokeCleanupPmxdrvService(): Promise<GuardActionResult> {
  return requireInvoke()<GuardActionResult>('cleanup_pmxdrv_service');
}

export async function invokeRebootWindowsNow(): Promise<void> {
  return requireInvoke()<void>('reboot_windows_now');
}

export async function invokeToggleWin11Mcupdate(disable: boolean): Promise<string> {
  return requireInvoke()<string>('toggle_win11_mcupdate', { disable });
}

export async function invokeGetMicrocodeStatus(): Promise<MicrocodeStatus> {
  return requireInvoke()<MicrocodeStatus>('get_microcode_status');
}

export async function invokeSetMicrocodeBypass(
  action: 'enable' | 'restore' | 'repair'
): Promise<MicrocodeStatus> {
  return requireInvoke()<MicrocodeStatus>('set_microcode_bypass', { action });
}

export async function invokeSampleAllCoreTurbo(): Promise<TurboSampleResult> {
  return requireInvoke()<TurboSampleResult>('sample_all_core_turbo');
}

export function asGateError(err: unknown): GateError {
  if (err && typeof err === 'object' && 'message' in err) {
    const e = err as Partial<GateError> & { message: string };
    return { code: e.code ?? 'unknown', message: e.message, detail: e.detail ?? null };
  }
  return { code: 'unknown', message: String(err) };
}

export async function invokeGetManifest(): Promise<Manifest> {
  return requireInvoke()<Manifest>('get_manifest');
}

export async function invokeRefreshManifest(url: string, mirrorId?: string): Promise<Manifest> {
  return requireInvoke()<Manifest>('refresh_manifest', { url, mirrorId: mirrorId ?? null });
}

export async function invokeDownloadVariant(
  boardId: string,
  variantName: string,
  mirrorId?: string
): Promise<FlasherSnapshot> {
  return requireInvoke()<FlasherSnapshot>('download_manifest_variant', {
    boardId,
    variantName,
    mirrorId: mirrorId ?? null,
  });
}

export async function invokeGetGithubMirrors(): Promise<GithubMirrorInfo[]> {
  return requireInvoke()<GithubMirrorInfo[]>('get_github_mirrors');
}

export async function invokeProbeGithubMirrors(url: string): Promise<MirrorProbeResult[]> {
  return requireInvoke()<MirrorProbeResult[]>('probe_github_mirrors', { url });
}

export async function invokeOpenExternalUrl(url: string): Promise<void> {
  return requireInvoke()<void>('open_external_url', { url });
}

export async function invokeOpenDownloadDirectory(): Promise<string> {
  return requireInvoke()<string>('open_download_directory');
}

export async function invokeOpenBackupDirectory(): Promise<string> {
  return requireInvoke()<string>('open_backup_directory');
}

export async function invokeExportDiagnosticReport(): Promise<string | null> {
  return requireInvoke()<string | null>('export_diagnostic_report');
}

export async function invokeCheckLatestRelease(): Promise<LatestReleaseInfo | null> {
  return requireInvoke()<LatestReleaseInfo | null>('check_latest_release');
}

export async function listenVariantDownloadProgress(
  handler: (progress: VariantDownloadProgress) => void
): Promise<() => void> {
  const w = window as unknown as { __TAURI__?: TauriGlobal };
  const listen = w.__TAURI__?.event?.listen;
  if (!listen) return () => {};
  return listen<VariantDownloadProgress>('variant-download-progress', (event) => handler(event.payload));
}

/** 订阅后端所有耗时操作的实时进度（operation-progress 事件，约 100ms 一次）。 */
export async function listenOperationProgress(
  handler: (progress: OperationProgress) => void
): Promise<() => void> {
  const w = window as unknown as { __TAURI__?: TauriGlobal };
  const listen = w.__TAURI__?.event?.listen;
  if (!listen) return () => {};
  return listen<OperationProgress>('operation-progress', (event) => handler(event.payload));
}

export async function listenFlashCloseBlocked(
  handler: (message: string) => void
): Promise<() => void> {
  const w = window as unknown as { __TAURI__?: TauriGlobal };
  const listen = w.__TAURI__?.event?.listen;
  if (!listen) return () => {};
  return listen<string>('flash-close-blocked', (event) => handler(event.payload));
}

export async function invokePickImageFile(): Promise<string | null> {
  return requireInvoke()<string | null>('pick_image_file');
}

export async function invokeReadImageDataUrl(path: string): Promise<string> {
  return requireInvoke()<string>('read_image_data_url', { path });
}

export async function invokePickSaveRomFile(defaultName: string): Promise<string | null> {
  return requireInvoke()<string | null>('pick_save_rom_file', { defaultName });
}

export async function invokePickSaveImageFile(defaultName: string): Promise<string | null> {
  return requireInvoke()<string | null>('pick_save_image_file', { defaultName });
}

export async function invokePickAndReadTextFile(title: string): Promise<string | null> {
  return requireInvoke()<string | null>('pick_and_read_text_file', { title });
}

export async function invokeSaveTextFileViaDialog(
  defaultName: string,
  title: string,
  content: string,
  avoidPath?: string | null
): Promise<string | null> {
  return requireInvoke()<string | null>('save_text_file_via_dialog', {
    defaultName,
    title,
    content,
    avoidPath: avoidPath ?? null,
  });
}

export async function invokeInspectBiosRomDetail(path: string): Promise<BiosRomInfo> {
  return requireInvoke()<BiosRomInfo>('inspect_bios_rom_detail', { path });
}

export async function invokeInspectBiosLogo(path: string): Promise<BiosLogoInfo> {
  return requireInvoke()<BiosLogoInfo>('inspect_bios_logo', { path });
}

export async function invokeExportBiosLogo(
  romPath: string,
  outputPath: string
): Promise<BiosModifyResult> {
  return requireInvoke()<BiosModifyResult>('export_bios_logo', { romPath, outputPath });
}

export async function invokeReplaceBiosLogo(
  romPath: string,
  outputPath: string,
  payloadKind: string,
  payloadBase64: string
): Promise<BiosModifyResult> {
  return requireInvoke()<BiosModifyResult>('replace_bios_logo', {
    romPath,
    outputPath,
    payloadKind,
    payloadBase64,
  });
}

export async function invokeInspectBiosSetup(path: string): Promise<BiosSetupInfo> {
  return requireInvoke()<BiosSetupInfo>('inspect_bios_setup', { path });
}

export async function invokeApplyBiosSetupEdits(
  romPath: string,
  outputPath: string,
  edits: SetupEditRequest[]
): Promise<BiosModifyResult> {
  return requireInvoke()<BiosModifyResult>('apply_bios_setup_edits', {
    romPath,
    outputPath,
    edits,
  });
}
