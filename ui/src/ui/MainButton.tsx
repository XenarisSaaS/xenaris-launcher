import { useRef, type CSSProperties, type Ref } from 'react';
import type { App } from '../contrat.ts';
import { useLaunched, useLauncher } from '../app/launcher.ts';
import { mainButton, progressOf } from '../lib/action.ts';
import { buttonClass } from '../lib/classes.ts';
import { amount } from '../lib/format.ts';
import { useAppEffects, usePop } from './effects.ts';

/**
 * LE bouton d'une application. C'est toujours le même élément, d'Installer à Ouvrir : il garde le focus et sa place,
 * seul son contenu change. Pendant un travail, une jauge le recouvre.
 */
export function MainButton({ app, small = false, className = '', ref }: { app: App; small?: boolean; className?: string; ref?: Ref<HTMLButtonElement> }) {
  const launcher = useLauncher();
  const { id, name } = app.info;
  const sent = useLaunched((s) => s.library.sent[id]);
  const { label, gesture } = mainButton(app, sent);
  const working = app.state.status === 'working' || (sent !== undefined && !gesture);
  const running = !working && !gesture;
  const done = sent ? undefined : progressOf(app.state);
  const { progress } = app.state;
  const frame = useRef<HTMLSpanElement>(null);
  usePop(frame, useAppEffects(app).finished);

  const size = small ? 'h-9 min-w-30 px-4 text-[14px] pointer-coarse:h-11' : 'h-14 w-full px-5 text-[16px] sm:px-7 sm:text-[17px]';
  const percent = done === undefined ? '' : `${done}\u00a0%`;

  return (
    <span ref={frame} className={`relative flex ${className}`}>
      <button
        ref={ref}
        type="button"
        // Pas `disabled` : le bouton perdrait le focus à chaque étape.
        aria-disabled={!gesture}
        aria-label={small ? `${label} ${name}` : undefined}
        onClick={() => gesture && launcher.run(gesture, id)}
        className={
          gesture
            ? buttonClass(app.state.status === 'unavailable' ? 'raised' : 'primary', size)
            : `inline-flex shrink-0 cursor-default items-center justify-center gap-2.5 rounded-full bg-(--track) font-semibold text-ink focus-visible:rounded-full ${size}`
        }
      >
        {running && <span className="size-2 rounded-full bg-good" aria-hidden />}
        {label}
      </button>
      {working && (
        <>
          <Meter done={done} left={small ? percent || label : `${label} ${percent}`} right={small || !percent || !progress ? undefined : amount(progress.done, progress.total)} size={size} />
          {/* La jauge dessinée change dix fois par seconde : un lecteur d'écran a celle-ci, et les annonces de Shell. */}
          <progress aria-label={`${label}, ${name}`} max={100} value={done} className="sr-only" />
        </>
      )}
    </span>
  );
}

/** Le texte est écrit deux fois, sombre sur la piste et clair sur l'encre ; la jauge découpe la seconde version. */
function Meter({ done, left, right, size }: { done: number | undefined; left: string; right: string | undefined; size: string }) {
  const text = (
    <span className={`num flex items-center gap-3 font-semibold whitespace-nowrap ${right ? 'justify-between' : 'justify-center'} ${size}`}>
      {left}
      {right && <span className="text-[13px] font-medium opacity-75 sm:text-[14px]">{right}</span>}
    </span>
  );
  return (
    <span className="meter" data-unknown={done === undefined || undefined} style={{ '--done': `${done ?? 0}%` } as CSSProperties} aria-hidden>
      {text}
      <span className="meter-fill">{text}</span>
    </span>
  );
}
