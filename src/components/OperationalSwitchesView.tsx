import React, { useState } from 'react';
import {
  AlertTriangle,
  Check,
  Copy,
  Download,
  Lock,
  ShieldCheck,
  Terminal,
} from 'lucide-react';
import {
  FlashMode,
  HardwareProfile,
  OperationalSwitches,
} from '../types/snowmod';
import { downloadTextFile } from '../utils/reportGenerator';

interface OperationalSwitchesViewProps {
  profile: HardwareProfile;
  switches: OperationalSwitches;
  onUpdateSwitches: (patch: Partial<OperationalSwitches>, logMessage: string) => void;
}

const SPI_REGIONS = [
  { id: 'fd', name: 'Flash Descriptor', range: '0x000000 – 0x000FFF', size: '4 KB', widthPct: 8, fullOnly: true },
  { id: 'gbe', name: 'GbE / MAC', range: '0x001000 – 0x002FFF', size: '8 KB', widthPct: 10, fullOnly: true },
  { id: 'me', name: 'Intel ME Region', range: '0x003000 – 0x4FFFFF', size: '5.0 MB', widthPct: 30, fullOnly: true },
  { id: 'bios', name: 'BIOS Region (UEFI / 微码 / ReBAR)', range: '0x500000 – 0xFFFFFF', size: '11.0 MB', widthPct: 52, fullOnly: false },
];

