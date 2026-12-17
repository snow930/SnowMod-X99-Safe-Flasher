import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  Cpu,
  Download,
  FolderOpen,
  HardDrive,
  Image as ImageIcon,
  Loader2,
  RefreshCw,
  Save,
  SlidersHorizontal,
  Upload,
} from 'lucide-react';
import {
  asGateError,
  invokeExportBiosLogo,
  invokeInspectBiosLogo,
  invokePickImageFile,
  invokePickFirmwareFile,
  invokePickSaveImageFile,
  invokePickSaveRomFile,
  invokeReadImageDataUrl,
  invokeReplaceBiosLogo,
} from '../services/tauriBridge';
import type { BiosLogoInfo, BiosModifyResult, GateError } from '../types/session';
import {
  alignBmpWidth,
  buildLogoPayloadFromCanvas,
  clampBmpHeight,
  drawFittedImage,
} from '../utils/bmpEncoder';
import type { LogoColorMode, LogoFitMode } from '../utils/bmpEncoder';
import { formatBytes } from '../utils/cryptoAndBinary';
import { OperationProgressMeter, useOperationProgress } from './OperationProgress';
import PageHelp from './PageHelp';
import { PAGE_HELP } from '../data/pageHelp';

interface BiosLogoEditorViewProps {
  romPath: string;
  boundArtifactPath: string | null;
  probeDumpPath?: string | null;
  onPathChange: (path: string) => void;
  onBindModifiedRom: (path: string) => Promise<void>;
  onContinueToSetup?: (path: string) => void;
}

type OutputSizeMode = 'original' | '800x600' | '1024x768' | '1200x900' | 'custom';

const FIT_OPTIONS: { value: LogoFitMode; label: string }[] = [
  { value: 'contain', label: '等比居中（黑底推荐）' },
  { value: 'cover', label: '铺满裁剪' },
  { value: 'stretch', label: '拉伸填充' },
];

function deriveStem(romPath: string): string {
  const raw = romPath.split(/[\\/]/).pop() || 'BIOS';
  const dot = raw.lastIndexOf('.');
  return dot > 0 ? raw.slice(0, dot) : raw;
}

function logoModeDisplay(mode: string): string {
  if (mode === 'GOP_LOGO_DXE') return 'SnowModGopLogoDxe (5A90D302 自适应高清)';
  if (mode === 'STATIC_7BB28B99') return 'AMI 静态 Logo (7BB28B99)';
  if (mode === 'NONE') return '未检出';
  return mode || '未知';
}

function logoModeTone(mode: string): string {
  if (mode === 'GOP_LOGO_DXE') return 'border-emerald-200 bg-emerald-50 text-emerald-800';
  if (mode === 'STATIC_7BB28B99') return 'border-blue-200 bg-blue-50 text-blue-800';
  return 'border-amber-200 bg-amber-50 text-amber-800';
}

function errorText(err: unknown): string {
  const e = asGateError(err);
  return `${e.message}${e.detail ? ' · ' + e.detail : ''}`;
}

