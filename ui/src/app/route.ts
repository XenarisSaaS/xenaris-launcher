import { useSyncExternalStore } from 'react';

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

const subscribe = (changed: () => void) => {
  window.addEventListener('hashchange', changed);
  return () => window.removeEventListener('hashchange', changed);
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
