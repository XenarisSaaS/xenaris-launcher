/**
 * Les applications connues : celles du catalogue commun (catalogue.json du dépôt du launcher, une copie est embarquée), puis celles que
 * l'utilisateur ajoute par leur adresse. Les mêmes règles que bibliotheque.rs.
 */
import type { AppInfo } from '../contrat.ts';
import { Refusal } from './problem.ts';

/** Les lignes restent telles que l'administrateur les a écrites : ce que cette version ne comprend pas est ignoré, sans perdre le reste. */
export interface Catalogue {
  /** L'identifiant public de l'application GitHub qui sert à se connecter par code. Vide : connexion par jeton. */
  connexion: string;
  apps: unknown[];
}

export function parseCatalogue(text: string): Catalogue {
  const { connexion = '', apps = [] } = JSON.parse(text) as Partial<Catalogue>;
  if (typeof connexion !== 'string' || !Array.isArray(apps)) throw new TypeError('forme inattendue');
  return { connexion, apps };
}

const ID = /^[a-z0-9][a-z0-9-]{0,63}$/;
const REPO = /^[A-Za-z0-9-]{1,39}\/(?!\.{1,2}$)[A-Za-z0-9._-]{1,100}$/;

const parseUrl = (text: string) => {
  try {
    return new URL(text);
  } catch {
    return null;
  }
};

/** Seulement ce qu'un navigateur ouvre, et sans mot de passe écrit dedans (« https://github.com@ailleurs.fr » trompe l'œil). */
const safeSite = (url: URL | null) => url !== null && /^https?:$/.test(url.protocol) && url.hostname !== '' && !url.username && !url.password;

/** Une ligne lue avec prudence : tout ce qui servira à construire une adresse est sûr, le reste est ignoré. */
function read(line: unknown): (AppInfo & { hidden: boolean }) | undefined {
  if (!line || typeof line !== 'object') return undefined;
  const { id, name, tagline, description, kind, repo, url, icon, hidden } = line as Record<string, unknown>;
  const text = (value: unknown) => typeof value === 'string';
  const optional = (value: unknown) => value === undefined || value === null || text(value);
  if (![id, name, tagline, description].every(text) || ![repo, url, icon].every(optional)) return undefined;
  const hasRepo = text(repo) && REPO.test(repo as string);
  const hasSite = text(url) && safeSite(parseUrl(url as string));
  if (!ID.test(id as string) || !(kind === 'release' ? hasRepo : kind === 'docker' ? hasRepo && hasSite : kind === 'web' && hasSite)) return undefined;
  return { id, name, tagline, description, kind, ...(text(repo) && { repo }), ...(text(url) && { url }), ...(text(icon) && { icon }), added: false, hidden: hidden === true } as AppInfo & { hidden: boolean };
}

/** Les fiches sûres, une par identifiant. Masquée, une application ne reste que chez ceux qui l'ont installée. */
export function entries(lines: readonly unknown[]): { info: AppInfo; hidden: boolean }[] {
  const seen = new Set<string>();
  return lines.flatMap((line) => {
    const fiche = read(line);
    if (!fiche || seen.has(fiche.id)) return [];
    seen.add(fiche.id);
    const { hidden, ...info } = fiche;
    return [{ info, hidden }];
  });
}

/** Les ajouts de l'utilisateur, relus de la même façon. */
export const added = (lines: unknown): AppInfo[] =>
  entries(Array.isArray(lines) ? lines : []).flatMap(({ info }) => (info.kind === 'docker' ? [] : [{ ...info, icon: undefined, added: true }]));

/** L'adresse donnée par l'utilisateur, devenue une application. `taken` : celles de la bibliothèque. */
export function readAddress(address: string, taken: readonly AppInfo[]): AppInfo {
  const refusal = () => new Refusal('Cette adresse n’est pas reconnue. Donne celle d’un dépôt GitHub (https://github.com/nom/projet) ou d’un site.');
  const text = address.trim();
  if (!text || text.length > 2000 || /[\s\p{Cc}]/u.test(text)) throw refusal();
  // Sans « https:// », c'est sous-entendu ; mais un mot tout seul n'est pas une adresse.
  const complete = text.includes('://');
  const url = parseUrl(complete ? text : `https://${text}`);
  const host = url?.hostname.replace(/^(www\.)+/, '') ?? '';
  if (!url || !safeSite(url) || !(complete || host.includes('.'))) throw refusal();

  const github = host === 'github.com';
  const [owner, project] = url.pathname.split('/').filter(Boolean);
  if (github && !project) throw new Refusal('Il manque le nom du dépôt : https://github.com/nom/projet.');
  const name = github ? project!.replace(/\.git$/, '') : host;
  const repo = github ? `${owner}/${name}` : undefined;
  if (repo && !REPO.test(repo)) throw refusal();

  const known = taken.find((app) => (repo ? app.kind === 'release' && app.repo?.toLowerCase() === repo.toLowerCase() : app.kind === 'web' && app.url === url.href));
  if (known) throw new Refusal(`${known.name} est déjà dans la bibliothèque.`);
  const source = repo ?? url.href;
  return { id: freeId(source, taken), name, tagline: source, description: '', kind: repo ? 'release' : 'web', ...(repo ? { repo } : { url: url.href }), added: true };
}

/** « XenarisSaaS/XenSecure » → « xenarissaas-xensecure », puis -2, -3… si le nom est pris. */
function freeId(source: string, taken: readonly AppInfo[]): string {
  const words = source.replace(/^.*?:\/\//, '').toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
  const base = words.join('-').slice(0, 50).replace(/-+$/, '') || 'site';
  let id = base;
  for (let n = 2; taken.some((app) => app.id === id); n++) id = `${base}-${n}`;
  return id;
}