export default function BiosLogoEditorView({
  romPath,
  boundArtifactPath,
  probeDumpPath,
  onPathChange,
  onBindModifiedRom,
  onContinueToSetup,
}: BiosLogoEditorViewProps) {
  const [pathDraft, setPathDraft] = useState(romPath);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [logoInfo, setLogoInfo] = useState<BiosLogoInfo | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [sourceImage, setSourceImage] = useState<HTMLImageElement | null>(null);
  const [sourceMeta, setSourceMeta] = useState<{
    name: string;
    width: number;
    height: number;
  } | null>(null);
  const [uploadError, setUploadError] = useState<string | null>(null);

  const [fit, setFit] = useState<LogoFitMode>('contain');
  const [blackThreshold, setBlackThreshold] = useState(10);
  const [outputSizeMode, setOutputSizeMode] = useState<OutputSizeMode>('original');
  const [customWidth, setCustomWidth] = useState(800);
  const [customHeight, setCustomHeight] = useState(600);
  const [colorMode, setColorMode] = useState<LogoColorMode>('gray8');

  const [exporting, setExporting] = useState(false);
  const [exportError, setExportError] = useState<string | null>(null);
  const [exportResult, setExportResult] = useState<BiosModifyResult | null>(null);

  const [replacing, setReplacing] = useState(false);
  const [replaceError, setReplaceError] = useState<GateError | null>(null);
  const [replaceResult, setReplaceResult] = useState<BiosModifyResult | null>(null);
  const [updatedLogo, setUpdatedLogo] = useState<BiosLogoInfo | null>(null);
  const [bindingResult, setBindingResult] = useState(false);
  const operationProgress = useOperationProgress(loading || exporting || replacing || bindingResult);

  const previewCanvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    setPathDraft(romPath);
  }, [romPath]);

  useEffect(() => {
    let cancelled = false;
    const path = romPath.trim();
    setLogoInfo(null);
    setLoadError(null);
    setExportError(null);
    setExportResult(null);
    setReplaceError(null);
    setReplaceResult(null);
    setUpdatedLogo(null);
    if (!path) {
      setLoading(false);
      return;
    }
    setLoading(true);
    invokeInspectBiosLogo(path)
      .then((info) => {
        if (!cancelled) setLogoInfo(info);
      })
      .catch((e) => {
        if (!cancelled) {
          setLogoInfo(null);
          setLoadError(errorText(e));
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [romPath, reloadNonce]);

  const isGop = logoInfo?.mode === 'GOP_LOGO_DXE';
  const isStatic = logoInfo?.mode === 'STATIC_7BB28B99';
  const isNone = logoInfo?.mode === 'NONE';

  const targetSize = useMemo(() => {
    if (!logoInfo) return { width: 0, height: 0 };
    if (logoInfo.mode === 'GOP_LOGO_DXE') return { width: 492, height: 400 };
    if (logoInfo.mode === 'STATIC_7BB28B99') {
      switch (outputSizeMode) {
        case 'original':
          return { width: logoInfo.width, height: logoInfo.height };
        case '800x600':
          return { width: 800, height: 600 };
        case '1024x768':
          return { width: 1024, height: 768 };
        case '1200x900':
          return { width: 1200, height: 900 };
        case 'custom':
          return { width: alignBmpWidth(customWidth), height: clampBmpHeight(customHeight) };
        default:
          return { width: logoInfo.width, height: logoInfo.height };
      }
    }
    return { width: 0, height: 0 };
  }, [customHeight, customWidth, logoInfo, outputSizeMode]);

  useEffect(() => {
    const canvas = previewCanvasRef.current;
    if (!canvas) return;
    if (!sourceImage || !logoInfo || logoInfo.mode === 'NONE') return;
    if (targetSize.width <= 0 || targetSize.height <= 0) return;
    if (canvas.width !== targetSize.width) canvas.width = targetSize.width;
    if (canvas.height !== targetSize.height) canvas.height = targetSize.height;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    drawFittedImage(ctx, sourceImage, targetSize.width, targetSize.height, fit);
  }, [fit, logoInfo, sourceImage, targetSize.height, targetSize.width]);

  const handlePickLocal = async () => {
    setLoadError(null);
    try {
      const picked = await invokePickFirmwareFile();
      if (!picked) return;
      setPathDraft(picked);
      if (picked === romPath) setReloadNonce((n) => n + 1);
      else onPathChange(picked);
    } catch (e) {
      setLoadError(errorText(e));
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

  const handlePickImageFile = async () => {
    setUploadError(null);
    try {
      // WebView2 里 <input type="file"> 的 .click() 不会弹框，改走 Tauri 原生文件选择框。
      const path = await invokePickImageFile();
      if (!path) return;
      const dataUrl = await invokeReadImageDataUrl(path);
      const img = new Image();
      await new Promise<void>((resolve, reject) => {
        img.onload = () => resolve();
        img.onerror = () => reject(new Error('decode failed'));
        img.src = dataUrl;
      });
      setSourceImage(img);
      setSourceMeta({
        name: path.replace(/^.*[\\/]/, ''),
        width: img.naturalWidth,
        height: img.naturalHeight,
      });
    } catch (e) {
      setUploadError(errorText(e) + ' · 请改用 PNG / JPG / BMP / WebP 格式。');
    }
  };

  const handleExport = async () => {
    if (!logoInfo || logoInfo.mode === 'NONE' || !romPath.trim() || exporting) return;
    setExportError(null);
    setExportResult(null);
    setExporting(true);
    try {
      const suggested =
        logoInfo.mode === 'GOP_LOGO_DXE'
          ? `${deriveStem(romPath)}_GopLogo.bmp`
          : `${deriveStem(romPath)}_Logo.bmp`;
      const outPath = await invokePickSaveImageFile(suggested);
      if (!outPath) return;
      const res = await invokeExportBiosLogo(romPath, outPath);
      setExportResult(res);
    } catch (e) {
      setExportError(errorText(e));
    } finally {
      setExporting(false);
    }
  };

  const handleReplace = async () => {
    if (
      loading ||
      !logoInfo ||
      logoInfo.mode === 'NONE' ||
      !sourceImage ||
      !romPath.trim() ||
      replacing
    ) {
      return;
    }
    setReplaceError(null);
    setReplaceResult(null);
    setUpdatedLogo(null);
    setReplacing(true);
    try {
      const suggested = `${deriveStem(romPath)}_Logo.ROM`;
      const outPath = await invokePickSaveRomFile(suggested);
      if (!outPath) return;

      const canvas = document.createElement('canvas');
      canvas.width = targetSize.width;
      canvas.height = targetSize.height;
      const ctx = canvas.getContext('2d');
      if (!ctx) throw new Error('无法获取 Canvas 2D 上下文');
      drawFittedImage(ctx, sourceImage, targetSize.width, targetSize.height, fit);
      const payload = buildLogoPayloadFromCanvas(
        canvas,
        logoInfo.mode === 'GOP_LOGO_DXE'
          ? { mode: 'gop', blackThreshold }
          : { mode: 'static', colorMode, blackThreshold }
      );
      const res = await invokeReplaceBiosLogo(
        romPath,
        outPath,
        payload.payloadKind,
        payload.payloadBase64
      );
      setReplaceResult(res);
      try {
        const refreshed = await invokeInspectBiosLogo(res.outputPath);
        setUpdatedLogo(refreshed);
      } catch {
        // Refreshing the output preview is best-effort.
      }
    } catch (e) {
      setReplaceError(asGateError(e));
    } finally {
      setReplacing(false);
    }
  };

  const handleBindResult = async () => {
    if (!replaceResult) return;
    setBindingResult(true);
    setReplaceError(null);
    try {
      await onBindModifiedRom(replaceResult.outputPath);
    } catch (e) {
      setReplaceError(asGateError(e));
    } finally {
      setBindingResult(false);
    }
  };

  return (
    <div className="space-y-4">
      <PageHelp content={PAGE_HELP.logo} />
      <section className="rounded-lg border border-slate-200 bg-white p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <ImageIcon className="h-4 w-4 text-blue-700" />
            <h2 className="text-sm font-semibold text-slate-900">
              目标 BIOS 固件（开机 Logo 修改工作台）
            </h2>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={handlePickLocal}
              className="inline-flex items-center gap-1.5 rounded-md border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50"
            >
              <FolderOpen className="h-3.5 w-3.5" /> 选择本地 BIOS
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
              disabled={loading || !(pathDraft.trim() || romPath.trim())}
              className="inline-flex items-center gap-1.5 rounded-md bg-slate-900 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
            >
              <RefreshCw className={'h-3.5 w-3.5' + (loading ? ' animate-spin' : '')} /> 重新读取
            </button>
          </div>
        </div>
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <input
            value={pathDraft}
            onChange={(e) => setPathDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') handleReload();
            }}
            placeholder="粘贴或选择 .bin / .rom 完整路径（回车应用）"
            className="min-w-72 flex-1 rounded-md border border-slate-300 px-2.5 py-1.5 font-mono text-xs"
          />
          {pathDraft.trim() && pathDraft.trim() !== romPath && (
            <button
              type="button"
              onClick={handleReload}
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
        {loading && (
          <div className="mt-2">
            <div className="inline-flex items-center gap-1.5 text-[11px] text-blue-700">
              <Loader2 className="h-3.5 w-3.5 animate-spin" /> 正在读取固件内开机 Logo 信息…
            </div>
            {operationProgress && <OperationProgressMeter progress={operationProgress} />}
          </div>
        )}
        {!loading && (exporting || replacing || bindingResult) && operationProgress && (
          <OperationProgressMeter progress={operationProgress} />
        )}
      </section>

      {!romPath.trim() && (
        <section className="rounded-lg border border-dashed border-slate-300 bg-white p-6 text-center text-xs text-slate-500">
          <HardDrive className="mx-auto h-7 w-7 text-slate-300" />
          <p className="mt-2 font-medium text-slate-700">尚未选择 BIOS 固件</p>
          <p className="mt-1">
            点击「选择本地 BIOS」或「使用已绑定固件」，也可以先到「安全刷写与检测」中校验并绑定固件。
          </p>
        </section>
      )}

      {loadError && (
        <div className="flex items-start gap-2 rounded-lg border border-red-200 bg-red-50 p-3 text-xs text-red-800">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          <div>
            <div className="font-semibold">开机 Logo 信息读取失败</div>
            <div className="mt-0.5 break-all">{loadError}</div>
          </div>
        </div>
      )}

      {logoInfo && (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          {/* Left column: current logo info + preview + export */}
          <section className="rounded-lg border border-slate-200 bg-white p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-sm font-semibold text-slate-900">
                当前开机 Logo 信息与预览
              </h2>
              <span
                className={
                  'rounded-md border px-2 py-1 text-[11px] font-medium ' +
                  logoModeTone(logoInfo.mode)
                }
              >
                {logoModeDisplay(logoInfo.mode)}
              </span>
            </div>

            <div className="mt-3 grid grid-cols-2 gap-2 text-xs">
              <div className="rounded-md border border-slate-200 bg-slate-50/70 p-2.5">
                <div className="text-[11px] text-slate-500">UI 名称</div>
                <div className="mt-0.5 break-all font-mono text-[11px] font-semibold text-slate-900">
                  {logoInfo.uiName || '—'}
                </div>
              </div>
              <div className="rounded-md border border-slate-200 bg-slate-50/70 p-2.5">
                <div className="text-[11px] text-slate-500">格式</div>
                <div className="mt-0.5 font-mono text-[11px] font-semibold text-slate-900">
                  {logoInfo.format || '—'}
                </div>
              </div>
              <div className="rounded-md border border-slate-200 bg-slate-50/70 p-2.5">
                <div className="text-[11px] text-slate-500">宽 × 高</div>
                <div className="mt-0.5 font-mono text-[11px] font-semibold text-slate-900">
                  {logoInfo.width} × {logoInfo.height}
                </div>
              </div>
              <div className="rounded-md border border-slate-200 bg-slate-50/70 p-2.5">
                <div className="text-[11px] text-slate-500">位深 (bpp)</div>
                <div className="mt-0.5 font-mono text-[11px] font-semibold text-slate-900">
                  {logoInfo.bpp} bpp
                </div>
              </div>
              <div className="rounded-md border border-slate-200 bg-slate-50/70 p-2.5">
                <div className="text-[11px] text-slate-500">原始大小</div>
                <div className="mt-0.5 font-mono text-[11px] text-slate-700">
                  {formatBytes(logoInfo.rawSizeBytes)}
                </div>
              </div>
              <div className="rounded-md border border-slate-200 bg-slate-50/70 p-2.5">
                <div className="text-[11px] text-slate-500">压缩 / FFS 体积</div>
                <div className="mt-0.5 font-mono text-[11px] text-slate-700">
                  {formatBytes(logoInfo.compressedSizeBytes)}
                </div>
              </div>
              <div className="col-span-2 rounded-md border border-slate-200 bg-slate-50/70 p-2.5">
                <div className="text-[11px] text-slate-500">模块 GUID</div>
                <div className="mt-0.5 break-all font-mono text-[11px] text-slate-700">
                  {logoInfo.moduleGuid || '—'}
                </div>
              </div>
            </div>

            {logoInfo.notes && (
              <p className="mt-2 rounded-md bg-slate-50 p-2 text-[11px] leading-relaxed text-slate-600">
                {logoInfo.notes}
              </p>
            )}

            <div className="mt-3">
              <div className="mb-1 text-[11px] text-slate-500">当前固件内 Logo 预览</div>
              {logoInfo.previewDataUrl ? (
                <div className="flex min-h-44 items-center justify-center overflow-hidden rounded-lg border border-slate-700 bg-slate-950 p-3">
                  <img
                    src={logoInfo.previewDataUrl}
                    alt="当前开机 Logo"
                    className="max-h-64 max-w-full object-contain"
                  />
                </div>
              ) : (
                <div className="flex min-h-44 items-center justify-center rounded-lg border border-slate-700 bg-slate-950 p-3 text-[11px] text-slate-500">
                  当前 Logo 无可用预览数据
                </div>
              )}
            </div>

            <div className="mt-3 flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={handleExport}
                disabled={exporting || logoInfo.mode === 'NONE' || !romPath.trim()}
                className="inline-flex items-center gap-1.5 rounded-md border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 disabled:opacity-50"
              >
                {exporting ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Download className="h-3.5 w-3.5" />
                )}
                {exporting ? '正在导出…' : '导出当前 Logo 图片'}
              </button>
              {exportError && (
                <span className="break-all text-[11px] text-red-700">{exportError}</span>
              )}
            </div>
            {exportResult && (
              <div className="mt-2 break-all rounded-md border border-emerald-200 bg-emerald-50 p-2 font-mono text-[11px] text-emerald-900">
                已导出：{exportResult.outputPath}
                <br />
                SHA-256：{exportResult.sha256}
              </div>
            )}
          </section>

          {/* Right column: upload + live preview + replace */}
          <section className="rounded-lg border border-slate-200 bg-white p-4">
            <h2 className="text-sm font-semibold text-slate-900">上传与替换新 Logo</h2>

            {isNone ? (
              <div className="mt-3 rounded-md border border-amber-200 bg-amber-50 p-3 text-xs text-amber-900">
                <div className="flex items-center gap-1.5 font-semibold">
                  <AlertTriangle className="h-4 w-4" /> 当前固件未检出可替换 Logo 模块
                </div>
                <p className="mt-1 leading-relaxed">
                  在固件中既没有找到 SnowModGopLogoDxe (5A90D302)，也没有找到 AMI 静态 Logo
                  (7BB28B99)。为避免破坏固件结构，本页不提供 Logo 替换操作。
                </p>
              </div>
            ) : (
              <>
                <div className="mt-3 flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={handlePickImageFile}
                    className="inline-flex items-center gap-1.5 rounded-md bg-slate-900 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-800"
                  >
                    <Upload className="h-3.5 w-3.5" /> 选择图片文件…
                  </button>
                  {sourceMeta ? (
                    <span className="break-all text-[11px] text-slate-600">
                      {sourceMeta.name} · 源图 {sourceMeta.width} × {sourceMeta.height}
                    </span>
                  ) : (
                    <span className="text-[11px] text-slate-500">
                      支持 PNG / JPG / BMP / WebP，选择后会自动解码
                    </span>
                  )}
                </div>
                {uploadError && (
                  <p className="mt-1.5 text-[11px] text-red-700">{uploadError}</p>
                )}

                <div className="mt-3 space-y-2.5 rounded-md border border-slate-200 bg-slate-50/60 p-3 text-xs">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="w-24 shrink-0 text-[11px] text-slate-500">适应方式</span>
                    <div className="inline-flex flex-wrap rounded-md border border-slate-200 bg-white p-0.5">
                      {FIT_OPTIONS.map((opt) => (
                        <button
                          key={opt.value}
                          type="button"
                          onClick={() => setFit(opt.value)}
                          className={
                            'rounded px-2 py-1 text-[11px] font-medium ' +
                            (fit === opt.value
                              ? 'bg-blue-700 text-white'
                              : 'text-slate-600 hover:bg-slate-100')
                          }
                        >
                          {opt.label}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div>
                    <div className="flex items-center gap-2">
                      <span className="w-24 shrink-0 text-[11px] text-slate-500">黑底阈值</span>
                      <input
                        type="range"
                        min={0}
                        max={30}
                        step={1}
                        value={blackThreshold}
                        onChange={(e) => setBlackThreshold(Number(e.target.value))}
                        className="flex-1 accent-blue-600"
                      />
                      <span className="w-8 text-right font-mono text-[11px] text-slate-600">
                        {blackThreshold}
                      </span>
                    </div>
                    <div className="mt-1 pl-24 text-[10px] leading-relaxed text-slate-500">
                      亮度灰度 ≤ 阈值时吸附为纯黑 0，用于消除黑底 Logo 的压缩噪点（默认 10，范围
                      0..30）。
                    </div>
                  </div>

                  {isStatic && (
                    <>
                      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <label className="block text-[11px] text-slate-600">
                          输出分辨率
                          <select
                            value={outputSizeMode}
                            onChange={(e) => setOutputSizeMode(e.target.value as OutputSizeMode)}
                            className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2 py-1.5 text-xs text-slate-800"
                          >
                            <option value="original">
                              保持原厂 ({logoInfo.width}×{logoInfo.height})
                            </option>
                            <option value="800x600">800×600</option>
                            <option value="1024x768">1024×768</option>
                            <option value="1200x900">1200×900</option>
                            <option value="custom">自定义</option>
                          </select>
                        </label>
                        <label className="block text-[11px] text-slate-600">
                          颜色模式
                          <select
                            value={colorMode}
                            onChange={(e) => setColorMode(e.target.value as LogoColorMode)}
                            className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2 py-1.5 text-xs text-slate-800"
                          >
                            <option value="gray8">8 位灰度 BMP（体积小，推荐）</option>
                            <option value="rgb24">24 位真彩色 BMP</option>
                          </select>
                        </label>
                      </div>
                      {outputSizeMode === 'custom' && (
                        <div className="grid grid-cols-2 gap-2">
                          <label className="block text-[11px] text-slate-600">
                            宽度 (px，64..1920)
                            <input
                              type="number"
                              min={64}
                              max={1920}
                              step={4}
                              value={customWidth}
                              onChange={(e) => {
                                const v = Number(e.target.value);
                                if (e.target.value !== '' && Number.isFinite(v)) setCustomWidth(v);
                              }}
                              onBlur={() => setCustomWidth(alignBmpWidth(customWidth))}
                              className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2 py-1.5 font-mono text-xs"
                            />
                          </label>
                          <label className="block text-[11px] text-slate-600">
                            高度 (px，64..1200)
                            <input
                              type="number"
                              min={64}
                              max={1200}
                              step={1}
                              value={customHeight}
                              onChange={(e) => {
                                const v = Number(e.target.value);
                                if (e.target.value !== '' && Number.isFinite(v)) setCustomHeight(v);
                              }}
                              onBlur={() => setCustomHeight(clampBmpHeight(customHeight))}
                              className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2 py-1.5 font-mono text-xs"
                            />
                          </label>
                          <div className="col-span-2 text-[10px] text-slate-500">
                            实际输出：{targetSize.width} × {targetSize.height}（宽度自动对齐到 4
                            的倍数，满足 BMP 行对齐）
                          </div>
                        </div>
                      )}
                    </>
                  )}

                  {isGop && (
                    <div className="rounded-md border border-blue-200 bg-blue-50/70 p-2.5 text-[11px] leading-relaxed text-blue-900">
                      <div className="font-semibold">固定 492 × 400 8 位灰度母版</div>
                      <p className="mt-1">
                        SnowModGopLogoDxe 运行时会按屏幕高度比例缩放到约 18.5%（1080p / 2K /
                        4K 自适应高清）。此处会将图片渲染为 492 × 400 灰度母版并写入
                        gLogoMaster。
                      </p>
                    </div>
                  )}
                </div>

                <div className="mt-3 rounded-lg border border-slate-700 bg-slate-950 p-3 shadow-inner">
                  <div className="mb-2 flex flex-wrap items-center justify-between gap-2 font-mono text-[10px] text-slate-500">
                    <span>
                      POST SCREEN PREVIEW ·{' '}
                      {isGop
                        ? 'GOP 492×400 8-bit gray'
                        : `${targetSize.width}×${targetSize.height} · ${
                            colorMode === 'gray8' ? '8-bit gray BMP' : '24-bit RGB BMP'
                          }`}
                    </span>
                    <span>
                      {fit === 'contain'
                        ? '等比居中'
                        : fit === 'cover'
                          ? '铺满裁剪'
                          : '拉伸填充'}
                    </span>
                  </div>
                  <div className="flex min-h-44 items-center justify-center overflow-hidden rounded bg-black p-2">
                    {sourceImage ? (
                      <canvas
                        ref={previewCanvasRef}
                        width={targetSize.width}
                        height={targetSize.height}
                        className="max-h-72 max-w-full rounded-sm"
                      />
                    ) : (
                      <div className="py-10 text-center text-[11px] text-slate-500">
                        选择图片后在此预览实际写入效果（黑底 POST 屏幕模拟）
                      </div>
                    )}
                  </div>
                </div>

                <button
                  type="button"
                  onClick={handleReplace}
                  disabled={loading || replacing || !sourceImage || !romPath.trim()}
                  className="mt-3 inline-flex w-full items-center justify-center gap-1.5 rounded-md bg-blue-700 px-3 py-2 text-xs font-semibold text-white hover:bg-blue-800 disabled:opacity-50"
                >
                  {replacing ? (
                    <Loader2 className="h-4 w-4 animate-spin" />
                  ) : (
                    <Save className="h-4 w-4" />
                  )}
                  {replacing ? '正在写入并另存 BIOS…' : '写入新 Logo 并另存 BIOS'}
                </button>

                {replaceError && (
                  <div className="mt-3 flex items-start gap-2 rounded-md border border-red-200 bg-red-50 p-2.5 text-xs text-red-800">
                    <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
                    <div>
                      <div className="font-semibold">{replaceError.message}</div>
                      {replaceError.detail && (
                        <div className="mt-0.5 break-all">{replaceError.detail}</div>
                      )}
                      <div className="mt-0.5 font-mono text-[10px] text-red-500">
                        错误码：{replaceError.code}
                      </div>
                    </div>
                  </div>
                )}

                {replaceResult && (
                  <div className="mt-3 rounded-md border border-emerald-200 bg-emerald-50/70 p-3 text-xs text-emerald-950">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5 font-semibold">
                        <CheckCircle2 className="h-4 w-4 text-emerald-600" /> 新 Logo 已写入并完成固件校验
                      </div>
                      <div className="flex flex-wrap items-center gap-2">
                        {onContinueToSetup && (
                          <button
                            type="button"
                            onClick={() => onContinueToSetup(replaceResult.outputPath)}
                            className="inline-flex items-center gap-1.5 rounded-md border border-blue-300 bg-white px-2.5 py-1.5 text-xs font-medium text-blue-800 hover:bg-blue-50"
                          >
                            <SlidersHorizontal className="h-3.5 w-3.5" /> 基于此版继续修改菜单预设
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={handleBindResult}
                          disabled={bindingResult}
                          className="inline-flex items-center gap-1.5 rounded-md bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-700 disabled:opacity-50"
                        >
                          {bindingResult ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <ArrowRight className="h-3.5 w-3.5" />
                          )}
                          {bindingResult ? '正在校验并绑定…' : '直接绑定此修改版去刷写'}
                        </button>
                      </div>
                    </div>
                    <div className="mt-2 space-y-1 font-mono text-[11px]">
                      <div className="break-all">
                        <span className="text-emerald-700">输出路径 </span>
                        {replaceResult.outputPath}
                      </div>
                      <div className="break-all">
                        <span className="text-emerald-700">SHA-256 </span>
                        {replaceResult.sha256}
                      </div>
                      <div className="break-all">
                        <span className="text-emerald-700">写入层 </span>
                        {replaceResult.layers.length > 0
                          ? replaceResult.layers.join(' · ')
                          : '—'}
                      </div>
                      <div className="break-all">
                        <span className="text-emerald-700">大小 </span>
                        {formatBytes(replaceResult.sizeBytes)} · 已应用修改{' '}
                        {replaceResult.appliedEdits} 项
                      </div>
                    </div>
                    {replaceResult.warnings.length > 0 && (
                      <div className="mt-2 rounded border border-amber-200 bg-amber-50 p-2 text-[11px] text-amber-900">
                        <div className="font-semibold">写入警告</div>
                        <ul className="mt-1 list-disc space-y-0.5 pl-4">
                          {replaceResult.warnings.map((w, i) => (
                            <li key={i} className="break-all">
                              {w}
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                    {updatedLogo?.previewDataUrl && (
                      <div className="mt-2">
                        <div className="text-[11px] text-emerald-800">
                          已从输出固件回读的新 Logo 预览：
                        </div>
                        <div className="mt-1 flex min-h-32 items-center justify-center overflow-hidden rounded-lg border border-slate-700 bg-slate-950 p-2">
                          <img
                            src={updatedLogo.previewDataUrl}
                            alt="更新后的开机 Logo"
                            className="max-h-48 max-w-full object-contain"
                          />
                        </div>
                      </div>
                    )}
                  </div>
                )}
              </>
            )}
          </section>
        </div>
      )}
    </div>
  );
}
