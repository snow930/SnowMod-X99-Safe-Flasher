import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  Check,
  CheckCircle2,
  ChevronRight,
  Copy,
  Cpu,
  Download,
  FileSearch,
  FolderOpen,
  HardDrive,
  Image as ImageIcon,
  Info,
  Loader2,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Upload,
  XCircle,
  Zap,
} from 'lucide-react';
import {
  asGateError,
  invokeApplyBiosSetupEdits,
  invokeInspectBiosRomDetail,
  invokeInspectBiosSetup,
  invokePickAndReadTextFile,
  invokePickFirmwareFile,
  invokePickSaveRomFile,
  invokeSaveTextFileViaDialog,
} from '../services/tauriBridge';
import type {
  BiosModifyResult,
  BiosRomInfo,
  BiosSetupInfo,
  GateError,
  QuickControlInfo,
  SetupEditRequest,
  TurboSampleResult,
} from '../types/session';
import { formatBytes } from '../utils/cryptoAndBinary';
import { OperationProgressMeter, useOperationProgress } from './OperationProgress';
import PageHelp from './PageHelp';
import { PAGE_HELP } from '../data/pageHelp';

interface BiosInspectorAndPresetsViewProps {
  romPath: string;
  boundArtifactPath: string | null;
  probeDumpPath?: string | null;
  turboSample?: TurboSampleResult | null;
  onPathChange: (path: string) => void;
  onBindModifiedRom: (path: string) => Promise<void>;
  onContinueToLogo?: (path: string) => void;
}

const QUICK_GROUPS: { title: string; subtitle: string; keys: string[] }[] = [
  {
    title: '显卡与启动 (ReBAR / CSM / OpROM / S3)',
    subtitle: 'Resizable BAR、CSM、OpROM 驱动类型与睡眠/启动显示',
    keys: [
      'above_4g',
      'resize_bar',
      'csm_support',
      'oprom_video',
      'oprom_storage',
      'oprom_other',
      'acpi_sleep',
      'quiet_boot',
    ],
  },
  {
    title: '鸡血超频与负压 (A134C001 / PL1 / PL2 / SVID)',
    subtitle: '全核睿频解锁、Overclocking Lock、倍频、IA/CLR/SA 负压偏移、PL1 时间窗口与 SVID 调压通信',
    keys: [
      'oc_feature',
      'oc_lock',
      'core_max_ratio',
      'core_volt_mv',
      'core_volt_prefix',
      'clr_max_ratio',
      'clr_min_ratio',
      'clr_volt_mv',
      'clr_volt_prefix',
      'sa_volt_mv',
      'sa_volt_prefix',
      'pl1_en',
      'pl1_watts',
      'pl1_time_window',
      'pl2_en',
      'pl2_watts',
      'svid_support',
    ],
  },
  {
    title: '电源与内存稳定性 (C-State / ASPM / MemTest)',
    subtitle: 'C-State、Package C-Limit、DMI ASPM 与内存测试/时序',
    keys: [
      'cpu_c_state',
      'pkg_c_limit',
      'cpu_c3',
      'cpu_c6',
      'pch_dmi_aspm',
      'memtest',
      'cmd_timing',
    ],
  },
];

const BADGE_OK = 'border-emerald-200 bg-emerald-50 text-emerald-800';
const BADGE_WARN = 'border-amber-200 bg-amber-50 text-amber-800';
const BADGE_BAD = 'border-red-200 bg-red-50 text-red-800';
const BADGE_NEUTRAL = 'border-slate-200 bg-slate-50 text-slate-600';
const EMPTY_CONTROLS: QuickControlInfo[] = [];

function controlUid(c: { varstore: string; varOffset: number; dataWidth?: number | null }): string {
  return `${c.varstore}:${c.varOffset}:${c.dataWidth ?? ''}`;
}

function deriveModifiedRomName(romPath: string, suffix: string): string {
  const raw = romPath.split(/[\\/]/).pop() || 'BIOS.rom';
  const dot = raw.lastIndexOf('.');
  const stem = dot > 0 ? raw.slice(0, dot) : raw;
  return `${stem}${suffix}.ROM`;
}

function errorText(err: unknown): string {
  const e = asGateError(err);
  return `${e.message}${e.detail ? ' · ' + e.detail : ''}`;
}

function opcodeLabel(opcode: string): string {
  if (opcode === 'ONE_OF') return '选项';
  if (opcode === 'CHECKBOX') return '开关';
  if (opcode === 'NUMERIC') return '数值';
  return opcode || '未知';
}

function optionLabel(control: QuickControlInfo, value: number): string {
  const opt = control.options.find((o) => o.value === value);
  if (opt && opt.label.trim()) return opt.label.trim();
  return `0x${value.toString(16).toUpperCase()}`;
}

function describeValue(control: QuickControlInfo, value: number): string {
  if (control.opcode === 'ONE_OF') {
    const opt = control.options.find((o) => o.value === value);
    if (opt) return `${opt.label || `0x${value.toString(16).toUpperCase()}`} (${value})`;
    return `未知选项 ${value}`;
  }
  if (control.opcode === 'CHECKBOX') {
    return value !== 0 ? '启用 (1)' : '禁用 (0)';
  }
  return String(value);
}

function clampNumericValue(control: QuickControlInfo, raw: number): number {
  const min = control.minValue ?? 0;
  const fallbackMax = control.dataWidth <= 1 ? 0xff : 0xffff;
  const max = control.maxValue ?? fallbackMax;
  let value = Number.isFinite(raw) ? Math.trunc(raw) : control.currentValue;
  value = Math.max(min, Math.min(max, value));
  const step = control.step && control.step > 0 ? control.step : 0;
  if (step > 0) {
    const aligned = min + Math.round((value - min) / step) * step;
    value = Math.max(min, Math.min(max, aligned));
  }
  return value;
}

function logoModeLabel(mode: string): string {
  if (mode === 'GOP_LOGO_DXE') return 'SnowModGopLogoDxe (5A90D302)';
  if (mode === 'STATIC_7BB28B99') return 'AMI 静态 Logo (7BB28B99)';
  if (mode === 'NONE') return '未检出';
  return mode || '未知';
}

function imageKindLabel(kind: string): string {
  if (kind === '16MB_FULL') return '16MB 完整固件';
  if (kind === '8MB_BIOS_ONLY') return '8MB 纯 BIOS';
  return kind || '未知镜像';
}

function unlockedMenuBadge(status: string): string {
  if (status === 'UNLOCKED' || status === 'OPEN') return 'border-emerald-300 bg-emerald-50 text-emerald-800';
  if (status === 'LOCKED') return 'border-amber-300 bg-amber-50 text-amber-800';
  return 'border-slate-300 bg-slate-50 text-slate-600';
}

function unlockedMenuLabel(status: string): string {
  if (status === 'OPEN') return '原本开放';
  if (status === 'UNLOCKED') return '已解锁';
  if (status === 'LOCKED') return '被锁定';
  return status;
}

interface TurboStatusSummary {
  isTurbo: boolean;
  headline: string;
  methods: string[];
  accessories: string[];
  caution: string | null;
}

function summarizeTurboStatus(rom: BiosRomInfo): TurboStatusSummary {
  const f = rom.features;
  const methods: string[] = [];
  if (f.hasA134C001) methods.push('A134C001 全动态鸡血');
  if (f.hasSer8989) methods.push('Ser8989 固定降压鸡血（DXE Turbo Hack）');
  if (!rom.has306f2) methods.push('0x306F2 微码清除（无微码鸡血）');

  const accessories: string[] = [];
  if (f.ppmPatched) accessories.push('PpmInitialize 防覆写补丁');
  if (f.hasA134S3Pei) accessories.push('A134S3Pei S3 唤醒恢复');
  if (f.hasMpAll) accessories.push(`双路 ${f.mpAllName || 'MpAll'} 同步`);

  const isTurbo = methods.length > 0;
  let caution: string | null = null;
  if (isTurbo && rom.has306f2) {
    caution = '0x306F2 微码仍在：会限制 E5 v3 全核睿频，鸡血可能不生效。';
  } else if (!isTurbo && rom.has306f2) {
    caution = '0x306F2 微码仍在，未检出鸡血组件（原厂未鸡血）。';
  } else if (!isTurbo) {
    caution = '未检出 A134C001 等鸡血组件。';
  }

  return { isTurbo, headline: isTurbo ? '已鸡血' : '未鸡血', methods, accessories, caution };
}


