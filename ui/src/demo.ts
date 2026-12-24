/**
 * La démonstration : le launcher en entier, sans Tauri, dans un navigateur. Rien n'est téléchargé ni lancé.
 * L'adresse choisit la scène : ?scene=premier (rien d'installé), vide, panne (liste illisible), lent.
 */
import type { App, AppInfo, AppState, Commands, Phase, Settings } from './contrat.ts';
import { demoGithub } from './demo-github.ts';
import type { Bridge } from './pont.ts';

const MB = 1_000_000;
const TICK = 100;
const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));
const ago = (days: number) => new Date(Date.now() - days * 86_400_000).toISOString();

const XENSECURE_NOTES = `## Nouveau
- **Pilote GitHub** : chaque correction arrive en pull request, avec ses tests, et tu la fusionnes d'ici.
- Les extensions s'installent en un clic, et XenSecure conseille celles qui servent à tes projets.

## Mieux
- L'analyse d'un projet moyen prend deux fois moins de temps.
- Les failles corrigées disparaissent de la liste sans recharger la page.

## Corrigé
- Le clic droit sur un projet ouvre bien son menu sur les petits écrans.`;

const SERVER_NOTES = `Cette version garde tes données et tes réglages.

- Le premier démarrage prend moins d'une minute.
- Les sauvegardes se font la nuit, et se restaurent en une commande.`;

const CATALOG: App[] = [
  {
    info: {
      id: 'xensecure',
      name: 'XenSecure',
      tagline: 'L’état de sécurité de toutes tes applis, et ce qu’il faut corriger',
      description: 'XenSecure analyse tes projets, explique leurs failles et propose des corrections. Tout tourne sur ton PC, sans Docker.',
      kind: 'release',
      repo: 'XenarisSaaS/XenSecure',
      icon: 'xensecure',
      added: false,
    },
    state: { id: 'xensecure', status: 'absent', updatable: false, latest: { version: 'v1.4.0', at: ago(4), bytes: 90 * MB, notes: XENSECURE_NOTES, page: 'https://github.com/XenarisSaaS/XenSecure/releases' } },
  },
  {
    info: {
      id: 'xensecure-serveur',
      name: 'XenSecure Serveur',
      tagline: 'XenSecure en continu, dans Docker, ouvert depuis ton navigateur',
      description: 'Le tableau de bord et son moteur de scan, dans deux conteneurs qui restent allumés. Il faut Docker. Désinstaller arrête les conteneurs et garde tes données.',
      kind: 'docker',
      repo: 'XenarisSaaS/XenSecure',
      url: 'http://localhost:3000',
      icon: 'xensecure-serveur',
      added: false,
    },
    state: {
      id: 'xensecure-serveur',
      status: 'ready',
      updatable: false,
      installed: { version: 'v1.4.0', at: ago(3), bytes: 2900 },
      latest: { version: 'v1.4.0', at: ago(4), bytes: 2900, notes: SERVER_NOTES, page: 'https://github.com/XenarisSaaS/XenSecure/releases' },
    },
  },
  {
    info: {
      id: 'bidule',
      name: 'Bidule',
      tagline: 'Une application inventée, pour essayer les mises à jour',
      description: 'Bidule n’existe pas. Elle montre ce que fait le launcher quand une nouvelle version sort.',
      kind: 'release',
      repo: 'exemple/bidule',
      added: true,
    },
    state: {
      id: 'bidule',
      status: 'ready',
      updatable: true,
      installed: { version: '2.0.3', at: ago(41), bytes: 148 * MB },
      latest: { version: '2.1.0', at: ago(0.2), bytes: 52 * MB, notes: '- Bidule fait maintenant la même chose, mais plus vite.\n- Le bouton de gauche est passé à droite.', page: 'https://github.com/exemple/bidule/releases' },
    },
  },
  {
    info: {
      id: 'trucmuche',
      name: 'Trucmuche',
      tagline: 'Une application inventée, publiée pour un autre système',
      description: 'Trucmuche n’existe pas non plus. Elle montre ce que dit le launcher quand rien n’est publié pour cet ordinateur.',
      kind: 'release',
      repo: 'exemple/trucmuche',
      added: true,
    },
    state: { id: 'trucmuche', status: 'unavailable', updatable: false, latest: { version: '0.9.0', at: ago(200), notes: '', page: 'https://github.com/exemple/trucmuche/releases' } },
  },
];

