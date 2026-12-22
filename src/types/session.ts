export interface GateView {
  id: string;
  label: string;
  ok: boolean;
  detail: string;
}

export interface GpuInfo {
  name: string;
  pnpDeviceId: string;
  vendorId: string | null;
  deviceId: string | null;
  driverVersion: string | null;
  isVirtual: boolean;
  tier:
    | 'MODERN_GOP'
    | 'INTEL_ARC'
    | 'LEGACY_NO_GOP'
    | 'MINING_OR_COMPUTE'
    | 'GRAY_ZONE'
    | 'UNKNOWN'
    | string;
  note: string | null;
}

export interface PresetRecommendation {
  recommendedPreset: 'SWEET' | 'DEF' | string;
  confidence: 'HIGH' | 'MEDIUM' | 'LOW' | string;
  headline: string;
  reasons: string[];
  warnings: string[];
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
  memoryType: string | null;
  gpus: GpuInfo[];
  firmwareType: 'UEFI' | 'LEGACY' | 'UNKNOWN' | string;
  systemDiskStyle: 'GPT' | 'MBR' | 'UNKNOWN' | string;
  presetRecommendation: PresetRecommendation | null;
  windowsVersion: string;
  spiChip: string;
  spiSizeBytes: number | null;
  spiChipDisplay: string | null;
  meVersion: string;
  meStatus: 'UNLOCKED' | 'FD_LOCKED' | 'UNKNOWN' | string;
  fid: string | null;
  fidOffsetHex: string | null;
  probeDumpPath: string | null;
  currentBiosHas306f2: boolean | null;
  currentBiosTurboSummary: string | null;
  currentBiosRebarMode: string | null;
  mcupdateDllActive: boolean;
  rawFptOutput: string;
  fptErrorCode?: string | null;
  fptDiagnosis?: string | null;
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
  imageKind: '16MB_FULL' | '8MB_BIOS_ONLY' | 'OTHER' | string;
  hasIfd: boolean;
  manifestBoardId: string | null;
  manifestSockets: number | null;
  manifestExpectedMemory: string | null;
  sharedFidSiblings: string[];
}

export interface BackupProofView {
  path: string;
  sha256: string;
  sizeBytes: number;
  timestamp: string;
  restoreBatPath: string | null;
  scope: 'BIOS_ONLY' | 'FULL' | string;
  reused: boolean;
}

export interface FlashOutcomeView {
  success: boolean;
  verified: boolean;
  commandLine: string;
  stdout: string;
  stderr: string;
  fptErrorCode?: string | null;
  fptDiagnosis?: string | null;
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
  fptw64Trusted: boolean;
  bakDirExists: boolean;
  dataDir: string;
  downloadDir: string;
  mcupdateDllActive: boolean;
  mcupdateBackupExists: boolean;
  isAdmin: boolean;
  appVersion: string;
}

