import { useEffect, useState } from 'react';
import { listenOperationProgress } from '../services/tauriBridge';
import type { OperationProgress } from '../types/session';

/** 订阅后端所有耗时操作共用的 operation-progress 实时进度事件。 */
export function useOperationProgress(enabled = true): OperationProgress | null {
  const [progress, setProgress] = useState<OperationProgress | null>(null);
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    listenOperationProgress((next) => {
      if (!disposed) setProgress(next);
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
  useEffect(() => {
    if (!enabled) setProgress(null);
  }, [enabled]);
  return progress;
}

/** 统一的实时进度条：阶段（step/totalSteps）+ 文案 + 可选百分比。 */
export function OperationProgressMeter({ progress }: { progress: OperationProgress }) {
  const percent =
    progress.percent == null ? null : Math.max(0, Math.min(100, Math.round(progress.percent)));
  return (
    <div className="mt-2 w-full max-w-xl text-left">
      <div className="flex flex-wrap items-center justify-center gap-x-2 gap-y-1 text-[11px] text-blue-800">
        <span className="rounded bg-blue-100 px-1.5 py-0.5 font-mono">
          {progress.step}/{progress.totalSteps}
        </span>
        <span>{progress.message}</span>
        {percent != null && <span className="font-mono font-semibold">{percent}%</span>}
      </div>
      <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-blue-100">
        <div
          className={
            'h-full rounded-full ' +
            (percent == null
              ? 'animate-pulse bg-blue-400'
              : 'bg-blue-600 transition-[width] duration-200')
          }
          style={{ width: percent == null ? '100%' : percent + '%' }}
        />
      </div>
    </div>
  );
}
