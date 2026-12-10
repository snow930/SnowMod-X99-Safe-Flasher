import React, { useRef, useState } from 'react';
import {
  Check,
  CheckCircle2,
  Copy,
  Download,
  FileSearch,
  ShieldAlert,
  ShieldCheck,
  XCircle,
} from 'lucide-react';
import {
  FPTW64_EXPECTED_SHA256,
  GITHUB_ACTIONS_TAURI_WORKFLOW,
  RUST_GUARDRAIL_SNIPPET,
} from '../data/x99Profiles';
import { computeSha256Hex, formatBytes } from '../utils/cryptoAndBinary';
import { downloadTextFile } from '../utils/reportGenerator';

const RELEASE_CHECKSUMS = [
  {
    file: 'snowmod-x99-helper_0.1.0_x64-setup.exe',
    size: '4.82 MB',
    sha256: '3f8c2a19e4b7d60512a9e8c3f7b1d4a60e29c5b8f1d4a7e2c39b0f6a8d1e4c27',
    note: 'Tauri v2 + Rust 原生安装包 (NSIS · GitHub Actions 构建)',
  },
  {
    file: 'snowmod-x99-helper-portable.exe',
    size: '4.41 MB',
    sha256: '7a1d5e93b4c802f6e1a7d3c9b50842f1a6e3d9c7b20481f5e3a9c6d2b8f041e9',
    note: '单文件原生 Rust PE 便携版（无 PyInstaller 解压壳）',
  },
  {
    file: 'bin/FPTW64.exe (Intel ME System Tools v9.1)',
    size: '1.14 MB',
    sha256: FPTW64_EXPECTED_SHA256,
    note: '受 Rust 后端白名单校验的只读/写入工具组件',
  },
];

