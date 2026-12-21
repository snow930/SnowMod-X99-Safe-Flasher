import { AlertTriangle, CheckCircle2, RefreshCw, RotateCcw, ShieldAlert, ShieldCheck, Trash2 } from 'lucide-react';
import type { SystemGuardStatus } from '../types/session';

interface BadgeProps {
  label: string;
  state: 'ok' | 'warn' | 'error' | 'unknown';
  text: string;
}

function StatusBadge({ label, state, text }: BadgeProps) {
  const tone =
    state === 'ok'
      ? 'border-emerald-200 bg-emerald-50 text-emerald-800'
      : state === 'error'
        ? 'border-red-200 bg-red-50 text-red-800'
        : state === 'warn'
          ? 'border-amber-200 bg-amber-50 text-amber-900'
          : 'border-slate-200 bg-slate-50 text-slate-600';
  return (
    <div className={'rounded border px-2 py-1 text-[11px] ' + tone}>
      <span className="opacity-75">{label}：</span>
      <span className="font-medium">{text}</span>
    </div>
  );
}

interface VbsRecoveryBannerProps {
  status: SystemGuardStatus | null;
  busy: boolean;
  needsReboot: boolean;
  onRestore: () => void;
  onReboot: () => void;
}

export function VbsRecoveryBanner({
  status,
  busy,
  needsReboot,
  onRestore,
  onReboot,
}: VbsRecoveryBannerProps) {
  if (!status?.snapshotActive && !needsReboot) return null;

  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border-2 border-amber-300 bg-amber-50 px-4 py-3 text-xs text-amber-950">
      <div className="flex items-start gap-2">
        <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-amber-700" />
        <div>
          <div className="font-semibold">
            {status?.snapshotActive
              ? '检测到内核隔离处于临时关闭状态'
              : '内核隔离设置已变更，需要重启 Windows 生效'}
          </div>
          <div className="mt-0.5 text-amber-900">
            {status?.snapshotActive
              ? `快照保存于 ${status.snapshotSavedAt ?? '未知时间'}。刷写完成后请点击「恢复原设置」并重启电脑（部分反作弊游戏如 Vanguard 要求开启）。`
              : '请先保存手头工作，然后重启电脑使修改生效。'}
          </div>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {status?.snapshotActive && (
          <button
            type="button"
            disabled={busy}
            onClick={onRestore}
            className="inline-flex items-center gap-1 rounded-md bg-amber-700 px-3 py-1.5 font-medium text-white hover:bg-amber-800 disabled:opacity-50"
          >
            <RotateCcw className="h-3.5 w-3.5" /> 恢复原设置
          </button>
        )}
        {needsReboot && (
          <button
            type="button"
            disabled={busy}
            onClick={onReboot}
            className="rounded-md border border-amber-400 bg-white px-3 py-1.5 font-medium text-amber-900 hover:bg-amber-100 disabled:opacity-50"
          >
            立即重启 Windows
          </button>
        )}
      </div>
    </div>
  );
}

interface SystemGuardCardProps {
  status: SystemGuardStatus | null;
  busy: boolean;
  isAdmin: boolean;
  needsReboot: boolean;
  notice: string | null;
  onRefresh: () => void;
  onDisableTemp: () => void;
  onRestore: () => void;
  onCleanupPmxdrv: () => void;
  onReboot: () => void;
}

