import { BookOpen, ChevronDown } from 'lucide-react';
import type { PageHelpContent, PageHelpItem } from '../data/pageHelp';
import { GLOSSARY } from '../data/pageHelp';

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
  const termCount = (content.sections ?? []).reduce((n, s) => n + s.items.length, 0);
  const total = termCount + content.faqs.length + (showGlossary ? GLOSSARY.length : 0);

  return (
    <section className="rounded-lg border border-sky-200 bg-sky-50/60 px-3 py-2.5 text-xs">
      <div className="flex items-start gap-2">
        <BookOpen className="mt-0.5 h-4 w-4 shrink-0 text-sky-700" />
        <div className="min-w-0 flex-1">
          <div className="font-semibold text-sky-900">
            页面说明 / FAQ{content.title ? ' · ' + content.title : ''}
          </div>
          <p className="mt-1 leading-relaxed text-slate-700">{content.description}</p>
        </div>
      </div>

      <details className="group mt-1.5">
        <summary className="flex cursor-pointer select-none items-center gap-1.5 font-medium text-sky-800">
          <ChevronDown className="h-3.5 w-3.5 shrink-0 transition-transform group-open:rotate-180" />
          展开名词解释与 FAQ（共 {total} 条）
        </summary>

        <div className="mt-2 border-t border-sky-200 pt-2">
          {(content.sections ?? []).map((section) => (
            <div key={section.title} className="mt-2 first:mt-0">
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
    </section>
  );
}
