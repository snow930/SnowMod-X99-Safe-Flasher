export type FlashMode = 'BIOS_ONLY' | 'FULL';

export type MeStatus = 'UNLOCKED' | 'FD_LOCKED' | 'DISABLED_HAP';

export type BoardTopology = 'SINGLE_SOCKET' | 'DUAL_SOCKET' | 'SPECIAL_ITX';

export interface HardwareProfile {
  id: string;
  label: string;
  scenarioHint: string;
  vendor: string;
  boardModel: string;
  pcbRevision: string;
  fid: string;
  fidOffsetHex: string;
  biosVersion: string;
  biosDate: string;
  spiChip: string;
  spiSizeBytes: number;
  meVersion: string;
  meStatus: MeStatus;
  topology: BoardTopology;
  chipset: string;
  cpuModel: string;
  currentMicrocode: string;
  memoryConfig: string;
  windowsVersion: string;
  mcupdateDllActive: boolean;
  defaultPackageId: string;
}

export interface FirmwarePackage {
  id: string;
  name: string;
  filename: string;
  targetFid: string;
  targetBoards: string[];
  version: string;
  releaseDate: string;
  sizeBytes: number;
  sha256: string;
  topology: BoardTopology;
  supportsRebar: boolean;
  unlockTurboPreset: string;
  notes: string;
  isCustomUpload?: boolean;
}

export interface BackupVerificationState {
  status: 'MISSING' | 'RUNNING' | 'VERIFIED' | 'FAILED';
  filePath: string;
  fileSizeBytes: number;
  dumpAHash: string;
  dumpBHash: string;
  hashesMatch: boolean;
  blankCheckPassed: boolean;
  timestamp: string;
  source: 'FPTW64_READ' | 'LOCAL_FILE' | null;
}

export interface PostFlashChecklist {
  rebootedCleanly: boolean;
  microcodeVerified: boolean;
  observedMicrocode: string;
  observedAllCoreClock: string;
  rebarVerified: boolean;
  rebarStatus: 'ENABLED' | 'DISABLED' | 'UNSUPPORTED_GPU' | 'PENDING';
  fpuStressPassed: boolean;
  fpuDurationMin: number;
  cpuMaxTempC: number | null;
  vrmMaxTempC: number | null;
  cpuPackagePowerW: number | null;
  sleepAndQuadChannelOk: boolean;
  testerNotes: string;
}

export interface AuditLogEntry {
  id: string;
  timestamp: string;
  stage: 'PROBE' | 'FID_LOCK' | 'BACKUP' | 'SWITCH' | 'FLASH' | 'VERIFY';
  level: 'INFO' | 'SUCCESS' | 'WARN' | 'BLOCK';
  message: string;
  detail?: string;
}

export interface OperationalSwitches {
  flashMode: FlashMode;
  win11McupdateDisabled: boolean;
  blockOnBatteryOrUpsLow: boolean;
  autoGenerateRestoreBat: boolean;
  verifyFptw64BinaryHash: boolean;
}

export type ActiveTab = 'workbench' | 'switches' | 'verify' | 'security' | 'export';