export function SystemGuardCard({
  status,
  busy,
  isAdmin,
  needsReboot,
  notice,
  onRefresh,
  onDisableTemp,
  onRestore,
  onCleanupPmxdrv,
  onReboot,
}: SystemGuardCardProps) {
  if (!status) return null;

  const hvciState: BadgeProps['state'] =
    status.hvciRunning || status.hvciRegEnabled === true
      ? 'error'
      : status.hvciRegEnabled === false
        ? 'ok'
        : 'unknown';
  const hvciText = status.hvciLocked
    ? '已开启（已锁定）'
    : status.hvciRunning
      ? '运行中'
      : status.hvciRegEnabled === true
        ? '已开启（待重启）'
        : status.hvciRegEnabled === false
          ? '已关闭'
          : '未配置/未知';

  const blocklistState: BadgeProps['state'] =
    status.driverBlocklistEnabled === true
      ? 'error'
      : status.driverBlocklistEnabled === false
        ? 'ok'
        : 'unknown';
  const blocklistText =
    status.driverBlocklistEnabled === true
      ? '已开启'
      : status.driverBlocklistEnabled === false
        ? '已关闭'
        : '未配置/未知';

  const sbState: BadgeProps['state'] =
    status.secureBootEnabled === true
      ? 'warn'
      : status.secureBootEnabled === false
        ? 'ok'
        : 'unknown';
  const sbText =
    status.secureBootEnabled === true
      ? '已开启'
      : status.secureBootEnabled === false
        ? '已关闭'
        : '未知';

  const blState: BadgeProps['state'] = status.bitlockerActive ? 'warn' : 'ok';
  const blText = status.bitlockerActive
    ? `已开启 (${status.bitlockerVolumes.join(', ')})`
    : '未开启';

  const pmxState: BadgeProps['state'] = status.pmxdrvServicePresent ? 'warn' : 'ok';
  const pmxText = status.pmxdrvServicePresent
    ? `残留 (${status.pmxdrvServiceState ?? 'UNKNOWN'})`
    : '无残留';

  const hasIssues = status.blockers.length > 0;
  const panelStyle = hasIssues
    ? status.blockers.some((b) => b.level === 'error')
      ? 'border-red-200 bg-red-50/70'
      : 'border-amber-200 bg-amber-50/70'
    : 'border-emerald-200 bg-emerald-50/60';

  return (
    <div className={'mt-3 rounded-md border p-3 text-xs ' + panelStyle}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          {hasIssues ? (
            <AlertTriangle className="h-4 w-4 text-amber-700" />
          ) : (
            <ShieldCheck className="h-4 w-4 text-emerald-700" />
          )}
          <span className="font-semibold text-slate-900">内核隔离与刷写环境前置体检</span>
          <span className="text-[11px] text-slate-500">检测于 {status.checkedAt}</span>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={busy}
            onClick={onRefresh}
            className="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-[11px] font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
          >
            <RefreshCw className="h-3 w-3" /> 刷新体检
          </button>
          {status.pmxdrvServicePresent && (
            <button
              type="button"
              disabled={busy || !isAdmin}
              title={!isAdmin ? '需要管理员权限' : '停止并删除残留 pmxdrv 服务'}
              onClick={onCleanupPmxdrv}
              className="inline-flex items-center gap-1 rounded-md border border-amber-300 bg-white px-2.5 py-1 text-[11px] font-medium text-amber-900 hover:bg-amber-50 disabled:opacity-50"
            >
              <Trash2 className="h-3 w-3" /> 清理残留 pmxdrv
            </button>
          )}
          {status.snapshotActive ? (
            <button
              type="button"
              disabled={busy || !isAdmin}
              onClick={onRestore}
              className="inline-flex items-center gap-1 rounded-md bg-amber-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-amber-800 disabled:opacity-50"
            >
              <RotateCcw className="h-3 w-3" /> 恢复原设置
            </button>
          ) : (
            status.canAutoToggle && (
              <button
                type="button"
                disabled={busy || !isAdmin}
                title={!isAdmin ? '需要管理员权限' : '保存快照后临时关闭 HVCI 和驱动阻止列表（需重启）'}
                onClick={onDisableTemp}
                className="rounded-md bg-slate-900 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50"
              >
                临时关闭内核隔离
              </button>
            )
          )}
          {needsReboot && (
            <button
              type="button"
              disabled={busy || !isAdmin}
              onClick={onReboot}
              className="rounded-md bg-blue-700 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-blue-800 disabled:opacity-50"
            >
              立即重启 Windows
            </button>
          )}
        </div>
      </div>

      <div className="mt-2 flex flex-wrap gap-1.5">
        <StatusBadge label="内存完整性(HVCI)" state={hvciState} text={hvciText} />
        <StatusBadge label="驱动阻止列表" state={blocklistState} text={blocklistText} />
        <StatusBadge label="Secure Boot" state={sbState} text={sbText} />
        <StatusBadge label="BitLocker" state={blState} text={blText} />
        <StatusBadge label="pmxdrv 服务" state={pmxState} text={pmxText} />
      </div>

      {notice && (
        <div className="mt-2 rounded border border-blue-200 bg-blue-50 px-2.5 py-1.5 text-[11px] text-blue-900">
          {notice}
        </div>
      )}

      {status.blockers.length > 0 ? (
        <ul className="mt-2 space-y-1 text-[11px] text-slate-800">
          {status.blockers.map((item) => (
            <li key={item.id} className="leading-relaxed">
              <span
                className={
                  'mr-1 font-semibold ' +
                  (item.level === 'error' ? 'text-red-800' : 'text-amber-900')
                }
              >
                {item.level === 'error' ? '●' : '▲'} {item.title}：
              </span>
              {item.detail}
            </li>
          ))}
        </ul>
      ) : (
        <div className="mt-2 flex items-center gap-1.5 text-[11px] text-emerald-800">
          <CheckCircle2 className="h-3.5 w-3.5" />
          未发现常见的内核隔离或驱动拦截项，可继续检测/刷写。
        </div>
      )}

      {status.hasBlockers && (
        <p className="mt-2 text-[11px] text-slate-600">
          兜底方案：若调整重启后仍提示驱动被拦截，请改用 FreeDOS U 盘启动并运行{' '}
          <code className="font-mono font-semibold">X_&lt;TAG&gt;.bat</code> 刷写（不依赖 Windows 驱动签名）。
        </p>
      )}
    </div>
  );
}
