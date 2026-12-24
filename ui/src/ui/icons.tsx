import { Server } from 'lucide-react';
import type { ReactNode } from 'react';
import type { App } from '../contrat.ts';
import { inkOf } from '../lib/action.ts';

const MARK = 'M49.9 67L38.5 53.4H30.4L0 89.6H30.4ZM100 10.5H69L53.1 27.9L68.9 45.9ZM0 10.5L33.6 49.1H41.9L56.2 66.2L53.4 71.2L68.7 89.6H100L31.1 10.5Z';

const Mark = () => (
  <svg viewBox="0 0 100 100" className="size-[56%]" aria-hidden>
    <path d={MARK} fill="currentColor" />
  </svg>
);

/** Le launcher est rond, les applications sont carrées : on ne confond pas l'un avec les autres. */
export function Logo({ className = 'size-8' }: { className?: string }) {
  return (
    // `data-brand` : là où le logo de l'ouverture vient se poser (app/opening.ts).
    <span data-brand className={`flex shrink-0 items-center justify-center rounded-full bg-ink text-surface ${className}`} aria-hidden>
      <Mark />
    </span>
  );
}

/** Icônes livrées avec le launcher, par nom (`info.icon`). Nom inconnu : les initiales. */
const ICONS: Record<string, ReactNode> = {
  xensecure: <Mark />,
  'xensecure-serveur': <Server className="size-[54%]" strokeWidth={2} />,
};

const initials = (name: string) => {
  const words = name.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  return ((words[1] ? words[0]!.charAt(0) + words[1].charAt(0) : words[0]?.slice(0, 2)) ?? '?').toUpperCase();
};

/** Tuile noire : installée. Emplacement en pointillé : à installer. Comme les extensions de XenSecure. */
export function AppIcon({ app, className = 'size-8 text-[12px]' }: { app: App; className?: string }) {
  const { icon, name } = app.info;
  return (
    <span
      aria-hidden
      className={`flex shrink-0 items-center justify-center rounded-[9px] font-semibold tracking-normal ${inkOf(app) === 100 ? 'bg-ink text-surface' : 'border border-dashed border-ink-3 text-ink-2'} ${className}`}
    >
      {(icon && Object.hasOwn(ICONS, icon) && ICONS[icon]) || initials(name)}
    </span>
  );
}
