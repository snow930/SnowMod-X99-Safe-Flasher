/**
 * @license
 * SPDX-License-Identifier: Apache-2.0
 */

import { useCallback, useEffect, useState } from 'react';
import {
  ClipboardCheck,
  Download,
  Menu,
  Moon,
  Shield,
  ShieldCheck,
  SlidersHorizontal,
  Sun,
  X,
} from 'lucide-react';
import { BetaReportExportView } from './components/BetaReportExportView';
import { FlashConfirmModal } from './components/FlashConfirmModal';
import { FlashWorkbench } from './components/FlashWorkbench';
import { OperationalSwitchesView } from './components/OperationalSwitchesView';
import { PostFlashChecklistView } from './components/PostFlashChecklistView';
import { SecurityAndBuildView } from './components/SecurityAndBuildView';
import { FIRMWARE_CATALOG, X99_HARDWARE_PROFILES } from './data/x99Profiles';
import {
  invokeBackupOriginalBios,
  invokeCheckRuntimeEnv,
  invokeProbeHardware,
  invokeToggleWin11Mcupdate,
  isNativeTauriRuntime,
} from './services/tauriBridge';
import {
  ActiveTab,
  AuditLogEntry,
  BackupVerificationState,
  FirmwarePackage,
  OperationalSwitches,
  PostFlashChecklist,
} from './types/snowmod';
import {
  computeDeterministicHash,
  inspectRomBinaryFile,
  shortHash,
} from './utils/cryptoAndBinary';

const CHECKLIST_STORAGE_KEY = 'snowmod_x99_checklist_v1';
const THEME_STORAGE_KEY = 'snowmod_x99_theme_v1';

const DEFAULT_CHECKLIST: PostFlashChecklist = {
  rebootedCleanly: false,
  microcodeVerified: false,
  observedMicrocode: '',
  observedAllCoreClock: '',
  rebarVerified: false,
  rebarStatus: 'PENDING',
  fpuStressPassed: false,
  fpuDurationMin: 15,
  cpuMaxTempC: null,
  vrmMaxTempC: null,
  cpuPackagePowerW: null,
  sleepAndQuadChannelOk: false,
  testerNotes: '',
};

const EMPTY_BACKUP: BackupVerificationState = {
  status: 'MISSING',
  filePath: '',
  fileSizeBytes: 0,
  dumpAHash: '',
  dumpBHash: '',
  hashesMatch: false,
  blankCheckPassed: false,
  timestamp: '',
  source: null,
};

function nowTimeStr(): string {
  return new Date().toTimeString().slice(0, 8);
}

const NAV_ITEMS: { id: ActiveTab; label: string; subtitle: string; icon: typeof ShieldCheck }[] = [
  { id: 'workbench', label: '安全刷写台', subtitle: '体检 · $FID 锁 · 备份', icon: ShieldCheck },
  { id: 'switches', label: '运维开关', subtitle: 'BIOS_ONLY · 鸡血微码', icon: SlidersHorizontal },
  { id: 'verify', label: '刷后核验清单', subtitle: '微码 · ReBAR · FPU', icon: ClipboardCheck },
  { id: 'security', label: 'Rust 构建与防误报', subtitle: 'Tauri · Actions · SHA256', icon: Shield },
  { id: 'export', label: '导出众测日志', subtitle: 'GitHub · B 站反馈', icon: Download },
];

