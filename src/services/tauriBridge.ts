export interface NativeRuntimeEnv {
  cwd: string;
  fptw64Found: boolean;
  fptw64Path: string;
  fptw64Sha256: string | null;
  bakDirExists: boolean;
  mcupdateDllActive: boolean;
  mcupdateBackupExists: boolean;
}

export interface NativeProbeResult {
  vendor: string;
  boardModel: string;
  biosVersion: string;
  biosDate: string;
  cpuModel: string;
  socketCount: number;
  topology: 'SINGLE_SOCKET' | 'DUAL_SOCKET';
  memorySummary: string;
  windowsVersion: string;
  spiChip: string;
  meVersion: string;
  meStatus: 'UNLOCKED' | 'FD_LOCKED' | 'DISABLED_HAP';
  fid: string | null;
  fidOffsetHex: string | null;
  mcupdateDllActive: boolean;
  rawFptOutput: string;
}

export interface NativeBackupResult {
  filePath: string;
  fileSizeBytes: number;
  dumpAHash: string;
  dumpBHash: string;
  hashesMatch: boolean;
  blankCheckPassed: boolean;
  timestamp: string;
  restoreBatPath: string | null;
}

interface TauriGlobal {
  core?: {
    invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
  };
}

function getTauriInvoke() {
  const w = window as unknown as { __TAURI__?: TauriGlobal };
  return w.__TAURI__?.core?.invoke ?? null;
}

export function isNativeTauriRuntime(): boolean {
  return getTauriInvoke() !== null;
}

export async function invokeCheckRuntimeEnv(): Promise<NativeRuntimeEnv | null> {
  const invoke = getTauriInvoke();
  if (!invoke) return null;
  return invoke<NativeRuntimeEnv>('check_runtime_env');
}

export async function invokeProbeHardware(): Promise<NativeProbeResult | null> {
  const invoke = getTauriInvoke();
  if (!invoke) return null;
  return invoke<NativeProbeResult>('probe_hardware');
}

export async function invokeBackupOriginalBios(
  detectedFid: string,
  generateRestoreBat: boolean
): Promise<NativeBackupResult | null> {
  const invoke = getTauriInvoke();
  if (!invoke) return null;
  return invoke<NativeBackupResult>('backup_original_bios', {
    detectedFid,
    generateRestoreBat,
  });
}

export async function invokeToggleWin11Mcupdate(disable: boolean): Promise<string | null> {
  const invoke = getTauriInvoke();
  if (!invoke) return null;
  return invoke<string>('toggle_win11_mcupdate', { disable });
}