interface ControlRowProps {
  control: QuickControlInfo;
  effectiveValue: number;
  modified: boolean;
  onChange: (value: number) => void;
  onReset: () => void;
  showForm?: boolean;
  showExpertMeta?: boolean;
}

function ControlRow({
  control,
  effectiveValue,
  modified,
  onChange,
  onReset,
  showForm,
  showExpertMeta = true,
}: ControlRowProps) {
  const [copied, setCopied] = useState(false);
  const numericMin = control.minValue ?? 0;
  const numericMax = control.maxValue ?? (control.dataWidth <= 1 ? 0xff : 0xffff);
  const numericStep = control.step && control.step > 0 ? control.step : 1;
  const offsetText = `0x${control.varOffset.toString(16).toUpperCase().padStart(4, '0')}`;
  const tooltip = [control.englishTitle, control.help].filter(Boolean).join('\n');
  const effectiveOptions =
    control.opcode === 'ONE_OF' &&
    !control.options.some((o) => o.value === effectiveValue)
      ? [{ label: `当前值 ${effectiveValue}`, value: effectiveValue }]
      : [];

  const copyLocation = async () => {
    try {
      await navigator.clipboard.writeText(control.varstore + offsetText);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // ignore clipboard failures
    }
  };

  return (
    <div
      className={
        'rounded-lg border p-3 transition-colors ' +
        (modified ? 'border-blue-300 bg-blue-50/40' : 'border-slate-200 bg-white')
      }
      title={tooltip}
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="text-xs font-semibold text-slate-900">{control.title}</span>
            {showExpertMeta && control.key && (
              <span className="rounded border border-blue-200 bg-blue-50 px-1.5 py-0.5 font-mono text-[10px] font-medium text-blue-700">
                {control.key}
              </span>
            )}
            {showExpertMeta && (
              <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-500">
                {opcodeLabel(control.opcode)}
              </span>
            )}
            {showForm && (
              <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-500">
                {control.module} · {control.formTitle}
              </span>
            )}
            {showExpertMeta && control.suppressed && (
              <span className="rounded border border-amber-200 bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-800">
                已隐藏 Suppressed
              </span>
            )}
            {showExpertMeta && control.grayedOut && (
              <span className="rounded border border-slate-300 bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-600">
                置灰 GrayedOut
              </span>
            )}
            {modified && (
              <span className="rounded border border-blue-300 bg-blue-100 px-1.5 py-0.5 text-[10px] font-medium text-blue-800">
                已修改
              </span>
            )}
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-slate-500">
            {control.englishTitle && control.englishTitle !== control.title && (
              <span className="text-slate-600">{control.englishTitle}</span>
            )}
            {showExpertMeta && (
              <button
                type="button"
                onClick={copyLocation}
                title="复制 varstore[offset]"
                className="inline-flex items-center gap-1 rounded bg-slate-50 px-1 py-0.5 font-mono text-[10px] text-slate-600 hover:bg-slate-100"
              >
                {copied ? <Check className="h-3 w-3 text-emerald-600" /> : <Copy className="h-3 w-3" />}
                {control.varstore}[{offsetText}]
              </button>
            )}
            <span className="font-mono text-slate-500">
              当前 <span className={modified ? 'font-semibold text-blue-800' : 'text-slate-800'}>{describeValue(control, effectiveValue)}</span>
            </span>
            <span className="font-mono text-slate-400">
              原值 {describeValue(control, control.currentValue)}
            </span>
          </div>
          {control.help && (
            <div className="mt-1 line-clamp-2 text-[11px] leading-relaxed text-slate-500">
              {control.help}
            </div>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {control.opcode === 'ONE_OF' ? (
            <select
              value={String(effectiveValue)}
              onChange={(e) => onChange(Number(e.target.value))}
              className="max-w-56 rounded-md border border-slate-300 bg-white px-2 py-1.5 text-xs text-slate-800"
            >
              {[...control.options, ...effectiveOptions].map((opt) => (
                <option key={`${opt.value}`} value={String(opt.value)}>
                  {opt.label || `0x${opt.value.toString(16).toUpperCase()}`} ({opt.value})
                </option>
              ))}
            </select>
          ) : control.opcode === 'CHECKBOX' ? (
            <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs text-slate-700">
              <input
                type="checkbox"
                className="h-4 w-4 accent-blue-600"
                checked={effectiveValue !== 0}
                onChange={(e) => onChange(e.target.checked ? 1 : 0)}
              />
              {effectiveValue !== 0 ? '启用' : '禁用'}
            </label>
          ) : (
            <div className="flex flex-col items-end gap-0.5">
              <input
                type="number"
                className="w-28 rounded-md border border-slate-300 bg-white px-2 py-1.5 text-right font-mono text-xs text-slate-800"
                value={effectiveValue}
                min={numericMin}
                max={numericMax}
                step={numericStep}
                onChange={(e) => {
                  if (e.target.value === '') return;
                  const raw = Number(e.target.value);
                  if (!Number.isFinite(raw)) return;
                  onChange(clampNumericValue(control, raw));
                }}
              />
              <span className="font-mono text-[10px] text-slate-400">
                {numericMin}..{numericMax} · step {numericStep}
              </span>
            </div>
          )}
          {modified && (
            <button
              type="button"
              onClick={onReset}
              title="恢复原值"
              className="rounded-md border border-slate-300 bg-white p-1.5 text-slate-600 hover:bg-slate-50"
            >
              <RotateCcw className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

export default function BiosInspectorAndPresetsView({
  romPath,
  boundArtifactPath,
  probeDumpPath,
  turboSample,
  onPathChange,
  onBindModifiedRom,
  onContinueToLogo,
}: BiosInspectorAndPresetsViewProps) {
  const [pathDraft, setPathDraft] = useState(romPath);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [romInfo, setRomInfo] = useState<BiosRomInfo | null>(null);
  const [setupData, setSetupData] = useState<BiosSetupInfo | null>(null);
  const [romLoading, setRomLoading] = useState(false);
  const [setupLoading, setSetupLoading] = useState(false);
  const [romError, setRomError] = useState<string | null>(null);
  const [setupError, setSetupError] = useState<string | null>(null);
  const [pendingEdits, setPendingEdits] = useState<Record<string, SetupEditRequest>>({});
  const [menuMode, setMenuMode] = useState<'quick' | 'all'>('quick');
  const [showExpertMeta, setShowExpertMeta] = useState(false);
  const [presetNotice, setPresetNotice] = useState<string | null>(null);
  const [selectedFormKey, setSelectedFormKey] = useState('ALL');
  const [allSearch, setAllSearch] = useState('');
  const [onlyModified, setOnlyModified] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<GateError | null>(null);
  const [result, setResult] = useState<BiosModifyResult | null>(null);
  const [bindingResult, setBindingResult] = useState(false);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [infoPage, setInfoPage] = useState<'info' | 'setup'>('info');

  useEffect(() => {
    window.scrollTo({ top: 0, behavior: 'smooth' });
  }, [infoPage]);

  useEffect(() => {
    setPathDraft(romPath);
  }, [romPath]);

  useEffect(() => {
    let cancelled = false;
    const path = romPath.trim();
    setRomInfo(null);
    setSetupData(null);
    setSelectedFormKey('ALL');
    setAllSearch('');
    setOnlyModified(false);
    setPendingEdits({});
    setResult(null);
    setSaveError(null);
    setRomError(null);
    setSetupError(null);
    if (!path) {
      setRomLoading(false);
      setSetupLoading(false);
      return;
    }
    setRomLoading(true);
    setSetupLoading(true);
    invokeInspectBiosRomDetail(path)
      .then((info) => {
        if (!cancelled) setRomInfo(info);
      })
      .catch((e) => {
        if (!cancelled) {
          setRomInfo(null);
          setRomError(errorText(e));
        }
      })
      .finally(() => {
        if (!cancelled) setRomLoading(false);
      });
    invokeInspectBiosSetup(path)
      .then((info) => {
        if (!cancelled) setSetupData(info);
      })
      .catch((e) => {
        if (!cancelled) {
          setSetupData(null);
          setSetupError(errorText(e));
        }
      })
      .finally(() => {
        if (!cancelled) setSetupLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [romPath, reloadNonce]);

  const handleCopy = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey((cur) => (cur === key ? null : cur)), 1500);
    } catch {
      // ignore clipboard failures
    }
  };

  const applyDraftPath = () => {
    const next = pathDraft.trim();
    if (!next) return;
    if (next === romPath) {
      setReloadNonce((n) => n + 1);
    } else {
      onPathChange(next);
    }
  };

  const handlePickLocal = async () => {
    setRomError(null);
    try {
      const picked = await invokePickFirmwareFile();
      if (!picked) return;
      setPathDraft(picked);
      if (picked === romPath) setReloadNonce((n) => n + 1);
      else onPathChange(picked);
    } catch (e) {
      setRomError(errorText(e));
    }
  };

  const handleUseBound = () => {
    if (!boundArtifactPath) return;
    setPathDraft(boundArtifactPath);
    if (boundArtifactPath === romPath) setReloadNonce((n) => n + 1);
    else onPathChange(boundArtifactPath);
  };

  const handleUseCurrentMachineBios = () => {
    if (!probeDumpPath) return;
    setPathDraft(probeDumpPath);
    if (probeDumpPath === romPath) setReloadNonce((n) => n + 1);
    else onPathChange(probeDumpPath);
  };

  const handleReload = () => {
    const next = pathDraft.trim() || romPath.trim();
    if (!next) return;
    if (next !== romPath) onPathChange(next);
    else setReloadNonce((n) => n + 1);
  };

  const quickByKey = useMemo(() => {
    const map = new Map<string, QuickControlInfo>();
    for (const c of setupData?.quickControls ?? []) {
      if (c.key) map.set(c.key, c);
    }
    return map;
  }, [setupData]);

  const effectiveValueOf = useCallback(
    (control: QuickControlInfo): number => {
      const edit = pendingEdits[controlUid(control)];
      return edit ? edit.value : control.currentValue;
    },
    [pendingEdits]
  );

  const setControlValue = useCallback((control: QuickControlInfo, value: number) => {
    setPendingEdits((prev) => {
      const next = { ...prev };
      const uid = controlUid(control);
      if (value === control.currentValue) {
        delete next[uid];
      } else {
        next[uid] = {
          varstore: control.varstore,
          varOffset: control.varOffset,
          dataWidth: control.dataWidth,
          value,
          label: control.title,
          key: control.key ? control.key : null,
        };
      }
      return next;
    });
  }, []);

  const resetControl = useCallback((control: QuickControlInfo) => {
    setPendingEdits((prev) => {
      const next = { ...prev };
      delete next[controlUid(control)];
      return next;
    });
  }, []);

  const applyPreset = (edits: SetupEditRequest[]) => {
    const map: Record<string, SetupEditRequest> = {};
    const pool = setupData?.allControls ?? EMPTY_CONTROLS;
    for (const edit of edits) {
      let resolved = edit;
      if (!edit.varstore || edit.dataWidth == null) {
        const match = pool.find(
          (c) =>
            (Boolean(edit.key) && c.key === edit.key) ||
            (c.varstore === edit.varstore &&
              c.varOffset === edit.varOffset &&
              (edit.dataWidth == null || c.dataWidth === edit.dataWidth))
        );
        if (!match) continue;
        resolved = {
          ...edit,
          varstore: edit.varstore || match.varstore,
          varOffset: edit.varOffset,
          dataWidth: edit.dataWidth ?? match.dataWidth,
        };
      }
      map[
        controlUid({
          varstore: resolved.varstore,
          varOffset: resolved.varOffset,
          dataWidth: resolved.dataWidth ?? null,
        })
      ] = resolved;
    }
    setPendingEdits(map);
  };

  const handleExportPresetJson = async () => {
    const edits = Object.values(pendingEdits);
    if (edits.length === 0) return;
    setPresetNotice(null);
    setSaveError(null);
    try {
      const payload = JSON.stringify(
        {
          schema: 1,
          exportedAt: new Date().toISOString(),
          sourceFile: romInfo?.fileName ?? romPath,
          edits,
        },
        null,
        2
      );
      const saved = await invokeSaveTextFileViaDialog(
        deriveModifiedRomName(romPath, '_Preset').replace(/\.ROM$/i, '.json'),
        '导出 BIOS 菜单修改方案 (.json)',
        payload,
        romPath
      );
      if (saved) setPresetNotice(`已导出 ${edits.length} 项修改方案到 ${saved}`);
    } catch (e) {
      setSaveError(asGateError(e));
    }
  };

  const handleImportPresetJson = async () => {
    if (!setupData) return;
    setPresetNotice(null);
    setSaveError(null);
    try {
      const text = await invokePickAndReadTextFile('导入 BIOS 菜单修改方案 (.json)');
      if (!text) return;
      const parsed = JSON.parse(text) as { edits?: unknown } | unknown[];
      const rawEdits = Array.isArray(parsed)
        ? parsed
        : parsed && typeof parsed === 'object' && Array.isArray((parsed as { edits?: unknown }).edits)
          ? (parsed as { edits: unknown[] }).edits
          : null;
      if (!rawEdits) {
        throw { code: 'preset_invalid', message: 'JSON 格式无效，未找到 edits 列表' };
      }
      const validEdits: SetupEditRequest[] = [];
      let skipped = 0;
      for (const item of rawEdits) {
        if (!item || typeof item !== 'object') {
          skipped += 1;
          continue;
        }
        const raw = item as Partial<SetupEditRequest>;
        const match = raw.key
          ? setupData.allControls.find((c) => c.key === raw.key)
          : setupData.allControls.find(
              (c) =>
                raw.varstore &&
                c.varstore === raw.varstore &&
                typeof raw.varOffset === 'number' &&
                c.varOffset === raw.varOffset &&
                (raw.dataWidth == null || c.dataWidth === raw.dataWidth)
            );
        if (!match || typeof raw.value !== 'number' || !Number.isInteger(raw.value)) {
          skipped += 1;
          continue;
        }
        const valueOk =
          match.opcode === 'ONE_OF'
            ? match.options.some((o) => o.value === raw.value)
            : match.opcode === 'CHECKBOX'
              ? raw.value === 0 || raw.value === 1
              : raw.value >= (match.minValue ?? 0) &&
                raw.value <= (match.maxValue ?? (match.dataWidth <= 1 ? 0xff : 0xffff));
        if (!valueOk) {
          skipped += 1;
          continue;
        }
        validEdits.push({
          varstore: match.varstore,
          varOffset: match.varOffset,
          dataWidth: match.dataWidth,
          value: raw.value,
          label: match.title,
          key: match.key || null,
        });
      }
      if (validEdits.length === 0) {
        throw { code: 'preset_no_match', message: '导入方案中没有匹配当前 BIOS 菜单树或合法值域的控制项' };
      }
      applyPreset(validEdits);
      setPresetNotice(
        `已导入 ${validEdits.length} 项配置` + (skipped > 0 ? `（跳过 ${skipped} 项不兼容项）` : '')
      );
    } catch (e) {
      setSaveError(asGateError(e));
    }
  };

  const safetyWarnings = useMemo(() => {
    const list: { level: 'danger' | 'warn'; text: string }[] = [];
    const getEffective = (key: string): { control: QuickControlInfo; value: number } | null => {
      const control = quickByKey.get(key);
      if (!control) return null;
      return { control, value: effectiveValueOf(control) };
    };
    const labelOf = (entry: { control: QuickControlInfo; value: number } | null): string => {
      if (!entry) return '';
      return optionLabel(entry.control, entry.value).trim();
    };
    const looksEnabled = (label: string) =>
      /启用|开启|enabled|enable/i.test(label) && !/禁用|关闭|disabled|disable/i.test(label);

    const csm = getEffective('csm_support');
    const a4g = getEffective('above_4g');
    const video = getEffective('oprom_video');
    if (csm && a4g && video) {
      const csmOn = looksEnabled(labelOf(csm));
      const a4gOn = looksEnabled(labelOf(a4g));
      const videoLabel = labelOf(video);
      const videoLegacy = /legacy|传统/i.test(videoLabel);
      if (csmOn && a4gOn && videoLegacy) {
        list.push({
          level: 'danger',
          text:
            `检测到冲突组合：CSM=启用（${labelOf(csm)}）+ Above 4G=启用（${labelOf(a4g)}）+ Video OpROM=Legacy（${videoLabel}）。` +
            '中文 BIOS 下使用 Legacy 显卡驱动并开启 Above 4G 时，可能因缺少 GOP 驱动出现开机画面花屏/错位甚至黑屏；' +
            '建议关闭 Above 4G 或把 Video OpROM 改为 UEFI 驱动。',
        });
      }
    }

    const voltageDomains: [string, string, string][] = [
      ['core_volt_mv', 'core_volt_prefix', '核心电压偏移 (Core)'],
      ['clr_volt_mv', 'clr_volt_prefix', '缓存电压偏移 (CLR)'],
      ['sa_volt_mv', 'sa_volt_prefix', '系统代理电压偏移 (SA)'],
    ];
    const prefixIsNegative = (prefix: { control: QuickControlInfo; value: number } | null) => {
      if (!prefix) return false;
      const label = labelOf(prefix);
      if (/[-−]/.test(label) || /负/.test(label)) return true;
      if (/\+/.test(label) || /正/.test(label)) return false;
      return prefix.value === 1;
    };
    let over80 = false;
    for (const [mvKey, prefixKey, name] of voltageDomains) {
      const mv = getEffective(mvKey);
      if (!mv) continue;
      if (mv.value > 80) over80 = true;
      if (mv.value > 0) {
        const prefix = getEffective(prefixKey);
        if (!prefixIsNegative(prefix)) {
          list.push({
            level: 'danger',
            text:
              `${name} 当前为 ${mv.value} mV 正值，但 ${prefixKey} 当前为 ` +
              `${prefix ? labelOf(prefix) || prefix.value : '缺失'}（不是 [-] 负向）。` +
              'A134C001 只按 [-] 负向偏移生效，请将偏移符号设为 [-] 并避免正值降压偏移。',
          });
        }
      }
    }
    if (over80) {
      list.push({
        level: 'warn',
        text: '检测到电压偏移量超过 80 mV：请从小幅值逐级测试并做稳定性验证（如 Prime95 / 游戏负载），避免直接长期使用。',
      });
    }
    return list;
  }, [effectiveValueOf, quickByKey]);

  const allControls = setupData?.allControls ?? EMPTY_CONTROLS;
  const forms = useMemo(() => {
    const map = new Map<
      string,
      { key: string; module: string; formId: number; title: string; count: number }
    >();
    for (const c of allControls) {
      const module = c.module || '未知';
      const key = `${module}:${c.formId}`;
      const existing = map.get(key);
      if (existing) {
        existing.count += 1;
      } else {
        map.set(key, {
          key,
          module,
          formId: c.formId,
          title: c.formTitle || `Form 0x${c.formId.toString(16).toUpperCase().padStart(4, '0')}`,
          count: 1,
        });
      }
    }
    const order = (m: string) => (m === 'Setup' ? 0 : m === 'Platform' ? 1 : 2);
    return Array.from(map.values()).sort(
      (a, b) => order(a.module) - order(b.module) || a.formId - b.formId
    );
  }, [allControls]);

  const formsByModule = useMemo(() => {
    const groups: { module: string; forms: typeof forms }[] = [];
    for (const form of forms) {
      const last = groups[groups.length - 1];
      if (last && last.module === form.module) {
        last.forms.push(form);
      } else {
        groups.push({ module: form.module, forms: [form] });
      }
    }
    return groups;
  }, [forms]);

  const filteredAllControls = useMemo(() => {
    const q = allSearch.trim().toLowerCase();
    return allControls.filter((c) => {
      if (selectedFormKey !== 'ALL' && `${c.module || '未知'}:${c.formId}` !== selectedFormKey) {
        return false;
      }
      if (onlyModified && !pendingEdits[controlUid(c)]) return false;
      if (!q) return true;
      const haystack = `${c.title} ${c.englishTitle} ${c.help} ${c.key} ${c.varstore} 0x${c.varOffset
        .toString(16)
        .toUpperCase()}`.toLowerCase();
      return haystack.includes(q);
    });
  }, [allControls, allSearch, onlyModified, pendingEdits, selectedFormKey]);

  const pendingCount = Object.keys(pendingEdits).length;

  const handleSave = async () => {
    if (!romPath.trim() || !setupData || pendingCount === 0 || saving) return;
    setSaveError(null);
    setSaving(true);
    try {
      const suggested = deriveModifiedRomName(romPath, '_SetupPreset');
      const outPath = await invokePickSaveRomFile(suggested);
      if (!outPath) return;
      const edits = Object.values(pendingEdits);
      const res = await invokeApplyBiosSetupEdits(romPath, outPath, edits);
      setResult(res);
      setPendingEdits({});
    } catch (e) {
      setSaveError(asGateError(e));
    } finally {
      setSaving(false);
    }
  };

  const handleBindResult = async () => {
    if (!result) return;
    setBindingResult(true);
    setSaveError(null);
    try {
      await onBindModifiedRom(result.outputPath);
    } catch (e) {
      setSaveError(asGateError(e));
    } finally {
      setBindingResult(false);
    }
  };

  const featureBadges: {
    key: string;
    label: string;
    tone: string;
    title?: string;
  }[] = useMemo(() => {
    if (!romInfo) return [];
    const f = romInfo.features;
    const rebarOk = f.rebarMode === 'NATIVE';
    const spfTone = !f.hasSpf ? BADGE_NEUTRAL : f.spfValid ? BADGE_OK : BADGE_BAD;
    return [
      {
        key: 'a134',
        label: f.hasA134C001 ? 'A134C001 全动态鸡血' : 'A134C001 未检出',
        tone: f.hasA134C001 ? BADGE_OK : BADGE_NEUTRAL,
        title: f.a134Summary,
      },
      {
        key: 's3',
        label: f.hasA134S3Pei ? '$S3 A134S3Pei 补丁' : '$S3 A134S3Pei 未检出',
        tone: f.hasA134S3Pei ? BADGE_OK : BADGE_NEUTRAL,
      },
      {
        key: 'mpall',
        label: f.hasMpAll
          ? `双路 MpAll${f.mpAllName ? ' · ' + f.mpAllName : ''}`
          : '双路 MpAll 未检出',
        tone: f.hasMpAll ? BADGE_OK : BADGE_NEUTRAL,
      },
      {
        key: 'ppm',
        label: f.ppmPatched ? 'PpmInitialize 补丁' : 'PpmInitialize 未打补丁',
        tone: f.ppmPatched ? BADGE_OK : BADGE_WARN,
      },
      {
        key: 'rebar',
        label: `ReBAR：${f.rebarMode || '未知'}`,
        tone: rebarOk ? BADGE_OK : BADGE_NEUTRAL,
        title: f.rebarMode === 'NATIVE' ? '原生 PciBus Resizable BAR' : f.rebarMode,
      },
      {
        key: 'logo',
        label: `Logo：${logoModeLabel(f.logoMode)}`,
        tone: f.logoMode === 'NONE' ? BADGE_NEUTRAL : BADGE_OK,
      },
      {
        key: 'zh',
        label: f.isLocalizedZh ? '中文界面' : '非中文界面',
        tone: f.isLocalizedZh ? BADGE_OK : BADGE_NEUTRAL,
      },
      {
        key: 'spf',
        label: !f.hasSpf ? '$SPF 未检出' : f.spfValid ? '$SPF 完整性 OK' : '$SPF 校验失败',
        tone: spfTone,
      },
      {
        key: 'fv',
        label: `FV×${romInfo.fvCount} 校验和 ${romInfo.fvChecksumsOk ? 'OK' : '异常'}`,
        tone: romInfo.fvChecksumsOk ? BADGE_OK : BADGE_BAD,
      },
    ];
  }, [romInfo]);

  const turboStatus = romInfo ? summarizeTurboStatus(romInfo) : null;
  const turboVerified = turboSample ? turboSample.likelyUnlocked : null;
  const turboHeadline = turboVerified === null ? '未知' : turboVerified ? '已鸡血' : '未鸡血';

  const smbiosIdentity = romInfo?.smbiosIdentity ?? null;
  const smbiosBrand =
    smbiosIdentity?.boardManufacturer ?? smbiosIdentity?.systemManufacturer ?? null;
  const smbiosProduct =
    smbiosIdentity?.boardProduct ?? smbiosIdentity?.systemProduct ?? null;
  const smbiosModel =
    [smbiosProduct, smbiosIdentity?.boardVersion ?? smbiosIdentity?.systemVersion ?? null]
      .filter(Boolean)
      .join(' ') || null;

  const setupWarnings = [...(romInfo?.warnings ?? []), ...(setupData?.warnings ?? [])];
  const bothLoading = romLoading || setupLoading;
  const operationProgress = useOperationProgress(bothLoading || saving || bindingResult);

  return (
    <div className="space-y-4">
      <section className="rounded-lg border border-slate-200 bg-white p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <HardDrive className="h-4 w-4 text-blue-700" />
            <h2 className="text-sm font-semibold text-slate-900">目标 BIOS 固件（信息检测与菜单预设）</h2>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={handlePickLocal}
              className="inline-flex items-center gap-1.5 rounded-md border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50"
            >
              <FolderOpen className="h-3.5 w-3.5" /> 选择本地 BIOS (.bin/.rom)
            </button>
            {boundArtifactPath && (
              <button
                type="button"
                onClick={handleUseBound}
                className="inline-flex items-center gap-1.5 rounded-md border border-blue-300 bg-blue-50 px-3 py-1.5 text-xs font-medium text-blue-800 hover:bg-blue-100"
              >
                <CheckCircle2 className="h-3.5 w-3.5" /> 使用已绑定固件
              </button>
            )}
            {probeDumpPath && (
              <button
                type="button"
                onClick={handleUseCurrentMachineBios}
                className="inline-flex items-center gap-1.5 rounded-md border border-emerald-300 bg-emerald-50 px-3 py-1.5 text-xs font-medium text-emerald-800 hover:bg-emerald-100"
              >
                <Cpu className="h-3.5 w-3.5" /> 分析本机当前 BIOS
              </button>
            )}
            <button
              type="button"
              onClick={handleReload}
              disabled={bothLoading || !(pathDraft.trim() || romPath.trim())}
              className="inline-flex items-center gap-1.5 rounded-md bg-slate-900 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
            >
              <RefreshCw className={'h-3.5 w-3.5' + (bothLoading ? ' animate-spin' : '')} /> 重新解析
            </button>
          </div>
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <input
            value={pathDraft}
            onChange={(e) => setPathDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') applyDraftPath();
            }}
            placeholder="粘贴或选择 .bin / .rom 完整路径（回车应用）"
            className="min-w-72 flex-1 rounded-md border border-slate-300 px-2.5 py-1.5 font-mono text-xs"
          />
          {pathDraft.trim() && pathDraft.trim() !== romPath && (
            <button
              type="button"
              onClick={applyDraftPath}
              className="rounded-md border border-blue-300 bg-blue-50 px-3 py-1.5 text-xs font-medium text-blue-800 hover:bg-blue-100"
            >
              应用路径
            </button>
          )}
        </div>
        {boundArtifactPath && (
          <div className="mt-1.5 break-all font-mono text-[11px] text-slate-500">
            已绑定固件：{boundArtifactPath}
          </div>
        )}
        {bothLoading && (
          <div className="mt-2">
            <div className="inline-flex items-center gap-1.5 text-[11px] text-blue-700">
              <Loader2 className="h-3.5 w-3.5 animate-spin" /> 正在解析固件信息与 BIOS 菜单…
            </div>
            {operationProgress && <OperationProgressMeter progress={operationProgress} />}
          </div>
        )}
        {!bothLoading && (saving || bindingResult) && operationProgress && (
          <OperationProgressMeter progress={operationProgress} />
        )}
      </section>

      {!romPath.trim() && (
        <section className="rounded-lg border border-dashed border-slate-300 bg-white p-6 text-center text-xs text-slate-500">
          <FileSearch className="mx-auto h-7 w-7 text-slate-300" />
          <p className="mt-2 font-medium text-slate-700">尚未选择 BIOS 固件</p>
          <p className="mt-1">
            点击「选择本地 BIOS (.bin/.rom)」或「使用已绑定固件」，也可以先到「安全刷写与检测」中校验并绑定固件。
          </p>
        </section>
      )}

      {romError && (
        <div className="flex items-start gap-2 rounded-lg border border-red-200 bg-red-50 p-3 text-xs text-red-800">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          <div>
            <div className="font-semibold">BIOS 固件信息解析失败</div>
            <div className="mt-0.5 break-all">{romError}</div>
          </div>
        </div>
      )}
      {setupError && (
        <div className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 p-3 text-xs text-amber-900">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          <div>
            <div className="font-semibold">BIOS 菜单 / IFR 解析失败</div>
            <div className="mt-0.5 break-all">{setupError}</div>
          </div>
        </div>
      )}

      <PageHelp content={PAGE_HELP.biosOverview} />

      <div className="sticky top-2 z-20 flex flex-wrap items-center gap-2 rounded-lg border border-slate-200 bg-white/95 p-2 text-xs shadow-sm backdrop-blur">
        <span className="px-1 text-slate-500">页面</span>
        <button
          type="button"
          onClick={() => setInfoPage('info')}
          className={
            'rounded-md px-3 py-1.5 font-medium transition-colors ' +
            (infoPage === 'info'
              ? 'bg-blue-700 text-white shadow-sm'
              : 'bg-slate-100 text-slate-600 hover:bg-slate-200')
          }
        >
          {infoPage === 'info' ? '● ' : '○ '}① 本地 BIOS 固件信息
        </button>
        <button
          type="button"
          onClick={() => setInfoPage('setup')}
          className={
            'rounded-md px-3 py-1.5 font-medium transition-colors ' +
            (infoPage === 'setup'
              ? 'bg-blue-700 text-white shadow-sm'
              : 'bg-slate-100 text-slate-600 hover:bg-slate-200')
          }
        >
          {infoPage === 'setup' ? '● ' : '○ '}② 各项菜单预设与修改
        </button>
        <span className="ml-auto text-[11px] text-slate-400">点击页面切换</span>
      </div>

      {infoPage === 'info' && romInfo && (
        <section className="rounded-lg border border-slate-200 bg-white p-4">
          <PageHelp content={PAGE_HELP.biosInfo} />
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-sm font-semibold text-slate-900">1 · 本地 BIOS 固件信息</h2>
            <span className="rounded border border-slate-200 bg-slate-50 px-2 py-0.5 text-[11px] font-medium text-slate-600">
              {imageKindLabel(romInfo.imageKind)} · FV×{romInfo.fvCount}
            </span>
          </div>

          {turboStatus && (
            <div
              className={
                'mt-3 flex flex-wrap items-center gap-x-5 gap-y-2 rounded-lg border-2 px-4 py-3 ' +
                (turboVerified === true
                  ? 'border-emerald-400 bg-emerald-50 text-emerald-950'
                  : 'border-slate-300 bg-slate-50 text-slate-800')
              }
            >
              <div className="flex items-center gap-2">
                <Zap
                  className={
                    'h-9 w-9 ' + (turboVerified === true ? 'text-emerald-600' : 'text-slate-400')
                  }
                />
                <div>
                  <div className="text-[11px] font-medium opacity-70">是否鸡血</div>
                  <div className="text-2xl font-black leading-none tracking-wide">{turboHeadline}</div>
                </div>
              </div>
              <div className="h-10 w-px bg-current opacity-20" />
              <div className="min-w-[280px] flex-1">
                <div className="text-[11px] font-medium opacity-70">鸡血方式</div>
                <div className="text-base font-bold leading-snug">
                  {turboStatus.methods.length > 0
                    ? turboStatus.methods.join(' + ')
                    : '未检出鸡血方式'}
                </div>
                {turboStatus.accessories.length > 0 && (
                  <div className="mt-0.5 text-[11px] opacity-80">
                    配套：{turboStatus.accessories.join(' · ')}
                  </div>
                )}
                {turboStatus.caution && (
                  <div className="mt-0.5 text-[11px] font-medium text-amber-700">
                    {turboStatus.caution}
                  </div>
                )}
                <div className="mt-1 text-[11px] font-medium text-blue-800">
                  {turboSample
                    ? (turboSample.likelyUnlocked ? '本机实测：' : '本机实测未拉升：') +
                      turboSample.summary +
                      '（实测于 ' +
                      turboSample.sampledAt +
                      '）'
                    : '未实测：此卡仅为固件静态特征，是否真的鸡血请到「安全刷写与检测 → 01 只读检测」点「测全核睿频 (2s)」确认。'}
                </div>
              </div>
            </div>
          )}

          <div className="mt-3 grid grid-cols-1 gap-2 text-xs sm:grid-cols-2 lg:grid-cols-3">
            <div className="rounded-md border border-slate-200 bg-slate-50/70 p-3">
              <div className="text-[11px] text-slate-500">文件名 &amp; 体积</div>
              <div className="mt-0.5 break-all font-semibold text-slate-900">{romInfo.fileName}</div>
              <div className="mt-0.5 font-mono text-[11px] text-slate-600">
                {formatBytes(romInfo.sizeBytes)}
              </div>
            </div>
            <div className="rounded-md border border-slate-200 bg-slate-50/70 p-3">
              <div className="text-[11px] text-slate-500">镜像类型</div>
              <div className="mt-0.5 font-semibold text-slate-900">{imageKindLabel(romInfo.imageKind)}</div>
              <div className="mt-0.5 font-mono text-[11px] text-slate-500">{romInfo.imageKind}</div>
            </div>
            <div className="rounded-md border border-slate-200 bg-slate-50/70 p-3">
              <div className="text-[11px] text-slate-500">$FID &amp; 偏移</div>
              <div className="mt-0.5 font-mono font-semibold text-blue-800">
                {romInfo.fid ?? '未检出'}
              </div>
              <div className="mt-0.5 font-mono text-[11px] text-slate-600">
                {romInfo.fidOffsetHex ?? '—'}
              </div>
            </div>
            <div className="rounded-md border border-slate-200 bg-slate-50/70 p-3">
              <div className="text-[11px] text-slate-500">芯片组 / ME 族属</div>
              <div className="mt-0.5 font-semibold text-slate-900">{romInfo.pchFamily || '未知'}</div>
              <div className="mt-0.5 text-[11px] text-slate-500">
                Setup 0x{(romInfo.setupVarSize ?? 0).toString(16).toUpperCase()} · IntelSetup 0x
                {(romInfo.intelSetupVarSize ?? 0).toString(16).toUpperCase()}
              </div>
            </div>
            <div className="rounded-md border border-slate-200 bg-slate-50/70 p-3">
              <div className="text-[11px] text-slate-500">品牌 / 厂商</div>
              <div className="mt-0.5 font-semibold text-slate-900">
                {smbiosBrand ?? '—'}
              </div>
              <div className="mt-0.5 text-[11px] text-slate-600">
                型号 {smbiosModel ?? '—'} · BIOS 厂商 {smbiosIdentity?.biosVendor ?? '—'}
              </div>
              <div className="mt-0.5 text-[11px] text-slate-500">
                BIOS {smbiosIdentity?.biosVersion ?? '—'} · {smbiosIdentity?.biosDate ?? '—'}
                {romInfo.brandTag ? ` · SnowMod 印记 ${romInfo.brandTag}` : ''}
              </div>
            </div>
            <div className="rounded-md border border-slate-200 bg-slate-50/70 p-3 sm:col-span-2 lg:col-span-3">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[11px] text-slate-500">MD5 &amp; SHA-256</span>
                <div className="flex gap-1.5">
                  <button
                    type="button"
                    onClick={() => handleCopy('md5', romInfo.md5)}
                    className="inline-flex items-center gap-1 rounded border border-slate-300 bg-white px-1.5 py-0.5 text-[10px] text-slate-600 hover:bg-slate-50"
                  >
                    {copiedKey === 'md5' ? <Check className="h-3 w-3 text-emerald-600" /> : <Copy className="h-3 w-3" />}
                    复制 MD5
                  </button>
                  <button
                    type="button"
                    onClick={() => handleCopy('sha256', romInfo.sha256)}
                    className="inline-flex items-center gap-1 rounded border border-slate-300 bg-white px-1.5 py-0.5 text-[10px] text-slate-600 hover:bg-slate-50"
                  >
                    {copiedKey === 'sha256' ? <Check className="h-3 w-3 text-emerald-600" /> : <Copy className="h-3 w-3" />}
                    复制 SHA-256
                  </button>
                </div>
              </div>
              <div className="mt-1 space-y-1 font-mono text-[11px] text-slate-600">
                <div className="break-all">
                  <span className="text-slate-400">MD5 </span>
                  {romInfo.md5}
                </div>
                <div className="break-all">
                  <span className="text-slate-400">SHA-256 </span>
                  {romInfo.sha256}
                </div>
              </div>
            </div>
          </div>

          <div className="mt-3 flex flex-wrap gap-1.5">
            {featureBadges.map((badge) => (
              <span
                key={badge.key}
                title={badge.title}
                className={'rounded-md border px-2 py-1 text-[11px] font-medium ' + badge.tone}
              >
                {badge.label}
              </span>
            ))}
          </div>

          <div className="mt-3 rounded-md border border-slate-200 p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 text-xs font-semibold text-slate-800">
                <Cpu className="h-4 w-4 text-slate-600" /> 微码与 FIT
              </div>
              <div className="flex flex-wrap gap-1.5 text-[11px]">
                <span
                  className={
                    'rounded border px-1.5 py-0.5 font-medium ' +
                    (romInfo.has306f2 ? BADGE_BAD : BADGE_OK)
                  }
                >
                  {romInfo.has306f2 ? '0x306F2 存在（阻碍全核睿频）' : '0x306F2 已清除'}
                </span>
                <span
                  className={
                    'rounded border px-1.5 py-0.5 font-medium ' +
                    (romInfo.has406f1 ? BADGE_OK : BADGE_NEUTRAL)
                  }
                >
                  {romInfo.has406f1 ? 'E5 v4 0x406F1 已保留' : 'E5 v4 0x406F1 未检出'}
                </span>
                <span
                  className={
                    'rounded border px-1.5 py-0.5 font-medium ' +
                    (romInfo.mpdtPresent ? BADGE_OK : BADGE_WARN)
                  }
                >
                  {romInfo.mpdtPresent ? 'MPDT 保留' : 'MPDT 未检出'}
                </span>
                <span
                  className={
                    'rounded border px-1.5 py-0.5 font-mono font-medium ' +
                    (romInfo.fitValid ? BADGE_OK : BADGE_BAD)
                  }
                >
                  FIT {romInfo.fitOffsetHex ?? '未找到'} · {romInfo.fitValid ? '有效' : '无效'}
                </span>
              </div>
            </div>
            {romInfo.microcodes.length > 0 ? (
              <div className="mt-2 overflow-x-auto">
                <table className="w-full min-w-[560px] border-collapse text-left text-[11px]">
                  <thead>
                    <tr className="border-b border-slate-200 text-slate-500">
                      <th className="py-1.5 pr-3 font-medium">CPUID</th>
                      <th className="py-1.5 pr-3 font-medium">修订</th>
                      <th className="py-1.5 pr-3 font-medium">日期</th>
                      <th className="py-1.5 pr-3 font-medium">大小</th>
                      <th className="py-1.5 font-medium">标签 / 说明</th>
                    </tr>
                  </thead>
                  <tbody>
                    {romInfo.microcodes.map((mc, idx) => {
                      const is306f2 = /306f2/i.test(mc.cpuidHex);
                      const is406f1 = /406f1/i.test(mc.cpuidHex);
                      return (
                        <tr
                          key={`${mc.cpuidHex}-${mc.revHex}-${idx}`}
                          className={
                            'border-b border-slate-100 ' +
                            (is306f2 ? 'bg-red-50/60' : is406f1 ? 'bg-emerald-50/40' : '')
                          }
                        >
                          <td className="py-1.5 pr-3 font-mono text-slate-800">{mc.cpuidHex}</td>
                          <td className="py-1.5 pr-3 font-mono text-slate-800">{mc.revHex}</td>
                          <td className="py-1.5 pr-3 font-mono text-slate-600">{mc.date}</td>
                          <td className="py-1.5 pr-3 font-mono text-slate-600">
                            {mc.sizeBytes} B
                          </td>
                          <td className="py-1.5 text-slate-600">{mc.tag}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            ) : (
              <p className="mt-2 text-[11px] text-slate-500">未检出微码条目。</p>
            )}
          </div>

          <div className="mt-3 grid grid-cols-1 gap-3 lg:grid-cols-2">
            <div className="rounded-md border border-slate-200 p-3">
              <div className="flex flex-wrap items-baseline gap-2">
                <div className="text-xs font-semibold text-slate-800">隐藏菜单解锁状态</div>
                <span className="text-[10px] text-slate-400">OPEN=原本开放 · UNLOCKED=已解锁 · LOCKED=被锁定</span>
              </div>
              {romInfo.unlockedMenus.length > 0 ? (
                <div className="mt-2 flex flex-wrap gap-1.5">
                  {romInfo.unlockedMenus.map((menu, idx) => (
                    <span
                      key={`${menu.formIdHex}-${menu.title}-${idx}`}
                      className={
                        'inline-flex flex-wrap items-center gap-1 rounded border px-1.5 py-0.5 text-[11px] ' +
                        unlockedMenuBadge(menu.status)
                      }
                    >
                      <span className="font-mono">{menu.formIdHex}</span>
                      <span>{menu.title || '(无标题)'}</span>
                      <span className="font-semibold" title={'原始状态码: ' + menu.status}>{unlockedMenuLabel(menu.status)}</span>
                    </span>
                  ))}
                </div>
              ) : (
                <p className="mt-2 text-[11px] text-slate-500">未检出隐藏菜单解锁状态。</p>
              )}
            </div>
            <div className="rounded-md border border-slate-200 p-3">
              <div className="text-xs font-semibold text-slate-800">SMBIOS 静态字符串</div>
              <div className="mt-2 max-h-28 space-y-0.5 overflow-auto rounded bg-slate-50 p-2 font-mono text-[11px] text-slate-600">
                {romInfo.smbiosStaticStrings.length > 0 ? (
                  romInfo.smbiosStaticStrings.map((s, idx) => (
                    <div key={idx} className="break-all">
                      {s}
                    </div>
                  ))
                ) : (
                  <span className="text-slate-400">未检出</span>
                )}
              </div>
            </div>
          </div>
        </section>
      )}

      {infoPage === 'setup' && setupData && (
        <section className="rounded-lg border border-slate-200 bg-white p-4">
          <PageHelp content={PAGE_HELP.biosSetup} />
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 className="text-sm font-semibold text-slate-900">2 · 各项菜单预设与修改</h2>
              <p className="mt-0.5 text-[11px] text-slate-500">
                Setup IFR {setupData.hasSetupIfr ? '已加载' : '缺失'} · Platform IFR{' '}
                {setupData.hasPlatformIfr ? '已加载' : '缺失'} · Setup 0x
                {(setupData.setupVarSize ?? 0).toString(16).toUpperCase()} 字节 · IntelSetup 0x
                {(setupData.intelSetupVarSize ?? 0).toString(16).toUpperCase()} 字节
              </p>
            </div>
            <div className="inline-flex rounded-md border border-slate-200 bg-slate-100 p-1">
              <button
                type="button"
                onClick={() => setMenuMode('quick')}
                className={
                  'inline-flex items-center gap-1 rounded px-2.5 py-1 text-xs font-medium ' +
                  (menuMode === 'quick'
                    ? 'bg-white text-blue-800 shadow-sm'
                    : 'text-slate-600 hover:text-slate-900')
                }
              >
                <SlidersHorizontal className="h-3.5 w-3.5" /> 核心快捷预设
              </button>
              <button
                type="button"
                onClick={() => setMenuMode('all')}
                className={
                  'inline-flex items-center gap-1 rounded px-2.5 py-1 text-xs font-medium ' +
                  (menuMode === 'all'
                    ? 'bg-white text-blue-800 shadow-sm'
                    : 'text-slate-600 hover:text-slate-900')
                }
              >
                <FileSearch className="h-3.5 w-3.5" /> 完整 BIOS 菜单树
              </button>
            </div>
          </div>

          <div className="mt-3 flex flex-wrap items-center gap-2 rounded-md border border-blue-200 bg-blue-50/60 p-2.5 text-xs">
            <button
              type="button"
              onClick={() => applyPreset(setupData.sweetspot)}
              disabled={setupData.sweetspot.length === 0}
              className="inline-flex items-center gap-1.5 rounded-md bg-blue-700 px-2.5 py-1.5 font-medium text-white hover:bg-blue-800 disabled:opacity-50"
            >
              <Sparkles className="h-3.5 w-3.5" /> 套用甜点推荐预设
            </button>
            <button
              type="button"
              onClick={() => applyPreset(setupData.compatDef)}
              disabled={setupData.compatDef.length === 0}
              className="inline-flex items-center gap-1.5 rounded-md border border-blue-300 bg-white px-2.5 py-1.5 font-medium text-blue-800 hover:bg-blue-50 disabled:opacity-50"
            >
              <ShieldCheck className="h-3.5 w-3.5" /> 套用老卡兼容预设
            </button>
            <button
              type="button"
              onClick={() => setPendingEdits({})}
              disabled={pendingCount === 0}
              className="inline-flex items-center gap-1.5 rounded-md border border-slate-300 bg-white px-2.5 py-1.5 font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
            >
              <RotateCcw className="h-3.5 w-3.5" /> 撤销全部修改
            </button>
            <button
              type="button"
              onClick={handleImportPresetJson}
              className="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1.5 font-medium text-slate-700 hover:bg-slate-50"
            >
              <Upload className="h-3.5 w-3.5" /> 导入方案
            </button>
            <button
              type="button"
              onClick={handleExportPresetJson}
              disabled={pendingCount === 0}
              className="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1.5 font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
            >
              <Download className="h-3.5 w-3.5" /> 导出方案
            </button>
            {menuMode === 'quick' && (
              <label className="ml-auto inline-flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-600">
                <input
                  type="checkbox"
                  checked={showExpertMeta}
                  onChange={(e) => setShowExpertMeta(e.target.checked)}
                />
                显示底层偏移 / 专家标签
              </label>
            )}
            <span className="text-[11px] text-slate-500">
              甜点推荐 {setupData.sweetspot.length} 项 · 老卡兼容 {setupData.compatDef.length} 项 ·
              全量菜单 {setupData.allControls.length} 项
            </span>
          </div>
          {presetNotice && (
            <div className="mt-2 rounded border border-blue-200 bg-blue-50 px-2.5 py-1.5 text-[11px] text-blue-900">
              {presetNotice}
            </div>
          )}

          {safetyWarnings.length > 0 ? (
            <div className="mt-3 space-y-1.5 rounded-md border border-red-200 bg-red-50 p-3 text-xs text-red-900">
              <div className="flex items-center gap-1.5 font-semibold">
                <AlertTriangle className="h-4 w-4 text-red-600" /> 实时安全检查警告（基于当前生效值）
              </div>
              {safetyWarnings.map((warning, idx) => (
                <div
                  key={idx}
                  className={
                    'flex items-start gap-1.5 ' + (warning.level === 'danger' ? 'text-red-900' : 'text-amber-900')
                  }
                >
                  {warning.level === 'danger' ? (
                    <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-red-600" />
                  ) : (
                    <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-600" />
                  )}
                  <span>{warning.text}</span>
                </div>
              ))}
            </div>
          ) : (
            <div className="mt-3 flex items-center gap-1.5 rounded-md border border-emerald-200 bg-emerald-50/60 px-3 py-2 text-[11px] text-emerald-800">
              <CheckCircle2 className="h-3.5 w-3.5" /> 实时安全检查：未发现冲突的
              CSM / Above 4G / Legacy OpROM 组合或电压偏移符号错误。
            </div>
          )}

          {menuMode === 'quick' ? (
            <div className="mt-3 space-y-3">
              {QUICK_GROUPS.map((group) => {
                const controls = group.keys
                  .map((key) => quickByKey.get(key))
                  .filter((c): c is QuickControlInfo => Boolean(c));
                if (controls.length === 0) return null;
                return (
                  <div key={group.title} className="rounded-lg border border-slate-200 bg-slate-50/60 p-3">
                    <div className="flex flex-wrap items-baseline gap-2">
                      <h3 className="text-xs font-semibold text-slate-800">{group.title}</h3>
                      <span className="text-[11px] text-slate-500">{group.subtitle}</span>
                    </div>
                    <div className="mt-2 grid grid-cols-1 gap-2">
                      {controls.map((control) => {
                        const uid = controlUid(control);
                        return (
                          <ControlRow
                            key={uid}
                            control={control}
                            effectiveValue={effectiveValueOf(control)}
                            modified={Boolean(pendingEdits[uid])}
                            onChange={(value) => setControlValue(control, value)}
                            onReset={() => resetControl(control)}
                            showExpertMeta={showExpertMeta}
                          />
                        );
                      })}
                    </div>
                  </div>
                );
              })}
              {setupData.quickControls.length === 0 && (
                <p className="rounded-md border border-amber-200 bg-amber-50 p-3 text-xs text-amber-900">
                  当前固件未匹配到快捷预设控制项，可切换到「完整 BIOS 菜单树」查看全部可编辑菜单项。
                </p>
              )}
            </div>
          ) : (
            <div className="mt-3 grid grid-cols-1 gap-3 lg:grid-cols-[230px_minmax(0,1fr)]">
              <aside className="rounded-md border border-slate-200 bg-slate-50/60 p-2.5 text-xs">
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2 top-2 h-3.5 w-3.5 text-slate-400" />
                  <input
                    value={allSearch}
                    onChange={(e) => setAllSearch(e.target.value)}
                    placeholder="搜索标题 / 帮助 / 偏移…"
                    className="w-full rounded border border-slate-300 bg-white py-1.5 pl-7 pr-2 text-xs"
                  />
                </div>
                <label className="mt-2 flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-600">
                  <input
                    type="checkbox"
                    checked={onlyModified}
                    onChange={(e) => setOnlyModified(e.target.checked)}
                  />
                  仅看已修改
                </label>
                <div className="mt-2 max-h-[560px] space-y-1 overflow-auto pr-1">
                  <button
                    type="button"
                    onClick={() => setSelectedFormKey('ALL')}
                    className={
                      'flex w-full items-center justify-between gap-1 rounded px-1.5 py-1 text-left text-[11px] ' +
                      (selectedFormKey === 'ALL'
                        ? 'bg-blue-100 font-semibold text-blue-900'
                        : 'text-slate-600 hover:bg-slate-100')
                    }
                  >
                    <span>全部表单</span>
                    <span className="text-[10px] text-slate-400">{allControls.length}</span>
                  </button>
                  {formsByModule.map((group) => (
                    <div key={group.module}>
                      <div className="mt-2 px-1.5 text-[10px] font-semibold uppercase tracking-wide text-slate-400">
                        {group.module === 'Setup'
                          ? 'Setup 菜单'
                          : group.module === 'Platform'
                            ? 'Platform 菜单'
                            : group.module}
                      </div>
                      <div className="mt-0.5 space-y-0.5">
                        {group.forms.map((form) => {
                          const active = selectedFormKey === form.key;
                          return (
                            <button
                              key={form.key}
                              type="button"
                              onClick={() => setSelectedFormKey(form.key)}
                              title={form.title}
                              className={
                                'flex w-full items-center justify-between gap-1 rounded px-1.5 py-1 text-left text-[11px] ' +
                                (active
                                  ? 'bg-blue-100 font-semibold text-blue-900'
                                  : 'text-slate-600 hover:bg-slate-100')
                              }
                            >
                              <span className="flex min-w-0 items-center gap-1">
                                <ChevronRight className="h-3 w-3 shrink-0 text-slate-400" />
                                <span className="truncate">
                                  0x{form.formId.toString(16).toUpperCase().padStart(4, '0')} ·{' '}
                                  {form.title}
                                </span>
                              </span>
                              <span className="shrink-0 text-[10px] text-slate-400">{form.count}</span>
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  ))}
                </div>
              </aside>
              <div className="min-w-0">
                <div className="mb-2 flex flex-wrap items-center justify-between gap-2 text-[11px] text-slate-500">
                  <span>
                    当前显示 {filteredAllControls.length} 项（全量 {allControls.length} 项）
                  </span>
                  {selectedFormKey !== 'ALL' && (
                    <button
                      type="button"
                      onClick={() => setSelectedFormKey('ALL')}
                      className="text-blue-700 underline"
                    >
                      返回全部表单
                    </button>
                  )}
                </div>
                <div className="max-h-[600px] space-y-2 overflow-auto pr-1">
                  {filteredAllControls.length > 0 ? (
                    filteredAllControls.map((control) => {
                      const uid = controlUid(control);
                      return (
                        <ControlRow
                          key={`${uid}:${control.module}:${control.formId}:${control.ifrOffset}`}
                          control={control}
                          effectiveValue={effectiveValueOf(control)}
                          modified={Boolean(pendingEdits[uid])}
                          onChange={(value) => setControlValue(control, value)}
                          onReset={() => resetControl(control)}
                          showForm={selectedFormKey === 'ALL'}
                        />
                      );
                    })
                  ) : (
                    <div className="rounded-md border border-dashed border-slate-300 p-5 text-center text-xs text-slate-500">
                      没有符合当前筛选条件的 BIOS 菜单项。
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}

          <div className="sticky bottom-0 z-20 mt-4 rounded-xl border border-slate-200 bg-white/95 p-4 shadow-lg backdrop-blur">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="min-w-0 text-xs">
                <div className="flex flex-wrap items-center gap-2 font-semibold text-slate-900">
                  <Save className="h-4 w-4 text-blue-700" />
                  待写入修改：{pendingCount} 项
                </div>
                <div className="mt-1 text-[11px] text-slate-500">
                  同步写入：NVRAM StdDefaults（含活跃链表尾节点） + 9221315B + $SPF + IFR（已重算 PE/FV/FFS 校验和）
                </div>
              </div>
              <button
                type="button"
                onClick={handleSave}
                disabled={saving || pendingCount === 0 || !romPath.trim()}
                className="inline-flex items-center gap-1.5 rounded-md bg-blue-700 px-3.5 py-2 text-xs font-semibold text-white hover:bg-blue-800 disabled:opacity-50"
              >
                {saving ? (
                  <Loader2 className="h-4 w-4 animate-spin" />
                ) : (
                  <Save className="h-4 w-4" />
                )}
                {saving ? '正在写入并校验…' : '另存为新 BIOS 固件'}
              </button>
            </div>

            {saveError && (
              <div className="mt-3 flex items-start gap-2 rounded-md border border-red-200 bg-red-50 p-2.5 text-xs text-red-800">
                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
                <div>
                  <div className="font-semibold">{saveError.message}</div>
                  {saveError.detail && <div className="mt-0.5 break-all">{saveError.detail}</div>}
                  <div className="mt-0.5 font-mono text-[10px] text-red-500">错误码：{saveError.code}</div>
                </div>
              </div>
            )}

            {result && (
              <div className="mt-3 rounded-md border border-emerald-200 bg-emerald-50/70 p-3 text-xs text-emerald-950">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 font-semibold">
                    <CheckCircle2 className="h-4 w-4 text-emerald-600" /> 新 BIOS 固件已生成并完成四层同步校验
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    {onContinueToLogo && (
                      <button
                        type="button"
                        onClick={() => onContinueToLogo(result.outputPath)}
                        className="inline-flex items-center gap-1.5 rounded-md border border-blue-300 bg-white px-2.5 py-1.5 text-xs font-medium text-blue-800 hover:bg-blue-50"
                      >
                        <ImageIcon className="h-3.5 w-3.5" /> 基于此版继续修改 Logo
                      </button>
                    )}
                    <ButtonBind onBind={handleBindResult} binding={bindingResult} />
                  </div>
                </div>
                <div className="mt-2 space-y-1 font-mono text-[11px]">
                  <div className="break-all">
                    <span className="text-emerald-700">输出路径 </span>
                    {result.outputPath}
                  </div>
                  <div className="break-all">
                    <span className="text-emerald-700">SHA-256 </span>
                    {result.sha256}
                  </div>
                  <div className="break-all">
                    <span className="text-emerald-700">写入层 </span>
                    {result.layers.length > 0 ? result.layers.join(' · ') : '—'}
                  </div>
                  <div className="break-all">
                    <span className="text-emerald-700">大小 </span>
                    {formatBytes(result.sizeBytes)} · 已应用修改 {result.appliedEdits} 项
                  </div>
                </div>
                {result.warnings.length > 0 && (
                  <div className="mt-2 rounded border border-amber-200 bg-amber-50 p-2 text-[11px] text-amber-900">
                    <div className="font-semibold">写入警告</div>
                    <ul className="mt-1 list-disc space-y-0.5 pl-4">
                      {result.warnings.map((w, i) => (
                        <li key={i} className="break-all">
                          {w}
                        </li>
                      ))}
                    </ul>
                  </div>
                )}
              </div>
            )}
          </div>
        </section>
      )}

      {infoPage === 'setup' && setupWarnings.length > 0 && (
        <section className="rounded-lg border border-amber-200 bg-amber-50 p-3 text-xs text-amber-900">
          <div className="flex items-center gap-1.5 font-semibold">
            <Info className="h-4 w-4" /> 解析提示
          </div>
          <ul className="mt-1 list-disc space-y-0.5 pl-5">
            {setupWarnings.map((w, i) => (
              <li key={i} className="break-all">
                {w}
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

function ButtonBind({
  onBind,
  binding,
}: {
  onBind: () => void;
  binding: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onBind}
      disabled={binding}
      className="inline-flex items-center gap-1.5 rounded-md bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-700 disabled:opacity-50"
    >
      {binding ? (
        <Loader2 className="h-3.5 w-3.5 animate-spin" />
      ) : (
        <ArrowRight className="h-3.5 w-3.5" />
      )}
      {binding ? '正在校验并绑定…' : '直接绑定此修改版去刷写'}
    </button>
  );
}
