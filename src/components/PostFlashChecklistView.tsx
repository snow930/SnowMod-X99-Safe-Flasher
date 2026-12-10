import React from 'react';
import {
  ArrowRight,
  CheckCircle2,
  ClipboardCheck,
  RotateCcw,
  Thermometer,
} from 'lucide-react';
import { ActiveTab, HardwareProfile, PostFlashChecklist } from '../types/snowmod';

interface PostFlashChecklistViewProps {
  profile: HardwareProfile;
  checklist: PostFlashChecklist;
  flashCompleted: boolean;
  onUpdateChecklist: (patch: Partial<PostFlashChecklist>) => void;
  onResetChecklist: () => void;
  onNavigateTab: (tab: ActiveTab) => void;
}

export const PostFlashChecklistView: React.FC<PostFlashChecklistViewProps> = ({
  profile,
  checklist,
  flashCompleted,
  onUpdateChecklist,
  onResetChecklist,
  onNavigateTab,
}) => {
  const completedCount = [
    checklist.rebootedCleanly,
    checklist.microcodeVerified,
    checklist.rebarVerified,
    checklist.fpuStressPassed,
    checklist.sleepAndQuadChannelOk,
  ].filter(Boolean).length;

  return (
    <div className="space-y-8">
      {/* Header Summary Strip */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg p-6">
        <div className="flex flex-col md:flex-row md:items-center md:justify-between gap-4">
          <div>
            <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              刷后重启与进系统核验清单
            </h2>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-1">
              填写实测数据后，所有结果会自动汇总进“众测日志导出”，方便直接粘贴到 GitHub Issue 或 B 站评论区。
            </p>
          </div>
          <div className="flex items-center gap-3 shrink-0">
            <span className="font-mono text-sm font-semibold text-slate-900 dark:text-slate-100 tabular-nums">
              完成进度 {completedCount} / 5
            </span>
            <button
              type="button"
              onClick={onResetChecklist}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-slate-300 dark:border-slate-700 text-xs font-medium text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap"
            >
              <RotateCcw className="w-3.5 h-3.5" />
              重置记录
            </button>
            <button
              type="button"
              onClick={() => onNavigateTab('export')}
              className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-md bg-blue-700 hover:bg-blue-800 text-white text-xs font-medium whitespace-nowrap"
            >
              生成众测报告
              <ArrowRight className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        {!flashCompleted && (
          <div className="mt-4 pt-4 border-t border-slate-100 dark:border-slate-800 text-xs text-slate-500 dark:text-slate-400">
            提示：当前会话尚未在工作台点击执行刷写；如果你已在外部或重启后重新打开助手，可直接在此录入核验结果并导出反馈。
          </div>
        )}
      </section>

      {/* Checklist Items */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-lg divide-y divide-slate-200 dark:divide-slate-800">
        {/* Item 1: Clean Power-Cycle Reboot */}
        <div className="p-6 flex items-start gap-4">
          <input
            id="chk-reboot"
            type="checkbox"
            checked={checklist.rebootedCleanly}
            onChange={(e) => onUpdateChecklist({ rebootedCleanly: e.target.checked })}
            className="mt-1 w-4 h-4 accent-blue-600 shrink-0"
          />
          <div className="flex-1 min-w-0">
            <label htmlFor="chk-reboot" className="text-sm font-semibold text-slate-900 dark:text-slate-100 cursor-pointer">
              1. 彻底断电重启并加载 BIOS 默认值
            </label>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-1 leading-relaxed">
              关机后关闭电源开关或拔电等待 10 秒放电，重新开机按 DEL 进入 BIOS 执行 Load Optimized Defaults 并保存重启，成功进入 {profile.windowsVersion}。
            </p>
          </div>
        </div>

        {/* Item 2: Microcode & All-Core Clock Verification */}
        <div className="p-6 flex items-start gap-4">
          <input
            id="chk-microcode"
            type="checkbox"
            checked={checklist.microcodeVerified}
            onChange={(e) => onUpdateChecklist({ microcodeVerified: e.target.checked })}
            className="mt-1 w-4 h-4 accent-blue-600 shrink-0"
          />
          <div className="flex-1 min-w-0 space-y-3">
            <div>
              <label htmlFor="chk-microcode" className="text-sm font-semibold text-slate-900 dark:text-slate-100 cursor-pointer">
                2. 核对处理器微码版本与全核睿频锁频状态
              </label>
              <p className="text-xs text-slate-500 dark:text-slate-400 mt-1">
                打开 HWiNFO64 查看 Microcode Update Revision；若启用了 E5 v3 鸡血补丁，确认未被 Windows 11 覆盖且满载全核频率达标。
              </p>
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 max-w-2xl">
              <div>
                <label className="block text-xs text-slate-600 dark:text-slate-400 mb-1">
                  实测微码版本
                </label>
                <input
                  type="text"
                  value={checklist.observedMicrocode}
                  onChange={(e) => onUpdateChecklist({ observedMicrocode: e.target.value })}
                  placeholder="例如：0x00 (已去微码) 或 0x39"
                  className="w-full h-9 px-3 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs text-slate-900 dark:text-slate-100 focus:outline-none focus:ring-2 focus:ring-blue-600"
                />
              </div>
              <div>
                <label className="block text-xs text-slate-600 dark:text-slate-400 mb-1">
                  实测全核满载频率
                </label>
                <input
                  type="text"
                  value={checklist.observedAllCoreClock}
                  onChange={(e) => onUpdateChecklist({ observedAllCoreClock: e.target.value })}
                  placeholder="例如：3.50 GHz (全核锁定)"
                  className="w-full h-9 px-3 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs text-slate-900 dark:text-slate-100 focus:outline-none focus:ring-2 focus:ring-blue-600"
                />
              </div>
            </div>
          </div>
        </div>

        {/* Item 3: Resizable BAR Status */}
        <div className="p-6 flex items-start gap-4">
          <input
            id="chk-rebar"
            type="checkbox"
            checked={checklist.rebarVerified}
            onChange={(e) => onUpdateChecklist({ rebarVerified: e.target.checked })}
            className="mt-1 w-4 h-4 accent-blue-600 shrink-0"
          />
          <div className="flex-1 min-w-0 space-y-3">
            <div>
              <label htmlFor="chk-rebar" className="text-sm font-semibold text-slate-900 dark:text-slate-100 cursor-pointer">
                3. 核对 Resizable BAR (ReBAR / Above 4G Decoding) 状态
              </label>
              <p className="text-xs text-slate-500 dark:text-slate-400 mt-1">
                在 GPU-Z 主界面确认 Resizable BAR 显示 Enabled，或在设备管理器显卡资源中存在“大内存范围 (Large Memory Range)”。
              </p>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              {(
                [
                  { id: 'ENABLED', label: '已成功开启 (Enabled)' },
                  { id: 'DISABLED', label: '未生效 (Disabled)' },
                  { id: 'UNSUPPORTED_GPU', label: '当前显卡不支持' },
                  { id: 'PENDING', label: '待检测' },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() =>
                    onUpdateChecklist({
                      rebarStatus: opt.id,
                      rebarVerified: opt.id !== 'PENDING',
                    })
                  }
                  className={`px-3 py-1.5 rounded-md text-xs font-medium border transition-colors whitespace-nowrap ${
                    checklist.rebarStatus === opt.id
                      ? 'border-blue-600 bg-blue-50 dark:bg-blue-950/40 text-blue-700 dark:text-blue-300'
                      : 'border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800'
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>
        </div>

        {/* Item 4: AIDA64 FPU Stress Test & Thermal Readout */}
        <div className="p-6 flex items-start gap-4">
          <input
            id="chk-fpu"
            type="checkbox"
            checked={checklist.fpuStressPassed}
            onChange={(e) => onUpdateChecklist({ fpuStressPassed: e.target.checked })}
            className="mt-1 w-4 h-4 accent-blue-600 shrink-0"
          />
          <div className="flex-1 min-w-0 space-y-3">
            <div>
              <label htmlFor="chk-fpu" className="text-sm font-semibold text-slate-900 dark:text-slate-100 cursor-pointer flex items-center gap-1.5">
                <Thermometer className="w-4 h-4 text-slate-400" />
                4. AIDA64 单烤 FPU 满载温度与 VRM 稳定性
              </label>
              <p className="text-xs text-slate-500 dark:text-slate-400 mt-1">
                建议连续单烤 FPU 至少 15 分钟，观察是否出现 VRM 过热降频、WHEA 硬件报错或降压蓝屏。
              </p>
            </div>
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-4 max-w-2xl">
              <div>
                <label className="block text-xs text-slate-600 dark:text-slate-400 mb-1">
                  烤机时长 (分钟)
                </label>
                <input
                  type="number"
                  min={1}
                  max={240}
                  value={checklist.fpuDurationMin}
                  onChange={(e) =>
                    onUpdateChecklist({ fpuDurationMin: Number(e.target.value) || 0 })
                  }
                  className="w-full h-9 px-3 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs tabular-nums text-slate-900 dark:text-slate-100"
                />
              </div>
              <div>
                <label className="block text-xs text-slate-600 dark:text-slate-400 mb-1">
                  CPU 最高温度 (°C)
                </label>
                <input
                  type="number"
                  min={20}
                  max={115}
                  value={checklist.cpuMaxTempC ?? ''}
                  onChange={(e) =>
                    onUpdateChecklist({
                      cpuMaxTempC: e.target.value === '' ? null : Number(e.target.value),
                    })
                  }
                  placeholder="如 68"
                  className="w-full h-9 px-3 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs tabular-nums text-slate-900 dark:text-slate-100"
                />
              </div>
              <div>
                <label className="block text-xs text-slate-600 dark:text-slate-400 mb-1">
                  VRM 最高温度 (°C)
                </label>
                <input
                  type="number"
                  min={20}
                  max={130}
                  value={checklist.vrmMaxTempC ?? ''}
                  onChange={(e) =>
                    onUpdateChecklist({
                      vrmMaxTempC: e.target.value === '' ? null : Number(e.target.value),
                    })
                  }
                  placeholder="如 74"
                  className="w-full h-9 px-3 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs tabular-nums text-slate-900 dark:text-slate-100"
                />
              </div>
              <div>
                <label className="block text-xs text-slate-600 dark:text-slate-400 mb-1">
                  CPU 封装功耗 (W)
                </label>
                <input
                  type="number"
                  min={20}
                  max={450}
                  value={checklist.cpuPackagePowerW ?? ''}
                  onChange={(e) =>
                    onUpdateChecklist({
                      cpuPackagePowerW: e.target.value === '' ? null : Number(e.target.value),
                    })
                  }
                  placeholder="如 135"
                  className="w-full h-9 px-3 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 font-mono text-xs tabular-nums text-slate-900 dark:text-slate-100"
                />
              </div>
            </div>
          </div>
        </div>

        {/* Item 5: Sleep & Quad-Channel */}
        <div className="p-6 flex items-start gap-4">
          <input
            id="chk-sleep"
            type="checkbox"
            checked={checklist.sleepAndQuadChannelOk}
            onChange={(e) => onUpdateChecklist({ sleepAndQuadChannelOk: e.target.checked })}
            className="mt-1 w-4 h-4 accent-blue-600 shrink-0"
          />
          <div className="flex-1 min-w-0">
            <label htmlFor="chk-sleep" className="text-sm font-semibold text-slate-900 dark:text-slate-100 cursor-pointer">
              5. S3 睡眠唤醒、风扇 PWM 调速与多通道内存识别正常
            </label>
            <p className="text-xs text-slate-500 dark:text-slate-400 mt-1">
              确认内存容量与通道数（{profile.memoryConfig}）完整识别，睡眠唤醒后无 USB 掉线或风扇满转不降速。
            </p>
          </div>
        </div>

        {/* Free-form Tester Notes */}
        <div className="p-6 space-y-2">
          <label
            htmlFor="tester-notes"
            className="text-xs font-semibold text-slate-900 dark:text-slate-100 flex items-center gap-1.5"
          >
            <ClipboardCheck className="w-3.5 h-3.5 text-slate-400" />
            众测补充说明（将附带在导出反馈末尾）
          </label>
          <textarea
            id="tester-notes"
            rows={3}
            value={checklist.testerNotes}
            onChange={(e) => onUpdateChecklist({ testerNotes: e.target.value })}
            placeholder="例如：RTX 4070 开启 ReBAR 正常，-50mV 降压 FPU 15 分钟稳定无 WHEA 报错，风扇曲线比原厂安静明显。"
            className="w-full p-3 rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-xs text-slate-900 dark:text-slate-100 focus:outline-none focus:ring-2 focus:ring-blue-600"
          />
          {completedCount === 5 && (
            <div className="pt-2 flex items-center gap-2 text-xs text-emerald-700 dark:text-emerald-400 font-medium">
              <CheckCircle2 className="w-4 h-4" />
              全部 5 项刷后核验均已完成，现在可以前往导出完整众测报告。
            </div>
          )}
        </div>
      </section>
    </div>
  );
};
