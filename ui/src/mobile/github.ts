/**
 * GitHub : la dernière version d'un dépôt, la connexion d'un compte, et ce que l'administrateur y écrit. Les mêmes comportements et les mêmes
 * phrases que github.rs. Le jeton reste dans la coquille Android : ici, on sait seulement s'il y en a un.
 */
import type { Account, Commands, GithubReply } from '../contrat.ts';
import { version as numberOf } from '../lib/format.ts';
import { Panne, type Natif, type Reponse } from './natif.ts';
import { Refusal } from './problem.ts';
import { read, write } from './store.ts';

const SITE = 'https://github.com/';
/** La page qui crée un jeton avec les droits d'un administrateur, quand la connexion par code n'est pas réglée. */
export const TOKEN_PAGE = 'settings/tokens/new?scopes=repo,workflow&description=Xenaris%20Launcher';
/** Les nouveautés sont affichées, pas archivées. */
const NOTES_MAX = 20_000;
const VERSIONS = 'xenaris.versions';

/** Une version publiée, avec les noms de champs de l'API. */
export interface Release {
  tag_name: string;
  published_at?: string | null;
  body?: string | null;
  assets: Asset[];
}

export interface Asset {
  id: number;
  name: string;
  size: number;
  /** « sha256:… », calculé par GitHub */
  digest?: string | null;
}

/** « v1.4.0 » → « 1.4.0 » */
export const releaseNumber = (release: Release) => numberOf(release.tag_name);
export const releasesPage = (repo: string) => `${SITE}${repo}/releases`;

export class GithubError extends Refusal {
  /** access et empty (pas de version) ne concernent que ce dépôt ; token : la connexion n'est plus bonne ; passing : ça passera tout seul */
  readonly about: 'access' | 'empty' | 'token' | 'passing';
  constructor(about: GithubError['about'], message: string, detail?: string) {
    super(message, detail);
    this.about = about;
  }
}

const badAnswer = (detail: string) => new GithubError('passing', 'GitHub a répondu de travers. Réessaie dans quelques minutes.', detail);
const tokenRefused = () => new GithubError('token', 'GitHub t’a déconnecté. Reconnecte-toi dans les réglages.');

/** Le refus de GitHub, en une phrase. */
export function refusalOf({ status, entetes }: Reponse, connected: boolean, now = Date.now()): GithubError {
  const header = (name: string) => (/^\d+$/.test(entetes[name] ?? '') ? Number(entetes[name]) : undefined);
  const reset = header('x-ratelimit-remaining') === 0 ? header('x-ratelimit-reset') : undefined;
  const seconds = header('retry-after') ?? (reset === undefined ? undefined : Math.max(0, reset - Math.floor(now / 1000)));
  if ((status === 403 || status === 429) && seconds !== undefined) {
    const minutes = Math.max(1, Math.ceil(seconds / 60));
    return new GithubError('passing', `GitHub limite le nombre de demandes. Réessaie dans ${minutes} min${connected ? '' : ', ou connecte-toi avec GitHub dans les réglages'}.`);
  }
  if (status === 401) return tokenRefused();
  // Privé, supprimé ou mal écrit : GitHub ne fait pas la différence, exprès.
  if (status === 403 || status === 404) {
    return new GithubError(
      'access',
      connected
        ? 'Introuvable, ou ton compte GitHub n’y est pas invité. Demande à son auteur.'
        : 'Introuvable, ou réservée aux invités. Connecte-toi avec GitHub dans les réglages.',
    );
  }
  return badAnswer(`code ${status}`);
}

/** Une panne de la coquille pendant une demande, en une phrase. */
const networkError = (reason: unknown) => {
  if (!(reason instanceof Panne)) return reason;
  if (reason.code === 'reseau') return new GithubError('passing', 'GitHub est injoignable. Vérifie ta connexion à Internet, puis réessaie.', reason.message);
  return reason.code === 'interdit' ? badAnswer(reason.message) : reason;
};

