import { useEffect, useState, type RefObject } from 'react';
import { useLaunched } from '../app/launcher.ts';
import type { App } from '../contrat.ts';
import { justInstalled } from '../lib/action.ts';
import { spring } from '../lib/spring.ts';

/**
 * Ce qui vient de se passer sous les yeux de l'utilisateur, compté : chaque « Ouvrir » demandé, chaque installation finie.
 * Un compteur plutôt qu'un oui/non : l'animation repart à chaque fois, et ne se rejoue pas quand on revient sur la page.
 */
export function useAppEffects(app: App): { launches: number; finished: number } {
  const sent = useLaunched((s) => s.library.sent[app.info.id]);
  const [seen, setSeen] = useState({ state: app.state, sent });
  const [count, setCount] = useState({ launches: 0, finished: 0 });
  if (seen.state !== app.state || seen.sent !== sent) {
    setSeen({ state: app.state, sent });
    if (sent === 'open' && seen.sent !== 'open') setCount({ ...count, launches: count.launches + 1 });
    else if (justInstalled(seen.state, app.state)) setCount({ ...count, finished: count.finished + 1 });
  }
  return count;
}

const POP = spring(0.6, 0.32);

/** Fin d'installation : le bouton, devenu « Ouvrir », bat une fois. Il reste cliquable pendant ce temps. */
export function usePop(target: RefObject<HTMLElement | null>, times: number) {
  useEffect(() => {
    const element = target.current;
    if (times === 0 || !element || !('animate' in element) || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const easing = CSS.supports('animation-timing-function', 'linear(0, 1)') ? POP.easing : 'cubic-bezier(0.3, 1.35, 0.5, 1)';
    const pop = element.animate({ transform: ['scale(0.94)', 'scale(1)'] }, { duration: POP.duration, easing });
    return () => pop.cancel();
  }, [target, times]);
}
