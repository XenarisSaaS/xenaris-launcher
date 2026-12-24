import type { App, AppState } from '../contrat.ts';
import { announcement } from './announce.ts';
import { refused, type Gesture } from './action.ts';

interface Pace {
  at: number;
  done: number;
  /** Octets par seconde, lissés */
  speed?: number;
}

/** Tout ce que l'interface sait des applications. Ne change que par `reduce`. */
export interface Library {
  /** undefined : liste pas encore lue */
  apps?: App[];
  /** États arrivés depuis la dernière demande de liste : ils sont plus récents que sa réponse */
  fresh: Record<string, AppState>;
  /** Geste envoyé, sans nouvelle du launcher pour l'instant */
  sent: Record<string, Gesture>;
  pace: Record<string, Pace>;
  /** Version que l'utilisateur connaît, par application : une autre version installée s'est donc faite toute seule */
  seen: Record<string, string>;
  /** Mises à jour demandées d'un clic : pas besoin de les annoncer ensuite */
  asked: Record<string, true>;
  /** Dernière phrase pour les lecteurs d'écran */
  said: string;
}

export type LibraryEvent =
  | { type: 'asked-list' }
  | { type: 'listed'; apps: App[] }
  | { type: 'state'; state: AppState; at: number }
  | { type: 'sent'; id: string; gesture: Gesture }
  | { type: 'settled'; id: string; gesture: Gesture }
  | { type: 'refused'; id: string; message: string }
  | { type: 'read'; id: string };

export const emptyLibrary = (seen: Record<string, string> = {}): Library => ({ fresh: {}, sent: {}, pace: {}, seen, asked: {}, said: '' });

const without = <T>(record: Record<string, T>, id: string): Record<string, T> => {
  if (!(id in record)) return record;
  const { [id]: _, ...rest } = record;
  return rest;
};

/**
 * L'état dit-il que le geste a pris fin ? Chaque geste émet d'abord un état intermédiaire : la progression continue d'arriver
 * pendant qu'on annule, l'application tourne encore pendant qu'on l'arrête. Installer et mettre à jour ont, eux, leurs propres étapes à montrer.
 */
function answers(gesture: Gesture, { status, problem }: AppState, before: AppState | undefined): boolean {
  // Un problème déjà affiché (une version refusée) n'est pas la réponse à ce geste.
  if (gesture === 'install' || gesture === 'update' || (problem && problem.message !== before?.problem?.message)) return true;
  if (gesture === 'open') return status === 'running';
  return gesture === 'stop' ? status !== 'running' : status !== 'working';
}

/** La vitesse se mesure sur une demi-seconde au moins, puis se lisse : le chiffre reste lisible. */
function paceOf(previous: Pace | undefined, { status, progress }: AppState, at: number): Pace | undefined {
  if (status !== 'working' || progress?.phase !== 'download') return undefined;
  const { done } = progress;
  if (!previous || done < previous.done) return { at, done };
  const elapsed = at - previous.at;
  if (elapsed < 500) return previous;
  const now = ((done - previous.done) / elapsed) * 1000;
  return { at, done, speed: previous.speed === undefined ? now : previous.speed * 0.7 + now * 0.3 };
}

/**
 * Première rencontre avec une version, ou mise à jour demandée : elle est connue. Sinon on garde l'ancienne, pour pouvoir le dire.
 * Encore à mettre à jour, ou version refusée : ce n'est pas une nouveauté mais un retour à celle d'avant, dont `problem` parle déjà.
 */
function know(library: Library, state: AppState): Pick<Library, 'seen' | 'asked'> {
  const { id, status, installed, updatable } = state;
  const { seen, asked } = library;
  if (!installed) return status === 'absent' ? { seen: without(seen, id), asked: without(asked, id) } : { seen, asked };
  if (seen[id] === installed.version) return { seen, asked };
  if (seen[id] !== undefined && !asked[id] && !updatable && !refused(state)) return { seen, asked };
  return { seen: { ...seen, [id]: installed.version }, asked: without(asked, id) };
}

export function reduce(library: Library, event: LibraryEvent): Library {
  switch (event.type) {
    case 'asked-list':
      return { ...library, fresh: {} };

    case 'listed': {
      const apps = event.apps.map((app) => ({ info: app.info, state: library.fresh[app.info.id] ?? app.state }));
      return apps.reduce((next, { state }) => ({ ...next, ...know(next, state) }), { ...library, apps, fresh: {} });
    }

    case 'state': {
      const { state, at } = event;
      const { id } = state;
      const pace = paceOf(library.pace[id], state, at);
      const sent = library.sent[id];
      const known = library.apps?.find((app) => app.info.id === id);
      const next: Library = {
        ...library,
        ...know(library, state),
        fresh: { ...library.fresh, [id]: state },
        pace: pace ? { ...library.pace, [id]: pace } : without(library.pace, id),
        sent: sent && answers(sent, state, known?.state) ? without(library.sent, id) : library.sent,
      };
      if (!known) return next;
      next.apps = library.apps?.map((app) => (app === known ? { info: app.info, state } : app));
      next.said = announcement(known, state, sent) ?? library.said;
      return next;
    }

    case 'sent':
      return {
        ...library,
        sent: { ...library.sent, [event.id]: event.gesture },
        asked: event.gesture === 'update' ? { ...library.asked, [event.id]: true } : library.asked,
      };

    case 'settled':
      // « Annuler » répond tout de suite, l'arrêt vient après : on attend que le travail cesse.
      if (event.gesture === 'cancel' && library.apps?.find((app) => app.info.id === event.id)?.state.status === 'working') return library;
      return library.sent[event.id] === event.gesture ? { ...library, sent: without(library.sent, event.id) } : library;

    case 'refused': {
      const { id, message } = event;
      const target = library.apps?.find((app) => app.info.id === id);
      const next = { ...library, sent: without(library.sent, id), asked: without(library.asked, id) };
      // Le launcher a déjà dit ce qui n'allait pas, souvent avec un détail : on garde sa version.
      if (!target || target.state.problem) return next;
      return {
        ...next,
        apps: library.apps?.map((app) => (app === target ? { info: app.info, state: { ...app.state, problem: { message } } } : app)),
        said: `${target.info.name} : ${message}`,
      };
    }

    case 'read': {
      const installed = library.apps?.find((app) => app.info.id === event.id)?.state.installed;
      return !installed || library.seen[event.id] === installed.version ? library : { ...library, seen: { ...library.seen, [event.id]: installed.version } };
    }
  }
}

/** La version d'avant, quand le launcher a mis l'application à jour tout seul et que personne ne l'a encore vu. */
export function quietFrom({ seen }: Pick<Library, 'seen'>, { state }: App): string | undefined {
  const known = seen[state.id];
  return state.installed && known !== undefined && known !== state.installed.version ? known : undefined;
}

const rank = ({ info, state }: App) => (state.installed || info.kind === 'web' || state.status === 'ready' || state.status === 'running' ? 0 : state.status === 'unavailable' ? 2 : 1);

/** Celles qu'on peut ouvrir, puis celles à installer, puis celles d'un autre système ; par nom. L'ordre ne bouge pas pendant une mise à jour. */
export const sortApps = (apps: readonly App[]) => apps.toSorted((a, b) => rank(a) - rank(b) || a.info.name.localeCompare(b.info.name, 'fr', { numeric: true }));
