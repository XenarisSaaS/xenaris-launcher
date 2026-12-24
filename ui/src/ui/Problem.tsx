import type { AppState } from '../contrat.ts';

/** La dernière action ratée : une phrase, quoi faire, et le détail technique pour qui le veut. */
export function Problem({ problem }: { problem: NonNullable<AppState['problem']> }) {
  return (
    <div className="card fade-in w-full max-w-xl px-4 py-3.5">
      <p className="flex items-start gap-2.5 text-[15px] leading-snug">
        <span className="mt-[0.4em] size-2 shrink-0 rounded-full bg-critical" aria-hidden />
        <span className="text-pretty">
          <span className="sr-only">Problème : </span>
          {problem.message}
        </span>
      </p>
      {problem.detail && (
        <details className="mt-1.5 pl-4.5 text-[13px] text-ink-2">
          <summary className="reach cursor-pointer rounded-md select-none hover:text-ink">Détail technique</summary>
          <p className="mt-1.5 max-h-40 overflow-y-auto rounded-[10px] bg-fill px-3 py-2 font-mono text-[12px] leading-relaxed wrap-anywhere whitespace-pre-wrap text-ink select-text">{problem.detail}</p>
        </details>
      )}
    </div>
  );
}
