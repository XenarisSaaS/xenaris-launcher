import { useId, useState, type ReactNode } from 'react';

/** Un groupe de réglages : un titre, une carte, des lignes séparées. */
export function Section({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="space-y-2.5">
      <h2 id={id} className="text-[15px] font-semibold">
        {title}
      </h2>
      <div className="card divide-y divide-line">{children}</div>
    </section>
  );
}

/** Interrupteur iOS. Il bascule tout de suite, et revient à sa place si le launcher refuse. */
export function Toggle({ label, hint, checked, onChange }: { label: string; hint: string; checked: boolean; onChange: (value: boolean) => Promise<void> }) {
  const id = useId();
  const [wanted, setWanted] = useState<boolean>();
  const [error, setError] = useState<string>();
  const on = wanted ?? checked;

  const flip = async () => {
    setWanted(!on);
    setError(undefined);
    try {
      await onChange(!on);
    } catch (reason) {
      setError((reason as Error).message);
    }
    setWanted(undefined);
  };

  return (
    <div className="flex items-center justify-between gap-6 px-5 py-4">
      <div className="min-w-0">
        <label id={`${id}-label`} htmlFor={id} className="text-[15px] font-medium">
          {label}
        </label>
        <p id={`${id}-hint`} className="mt-0.5 text-[13px] leading-snug text-pretty text-ink-2">
          {hint}
        </p>
        <FieldError id={`${id}-error`}>{error}</FieldError>
      </div>
      <button
        id={id}
        type="button"
        role="switch"
        aria-checked={on}
        aria-labelledby={`${id}-label`}
        aria-describedby={`${id}-hint`}
        onClick={() => void flip()}
        className={`reach relative h-7.75 w-12.75 shrink-0 rounded-full transition-colors duration-200 focus-visible:rounded-full ${on ? 'bg-good' : 'bg-ink-3'}`}
      >
        <span className={`switch-thumb absolute top-0.5 left-0.5 size-6.75 rounded-full bg-white shadow-[0_3px_8px_rgb(0_0_0/0.15),0_1px_1px_rgb(0_0_0/0.16)] ${on ? 'translate-x-5' : ''}`} />
      </button>
    </div>
  );
}

/** L'erreur d'un champ, juste dessous. La zone existe d'avance : un lecteur d'écran l'annonce quand elle se remplit. */
export function FieldError({ id, children }: { id: string; children: string | undefined }) {
  return (
    <p id={id} role="alert" className={children ? 'mt-2 flex items-start gap-2 text-[13px] leading-snug text-critical' : 'sr-only'}>
      {children && <span className="mt-[0.4em] size-1.5 shrink-0 rounded-full bg-critical" aria-hidden />}
      {children}
    </p>
  );
}

export function Spinner({ className = 'size-4' }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={`animate-spin ${className}`} aria-hidden>
      <circle cx="8" cy="8" r="6.5" fill="none" stroke="currentColor" strokeOpacity="0.25" strokeWidth="2" />
      <path d="M14.5 8A6.5 6.5 0 0 0 8 1.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
    </svg>
  );
}
