/** Boutons : noir plein (action principale), gris, posé sur une affiche, transparent, ou rouge (destructif). */
export type ButtonVariant = 'primary' | 'secondary' | 'raised' | 'ghost' | 'danger';

const VARIANT: Record<ButtonVariant, string> = {
  primary: 'bg-ink text-surface hover:opacity-90',
  secondary: 'bg-fill text-ink hover:bg-fill-strong',
  // Fond plein : le motif de l'affiche passe derrière sans gêner la lecture.
  raised: 'bg-surface text-ink ring-1 ring-line hover:bg-canvas',
  ghost: 'text-ink-2 hover:bg-fill hover:text-ink',
  danger: 'bg-critical text-white hover:opacity-90 dark:text-black',
};

export function buttonClass(variant: ButtonVariant = 'primary', extra = 'h-9 px-4 text-[14px]') {
  return `pressable inline-flex shrink-0 items-center justify-center gap-2 rounded-full font-semibold focus-visible:rounded-full disabled:pointer-events-none disabled:opacity-50 ${VARIANT[variant]} ${extra}`;
}

export const inputClass = (error: unknown) =>
  `h-11 w-full min-w-0 rounded-[11px] bg-fill px-3.5 text-[15px] text-ink outline-none ring-1 transition-shadow placeholder:text-ink-3 focus:ring-2 ${error ? 'ring-critical' : 'ring-transparent focus:ring-ink'}`;
