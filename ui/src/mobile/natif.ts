/**
 * Ce que la coquille Android fait et qu'une page ne peut pas faire. Son jumeau : android/src/fr/xenaris/launcher/Pont.java, d'où viennent les
 * noms. Les deux changent ensemble.
 */

/** Une réponse de GitHub. Le jeton ne vient jamais ici : la coquille le garde, et l'ajoute elle-même aux demandes. */
export interface Reponse {
  status: number;
  /** En minuscules, et seulement ceux qui servent : etag, retry-after, x-ratelimit-remaining, x-ratelimit-reset */
  entetes: Record<string, string>;
  corps: string;
}

/** Un APK reçu, dont l'empreinte est la bonne, et ce que dit son manifeste. */
export interface Recu {
  recu: number;
  paquet: string;
  code: number;
}

/** Une application installée sur le téléphone, d'après Android. */
export interface Paquet {
  paquet: string;
  version: string;
  code: number;
  /** Dernière installation ou mise à jour, en millisecondes */
  modifie: number;
  octets: number;
  /** Android acceptera sans doute une mise à jour sans rien demander */
  silencieux: boolean;
}

/** Comment finit une installation. « refuse » : l'utilisateur a dit non ; « demande » : il aurait fallu lui demander. */
export type Issue = 'fait' | 'refuse' | 'demande' | 'signature' | 'place' | 'incompatible' | 'bloque' | 'echec';

/** Ce qui a empêché la coquille de répondre. */
export type Code = 'reseau' | 'annule' | 'coupe' | 'empreinte' | 'illisible' | 'place' | 'jeton' | 'coffre' | 'interdit' | 'absent' | 'interne';

export class Panne extends Error {
  readonly code: Code;
  constructor(code: Code, detail = '') {
    super(detail);
    this.code = code;
  }
}

export interface Natif {
  /** « propriétaire/dépôt » qui a fabriqué ce launcher ; vide : fabriqué à la main */
  depot: string;
  /** Le nom du launcher pour Android, et sa version */
  paquet: string;
  version: string;
  /** Ce que le processeur sait lire, le meilleur d'abord : arm64-v8a, armeabi-v7a… */
  abis: string[];
  /** « retour » : le launcher revient devant, ou une application a changé. « depart » : il n'est plus visible. */
  ecouter(signaler: (evenement: 'retour' | 'depart') => void): void;
  /** Un jeton est rangé, et GitHub en veut encore */
  connecte(): boolean;
  connexionLimitee(): boolean;

  /** Une lecture de l'API de GitHub, pour la bibliothèque et le compte */
  lire(demande: { chemin: string; etag?: string }): Promise<Reponse>;
  /** Une demande de la page Administration */
  administrer(demande: { methode: string; chemin: string; corps?: unknown }): Promise<Reponse>;
  /** Connexion par code, sur github.com. Les jetons reçus sont rangés, puis retirés de la réponse. */
  connexion(demande: { chemin: 'login/device/code' | 'login/oauth/access_token'; champs: Record<string, string> }): Promise<Record<string, string>>;
  /** Chaîne vide : oublie tout */
  garderJeton(demande: { jeton: string }): Promise<void>;
  /** GitHub ne veut plus du jeton rangé : il ne part plus, et ce qui est public reste lisible. */
  taire(demande: object): Promise<void>;

  /** `recu` est absent quand GitHub a refusé. */
  telecharger(demande: { depot: string; fichier: number; octets: number; empreinte: string }, avance: (octets: number) => void, signal?: AbortSignal): Promise<Reponse & { recu?: Recu }>;
  jeter(demande: { recu: number }): Promise<void>;
  /** Le droit d'installer des applications. `demander` : s'il manque, ouvre la page des réglages où le donner. */
  autorisation(demande: { demander: boolean }): Promise<boolean>;
  /** Le fichier reçu est effacé, quoi qu'il arrive. `silencieux` : plutôt renoncer que poser une question. */
  installer(demande: { recu: number; silencieux: boolean }, signal?: AbortSignal): Promise<{ issue: Issue; detail?: string }>;
  desinstaller(demande: { paquet: string }, signal?: AbortSignal): Promise<{ issue: Issue; detail?: string }>;
  ouvrir(demande: { paquet: string }): Promise<void>;
  navigateur(demande: { adresse: string }): Promise<void>;
  /** Celles de ces applications qui sont installées */
  paquets(demande: { noms: string[] }): Promise<Paquet[]>;
}

/** L'objet que la coquille pose dans la page. Les réponses reviennent par un événement, avec le numéro de l'appel. */
interface Coquille {
  infos(): string;
  connecte(): boolean;
  connexionLimitee(): boolean;
  appeler(numero: number, nom: string, demande: string): void;
  annuler(numero: number): void;
}

type Message = { evenement: 'retour' | 'depart' } | { numero: number; avance: number } | { numero: number; panne: Code; detail: string } | { numero: number; valeur: unknown };

export function coquille(): Natif {
  const shell = (window as unknown as { XenarisAndroid: Coquille }).XenarisAndroid;
  const calls = new Map<number, { resolve: (value: never) => void; reject: (reason: Panne) => void; progress?: (bytes: number) => void }>();
  let last = 0;
  let notify: Parameters<Natif['ecouter']>[0] = () => {};

  window.addEventListener('xenaris-android', (event) => {
    const message = (event as CustomEvent<Message>).detail;
    if ('evenement' in message) return notify(message.evenement);
    const call = calls.get(message.numero);
    if ('avance' in message) return call?.progress?.(message.avance);
    calls.delete(message.numero);
    if ('panne' in message) call?.reject(new Panne(message.panne, message.detail));
    else call?.resolve(message.valeur as never);
  });

  const ask =
    <K extends 'lire' | 'administrer' | 'connexion' | 'garderJeton' | 'taire' | 'jeter' | 'autorisation' | 'desinstaller' | 'installer' | 'ouvrir' | 'navigateur' | 'paquets'>(name: K) =>
    (request: Parameters<Natif[K]>[0], signal?: AbortSignal) =>
      send(name, request, undefined, signal) as ReturnType<Natif[K]>;
  const send = (name: string, request: unknown, progress?: (bytes: number) => void, signal?: AbortSignal) =>
    new Promise<never>((resolve, reject) => {
      if (signal?.aborted) return reject(new Panne('annule'));
      const id = ++last;
      calls.set(id, { resolve, reject, progress });
      signal?.addEventListener('abort', () => calls.has(id) && shell.annuler(id));
      shell.appeler(id, name, JSON.stringify(request));
    });

  return {
    ...(JSON.parse(shell.infos()) as Pick<Natif, 'depot' | 'paquet' | 'version' | 'abis'>),
    ecouter: (signaler) => void (notify = signaler),
    // Pas de raccourci (« connecte: shell.connecte ») : Android refuse ces fonctions détachées de leur objet.
    connecte: () => shell.connecte(),
    connexionLimitee: () => shell.connexionLimitee(),
    lire: ask('lire'),
    administrer: ask('administrer'),
    connexion: ask('connexion'),
    garderJeton: ask('garderJeton'),
    taire: ask('taire'),
    telecharger: (request, progress, signal) => send('telecharger', request, progress, signal),
    jeter: ask('jeter'),
    autorisation: ask('autorisation'),
    installer: ask('installer'),
    desinstaller: ask('desinstaller'),
    ouvrir: ask('ouvrir'),
    navigateur: ask('navigateur'),
    paquets: ask('paquets'),
  };
}