export interface LatestReleaseInfo {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseUrl: string;
  downloadUrl?: string | null;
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

export interface GithubMirrorInfo {
  id: string;
  name: string;
  description: string;
}

export interface MirrorProbeResult {
  id: string;
  name: string;
  ok: boolean;
  latencyMs: number;
  detail: string;
}

export interface VariantDownloadProgress {
  boardId: string;
  variantName: string;
  downloadedBytes: number;
  totalBytes: number;
  phase: 'starting' | 'downloading' | 'verifying' | 'done' | 'error' | string;
  message: string;
}

/** 所有耗时操作共用的实时进度事件（operation-progress）载荷。 */
export interface OperationProgress {
  task: string;
  label: string;
  step: number;
  totalSteps: number;
  percent: number | null;
  message: string;
}

export interface MicrocodeStatus {
  cpuIdentifier: string;
  cpuidSignature: string | null;
  cpuArchKind: 'HASWELL_EP_V3' | 'BROADWELL_EP_V4' | 'OTHER' | string;
  biosMicrocodeRev: string | null;
  liveMicrocodeRev: string | null;
  biosMicrocodeZero: boolean | null;
  liveMicrocodeZero: boolean | null;
  dllState: 'BYPASSED_SIGNED' | 'STOCK_INTEL' | 'MISSING_DANGER' | 'UNKNOWN' | string;
  backupExists: boolean;
  needsReboot: boolean;
  verdictLevel: 'ok' | 'warn' | 'error' | 'info' | string;
  verdictTitle: string;
  verdictDetail: string;
  recommendedAction: 'NONE' | 'ENABLE_BYPASS' | 'RESTORE_INTEL' | 'REPAIR_MISSING' | string;
}

export interface TurboSampleResult {
  threadCount: number;
  baseMhz: number;
  peakAllCoreMhz: number;
  peakPerfPct: number;
  boostRatio: number;
  likelyUnlocked: boolean;
  summary: string;
  sampledAt: string;
}

export interface MicrocodeEntryInfo {
  cpuidHex: string;
  revHex: string;
  date: string;
  sizeBytes: number;
  tag: string;
}

export interface BiosFeatureSummary {
  hasA134C001: boolean;
  a134Summary: string;
  hasA134S3Pei: boolean;
  hasMpAll: boolean;
  mpAllName: string;
  ppmPatched: boolean;
  hasSer8989: boolean;
  rebarMode: string;
  logoMode: string;
  isLocalizedZh: boolean;
  hasSpf: boolean;
  spfValid: boolean;
}

export interface SmbiosIdentity {
  biosVendor: string | null;
  biosVersion: string | null;
  biosDate: string | null;
  systemManufacturer: string | null;
  systemProduct: string | null;
  systemVersion: string | null;
  boardManufacturer: string | null;
  boardProduct: string | null;
  boardVersion: string | null;
}

export interface UnlockedMenuStatus {
  formIdHex: string;
  title: string;
  status: string;
}

export interface BiosRomInfo {
  path: string;
  fileName: string;
  sizeBytes: number;
  imageKind: string;
  sha256: string;
  md5: string;
  fid: string | null;
  fidOffsetHex: string | null;
  pchFamily: string;
  brandTag: string | null;
  brandBiosDate: string | null;
  brandVendor: string | null;
  smbiosStaticStrings: string[];
  smbiosIdentity: SmbiosIdentity;
  fvCount: number;
  fvChecksumsOk: boolean;
  fitOffsetHex: string | null;
  fitValid: boolean;
  microcodes: MicrocodeEntryInfo[];
  has306f2: boolean;
  has406f1: boolean;
  mpdtPresent: boolean;
  features: BiosFeatureSummary;
  unlockedMenus: UnlockedMenuStatus[];
  setupVarSize: number | null;
  intelSetupVarSize: number | null;
  warnings: string[];
}

export interface BiosLogoInfo {
  romPath: string;
  mode: string;
  moduleGuid: string;
  uiName: string;
  format: string;
  width: number;
  height: number;
  bpp: number;
  rawSizeBytes: number;
  compressedSizeBytes: number;
  previewDataUrl: string | null;
  notes: string;
}

export interface SetupEditRequest {
  varstore: string;
  varOffset: number;
  dataWidth?: number | null;
  value: number;
  label?: string | null;
  key?: string | null;
}

export interface SetupOptionInfo {
  label: string;
  value: number;
  isStdDefault: boolean;
  isMfgDefault: boolean;
}

export interface QuickControlInfo {
  key: string;
  module: string;
  formId: number;
  formTitle: string;
  varstore: string;
  varstoreGuid: string;
  varOffset: number;
  dataWidth: number;
  opcode: string;
  questionId: number;
  ifrOffset: number;
  title: string;
  englishTitle: string;
  help: string;
  flags: number;
  currentValue: number;
  defaultValue: number;
  options: SetupOptionInfo[];
  minValue: number | null;
  maxValue: number | null;
  step: number | null;
  suppressed: boolean;
  grayedOut: boolean;
}

export interface BiosSetupInfo {
  romPath: string;
  hasSetupIfr: boolean;
  hasPlatformIfr: boolean;
  setupVarSize: number | null;
  intelSetupVarSize: number | null;
  quickControls: QuickControlInfo[];
  allControls: QuickControlInfo[];
  sweetspot: SetupEditRequest[];
  compatDef: SetupEditRequest[];
  warnings: string[];
}

export interface BiosModifyResult {
  outputPath: string;
  sizeBytes: number;
  sha256: string;
  appliedEdits: number;
  layers: string[];
  warnings: string[];
}

export interface GuardBlockerItem {
  id: string;
  level: 'error' | 'warn' | 'info' | string;
  title: string;
  detail: string;
  autoFixable: boolean;
}

export interface SystemGuardStatus {
  hvciRunning: boolean;
  hvciRegEnabled: boolean | null;
  hvciLocked: boolean;
  driverBlocklistEnabled: boolean | null;
  secureBootEnabled: boolean | null;
  bitlockerActive: boolean;
  bitlockerVolumes: string[];
  pmxdrvServicePresent: boolean;
  pmxdrvServiceState: string | null;
  snapshotActive: boolean;
  snapshotSavedAt: string | null;
  canAutoToggle: boolean;
  hasBlockers: boolean;
  blockers: GuardBlockerItem[];
  needsReboot: boolean;
  checkedAt: string;
}

export interface GuardActionResult {
  status: SystemGuardStatus;
  message: string;
  needsReboot: boolean;
}