export function demo(): Bridge {
  const scene = new URLSearchParams(location.search).get('scene');
  let apps: App[] = scene === 'vide' ? [] : structuredClone(CATALOG);
  if (scene === 'premier') {
    apps = apps.filter(({ info }) => !info.added);
    for (const { state } of apps) Object.assign(state, { status: 'absent', installed: undefined });
  }
  let settings: Settings = { autoUpdate: true, startWithComputer: false, account: scene === 'premier' ? undefined : { login: 'gabin', admin: true }, catalogue: 'XenarisSaaS/xenaris-launcher', folder: '~/.local/share/xenaris-launcher/apps', version: '0.1.0, démonstration' };
  let on: Parameters<Bridge['listen']>[0] | undefined;
  /** Travaux en cours : annuler retire l'identifiant, le travail s'arrête au pas suivant */
  const jobs = new Set<string>();
  /** Docker ne répond pas la première fois : l'erreur la plus courante, et sa solution */
  let dockerAsleep = scene !== 'premier';

  const find = (id: string) => {
    const app = apps.find((a) => a.info.id === id);
    if (!app) throw new Error('Cette application n’est plus dans la bibliothèque.');
    return app;
  };
  const change = (id: string, patch: Partial<AppState>) => {
    const app = find(id);
    app.state = { ...app.state, ...patch };
    on?.state(structuredClone(app.state));
  };

  /** Télécharger, vérifier, installer : les mêmes étapes, aux mêmes rythmes que la coquille. */
  const work = async (id: string) => {
    const { state } = find(id);
    if (jobs.has(id)) return;
    const { installed, latest } = state;
    const before = { status: state.status, updatable: state.updatable };
    const total = latest?.bytes;
    const step = (phase: Phase, done: number) => change(id, { status: 'working', problem: undefined, progress: { phase, done, total } });
    jobs.add(id);
    const size = total ?? 64 * MB;
    for (let done = 0; done < size; done += (size / (size > MB ? 80 : 3)) * (0.5 + Math.random())) {
      step('download', Math.round(done));
      await wait(TICK);
      if (!jobs.has(id)) return change(id, { ...before, progress: undefined });
    }
    step('download', size);
    for (const [phase, ms] of [['verify', 900], ['install', find(id).info.kind === 'docker' ? 6000 : 1600]] as const) {
      step(phase, 0);
      await wait(ms);
      if (!jobs.has(id)) return change(id, { ...before, progress: undefined });
    }
    jobs.delete(id);
    const next = { updatable: false, installed: { version: latest?.version ?? '1.0.0', at: new Date().toISOString(), bytes: installed?.bytes ?? Math.round(size * 2.4) } };
    // Comme la coquille : la version d'abord, la fin du travail ensuite. Un serveur est allumé dès qu'il est installé.
    change(id, next);
    change(id, { status: find(id).info.kind === 'docker' ? 'running' : 'ready', progress: undefined });
  };

  // Comme le vrai launcher : une nouvelle version s'installe seule, si le réglage le veut et si l'application ne tourne pas.
  if (!scene) {
    setTimeout(() => {
      const bidule = apps.find((a) => a.info.id === 'bidule');
      if (settings.autoUpdate && bidule?.state.status === 'ready' && bidule.state.updatable) void work('bidule');
    }, 45_000);
  }

  const answers: { [K in keyof Commands]: (args: Commands[K]['args']) => Promise<Commands[K]['result']> } = {
    list: async () => {
      await wait(scene === 'lent' ? 6000 : 250);
      if (scene === 'panne') throw new Error('La bibliothèque est illisible. Ferme le launcher, rouvre-le, puis réessaie.');
      return structuredClone(apps);
    },
    refresh: async () => {
      await wait(1200);
      if (!navigator.onLine) throw new Error('GitHub ne répond pas. Vérifie ta connexion, puis réessaie.');
    },
    install: ({ id }) => work(id),
    update: ({ id }) => work(id),
    cancel: async ({ id }) => void jobs.delete(id),
    open: async ({ id }) => {
      const { info } = find(id);
      if (info.kind === 'web') return;
      change(id, { problem: undefined, ...(info.kind === 'docker' && { status: 'working' }) });
      await wait(info.kind === 'docker' ? 1400 : 700);
      if (info.kind === 'docker' && dockerAsleep) {
        dockerAsleep = false;
        change(id, { status: 'ready', problem: { message: 'Docker ne répond pas. Démarre Docker, puis clique sur Ouvrir.', detail: 'Cannot connect to the Docker daemon at unix:///var/run/docker.sock.' } });
        return;
      }
      change(id, { status: 'running', problem: undefined });
    },
    stop: async ({ id }) => {
      await wait(600);
      change(id, { status: 'ready' });
    },
    uninstall: async ({ id }) => {
      change(id, { status: 'working', problem: undefined });
      await wait(900);
      change(id, { status: 'absent', installed: undefined, updatable: false, problem: undefined });
    },
    add: async ({ address }) => {
      await wait(1100);
      const url = new URL(/^https?:/.test(address) ? address : `https://${address.includes('.') ? address : `github.com/${address}`}`);
      const [owner, name] = url.pathname.split('/').filter(Boolean);
      const github = url.hostname === 'github.com';
      if (github && !name) throw new Error('Il manque le nom du projet : github.com/nom/projet.');
      if (github && /prive|private/i.test(name ?? '')) throw new Error('Réservée aux personnes invitées, ou introuvable. Connecte-toi à GitHub dans les réglages, avec un compte qui y a accès.');
      const repo = github ? `${owner}/${name}` : undefined;
      const id = (repo ?? url.host).toLowerCase().replaceAll(/[^a-z0-9]+/g, '-');
      if (apps.some((a) => a.info.id === id || (repo && a.info.repo?.toLowerCase() === repo.toLowerCase()))) throw new Error('Cette application est déjà dans ta bibliothèque.');
      const info: AppInfo = { id, name: github ? name! : url.host, tagline: github ? `Le dépôt ${repo} de GitHub` : 'Un site, à portée de clic', description: '', kind: github ? 'release' : 'web', added: true, ...(github ? { repo } : { url: url.href }) };
      const state: AppState = github
        ? { id, status: 'absent', updatable: false, latest: { version: '1.0.0', at: ago(12), bytes: 64 * MB, notes: 'Première version.', page: `${url.href}/releases` } }
        : { id, status: 'ready', updatable: false };
      const app = { info, state };
      apps = [...apps, app];
      on?.apps();
      return structuredClone(app);
    },
    remove: async ({ id }) => {
      apps = apps.filter((a) => a.info.id !== id);
      on?.apps();
    },
    settings: async () => settings,
    save_settings: async (patch) => (settings = { ...settings, ...patch }),
    save_token: async ({ token }) => {
      await wait(500);
      if (token && !/^(gh[a-z]_|github_pat_)/.test(token)) throw new Error('GitHub refuse ce jeton. Vérifie que tu l’as copié en entier.');
      return (settings = { ...settings, account: token ? { login: 'gabin', admin: true } : undefined });
    },
    open_page: async ({ id }) => void find(id),
    // Le code est tapé tout seul, trois secondes plus tard.
    connect: async () => {
      await wait(400);
      setTimeout(() => {
        settings = { ...settings, account: { login: 'gabin', admin: true } };
        on?.account();
      }, 3000);
      return { code: 'ABCD-1234', page: 'login/device' };
    },
    open_github: async () => {},
    github: async (request) => {
      await wait(500);
      return demoGithub(request);
    },
    reload_catalogue: () => wait(300),
  };

  return {
    call: (command, ...[args]) => answers[command](args as never),
    listen: async (handlers) => void (on = handlers),
  };
}