export const OperationalSwitchesView: React.FC<OperationalSwitchesViewProps> = ({
  profile,
  switches,
  onUpdateSwitches,
}) => {
  const [copiedCmd, setCopiedCmd] = useState(false);
  const [confirmFullModal, setConfirmFullModal] = useState(false);

  const isMeLocked = profile.meStatus === 'FD_LOCKED';

  const handleFlashModeChange = (mode: FlashMode) => {
    if (mode === switches.flashMode) return;
    if (mode === 'FULL') {
      if (isMeLocked) return;
      setConfirmFullModal(true);
      return;
    }
    onUpdateSwitches({ flashMode: 'BIOS_ONLY' }, '已切换刷写模式为 BIOS_ONLY（推荐安全模式）');
  };

  const confirmFullMode = () => {
    setConfirmFullModal(false);
    onUpdateSwitches(
      { flashMode: 'FULL' },
      '已手动确认并切换刷写模式为 FULL（全片 SPI 写入，包含 Descriptor 与 ME）'
    );
  };

  const mcupdateScript = switches.win11McupdateDisabled
    ? `# 禁用 Windows 11 系统微码覆盖（保留 BIOS 0x306F2 鸡血解锁）
takeown /f "C:\\Windows\\System32\\mcupdate_GenuineIntel.dll" /a
icacls "C:\\Windows\\System32\\mcupdate_GenuineIntel.dll" /grant Administrators:F
ren "C:\\Windows\\System32\\mcupdate_GenuineIntel.dll" "mcupdate_GenuineIntel.dll.snowmod_bak"
# 完成后请重启系统使 BIOS 鸡血微码生效`
    : `# 恢复 Windows 11 原厂微软微码（排障或还原状态）
ren "C:\\Windows\\System32\\mcupdate_GenuineIntel.dll.snowmod_bak" "mcupdate_GenuineIntel.dll"
# 重启后 Windows 将重新注入最新安全微码`;

  const handleCopyScript = async () => {
    await navigator.clipboard.writeText(mcupdateScript);
    setCopiedCmd(true);
    window.setTimeout(() => setCopiedCmd(false), 1800);
  };

  return (
    <div className="space-y-8">
      {/* 1. BIOS_ONLY vs FULL Graphical Selector + SPI Flash Partition Map */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden">
        <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex flex-col sm:flex-row sm:items-center sm:justify-between gap-2">
          <div>
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              刷写范围开关（BIOS_ONLY / FULL）
            </h2>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
              直观控制 FPTW64.exe 写入分区范围，默认使用 BIOS_ONLY 避免误擦网卡 MAC 与 Intel ME
            </p>
          </div>
          <div className="inline-flex items-center p-1 rounded-md bg-slate-100 dark:bg-slate-900 border border-slate-200 dark:border-slate-800 shrink-0">
            <button
              type="button"
              onClick={() => handleFlashModeChange('BIOS_ONLY')}
              className={`px-3.5 py-1.5 rounded text-xs font-mono font-semibold transition-colors whitespace-nowrap ${
                switches.flashMode === 'BIOS_ONLY'
                  ? 'bg-white dark:bg-slate-800 text-blue-700 dark:text-blue-400 shadow-sm'
                  : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
              }`}
            >
              BIOS_ONLY (默认)
            </button>
            <button
              type="button"
              onClick={() => handleFlashModeChange('FULL')}
              disabled={isMeLocked}
              className={`px-3.5 py-1.5 rounded text-xs font-mono font-semibold transition-colors whitespace-nowrap inline-flex items-center gap-1 ${
                switches.flashMode === 'FULL'
                  ? 'bg-amber-600 text-white shadow-sm'
                  : isMeLocked
                    ? 'text-slate-400 dark:text-slate-600 cursor-not-allowed'
                    : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
              }`}
            >
              {isMeLocked && <Lock className="w-3 h-3" />}
              FULL (全片写入)
            </button>
          </div>
        </div>

        <div className="p-6 space-y-5">
          {isMeLocked && (
            <div className="p-3.5 rounded-md bg-amber-50 dark:bg-amber-950/30 border border-amber-200 dark:border-amber-800 flex items-start gap-2.5 text-xs text-amber-900 dark:text-amber-200">
              <Lock className="w-4 h-4 text-amber-600 shrink-0 mt-0.5" />
              <span>
                当前板型（{profile.boardModel}）检测到 Flash Descriptor / ME 处于写保护锁定状态，程序已自动锁定为 <code className="font-mono font-semibold">BIOS_ONLY</code> 并禁用 <code className="font-mono font-semibold">FULL</code> 写入。
              </span>
            </div>
          )}

          {/* Visual 16 MB SPI Flash Partition Map */}
          <div>
            <div className="flex items-center justify-between text-xs text-slate-500 dark:text-slate-400 mb-2">
              <span>SPI Flash 16 MB 分区写入映射预览（{profile.spiChip}）</span>
              <span className="font-mono tabular-nums">
                当前参数：{switches.flashMode === 'BIOS_ONLY' ? '-BIOS (安全区)' : '无 -BIOS (全片重写)'}
              </span>
            </div>

            <div className="flex flex-col sm:flex-row w-full rounded-md overflow-hidden border border-slate-300 dark:border-slate-700">
              {SPI_REGIONS.map((region) => {
                const willWrite = switches.flashMode === 'FULL' || !region.fullOnly;
                return (
                  <div
                    key={region.id}
                    style={{ flexBasis: `${region.widthPct}%` }}
                    className={`p-3 border-b sm:border-b-0 sm:border-r last:border-r-0 border-slate-200 dark:border-slate-700 transition-colors ${
                      willWrite
                        ? region.fullOnly
                          ? 'bg-amber-50 dark:bg-amber-950/40'
                          : 'bg-blue-50 dark:bg-blue-950/40'
                        : 'bg-slate-50 dark:bg-slate-900/60'
                    }`}
                  >
                    <div className="text-xs font-semibold text-slate-900 dark:text-slate-100 truncate">
                      {region.name}
                    </div>
                    <div className="font-mono text-[11px] text-slate-500 dark:text-slate-400 mt-1 tabular-nums">
                      {region.size}
                    </div>
                    <div className="mt-2 text-[11px] font-medium">
                      {willWrite ? (
                        <span
                          className={
                            region.fullOnly
                              ? 'text-amber-700 dark:text-amber-400'
                              : 'text-blue-700 dark:text-blue-400'
                          }
                        >
                          将写入覆盖
                        </span>
                      ) : (
                        <span className="text-slate-500 dark:text-slate-400">保持只读跳过</span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-6 pt-2 text-xs text-slate-600 dark:text-slate-400 border-t border-slate-100 dark:border-slate-800">
            <div>
              <div className="font-semibold text-slate-900 dark:text-slate-100 mb-1">
                BIOS_ONLY（95% 众测场景推荐）
              </div>
              <p className="leading-relaxed">
                仅更新 11 MB 的 UEFI BIOS Region（包含 ReBAR 驱动、鸡血微码与温控模块），完整保留主板出厂 ME 固件、网卡 MAC 地址与 Descriptor 权限表，风险最低。
              </p>
            </div>
            <div>
              <div className="font-semibold text-slate-900 dark:text-slate-100 mb-1">
                FULL（仅用于 ME 损坏或跨架构底层重构）
              </div>
              <p className="leading-relaxed">
                全片重写 16 MB SPI Flash。仅当明确需要更新 Intel ME 版本且 ME 未锁定时启用；若刷写中断，需使用 CH341A 编程器夹子救砖。
              </p>
            </div>
          </div>
        </div>
      </section>

      {/* 2. WIN11_MCUPDATE_TOGGLE (Chicken-Blood Turbo Unlock Microcode Toggle) */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden">
        <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
          <div>
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              WIN11_MCUPDATE_TOGGLE（Win11 鸡血补丁微码开关）
            </h2>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
              控制 Windows 11 系统级 <code className="font-mono">mcupdate_GenuineIntel.dll</code> 是否覆盖 BIOS 内置 Haswell-EP (0x306F2) 全核鸡血微码
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={switches.win11McupdateDisabled}
            onClick={() =>
              onUpdateSwitches(
                { win11McupdateDisabled: !switches.win11McupdateDisabled },
                !switches.win11McupdateDisabled
                  ? 'WIN11_MCUPDATE_TOGGLE 已开启：禁用系统 mcupdate_GenuineIntel.dll 覆盖（保留 BIOS 鸡血）'
                  : 'WIN11_MCUPDATE_TOGGLE 已关闭：恢复微软原厂系统微码注入'
              )
            }
            className={`inline-flex items-center gap-2.5 px-4 py-2 rounded-md text-xs font-semibold transition-colors whitespace-nowrap shrink-0 ${
              switches.win11McupdateDisabled
                ? 'bg-emerald-700 hover:bg-emerald-800 text-white'
                : 'bg-slate-200 dark:bg-slate-800 text-slate-800 dark:text-slate-200 hover:bg-slate-300 dark:hover:bg-slate-700'
            }`}
          >
            <span
              className={`inline-block w-2 h-2 rounded-full ${
                switches.win11McupdateDisabled ? 'bg-white' : 'bg-slate-500'
              }`}
            />
            {switches.win11McupdateDisabled
              ? '已禁用系统微码覆盖（鸡血生效）'
              : '微软默认微码（未屏蔽 DLL）'}
          </button>
        </div>

        <div className="p-6 space-y-4">
          <div className="grid grid-cols-1 md:grid-cols-3 gap-4 text-xs pb-4 border-b border-slate-100 dark:border-slate-800">
            <div>
              <span className="text-slate-500 dark:text-slate-400 block">当前处理器</span>
              <span className="font-mono font-medium text-slate-900 dark:text-slate-100 mt-1 block">
                {profile.cpuModel}
              </span>
            </div>
            <div>
              <span className="text-slate-500 dark:text-slate-400 block">目标系统 DLL</span>
              <span className="font-mono font-medium text-slate-900 dark:text-slate-100 mt-1 block">
                {switches.win11McupdateDisabled
                  ? 'mcupdate_GenuineIntel.dll.snowmod_bak'
                  : 'mcupdate_GenuineIntel.dll (激活)'}
              </span>
            </div>
            <div>
              <span className="text-slate-500 dark:text-slate-400 block">重启后预期微码状态</span>
              <span
                className={`font-medium mt-1 block ${
                  switches.win11McupdateDisabled
                    ? 'text-emerald-700 dark:text-emerald-400'
                    : 'text-slate-700 dark:text-slate-300'
                }`}
              >
                {switches.win11McupdateDisabled
                  ? '保留 BIOS 无微码 / 0x00（E5 v3 全核鸡血解锁）'
                  : '由 Windows 11 注入 0x49（标准安全模式）'}
              </span>
            </div>
          </div>

          <div>
            <div className="flex items-center justify-between gap-2 mb-2">
              <span className="inline-flex items-center gap-1.5 text-xs font-medium text-slate-700 dark:text-slate-300">
                <Terminal className="w-3.5 h-3.5 text-slate-400" />
                Rust 提权模块执行的透明命令（可审计 / 可离线单独执行）
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleCopyScript}
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 text-[11px] font-medium text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap"
                >
                  {copiedCmd ? <Check className="w-3 h-3 text-emerald-600" /> : <Copy className="w-3 h-3" />}
                  {copiedCmd ? '已复制' : '复制命令'}
                </button>
                <button
                  type="button"
                  onClick={() =>
                    downloadTextFile(
                      switches.win11McupdateDisabled
                        ? 'disable_win11_mcupdate.ps1'
                        : 'restore_win11_mcupdate.ps1',
                      mcupdateScript
                    )
                  }
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-slate-300 dark:border-slate-700 text-[11px] font-medium text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap"
                >
                  <Download className="w-3 h-3" />
                  下载脚本
                </button>
              </div>
            </div>
            <pre className="p-3.5 rounded-md bg-slate-950 text-slate-100 font-mono text-xs overflow-x-auto leading-relaxed">
              {mcupdateScript}
            </pre>
          </div>
        </div>
      </section>

      {/* 3. Additional Safety Guardrail Toggles */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg divide-y divide-slate-200 dark:divide-slate-800">
        <div className="px-6 py-4">
          <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
            附加工程护栏选项
          </h2>
          <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
            默认全部开启，覆盖刷写前二进制完整性自检、断电风险检测与自动回滚脚本生成
          </p>
        </div>

        <label className="px-6 py-4 flex items-center justify-between gap-4 cursor-pointer hover:bg-slate-50/70 dark:hover:bg-slate-800/30">
          <div>
            <div className="text-sm font-medium text-slate-900 dark:text-slate-100">
              调用前强制核验 FPTW64.exe 自身 SHA-256 指纹
            </div>
            <div className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
              防止第三方魔改包中夹带被篡改或感染病毒的刷写器二进制文件
            </div>
          </div>
          <input
            type="checkbox"
            checked={switches.verifyFptw64BinaryHash}
            onChange={(e) =>
              onUpdateSwitches(
                { verifyFptw64BinaryHash: e.target.checked },
                `FPTW64.exe SHA-256 自检已${e.target.checked ? '开启' : '关闭'}`
              )
            }
            className="w-4 h-4 accent-blue-600 shrink-0"
          />
        </label>

        <label className="px-6 py-4 flex items-center justify-between gap-4 cursor-pointer hover:bg-slate-50/70 dark:hover:bg-slate-800/30">
          <div>
            <div className="text-sm font-medium text-slate-900 dark:text-slate-100">
              备份通过后自动生成 bak/restore_orig.bat 紧急回滚脚本
            </div>
            <div className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
              绑定当前原厂备份路径与 SHA-256，异常时可一键刷回出厂状态
            </div>
          </div>
          <input
            type="checkbox"
            checked={switches.autoGenerateRestoreBat}
            onChange={(e) =>
              onUpdateSwitches(
                { autoGenerateRestoreBat: e.target.checked },
                `自动生成回滚脚本选项已${e.target.checked ? '开启' : '关闭'}`
              )
            }
            className="w-4 h-4 accent-blue-600 shrink-0"
          />
        </label>

        <label className="px-6 py-4 flex items-center justify-between gap-4 cursor-pointer hover:bg-slate-50/70 dark:hover:bg-slate-800/30">
          <div>
            <div className="text-sm font-medium text-slate-900 dark:text-slate-100">
              电源/UPS 状态检测保护
            </div>
            <div className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
              检测到市电断开或 UPS 电量低于 30% 时拒绝启动写入操作
            </div>
          </div>
          <input
            type="checkbox"
            checked={switches.blockOnBatteryOrUpsLow}
            onChange={(e) =>
              onUpdateSwitches(
                { blockOnBatteryOrUpsLow: e.target.checked },
                `电源/UPS 低电量保护已${e.target.checked ? '开启' : '关闭'}`
              )
            }
            className="w-4 h-4 accent-blue-600 shrink-0"
          />
        </label>
      </section>

      {/* Secondary confirmation modal for FULL SPI Flash mode */}
      {confirmFullModal && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4"
          role="dialog"
          aria-modal="true"
        >
          <div className="w-full max-w-md rounded-lg bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 p-6 space-y-4 shadow-xl">
            <div className="flex items-start gap-3">
              <AlertTriangle className="w-5 h-5 text-amber-600 shrink-0 mt-0.5" />
              <div>
                <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                  确认切换至 FULL 全片写入模式？
                </h3>
                <p className="text-xs text-slate-600 dark:text-slate-400 mt-1.5 leading-relaxed">
                  FULL 模式将同时覆写 Flash Descriptor、网卡 MAC (GbE) 与 Intel ME 区域。普通众测仅需使用 <code className="font-mono font-semibold">BIOS_ONLY</code>。请确认你手边备有原厂备份或编程器后再继续。
                </p>
              </div>
            </div>
            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={() => setConfirmFullModal(false)}
                className="px-3.5 py-2 rounded-md border border-slate-300 dark:border-slate-700 text-xs font-medium text-slate-700 dark:text-slate-200"
              >
                保持 BIOS_ONLY
              </button>
              <button
                type="button"
                onClick={confirmFullMode}
                className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-md bg-amber-600 hover:bg-amber-700 text-white text-xs font-semibold"
              >
                <ShieldCheck className="w-3.5 h-3.5" />
                了解风险并切换 FULL
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
