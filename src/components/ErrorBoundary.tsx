import React from 'react';
import { AlertTriangle, RotateCcw } from 'lucide-react';

interface ErrorBoundaryState {
  error: Error | null;
}

export default class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  ErrorBoundaryState
> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  render() {
    if (this.state.error) {
      return (
        <div className="flex min-h-screen items-center justify-center bg-slate-50 p-6 text-slate-900">
          <div className="w-full max-w-lg rounded-xl border border-red-200 bg-white p-6 shadow-sm">
            <div className="flex items-start gap-3">
              <AlertTriangle className="mt-0.5 h-6 w-6 shrink-0 text-red-600" />
              <div className="min-w-0 flex-1">
                <h1 className="text-base font-bold text-red-900">界面渲染遇到异常</h1>
                <p className="mt-1 text-xs leading-relaxed text-slate-600">
                  这不会影响主板或 BIOS 文件安全。可点击下方按钮刷新界面恢复；若在解析特定固件时复现，请保留该固件路径信息并反馈给作者。
                </p>
                <pre className="mt-3 max-h-40 overflow-auto rounded border border-slate-200 bg-slate-50 p-2.5 font-mono text-[11px] text-red-800">
                  {this.state.error.message || String(this.state.error)}
                </pre>
                <button
                  type="button"
                  onClick={() => window.location.reload()}
                  className="mt-4 inline-flex items-center gap-1.5 rounded-md bg-blue-700 px-3.5 py-2 text-xs font-medium text-white hover:bg-blue-800"
                >
                  <RotateCcw className="h-3.5 w-3.5" /> 重新加载界面
                </button>
              </div>
            </div>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
