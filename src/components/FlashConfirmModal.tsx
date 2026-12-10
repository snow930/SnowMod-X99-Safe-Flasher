import React, { useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, Lock, ShieldCheck, X } from 'lucide-react';
import {
  BackupVerificationState,
  FirmwarePackage,
  HardwareProfile,
  OperationalSwitches,
} from '../types/snowmod';
import { shortHash } from '../utils/cryptoAndBinary';

interface FlashConfirmModalProps {
  open: boolean;
  onClose: () => void;
  profile: HardwareProfile;
  selectedPackage: FirmwarePackage | null;
  backup: BackupVerificationState;
  switches: OperationalSwitches;
  onFlashComplete: () => void;
}

const FLASH_STAGES = [
  { pct: 15, label: '校验 FPTW64.exe 二进制 SHA-256 指纹并申请 UAC 受限子进程…' },
  { pct: 35, label: 'Rust 后端二次复检目标固件 $FID 与 bak/ 原厂备份完整性…' },
  { pct: 60, label: '擦除 SPI Flash BIOS Region 扇区 (请勿断电)…' },
  { pct: 85, label: '写入 SnowMod 固件数据块 (Page Program)…' },
  { pct: 100, label: '回读校验 SPI Flash 校验和 — FPT Operation Successful' },
];