function json(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch (reason) {
    throw badAnswer(String(reason));
  }
}

function parseRelease(text: string): Release {
  const release = json(text) as Partial<Release> | null;
  if (typeof release?.tag_name !== 'string') throw badAnswer('version sans numéro');
  const { tag_name, published_at, body, assets } = release;
  return {
    tag_name,
    published_at,
    body: body?.slice(0, NOTES_MAX),
    // Seulement ce qui sert : tout est gardé sur le téléphone.
    assets: (Array.isArray(assets) ? assets : []).map(({ id, name, size, digest }) => ({ id, name, size, digest })),
  };
}

export type Code = Record<'device_code' | 'user_code' | 'page', string> & Record<'expires_in' | 'interval', number>;

export function createGithub(natif: Natif) {
  /** L'identifiant public de l'application GitHub (catalogue). Vide : pas de connexion par code, donc rien à renouveler. */
  let client = '';
  /** Les dernières réponses, avec leur ETag : redemander ce qui n'a pas changé ne coûte rien, et la bibliothèque s'affiche même hors ligne. */
  const known = read<Record<string, { etag: string; release: Release }>>(VERSIONS, {});
  const keep = (repo: string, answer?: { etag: string; release: Release }) => {
    if (answer) known[repo] = answer;
    else delete known[repo];
    write(VERSIONS, known);
  };

  /** Change à chaque nouveau jeton : une demande refusée avec l'ancien n'a qu'à repartir. */
  let age = 0;
  let renewing: Promise<void> | undefined;
  /** Le jeton d'une connexion par code ne vit que huit heures. GitHub injoignable : rien n'est décidé, la demande échoue comme hors ligne. */
  const renew = () =>
    (renewing ??= (async () => {
      const champs = { client_id: client, grant_type: 'refresh_token' };
      const { error } = await natif.connexion({ chemin: 'login/oauth/access_token', champs }).catch((reason: unknown) => {
        if (reason instanceof Panne && reason.code === 'coffre') return { error: 'rien pour renouveler' };
        throw reason;
      });
      if (error?.startsWith('code ')) throw badAnswer(error);
      if (!error) age++;
    })().finally(() => (renewing = undefined)));

  /** Une demande, refaite avec le jeton renouvelé ; s'il n'y en a pas, sans jeton. */
  const send = async <T extends Reponse>(ask: () => Promise<T>): Promise<T> => {
    try {
      for (let again = false; ; again = true) {
        const before = age;
        const answer = await ask();
        if (answer.status !== 401 || !natif.connecte()) return answer;
        if (age === before && !again && client !== '') await renew();
        if (age === before) await natif.taire({});
      }
    } catch (reason) {
      throw networkError(reason);
    }
  };
  const get = (chemin: string, etag?: string) => send(() => natif.lire({ chemin, etag }));
  const refusal = (answer: Reponse) => refusalOf(answer, natif.connecte());

  return {
    send,
    refusal,
    setClient: (id: string) => void (client = id),
    /** Un autre jeton vient d'être rangé */
    renewed: () => void age++,
    /** Ce qu'on savait à la dernière recherche */
    known: (repo: string): Release | undefined => known[repo]?.release,

    /** La dernière version publiée */
    async latest(repo: string): Promise<Release> {
      const before = known[repo];
      const answer = await get(`repos/${repo}/releases/latest`, before?.etag);
      if (answer.status === 304 && before) return before.release;
      if (answer.status === 200) {
        const release = parseRelease(answer.corps);
        keep(repo, { etag: answer.entetes.etag ?? '', release });
        return release;
      }
      if (answer.status !== 404) throw refusal(answer);
      keep(repo);
      // La même réponse pour « pas de version » et « pas de dépôt » : la page du dépôt tranche.
      const page = await get(`repos/${repo}`);
      throw page.status === 200 ? new GithubError('empty', 'Aucune version n’est encore publiée. Il n’y a rien à installer pour l’instant.') : refusal(page);
    },

    /** Le catalogue de la branche principale. undefined : pas changé depuis `etag`. */
    async catalogue(repo: string, etag: string): Promise<{ etag: string; text: string } | undefined> {
      const answer = await get(`repos/${repo}/contents/catalogue.json`, etag);
      if (answer.status === 304) return undefined;
      if (answer.status !== 200) throw refusal(answer);
      return { etag: answer.entetes.etag ?? '', text: answer.corps };
    },

    /** Qui est connecté, et s'il administre le catalogue de `repo` */
    async account(repo: string): Promise<Account> {
      const ask = async (path: string) => {
        const answer = await get(path);
        if (answer.status === 200) return json(answer.corps) as { login?: unknown; permissions?: { push?: unknown } };
        if (answer.status === 404 || (answer.status === 403 && refusal(answer).about === 'access')) return undefined;
        throw refusal(answer);
      };
      const login = (await ask('user'))?.login;
      if (typeof login !== 'string') throw tokenRefused();
      return { login, admin: repo !== '' && (await ask(`repos/${repo}`))?.permissions?.push === true };
    },

    /** Une demande de la page Administration. C'est la coquille qui borne ce qu'elle peut faire. */
    async administer({ method, path, body }: Commands['github']['args']): Promise<GithubReply> {
      const answer = await send(() => natif.administrer({ methode: method, chemin: path, ...(body !== undefined && { corps: body }) }));
      const reason = refusal(answer);
      if (answer.status === 401 || ((answer.status === 403 || answer.status === 429) && reason.about === 'passing')) throw reason;
      try {
        return { status: answer.status, body: JSON.parse(answer.corps) };
      } catch {
        return { status: answer.status, body: null };
      }
    },

    /** Le code à taper sur github.com */
    async askCode(): Promise<Code> {
      const answer = await natif.connexion({ chemin: 'login/device/code', champs: { client_id: client } }).catch((reason) => {
        throw networkError(reason);
      });
      const { device_code, user_code, verification_uri, error } = answer;
      // Ouverte dans le navigateur : seulement une page de GitHub.
      if (!device_code || !user_code || !verification_uri?.startsWith(SITE)) throw badAnswer(error ?? 'adresse inattendue');
      return { device_code, user_code, page: verification_uri.slice(SITE.length), expires_in: Number(answer.expires_in) || 900, interval: Number(answer.interval) || 5 };
    },

    /** Attend que le code soit tapé. La coquille a rangé la connexion quand la promesse se tient. */
    async waitForCode({ device_code, expires_in, interval }: Code, signal: AbortSignal): Promise<void> {
      const end = Date.now() + expires_in * 1000;
      const champs = { client_id: client, device_code, grant_type: 'urn:ietf:params:oauth:grant-type:device_code' };
      for (let pause = interval; Date.now() < end; ) {
        await new Promise((done) => setTimeout(done, pause * 1000));
        if (signal.aborted) return;
        const answer = await natif.connexion({ chemin: 'login/oauth/access_token', champs }).catch((reason: unknown) => {
          if (reason instanceof Panne && reason.code === 'reseau') return { error: 'authorization_pending' }; // le code reste bon : la connexion va revenir
          throw networkError(reason);
        });
        if (!answer.error) return void age++;
        if (answer.error === 'slow_down') pause += 5;
        else if (answer.error === 'access_denied') throw new Refusal('Tu as refusé la connexion sur GitHub.');
        else if (answer.error === 'expired_token') break;
        else if (answer.error !== 'authorization_pending') throw new Refusal('GitHub a refusé la connexion. Réessaie.', answer.error);
      }
      throw new Refusal('Le code a expiré. Recommence pour en avoir un nouveau.');
    },
  };
}
