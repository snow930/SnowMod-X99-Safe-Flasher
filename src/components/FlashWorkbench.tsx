import React, { useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  Cpu,
  Download,
  FileCheck2,
  FolderArchive,
  Lock,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Upload,
  XCircle,
} from 'lucide-react';
import {
  ActiveTab,
  BackupVerificationState,
  FirmwarePackage,
  HardwareProfile,
  OperationalSwitches,
} from '../types/snowmod';
import {
  formatBytes,
  inspectRomBinaryFile,
  shortHash,
} from '../utils/cryptoAndBinary';
import { downloadTextFile } from '../utils/reportGenerator';

interface FlashWorkbenchProps {
  profiles: HardwareProfile[];
  profile: HardwareProfile;
  onSelectProfile: (profileId: string) => void;
  isProbing: boolean;
  probeCompleted: boolean;
  onRunProbe: () => void;
  packages: FirmwarePackage[];
  selectedPackageId: string;
  onSelectPackage: (pkgId: string) => void;
  onUploadCustomFirmware: (pkg: FirmwarePackage) => void;
  backup: BackupVerificationState;
  onRunAutoBackup: () => void;
  onVerifyLocalBackupFile: (file: File) => Promise<void>;
  switches: OperationalSwitches;
  onNavigateTab: (tab: ActiveTab) => void;
  onRequestFlash: () => void;
  flashCompleted: boolean;
  lastFlashTime: string | null;
}

