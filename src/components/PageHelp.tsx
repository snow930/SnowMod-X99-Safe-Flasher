import { useEffect, useState } from 'react';
import { BookOpen, ChevronDown } from 'lucide-react';
import type { PageHelpContent, PageHelpItem } from '../data/pageHelp';
import { GLOSSARY } from '../data/pageHelp';

const PAGE_HELP_STORAGE_KEY = 'snowmod.pageHelp.enabled';
const PAGE_HELP_CHANGE_EVENT = 'snowmod-pagehelp-change';

function readPageHelpEnabled(): boolean {
  try {
    return localStorage.getItem(PAGE_HELP_STORAGE_KEY) !== '0';
  } catch {
    return true;
  }
}

export function setPageHelpEnabled(enabled: boolean) {
  try {
    localStorage.setItem(PAGE_HELP_STORAGE_KEY, enabled ? '1' : '0');
  } catch {
    // localStorage 不可用时仅关闭本次会话的显示
  }
  window.dispatchEvent(new Event(PAGE_HELP_CHANGE_EVENT));
}

export function usePageHelpEnabled(): boolean {
  const [enabled, setEnabled] = useState(readPageHelpEnabled);
  useEffect(() => {
    const sync = () => setEnabled(readPageHelpEnabled());
    window.addEventListener(PAGE_HELP_CHANGE_EVENT, sync);
    window.addEventListener('storage', sync);
    return () => {
      window.removeEventListener(PAGE_HELP_CHANGE_EVENT, sync);
      window.removeEventListener('storage', sync);
    };
  }, []);
  return enabled;
}

export function PageHelpToggle() {
  const enabled = usePageHelpEnabled();
  return (
    <button
      type="button"
      onClick={() => setPageHelpEnabled(!enabled)}
      title={enabled ? '关闭所有「页面说明 / FAQ」' : '显示所有「页面说明 / FAQ」'}
      className={
        'inline-flex items-center gap-1 rounded border px-2 py-1 font-medium ' +
        (enabled
          ? 'border-sky-200 bg-sky-50 text-sky-800 hover:bg-sky-100'
          : 'border-slate-200 bg-slate-50 text-slate-500 hover:bg-slate-100')
      }
    >
      <BookOpen className="h-3.5 w-3.5" />
      页面说明：{enabled ? '开' : '关'}
    </button>
  );
}

function HelpItems({ items }: { items: readonly PageHelpItem[] }) {
  return (
    <ul className="mt-1 space-y-1 leading-relaxed text-slate-700">
      {items.map((item, i) => (
        <li key={i}>
          {item.label && <span className="font-semibold text-slate-800">{item.label}：</span>}
          {item.text}
        </li>
      ))}
    </ul>
  );
}

export default function PageHelp({
  content,
  showGlossary = false,
}: {
  content: PageHelpContent;
  showGlossary?: boolean;
}) {
  const enabled = usePageHelpEnabled();
  const termCount = (content.sections ?? []).reduce((n, s) => n + s.items.length, 0);
  const total = termCount + content.faqs.length + (showGlossary ? GLOSSARY.length : 0);

  if (!enabled) return null;

  return (
    <details className="group rounded-lg border border-sky-200 bg-sky-50/60 text-xs">
      <summary className="flex cursor-pointer list-none select-none items-center gap-2 px-3 py-2 [&::-webkit-details-marker]:hidden">
        <BookOpen className="h-4 w-4 shrink-0 text-sky-700" />
        <span className="font-semibold text-sky-900">
          页面说明 / FAQ{content.title ? ' · ' + content.title : ''}
        </span>
        <span className="ml-auto text-[11px] font-normal text-sky-700/80">
          点击展开 / 收起 · 共 {total} 条
        </span>
        <ChevronDown className="h-3.5 w-3.5 shrink-0 text-sky-700 transition-transform group-open:rotate-180" />
      </summary>

      <div className="border-t border-sky-200 px-3 py-2.5">
        <div className="font-semibold text-slate-800">页面说明</div>
        <p className="mt-1 leading-relaxed text-slate-700">{content.description}</p>

        {(content.sections ?? []).map((section) => (
          <div key={section.title} className="mt-2">
            <div className="font-semibold text-slate-800">{section.title}</div>
            <HelpItems items={section.items} />
          </div>
        ))}

        <div className="mt-3">
          <div className="font-semibold text-slate-800">FAQ</div>
          <ol className="mt-1 list-decimal space-y-1 pl-5 leading-relaxed text-slate-700">
            {content.faqs.map((faq, i) => (
              <li key={i}>
                <span className="font-semibold text-slate-800">{faq.label}</span> {faq.text}
              </li>
            ))}
          </ol>
        </div>

        {showGlossary && (
          <div className="mt-3">
            <div className="font-semibold text-slate-800">全局术语速查</div>
            <HelpItems items={GLOSSARY} />
          </div>
        )}
      </div>
    </details>
  );
}
