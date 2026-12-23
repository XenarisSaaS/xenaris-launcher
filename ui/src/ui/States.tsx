import type { ReactNode } from 'react';
import { buttonClass } from '../lib/classes.ts';

export const Skeleton = ({ className = '' }: { className?: string }) => <div className={`animate-pulse rounded-[18px] bg-fill ${className}`} aria-hidden />;

/** Rien d'abord : la réponse arrive presque toujours avant. Puis la silhouette de la page, si ça dure. */
export function Waiting({ label, className = '', children }: { label: string; className?: string; children: ReactNode }) {
  return (
    <div role="status" className={`fade-in ${className}`} style={{ animationDelay: '300ms' }}>
      <span className="sr-only">{label}</span>
      {children}
    </div>
  );
}

export function Broken({ title, message, onRetry }: { title: string; message: string; onRetry: () => void }) {
  return (
    <div role="alert" className="card max-w-xl p-6">
      <p className="text-[17px] font-semibold tracking-[-0.015em]">{title}</p>
      <p className="mt-1.5 text-[15px] leading-relaxed text-ink-2">{message}</p>
      <button type="button" onClick={onRetry} className={buttonClass('primary', 'mt-5 h-9 px-4 text-[14px]')}>
        Réessayer
      </button>
    </div>
  );
}