export const FlashWorkbench: React.FC<FlashWorkbenchProps> = ({
  profiles,
  profile,
  onSelectProfile,
  isProbing,
  probeCompleted,
  onRunProbe,
  packages,
  selectedPackageId,
  onSelectPackage,
  onUploadCustomFirmware,
  backup,
  onRunAutoBackup,
  onVerifyLocalBackupFile,
  switches,
  onNavigateTab,
  onRequestFlash,
  flashCompleted,
  lastFlashTime,
}) => {
  const fwInputRef = useRef<HTMLInputElement>(null);
  const bakInputRef = useRef<HTMLInputElement>(null);
  const [fwInspectBusy, setFwInspectBusy] = useState(false);
  const [bakInspectBusy, setBakInspectBusy] = useState(false);
  const [uploadNotice, setUploadNotice] = useState<string | null>(null);

  const selectedPackage = packages.find((p) => p.id === selectedPackageId) ?? null;
  const matchedPackage = packages.find((p) => p.targetFid === profile.fid && !p.isCustomUpload) ?? null;

  const fidMatched = Boolean(selectedPackage && selectedPackage.targetFid === profile.fid);
  const topologyMatched = Boolean(
    selectedPackage && selectedPackage.topology === profile.topology
  );
  const meCompatible = !(profile.meStatus === 'FD_LOCKED' && switches.flashMode === 'FULL');
  const backupVerified = backup.status === 'VERIFIED' && backup.hashesMatch && backup.blankCheckPassed;

  const canFlash =
    probeCompleted &&
    !isProbing &&
    Boolean(selectedPackage) &&
    fidMatched &&
    topologyMatched &&
    backupVerified &&
    meCompatible;

  const blockingReasons: string[] = [];
  if (!probeCompleted || isProbing) blockingReasons.push('等待只读硬件体检完成');
  if (!selectedPackage) blockingReasons.push('未选择目标固件包');
  if (selectedPackage && !fidMatched) {
    blockingReasons.push(`$FID 指纹不匹配 (${profile.fid} ≠ ${selectedPackage.targetFid})`);
  }
  if (selectedPackage && !topologyMatched) {
    blockingReasons.push('主板单/双路拓扑与目标固件不兼容');
  }
  if (!backupVerified) blockingReasons.push('未完成 bak/ 原厂备份与双向 SHA-256 校验');
  if (!meCompatible) blockingReasons.push('ME/FD 写保护锁定下禁止 FULL 模式，请切回 BIOS_ONLY');

  const handleFirmwareFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setFwInspectBusy(true);
    setUploadNotice(null);
    try {
      const inspected = await inspectRomBinaryFile(file);
      const customPkg: FirmwarePackage = {
        id: `custom-${Date.now()}`,
        name: `本地导入固件 · ${inspected.fileName}`,
        filename: inspected.fileName,
        targetFid: inspected.detectedFid ?? 'UNKNOWN_FID',
        targetBoards: [
          inspected.detectedFid
            ? `二进制扫描检出 $FID: ${inspected.detectedFid} (${inspected.fidOffsetHex})`
            : '二进制流中未检出合法 AMI $FID 签名',
        ],
        version: '本地文件',
        releaseDate: new Date().toISOString().slice(0, 10),
        sizeBytes: inspected.sizeBytes,
        sha256: inspected.sha256,
        topology: profile.topology,
        supportsRebar: true,
        unlockTurboPreset: inspected.isBlankOrCorrupt
          ? '警告：检测到空白/全 FF 异常镜像'
          : '由本地文件导入（已计算真实 SHA-256）',
        notes: inspected.sizeValidForX99
          ? `体积 ${formatBytes(inspected.sizeBytes)} 符合 X99 SPI Flash 标准。`
          : `体积 ${formatBytes(inspected.sizeBytes)} 与常见 8/16/32 MB SPI 容量不一致，请谨慎核对。`,
        isCustomUpload: true,
      };
      onUploadCustomFirmware(customPkg);
      setUploadNotice(
        inspected.detectedFid
          ? `已解析本地镜像：检出 $FID ${inspected.detectedFid}，SHA-256 ${shortHash(inspected.sha256)}`
          : `已计算本地文件 SHA-256 (${shortHash(inspected.sha256)})，但未找到合法 $FID，已触发硬性锁定。`
      );
    } finally {
      setFwInspectBusy(false);
      e.target.value = '';
    }
  };

  const handleBackupFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setBakInspectBusy(true);
    try {
      await onVerifyLocalBackupFile(file);
    } finally {
      setBakInspectBusy(false);
      e.target.value = '';
    }
  };

  const handleDownloadRestoreScript = () => {
    const script = `@echo off
chcp 65001 >nul
echo ====================================================
echo  SnowMod X99 原厂 BIOS 紧急回滚脚本
echo  主板 $FID: ${profile.fid}
echo  备份文件: ${backup.filePath}
echo  SHA-256:  ${backup.dumpAHash}
echo ====================================================
echo.
echo [校验] 请确认以管理员身份运行本脚本，且期间切勿断电！
pause
.\\bin\\FPTW64.exe -F "${backup.filePath}" -BIOS
echo.
echo 若提示 FPT Operation Successful，请立即彻底断电重启。
pause
`;
    downloadTextFile(`restore_${profile.fid}_orig.bat`, script);
  };

  const commandPreview = selectedPackage
    ? `FPTW64.exe -F ".\\firmware\\${selectedPackage.filename}"${
        switches.flashMode === 'BIOS_ONLY' ? ' -BIOS' : ''
      }`
    : 'FPTW64.exe (未就绪)';

  return (
    <div className="space-y-8">
      {/* Workspace Toolbar: Hardware Testbed Scenario Switcher */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg p-5">
        <div className="flex flex-col lg:flex-row lg:items-center lg:justify-between gap-4">
          <div className="min-w-0">
            <h2 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
              硬件体检测试板型切换（验证各类护栏熔断场景）
            </h2>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-1">
              {profile.scenarioHint}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2 shrink-0">
            <label htmlFor="profile-select" className="sr-only">
              选择检测板型场景
            </label>
            <select
              id="profile-select"
              value={profile.id}
              onChange={(e) => onSelectProfile(e.target.value)}
              className="h-9 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-3 text-xs font-medium text-slate-900 dark:text-slate-100 focus:outline-none focus:ring-2 focus:ring-blue-600"
            >
              {profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.label}
                </option>
              ))}
            </select>
            <button
              type="button"
              onClick={onRunProbe}
              disabled={isProbing}
              className="inline-flex items-center gap-1.5 h-9 px-3.5 rounded-md border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-800 text-xs font-medium text-slate-800 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700 transition-colors whitespace-nowrap shrink-0 disabled:opacity-60"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${isProbing ? 'animate-spin' : ''}`} />
              {isProbing ? '正在只读体检…' : '重新只读体检'}
            </button>
          </div>
        </div>
      </section>

      {/* Post-flash completion banner if user already flashed */}
      {flashCompleted && (
        <section className="bg-emerald-50/80 dark:bg-emerald-950/30 border border-emerald-200 dark:border-emerald-800 rounded-lg p-5 flex flex-col md:flex-row md:items-center md:justify-between gap-4">
          <div className="flex items-start gap-3">
            <CheckCircle2 className="w-5 h-5 text-emerald-600 dark:text-emerald-400 shrink-0 mt-0.5" />
            <div>
              <h3 className="text-sm font-semibold text-emerald-950 dark:text-emerald-100">
                安全刷写已完成（{lastFlashTime}）— 请执行彻底断电重启
              </h3>
              <p className="text-xs text-emerald-800 dark:text-emerald-300 mt-1 leading-relaxed">
                建议关机后拔掉电源线等待 10 秒放电，重新开机进入 BIOS 加载优化默认值（Load Optimized Defaults），开启 Above 4G Decoding 与 ReBAR，进系统后按核验清单逐项确认。
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={() => onNavigateTab('verify')}
            className="inline-flex items-center gap-1.5 px-4 py-2 rounded-md bg-emerald-700 hover:bg-emerald-800 text-white text-xs font-medium transition-colors whitespace-nowrap shrink-0"
          >
            前往刷后核验清单
            <ArrowRight className="w-3.5 h-3.5" />
          </button>
        </section>
      )}

      {/* Stage 01: Automatic Hardware Probe & $FID Lock */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden">
        <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex flex-col sm:flex-row sm:items-center sm:justify-between gap-2">
          <div>
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              01. 自动硬件体检与 $FID 指纹锁定
            </h2>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
              启动自动调用只读检测（FPTW64 -I / SMBIOS），指纹不符时由 Rust 后端硬性禁止刷入
            </p>
          </div>
          <div className="flex items-center gap-2 text-xs font-medium whitespace-nowrap shrink-0">
            {isProbing ? (
              <span className="text-blue-700 dark:text-blue-400">正在读取 SPI Flash 只读寄存器…</span>
            ) : fidMatched && topologyMatched ? (
              <span className="inline-flex items-center gap-1.5 text-emerald-700 dark:text-emerald-400">
                <ShieldCheck className="w-4 h-4" />
                $FID 指纹严格匹配
              </span>
            ) : (
              <span className="inline-flex items-center gap-1.5 text-red-700 dark:text-red-400">
                <ShieldAlert className="w-4 h-4" />
                指纹不符 · 已硬性熔断
              </span>
            )}
          </div>
        </div>

        {/* Hardware Telemetry Readout Grid (Flat, hairline dividers, no nested cards) */}
        <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 divide-y md:divide-y-0 md:divide-x divide-slate-200 dark:divide-slate-800 border-b border-slate-200 dark:border-slate-800">
          <div className="p-5">
            <div className="text-xs text-slate-500 dark:text-slate-400">主板型号与版型</div>
            <div className="mt-1.5 text-sm font-semibold text-slate-900 dark:text-slate-100">
              {isProbing ? '读取中…' : `${profile.vendor} ${profile.boardModel}`}
            </div>
            <div className="mt-1 text-xs text-slate-500 dark:text-slate-400">
              {profile.pcbRevision} · {profile.chipset}
            </div>
          </div>

          <div className="p-5">
            <div className="text-xs text-slate-500 dark:text-slate-400">主板 $FID 硬件指纹</div>
            <div className="mt-1.5 font-mono text-base font-semibold text-blue-700 dark:text-blue-400 tabular-nums">
              {isProbing ? '--------' : profile.fid}
            </div>
            <div className="mt-1 font-mono text-xs text-slate-500 dark:text-slate-400 tabular-nums">
              Offset {profile.fidOffsetHex} · {profile.spiChip}
            </div>
          </div>

          <div className="p-5">
            <div className="text-xs text-slate-500 dark:text-slate-400">BIOS 与 Intel ME 状态</div>
            <div className="mt-1.5 font-mono text-sm font-semibold text-slate-900 dark:text-slate-100 tabular-nums">
              {isProbing ? '读取中…' : `ME ${profile.meVersion}`}
            </div>
            <div className="mt-1 text-xs">
              {profile.meStatus === 'FD_LOCKED' ? (
                <span className="text-amber-700 dark:text-amber-400 font-medium">
                  Flash Descriptor 已锁定 · 仅允许 BIOS_ONLY
                </span>
              ) : (
                <span className="text-emerald-700 dark:text-emerald-400">
                  ME 可写 (已解锁) · BIOS {profile.biosDate}
                </span>
              )}
            </div>
          </div>

          <div className="p-5">
            <div className="text-xs text-slate-500 dark:text-slate-400">插槽架构与处理器</div>
            <div className="mt-1.5 text-sm font-semibold text-slate-900 dark:text-slate-100 flex items-center gap-1.5">
              <Cpu className="w-4 h-4 text-slate-400 shrink-0" />
              <span className="truncate">
                {profile.topology === 'DUAL_SOCKET' ? '双路服务器主板 (2× LGA2011-3)' : '单路桌面/工作站 (LGA2011-3)'}
              </span>
            </div>
            <div className="mt-1 font-mono text-xs text-slate-500 dark:text-slate-400 truncate tabular-nums">
              {profile.cpuModel} · 微码 {profile.currentMicrocode}
            </div>
          </div>
        </div>

        {/* Dual-socket or ME-locked explicit advisories */}
        {profile.topology === 'DUAL_SOCKET' && (
          <div className="px-6 py-3 bg-amber-50/70 dark:bg-amber-950/25 border-b border-slate-200 dark:border-slate-800 flex items-center gap-2.5 text-xs text-amber-900 dark:text-amber-200">
            <AlertTriangle className="w-4 h-4 text-amber-600 dark:text-amber-400 shrink-0" />
            <span>
              检测到双路主板拓扑（2× LGA2011-3）：程序已硬性屏蔽所有单路板型固件，并要求两颗处理器步进与微码一致。
            </span>
          </div>
        )}

        {/* Hard $FID Mismatch Interlock Alert */}
        {selectedPackage && !fidMatched && (
          <div className="px-6 py-4 bg-red-50/90 dark:bg-red-950/30 border-b border-red-200 dark:border-red-900/60 flex flex-col md:flex-row md:items-center md:justify-between gap-4">
            <div className="flex items-start gap-3">
              <XCircle className="w-5 h-5 text-red-600 dark:text-red-400 shrink-0 mt-0.5" />
              <div>
                <div className="text-sm font-semibold text-red-900 dark:text-red-200">
                  硬性禁止刷入：$FID 指纹校验失败
                </div>
                <p className="text-xs text-red-800 dark:text-red-300 mt-1">
                  当前主板读出指纹为 <span className="font-mono font-semibold">{profile.fid}</span>，但所选固件包目标指纹为{' '}
                  <span className="font-mono font-semibold">{selectedPackage.targetFid}</span>。为防止刷黑变砖，刷写通道已在底层锁死且无法跳过。
                </p>
              </div>
            </div>
            {matchedPackage && (
              <button
                type="button"
                onClick={() => onSelectPackage(matchedPackage.id)}
                className="px-3.5 py-2 rounded-md bg-red-700 hover:bg-red-800 text-white text-xs font-medium transition-colors whitespace-nowrap shrink-0"
              >
                切换至唯一匹配固件 ({matchedPackage.targetFid})
              </button>
            )}
          </div>
        )}

        {/* Firmware Package Matching Table */}
        <div className="p-6">
          <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-3 mb-4">
            <div>
              <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                众测固件库匹配列表
              </h3>
              <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
                已自动高亮唯一对应当前主板 $FID 的固件包；也可导入本地 .bin / .rom 进行真实二进制 $FID 与 SHA-256 校验
              </p>
            </div>
            <div className="shrink-0">
              <input
                ref={fwInputRef}
                type="file"
                accept=".bin,.rom,.cap,.fd"
                onChange={handleFirmwareFileChange}
                className="hidden"
              />
              <button
                type="button"
                onClick={() => fwInputRef.current?.click()}
                disabled={fwInspectBusy}
                className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-md border border-slate-300 dark:border-slate-700 text-xs font-medium text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 transition-colors whitespace-nowrap"
              >
                <Upload className="w-3.5 h-3.5" />
                {fwInspectBusy ? '正在扫描二进制 $FID…' : '导入本地 .bin/.rom 检验'}
              </button>
            </div>
          </div>

          {uploadNotice && (
            <div className="mb-4 px-3.5 py-2.5 rounded-md bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700 text-xs text-slate-700 dark:text-slate-300 font-mono">
              {uploadNotice}
            </div>
          )}

          <div className="overflow-x-auto border border-slate-200 dark:border-slate-800 rounded-md">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="bg-slate-50 dark:bg-slate-900/60 border-b border-slate-200 dark:border-slate-800 text-xs font-medium text-slate-500 dark:text-slate-400">
                  <th className="py-2.5 px-4">选择</th>
                  <th className="py-2.5 px-4">固件包名称与说明</th>
                  <th className="py-2.5 px-4">目标 $FID</th>
                  <th className="py-2.5 px-4">架构 / 体积</th>
                  <th className="py-2.5 px-4">SHA-256 指纹</th>
                  <th className="py-2.5 px-4 text-right">匹配结论</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-200 dark:divide-slate-800 text-xs">
                {packages.map((pkg) => {
                  const isMatch =
                    pkg.targetFid === profile.fid && pkg.topology === profile.topology;
                  const isSelected = pkg.id === selectedPackageId;
                  return (
                    <tr
                      key={pkg.id}
                      onClick={() => onSelectPackage(pkg.id)}
                      className={`cursor-pointer transition-colors ${
                        isSelected
                          ? isMatch
                            ? 'bg-blue-50/70 dark:bg-blue-950/30'
                            : 'bg-red-50/70 dark:bg-red-950/25'
                          : isMatch
                            ? 'bg-emerald-50/40 dark:bg-emerald-950/15 hover:bg-emerald-50/70 dark:hover:bg-emerald-950/25'
                            : 'hover:bg-slate-50 dark:hover:bg-slate-800/40 opacity-75'
                      }`}
                    >
                      <td className="py-3 px-4 align-top">
                        <input
                          type="radio"
                          name="firmware-selection"
                          checked={isSelected}
                          onChange={() => onSelectPackage(pkg.id)}
                          aria-label={`选择 ${pkg.name}`}
                          className="mt-0.5 accent-blue-600"
                        />
                      </td>
                      <td className="py-3 px-4 align-top">
                        <div className="font-semibold text-slate-900 dark:text-slate-100">
                          {pkg.name}
                        </div>
                        <div className="text-slate-500 dark:text-slate-400 mt-0.5 font-mono text-[11px]">
                          {pkg.filename} · {pkg.version} · {pkg.releaseDate}
                        </div>
                        <div className="text-slate-500 dark:text-slate-400 mt-1">
                          {pkg.unlockTurboPreset}
                        </div>
                      </td>
                      <td className="py-3 px-4 align-top font-mono font-semibold tabular-nums">
                        <span
                          className={
                            isMatch
                              ? 'text-emerald-700 dark:text-emerald-400'
                              : 'text-red-700 dark:text-red-400'
                          }
                        >
                          {pkg.targetFid}
                        </span>
                      </td>
                      <td className="py-3 px-4 align-top text-slate-600 dark:text-slate-300 tabular-nums whitespace-nowrap">
                        <div>{pkg.topology === 'DUAL_SOCKET' ? '双路专用' : '单路'}</div>
                        <div className="font-mono text-[11px] text-slate-500 mt-0.5">
                          {(pkg.sizeBytes / 1_048_576).toFixed(2)} MB
                        </div>
                      </td>
                      <td className="py-3 px-4 align-top font-mono text-[11px] text-slate-600 dark:text-slate-400 tabular-nums whitespace-nowrap">
                        {shortHash(pkg.sha256)}
                      </td>
                      <td className="py-3 px-4 align-top text-right whitespace-nowrap">
                        {isMatch ? (
                          <span className="inline-flex items-center gap-1 font-medium text-emerald-700 dark:text-emerald-400">
                            <CheckCircle2 className="w-3.5 h-3.5" />
                            唯一匹配
                          </span>
                        ) : (
                          <span className="inline-flex items-center gap-1 font-medium text-red-700 dark:text-red-400">
                            <Lock className="w-3.5 h-3.5" />
                            指纹不符 · 禁刷
                          </span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      </section>

      {/* Stage 02 & 03 Split: Mandatory Backup Verification + Final Guardrail Executor */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-stretch">
        {/* Stage 02: Mandatory bak/ Original Backup & Dual-Read SHA-256 Verification */}
        <section className="lg:col-span-7 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg flex flex-col">
          <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between gap-3">
            <div>
              <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
                02. 强制 bak/ 原厂备份与双向校验
              </h2>
              <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
                未检测到有效原厂备份且连续两次回读 Hash 一致前，刷写按钮保持硬性灰显
              </p>
            </div>
            <div className="text-xs font-medium whitespace-nowrap shrink-0">
              {backupVerified ? (
                <span className="inline-flex items-center gap-1 text-emerald-700 dark:text-emerald-400">
                  <FileCheck2 className="w-4 h-4" />
                  校验通过
                </span>
              ) : backup.status === 'RUNNING' ? (
                <span className="text-blue-700 dark:text-blue-400">正在双次读取校验…</span>
              ) : (
                <span className="inline-flex items-center gap-1 text-amber-700 dark:text-amber-400">
                  <Lock className="w-3.5 h-3.5" />
                  尚未通过护栏
                </span>
              )}
            </div>
          </div>

          <div className="p-6 flex-1 flex flex-col justify-between gap-5">
            <div className="space-y-4">
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-x-6 gap-y-3 text-xs border-b border-slate-100 dark:border-slate-800 pb-4">
                <div>
                  <span className="text-slate-500 dark:text-slate-400 block">备份落盘路径</span>
                  <span className="font-mono text-slate-900 dark:text-slate-100 mt-1 block break-all">
                    {backup.filePath || 'bak/ 目录暂无当前板型有效备份'}
                  </span>
                </div>
                <div>
                  <span className="text-slate-500 dark:text-slate-400 block">镜像体积与坏块检测</span>
                  <span className="font-mono text-slate-900 dark:text-slate-100 mt-1 block tabular-nums">
                    {backup.fileSizeBytes > 0
                      ? `${formatBytes(backup.fileSizeBytes)} · ${
                          backup.blankCheckPassed ? '非空白有效镜像' : '检测到全 00/FF 坏读取'
                        }`
                      : '等待读取 (标准 16.00 MB)'}
                  </span>
                </div>
              </div>

              <div className="space-y-2.5 text-xs">
                <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-1">
                  <span className="text-slate-500 dark:text-slate-400">第 1 次读取 Dump A SHA-256</span>
                  <span className="font-mono text-slate-800 dark:text-slate-200 tabular-nums">
                    {backup.dumpAHash ? shortHash(backup.dumpAHash) : '—'}
                  </span>
                </div>
                <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-1">
                  <span className="text-slate-500 dark:text-slate-400">第 2 次回读 Dump B SHA-256</span>
                  <span className="font-mono text-slate-800 dark:text-slate-200 tabular-nums">
                    {backup.dumpBHash ? shortHash(backup.dumpBHash) : '—'}
                  </span>
                </div>
                <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-1 pt-1">
                  <span className="text-slate-500 dark:text-slate-400">双向一致性比对结论</span>
                  <span
                    className={`font-medium ${
                      backupVerified
                        ? 'text-emerald-700 dark:text-emerald-400'
                        : backup.status === 'FAILED'
                          ? 'text-red-700 dark:text-red-400'
                          : 'text-slate-500 dark:text-slate-400'
                    }`}
                  >
                    {backupVerified
                      ? `完全一致 · 校验时间 ${backup.timestamp}`
                      : backup.status === 'FAILED'
                        ? '校验未通过（镜像为空或体积异常）'
                        : '待执行原厂备份'}
                  </span>
                </div>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2.5 pt-2 border-t border-slate-100 dark:border-slate-800">
              <button
                type="button"
                onClick={onRunAutoBackup}
                disabled={backup.status === 'RUNNING' || isProbing}
                className="inline-flex items-center gap-2 px-4 py-2 rounded-md bg-slate-900 hover:bg-slate-800 dark:bg-slate-100 dark:hover:bg-white dark:text-slate-900 text-white text-xs font-medium transition-colors whitespace-nowrap disabled:opacity-50"
              >
                <FolderArchive className="w-3.5 h-3.5" />
                {backup.status === 'RUNNING'
                  ? '正在读取并双向校验…'
                  : backupVerified
                    ? '重新备份并复检'
                    : '执行原厂备份并双向校验'}
              </button>

              <input
                ref={bakInputRef}
                type="file"
                accept=".bin,.rom"
                onChange={handleBackupFileChange}
                className="hidden"
              />
              <button
                type="button"
                onClick={() => bakInputRef.current?.click()}
                disabled={bakInspectBusy}
                className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-md border border-slate-300 dark:border-slate-700 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 transition-colors whitespace-nowrap"
              >
                <Upload className="w-3.5 h-3.5" />
                {bakInspectBusy ? '计算 SHA-256 中…' : '校验本地已有 bak/*.bin'}
              </button>

              {backupVerified && switches.autoGenerateRestoreBat && (
                <button
                  type="button"
                  onClick={handleDownloadRestoreScript}
                  className="inline-flex items-center gap-1.5 px-3 py-2 rounded-md text-xs font-medium text-blue-700 dark:text-blue-400 hover:bg-blue-50 dark:hover:bg-blue-950/40 transition-colors whitespace-nowrap ml-auto"
                >
                  <Download className="w-3.5 h-3.5" />
                  导出回滚脚本 (.bat)
                </button>
              )}
            </div>
          </div>
        </section>

        {/* Stage 03: Unbypassable Guardrail Gate & Safe Flash Trigger */}
        <section className="lg:col-span-5 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg flex flex-col">
          <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between gap-2">
            <div>
              <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
                03. 刷写护栏与指令执行
              </h2>
              <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
                全部四项程序护栏绿灯后自动解锁
              </p>
            </div>
            <button
              type="button"
              onClick={() => onNavigateTab('switches')}
              className="inline-flex items-center gap-1 text-xs font-medium text-blue-700 dark:text-blue-400 hover:underline whitespace-nowrap shrink-0"
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              运维开关
            </button>
          </div>

          <div className="p-6 flex-1 flex flex-col justify-between gap-5">
            <div className="space-y-3">
              {/* 4 Guardrail Gates */}
              <ul className="space-y-2.5 text-xs">
                <li className="flex items-center justify-between gap-2">
                  <span className="text-slate-700 dark:text-slate-300">1. 只读硬件体检完成</span>
                  <span
                    className={`font-medium ${
                      probeCompleted && !isProbing
                        ? 'text-emerald-700 dark:text-emerald-400'
                        : 'text-slate-500'
                    }`}
                  >
                    {probeCompleted && !isProbing ? '通过' : '等待中'}
                  </span>
                </li>
                <li className="flex items-center justify-between gap-2">
                  <span className="text-slate-700 dark:text-slate-300">2. $FID 与单/双路拓扑锁</span>
                  <span
                    className={`font-medium ${
                      fidMatched && topologyMatched
                        ? 'text-emerald-700 dark:text-emerald-400'
                        : 'text-red-700 dark:text-red-400'
                    }`}
                  >
                    {fidMatched && topologyMatched ? `通过 (${profile.fid})` : '已熔断拦截'}
                  </span>
                </li>
                <li className="flex items-center justify-between gap-2">
                  <span className="text-slate-700 dark:text-slate-300">3. bak/ 原厂备份双向 Hash</span>
                  <span
                    className={`font-medium ${
                      backupVerified
                        ? 'text-emerald-700 dark:text-emerald-400'
                        : 'text-amber-700 dark:text-amber-400'
                    }`}
                  >
                    {backupVerified ? '通过 (SHA-256 一致)' : '未完成'}
                  </span>
                </li>
                <li className="flex items-center justify-between gap-2">
                  <span className="text-slate-700 dark:text-slate-300">
                    4. 刷写模式 ({switches.flashMode}) 与 ME 锁
                  </span>
                  <span
                    className={`font-medium ${
                      meCompatible
                        ? 'text-emerald-700 dark:text-emerald-400'
                        : 'text-red-700 dark:text-red-400'
                    }`}
                  >
                    {meCompatible ? '兼容' : 'ME 锁定冲突'}
                  </span>
                </li>
              </ul>

              {/* Command preview */}
              <div className="pt-3 border-t border-slate-100 dark:border-slate-800">
                <div className="flex items-center justify-between text-[11px] text-slate-500 dark:text-slate-400 mb-1.5">
                  <span>受限提权子进程命令预览</span>
                  <span>
                    Win11 微码：{switches.win11McupdateDisabled ? '已禁用覆盖' : '系统默认'}
                  </span>
                </div>
                <pre className="p-2.5 rounded-md bg-slate-950 text-slate-100 font-mono text-[11px] overflow-x-auto leading-relaxed">
                  {commandPreview}
                </pre>
              </div>
            </div>

            <div className="space-y-2.5">
              {!canFlash && blockingReasons.length > 0 && (
                <p className="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
                  当前阻断项：{blockingReasons.join('；')}。
                </p>
              )}

              <button
                type="button"
                onClick={onRequestFlash}
                disabled={!canFlash}
                className={`w-full py-2.5 px-4 rounded-md text-sm font-semibold transition-colors flex items-center justify-center gap-2 whitespace-nowrap ${
                  canFlash
                    ? 'bg-blue-700 hover:bg-blue-800 text-white cursor-pointer'
                    : 'bg-slate-200 dark:bg-slate-800 text-slate-400 dark:text-slate-500 cursor-not-allowed'
                }`}
              >
                {canFlash ? (
                  <>
                    <ShieldCheck className="w-4 h-4" />
                    护栏全部通过 · 执行安全刷写
                  </>
                ) : (
                  <>
                    <Lock className="w-4 h-4" />
                    刷写已锁定（先备份并校验 $FID）
                  </>
                )}
              </button>
            </div>
          </div>
        </section>
      </div>
    </div>
  );
};
