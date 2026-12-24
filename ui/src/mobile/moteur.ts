/**
 * Le moteur du launcher sur un téléphone : ce que fait moteur.rs sur un ordinateur, avec les mêmes phrases. Il répond au contrat ; la coquille
 * Android (natif.ts) ne fait que ce qu'une page ne peut pas faire. Trois différences viennent d'Android :
 *  - c'est lui qui installe, et il demande souvent confirmation ; ce qui est installé se lit chez lui, jamais dans un souvenir ;
 *  - une application ouverte est la sienne : on ne sait pas qu'elle tourne, on ne l'arrête pas ;
 *  - rien ne tourne quand le launcher est fermé : on cherche à l'ouverture et au retour.
 */
import embedded from '../../../catalogue.json' with { type: 'json' };
import type { Account, App, AppInfo, AppState, Commands, Settings } from '../contrat.ts';
import { version as numberOf } from '../lib/format.ts';
import type { Bridge } from '../pont.ts';
import { chooseApk } from './apk.ts';
import { added, entries, parseCatalogue, readAddress, type Catalogue } from './catalogue.ts';
import { createGithub, GithubError, releaseNumber, releasesPage, TOKEN_PAGE, type Release } from './github.ts';
import { Panne, type Issue, type Natif, type Paquet, type Recu } from './natif.ts';
import { problemOf, Refusal } from './problem.ts';
import { read, write } from './store.ts';

/** Entre deux recherches de nouvelles versions */
const PERIOD = 30 * 60_000;
/** La question d'Android a été quittée sans réponse (bouton d'accueil) : après ce délai, on n'attend plus. */
const PATIENCE = 5000;
/** Le fichier du launcher lui-même, dans les versions de son dépôt (application.yml) */
const SELF = 'xenaris-launcher-android.apk';

const KEY = {
  catalogue: 'xenaris.catalogue',
  added: 'xenaris.bibliotheque',
  account: 'xenaris.compte',
  settings: 'xenaris.reglages',
  links: 'xenaris.paquets',
  tried: 'xenaris.essayees',
};

/** La dernière copie du catalogue. `kept` : retirées par l'administrateur, mais encore installées ici, donc à garder. */
interface Copy {
  etag: string;
  catalogue: Catalogue;
  kept: unknown[];
}

/**
 * Le nom d'une application pour Android, appris de son APK, et la version que le launcher a posée. Si `modified` n'est plus la date d'Android,
 * quelqu'un d'autre l'a mise à jour : c'est alors Android qui dit la version.
 */
interface Link {
  name: string;
  version: string;
  modified: number;
}

interface Action {
  controller: AbortController;
  progress?: AppState['progress'];
  removing?: boolean;
}

interface Track {
  info: AppInfo;
  latest?: Release;
  action?: Action;
  problem?: AppState['problem'];
  /** Le problème vient de la recherche de versions : la prochaine qui réussit l'efface. */
  fromSearch?: boolean;
}

/** L'utilisateur a renoncé : rien à lui dire. */
const GIVEN_UP = Symbol('annulé');

const newer = (next: string, current: string) => {
  const [a, b] = [next, current].map((text) => /^(\d+)\.(\d+)\.(\d+)$/.exec(text)?.slice(1).map(Number));
  if (!a || !b) return false;
  const at = a.findIndex((part, i) => part !== b[i]);
  return at >= 0 && a[at]! > b[at]!;
};

/** Ce qu'Android a répondu, en une phrase. */
function outcome(issue: Exclude<Issue, 'fait' | 'refuse' | 'demande'>, name: string, version: string, detail?: string): Refusal {
  const messages: Record<typeof issue, string> = {
    signature: `La version ${version} de ${name} n’est pas signée comme celle de ton téléphone : Android refuse de la remplacer. Désinstalle-la puis réinstalle-la : ses données seront effacées.`,
    place: 'Il n’y a plus assez de place sur le téléphone. Libères-en, puis réessaie.',
    incompatible: `La version ${version} de ${name} ne marche pas sur ce téléphone.`,
    bloque: `Android a refusé ${name} après l’avoir vérifiée. Préviens son auteur.`,
    echec: `Android n’a pas réussi à installer ${name}. Réessaie, ou installe-la à la main depuis la page des versions.`,
  };
  return new Refusal(messages[issue], detail);
}

