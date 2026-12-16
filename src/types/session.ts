export interface GateView {
  id: string;
  label: string;
  ok: boolean;
  detail: string;
}

export interface HardwareProbe {
  vendor: string;
  boardModel: string;
  biosVersion: string;
  biosDate: string;
  cpuModel: string;
  socketCount: number;
  topology: string;
  memorySummary: string;
  windowsVersion: string;
  spiChip: string;
  meVersion: string;
  meStatus: 'UNLOCKED' | 'FD_LOCKED' | 'UNKNOWN' | string;
  fid: string | null;
  fidOffsetHex: string | null;
  mcupdateDllActive: boolean;
  rawFptOutput: string;
  probedAt: string;
}

export interface ArtifactView {
  path: string;
  fileName: string;
  sizeBytes: number;
  sha256: string;
  detectedFid: string | null;
  fidOffsetHex: string | null;
  isBlankOrCorrupt: boolean;
}

export interface BackupProofView {
  path: string;
  sha256: string;
  sizeBytes: number;
  timestamp: string;
  restoreBatPath: string | null;
}

export interface FlashOutcomeView {
  success: boolean;
  verified: boolean;
  commandLine: string;
  stdout: string;
  stderr: string;
  timestamp: string;
}

export interface EventView {
  time: string;
  level: string;
  message: string;
}

export interface FlasherSnapshot {
  stage: string;
  probe: HardwareProbe | null;
  artifact: ArtifactView | null;
  backup: BackupProofView | null;
  flashMode: 'BIOS_ONLY' | 'FULL' | string;
  meLocked: boolean;
  fidMatched: boolean;
  fidOverrideAcknowledged: boolean;
  unlockToken: string | null;
  gates: GateView[];
  armed: boolean;
  canFlash: boolean;
  nextAction: string;
  flash: FlashOutcomeView | null;
  events: EventView[];
}

export interface GateError {
  code: string;
  message: string;
  detail?: string | null;
}

export interface RuntimeEnvStatus {
  cwd: string;
  fptw64Found: boolean;
  fptw64Path: string;
  fptw64Sha256: string | null;
  bakDirExists: boolean;
  dataDir: string;
  mcupdateDllActive: boolean;
  mcupdateBackupExists: boolean;
}
export interface ManifestVariant {
  name: string;
  role: string;
  size: number;
  sha256: string;
  url: string;
}

export interface ManifestBoard {
  id: string;
  name: string;
  fid: string | null;
  status: string;
  sockets: number | null;
  expectedMemory: string | null;
  expectedProductRegex: string | null;
  sharedFidSiblings: string[];
  pcbCheckNote: string;
  variants: ManifestVariant[];
}

export interface Manifest {
  schemaVersion: number;
  generatedAt: string;
  boardCount: number;
  boards: ManifestBoard[];
}
