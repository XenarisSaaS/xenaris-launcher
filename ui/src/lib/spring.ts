/**
 * Un ressort décrit comme chez Apple : `damping` (1 : il se pose sans dépasser ; moins : il rebondit) et `response`
 * (sa vivacité, en secondes). Il n'a pas de durée choisie : elle sort du calcul, quand il ne bouge plus à l'œil.
 */
export interface Spring {
  /** Pour `animation-timing-function` ou Web Animations : `linear(0, …, 1)` */
  easing: string;
  /** Millisecondes */
  duration: number;
}

/** Où en est le ressort à l'instant `t` (secondes), de 0 (départ) à 1 (posé). */
export function springAt(t: number, damping: number, response: number): number {
  const w = (2 * Math.PI) / response;
  if (damping >= 1) return 1 - Math.exp(-w * t) * (1 + w * t);
  const wd = w * Math.sqrt(1 - damping * damping);
  return 1 - Math.exp(-damping * w * t) * (Math.cos(wd * t) + ((damping * w) / wd) * Math.sin(wd * t));
}

export function spring(damping: number, response: number): Spring {
  const w = (2 * Math.PI) / response;
  // Posé : l'enveloppe est passée sous le millième.
  const seconds = Math.log(1000) / (Math.min(damping, 1) * w);
  const steps = Math.max(8, Math.round(seconds * 60));
  const points = Array.from({ length: steps + 1 }, (_, i) => (i === steps ? 1 : Number(springAt((i / steps) * seconds, damping, response).toFixed(3))));
  return { easing: `linear(${points.join(', ')})`, duration: Math.round(seconds * 1000) };
}
