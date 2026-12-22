import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { LucideIcon } from 'lucide-react';
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Copy,
  Cpu,
  FileText,
  FolderOpen,
  Gauge,
  Github,
  Image as ImageIcon,
  Loader2,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  XCircle,
} from 'lucide-react';
import {
  asGateError,
  invokeArmFlash,
  invokeBackupOriginalBios,
  invokeBindArtifact,
  invokeCheckLatestRelease,
  invokeCheckRuntimeEnv,
  invokeCleanupPmxdrvService,
  invokeDisableVbsTemporarily,
  invokeDownloadVariant,
  invokeExecuteGuardedFlash,
  invokeExportDiagnosticReport,
  invokeGetGithubMirrors,
  invokeGetManifest,
  invokeGetMicrocodeStatus,
  invokeGetSnapshot,
  invokeGetSystemGuardStatus,
  invokeOpenBackupDirectory,
  invokeOpenDownloadDirectory,
  invokeOpenExternalUrl,
  invokePickFirmwareFile,
  invokeProbeGithubMirrors,
  invokeProbeHardware,
  invokeRebootWindowsNow,
  invokeRefreshManifest,
  invokeRelaunchAsAdmin,
  invokeResetSession,
  invokeRestoreVbsFromSnapshot,
  invokeSampleAllCoreTurbo,
  invokeSetFidOverride,
  invokeSetFlashMode,
  invokeSetMicrocodeBypass,
  isNativeTauriRuntime,
  listenFlashCloseBlocked,
  listenVariantDownloadProgress,
} from './services/tauriBridge';
import type {
  FlasherSnapshot,
  GateError,
  GithubMirrorInfo,
  LatestReleaseInfo,
  Manifest,
  ManifestBoard,
  MicrocodeStatus,
  MirrorProbeResult,
  RuntimeEnvStatus,
  SystemGuardStatus,
  TurboSampleResult,
  VariantDownloadProgress,
} from './types/session';
import { SystemGuardCard, VbsRecoveryBanner } from './components/SystemGuardPanel';
import { formatBytes, shortHash } from './utils/cryptoAndBinary';
import { groupBoardVariants, type VariantBadge } from './utils/variantLabels';
import BiosInspectorAndPresetsView from './components/BiosInspectorAndPresetsView';
import BiosLogoEditorView from './components/BiosLogoEditorView';
import { OperationProgressMeter, useOperationProgress } from './components/OperationProgress';
import PageHelp, { PageHelpToggle } from './components/PageHelp';
import { PAGE_HELP } from './data/pageHelp';

const STAGE_LABEL: Record<string, string> = {
  new: '尚未检测',
  probed: '已完成硬件检测',
  artifactBound: '已绑定目标固件',
  backupVerified: '已完成当前 BIOS 备份',
  armed: '已解锁待刷写',
  complete: '刷写并回读校验通过',
  failed: '刷写未通过或校验异常',
};

const STEP_NAMES = ['01 只读检测', '02 固件校验', '03 当前备份', '04 解锁刷写', '05 刷写结果'];
const DEFAULT_MANIFEST_URL = 'https://raw.githubusercontent.com/snow930/SnowMod-X99BIOS/main/manifest.json';
const RELEASE_URL = 'https://github.com/snow930/SnowMod-X99-Safe-Flasher/releases/latest';

type WorkbenchTab = 'flash' | 'bios_setup' | 'logo';

const WORKBENCH_TABS: { id: WorkbenchTab; label: string; Icon: LucideIcon }[] = [
  { id: 'flash', label: '安全刷写与检测', Icon: ShieldCheck },
  { id: 'bios_setup', label: 'BIOS 信息与菜单预设', Icon: SlidersHorizontal },
  { id: 'logo', label: '开机 Logo 修改', Icon: ImageIcon },
];

const FLASH_PAGE_HELP = [
  PAGE_HELP.flash01,
  PAGE_HELP.flash02,
  PAGE_HELP.flash03,
  PAGE_HELP.flash04,
  PAGE_HELP.flash05,
] as const;

const POST_FLASH_CHECKLIST = [
  '彻底断电：关机后拔掉电源线等待 10 秒再插电开机（必要时短接清 CMOS），让新固件配置完整生效。',
  '进 BIOS 按 F9 载入优化默认值（Load Optimized Defaults），核对 Above 4G Decoding、Resizable BAR 与引导顺序后 F10 保存。',
  '进系统后在「01 只读检测」点「测全核睿频 (2s)」或用 CPU-Z / HWiNFO 核验全核频率、GPU-Z 确认 Resizable BAR 已开启。',
  '若使用甜点版（关闭 CSM）且搭配无 GOP 老显卡无法亮屏，请使用编程器刷入同板型 *_DEF.ROM 兼容版。',
];

const BADGE_STYLE: Record<VariantBadge['tone'], string> = {
  emerald: 'bg-emerald-100 text-emerald-800',
  blue: 'bg-blue-100 text-blue-800',
  amber: 'bg-amber-100 text-amber-800',
  slate: 'bg-slate-200 text-slate-700',
};

const MC_PANEL_STYLE: Record<string, string> = {
  ok: 'border-emerald-200 bg-emerald-50/70',
  warn: 'border-amber-200 bg-amber-50/70',
  error: 'border-red-200 bg-red-50/70',
  info: 'border-slate-200 bg-slate-50',
};

const MC_PILL_STYLE: Record<string, string> = {
  ok: 'bg-emerald-100 text-emerald-800',
  warn: 'bg-amber-100 text-amber-800',
  error: 'bg-red-100 text-red-800',
  info: 'bg-slate-200 text-slate-700',
};

const DLL_STATE_LABEL: Record<string, string> = {
  BYPASSED_SIGNED: '已启用安全旁路（微软签名占位）',
  STOCK_INTEL: '原厂 Intel 微码文件',
  MISSING_DANGER: '高危：微码 DLL 缺失',
  UNKNOWN: '未知',
};

const ME_STATUS_LABEL: Record<string, { text: string; tone: string }> = {
  UNLOCKED: { text: '已解锁（可读写）', tone: 'text-emerald-700' },
  FD_LOCKED: { text: '已锁定（仅限 BIOS 区）', tone: 'text-amber-700' },
  UNKNOWN: { text: '未知（保守限 BIOS 区）', tone: 'text-slate-600' },
};

const BOARD_STATUS_LABEL: Record<string, { text: string; style: string }> = {
  verified: { text: '已实机验证', style: 'bg-emerald-100 text-emerald-800' },
  community: { text: '社区已实测', style: 'bg-blue-100 text-blue-800' },
  untested: { text: '未实机测试', style: 'bg-amber-100 text-amber-800' },
};

const MEMORY_LABEL: Record<string, string> = {
  ANY: 'DDR4 / DDR3 通用',
  DDR4: '仅限 DDR4',
  DDR3: '仅限 DDR3',
};

const EVENT_LEVEL_LABEL: Record<string, string> = {
  INFO: '信息',
  SUCCESS: '成功',
  BLOCK: '拦截',
  WARN: '警告',
};

function stepReached(snap: FlasherSnapshot | null, index: number): boolean {
  if (!snap) return false;
  if (index === 0) return Boolean(snap.probe);
  if (index === 1) return Boolean(snap.artifact);
  if (index === 2) return Boolean(snap.backup);
  if (index === 3) return Boolean(snap.armed) || snap.stage === 'complete' || snap.stage === 'failed';
  return snap.stage === 'complete' || snap.stage === 'failed';
}

function formatManifestDate(iso: string): string {
  if (!iso) return '未知';
  return iso.slice(0, 10);
}

function imageKindText(kind: string): string {
  if (kind === '16MB_FULL') return '16 MB 整片（含 IFD/ME）';
  if (kind === '8MB_BIOS_ONLY') return '8 MB 纯 BIOS 区';
  return kind || '未知结构';
}

function matchProductRegex(regexText: string | null, boardModel: string): boolean {
  if (!regexText || !boardModel) return false;
  try {
    return new RegExp(regexText, 'i').test(boardModel);
  } catch {
    return false;
  }
}

function GateRow({ gate }: { gate: FlasherSnapshot['gates'][number] }) {
  return (
    <li className="flex items-start justify-between gap-3 py-2 text-xs">
      <span className="flex items-start gap-1.5 text-slate-700">
        {gate.ok ? (
          <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-emerald-600" />
        ) : (
          <XCircle className="mt-0.5 h-4 w-4 shrink-0 text-red-600" />
        )}
        <span>
          <span className="font-medium text-slate-900">{gate.label}</span>
          <span className="text-slate-500"> · {gate.detail}</span>
        </span>
      </span>
      <span className={'shrink-0 font-medium ' + (gate.ok ? 'text-emerald-700' : 'text-red-700')}>
        {gate.ok ? '通过' : '阻断'}
      </span>
    </li>
  );
}