/** Une panne de la coquille pendant le téléchargement, en une phrase. */
function downloadError(reason: unknown): unknown {
  if (!(reason instanceof Panne)) return reason;
  const { code, message } = reason;
  if (code === 'annule') return GIVEN_UP;
  if (code === 'coupe') return new GithubError('passing', 'Le téléchargement a été coupé. Vérifie ta connexion à Internet, puis réessaie.', message);
  if (code === 'empreinte') return new Refusal('Le fichier reçu n’est pas celui qui a été publié : il a été jeté, rien n’a changé. Réessaie, et si ça continue, préviens l’auteur.');
  if (code === 'place') return outcome('place', '', '', message);
  if (code === 'illisible') return new Refusal('Ce téléphone ne sait pas lire le fichier publié : il est abîmé, ou fait pour un Android plus récent.', message);
  return reason;
}

export function createMobile(natif: Natif): Bridge {
  const github = createGithub(natif);
  let copy: Copy = read(KEY.catalogue, { etag: '', catalogue: embedded, kept: [] });
  let account: Account | undefined = read(KEY.account, undefined);
  let autoUpdate = read(KEY.settings, { autoUpdate: true }).autoUpdate;
  const links: Record<string, Link> = read(KEY.links, {});
  /** La dernière version essayée sans qu'on la demande, par application : une seule fois chacune. */
  const tried: Record<string, string> = read(KEY.tried, {});
  let packages = new Map<string, Paquet>();
  let tracks: Track[] = added(read(KEY.added, [])).map((info) => ({ info }));
  let on: Parameters<Bridge['listen']>[0] | undefined;
  /** Un code GitHub est affiché : on attend qu'il soit tapé. */
  let waiting: AbortController | undefined;

  // ---------------------------------------------------------------- L'état d'une application

  const find = (id: string): Track => {
    const track = tracks.find(({ info }) => info.id === id);
    if (!track) throw new Refusal('Cette application n’est pas dans la bibliothèque.');
    return track;
  };
  const packageOf = (id: string) => packages.get(links[id]?.name ?? '');

  const assetOf = ({ kind }: AppInfo, release: Release) => (kind === 'release' ? chooseApk(release.assets, natif.abis) : undefined);

  const describe = ({ info, latest, action, problem }: Track): AppState => {
    const asset = latest && assetOf(info, latest);
    const [link, found] = [links[info.id], packageOf(info.id)];
    const installed = found && link && { version: found.modifie === link.modified ? link.version : numberOf(found.version), at: new Date(found.modifie).toISOString(), bytes: found.octets };
    return {
      id: info.id,
      status: action ? 'working' : installed || info.kind === 'web' ? 'ready' : info.kind === 'docker' || (latest && !asset) ? 'unavailable' : 'absent',
      ...(installed && { installed }),
      // Android ne remplace jamais une version par une plus ancienne.
      updatable: Boolean(installed && asset && installed.version !== releaseNumber(latest) && !newer(installed.version, releaseNumber(latest))),
      ...(latest && {
        latest: {
          version: releaseNumber(latest),
          at: latest.published_at ?? '',
          ...(asset && { bytes: asset.size }),
          notes: latest.body ?? '',
          page: `${releasesPage(info.repo!)}/tag/${encodeURIComponent(latest.tag_name)}`,
        },
      }),
      ...(action?.progress && { progress: action.progress }),
      ...(problem && { problem }),
    };
  };
  const emit = (track: Track) => on?.state(describe(track));

  /** Une action à la fois par application. Tant qu'elle existe, aucune autre ne commence. */
  const reserve = (id: string, allowed: (track: Track) => string | false | undefined, removing = false): [Track, Action] => {
    const track = find(id);
    if (track.action) throw new Refusal(`Une action est déjà en cours pour ${track.info.name}. Attends qu’elle finisse.`);
    const refusal = allowed(track);
    if (refusal) throw new Refusal(refusal);
    const action: Action = { controller: new AbortController(), removing };
    Object.assign(track, { action, problem: undefined, fromSearch: false });
    emit(track);
    return [track, action];
  };
  /** Elle disparaît toujours, même après une erreur. */
  const finish = (track: Track, reason?: unknown) => {
    if (reason !== undefined && reason !== GIVEN_UP) track.problem = problemOf(reason);
    track.action = undefined;
    emit(track);
    if (arrange()) on?.apps(); // retirée du catalogue, elle s'en va dès qu'elle n'est plus installée
  };

  // ---------------------------------------------------------------- La bibliothèque

  const saveAdded = (infos: AppInfo[]) => {
    if (!write(KEY.added, infos.filter((info) => info.added))) throw outcome('place', '', '');
  };

  /**
   * Recompose la bibliothèque : le catalogue, ce qu'il a perdu mais qui est encore installé, puis les ajouts personnels. Ce qui est en cours
   * sur une application continue. Vrai si la liste n'est plus la même.
   */
  const arrange = () => {
    const used = (id: string) => Boolean(packageOf(id) ?? tracks.find(({ info }) => info.id === id)?.action);
    const published = entries(copy.catalogue.apps);
    const kept = entries(copy.kept).filter(({ info: { id } }) => used(id) && !published.some(({ info }) => info.id === id));
    const infos = [...published.filter(({ info, hidden }) => !hidden || used(info.id)), ...kept].map(({ info }) => info);
    infos.push(...tracks.map(({ info }) => info).filter((info) => info.added && !infos.some(({ id }) => id === info.id)));

    const before = tracks;
    tracks = infos.map((info) => {
      const track = before.find((old) => old.info.id === info.id);
      if (track && track.info.repo === info.repo) return Object.assign(track, { info });
      return Object.assign(track ?? {}, { info, latest: info.repo ? github.known(info.repo) : undefined });
    });
    copy.kept = copy.kept.filter((line) => kept.some(({ info }) => info.id === (line as AppInfo | null)?.id));
    github.setClient(copy.catalogue.connexion);
    return tracks.length !== before.length || tracks.some((track, i) => track !== before[i]);
  };

  /** Relit le catalogue commun. Injoignable, privé ou abîmé : on garde la copie d'avant. */
  const readCatalogue = async () => {
    const answer = natif.depot && (await github.catalogue(natif.depot, copy.etag));
    if (!answer) return;
    let catalogue: Catalogue;
    try {
      catalogue = parseCatalogue(answer.text);
    } catch (reason) {
      throw new Refusal('GitHub a répondu de travers. Réessaie dans quelques minutes.', `catalogue.json : ${String(reason)}`);
    }
    copy = { etag: answer.etag, catalogue, kept: [...copy.catalogue.apps, ...copy.kept] };
    arrange();
    write(KEY.catalogue, copy);
    write(KEY.added, tracks.map(({ info }) => info).filter((info) => info.added)); // un ajout personnel que le catalogue a repris n'en est plus un
    on?.apps();
  };

  // ---------------------------------------------------------------- Ce qui est installé

  /** Demandé à Android, une lecture après l'autre : la dernière commencée a le dernier mot. */
  let reading: Promise<unknown> = Promise.resolve();
  const readPackages = (): Promise<void> => {
    const next = reading.then(async () => {
      const names = new Set([natif.paquet, ...Object.values(links).map(({ name }) => name)]);
      packages = new Map((await natif.paquets({ noms: [...names] })).map((found) => [found.paquet, found]));
    });
    reading = next.catch(() => {});
    return next;
  };
  /** Une application a pu être installée ou retirée ailleurs. */
  const look = async () => {
    const before = new Map(tracks.map((track) => [track, JSON.stringify(describe(track))]));
    await readPackages();
    for (const [track, state] of before) if (state !== JSON.stringify(describe(track))) emit(track);
    if (arrange()) on?.apps();
  };
  // Android muet : tout paraît désinstallé, et chaque action dira ce qui ne va pas.
  const ready = readPackages().catch(() => {}).then(arrange);

  // ---------------------------------------------------------------- Chercher

  /** Range la réponse de GitHub dans toutes les applications de ce dépôt. */
  const note = (repo: string, answer: Release | GithubError) => {
    for (const track of tracks.filter(({ info }) => info.repo === repo)) {
      if (!(answer instanceof GithubError)) {
        track.latest = answer;
        if (track.fromSearch) Object.assign(track, { problem: undefined, fromSearch: false });
      } else if (answer.about !== 'passing') {
        // Hors ligne ou limite atteinte : ce qu'on savait reste vrai, et installer le dira mieux.
        if (answer.about !== 'token') track.latest = undefined;
        Object.assign(track, { problem: problemOf(answer), fromSearch: true });
      }
      emit(track);
    }
  };
  const latest = async (repo: string): Promise<Release> => {
    try {
      const release = await github.latest(repo);
      note(repo, release);
      return release;
    } catch (reason) {
      if (reason instanceof GithubError) note(repo, reason);
      throw reason;
    }
  };

  /** Une seule recherche à la fois ; ceux qui la demandent en même temps ont la même réponse. */
  let searching: Promise<void> | undefined;
  const search = () =>
    (searching ??= (async () => {
      await ready;
      await recognise().catch(() => {});
      await readCatalogue().catch(() => {});
      // Deux applications du même dépôt : une seule demande.
      for (const repo of new Set(tracks.flatMap(({ info }) => info.repo ?? []))) {
        await latest(repo).catch((reason: unknown) => {
          if (!(reason instanceof GithubError) || !['access', 'empty'].includes(reason.about)) throw reason;
        });
      }
    })().finally(() => (searching = undefined)));

  let searched = 0;
  let turning = false;
  /** À l'ouverture et à chaque retour, au plus toutes les 30 minutes. Hors ligne, le prochain retour réessaie. */
  const turn = async () => {
    if (turning || Date.now() - searched < PERIOD) return;
    turning = true;
    try {
      await search();
      searched = Date.now();
      await updateAlone();
      await updateSelf();
    } catch {
      // Personne n'a rien demandé : on réessaiera.
    }
    turning = false;
  };

  /** Seulement celles qu'Android remplacera sans rien demander, et jamais sur une connexion payante. Les autres restent proposées. */
  const updateAlone = async () => {
    for (const { info } of [...tracks]) {
      const track = tracks.find((other) => other.info.id === info.id);
      if (!autoUpdate || !track || track.action || !packageOf(info.id)?.silencieux || natif.connexionLimitee()) continue;
      const state = describe(track);
      if (state.updatable && tried[info.id] !== state.latest!.version) await place(...reserve(info.id, () => false), true);
    }
  };

  // ---------------------------------------------------------------- Installer

  /** Reçoit et vérifie le fichier d'une version. */
  const receive = async (repo: string, asset: Release['assets'][number], progress: (progress: AppState['progress']) => void, signal?: AbortSignal): Promise<Recu> => {
    const digest = /^sha256:([0-9a-f]{64})$/i.exec(asset.digest ?? '')?.[1];
    if (!digest) throw new Refusal('GitHub ne donne pas l’empreinte de ce fichier : impossible de vérifier que c’est le bon. Il n’a pas été installé.', asset.name);
    const total = asset.size;
    progress({ phase: 'download', done: 0, total });
    const advance = (done: number) => progress({ phase: done < total ? 'download' : 'verify', done: done < total ? done : 0, total });
    try {
      const answer = await github.send(() => natif.telecharger({ depot: repo, fichier: asset.id, octets: total, empreinte: digest.toLowerCase() }, advance, signal));
      if (!answer.recu) throw github.refusal(answer);
      return answer.recu;
    } catch (reason) {
      throw downloadError(reason);
    }
  };

  const placeVersion = async ({ info }: Track, action: Action, quiet: boolean, step: (progress: AppState['progress']) => void) => {
    const { id, name, repo = '' } = info;
    const { signal } = action.controller;
    const goOn = () => {
      if (signal.aborted) throw GIVEN_UP;
    };
    // Avant de télécharger : rien ne sert de commencer sans ce droit.
    if (!(await natif.autorisation({ demander: !quiet }))) {
      throw quiet ? GIVEN_UP : new Refusal('Android demande ton accord : dans la page qui vient de s’ouvrir, autorise Xenaris Launcher à installer des applications. Reviens ensuite ici, et réessaie.');
    }
    const release = await Promise.race([latest(repo), new Promise<never>((_, reject) => signal.addEventListener('abort', () => reject(GIVEN_UP)))]);
    goOn();
    const version = releaseNumber(release);
    if (packageOf(id) && describe(find(id)).installed?.version === version) return; // déjà la dernière
    const asset = assetOf(info, release);
    if (!asset) throw new Refusal(`La version ${version} de ${name} n’est pas disponible sur ce système.`);

    const received = await receive(repo, asset, step, signal);
    const old = packageOf(id);
    const [present] = await natif.paquets({ noms: [received.paquet] });
    const refusal =
      old && old.paquet !== received.paquet
        ? `La version ${version} de ${name} est une autre application pour Android : elle ne peut pas remplacer la tienne. Désinstalle-la, puis réinstalle-la.`
        : present && present.code > received.code && `Une version plus récente de ${name} est déjà installée sur ce téléphone.`;
    if (refusal || signal.aborted) {
      void natif.jeter({ recu: received.recu }).catch(() => {});
      goOn();
    }
    // Appris de l'APK, une fois pour toutes. Déjà installée sans le launcher : elle est reconnue dès maintenant.
    if (!old) {
      links[id] = { name: received.paquet, version, modified: 0 };
      write(KEY.links, links);
    }
    if (refusal) {
      await readPackages();
      throw new Refusal(refusal);
    }

    step({ phase: 'install', done: 0 });
    const { issue, detail } = await natif.installer({ recu: received.recu, silencieux: quiet }, signal);
    await readPackages();
    if (issue === 'refuse' || issue === 'demande') throw GIVEN_UP;
    if (issue !== 'fait') throw outcome(issue, name, version, detail);
    links[id] = { name: received.paquet, version, modified: packages.get(received.paquet)?.modifie ?? 0 };
    write(KEY.links, links);
    emit(find(id));
  };

  /** `quiet` : personne ne l'a demandée. Une seule tentative par version, et une panne de réseau ne se dit pas. */
  const place = async (track: Track, action: Action, quiet = false) => {
    const step = (progress: AppState['progress']) => {
      action.progress = progress;
      if (!action.controller.signal.aborted) emit(track);
    };
    try {
      await placeVersion(track, action, quiet, step);
      finish(track);
    } catch (reason) {
      const passing = reason instanceof GithubError && reason.about === 'passing';
      if (quiet && !passing && track.latest) {
        tried[track.info.id] = releaseNumber(track.latest);
        write(KEY.tried, tried);
      }
      finish(track, quiet && passing ? GIVEN_UP : reason);
    }
  };

  // ---------------------------------------------------------------- Le launcher lui-même

  /** Sa nouvelle version, reçue. `quiet` : Android la posera sans rien demander, mais en fermant le launcher. */
  let next: { received: Recu; version: string; quiet: boolean } | undefined;
  const installSelf = () => {
    if (!next || waiting || tracks.some(({ action }) => action)) return;
    // Noté avant : si elle ne s'installe pas, ou se trompe de numéro, le launcher ne recommence pas sans fin.
    tried[natif.paquet] = next.version;
    write(KEY.tried, tried);
    void natif.installer({ recu: next.received.recu, silencieux: next.quiet }).catch(() => {});
    next = undefined;
  };
  const updateSelf = async () => {
    if (!natif.depot || !autoUpdate) return;
    if (!next && !natif.connexionLimitee()) {
      const release = await github.latest(natif.depot);
      const version = releaseNumber(release);
      const asset = release.assets.find(({ name }) => name === SELF);
      if (!asset || !newer(version, natif.version) || tried[natif.paquet] === version) return;
      // Sans ce droit, Android ouvrirait ses réglages : il sera donné avec la première application installée.
      if (!(await natif.autorisation({ demander: false }))) return;
      next = { version, received: await receive(natif.depot, asset, () => {}), quiet: Boolean(packages.get(natif.paquet)?.silencieux) };
    }
    if (!next?.quiet) installSelf();
  };

  natif.ecouter((event) => {
    // Le launcher n'est plus à l'écran : le moment de se remplacer.
    if (event === 'depart') return next?.quiet ? installSelf() : undefined;
    void look().catch(() => {});
    void turn();
    for (const { action } of tracks) if (action?.removing) setTimeout(() => action.controller.abort(), PATIENCE);
  });

  // ---------------------------------------------------------------- Le compte

  const setAccount = (next: Account | undefined) => {
    if (JSON.stringify(next) === JSON.stringify(account)) return;
    account = next;
    write(KEY.account, account ?? null);
    on?.account();
  };
  /** Demande à GitHub qui est connecté. Hors ligne : ce qu'on savait reste vrai. */
  const recognise = async () => {
    try {
      setAccount(natif.connecte() ? await github.account(natif.depot) : undefined);
    } catch (reason) {
      if (reason instanceof GithubError && reason.about === 'token') setAccount(undefined);
      throw reason;
    }
  };
  /** Un jeton vient d'arriver : à qui est-il ? Puis chercher tout de suite avec lui : une application privée apparaît sans attendre. */
  const connected = async () => {
    await recognise();
    void search().catch(() => {});
  };
  const forget = () => {
    waiting?.abort();
    waiting = undefined;
  };
  const keepToken = (jeton: string) =>
    natif.garderJeton({ jeton }).then(github.renewed, (reason: unknown) => {
      if (!(reason instanceof Panne)) throw reason;
      if (reason.code === 'jeton') throw new Refusal('Ce n’est pas un jeton GitHub. Il commence par « github_pat_ » ou « ghp_ » : copie-le en entier.');
      throw new Refusal('Le coffre du téléphone n’a pas répondu : le jeton n’a pas été enregistré. Redémarre le téléphone, puis réessaie.', reason.message);
    });

  const settings = (): Settings => ({ autoUpdate, startWithComputer: false, ...(account && { account }), ...(natif.depot && { catalogue: natif.depot }), folder: '', version: natif.version });
  const browse = (adresse: string) =>
    natif.navigateur({ adresse }).catch((reason: unknown) => {
      throw reason instanceof Panne && reason.code === 'absent' ? new Refusal('Aucun navigateur n’est installé sur ce téléphone.') : reason;
    });

  // ---------------------------------------------------------------- Le contrat

  const answers: { [K in keyof Commands]: (args: Commands[K]['args']) => Promise<Commands[K]['result']> } = {
    list: async () => {
      await ready;
      return tracks.map((track): App => ({ info: track.info, state: describe(track) }));
    },
    refresh: async () => {
      await search();
      searched = Date.now();
      void updateAlone();
    },
    install: async ({ id }) => {
      await ready;
      const started = reserve(id, ({ info: { kind, name } }) => {
        if (kind === 'web') return `${name} s’ouvre dans le navigateur : il n’y a rien à installer.`;
        if (kind === 'docker') return `${name} n’est pas disponible sur ce système.`;
        return packageOf(id) && `${name} est déjà installée.`;
      });
      void place(...started);
    },
    update: async ({ id }) => {
      await ready;
      void place(...reserve(id, ({ info }) => !packageOf(id) && `${info.name} n’est pas installée.`));
    },
    cancel: async ({ id }) => find(id).action?.controller.abort(),
    open: async ({ id }) => {
      const track = find(id);
      const { name, kind, url } = track.info;
      if (kind === 'web') return browse(url!);
      const found = packageOf(id);
      if (!found) throw new Refusal(`${name} n’est pas installée.`);
      if (track.action) throw new Refusal(`Une action est déjà en cours pour ${name}. Attends qu’elle finisse.`);
      Object.assign(track, { problem: undefined, fromSearch: false });
      emit(track);
      await natif.ouvrir({ paquet: found.paquet }).catch(async (reason: unknown) => {
        if (!(reason instanceof Panne) || reason.code !== 'absent') throw reason;
        await look(); // désinstallée à l'instant, ou sans écran
        throw new Refusal(packageOf(id) ? `${name} n’a pas d’écran à ouvrir : elle travaille en arrière-plan.` : `${name} n’est pas installée.`);
      });
    },
    stop: async () => {
      throw new Refusal('Sur un téléphone, il n’y a rien à arrêter : Android ferme lui-même les applications.');
    },
    uninstall: async ({ id }) => {
      await ready;
      const [track, { controller }] = reserve(id, ({ info }) => !packageOf(id) && `${info.name} n’est pas installée.`, true);
      try {
        const { issue, detail } = await natif.desinstaller({ paquet: packageOf(id)!.paquet }, controller.signal);
        await readPackages();
        finish(track, issue === 'fait' || issue === 'refuse' ? undefined : new Refusal(`Android n’a pas réussi à désinstaller ${track.info.name}. Passe par ses réglages.`, detail));
      } catch (reason) {
        finish(track, reason);
      }
    },
    add: async ({ address }) => {
      await ready;
      const known = () => tracks.map(({ info }) => info);
      const { repo } = readAddress(address, known());
      const found: Partial<Track> = {};
      if (repo) {
        try {
          found.latest = await github.latest(repo);
        } catch (reason) {
          // Pas encore de version, ou hors ligne : l'adresse est peut-être bonne, la prochaine recherche le dira.
          if (!(reason instanceof GithubError) || reason.about === 'access' || reason.about === 'token') throw reason;
          Object.assign(found, { problem: problemOf(reason), fromSearch: true });
        }
      }
      const track: Track = { info: readAddress(address, known()), ...found }; // relue : une autre a pu être ajoutée pendant la demande
      saveAdded([...known(), track.info]);
      tracks.push(track);
      on?.apps();
      return { info: track.info, state: describe(track) };
    },
    remove: async ({ id }) => {
      const { info, action } = find(id);
      if (!info.added) throw new Refusal(`${info.name} fait partie du catalogue : elle ne peut pas être retirée.`);
      if (action) throw new Refusal(`Une action est en cours pour ${info.name}. Attends qu’elle finisse.`);
      if (packageOf(id)) throw new Refusal(`${info.name} est installée : désinstalle-la avant de la retirer.`);
      const rest = tracks.filter((track) => track.info.id !== id);
      saveAdded(rest.map((track) => track.info));
      tracks = rest;
      on?.apps();
    },
    settings: async () => settings(),
    save_settings: async (patch) => {
      if (patch.startWithComputer !== undefined) throw new Refusal('Ce réglage n’existe que sur un ordinateur.');
      const wanted = patch.autoUpdate ?? autoUpdate;
      if (!write(KEY.settings, { autoUpdate: wanted })) throw outcome('place', '', '');
      autoUpdate = wanted;
      return settings();
    },
    save_token: async ({ token }) => {
      forget();
      await keepToken(token.trim());
      try {
        await connected();
      } catch (reason) {
        // Hors ligne : gardé, il servira à la prochaine recherche.
        if (!(reason instanceof GithubError) || reason.about !== 'token') throw reason;
        await keepToken('');
        throw new Refusal('GitHub n’accepte pas ce jeton. Vérifie que tu l’as copié en entier, ou crées-en un nouveau.');
      }
      return settings();
    },
    open_page: ({ id }) => {
      const { repo, url } = find(id).info;
      return browse(repo ? releasesPage(repo) : url!);
    },
    connect: async () => {
      if (!copy.catalogue.connexion) return { page: TOKEN_PAGE };
      const code = await github.askCode();
      forget(); // un code précédent n'est plus attendu
      const { signal } = (waiting = new AbortController());
      void (async () => {
        try {
          await github.waitForCode(code, signal);
          if (signal.aborted) return;
          await connected();
          on?.account();
        } catch (reason) {
          if (!signal.aborted) on?.account(problemOf(reason).message);
        }
        if (waiting?.signal === signal) waiting = undefined;
      })();
      return { code: code.user_code, page: code.page };
    },
    open_github: async ({ path }) => {
      if (path.startsWith('/') || !/^[\w./?=&%,+:[\]-]*$/.test(path)) throw new Refusal('Cette page n’est pas reconnue.');
      await browse(`https://github.com/${path}`);
    },
    github: github.administer,
    // Après une modification de l'administrateur : tout de suite, et ce qui vient d'être ajouté est cherché dans la foulée.
    reload_catalogue: async () => {
      await ready;
      await readCatalogue();
      void search().catch(() => {});
    },
  };

  return {
    call: async (command, ...[args]) => {
      try {
        return await answers[command](args as never);
      } catch (reason) {
        throw new Error(problemOf(reason).message, { cause: reason });
      }
    },
    listen: async (handlers) => {
      on = handlers;
      void turn();
    },
  };
}