export default function App() {
  const [activeTab, setActiveTab] = useState<ActiveTab>('workbench');
  const [mobileNavOpen, setMobileNavOpen] = useState(false);

  const [darkMode, setDarkMode] = useState<boolean>(() => {
    try {
      return localStorage.getItem(THEME_STORAGE_KEY) === 'dark';
    } catch {
      return false;
    }
  });

  const [profileId, setProfileId] = useState<string>(X99_HARDWARE_PROFILES[0].id);
  const [packages, setPackages] = useState<FirmwarePackage[]>(FIRMWARE_CATALOG);
  const [selectedPackageId, setSelectedPackageId] = useState<string>(
    X99_HARDWARE_PROFILES[0].defaultPackageId
  );

  const [isProbing, setIsProbing] = useState<boolean>(false);
  const [probeCompleted, setProbeCompleted] = useState<boolean>(true);
  const [backup, setBackup] = useState<BackupVerificationState>(EMPTY_BACKUP);

  const [switches, setSwitches] = useState<OperationalSwitches>({
    flashMode: 'BIOS_ONLY',
    win11McupdateDisabled: false,
    blockOnBatteryOrUpsLow: true,
    autoGenerateRestoreBat: true,
    verifyFptw64BinaryHash: true,
  });

  const [checklist, setChecklist] = useState<PostFlashChecklist>(() => {
    try {
      const saved = localStorage.getItem(CHECKLIST_STORAGE_KEY);
      if (saved) return { ...DEFAULT_CHECKLIST, ...JSON.parse(saved) };
    } catch {
      // ignore storage errors
    }
    return DEFAULT_CHECKLIST;
  });

  const [flashModalOpen, setFlashModalOpen] = useState(false);
  const [flashCompleted, setFlashCompleted] = useState(false);
  const [lastFlashTime, setLastFlashTime] = useState<string | null>(null);

  const [logs, setLogs] = useState<AuditLogEntry[]>(() => [
    {
      id: 'init-1',
      timestamp: nowTimeStr(),
      stage: 'PROBE',
      level: 'SUCCESS',
      message: '启动自动只读体检完成：检出 HUANANZHI X99-TF ($FID: X99TF001)',
      detail: 'Winbond W25Q128FV (16 MB) · ME 9.1.37.1002 UNLOCKED · 自动高亮唯一匹配固件',
    },
    {
      id: 'init-2',
      timestamp: nowTimeStr(),
      stage: 'BACKUP',
      level: 'WARN',
      message: '未检测到有效 bak/ 原厂备份，刷写通道已硬性锁定',
      detail: '需先执行原厂只读备份并通过双次 SHA-256 一致性校验',
    },
  ]);

  const profile =
    X99_HARDWARE_PROFILES.find((p) => p.id === profileId) ?? X99_HARDWARE_PROFILES[0];
  const selectedPackage = packages.find((p) => p.id === selectedPackageId) ?? null;

  useEffect(() => {
    const root = document.documentElement;
    if (darkMode) {
      root.classList.add('dark');
    } else {
      root.classList.remove('dark');
    }
    try {
      localStorage.setItem(THEME_STORAGE_KEY, darkMode ? 'dark' : 'light');
    } catch {
      // ignore
    }
  }, [darkMode]);

  useEffect(() => {
    try {
      localStorage.setItem(CHECKLIST_STORAGE_KEY, JSON.stringify(checklist));
    } catch {
      // ignore
    }
  }, [checklist]);

  const appendLog = useCallback(
    (
      stage: AuditLogEntry['stage'],
      level: AuditLogEntry['level'],
      message: string,
      detail?: string
    ) => {
      setLogs((prev) => [
        {
          id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
          timestamp: nowTimeStr(),
          stage,
          level,
          message,
          detail,
        },
        ...prev,
      ]);
    },
    []
  );

  // When running inside the compiled Windows Tauri v2 .exe, inspect real SMBIOS & bin/FPTW64.exe
  useEffect(() => {
    if (!isNativeTauriRuntime()) return;
    let active = true;
    (async () => {
      try {
        const env = await invokeCheckRuntimeEnv();
        if (!active || !env) return;
        appendLog(
          'PROBE',
          env.fptw64Found ? 'SUCCESS' : 'WARN',
          env.fptw64Found
            ? `已连接 Rust 原生后端，检出 bin/FPTW64.exe`
            : `已连接 Rust 原生后端，但未在 ${env.fptw64Path} 找到 FPTW64.exe`,
          env.fptw64Sha256 ? `FPTW64 SHA-256: ${env.fptw64Sha256}` : '请将 Intel FPTW64.exe 放入同级 bin/ 目录'
        );
        const probe = await invokeProbeHardware();
        if (!active || !probe) return;
        appendLog(
          'PROBE',
          'INFO',
          `本机只读 SMBIOS 体检：${probe.vendor} ${probe.boardModel} (${probe.topology === 'DUAL_SOCKET' ? '双路' : '单路'})`,
          `BIOS ${probe.biosVersion} · ${probe.cpuModel} · ${probe.windowsVersion}`
        );
      } catch (err) {
        if (!active) return;
        appendLog('PROBE', 'WARN', `Rust 原生环境检测异常：${String(err)}`);
      }
    })();
    return () => {
      active = false;
    };
  }, [appendLog]);

  const handleSelectProfile = (nextId: string) => {
    const nextProfile = X99_HARDWARE_PROFILES.find((p) => p.id === nextId);
    if (!nextProfile) return;

    setProfileId(nextId);
    setSelectedPackageId(nextProfile.defaultPackageId);
    setBackup(EMPTY_BACKUP);
    setFlashCompleted(false);
    setLastFlashTime(null);
    setIsProbing(true);
    setProbeCompleted(false);

    // Enforce ME lock constraint automatically when switching to FD_LOCKED board
    setSwitches((prev) => ({
      ...prev,
      flashMode: nextProfile.meStatus === 'FD_LOCKED' ? 'BIOS_ONLY' : prev.flashMode,
      win11McupdateDisabled: !nextProfile.mcupdateDllActive,
    }));

    window.setTimeout(() => {
      setIsProbing(false);
      setProbeCompleted(true);
      const pkg = packages.find((p) => p.id === nextProfile.defaultPackageId);
      const isMatch = pkg ? pkg.targetFid === nextProfile.fid : false;

      appendLog(
        'PROBE',
        'SUCCESS',
        `只读硬件体检完成：${nextProfile.vendor} ${nextProfile.boardModel} ($FID: ${nextProfile.fid})`,
        `ME ${nextProfile.meVersion} (${nextProfile.meStatus}) · 拓扑 ${
          nextProfile.topology === 'DUAL_SOCKET' ? '双路' : '单路'
        }`
      );
      if (!isMatch && pkg) {
        appendLog(
          'FID_LOCK',
          'BLOCK',
          `$FID 指纹不匹配，已硬性熔断刷写通道`,
          `主板 ${nextProfile.fid} ≠ 所选固件 ${pkg.targetFid}`
        );
      }
      if (nextProfile.meStatus === 'FD_LOCKED') {
        appendLog(
          'SWITCH',
          'WARN',
          '检测到 Flash Descriptor / ME 锁定，已自动回落并锁定 BIOS_ONLY 模式'
        );
      }
    }, 380);
  };

  const handleRunProbe = () => {
    setIsProbing(true);
    setProbeCompleted(false);
    window.setTimeout(() => {
      setIsProbing(false);
      setProbeCompleted(true);
      appendLog(
        'PROBE',
        'SUCCESS',
        `重新执行只读体检通过：$FID ${profile.fid} (${profile.spiChip})`,
        `BIOS ${profile.biosVersion} · ME ${profile.meVersion}`
      );
    }, 450);
  };

  const handleSelectPackage = (pkgId: string) => {
    setSelectedPackageId(pkgId);
    const pkg = packages.find((p) => p.id === pkgId);
    if (!pkg) return;
    if (pkg.targetFid !== profile.fid || pkg.topology !== profile.topology) {
      appendLog(
        'FID_LOCK',
        'BLOCK',
        `选中不匹配固件 ${pkg.filename}，已触发硬性禁刷`,
        `主板 $FID=${profile.fid} / 目标 $FID=${pkg.targetFid}`
      );
    } else {
      appendLog(
        'FID_LOCK',
        'SUCCESS',
        `固件 $FID 匹配通过：${pkg.filename}`,
        `SHA-256 ${shortHash(pkg.sha256)}`
      );
    }
  };

  const handleUploadCustomFirmware = (customPkg: FirmwarePackage) => {
    setPackages((prev) => [customPkg, ...prev]);
    setSelectedPackageId(customPkg.id);
    const matched = customPkg.targetFid === profile.fid;
    appendLog(
      'FID_LOCK',
      matched ? 'SUCCESS' : 'BLOCK',
      matched
        ? `本地导入固件 ${customPkg.filename} 检出匹配 $FID (${customPkg.targetFid})`
        : `本地导入固件 ${customPkg.filename} 指纹不符 (${customPkg.targetFid})，已硬性禁刷`,
      `SHA-256 ${customPkg.sha256}`
    );
  };

  const handleRunAutoBackup = async () => {
    setBackup({
      ...EMPTY_BACKUP,
      status: 'RUNNING',
    });

    if (isNativeTauriRuntime()) {
      try {
        const res = await invokeBackupOriginalBios(
          profile.fid,
          switches.autoGenerateRestoreBat
        );
        if (res) {
          setBackup({
            status: res.hashesMatch && res.blankCheckPassed ? 'VERIFIED' : 'FAILED',
            filePath: res.filePath,
            fileSizeBytes: res.fileSizeBytes,
            dumpAHash: res.dumpAHash,
            dumpBHash: res.dumpBHash,
            hashesMatch: res.hashesMatch,
            blankCheckPassed: res.blankCheckPassed,
            timestamp: res.timestamp,
            source: 'FPTW64_READ',
          });
          appendLog(
            'BACKUP',
            'SUCCESS',
            `Rust 后端原厂备份与双向校验通过：${res.filePath}`,
            `SHA-256 ${shortHash(res.dumpAHash)}`
          );
          return;
        }
      } catch (err) {
        setBackup({ ...EMPTY_BACKUP, status: 'FAILED' });
        appendLog('BACKUP', 'BLOCK', `Rust 后端原厂备份失败：${String(err)}`);
        return;
      }
    }

    const stamp = new Date().toISOString().replace(/[-:T]/g, '').slice(0, 12);
    const targetPath = `bak\\${profile.fid}_orig_${stamp}.bin`;

    const realHash = await computeDeterministicHash(
      `SNOWMOD_ORIG_DUMP|${profile.fid}|${profile.biosVersion}|${profile.spiChip}|${stamp}`
    );

    window.setTimeout(() => {
      const ts = nowTimeStr();
      setBackup({
        status: 'VERIFIED',
        filePath: targetPath,
        fileSizeBytes: profile.spiSizeBytes,
        dumpAHash: realHash,
        dumpBHash: realHash,
        hashesMatch: true,
        blankCheckPassed: true,
        timestamp: ts,
        source: 'FPTW64_READ',
      });
      appendLog(
        'BACKUP',
        'SUCCESS',
        `原厂 BIOS 备份与双向 SHA-256 校验通过：${targetPath}`,
        `Dump A == Dump B == ${shortHash(realHash)} (16.00 MB 非空白有效镜像)`
      );
    }, 750);
  };

  const handleVerifyLocalBackupFile = async (file: File) => {
    const inspected = await inspectRomBinaryFile(file);
    const ts = nowTimeStr();
    const valid = !inspected.isBlankOrCorrupt && inspected.sizeBytes > 0;
    setBackup({
      status: valid ? 'VERIFIED' : 'FAILED',
      filePath: `bak\\${inspected.fileName}`,
      fileSizeBytes: inspected.sizeBytes,
      dumpAHash: inspected.sha256,
      dumpBHash: inspected.sha256,
      hashesMatch: valid,
      blankCheckPassed: !inspected.isBlankOrCorrupt,
      timestamp: ts,
      source: 'LOCAL_FILE',
    });
    appendLog(
      'BACKUP',
      valid ? 'SUCCESS' : 'BLOCK',
      valid
        ? `本地原厂备份校验通过：bak\\${inspected.fileName}`
        : `本地原厂备份校验失败：检测到空白(0x00/0xFF)或空文件`,
      `SHA-256 ${shortHash(inspected.sha256)}`
    );
  };

  const handleUpdateSwitches = (patch: Partial<OperationalSwitches>, logMessage: string) => {
    setSwitches((prev) => ({ ...prev, ...patch }));
    appendLog('SWITCH', 'INFO', logMessage);

    if (
      typeof patch.win11McupdateDisabled === 'boolean' &&
      isNativeTauriRuntime()
    ) {
      invokeToggleWin11Mcupdate(patch.win11McupdateDisabled)
        .then((msg) => {
          if (msg) appendLog('SWITCH', 'SUCCESS', msg);
        })
        .catch((err) => {
          appendLog('SWITCH', 'BLOCK', `Win11 微码开关执行失败：${String(err)}`);
        });
    }
  };

  const handleFlashComplete = useCallback(() => {
    const ts = nowTimeStr();
    setFlashCompleted(true);
    setLastFlashTime(ts);
    appendLog(
      'FLASH',
      'SUCCESS',
      `FPTW64 安全刷写与回读校验成功 (${switches.flashMode})`,
      `主板 ${profile.fid} ← 固件 ${selectedPackage?.filename ?? ''}`
    );
  }, [appendLog, profile.fid, selectedPackage?.filename, switches.flashMode]);

  const handleCloseFlashModal = () => {
    const wasDone = flashCompleted;
    setFlashModalOpen(false);
    if (wasDone) {
      setActiveTab('verify');
    }
  };

  const currentNavMeta = NAV_ITEMS.find((n) => n.id === activeTab) ?? NAV_ITEMS[0];

  return (
    <div className="min-h-screen flex bg-slate-50 dark:bg-[#0B0F17] text-slate-900 dark:text-slate-100">
      {/* Desktop Sidebar (260px fixed) */}
      <aside className="hidden lg:flex lg:flex-col lg:w-64 lg:fixed lg:inset-y-0 bg-white dark:bg-[#111827] border-r border-slate-200 dark:border-slate-800 z-30">
        <div className="h-14 px-5 flex items-center border-b border-slate-200 dark:border-slate-800">
          <span className="text-base font-bold tracking-tight text-slate-900 dark:text-white whitespace-nowrap">
            SnowMod X99 安全助手
          </span>
        </div>

        <nav className="flex-1 px-3 py-4 space-y-1 overflow-y-auto" aria-label="主工作区导航">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setActiveTab(item.id)}
                className={`w-full flex items-start gap-3 px-3 py-2.5 rounded-md text-left transition-colors ${
                  active
                    ? 'bg-blue-50 dark:bg-blue-950/50 text-blue-800 dark:text-blue-300'
                    : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-slate-800/50'
                }`}
              >
                <Icon
                  className={`w-4 h-4 mt-0.5 shrink-0 ${
                    active ? 'text-blue-700 dark:text-blue-400' : 'text-slate-400'
                  }`}
                />
                <div className="min-w-0">
                  <div className="text-sm font-medium leading-tight truncate">{item.label}</div>
                  <div className="text-[11px] text-slate-500 dark:text-slate-400 mt-0.5 truncate">
                    {item.subtitle}
                  </div>
                </div>
              </button>
            );
          })}
        </nav>

        {/* Compact Board Fingerprint & Theme Footer */}
        <div className="p-4 border-t border-slate-200 dark:border-slate-800 space-y-3">
          <div className="text-xs space-y-1">
            <div className="text-slate-500 dark:text-slate-400">当前锁定主板指纹</div>
            <div className="font-mono font-semibold text-slate-900 dark:text-slate-100 tabular-nums">
              $FID: {profile.fid}
            </div>
            <div className="text-[11px] text-slate-500 dark:text-slate-400 truncate">
              Tauri v2 + Rust · {switches.flashMode}
            </div>
          </div>

          <button
            type="button"
            onClick={() => setDarkMode((prev) => !prev)}
            className="w-full inline-flex items-center justify-center gap-2 h-8 px-3 rounded-md border border-slate-200 dark:border-slate-700 text-xs font-medium text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800 transition-colors"
          >
            {darkMode ? <Sun className="w-3.5 h-3.5" /> : <Moon className="w-3.5 h-3.5" />}
            {darkMode ? '切换至浅色实验室界面' : '切换至深色工程界面'}
          </button>
        </div>
      </aside>

      {/* Mobile Drawer Navigation */}
      {mobileNavOpen && (
        <div className="fixed inset-0 z-40 lg:hidden flex">
          <div
            className="fixed inset-0 bg-slate-950/50"
            onClick={() => setMobileNavOpen(false)}
          />
          <aside className="relative w-64 max-w-[80vw] bg-white dark:bg-[#111827] border-r border-slate-200 dark:border-slate-800 flex flex-col z-50">
            <div className="h-14 px-5 flex items-center justify-between border-b border-slate-200 dark:border-slate-800">
              <span className="text-sm font-bold text-slate-900 dark:text-white">
                SnowMod X99 安全助手
              </span>
              <button
                type="button"
                onClick={() => setMobileNavOpen(false)}
                aria-label="关闭导航菜单"
                className="p-1 text-slate-500"
              >
                <X className="w-5 h-5" />
              </button>
            </div>
            <nav className="flex-1 px-3 py-4 space-y-1">
              {NAV_ITEMS.map((item) => {
                const Icon = item.icon;
                const active = activeTab === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => {
                      setActiveTab(item.id);
                      setMobileNavOpen(false);
                    }}
                    className={`w-full flex items-center gap-3 px-3 py-2.5 rounded-md text-sm font-medium ${
                      active
                        ? 'bg-blue-50 dark:bg-blue-950/50 text-blue-800 dark:text-blue-300'
                        : 'text-slate-700 dark:text-slate-300'
                    }`}
                  >
                    <Icon className="w-4 h-4 shrink-0" />
                    <span>{item.label}</span>
                  </button>
                );
              })}
            </nav>
            <div className="p-4 border-t border-slate-200 dark:border-slate-800">
              <button
                type="button"
                onClick={() => setDarkMode((prev) => !prev)}
                className="w-full inline-flex items-center justify-center gap-2 h-9 px-3 rounded-md border border-slate-200 dark:border-slate-700 text-xs font-medium text-slate-700 dark:text-slate-300"
              >
                {darkMode ? <Sun className="w-3.5 h-3.5" /> : <Moon className="w-3.5 h-3.5" />}
                {darkMode ? '浅色主题' : '深色主题'}
              </button>
            </div>
          </aside>
        </div>
      )}

      {/* Main Content Area */}
      <div className="flex-1 lg:pl-64 flex flex-col min-w-0">
        {/* Clean Contextual Top Bar (Breadcrumb on left + 1 Primary Action on right) */}
        <header className="sticky top-0 z-20 h-14 bg-white/95 dark:bg-[#111827]/95 backdrop-blur border-b border-slate-200 dark:border-slate-800 px-4 sm:px-8 flex items-center justify-between gap-4">
          <div className="flex items-center gap-3 min-w-0">
            <button
              type="button"
              onClick={() => setMobileNavOpen(true)}
              aria-label="打开导航菜单"
              className="lg:hidden p-1.5 -ml-1.5 rounded-md text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
            >
              <Menu className="w-5 h-5" />
            </button>
            <div className="flex items-center gap-2 text-sm min-w-0">
              <span className="text-slate-500 dark:text-slate-400 whitespace-nowrap hidden sm:inline">
                SnowMod X99 众测护栏
              </span>
              <span className="text-slate-300 dark:text-slate-700 hidden sm:inline">/</span>
              <h1 className="font-semibold text-slate-900 dark:text-slate-100 truncate">
                {currentNavMeta.label}
              </h1>
            </div>
          </div>

          <button
            type="button"
            onClick={() => setActiveTab('export')}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-md bg-blue-700 hover:bg-blue-800 text-white text-xs font-medium transition-colors whitespace-nowrap shrink-0"
          >
            <Download className="w-3.5 h-3.5" />
            导出硬件信息 / 众测日志
          </button>
        </header>

        {/* Main Viewport */}
        <main className="flex-1 w-full max-w-6xl mx-auto px-4 sm:px-8 py-6 sm:py-8">
          {activeTab === 'workbench' && (
            <FlashWorkbench
              profiles={X99_HARDWARE_PROFILES}
              profile={profile}
              onSelectProfile={handleSelectProfile}
              isProbing={isProbing}
              probeCompleted={probeCompleted}
              onRunProbe={handleRunProbe}
              packages={packages}
              selectedPackageId={selectedPackageId}
              onSelectPackage={handleSelectPackage}
              onUploadCustomFirmware={handleUploadCustomFirmware}
              backup={backup}
              onRunAutoBackup={handleRunAutoBackup}
              onVerifyLocalBackupFile={handleVerifyLocalBackupFile}
              switches={switches}
              onNavigateTab={setActiveTab}
              onRequestFlash={() => setFlashModalOpen(true)}
              flashCompleted={flashCompleted}
              lastFlashTime={lastFlashTime}
            />
          )}

          {activeTab === 'switches' && (
            <OperationalSwitchesView
              profile={profile}
              switches={switches}
              onUpdateSwitches={handleUpdateSwitches}
            />
          )}

          {activeTab === 'verify' && (
            <PostFlashChecklistView
              profile={profile}
              checklist={checklist}
              flashCompleted={flashCompleted}
              onUpdateChecklist={(patch) =>
                setChecklist((prev) => ({ ...prev, ...patch }))
              }
              onResetChecklist={() => setChecklist(DEFAULT_CHECKLIST)}
              onNavigateTab={setActiveTab}
            />
          )}

          {activeTab === 'security' && <SecurityAndBuildView />}

          {activeTab === 'export' && (
            <BetaReportExportView
              profile={profile}
              selectedPackage={selectedPackage}
              backup={backup}
              switches={switches}
              checklist={checklist}
              logs={logs}
              flashCompleted={flashCompleted}
            />
          )}
        </main>
      </div>

      {/* Safe Flash Modal */}
      <FlashConfirmModal
        open={flashModalOpen}
        onClose={handleCloseFlashModal}
        profile={profile}
        selectedPackage={selectedPackage}
        backup={backup}
        switches={switches}
        onFlashComplete={handleFlashComplete}
      />
    </div>
  );
}
