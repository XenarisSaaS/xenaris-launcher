import { createContext, useCallback, useContext, useSyncExternalStore } from 'react';
import type { App, AppState, Commands, Connection, Settings } from '../contrat.ts';
import type { Bridge } from '../pont.ts';
import type { Gesture } from '../lib/action.ts';
import { createAdmin } from './admin.ts';
import { emptyLibrary, reduce, type Library, type LibraryEvent } from '../lib/library.ts';

export interface State {
  library: Library;
  settings?: Settings;
  /** La liste n'a pas pu être lue */
  broken?: string;
  /** Recherche de nouvelles versions : en cours, réussie, ou la phrase du refus */
  refresh?: 'busy' | 'done' | { error: string };
  /** Connexion à GitHub en cours : la demande, puis ce qu'il faut faire sur GitHub, ou la phrase du refus */
  connection?: 'busy' | Connection | { error: string };
}

const SEEN = 'xenaris.versions-vues';
/** Le temps qu'un changement d'état arrive après la fin d'une commande : sans lui, le bouton clignoterait entre les deux. */
const GRACE = 700;

function readSeen(): Record<string, string> {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(SEEN) ?? '{}');
    return kept && typeof kept === 'object' ? (kept as Record<string, string>) : {};
  } catch {
    return {};
  }
}

/** Le dépôt du catalogue, si le compte connecté peut le changer. */
export const adminOf = ({ settings }: State) => (settings?.account?.admin ? settings.catalogue : undefined);

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** L'état du launcher et les gestes qui le changent. Une seule instance, créée au démarrage. */
export function createLauncher(bridge: Bridge) {
  let state: State = { library: emptyLibrary(readSeen()) };
  const listeners = new Set<() => void>();
  /** Annulations demandées : le refus qui suit n'est pas une erreur */
  const cancelled = new Set<string>();

  const set = (patch: Partial<State>) => {
    state = { ...state, ...patch };
    for (const listener of listeners) listener();
  };
  const tell = (event: LibraryEvent) => {
    const library = reduce(state.library, event);
    if (library === state.library) return;
    if (library.seen !== state.library.seen) localStorage.setItem(SEEN, JSON.stringify(library.seen));
    set({ library });
  };

  /**
   * Des nouvelles d'une application. Une version lue sans problème veut dire qu'une recherche vient de réussir (celle du launcher,
   * toute seule) : la phrase d'une recherche ratée avant elle n'est plus vraie.
   */
  const heard = (next: AppState) => {
    tell({ type: 'state', state: next, at: performance.now() });
    if (typeof state.refresh === 'object' && next.latest && !next.problem && next.status !== 'working') set({ refresh: undefined });
  };
  let listening = false;
  const load = async () => {
    try {
      // Écouter d'abord : un changement survenu pendant la lecture de la liste n'est pas perdu.
      if (!listening) {
        await bridge.listen({ state: heard, apps: () => void load(), account });
        listening = true;
      }
      tell({ type: 'asked-list' });
      const apps = await bridge.call('list');
      tell({ type: 'listed', apps });
      set({ broken: undefined });
    } catch (error) {
      // Une liste déjà à l'écran vaut mieux qu'une page d'erreur.
      if (!state.library.apps) set({ broken: messageOf(error) });
    }
  };

  const run = async (gesture: Gesture, id: string) => {
    if (gesture === 'cancel') cancelled.add(id);
    else cancelled.delete(id);
    // Ouvrir l'application, c'est avoir vu où elle en est.
    if (gesture === 'open') tell({ type: 'read', id });
    if (gesture !== 'open_page') tell({ type: 'sent', id, gesture });
    try {
      await bridge.call(gesture, { id });
      setTimeout(() => tell({ type: 'settled', id, gesture }), GRACE);
    } catch (error) {
      if (cancelled.has(id) && gesture !== 'cancel') tell({ type: 'settled', id, gesture });
      else tell({ type: 'refused', id, message: messageOf(error) });
    }
  };

  const change = async (request: Promise<Settings>) => set({ settings: await request });
  const account = (refusal?: string) => {
    if (refusal) set({ connection: { error: refusal } });
    // Le compte et la fin de l'attente arrivent ensemble à l'écran.
    else void change(bridge.call('settings')).then(() => state.settings?.account && set({ connection: undefined }), () => {});
  };

  const github = (request: Commands['github']['args']) => bridge.call('github', request);
  const reloadCatalogue = () => bridge.call('reload_catalogue');
  const openGithub = (path: string) => void bridge.call('open_github', { path }).catch(() => {});
  /** L'ajout automatique se fait depuis le launcher de l'administrateur, sans bruit : un échec attendra la prochaine fois. */
  const plugNew = async () => {
    const home = adminOf(state);
    if (home) await createAdmin({ github, reloadCatalogue, openGithub }, home).plugNew();
  };

  return {
    snapshot: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    start: () => {
      void load();
      // Ils ne bloquent pas la bibliothèque. En cas d'échec, leur page redemande et dit ce qui ne va pas.
      change(bridge.call('settings')).then(plugNew).catch(() => {});
    },
    load,
    run: (gesture: Gesture, id: string) => void run(gesture, id),
    read: (id: string) => tell({ type: 'read', id }),
    refresh: async () => {
      if (state.refresh === 'busy') return;
      set({ refresh: 'busy' });
      try {
        await bridge.call('refresh');
        set({ refresh: 'done' });
        plugNew().catch(() => {});
      } catch (error) {
        set({ refresh: { error: messageOf(error) } });
      }
    },
    /** Refusé, l'ajout le dit sous le champ : l'erreur revient à la fenêtre qui le demande. */
    add: async (address: string): Promise<App> => {
      const app = await bridge.call('add', { address });
      await load();
      return app;
    },
    /** Vrai si l'application est bien partie ; sinon, sa page dit pourquoi. */
    remove: async (id: string): Promise<boolean> => {
      try {
        await bridge.call('remove', { id });
      } catch (error) {
        tell({ type: 'refused', id, message: messageOf(error) });
        return false;
      }
      await load();
      return true;
    },
    saveSettings: (patch: { autoUpdate?: boolean; startWithComputer?: boolean }) => change(bridge.call('save_settings', patch)),
    saveToken: async (token: string) => {
      await change(bridge.call('save_token', { token }));
      set({ connection: undefined });
    },
    connect: async () => {
      set({ connection: 'busy' });
      try {
        const connection = await bridge.call('connect');
        if (!connection.page) await change(bridge.call('settings'));
        set({ connection: connection.page ? connection : undefined });
      } catch (error) {
        set({ connection: { error: messageOf(error) } });
      }
    },
    /** Le code n'est plus affiché ; tapé quand même sur GitHub, il connecte. */
    closeConnection: () => set({ connection: undefined }),
    openGithub,
    github,
    reloadCatalogue,
    loadSettings: () => change(bridge.call('settings')),
  };
}

export type Launcher = ReturnType<typeof createLauncher>;

export const LauncherContext = createContext<Launcher | null>(null);

export function useLauncher(): Launcher {
  const launcher = useContext(LauncherContext);
  if (!launcher) throw new Error('useLauncher doit être utilisé sous <LauncherContext>');
  return launcher;
}

/** Une partie de l'état ; le composant ne se redessine que si elle change. `select` rend une valeur stable. */
export function useLaunched<T>(select: (state: State) => T): T {
  const launcher = useLauncher();
  return useSyncExternalStore(launcher.subscribe, () => select(launcher.snapshot()));
}

export const useApp = (id: string) => useLaunched(useCallback((s: State) => s.library.apps?.find((app) => app.info.id === id), [id]));
