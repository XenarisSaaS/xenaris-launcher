import { useSyncExternalStore } from 'react';
import { flushSync } from 'react-dom';

export type Route = { page: 'library' } | { page: 'settings' } | { page: 'admin' } | { page: 'app'; id: string };

/** L'adresse dit où on est : les boutons « page précédente » de la souris et du clavier marchent tout seuls. */
export const link = {
  library: '#/',
  settings: '#/reglages',
  admin: '#/administration',
  app: (id: string) => `#/app/${encodeURIComponent(id)}`,
};

export function parseRoute(hash: string): Route {
  if (hash === link.settings) return { page: 'settings' };
  if (hash === link.admin) return { page: 'admin' };
  const id = /^#\/app\/([^/]+)$/.exec(hash)?.[1];
  if (!id) return { page: 'library' };
  try {
    return { page: 'app', id: decodeURIComponent(id) };
  } catch {
    return { page: 'library' };
  }
}

let calm = false;
/** Le tiroir du menu se referme en changeant de page : il a son propre mouvement, la page change alors d'un coup. */
export const calmTransitions = (on: boolean) => void (calm = on);

/**
 * WebKitGTK (Linux) plante quand une transition de page démarre sans accélération graphique, un réglage courant avec les cartes NVIDIA
 * (WEBKIT_DISABLE_COMPOSITING_MODE=1). Rien ne dit à la page si elle est accélérée : sous Linux hors Chromium, la page change d'un coup.
 */
const fragile = /Linux/.test(navigator.userAgent) && !/Chrom|Android/.test(navigator.userAgent);

/**
 * La page change dans une transition du navigateur (View Transitions) quand il sait le faire : l'ancienne s'efface, la nouvelle
 * arrive (index.css). Sinon, ou si l'utilisateur a demandé moins de mouvement, elle change d'un coup, comme avant.
 * La transition ne retient rien : la nouvelle page est déjà là, cliquable, pendant qu'elle se joue.
 */
export function withTransition(update: () => void) {
  const still = calm || matchMedia('(prefers-reduced-motion: reduce)').matches || document.documentElement.classList.contains('opening');
  if (still || fragile || typeof document.startViewTransition !== 'function') return update();
  try {
    const transition = document.startViewTransition(() => flushSync(update));
    // Une transition coupée par la suivante n'est pas une erreur.
    for (const step of [transition.ready, transition.finished, transition.updateCallbackDone]) step.catch(() => {});
  } catch {
    update();
  }
}

const subscribe = (changed: () => void) => {
  const moved = () => withTransition(changed);
  window.addEventListener('hashchange', moved);
  return () => window.removeEventListener('hashchange', moved);
};

export const useHash = () => useSyncExternalStore(subscribe, () => location.hash);

export const go = (to: string) => void (location.hash = to);

const online = (changed: () => void) => {
  window.addEventListener('online', changed);
  window.addEventListener('offline', changed);
  return () => {
    window.removeEventListener('online', changed);
    window.removeEventListener('offline', changed);
  };
};

/**
 * Le système dit qu'il n'y a pas de réseau. Il se trompe parfois (machines virtuelles, réseau d'entreprise) :
 * on prévient, mais on ne bloque aucun bouton.
 */
export const useOffline = () => useSyncExternalStore(online, () => !navigator.onLine);