export default function App() {
  const [snap, setSnap] = useState<FlasherSnapshot | null>(null);
  const [env, setEnv] = useState<RuntimeEnvStatus | null>(null);
  const [latestRelease, setLatestRelease] = useState<LatestReleaseInfo | null>(null);
  const [updateChecking, setUpdateChecking] = useState(false);
  const [updateCheckMessage, setUpdateCheckMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<GateError | null>(null);
  const [closeBlockedNotice, setCloseBlockedNotice] = useState<string | null>(null);
  const [downloadProgress, setDownloadProgress] = useState<VariantDownloadProgress | null>(null);
  const [mirrorId, setMirrorId] = useState('auto');
  const [mirrors, setMirrors] = useState<GithubMirrorInfo[]>([]);
  const [mirrorProbes, setMirrorProbes] = useState<MirrorProbeResult[]>([]);
  const [mirrorProbing, setMirrorProbing] = useState(false);
  const [fwPath, setFwPath] = useState('');
  const [typedFid, setTypedFid] = useState('');
  const [powerConfirmed, setPowerConfirmed] = useState(false);
  const [manifest, setManifest] = useState<Manifest | null>(null);
  const [manifestFilter, setManifestFilter] = useState('');
  const [onlySameFid, setOnlySameFid] = useState(false);
  const [selectedBoardId, setSelectedBoardId] = useState('');
  const [userTouchedBoard, setUserTouchedBoard] = useState(false);
  const [microcode, setMicrocode] = useState<MicrocodeStatus | null>(null);
  const [turboSample, setTurboSample] = useState<TurboSampleResult | null>(null);
  const [activeTab, setActiveTab] = useState<WorkbenchTab>('flash');
  const [workbenchRomPath, setWorkbenchRomPath] = useState('');
  const [isProbing, setIsProbing] = useState(false);
  const [postChecklist, setPostChecklist] = useState<boolean[]>(() =>
    POST_FLASH_CHECKLIST.map(() => false)
  );
  const [diagNotice, setDiagNotice] = useState<string | null>(null);
  const [copiedSummary, setCopiedSummary] = useState(false);
  const [systemGuard, setSystemGuard] = useState<SystemGuardStatus | null>(null);
  const [guardNotice, setGuardNotice] = useState<string | null>(null);
  const [guardNeedsReboot, setGuardNeedsReboot] = useState(false);
  const [copiedErr103, setCopiedErr103] = useState(false);
  const didAutoProbeRef = useRef(false);
  const lastBoundPathRef = useRef<string | null>(null);
  const [flashStep, setFlashStep] = useState(0);
  const operationProgress = useOperationProgress(Boolean(busy) || isProbing || mirrorProbing);

  const run = useCallback(async (label: string, action: () => Promise<FlasherSnapshot>) => {
    setBusy(label);
    setError(null);
    setCloseBlockedNotice(null);
    try {
      setSnap(await action());
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setBusy(null);
    }
  }, []);

  const refreshSystemGuard = useCallback(async () => {
    try {
      const next = await invokeGetSystemGuardStatus();
      setSystemGuard(next);
      if (next.needsReboot) setGuardNeedsReboot(true);
    } catch {
      // ignore secondary guard probe error
    }
  }, []);

  const handleDisableVbs = useCallback(async () => {
    const ok = window.confirm(
      '即将把当前的「内存完整性(HVCI)」与「易受攻击驱动程序阻止列表」原始值保存为快照，然后临时关闭它们。\n\n' +
        '注意事项：\n' +
        '1. 变更需要重启 Windows 后生效；\n' +
        '2. 若已开启 BitLocker，请在重启前先暂停保护或备好 48 位恢复密钥；\n' +
        '3. 刷写完成后请回到本工具点击「恢复原设置」并重启（部分反作弊游戏如 Vanguard 要求开启）。\n\n是否继续？'
    );
    if (!ok) return;
    setBusy('正在保存快照并临时关闭内核隔离…');
    setError(null);
    setGuardNotice(null);
    try {
      const res = await invokeDisableVbsTemporarily();
      setSystemGuard(res.status);
      setGuardNotice(res.message);
      setGuardNeedsReboot(res.needsReboot);
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setBusy(null);
    }
  }, []);

  const handleRestoreVbs = useCallback(async () => {
    setBusy('正在按快照恢复内核隔离设置…');
    setError(null);
    setGuardNotice(null);
    try {
      const res = await invokeRestoreVbsFromSnapshot();
      setSystemGuard(res.status);
      setGuardNotice(res.message);
      setGuardNeedsReboot(res.needsReboot);
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setBusy(null);
    }
  }, []);

  const handleCleanupPmxdrv = useCallback(async () => {
    setBusy('正在清理残留 pmxdrv 服务…');
    setError(null);
    setGuardNotice(null);
    try {
      const res = await invokeCleanupPmxdrvService();
      setSystemGuard(res.status);
      setGuardNotice(res.message);
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setBusy(null);
    }
  }, []);

  const handleRebootNow = useCallback(async () => {
    if (!window.confirm('确认现在立即重启 Windows（3 秒后开始重启）？请确保已保存所有未保存的工作。')) {
      return;
    }
    setBusy('正在触发 Windows 重启…');
    setError(null);
    try {
      await invokeRebootWindowsNow();
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setBusy(null);
    }
  }, []);

  const handleCopyError103Report = useCallback(async (rawOutput: string) => {
    const p = snap?.probe;
    const text = [
      '### FPTW64 Error 103 闪存芯片未收录反馈',
      `- SnowMod 助手版本: ${env?.appVersion ?? '未知'}`,
      `- 主板: ${p ? `${p.vendor} ${p.boardModel}` : '未知'}`,
      `- BIOS 版本: ${p?.biosVersion ?? '未知'} (${p?.biosDate ?? '-'})`,
      `- CPU: ${p?.cpuModel ?? '未知'}`,
      `- 系统: ${p?.windowsVersion ?? '未知'}`,
      '- 芯片型号（若已用 AFUWINGUI / 编程器只读查到请填写）: ',
      '',
      '```text',
      rawOutput.trim() || '(无原始输出)',
      '```',
    ].join('\n');
    try {
      await navigator.clipboard.writeText(text);
      setCopiedErr103(true);
      window.setTimeout(() => setCopiedErr103(false), 2500);
    } catch {
      setDiagNotice('无法写入剪贴板，请手动展开原始输出复制。');
    }
  }, [env?.appVersion, snap?.probe]);

  const handleProbeHardware = useCallback(async () => {
    setIsProbing(true);
    setBusy('正在只读硬件检测…');
    setError(null);
    setUserTouchedBoard(false);
    setSelectedBoardId('');
    setTurboSample(null);
    setTypedFid('');
    setPowerConfirmed(false);
    try {
      setSnap(await invokeProbeHardware());
      try {
        setMicrocode(await invokeGetMicrocodeStatus());
      } catch {
        // ignore secondary probe error
      }
      await refreshSystemGuard();
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setIsProbing(false);
      setBusy(null);
    }
  }, [refreshSystemGuard]);

  useEffect(() => {
    if (!isNativeTauriRuntime()) {
      setError({ code: 'not_tauri', message: '当前是浏览器预览，请用 Tauri 桌面程序运行本工具。' });
      return;
    }
    let cancelled = false;
    (async () => {
      try {
        const initialSnap = await invokeGetSnapshot();
        if (cancelled) return;
        setSnap(initialSnap);
        const loadedEnv = await invokeCheckRuntimeEnv();
        if (cancelled) return;
        setEnv(loadedEnv);
        const loadedManifest = await invokeGetManifest();
        if (cancelled) return;
        setManifest(loadedManifest);
        const loadedMicrocode = await invokeGetMicrocodeStatus();
        if (cancelled) return;
        setMicrocode(loadedMicrocode);
        try {
          const loadedGuard = await invokeGetSystemGuardStatus();
          if (!cancelled) setSystemGuard(loadedGuard);
        } catch {
          // ignore secondary guard probe error
        }
        if (!didAutoProbeRef.current && !initialSnap.probe) {
          didAutoProbeRef.current = true;
          await handleProbeHardware();
        }
        invokeCheckLatestRelease()
          .then((rel) => {
            if (!cancelled && rel) setLatestRelease(rel);
          })
          .catch(() => {});
      } catch (e) {
        if (!cancelled) setError(asGateError(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [handleProbeHardware]);

  useEffect(() => {
    let disposed = false;
    let unlistenDownload: (() => void) | null = null;
    let unlistenClose: (() => void) | null = null;
    listenVariantDownloadProgress((progress) => {
      if (!disposed) setDownloadProgress(progress);
    })
      .then((fn) => {
        if (disposed) fn();
        else unlistenDownload = fn;
      })
      .catch(() => {});
    listenFlashCloseBlocked((msg) => {
      if (!disposed) setCloseBlockedNotice(msg);
    })
      .then((fn) => {
        if (disposed) fn();
        else unlistenClose = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlistenDownload?.();
      unlistenClose?.();
    };
  }, []);

  useEffect(() => {
    if (!isNativeTauriRuntime()) return;
    invokeGetGithubMirrors()
      .then(setMirrors)
      .catch(() => {});
    invokeProbeGithubMirrors(DEFAULT_MANIFEST_URL)
      .then((res) => {
        setMirrorProbes(res);
        const best = res.find((p) => p.ok);
        if (best) setMirrorId(best.id);
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    const path = snap?.artifact?.path ?? null;
    if (!path) return;
    if (lastBoundPathRef.current !== path) {
      lastBoundPathRef.current = path;
      setWorkbenchRomPath(path);
      setTypedFid('');
      setPowerConfirmed(false);
    }
  }, [snap?.artifact?.path]);

  useEffect(() => {
    const stage = snap?.stage;
    if (!stage) return;
    const map: Record<string, number> = {
      new: 0,
      probed: 0,
      artifactBound: 2,
      backupVerified: 3,
      armed: 3,
      complete: 4,
      failed: 4,
    };
    if (typeof map[stage] === 'number') setFlashStep(map[stage]);
  }, [snap?.stage]);

  useEffect(() => {
    window.scrollTo({ top: 0, behavior: 'smooth' });
  }, [flashStep]);

  const probe = snap?.probe ?? null;

  const sameFidCandidates = useMemo<ManifestBoard[]>(() => {
    if (!manifest || !probe?.fid) return [];
    const pf = probe.fid.toUpperCase();
    return manifest.boards.filter((b) => b.fid && b.fid.toUpperCase() === pf);
  }, [manifest, probe?.fid]);

  // 自动按 $FID + 主板名正则匹配候选板型，避免换板重测后残留过期板型
  useEffect(() => {
    if (userTouchedBoard) return;
    if (!manifest || !probe?.fid || sameFidCandidates.length === 0) {
      setSelectedBoardId('');
      return;
    }
    setOnlySameFid(true);
    if (sameFidCandidates.length === 1) {
      setSelectedBoardId(sameFidCandidates[0].id);
      return;
    }
    const regexMatched = sameFidCandidates.filter((b) =>
      matchProductRegex(b.expectedProductRegex, probe.boardModel)
    );
    if (regexMatched.length === 1) {
      setSelectedBoardId(regexMatched[0].id);
    } else {
      setSelectedBoardId((cur) =>
        sameFidCandidates.some((c) => c.id === cur) ? cur : ''
      );
    }
  }, [manifest, probe?.boardModel, probe?.fid, sameFidCandidates, userTouchedBoard]);

  const gatesOk = Boolean(snap && snap.gates.every((g) => g.ok));
  const isSameFid = (bFid: string | null) =>
    Boolean(probe?.fid && bFid && bFid.toUpperCase() === probe.fid.toUpperCase());
  const manifestPool = manifest
    ? manifest.boards.filter((b) => !onlySameFid || !probe?.fid || isSameFid(b.fid))
    : [];
  const visibleBoards = manifestPool
    .filter(
      (b) =>
        !manifestFilter ||
        b.name.toLowerCase().includes(manifestFilter.toLowerCase()) ||
        (b.fid ?? '').toUpperCase().includes(manifestFilter.toUpperCase())
    )
    .sort((a, b) => Number(isSameFid(b.fid)) - Number(isSameFid(a.fid)));
  const selectedBoard = manifest?.boards.find((b) => b.id === selectedBoardId) ?? null;
  const downloadPercent = downloadProgress
    ? Math.min(
        100,
        Math.round((downloadProgress.downloadedBytes / Math.max(1, downloadProgress.totalBytes)) * 100)
      )
    : 0;
  const bestMirror = mirrorProbes.find((p) => p.ok) ?? null;

  const handleRefreshManifest = async () => {
    setBusy('正在刷新在线清单…');
    setError(null);
    try {
      setManifest(await invokeRefreshManifest(DEFAULT_MANIFEST_URL, mirrorId));
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setBusy(null);
    }
  };

  const handleBindModifiedRom = useCallback(async (newPath: string) => {
    setBusy('正在校验并绑定修改版固件…');
    setError(null);
    try {
      setSnap(await invokeBindArtifact(newPath));
      setWorkbenchRomPath(newPath);
      setActiveTab('flash');
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setBusy(null);
    }
  }, []);

  const openWorkbenchTab = (tab: 'bios_setup' | 'logo', path?: string) => {
    if (path) setWorkbenchRomPath(path);
    setActiveTab(tab);
  };

  const handleMicrocodeAction = async (action: 'enable' | 'restore' | 'repair') => {
    const label =
      action === 'enable'
        ? '正在写入微软签名微码旁路…'
        : action === 'repair'
          ? '正在修复缺失的微码 DLL…'
          : '正在还原原厂 Intel 微码…';
    setBusy(label);
    setError(null);
    try {
      setMicrocode(await invokeSetMicrocodeBypass(action));
      setTurboSample(null);
      setSnap(await invokeGetSnapshot());
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setBusy(null);
    }
  };

  const handleSampleTurbo = async () => {
    setBusy('正在执行 2 秒全核满载测频…');
    setError(null);
    try {
      setTurboSample(await invokeSampleAllCoreTurbo());
      setSnap(await invokeGetSnapshot());
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setBusy(null);
    }
  };

  const handleRelaunchAsAdmin = async () => {
    setBusy('正在请求管理员权限并重启…');
    setError(null);
    try {
      await invokeRelaunchAsAdmin();
    } catch (e) {
      setError(asGateError(e));
      setBusy(null);
    }
  };

  const handlePickLocalFile = async () => {
    setError(null);
    try {
      const picked = await invokePickFirmwareFile();
      if (!picked) return;
      setFwPath(picked);
      await run('正在校验固件并绑定…', () => invokeBindArtifact(picked));
    } catch (e) {
      setError(asGateError(e));
    }
  };

  const handleDownloadVariant = useCallback(
    async (boardId: string, variantName: string, totalBytes: number) => {
      setError(null);
      setBusy('正在下载并校验 ' + variantName + '…');
      setDownloadProgress({
        boardId,
        variantName,
        downloadedBytes: 0,
        totalBytes,
        phase: 'starting',
        message: '准备开始下载…',
      });
      try {
        setSnap(await invokeDownloadVariant(boardId, variantName, mirrorId));
        setDownloadProgress({
          boardId,
          variantName,
          downloadedBytes: totalBytes,
          totalBytes,
          phase: 'done',
          message: '下载完成，已通过 SHA-256 校验并绑定',
        });
      } catch (e) {
        const gate = asGateError(e);
        setError(gate);
        setDownloadProgress({
          boardId,
          variantName,
          downloadedBytes: 0,
          totalBytes,
          phase: 'error',
          message: gate.message + (gate.detail ? '：' + gate.detail : ''),
        });
      } finally {
        setBusy(null);
      }
    },
    [mirrorId]
  );

  const handleOpenDownloadDir = async () => {
    try {
      await invokeOpenDownloadDirectory();
    } catch (e) {
      setError(asGateError(e));
    }
  };

  const handleOpenBackupDir = async () => {
    try {
      await invokeOpenBackupDirectory();
    } catch (e) {
      setError(asGateError(e));
    }
  };

  const handleExportDiag = async () => {
    setDiagNotice(null);
    setError(null);
    try {
      const out = await invokeExportDiagnosticReport();
      if (out) setDiagNotice(`诊断报告已保存到 ${out}`);
    } catch (e) {
      setError(asGateError(e));
    }
  };

  const handleCopySummary = async () => {
    if (!snap) return;
    const lines = [
      `SnowMod 助手 v${env?.appVersion ?? '0.5.0-beta'}`,
      probe ? `主板: ${probe.vendor} ${probe.boardModel} | $FID: ${probe.fid ?? '-'} | 内存: ${probe.memorySummary}` : '',
      probe ? `CPU: ${probe.cpuModel} (${probe.socketCount} 路) | ME: ${probe.meVersion} (${probe.meStatus})` : '',
      probe
        ? `显卡: ${(probe.gpus ?? []).filter((g) => !g.isVirtual).map((g) => g.name).join(' / ') || '未检出'} | 引导: ${probe.firmwareType} / ${probe.systemDiskStyle}${probe.presetRecommendation ? ` | 推荐预设: ${probe.presetRecommendation.recommendedPreset} (${probe.presetRecommendation.confidence})` : ''}`
        : '',
      snap.artifact ? `目标固件: ${snap.artifact.fileName} (${snap.artifact.imageKind}, SHA-256 ${shortHash(snap.artifact.sha256)})` : '',
      snap.backup ? `备份: ${snap.backup.path} (${snap.backup.scope})` : '',
      snap.flash ? `刷写结果: success=${snap.flash.success}, verified=${snap.flash.verified}` : '',
    ].filter(Boolean);
    try {
      await navigator.clipboard.writeText(lines.join('\n'));
      setCopiedSummary(true);
      window.setTimeout(() => setCopiedSummary(false), 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  const handleProbeGithubMirrors = async () => {
    setMirrorProbing(true);
    try {
      const res = await invokeProbeGithubMirrors(DEFAULT_MANIFEST_URL);
      setMirrorProbes(res);
      const best = res.find((p) => p.ok);
      if (best) setMirrorId(best.id);
    } catch (e) {
      setError(asGateError(e));
    } finally {
      setMirrorProbing(false);
    }
  };

  const handleCheckUpdate = async () => {
    if (updateChecking) return;
    setUpdateChecking(true);
    setUpdateCheckMessage(null);
    try {
      const rel = await invokeCheckLatestRelease();
      if (!rel) {
        setUpdateCheckMessage('检测更新失败：无法连接 GitHub');
        return;
      }
      setLatestRelease(rel);
      if (rel.hasUpdate) {
        await invokeOpenExternalUrl(rel.downloadUrl ?? rel.releaseUrl);
        setUpdateCheckMessage(`发现新版本 v${rel.latestVersion}，已打开下载页面`);
      } else {
        setUpdateCheckMessage(`已是最新版本 v${rel.currentVersion}`);
      }
    } catch (e) {
      setUpdateCheckMessage('检测更新失败：' + asGateError(e).message);
    } finally {
      setUpdateChecking(false);
    }
  };

  const effectiveMcLevel =
    microcode && microcode.dllState !== 'MISSING_DANGER' && turboSample?.likelyUnlocked
      ? 'ok'
      : microcode?.verdictLevel ?? 'info';

  const effectiveMcTitle =
    microcode && microcode.dllState !== 'MISSING_DANGER' && turboSample?.likelyUnlocked
      ? `实测已生效 · 全核 ${(turboSample.peakAllCoreMhz / 1000).toFixed(2)} GHz（鸡血全核生效）`
      : microcode?.verdictTitle ?? '';

  const meInfo = ME_STATUS_LABEL[probe?.meStatus ?? 'UNKNOWN'] ?? ME_STATUS_LABEL.UNKNOWN;

  return (
    <div className="min-h-screen bg-slate-50 text-slate-900">
      <header className="border-b border-slate-200 bg-white px-6 pt-4">
        <div className="mx-auto max-w-5xl">
          <div className="flex flex-wrap items-center justify-between gap-4 pb-3">
            <div className="flex items-center gap-2">
              <ShieldCheck className="h-5 w-5 text-blue-700" />
              <h1 className="text-lg font-bold">SnowMod 助手</h1>
            </div>
            <div className="flex items-center gap-2 text-xs">
              <PageHelpToggle />
              <button
                type="button"
                onClick={() => {
                  invokeOpenExternalUrl(latestRelease?.releaseUrl ?? RELEASE_URL).catch((e) =>
                    setError(asGateError(e))
                  );
                }}
                title={
                  latestRelease?.hasUpdate
                    ? `发现新版本 v${latestRelease.latestVersion}，点击前往下载`
                    : '点击查看 GitHub Release 更新'
                }
                className={
                  'inline-flex items-center gap-1.5 rounded px-2 py-1 font-mono ' +
                  (latestRelease?.hasUpdate
                    ? 'border border-blue-300 bg-blue-50 text-blue-800 hover:bg-blue-100'
                    : 'bg-slate-100 text-slate-600 hover:bg-blue-50 hover:text-blue-700')
                }
              >
                <Github className="h-3.5 w-3.5" aria-hidden="true" />
                v{env?.appVersion ?? '0.5.0-beta'}
                {latestRelease?.hasUpdate && (
                  <span className="inline-flex items-center gap-1 rounded bg-blue-700 px-1.5 py-0.5 font-sans text-[10px] font-semibold text-white">
                    新版 v{latestRelease.latestVersion}
                  </span>
                )}
              </button>
              <button
                type="button"
                disabled={updateChecking}
                onClick={handleCheckUpdate}
                title="从 GitHub 拉取最新版本信息，有新版本会直接打开下载"
                className="inline-flex items-center gap-1 rounded border border-slate-200 bg-slate-50 px-2 py-1 font-medium text-slate-700 hover:border-blue-300 hover:bg-blue-50 hover:text-blue-800 disabled:cursor-wait disabled:opacity-60"
              >
                <RefreshCw className={'h-3.5 w-3.5' + (updateChecking ? ' animate-spin' : '')} />
                {updateChecking ? '检测中…' : '检测更新'}
              </button>
              {updateCheckMessage && (
                <span
                  className={
                    'text-[11px] ' +
                    (updateCheckMessage.includes('失败') ? 'text-red-600' : 'text-slate-600')
                  }
                >
                  {updateCheckMessage}
                </span>
              )}
              {env && (
                env.isAdmin ? (
                  <span className="inline-flex items-center gap-1 rounded border border-emerald-200 bg-emerald-50 px-2.5 py-1 font-medium text-emerald-700">
                    <ShieldCheck className="h-3.5 w-3.5" /> 管理员模式
                  </span>
                ) : (
                  <span className="inline-flex items-center gap-1 rounded border border-red-200 bg-red-50 px-2.5 py-1 font-medium text-red-700">
                    <ShieldAlert className="h-3.5 w-3.5" /> 当前非管理员
                  </span>
                )
              )}
            </div>
          </div>
          <nav className="-mb-px flex gap-1 overflow-x-auto" aria-label="工作台标签">
            {WORKBENCH_TABS.map((tab) => {
              const Icon = tab.Icon;
              const active = activeTab === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  disabled={Boolean(busy)}
                  onClick={() => setActiveTab(tab.id)}
                  className={
                    'inline-flex items-center gap-1.5 whitespace-nowrap border-b-2 px-3 py-2 text-xs font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-50 ' +
                    (active
                      ? 'border-blue-700 text-blue-800'
                      : 'border-transparent text-slate-500 hover:border-slate-300 hover:text-slate-800')
                  }
                >
                  <Icon className="h-3.5 w-3.5" /> {tab.label}
                </button>
              );
            })}
          </nav>
        </div>
      </header>

      <main className="mx-auto max-w-5xl space-y-4 p-6">
        {closeBlockedNotice && (
          <div className="flex items-center gap-2 rounded-lg border-2 border-red-400 bg-red-50 px-4 py-3 text-xs font-semibold text-red-900">
            <ShieldAlert className="h-4 w-4 shrink-0 text-red-600" />
            <span>{closeBlockedNotice}</span>
          </div>
        )}
        {isProbing && (
          <div className="flex flex-col items-center justify-center rounded-xl border-2 border-blue-300 bg-blue-50/95 px-6 py-8 text-center shadow-sm">
            <Loader2 className="h-10 w-10 animate-spin text-blue-600" />
            <div className="mt-3 text-lg font-bold tracking-tight text-blue-950">
              正在只读硬件检测…
            </div>
            <div className="mt-1.5 text-xs text-blue-800">
              正在安全读取主板 SMBIOS、SPI 闪存芯片、$FID 指纹与当前 BIOS 状态（纯只读，不会写入任何数据）
            </div>
            {operationProgress && <OperationProgressMeter progress={operationProgress} />}
          </div>
        )}
        {env && !env.isAdmin && (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-xs text-red-900">
            <div className="flex items-start gap-2">
              <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-red-600" />
              <div>
                <div className="font-semibold">需要管理员权限才能正常使用全部功能</div>
                <div className="mt-0.5 text-red-800">
                  SPI 芯片检测、BIOS 备份、安全刷写以及 Win11 微码安全旁路均需管理员权限；请点击右侧按钮立即提权重启。
                </div>
              </div>
            </div>
            <button
              type="button"
              disabled={!!busy}
              onClick={handleRelaunchAsAdmin}
              className="rounded-md bg-red-600 px-3 py-1.5 font-medium text-white hover:bg-red-700 disabled:opacity-50"
            >
              以管理员身份重新启动
            </button>
          </div>
        )}
        <VbsRecoveryBanner
          status={systemGuard}
          busy={Boolean(busy)}
          needsReboot={guardNeedsReboot}
          onRestore={handleRestoreVbs}
          onReboot={handleRebootNow}
        />
        {error && (
          <div className="flex items-start gap-2 rounded-lg border border-red-200 bg-red-50 p-4 text-xs text-red-900">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-red-600" />
            <div className="min-w-0 flex-1">
              <div className="text-sm font-semibold">{error.message}</div>
              {error.detail && <div className="mt-1 break-all text-red-800">{error.detail}</div>}
              <div className="mt-1 font-mono text-[10px] text-red-500">错误码：{error.code}</div>
            </div>
          </div>
        )}

        {activeTab === 'flash' ? (
          <>
            <section className="rounded-lg border border-slate-200 bg-white p-4">
              <div className="flex flex-wrap items-center gap-2">
                {STEP_NAMES.map((name, i) => (
                  <button
                    key={name}
                    type="button"
                    onClick={() => setFlashStep(i)}
                    className={
                      'rounded-md px-3 py-1.5 text-xs font-medium transition-colors ' +
                      (flashStep === i
                        ? 'bg-blue-700 text-white shadow-sm'
                        : stepReached(snap, i)
                          ? 'bg-emerald-50 text-emerald-800 hover:bg-emerald-100'
                          : 'bg-slate-100 text-slate-500 hover:bg-slate-200')
                    }
                  >
                    {flashStep === i ? '● ' : stepReached(snap, i) ? '✓ ' : '○ '}
                    {name}
                  </button>
                ))}
                <span className="ml-auto text-[11px] text-slate-400">点击页面切换</span>
              </div>
              {busy && !isProbing ? (
                <div className="mt-3 flex flex-col items-center justify-center rounded-lg border border-blue-200 bg-blue-50 px-4 py-3 text-center">
                  <Loader2 className="h-5 w-5 animate-spin text-blue-600" />
                  <span className="mt-1.5 text-sm font-semibold text-blue-900">{busy}</span>
                  {operationProgress && <OperationProgressMeter progress={operationProgress} />}
                </div>
              ) : (
                <p className="mt-3 text-sm font-semibold text-blue-800">
                  {isProbing
                    ? '正在只读硬件检测…'
                    : snap
                      ? STAGE_LABEL[snap.stage] ?? snap.stage
                      : '正在读取会话…'}
                  {snap && !busy ? ' · 下一步：' + snap.nextAction : ''}
                </p>
              )}
            </section>

            <PageHelp
              key={flashStep}
              content={FLASH_PAGE_HELP[flashStep] ?? PAGE_HELP.flashOverview}
              showGlossary
            />

            {!snap && !error && <p className="text-sm text-slate-500">正在初始化硬件检测环境…</p>}

            {snap && (
              <>
                {flashStep === 0 && (
                  <section className="rounded-lg border border-slate-200 bg-white p-4">
                    <div className="flex items-center justify-between">
                      <h2 className="text-sm font-semibold">01 · 硬件与微码检测（只读）</h2>
                      <button
                        type="button"
                        disabled={!!busy || isProbing}
                        onClick={handleProbeHardware}
                        className="inline-flex items-center gap-1.5 rounded-md bg-slate-900 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                      >
                        <RefreshCw className={'h-3.5 w-3.5' + (isProbing ? ' animate-spin' : '')} /> 重新检测
                      </button>
                    </div>
                    {probe ? (
                      <>
                        <div className="mt-3 grid grid-cols-2 gap-x-6 gap-y-2.5 text-xs md:grid-cols-4">
                          <div>
                            <div className="text-slate-500">主板</div>
                            <div className="font-semibold">
                              {probe.vendor} {probe.boardModel}
                            </div>
                          </div>
                          <div>
                            <div className="text-slate-500">$FID 指纹</div>
                            <div className="font-mono font-semibold text-blue-700">
                              {probe.fid ?? '未读到'}
                            </div>
                          </div>
                          <div>
                            <div className="text-slate-500">ME / FD</div>
                            <div className="font-mono">
                              {probe.meVersion} ·{' '}
                              <span className={'font-sans font-medium ' + meInfo.tone}>{meInfo.text}</span>
                            </div>
                          </div>
                          <div>
                            <div className="text-slate-500">BIOS / CPU</div>
                            <div>
                              {probe.biosVersion} · {probe.cpuModel}
                            </div>
                          </div>
                          <div>
                            <div className="text-slate-500">SPI 闪存芯片</div>
                            <div>{probe.spiChipDisplay ?? probe.spiChip}</div>
                          </div>
                          <div>
                            <div className="text-slate-500">插槽拓扑</div>
                            <div>
                              {probe.socketCount >= 2
                                ? `双路（${probe.socketCount} 颗 CPU）`
                                : `单路（${probe.socketCount || 1} 颗 CPU）`}
                            </div>
                          </div>
                          <div>
                            <div className="text-slate-500">内存规格</div>
                            <div>{probe.memorySummary}</div>
                          </div>
                          <div>
                            <div className="text-slate-500">显卡（物理）</div>
                            <div>
                              {(probe.gpus ?? [])
                                .filter((g) => !g.isVirtual)
                                .map((g) => g.name)
                                .join(' / ') || '未检测到有效物理显卡'}
                            </div>
                          </div>
                          <div>
                            <div className="text-slate-500">启动模式 / 系统盘</div>
                            <div className="font-mono">
                              {probe.firmwareType === 'LEGACY'
                                ? 'Legacy'
                                : probe.firmwareType || 'UNKNOWN'}{' '}
                              · {probe.systemDiskStyle || 'UNKNOWN'}
                            </div>
                          </div>
                          <div>
                            <div className="text-slate-500">检测时间</div>
                            <div>{probe.probedAt}</div>
                          </div>
                        </div>
                        {probe.currentBiosHas306f2 !== null && (
                          <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-md border border-slate-200 bg-slate-50 px-3 py-2 text-xs">
                            <div className="flex flex-wrap items-center gap-2">
                              <span className="font-semibold text-slate-800">当前在用 BIOS 实查</span>
                              <span
                                className={
                                  'rounded px-1.5 py-0.5 text-[11px] font-medium ' +
                                  (probe.currentBiosHas306f2
                                    ? 'bg-amber-100 text-amber-800'
                                    : 'bg-emerald-100 text-emerald-800')
                                }
                              >
                                {probe.currentBiosHas306f2 ? '含 0x306F2 微码' : '已移除 0x306F2'}
                              </span>
                              {probe.currentBiosTurboSummary && (
                                <span className="text-slate-700">{probe.currentBiosTurboSummary}</span>
                              )}
                              {probe.currentBiosRebarMode && (
                                <span className="rounded bg-white px-1.5 py-0.5 font-mono text-[11px] text-slate-600 border border-slate-200">
                                  ReBAR: {probe.currentBiosRebarMode}
                                </span>
                              )}
                            </div>
                            {probe.probeDumpPath && (
                              <button
                                type="button"
                                onClick={() => openWorkbenchTab('bios_setup', probe.probeDumpPath ?? undefined)}
                                className="rounded border border-blue-300 bg-white px-2 py-1 text-[11px] font-medium text-blue-800 hover:bg-blue-50"
                              >
                                查看当前 BIOS 详情
                              </button>
                            )}
                          </div>
                        )}
                      </>
                    ) : (
                      <p className="mt-2 text-xs text-slate-500">尚未检测。点击右上角按钮开始（只读）。</p>
                    )}
                    {microcode && (
                      <div
                        className={
                          'mt-3 rounded-md border p-3 text-xs ' +
                          (MC_PANEL_STYLE[effectiveMcLevel] ?? MC_PANEL_STYLE.info)
                        }
                      >
                        <div className="flex flex-wrap items-start justify-between gap-3">
                          <div className="min-w-0 flex-1 space-y-1.5">
                            <div className="flex flex-wrap items-center gap-2">
                              <Cpu className="h-4 w-4 text-slate-700" />
                              <span className="font-semibold text-slate-900">微码与鸡血状态自检</span>
                              <span
                                className={
                                  'rounded px-2 py-0.5 text-[11px] font-medium ' +
                                  (MC_PILL_STYLE[effectiveMcLevel] ?? MC_PILL_STYLE.info)
                                }
                              >
                                {effectiveMcTitle}
                              </span>
                            </div>
                            <div className="flex flex-wrap gap-2 font-mono text-[11px] text-slate-700">
                              <span className="rounded border border-slate-200 bg-white/80 px-1.5 py-0.5">
                                CPUID {microcode.cpuidSignature ?? '未知'}
                              </span>
                              <span
                                className="rounded border border-slate-200 bg-white/80 px-1.5 py-0.5"
                                title="Windows 注册表 Previous Update Revision：上次记录值，不是 MSR 0x8B 实测"
                              >
                                上次记录微码 {microcode.biosMicrocodeRev ?? '未知'}
                              </span>
                              <span className="rounded border border-slate-200 bg-white/80 px-1.5 py-0.5">
                                系统实时微码 {microcode.liveMicrocodeRev ?? '未知'}
                              </span>
                              <span className="rounded border border-slate-200 bg-white/80 px-1.5 py-0.5">
                                DLL：{DLL_STATE_LABEL[microcode.dllState] ?? microcode.dllState}
                              </span>
                            </div>
                            <p className="text-slate-700">
                              {turboSample?.likelyUnlocked && microcode.dllState !== 'MISSING_DANGER'
                                ? '实测全核睿频已拉升，鸡血已生效；上方微码读数是 Windows 的注册表记录，不影响已经生效的倍频。'
                                : microcode.verdictDetail}
                            </p>
                            {!turboSample && microcode.dllState !== 'MISSING_DANGER' && (
                              <p className="text-[11px] font-medium text-blue-800">
                                是否鸡血：未知（未实测） · 请点右侧「测全核睿频 (2s)」确认（微码 / 注册表读数只是参考，不能当判据）。
                              </p>
                            )}
                            <details className="text-[11px] text-slate-500">
                              <summary className="cursor-pointer select-none hover:text-slate-700">
                                为什么微码读数非零，鸡血仍可能有效？
                              </summary>
                              <p className="mt-1 leading-relaxed">
                                A134C001 只在开机 DXE 阶段判断一次 0x306F2 微码是否还在。只要冷启动时 BIOS 里已没有 0x306F2 微码，这道检查就会先通过并写入全核倍频；之后 Windows 再加载微码，也改不回已经生效的倍频。判断鸡血是否生效，以「测全核睿频 (2s)」的实测为准。
                              </p>
                            </details>
                            {microcode.needsReboot && (
                              <p className="font-medium text-amber-800">
                                提示：系统微码策略变更需重启 Windows 后生效。
                              </p>
                            )}
                          </div>
                          <div className="flex flex-wrap items-center gap-2">
                            {microcode.dllState === 'MISSING_DANGER' ? (
                              <button
                                type="button"
                                disabled={!!busy}
                                onClick={() => handleMicrocodeAction('repair')}
                                className="rounded-md bg-red-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-700 disabled:opacity-50"
                              >
                                修复缺失微码 DLL
                              </button>
                            ) : microcode.dllState === 'BYPASSED_SIGNED' ? (
                              <button
                                type="button"
                                disabled={!!busy}
                                onClick={() => handleMicrocodeAction('restore')}
                                className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
                              >
                                还原原厂 Intel 微码
                              </button>
                            ) : (
                              <button
                                type="button"
                                disabled={!!busy || microcode.cpuArchKind === 'BROADWELL_EP_V4'}
                                title={
                                  microcode.cpuArchKind === 'BROADWELL_EP_V4'
                                    ? 'E5 v4 不适用 0x306F2 鸡血微码旁路'
                                    : '使用微软签名 mcupdate_AuthenticAMD.dll 原位安全替换'
                                }
                                onClick={() => handleMicrocodeAction('enable')}
                                className={
                                  'rounded-md px-3 py-1.5 text-xs font-medium disabled:opacity-50 ' +
                                  (microcode.recommendedAction === 'ENABLE_BYPASS'
                                    ? 'bg-amber-600 text-white hover:bg-amber-700'
                                    : 'border border-slate-300 bg-white text-slate-800 hover:bg-slate-50')
                                }
                              >
                                启用微码安全旁路
                              </button>
                            )}
                            <button
                              type="button"
                              disabled={!!busy}
                              onClick={handleSampleTurbo}
                              className="inline-flex items-center gap-1 rounded-md border border-blue-300 bg-white px-3 py-1.5 text-xs font-medium text-blue-800 hover:bg-blue-50 disabled:opacity-50"
                            >
                              <Gauge className="h-3.5 w-3.5" /> 测全核睿频 (2s)
                            </button>
                          </div>
                        </div>
                        {turboSample && (
                          <div className="mt-2 flex flex-wrap items-center justify-between gap-2 rounded border border-slate-200 bg-white/90 px-2.5 py-1.5 text-[11px]">
                            <span
                              className={
                                turboSample.likelyUnlocked
                                  ? 'font-medium text-emerald-800'
                                  : 'font-medium text-slate-700'
                              }
                            >
                              {turboSample.likelyUnlocked ? '实测优先：' : ''}
                              {turboSample.summary}
                            </span>
                            <span className="font-mono text-slate-400">实测于 {turboSample.sampledAt}</span>
                          </div>
                        )}
                      </div>
                    )}
                    {probe?.fptErrorCode === 'DRIVER_BLOCKED' && (
                      <div className="mt-3 rounded-md border border-amber-300 bg-amber-50 p-3 text-xs text-amber-950">
                        <div className="flex items-center gap-2 font-semibold text-amber-900">
                          <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600" />
                          已拦截 / 跳过 FPTW64 驱动调用（pmxdrv.sys 被系统安全策略阻止）
                        </div>
                        <p className="mt-1.5 leading-relaxed text-amber-900">
                          {probe.fptDiagnosis ??
                            'Windows 内核隔离或易受攻击驱动程序阻止列表已拦截 pmxdrv.sys，已跳过重复调用以避免连弹系统窗口。'}
                        </p>
                        <p className="mt-1 leading-relaxed text-amber-800">
                          请直接查看下方<strong>「内核隔离前置体检」</strong>面板，点击<strong>「临时关闭内核隔离」</strong>并重启电脑后再检测/刷写（刷完后可一键还原）；若不想改动系统设置，请改用 FreeDOS U 盘刷写。
                        </p>
                      </div>
                    )}
                    {probe?.fptErrorCode === 'ERROR_103' && (
                      <div className="mt-3 rounded-md border border-red-300 bg-red-50 p-3 text-xs text-red-950">
                        <div className="flex items-center gap-2 font-semibold text-red-900">
                          <AlertTriangle className="h-4 w-4 shrink-0 text-red-600" />
                          检测到 Error 103：当前主板 SPI 闪存芯片尚未收录到 bin/fparts.txt
                        </div>
                        <p className="mt-1.5 leading-relaxed text-red-900">
                          {probe.fptDiagnosis ??
                            '当前主板 SPI 闪存芯片型号尚未收录到 fparts.txt，已自动跳过 -D 读取。'}
                        </p>
                        <p className="mt-1 leading-relaxed text-red-800">
                          提示：可先用 <strong>AFUWINGUI</strong> 或编程器<strong>只读</strong>查看芯片型号，再将下方模板提交给作者补库；<strong>切勿自行猜测参数手改 fparts.txt</strong>（擦除指令写错可能导致刷写阶段变砖）。
                        </p>
                        <div className="mt-2.5 flex flex-wrap gap-2">
                          <button
                            type="button"
                            onClick={() => handleCopyError103Report(probe.rawFptOutput)}
                            className="inline-flex items-center gap-1 rounded-md bg-red-700 px-3 py-1.5 font-medium text-white hover:bg-red-800"
                          >
                            {copiedErr103 ? <Check className="h-3.5 w-3.5" /> : <Copy className="h-3.5 w-3.5" />}
                            {copiedErr103 ? '已复制反馈模板' : '一键复制 Error 103 反馈模板'}
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              invokeOpenExternalUrl('https://github.com/snow930/SnowMod-X99BIOS/issues/new').catch((e) =>
                                setError(asGateError(e))
                              )
                            }
                            className="inline-flex items-center gap-1 rounded-md border border-red-300 bg-white px-3 py-1.5 font-medium text-red-900 hover:bg-red-100"
                          >
                            <Github className="h-3.5 w-3.5" /> 前往 GitHub 提交反馈
                          </button>
                        </div>
                      </div>
                    )}
                    <SystemGuardCard
                      status={systemGuard}
                      busy={Boolean(busy)}
                      isAdmin={Boolean(env?.isAdmin)}
                      needsReboot={guardNeedsReboot}
                      notice={guardNotice}
                      onRefresh={refreshSystemGuard}
                      onDisableTemp={handleDisableVbs}
                      onRestore={handleRestoreVbs}
                      onCleanupPmxdrv={handleCleanupPmxdrv}
                      onReboot={handleRebootNow}
                    />
                    {probe?.rawFptOutput && (
                      <details className="mt-3 rounded border border-slate-200 bg-slate-50 px-3 py-2 text-xs">
                        <summary className="cursor-pointer font-medium text-slate-700">
                          查看 FPTW64 原始输出
                        </summary>
                        <pre className="mt-2 max-h-48 overflow-auto whitespace-pre-wrap break-all font-mono text-[11px] text-slate-600">
                          {probe.rawFptOutput}
                        </pre>
                      </details>
                    )}
                  </section>
                )}

                {flashStep === 1 && (
                  <section className="rounded-lg border border-slate-200 bg-white p-4">
                    <h2 className="text-sm font-semibold">02 · 选择目标固件（在线库 / 本地文件）</h2>
                    {downloadProgress && (
                      <div
                        className={
                          'mt-3 rounded-md border px-3 py-2 text-xs ' +
                          (downloadProgress.phase === 'error'
                            ? 'border-red-300 bg-red-50 text-red-900'
                            : downloadProgress.phase === 'done'
                              ? 'border-emerald-300 bg-emerald-50 text-emerald-900'
                              : 'border-blue-300 bg-blue-50 text-blue-900')
                        }
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <span className="font-semibold">
                            {downloadProgress.phase === 'error'
                              ? '下载失败'
                              : downloadProgress.phase === 'done'
                                ? '下载完成'
                                : '下载进度'}
                            ：{downloadProgress.variantName}
                          </span>
                          {(downloadProgress.phase === 'downloading' ||
                            downloadProgress.phase === 'verifying') && (
                            <span className="font-mono">
                              {formatBytes(downloadProgress.downloadedBytes)} /{' '}
                              {formatBytes(downloadProgress.totalBytes)} · {downloadPercent}%
                            </span>
                          )}
                        </div>
                        <div className="mt-1 h-2 w-full overflow-hidden rounded bg-white/70">
                          <div
                            className={
                              'h-full ' +
                              (downloadProgress.phase === 'error'
                                ? 'bg-red-500'
                                : downloadProgress.phase === 'done'
                                  ? 'bg-emerald-600'
                                  : 'bg-blue-600')
                            }
                            style={{
                              width: downloadProgress.phase === 'error' ? '100%' : downloadPercent + '%',
                            }}
                          />
                        </div>
                        <div className="mt-1">{downloadProgress.message}</div>
                        {downloadProgress.phase === 'done' && (
                          <div className="mt-1 flex flex-wrap items-center gap-2">
                            <span className="font-mono text-[11px]">
                              保存位置：{snap?.artifact?.path ?? env?.downloadDir ?? ''}
                            </span>
                            <button
                              type="button"
                              onClick={handleOpenDownloadDir}
                              className="rounded border border-emerald-300 bg-white px-2 py-0.5 text-[11px] font-medium text-emerald-800 hover:bg-emerald-50"
                            >
                              打开目录
                            </button>
                          </div>
                        )}
                        {downloadProgress.phase === 'error' && (
                          <div className="mt-1 text-[11px] font-medium">
                            请更换 GitHub 线路或检查网络后重试；也可点击下方「选择本地固件…」手动绑定。
                          </div>
                        )}
                      </div>
                    )}
                    <div className="mt-3 rounded-md border border-blue-200 bg-blue-50/40 p-3 text-xs">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="font-semibold">SnowMod 在线固件库</span>
                        <span className="text-slate-500">
                          {manifest
                            ? `已收录 ${manifest.boardCount} 款主板 · 清单日期 ${formatManifestDate(manifest.generatedAt)}`
                            : '未加载'}
                        </span>
                        <input
                          value={manifestFilter}
                          onChange={(e) => setManifestFilter(e.target.value)}
                          placeholder="筛选板型 / $FID"
                          className="rounded border border-slate-300 bg-white px-2 py-1"
                        />
                        {probe?.fid && (
                          <label className="flex items-center gap-1 text-slate-600">
                            <input
                              type="checkbox"
                              checked={onlySameFid}
                              onChange={(e) => setOnlySameFid(e.target.checked)}
                            />
                            仅看同 $FID
                          </label>
                        )}
                        <button
                          type="button"
                          disabled={!!busy}
                          onClick={handleRefreshManifest}
                          className="rounded bg-slate-900 px-2 py-1 text-white disabled:opacity-50"
                        >
                          刷新在线清单
                        </button>
                        <button
                          type="button"
                          onClick={handleOpenDownloadDir}
                          title={env?.downloadDir ? '下载目录：' + env.downloadDir : undefined}
                          className="rounded border border-slate-300 bg-white px-2 py-1 text-slate-700 hover:bg-slate-50"
                        >
                          打开目录
                        </button>
                      </div>
                      <div className="mt-2 flex flex-wrap items-center gap-2">
                        <span className="font-semibold text-slate-700">GitHub 下载线路</span>
                        <select
                          value={mirrorId}
                          onChange={(e) => setMirrorId(e.target.value)}
                          className="rounded border border-slate-300 bg-white px-2 py-1"
                        >
                          <option value="auto">自动测速（选最优）</option>
                          {mirrors.map((m) => (
                            <option key={m.id} value={m.id}>
                              {m.name}
                            </option>
                          ))}
                        </select>
                        <button
                          type="button"
                          onClick={handleProbeGithubMirrors}
                          disabled={mirrorProbing}
                          className="rounded border border-slate-300 bg-white px-2 py-1 text-slate-700 hover:bg-slate-50 disabled:opacity-50"
                        >
                          {mirrorProbing ? '测速中…' : '测速并选最优'}
                        </button>
                        {mirrorProbing && operationProgress && (
                          <OperationProgressMeter progress={operationProgress} />
                        )}
                        {bestMirror && (
                          <span className="text-[11px] text-emerald-700">
                            最优：{bestMirror.name} · {bestMirror.latencyMs} ms
                          </span>
                        )}
                        {mirrorProbes.length > 0 && (
                          <span className="flex flex-wrap gap-1 text-[11px]">
                            {mirrorProbes.map((p) => (
                              <span
                                key={p.id}
                                title={p.detail}
                                className={
                                  'rounded border px-1.5 py-0.5 ' +
                                  (p.ok
                                    ? 'border-emerald-200 bg-emerald-50 text-emerald-700'
                                    : 'border-slate-200 bg-slate-50 text-slate-400')
                                }
                              >
                                {p.name} {p.ok ? p.latencyMs + 'ms' : '×'}
                              </span>
                            ))}
                          </span>
                        )}
                      </div>
                      {sameFidCandidates.length > 1 && (
                        <div className="mt-2 rounded border border-amber-300 bg-amber-50 p-2.5 text-[11px] text-amber-950">
                          <div className="font-semibold">
                            检测到 {sameFidCandidates.length} 款主板共用 $FID「{probe?.fid}」，请按主板 PCB 丝印与内存类型仔细区分：
                          </div>
                          <div className="mt-1.5 grid grid-cols-1 gap-1.5 md:grid-cols-2">
                            {sameFidCandidates.map((cand) => (
                              <button
                                key={cand.id}
                                type="button"
                                onClick={() => {
                                  setUserTouchedBoard(true);
                                  setSelectedBoardId(cand.id);
                                }}
                                className={
                                  'rounded border px-2 py-1.5 text-left transition ' +
                                  (selectedBoardId === cand.id
                                    ? 'border-amber-600 bg-white font-semibold'
                                    : 'border-amber-200 bg-white/70 hover:bg-white')
                                }
                              >
                                <div>
                                  {cand.name}{' '}
                                  {cand.expectedMemory ? `(${cand.expectedMemory})` : ''}
                                </div>
                                {cand.pcbCheckNote && (
                                  <div className="text-[10px] font-normal text-amber-800">
                                    {cand.pcbCheckNote}
                                  </div>
                                )}
                              </button>
                            ))}
                          </div>
                        </div>
                      )}
                      {manifest && (
                        <div className="mt-2 flex flex-wrap items-center gap-2">
                          <select
                            value={selectedBoardId}
                            onChange={(e) => {
                              setUserTouchedBoard(true);
                              setSelectedBoardId(e.target.value);
                            }}
                            className="rounded border border-slate-300 bg-white px-2 py-1"
                          >
                            <option value="">-- 选择匹配板型（{visibleBoards.length}）--</option>
                            {visibleBoards.map((b) => (
                              <option key={b.id} value={b.id}>
                                {b.name} · {b.fid ?? '无FID'}
                                {isSameFid(b.fid) ? ' · [同 $FID]' : ''}
                              </option>
                            ))}
                          </select>
                          {selectedBoard && (
                            <div className="flex flex-wrap items-center gap-1.5 text-slate-600">
                              <span
                                className={
                                  'rounded px-1.5 py-0.5 text-[11px] font-medium ' +
                                  (BOARD_STATUS_LABEL[selectedBoard.status]?.style ??
                                    'bg-slate-200 text-slate-700')
                                }
                              >
                                {BOARD_STATUS_LABEL[selectedBoard.status]?.text ?? selectedBoard.status}
                              </span>
                              {selectedBoard.expectedMemory && (
                                <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[11px] text-slate-700">
                                  {MEMORY_LABEL[selectedBoard.expectedMemory] ??
                                    selectedBoard.expectedMemory}
                                </span>
                              )}
                              {selectedBoard.pcbCheckNote && <span>{selectedBoard.pcbCheckNote}</span>}
                            </div>
                          )}
                        </div>
                      )}
                      {selectedBoard && selectedBoard.sharedFidSiblings.length > 0 && (
                        <div className="mt-2 rounded border border-amber-200 bg-amber-50/90 px-2.5 py-1.5 text-[11px] text-amber-900">
                          注意：此板型与 {selectedBoard.sharedFidSiblings.join('、')} 共用同一 $FID，下载前请肉眼核对主板 PCB 丝印与内存槽（DDR3/DDR4）。
                        </div>
                      )}
                      {selectedBoard && (
                        <div className="mt-3 space-y-3">
                          {probe?.presetRecommendation && (
                            <div
                              className={
                                'rounded-md border px-3 py-2 text-xs ' +
                                (probe.presetRecommendation.recommendedPreset === 'DEF'
                                  ? 'border-amber-200 bg-amber-50/80 text-amber-950'
                                  : 'border-emerald-200 bg-emerald-50/80 text-emerald-950')
                              }
                            >
                              <div className="font-semibold">
                                {probe.presetRecommendation.headline}
                              </div>
                              {probe.presetRecommendation.reasons.length > 0 && (
                                <ul className="mt-1 list-disc space-y-0.5 pl-4 text-[11px] opacity-90">
                                  {probe.presetRecommendation.reasons.map((r) => (
                                    <li key={r}>{r}</li>
                                  ))}
                                </ul>
                              )}
                              {probe.presetRecommendation.warnings.length > 0 && (
                                <ul className="mt-1 space-y-0.5 text-[11px] text-amber-900">
                                  {probe.presetRecommendation.warnings.map((w) => (
                                    <li key={w}>提示：{w}</li>
                                  ))}
                                </ul>
                              )}
                            </div>
                          )}
                          {groupBoardVariants(
                            selectedBoard.variants,
                            probe?.presetRecommendation
                          ).map((grp) => (
                            <div key={grp.key} className="space-y-1.5">
                              <div className="flex flex-wrap items-baseline gap-2">
                                <span className="font-semibold text-slate-800">{grp.title}</span>
                                <span className="text-[11px] text-slate-500">{grp.subtitle}</span>
                              </div>
                              <div className="grid grid-cols-1 gap-2 md:grid-cols-2">
                                {grp.items.map(
                                  ({
                                    variant,
                                    title,
                                    hint,
                                    badges,
                                    isDefault,
                                    isRecommendedForMachine,
                                  }) => (
                                    <button
                                      key={variant.name}
                                      type="button"
                                      disabled={!!busy}
                                      onClick={() => {
                                        const rec = probe?.presetRecommendation;
                                        if (
                                          rec &&
                                          rec.recommendedPreset === 'DEF' &&
                                          rec.confidence === 'HIGH' &&
                                          !isDefault
                                        ) {
                                          const ok = window.confirm(
                                            `本机检测到高风险条件：\n${rec.reasons.join('\n')}\n\n甜点版默认关闭 CSM，刷入后可能导致黑屏或进不去系统。\n仍要继续下载甜点版「${variant.name}」吗？`
                                          );
                                          if (!ok) return;
                                        }
                                        handleDownloadVariant(
                                          selectedBoard.id,
                                          variant.name,
                                          variant.size
                                        );
                                      }}
                                      className={
                                        'flex flex-col items-start rounded-md border bg-white px-3 py-2 text-left transition hover:border-blue-400 hover:bg-blue-50/70 disabled:opacity-50 ' +
                                        (isRecommendedForMachine
                                          ? 'border-emerald-400 ring-1 ring-emerald-200'
                                          : 'border-blue-200')
                                      }
                                    >
                                      <div className="flex w-full flex-wrap items-center justify-between gap-1.5">
                                        <span className="font-semibold text-slate-900">{title}</span>
                                        <div className="flex flex-wrap gap-1">
                                          {badges.map((badge) => (
                                            <span
                                              key={badge.text}
                                              className={
                                                'rounded px-1.5 py-0.5 text-[10px] font-medium ' +
                                                BADGE_STYLE[badge.tone]
                                              }
                                            >
                                              {badge.text}
                                            </span>
                                          ))}
                                        </div>
                                      </div>
                                      <div className="mt-1 text-[11px] text-slate-600">{hint}</div>
                                      <div className="mt-1 font-mono text-[11px] text-slate-400">
                                        {variant.name} · {formatBytes(variant.size)}
                                      </div>
                                    </button>
                                  )
                                )}
                              </div>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                    <div className="mt-3 flex flex-wrap items-center gap-2">
                      <button
                        type="button"
                        disabled={!!busy}
                        onClick={handlePickLocalFile}
                        className="inline-flex items-center gap-1.5 rounded-md border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
                      >
                        <FolderOpen className="h-3.5 w-3.5" /> 选择本地固件…
                      </button>
                      <input
                        value={fwPath}
                        onChange={(e) => setFwPath(e.target.value)}
                        placeholder="也可直接粘贴 .bin / .rom 完整路径"
                        className="min-w-72 flex-1 rounded-md border border-slate-300 px-2.5 py-1.5 font-mono text-xs"
                      />
                      <button
                        type="button"
                        disabled={!!busy || !fwPath.trim()}
                        onClick={() =>
                          run('正在校验固件并绑定…', () => invokeBindArtifact(fwPath.trim()))
                        }
                        className="rounded-md bg-blue-700 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                      >
                        校验并绑定
                      </button>
                    </div>
                    {snap.artifact && (
                      <div className="mt-3 rounded-md bg-slate-50 p-3 text-xs">
                        <div className="space-y-0.5 font-mono">
                          <div>
                            {snap.artifact.fileName} · {formatBytes(snap.artifact.sizeBytes)} ·{' '}
                            <span className="font-sans font-medium text-blue-800">
                              {imageKindText(snap.artifact.imageKind)}
                            </span>
                          </div>
                          <div>SHA-256 {shortHash(snap.artifact.sha256)}</div>
                          <div>
                            $FID {snap.artifact.detectedFid ?? '未检出'} ·{' '}
                            {snap.artifact.fidOffsetHex ?? '—'}
                          </div>
                        </div>
                        <div className="mt-2 flex flex-wrap gap-2">
                          <button
                            type="button"
                            onClick={() => openWorkbenchTab('bios_setup', snap.artifact?.path)}
                            className="inline-flex items-center gap-1.5 rounded-md border border-blue-300 bg-white px-2.5 py-1.5 text-xs font-medium text-blue-800 hover:bg-blue-50"
                          >
                            <SlidersHorizontal className="h-3.5 w-3.5" /> 查看 BIOS 信息与菜单预设
                          </button>
                          <button
                            type="button"
                            onClick={() => openWorkbenchTab('logo', snap.artifact?.path)}
                            className="inline-flex items-center gap-1.5 rounded-md border border-blue-300 bg-white px-2.5 py-1.5 text-xs font-medium text-blue-800 hover:bg-blue-50"
                          >
                            <ImageIcon className="h-3.5 w-3.5" /> 修改开机 Logo
                          </button>
                        </div>
                      </div>
                    )}
                  </section>
                )}

                {flashStep === 2 && (
                  <section className="rounded-lg border border-slate-200 bg-white p-4">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div>
                        <h2 className="text-sm font-semibold">
                          03 · 备份当前 BIOS（双向校验防坏读）
                        </h2>
                        <p className="mt-0.5 text-[11px] text-slate-500">
                          当前刷写范围：
                          {snap.flashMode === 'FULL'
                            ? '整片 16 MB（需要 16 MB 整片备份以保护 IFD/ME 与网卡 MAC）'
                            : '仅 BIOS 区 8 MB（保留原机 ME 与网卡 MAC）'}
                        </p>
                      </div>
                      <div className="flex flex-wrap items-center gap-2">
                        <button
                          type="button"
                          onClick={handleOpenBackupDir}
                          className="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
                        >
                          <FolderOpen className="h-3.5 w-3.5" /> 打开备份目录
                        </button>
                        <button
                          type="button"
                          disabled={!!busy || !probe}
                          onClick={() =>
                            run('正在备份当前 BIOS 并双向校验…', () => invokeBackupOriginalBios(true))
                          }
                          className="rounded-md bg-slate-900 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                        >
                          {snap.backup ? '重新执行备份并校验' : '执行备份并双向校验'}
                        </button>
                      </div>
                    </div>
                    {snap.backup ? (
                      <div className="mt-3 rounded-md border border-emerald-200 bg-emerald-50/50 p-3 text-xs">
                        <div className="flex flex-wrap items-center gap-2 font-medium text-emerald-900">
                          <CheckCircle2 className="h-4 w-4 text-emerald-600" />
                          <span>
                            {snap.backup.reused
                              ? '已自动复用本机已校验备份'
                              : '本次备份双向 SHA-256 校验通过'}
                          </span>
                          <span className="rounded bg-white px-1.5 py-0.5 text-[11px] text-emerald-800 border border-emerald-200">
                            {snap.backup.scope === 'FULL' ? '16 MB 整片备份' : '8 MB BIOS 区备份'}
                          </span>
                        </div>
                        <div className="mt-2 space-y-0.5 font-mono text-[11px] text-slate-700">
                          <div className="break-all">{snap.backup.path}</div>
                          <div className="break-all">SHA-256 {snap.backup.sha256}</div>
                          <div>
                            {formatBytes(snap.backup.sizeBytes)} · {snap.backup.timestamp}
                          </div>
                          {snap.backup.restoreBatPath && (
                            <div className="break-all">回滚脚本 {snap.backup.restoreBatPath}</div>
                          )}
                        </div>
                        {snap.flashMode === 'FULL' && snap.backup.scope !== 'FULL' && (
                          <p className="mt-2 font-medium text-amber-800">
                            当前已切到「整片刷写 (FULL)」模式，但当前备份仅为 8 MB BIOS 区，请点击上方按钮重新执行一次 16 MB 整片备份。
                          </p>
                        )}
                      </div>
                    ) : (
                      <p className="mt-3 text-xs text-slate-500">
                        尚未备份。请点击右上角「执行备份并双向校验」（需管理员权限）。
                      </p>
                    )}
                  </section>
                )}

                {flashStep === 3 && (
                  <section className="rounded-lg border border-slate-200 bg-white p-4">
                    <h2 className="text-sm font-semibold">04 · 刷写前安全检查与执行</h2>
                    <ul className="mt-2 divide-y divide-slate-100">
                      {snap.gates.map((g) => (
                        <GateRow key={g.id} gate={g} />
                      ))}
                    </ul>
                    <div className="mt-3 flex flex-wrap items-center gap-2 text-xs">
                      <span className="font-medium text-slate-700">刷写范围</span>
                      <button
                        type="button"
                        disabled={!!busy}
                        onClick={() => run('切换刷写模式…', () => invokeSetFlashMode('BIOS_ONLY'))}
                        className={
                          'rounded px-2.5 py-1 ' +
                          (snap.flashMode === 'BIOS_ONLY'
                            ? 'bg-blue-700 text-white'
                            : 'bg-slate-100 text-slate-700')
                        }
                      >
                        仅刷 BIOS 区（推荐，保留原机 ME 与网卡 MAC）
                      </button>
                      <button
                        type="button"
                        disabled={!!busy || snap.meLocked}
                        onClick={() => run('切换刷写模式…', () => invokeSetFlashMode('FULL'))}
                        className={
                          'rounded px-2.5 py-1 ' +
                          (snap.flashMode === 'FULL'
                            ? 'bg-blue-700 text-white'
                            : 'bg-slate-100 text-slate-700') +
                          (snap.meLocked ? ' opacity-40' : '')
                        }
                      >
                        {snap.meLocked ? '整片刷写（ME 锁或状态未知时禁用）' : '整片刷写（16 MB 完整镜像专用）'}
                      </button>
                    </div>
                    {snap.artifact && !snap.fidMatched && (
                      <div className="mt-3 rounded-md border border-amber-200 bg-amber-50 p-3 text-xs text-amber-900">
                        <div className="font-semibold">
                          {probe?.fid && snap.artifact.detectedFid
                            ? '$FID 随固件版本变化，跨版本 / 跨底包刷写请人工核对'
                            : '未能自动完成双方 $FID 比对，刷写前请务必人工核对主板规格'}
                        </div>
                        <p className="mt-1 text-amber-800">
                          当前主板 $FID：{probe?.fid ?? '未读到'} · 待刷固件 $FID：
                          {snap.artifact.detectedFid ?? '未检出'}。
                          请务必肉眼核对主板 PCB 丝印型号、芯片组与内存类型（DDR3/DDR4）与目标固件完全一致。
                        </p>
                        <label className="mt-2 flex items-center gap-2 font-medium">
                          <input
                            type="checkbox"
                            disabled={!!busy}
                            checked={snap.fidOverrideAcknowledged}
                            onChange={(e) =>
                              run('更新跨 $FID 确认状态…', () =>
                                invokeSetFidOverride(e.target.checked)
                              )
                            }
                          />
                          我已肉眼核对主板 PCB 丝印与硬件规格一致，确认跨 $FID 版本刷写
                        </label>
                      </div>
                    )}
                    {gatesOk && !snap.armed && !snap.flash && snap.unlockToken && (
                      <div className="mt-3 space-y-2 rounded-md border border-blue-200 bg-blue-50 p-3 text-xs">
                        <div>
                          输入确认码{' '}
                          <span className="font-mono font-semibold">{snap.unlockToken}</span> 解锁：
                        </div>
                        <input
                          value={typedFid}
                          onChange={(e) => setTypedFid(e.target.value)}
                          placeholder={snap.unlockToken}
                          className="w-60 rounded border border-slate-300 bg-white px-2 py-1 font-mono"
                        />
                        <label className="flex items-center gap-2">
                          <input
                            type="checkbox"
                            checked={powerConfirmed}
                            onChange={(e) => setPowerConfirmed(e.target.checked)}
                          />
                          我已确认供电稳定并退出硬件监控软件（HWiNFO / CPU-Z / 微星小飞机等）
                        </label>
                        <button
                          type="button"
                          disabled={!!busy || !typedFid || !powerConfirmed}
                          onClick={() =>
                            run('正在解锁刷写…', () => invokeArmFlash(typedFid, powerConfirmed))
                          }
                          className="rounded-md bg-blue-700 px-3 py-1.5 font-medium text-white disabled:opacity-50"
                        >
                          <ShieldCheck className="inline h-3.5 w-3.5" /> 解锁刷写
                        </button>
                      </div>
                    )}
                    {snap.canFlash && (
                      <button
                        type="button"
                        disabled={!!busy}
                        onClick={() =>
                          run('正在写入 SPI Flash — 切勿断电或关闭窗口…', invokeExecuteGuardedFlash)
                        }
                        className="mt-3 w-full rounded-md bg-blue-700 px-3 py-2 text-sm font-semibold text-white hover:bg-blue-800 disabled:opacity-50"
                      >
                        执行安全刷写（{snap.flashMode === 'FULL' ? '整片 16M 模式' : '仅刷 BIOS 区 · 推荐'}）
                      </button>
                    )}
                    {snap.flash && (
                      <div
                        className={
                          'mt-3 rounded-md p-3 text-xs ' +
                          (snap.flash.success && snap.flash.verified
                            ? 'bg-emerald-50 text-emerald-900'
                            : 'bg-red-50 text-red-900')
                        }
                      >
                        <div className="font-semibold">
                          {snap.flash.success
                            ? snap.flash.verified
                              ? '刷写成功 · 回读 SHA-256 一致'
                              : '刷写命令返回成功，但回读 SHA-256 不一致 —— 切勿直接重启，请先查看输出并回滚'
                            : '刷写失败 —— 切勿直接重启，请先用回滚脚本恢复'}
                        </div>
                        <pre className="mt-2 overflow-x-auto whitespace-pre-wrap break-all font-mono text-[11px]">
                          {snap.flash.commandLine}
                          {'\n'}
                          {snap.flash.stdout}
                          {'\n'}
                          {snap.flash.stderr}
                        </pre>
                      </div>
                    )}
                  </section>
                )}

                {flashStep === 4 && (
                  <div className="space-y-4">
                    {snap.flash && (
                      <section
                        className={
                          'rounded-lg border p-4 text-xs ' +
                          (snap.flash.success && snap.flash.verified
                            ? 'border-emerald-300 bg-emerald-50/70 text-emerald-950'
                            : 'border-red-300 bg-red-50 text-red-950')
                        }
                      >
                        {snap.flash.success && snap.flash.verified ? (
                          <>
                            <div className="flex items-center gap-2 text-sm font-bold text-emerald-900">
                              <CheckCircle2 className="h-5 w-5 text-emerald-600" />
                              刷写与回读校验均已通过（{snap.flash.timestamp}）
                            </div>
                            <div className="mt-2 font-medium text-emerald-900">
                              刷后必做核验清单：
                            </div>
                            <ul className="mt-2 space-y-1.5">
                              {POST_FLASH_CHECKLIST.map((item, idx) => (
                                <li key={idx} className="flex items-start gap-2">
                                  <input
                                    type="checkbox"
                                    className="mt-0.5 accent-emerald-700"
                                    checked={postChecklist[idx] ?? false}
                                    onChange={(e) => {
                                      const next = [...postChecklist];
                                      next[idx] = e.target.checked;
                                      setPostChecklist(next);
                                    }}
                                  />
                                  <span>{item}</span>
                                </li>
                              ))}
                            </ul>
                          </>
                        ) : (
                          <>
                            <div className="flex items-center gap-2 text-sm font-bold text-red-900">
                              <AlertTriangle className="h-5 w-5 text-red-600" />
                              刷写未完成或回读校验失败 —— 切勿直接重启电脑！
                            </div>
                            <p className="mt-2 leading-relaxed">
                              请保持当前 Windows 开机状态，立即打开备份目录并右键以管理员身份运行{' '}
                              <code className="font-mono font-semibold">restore_*.bat</code>{' '}
                              把之前的备份写回主板；若已不小心重启且无法亮屏，请使用 CH341A 等编程器写回完整 16 MB 镜像。
                            </p>
                            {snap.flash.fptDiagnosis && (
                              <p className="mt-2 rounded border border-red-200 bg-white/80 px-2.5 py-1.5 leading-relaxed text-red-900">
                                <span className="font-semibold">
                                  自动诊断（{snap.flash.fptErrorCode ?? 'FPT_ERROR'}）：
                                </span>
                                {snap.flash.fptDiagnosis}
                              </p>
                            )}
                            <div className="mt-2 flex flex-wrap gap-2">
                              <button
                                type="button"
                                onClick={handleOpenBackupDir}
                                className="inline-flex items-center gap-1 rounded-md bg-red-700 px-3 py-1.5 font-medium text-white hover:bg-red-800"
                              >
                                <FolderOpen className="h-3.5 w-3.5" /> 打开备份目录回滚
                              </button>
                              {snap.flash.fptErrorCode === 'ERROR_103' && (
                                <>
                                  <button
                                    type="button"
                                    onClick={() =>
                                      handleCopyError103Report(
                                        `${snap.flash?.stdout ?? ''}\n${snap.flash?.stderr ?? ''}`
                                      )
                                    }
                                    className="inline-flex items-center gap-1 rounded-md border border-red-300 bg-white px-3 py-1.5 font-medium text-red-900 hover:bg-red-100"
                                  >
                                    {copiedErr103 ? (
                                      <Check className="h-3.5 w-3.5" />
                                    ) : (
                                      <Copy className="h-3.5 w-3.5" />
                                    )}
                                    {copiedErr103 ? '已复制反馈模板' : '一键复制 Error 103 反馈模板'}
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() =>
                                      invokeOpenExternalUrl(
                                        'https://github.com/snow930/SnowMod-X99BIOS/issues/new'
                                      ).catch((e) => setError(asGateError(e)))
                                    }
                                    className="inline-flex items-center gap-1 rounded-md border border-red-300 bg-white px-3 py-1.5 font-medium text-red-900 hover:bg-red-100"
                                  >
                                    <Github className="h-3.5 w-3.5" /> 前往 GitHub 提交反馈
                                  </button>
                                </>
                              )}
                            </div>
                          </>
                        )}
                      </section>
                    )}

                    <section className="rounded-lg border border-slate-200 bg-white p-4">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <h2 className="text-sm font-semibold">05 · 刷写结果与操作日志</h2>
                        <div className="flex flex-wrap items-center gap-2 text-xs">
                          <button
                            type="button"
                            onClick={handleCopySummary}
                            className="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-slate-700 hover:bg-slate-50"
                          >
                            {copiedSummary ? (
                              <Check className="h-3.5 w-3.5 text-emerald-600" />
                            ) : (
                              <Copy className="h-3.5 w-3.5" />
                            )}
                            {copiedSummary ? '已复制摘要' : '复制硬件/刷写摘要'}
                          </button>
                          <button
                            type="button"
                            onClick={handleExportDiag}
                            className="inline-flex items-center gap-1 rounded-md bg-slate-900 px-2.5 py-1 text-white hover:bg-slate-800"
                          >
                            <FileText className="h-3.5 w-3.5" /> 导出诊断报告 (.txt)
                          </button>
                        </div>
                      </div>
                      {diagNotice && (
                        <div className="mt-2 rounded border border-emerald-200 bg-emerald-50 px-2.5 py-1.5 text-[11px] text-emerald-900">
                          {diagNotice}
                        </div>
                      )}
                      <ul className="mt-3 space-y-1 text-xs">
                        {snap.events.length > 0 ? (
                          snap.events
                            .slice()
                            .reverse()
                            .map((e, i) => (
                              <li key={i}>
                                <span className="font-mono text-slate-400">{e.time}</span>{' '}
                                <span className="font-semibold">
                                  {EVENT_LEVEL_LABEL[e.level] ?? e.level}
                                </span>{' '}
                                · {e.message}
                              </li>
                            ))
                        ) : (
                          <li className="text-slate-400">暂无操作记录</li>
                        )}
                      </ul>
                    </section>
                  </div>
                )}

                <div className="sticky bottom-2 z-10 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white/95 px-3 py-2 text-xs shadow-sm backdrop-blur">
                  <button
                    type="button"
                    onClick={() => setFlashStep((s) => Math.max(0, s - 1))}
                    disabled={flashStep === 0}
                    className="rounded-md border border-slate-300 bg-white px-2.5 py-1 font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-40"
                  >
                    ← 上一步
                  </button>
                  <span className="font-medium text-slate-600">
                    第 {flashStep + 1} / {STEP_NAMES.length} 步 · {STEP_NAMES[flashStep]}
                  </span>
                  <button
                    type="button"
                    onClick={() => setFlashStep((s) => Math.min(STEP_NAMES.length - 1, s + 1))}
                    disabled={flashStep === STEP_NAMES.length - 1}
                    className="rounded-md bg-blue-700 px-2.5 py-1 font-medium text-white hover:bg-blue-800 disabled:opacity-40"
                  >
                    下一步 →
                  </button>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-slate-500">
                  <span>
                    {env
                      ? 'FPTW64: ' +
                        (env.fptw64Found ? env.fptw64Path : '未找到') +
                        (env.fptw64Found ? (env.fptw64Trusted ? ' (校验正常)' : ' (非默认指纹)') : '') +
                        ' · 数据目录 ' +
                        env.dataDir
                      : '未读取运行环境'}
                  </span>
                  <button
                    type="button"
                    disabled={!!busy}
                    onClick={() => {
                      setTypedFid('');
                      setPowerConfirmed(false);
                      setPostChecklist(POST_FLASH_CHECKLIST.map(() => false));
                      setSelectedBoardId('');
                      setUserTouchedBoard(false);
                      setTurboSample(null);
                      run('正在重新开始…', invokeResetSession);
                    }}
                    className="text-blue-700 underline"
                  >
                    重新开始
                  </button>
                </div>
              </>
            )}
          </>
        ) : null}

        <div className={activeTab === 'bios_setup' ? '' : 'hidden'}>
          <BiosInspectorAndPresetsView
            romPath={workbenchRomPath}
            boundArtifactPath={snap?.artifact?.path ?? null}
            probeDumpPath={probe?.probeDumpPath ?? null}
            turboSample={turboSample}
            onPathChange={setWorkbenchRomPath}
            onBindModifiedRom={handleBindModifiedRom}
            onContinueToLogo={(modifiedPath) => openWorkbenchTab('logo', modifiedPath)}
          />
        </div>

        <div className={activeTab === 'logo' ? '' : 'hidden'}>
          <BiosLogoEditorView
            romPath={workbenchRomPath}
            boundArtifactPath={snap?.artifact?.path ?? null}
            probeDumpPath={probe?.probeDumpPath ?? null}
            onPathChange={setWorkbenchRomPath}
            onBindModifiedRom={handleBindModifiedRom}
            onContinueToSetup={(modifiedPath) => openWorkbenchTab('bios_setup', modifiedPath)}
          />
        </div>
      </main>
    </div>
  );
}
