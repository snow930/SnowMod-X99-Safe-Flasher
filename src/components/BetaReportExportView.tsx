import React, { useState } from 'react';
import { Check, Copy, Download, FileCode2, FileText } from 'lucide-react';
import {
  AuditLogEntry,
  BackupVerificationState,
  FirmwarePackage,
  HardwareProfile,
  OperationalSwitches,
  PostFlashChecklist,
} from '../types/snowmod';
import {
  downloadTextFile,
  generateBilibiliCompactReport,
  generateGitHubMarkdownReport,
} from '../utils/reportGenerator';

interface BetaReportExportViewProps {
  profile: HardwareProfile;
  selectedPackage: FirmwarePackage | null;
  backup: BackupVerificationState;
  switches: OperationalSwitches;
  checklist: PostFlashChecklist;
  logs: AuditLogEntry[];
  flashCompleted: boolean;
}

export const BetaReportExportView: React.FC<BetaReportExportViewProps> = ({
  profile,
  selectedPackage,
  backup,
  switches,
  checklist,
  logs,
  flashCompleted,
}) => {
  const [format, setFormat] = useState<'github' | 'bilibili'>('github');
  const [redactSensitive, setRedactSensitive] = useState(true);
  const [copied, setCopied] = useState(false);

  const ctx = {
    profile,
    selectedPackage,
    backup,
    switches,
    checklist,
    logs,
    flashCompleted,
    redactSensitive,
  };

  const reportText =
    format === 'github'
      ? generateGitHubMarkdownReport(ctx)
      : generateBilibiliCompactReport(ctx);

  const dateStamp = new Date().toISOString().slice(0, 10).replace(/-/g, '');

  const handleCopy = async () => {
    await navigator.clipboard.writeText(reportText);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1800);
  };

  const handleDownloadMarkdown = () => {
    downloadTextFile(
      `snowmod_x99_${profile.fid}_${dateStamp}.md`,
      generateGitHubMarkdownReport(ctx),
      'text/markdown;charset=utf-8'
    );
  };

  const handleDownloadJson = () => {
    const jsonPayload = JSON.stringify(
      {
        tool: 'SnowMod X99 Safety Assistant MVP (Tauri v2 + Rust)',
        exportedAt: new Date().toISOString(),
        hardware: profile,
        selectedFirmware: selectedPackage,
        backupVerification: {
          ...backup,
          filePath: redactSensitive
            ? backup.filePath.replace(/C:\\Users\\[^\\]+/gi, 'C:\\Users\\<REDACTED>')
            : backup.filePath,
        },
        switches,
        postFlashChecklist: checklist,
        flashCompleted,
        auditLogs: logs,
      },
      null,
      2
    );
    downloadTextFile(
      `snowmod_x99_${profile.fid}_${dateStamp}.json`,
      jsonPayload,
      'application/json;charset=utf-8'
    );
  };

  return (
    <div className="space-y-8">
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden">
        <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex flex-col lg:flex-row lg:items-center lg:justify-between gap-4">
          <div>
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              硬件信息与众测日志导出
            </h2>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
              自动汇总 $FID 指纹、备份校验 Hash、运维开关及刷后实测温度，一键反馈至 GitHub Issue 或 B 站评论区
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-3 shrink-0">
            <div className="inline-flex items-center p-1 rounded-md bg-slate-100 dark:bg-slate-900 border border-slate-200 dark:border-slate-800">
              <button
                type="button"
                onClick={() => setFormat('github')}
                className={`px-3 py-1.5 rounded text-xs font-medium transition-colors whitespace-nowrap ${
                  format === 'github'
                    ? 'bg-white dark:bg-slate-800 text-slate-900 dark:text-slate-100 shadow-sm'
                    : 'text-slate-600 dark:text-slate-400 hover:text-slate-900'
                }`}
              >
                GitHub Issue 完整版
              </button>
              <button
                type="button"
                onClick={() => setFormat('bilibili')}
                className={`px-3 py-1.5 rounded text-xs font-medium transition-colors whitespace-nowrap ${
                  format === 'bilibili'
                    ? 'bg-white dark:bg-slate-800 text-slate-900 dark:text-slate-100 shadow-sm'
                    : 'text-slate-600 dark:text-slate-400 hover:text-slate-900'
                }`}
              >
                B 站评论精简版
              </button>
            </div>

            <label className="inline-flex items-center gap-1.5 text-xs text-slate-600 dark:text-slate-300 cursor-pointer whitespace-nowrap">
              <input
                type="checkbox"
                checked={redactSensitive}
                onChange={(e) => setRedactSensitive(e.target.checked)}
                className="accent-blue-600"
              />
              脱敏本地用户名路径
            </label>
          </div>
        </div>

        <div className="p-6 space-y-4">
          <div className="flex flex-wrap items-center gap-2.5">
            <button
              type="button"
              onClick={handleCopy}
              className="inline-flex items-center gap-1.5 px-4 py-2 rounded-md bg-blue-700 hover:bg-blue-800 text-white text-xs font-medium transition-colors whitespace-nowrap"
            >
              {copied ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
              {copied
                ? '已复制到剪贴板'
                : format === 'github'
                  ? '复制 GitHub Markdown'
                  : '复制 B 站打卡文案'}
            </button>
            <button
              type="button"
              onClick={handleDownloadMarkdown}
              className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-md border border-slate-300 dark:border-slate-700 text-xs font-medium text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 transition-colors whitespace-nowrap"
            >
              <FileText className="w-3.5 h-3.5" />
              下载 .md 报告
            </button>
            <button
              type="button"
              onClick={handleDownloadJson}
              className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-md border border-slate-300 dark:border-slate-700 text-xs font-medium text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 transition-colors whitespace-nowrap"
            >
              <FileCode2 className="w-3.5 h-3.5" />
              下载 .json 原始诊断包
            </button>
          </div>

          <pre className="p-4 rounded-md bg-slate-950 text-slate-100 font-mono text-xs overflow-x-auto whitespace-pre-wrap leading-relaxed max-h-[460px]">
            {reportText}
          </pre>
        </div>
      </section>

      {/* Audit Log Timeline Table */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden">
        <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between gap-3">
          <div>
            <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
              本次会话操作审计记录（{logs.length} 条）
            </h3>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
              按时间倒序记录所有体检、$FID 拦截、备份校验与开关变更事件
            </p>
          </div>
          <button
            type="button"
            onClick={handleDownloadJson}
            className="inline-flex items-center gap-1.5 text-xs font-medium text-blue-700 dark:text-blue-400 hover:underline whitespace-nowrap"
          >
            <Download className="w-3.5 h-3.5" />
            保存完整日志
          </button>
        </div>

        <div className="overflow-x-auto">
          <table className="w-full text-left border-collapse text-xs">
            <thead>
              <tr className="bg-slate-50 dark:bg-slate-900/60 border-b border-slate-200 dark:border-slate-800 text-slate-500 dark:text-slate-400">
                <th className="py-2.5 px-6 font-medium whitespace-nowrap">时间</th>
                <th className="py-2.5 px-4 font-medium whitespace-nowrap">阶段</th>
                <th className="py-2.5 px-4 font-medium whitespace-nowrap">级别</th>
                <th className="py-2.5 px-6 font-medium">事件说明</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
              {logs.map((entry) => (
                <tr key={entry.id} className="hover:bg-slate-50/70 dark:hover:bg-slate-800/30">
                  <td className="py-2.5 px-6 font-mono text-slate-500 dark:text-slate-400 tabular-nums whitespace-nowrap">
                    {entry.timestamp}
                  </td>
                  <td className="py-2.5 px-4 font-mono text-slate-700 dark:text-slate-300 whitespace-nowrap">
                    {entry.stage}
                  </td>
                  <td className="py-2.5 px-4 font-mono font-semibold whitespace-nowrap">
                    <span
                      className={
                        entry.level === 'SUCCESS'
                          ? 'text-emerald-700 dark:text-emerald-400'
                          : entry.level === 'BLOCK'
                            ? 'text-red-700 dark:text-red-400'
                            : entry.level === 'WARN'
                              ? 'text-amber-700 dark:text-amber-400'
                              : 'text-slate-600 dark:text-slate-400'
                      }
                    >
                      {entry.level}
                    </span>
                  </td>
                  <td className="py-2.5 px-6 text-slate-800 dark:text-slate-200">
                    <div>{entry.message}</div>
                    {entry.detail && (
                      <div className="font-mono text-[11px] text-slate-500 dark:text-slate-400 mt-0.5 break-all">
                        {entry.detail}
                      </div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
};