export const FlashConfirmModal: React.FC<FlashConfirmModalProps> = ({
  open,
  onClose,
  profile,
  selectedPackage,
  backup,
  switches,
  onFlashComplete,
}) => {
  const [typedFid, setTypedFid] = useState('');
  const [powerConfirmed, setPowerConfirmed] = useState(false);
  const [phase, setPhase] = useState<'CONFIRM' | 'FLASHING' | 'DONE'>('CONFIRM');
  const [stageIndex, setStageIndex] = useState(0);

  useEffect(() => {
    if (open) {
      setTypedFid('');
      setPowerConfirmed(false);
      setPhase('CONFIRM');
      setStageIndex(0);
    }
  }, [open]);

  useEffect(() => {
    if (phase !== 'FLASHING') return;
    if (stageIndex >= FLASH_STAGES.length - 1) {
      const timer = window.setTimeout(() => {
        setPhase('DONE');
        onFlashComplete();
      }, 650);
      return () => window.clearTimeout(timer);
    }
    const timer = window.setTimeout(() => {
      setStageIndex((prev) => prev + 1);
    }, 700);
    return () => window.clearTimeout(timer);
  }, [phase, stageIndex, onFlashComplete]);

  if (!open || !selectedPackage) return null;

  const canProceed =
    typedFid.trim().toUpperCase() === profile.fid.toUpperCase() && powerConfirmed;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4"
      role="dialog"
      aria-modal="true"
      aria-labelledby="flash-modal-title"
    >
      <div className="w-full max-w-lg rounded-lg bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 shadow-xl overflow-hidden">
        <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between">
          <h3 id="flash-modal-title" className="text-base font-semibold text-slate-900 dark:text-slate-100">
            {phase === 'CONFIRM'
              ? '最终刷写安全确认'
              : phase === 'FLASHING'
                ? '正在写入 SPI Flash — 切勿断电'
                : '刷写完成 — 请重启并执行刷后核验'}
          </h3>
          {phase !== 'FLASHING' && (
            <button
              type="button"
              onClick={onClose}
              aria-label="关闭弹窗"
              className="p-1.5 rounded-md text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        {phase === 'CONFIRM' && (
          <div className="p-6 space-y-5">
            <div className="p-3.5 rounded-md bg-amber-50 dark:bg-amber-950/30 border border-amber-200 dark:border-amber-800 flex items-start gap-2.5 text-xs text-amber-900 dark:text-amber-200">
              <AlertTriangle className="w-4 h-4 text-amber-600 shrink-0 mt-0.5" />
              <p className="leading-relaxed">
                刷写过程约耗时 15–30 秒。期间请关闭所有监控/超频软件（如 HWiNFO、CPU-Z、微星小飞机），严禁重启或切断电源。
              </p>
            </div>

            <dl className="grid grid-cols-1 gap-2.5 text-xs border-y border-slate-200 dark:border-slate-800 py-4">
              <div className="flex justify-between gap-4">
                <dt className="text-slate-500 dark:text-slate-400">目标主板与 $FID</dt>
                <dd className="font-mono font-semibold text-slate-900 dark:text-slate-100">
                  {profile.boardModel} · {profile.fid}
                </dd>
              </div>
              <div className="flex justify-between gap-4">
                <dt className="text-slate-500 dark:text-slate-400">待刷固件文件</dt>
                <dd className="font-mono text-slate-900 dark:text-slate-100 truncate">
                  {selectedPackage.filename}
                </dd>
              </div>
              <div className="flex justify-between gap-4">
                <dt className="text-slate-500 dark:text-slate-400">已验证原厂备份</dt>
                <dd className="font-mono text-emerald-700 dark:text-emerald-400">
                  {shortHash(backup.dumpAHash)}
                </dd>
              </div>
              <div className="flex justify-between gap-4">
                <dt className="text-slate-500 dark:text-slate-400">刷写范围模式</dt>
                <dd className="font-mono font-semibold text-slate-900 dark:text-slate-100">
                  {switches.flashMode}
                </dd>
              </div>
            </dl>

            <div className="space-y-3">
              <div>
                <label
                  htmlFor="confirm-fid-input"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1.5"
                >
                  请输入当前主板 $FID 指纹 <span className="font-mono font-semibold text-blue-700 dark:text-blue-400">{profile.fid}</span> 以解锁写入
                </label>
                <input
                  id="confirm-fid-input"
                  type="text"
                  value={typedFid}
                  onChange={(e) => setTypedFid(e.target.value)}
                  placeholder={profile.fid}
                  autoComplete="off"
                  className="w-full h-9 px-3 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-sm text-slate-900 dark:text-slate-100 focus:outline-none focus:ring-2 focus:ring-blue-600"
                />
              </div>

              <label className="flex items-start gap-2.5 text-xs text-slate-700 dark:text-slate-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={powerConfirmed}
                  onChange={(e) => setPowerConfirmed(e.target.checked)}
                  className="mt-0.5 accent-blue-600"
                />
                <span>
                  我已确认供电稳定、已退出硬件监控软件，并知晓原厂备份已保存于 <code className="font-mono">bak/</code> 目录。
                </span>
              </label>
            </div>

            <div className="flex items-center justify-end gap-2.5 pt-2">
              <button
                type="button"
                onClick={onClose}
                className="px-4 py-2 rounded-md border border-slate-300 dark:border-slate-700 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800"
              >
                取消
              </button>
              <button
                type="button"
                disabled={!canProceed}
                onClick={() => setPhase('FLASHING')}
                className={`inline-flex items-center gap-1.5 px-4 py-2 rounded-md text-xs font-semibold transition-colors ${
                  canProceed
                    ? 'bg-blue-700 hover:bg-blue-800 text-white'
                    : 'bg-slate-200 dark:bg-slate-800 text-slate-400 cursor-not-allowed'
                }`}
              >
                {canProceed ? <ShieldCheck className="w-4 h-4" /> : <Lock className="w-4 h-4" />}
                确认开始刷写
              </button>
            </div>
          </div>
        )}

        {phase === 'FLASHING' && (
          <div className="p-6 space-y-5">
            <div className="space-y-2">
              <div className="flex justify-between text-xs font-mono tabular-nums">
                <span className="text-slate-600 dark:text-slate-300">SPI Flash 进度</span>
                <span className="font-semibold text-blue-700 dark:text-blue-400">
                  {FLASH_STAGES[stageIndex].pct}%
                </span>
              </div>
              <div className="h-2 w-full rounded-full bg-slate-100 dark:bg-slate-800 overflow-hidden">
                <div
                  className="h-full bg-blue-700 transition-all duration-300"
                  style={{ width: `${FLASH_STAGES[stageIndex].pct}%` }}
                />
              </div>
            </div>

            <div className="p-3.5 rounded-md bg-slate-950 text-slate-200 font-mono text-xs space-y-1.5">
              {FLASH_STAGES.slice(0, stageIndex + 1).map((s, idx) => (
                <div key={s.pct} className="flex items-start gap-2">
                  <span className="text-emerald-400 shrink-0">[{s.pct.toString().padStart(3, ' ')}%]</span>
                  <span className={idx === stageIndex ? 'text-white' : 'text-slate-400'}>
                    {s.label}
                  </span>
                </div>
              ))}
            </div>
          </div>
        )}

        {phase === 'DONE' && (
          <div className="p-6 space-y-5">
            <div className="flex items-start gap-3">
              <CheckCircle2 className="w-6 h-6 text-emerald-600 shrink-0 mt-0.5" />
              <div>
                <h4 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                  FPTW64 写入与回读校验均已通过
                </h4>
                <p className="text-xs text-slate-600 dark:text-slate-400 mt-1 leading-relaxed">
                  请立即执行<strong>彻底断电重启</strong>（关机并拔电等待 10 秒）。进系统后请打开“刷后核验清单”逐项核对微码、ReBAR 状态与 AIDA64 FPU 烤机温度。
                </p>
              </div>
            </div>

            <div className="flex justify-end">
              <button
                type="button"
                onClick={onClose}
                className="px-4 py-2 rounded-md bg-blue-700 hover:bg-blue-800 text-white text-xs font-medium"
              >
                关闭并前往核验清单
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