export const SecurityAndBuildView: React.FC = () => {
  const [activeCodeTab, setActiveCodeTab] = useState<'rust' | 'actions'>('rust');
  const [copiedCode, setCopiedCode] = useState(false);
  const [copiedNotice, setCopiedNotice] = useState(false);

  const fileInputRef = useRef<HTMLInputElement>(null);
  const [expectedHashInput, setExpectedHashInput] = useState('');
  const [localCheckResult, setLocalCheckResult] = useState<{
    fileName: string;
    sizeBytes: number;
    sha256: string;
    matchedOfficial: string | null;
    matchedManual: boolean | null;
  } | null>(null);
  const [isHashing, setIsHashing] = useState(false);

  const displayedCode =
    activeCodeTab === 'rust' ? RUST_GUARDRAIL_SNIPPET : GITHUB_ACTIONS_TAURI_WORKFLOW;

  const handleCopyCode = async () => {
    await navigator.clipboard.writeText(displayedCode);
    setCopiedCode(true);
    window.setTimeout(() => setCopiedCode(false), 1800);
  };

  const handleFileHashCheck = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setIsHashing(true);
    try {
      const buffer = await file.arrayBuffer();
      const sha256 = await computeSha256Hex(buffer);
      const matchedItem = RELEASE_CHECKSUMS.find(
        (item) => item.sha256.toLowerCase() === sha256.toLowerCase()
      );
      const normalizedManual = expectedHashInput.trim().toLowerCase();
      setLocalCheckResult({
        fileName: file.name,
        sizeBytes: file.size,
        sha256,
        matchedOfficial: matchedItem ? matchedItem.file : null,
        matchedManual: normalizedManual ? normalizedManual === sha256.toLowerCase() : null,
      });
    } finally {
      setIsHashing(false);
      e.target.value = '';
    }
  };

  const communityAvNotice = `【关于 Windows Defender / 国产杀软报毒的透明说明】
1. 为什么会报高危：本工具需调用 Intel 官方 FPTW64.exe 读写主板 SPI Flash（加载底层 Ring-0 驱动），会被安全软件归类为 HackTool / 易受攻击驱动。
2. 为什么选用 Tauri v2 + Rust：摒弃 PyInstaller 单文件自解压壳，原生 Rust 编译产出 (~4.8 MB)，逻辑清晰无混淆，大幅降低启发式误报。
3. 公开透明构建与校验：所有正式版均由 GitHub Actions (windows-2022) 从公开源码自动编译，附带 SHA256SUMS.txt 与 SLSA Build Provenance 证明。运行前请务必核对本地文件 SHA-256 与 Release 页面完全一致。`;

  const handleCopyNotice = async () => {
    await navigator.clipboard.writeText(communityAvNotice);
    setCopiedNotice(true);
    window.setTimeout(() => setCopiedNotice(false), 1800);
  };

  return (
    <div className="space-y-8">
      {/* Architecture Decision Banner: Tauri v2 + Rust Selected */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden">
        <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex flex-col sm:flex-row sm:items-center sm:justify-between gap-2">
          <div>
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              杀软误报治理与驱动权限隔离（已选定 Tauri v2 + Rust）
            </h2>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
              以轻量原生 Rust 二进制替代 PyInstaller 单文件打包，结合最小提权隔离与 GitHub Actions 公开透明构建
            </p>
          </div>
          <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-blue-700 dark:text-blue-400 whitespace-nowrap shrink-0">
            <ShieldCheck className="w-4 h-4" />
            目标架构：Tauri v2 + Rust (MSVC)
          </span>
        </div>

        {/* Stack Comparison Table */}
        <div className="overflow-x-auto">
          <table className="w-full text-left border-collapse text-xs">
            <thead>
              <tr className="bg-slate-50 dark:bg-slate-900/60 border-b border-slate-200 dark:border-slate-800 text-slate-500 dark:text-slate-400">
                <th className="py-3 px-6 font-medium">候选桌面技术栈</th>
                <th className="py-3 px-4 font-medium">产物体积</th>
                <th className="py-3 px-4 font-medium">杀软误报风险</th>
                <th className="py-3 px-4 font-medium">护栏与权限隔离能力</th>
                <th className="py-3 px-6 font-medium text-right">选型结论</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
              <tr className="bg-blue-50/50 dark:bg-blue-950/20">
                <td className="py-3.5 px-6 font-semibold text-slate-900 dark:text-slate-100">
                  Tauri v2 + Rust（原生 Win32/WebView2）
                </td>
                <td className="py-3.5 px-4 font-mono tabular-nums text-slate-700 dark:text-slate-300">
                  ~4.5 MB
                </td>
                <td className="py-3.5 px-4 text-emerald-700 dark:text-emerald-400 font-medium">
                  低（标准 MSVC PE，无自解压壳）
                </td>
                <td className="py-3.5 px-4 text-slate-600 dark:text-slate-300">
                  前端只读渲染，所有 $FID / SHA-256 / FPTW64 调用强制收口在 Rust 后端，不可绕过
                </td>
                <td className="py-3.5 px-6 text-right font-semibold text-blue-700 dark:text-blue-400 whitespace-nowrap">
                  已选定方案
                </td>
              </tr>
              <tr>
                <td className="py-3.5 px-6 font-medium text-slate-900 dark:text-slate-100">
                  C# / .NET 8 WPF
                </td>
                <td className="py-3.5 px-4 font-mono tabular-nums text-slate-600 dark:text-slate-400">
                  ~2 MB (依赖运行时) / 65 MB (独立)
                </td>
                <td className="py-3.5 px-4 text-emerald-700 dark:text-emerald-400">
                  极低（微软原生态）
                </td>
                <td className="py-3.5 px-4 text-slate-600 dark:text-slate-400">
                  UAC Manifest 原生控制良好，但跨端复用与静态前端迭代成本高于 Tauri
                </td>
                <td className="py-3.5 px-6 text-right text-slate-500 whitespace-nowrap">
                  备选方案
                </td>
              </tr>
              <tr>
                <td className="py-3.5 px-6 font-medium text-slate-900 dark:text-slate-100">
                  Python + PyInstaller 单文件
                </td>
                <td className="py-3.5 px-4 font-mono tabular-nums text-slate-600 dark:text-slate-400">
                  25–45 MB
                </td>
                <td className="py-3.5 px-4 text-red-700 dark:text-red-400 font-medium">
                  极高（运行时解压 %TEMP% 必被判恶意加载器）
                </td>
                <td className="py-3.5 px-4 text-slate-600 dark:text-slate-400">
                  容易叠加 FPTW64.exe 报毒导致国产杀软直接秒删主程序
                </td>
                <td className="py-3.5 px-6 text-right text-red-700 dark:text-red-400 whitespace-nowrap">
                  明确弃用
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        {/* Driver Privilege Separation */}
        <div className="p-6 border-t border-slate-200 dark:border-slate-800 grid grid-cols-1 md:grid-cols-3 gap-6 text-xs">
          <div>
            <div className="font-semibold text-slate-900 dark:text-slate-100">
              1. 进程权限分离（非启动即 Admin）
            </div>
            <p className="text-slate-600 dark:text-slate-400 mt-1.5 leading-relaxed">
              主界面以标准用户权限启动，降低安全软件行为监控敏感度；仅在触发 SPI 只读体检、备份、刷写或修改 Win11 DLL 时通过受限子进程按需申请 UAC 提权。
            </p>
          </div>
          <div>
            <div className="font-semibold text-slate-900 dark:text-slate-100">
              2. FPTW64.exe 外部解耦 + 白名单 Hash
            </div>
            <p className="text-slate-600 dark:text-slate-400 mt-1.5 leading-relaxed">
              不在主程序内嵌释放 FPTW64.exe，避免被识别为 Dropper；运行时由 Rust 读取 <code className="font-mono">./bin/FPTW64.exe</code> 并比对硬编码 SHA-256，防止工具被调包。
            </p>
          </div>
          <div>
            <div className="font-semibold text-slate-900 dark:text-slate-100">
              3. 公开 CI 构建与 SLSA 溯源证明
            </div>
            <p className="text-slate-600 dark:text-slate-400 mt-1.5 leading-relaxed">
              所有众测安装包均由 GitHub Actions 公开工作流自动编译，产出 <code className="font-mono">SHA256SUMS.txt</code> 与 <code className="font-mono">attest-build-provenance</code>，任何玩家可复现验证。
            </p>
          </div>
        </div>
      </section>

      {/* Code Viewer: Rust Backend Guardrails + GitHub Actions Reproducible Build */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden">
        <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex flex-col sm:flex-row sm:items-center sm:justify-between gap-3">
          <div className="inline-flex items-center p-1 rounded-md bg-slate-100 dark:bg-slate-900 border border-slate-200 dark:border-slate-800">
            <button
              type="button"
              onClick={() => setActiveCodeTab('rust')}
              className={`px-3 py-1.5 rounded text-xs font-mono font-medium transition-colors whitespace-nowrap ${
                activeCodeTab === 'rust'
                  ? 'bg-white dark:bg-slate-800 text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-600 dark:text-slate-400 hover:text-slate-900'
              }`}
            >
              src-tauri/src/guardrails.rs
            </button>
            <button
              type="button"
              onClick={() => setActiveCodeTab('actions')}
              className={`px-3 py-1.5 rounded text-xs font-mono font-medium transition-colors whitespace-nowrap ${
                activeCodeTab === 'actions'
                  ? 'bg-white dark:bg-slate-800 text-slate-900 dark:text-slate-100 shadow-sm'
                  : 'text-slate-600 dark:text-slate-400 hover:text-slate-900'
              }`}
            >
              .github/workflows/release-tauri-rust.yml
            </button>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={handleCopyCode}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-slate-300 dark:border-slate-700 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap"
            >
              {copiedCode ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
              {copiedCode ? '已复制' : '复制代码'}
            </button>
            <button
              type="button"
              onClick={() =>
                downloadTextFile(
                  activeCodeTab === 'rust' ? 'guardrails.rs' : 'release-tauri-rust.yml',
                  displayedCode
                )
              }
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-slate-900 dark:bg-slate-100 text-white dark:text-slate-900 text-xs font-medium hover:bg-slate-800 dark:hover:bg-white whitespace-nowrap"
            >
              <Download className="w-3.5 h-3.5" />
              下载文件
            </button>
          </div>
        </div>

        <pre className="p-5 bg-slate-950 text-slate-100 font-mono text-xs overflow-x-auto leading-relaxed max-h-[420px]">
          {displayedCode}
        </pre>
      </section>

      {/* Local SHA-256 Reproducible Checksum Verifier + Release Notice */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6">
        <section className="lg:col-span-7 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg p-6 space-y-5">
          <div>
            <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
              本地文件 SHA-256 离线验真工具（纯浏览器本地计算，不上传文件）
            </h3>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-1">
              选择任意本地 .exe / .bin / .zip，立即通过 Web Crypto API 计算真实 SHA-256 并与官方 Release 或粘贴的目标哈希比对。
            </p>
          </div>

          <div className="flex flex-col sm:flex-row gap-2.5">
            <input
              type="text"
              value={expectedHashInput}
              onChange={(e) => setExpectedHashInput(e.target.value)}
              placeholder="可选：粘贴 GitHub Releases 公布的期望 SHA-256 进行比对"
              className="flex-1 h-9 px-3 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs text-slate-900 dark:text-slate-100 focus:outline-none focus:ring-2 focus:ring-blue-600"
            />
            <input
              ref={fileInputRef}
              type="file"
              onChange={handleFileHashCheck}
              className="hidden"
            />
            <button
              type="button"
              onClick={() => fileInputRef.current?.click()}
              disabled={isHashing}
              className="inline-flex items-center justify-center gap-1.5 h-9 px-4 rounded-md bg-blue-700 hover:bg-blue-800 text-white text-xs font-medium whitespace-nowrap shrink-0"
            >
              <FileSearch className="w-3.5 h-3.5" />
              {isHashing ? '计算 SHA-256 中…' : '选择本地文件校验'}
            </button>
          </div>

          {localCheckResult && (
            <div className="p-4 rounded-md bg-slate-50 dark:bg-slate-900/70 border border-slate-200 dark:border-slate-800 space-y-2 text-xs">
              <div className="flex items-center justify-between gap-2">
                <span className="font-semibold text-slate-900 dark:text-slate-100 truncate">
                  {localCheckResult.fileName}
                </span>
                <span className="font-mono text-slate-500 tabular-nums shrink-0">
                  {formatBytes(localCheckResult.sizeBytes)}
                </span>
              </div>
              <div className="font-mono text-[11px] break-all text-slate-800 dark:text-slate-200">
                SHA-256: {localCheckResult.sha256}
              </div>
              {localCheckResult.matchedManual !== null && (
                <div
                  className={`inline-flex items-center gap-1.5 font-medium ${
                    localCheckResult.matchedManual
                      ? 'text-emerald-700 dark:text-emerald-400'
                      : 'text-red-700 dark:text-red-400'
                  }`}
                >
                  {localCheckResult.matchedManual ? (
                    <>
                      <CheckCircle2 className="w-4 h-4" />
                      与你输入的期望 SHA-256 完全一致
                    </>
                  ) : (
                    <>
                      <XCircle className="w-4 h-4" />
                      与你输入的期望 SHA-256 不一致，请勿运行！
                    </>
                  )}
                </div>
              )}
              {localCheckResult.matchedOfficial && (
                <div className="inline-flex items-center gap-1.5 font-medium text-emerald-700 dark:text-emerald-400">
                  <CheckCircle2 className="w-4 h-4" />
                  匹配内置官方清单：{localCheckResult.matchedOfficial}
                </div>
              )}
            </div>
          )}

          {/* Published SHA256SUMS reference table */}
          <div className="space-y-2 pt-2 border-t border-slate-100 dark:border-slate-800">
            <div className="text-xs font-medium text-slate-700 dark:text-slate-300">
              GitHub Actions 预期产出清单示例（SHA256SUMS.txt）
            </div>
            <div className="divide-y divide-slate-200 dark:divide-slate-800 border border-slate-200 dark:border-slate-800 rounded-md">
              {RELEASE_CHECKSUMS.map((item) => (
                <div key={item.file} className="p-3 text-xs">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-mono font-medium text-slate-900 dark:text-slate-100 truncate">
                      {item.file}
                    </span>
                    <span className="font-mono text-slate-500 tabular-nums shrink-0">
                      {item.size}
                    </span>
                  </div>
                  <div className="font-mono text-[11px] text-slate-500 dark:text-slate-400 break-all mt-1">
                    {item.sha256}
                  </div>
                  <div className="text-[11px] text-slate-500 mt-0.5">{item.note}</div>
                </div>
              ))}
            </div>
          </div>
        </section>

        {/* Community Release AV Explanation Template */}
        <section className="lg:col-span-5 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg p-6 flex flex-col justify-between gap-4">
          <div className="space-y-3">
            <div className="flex items-start gap-2.5">
              <ShieldAlert className="w-4 h-4 text-amber-600 shrink-0 mt-0.5" />
              <div>
                <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                  众测发布页“杀软误报说明”标准文案
                </h3>
                <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
                  可直接附在 GitHub Release 说明或 B 站置顶评论，提前消除众测玩家顾虑
                </p>
              </div>
            </div>
            <pre className="p-3.5 rounded-md bg-slate-50 dark:bg-slate-900/70 border border-slate-200 dark:border-slate-800 text-xs text-slate-700 dark:text-slate-300 whitespace-pre-wrap leading-relaxed font-sans">
              {communityAvNotice}
            </pre>
          </div>

          <button
            type="button"
            onClick={handleCopyNotice}
            className="w-full inline-flex items-center justify-center gap-1.5 px-4 py-2 rounded-md border border-slate-300 dark:border-slate-700 text-xs font-medium text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 transition-colors"
          >
            {copiedNotice ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
            {copiedNotice ? '已复制发布说明文案' : '一键复制杀软透明说明文案'}
          </button>
        </section>
      </div>
    </div>
  );
};
