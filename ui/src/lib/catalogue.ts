import type { Kind } from '../contrat.ts';

/** Une ligne de catalogue.json, telle qu'elle est écrite. Ce qu'on ne connaît pas (icône, restauration) est gardé en l'état. */
export interface Entry {
  id: string;
  name: string;
  tagline: string;
  description: string;
  kind: Kind;
  repo?: string;
  url?: string;
  /** Masquée : ne reste que chez ceux qui l'ont installée */
  hidden?: boolean;
  [other: string]: unknown;
}

/** catalogue.json : ce que tous les launchers lisent. */
export interface Catalogue {
  apps: Entry[];
  /** Client ID de l'application GitHub : se connecter en tapant un code, sans jeton */
  connexion?: string;
  /** Ajouter sans demander les dépôts publics qui publient une version */
  auto?: boolean;
  /** Dépôts retirés à la main : l'ajout automatique ne les remet pas */
  removed?: string[];
  [other: string]: unknown;
}

/** Un dépôt de l'administrateur, vu par GitHub. */
export interface Repo {
  /** propriétaire/dépôt */
  path: string;
  name: string;
  description: string;
  site?: string;
  private: boolean;
  /** À quelqu'un d'autre, archivé ou copié d'ailleurs : proposé, mais jamais ajouté tout seul */
  aside: boolean;
  branch?: string;
  release?: { version: string; files: string[] };
}

export type System = 'Windows' | 'Android' | 'Linux' | 'macOS';

/** Les systèmes où une version s'installe, d'après ses fichiers. La règle exacte est dans fichiers.rs ; ici, de quoi l'annoncer. */
export function systems(files: readonly string[]): System[] {
  const has = (pattern: RegExp) => files.some((file) => pattern.test(file.toLowerCase()));
  const found: System[] = [];
  if (has(/-setup\.exe$|\.msi$|(^|[^a-z0-9])(win|windows|win64|win32|winx64|portable)([^a-z0-9].*)?\.zip$/)) found.push('Windows');
  if (has(/\.apk$/)) found.push('Android');
  if (has(/\.appimage$/)) found.push('Linux');
  if (has(/\.dmg$|\.app\.tar\.gz$|(^|[^a-z0-9])(mac|macos|macosx|osx|darwin)([^a-z0-9].*)?\.zip$/)) found.push('macOS');
  return found;
}

const same = (a: string | undefined, b: string | undefined) => a !== undefined && a.toLowerCase() === b?.toLowerCase();

export const entriesOf = (catalogue: Catalogue, repo: string) => catalogue.apps.filter((entry) => same(entry.repo, repo));

/** Le même identifiant que celui d'un ajout personnel (bibliotheque.rs) : qui l'avait ajoutée retrouve la sienne, installée. */
function identifier(source: string, taken: readonly Entry[]): string {
  const base = source.replace(/^[a-z]+:\/\//i, '').toLowerCase().split(/[^a-z0-9]+/).filter(Boolean).join('-').slice(0, 50).replace(/-+$/, '') || 'site';
  let id = base;
  for (let n = 2; taken.some((entry) => entry.id === id); n++) id = `${base}-${n}`;
  return id;
}

export function addRepo(catalogue: Catalogue, { path, name, description }: Pick<Repo, 'path' | 'name' | 'description'>): Catalogue {
  if (entriesOf(catalogue, path).length > 0) return catalogue;
  const entry: Entry = { id: identifier(path, catalogue.apps), name, tagline: description, description: '', kind: 'release', repo: path };
  const { removed, ...rest } = catalogue;
  const others = removed?.filter((repo) => !same(repo, path));
  return { ...rest, ...(others?.length && { removed: others }), apps: [...catalogue.apps, entry] };
}

export function addSite(catalogue: Catalogue, url: URL): Catalogue {
  if (catalogue.apps.some((entry) => entry.url === url.href)) return catalogue;
  return { ...catalogue, apps: [...catalogue.apps, { id: identifier(url.href, catalogue.apps), name: url.host, tagline: '', description: '', kind: 'web', url: url.href }] };
}

export const edit = (catalogue: Catalogue, id: string, patch: Partial<Entry>): Catalogue => ({ ...catalogue, apps: catalogue.apps.map((entry) => (entry.id === id ? { ...entry, ...patch } : entry)) });

export function remove(catalogue: Catalogue, id: string): Catalogue {
  const gone = catalogue.apps.find((entry) => entry.id === id);
  const apps = catalogue.apps.filter((entry) => entry !== gone);
  if (!gone?.repo || entriesOf({ apps }, gone.repo).length > 0) return { ...catalogue, apps };
  return { ...catalogue, apps, removed: [...(catalogue.removed ?? []), gone.repo] };
}

/** Ce que l'ajout automatique ferait maintenant : les dépôts publics qui publient quelque chose d'installable, sauf ceux déjà retirés. */
export function plug(catalogue: Catalogue, repos: readonly Repo[]): Catalogue {
  if (!catalogue.auto) return catalogue;
  const wanted = repos.filter((repo) => !repo.private && !repo.aside && systems(repo.release?.files ?? []).length > 0 && !catalogue.removed?.some((path) => same(path, repo.path)));
  return wanted.reduce(addRepo, catalogue);
}

/** github.com/nom/projet, avec ou sans https:// : « nom/projet ». Autre chose qu'un dépôt GitHub : undefined. */
export function repoOf(address: string): string | undefined {
  const [, owner, name] = /^(?:https?:\/\/)?(?:www\.)?github\.com\/([a-z0-9-]+)\/([\w.-]+)/i.exec(address.trim()) ?? [];
  return owner && name ? `${owner}/${name.replace(/\.git$/, '')}` : undefined;
}

/** L'adresse d'un site, complète. Un mot de passe dedans serait publié, et le launcher refuserait la ligne. */
export function siteOf(address: string): URL {
  let url: URL;
  try {
    url = new URL(/^https?:\/\//i.test(address) ? address : `https://${address}`);
  } catch {
    // Le navigateur ne dit que « Invalid URL » : la phrase du launcher (bibliotheque.rs).
    throw new Error('Cette adresse n’est pas reconnue. Donne celle d’un dépôt GitHub (https://github.com/nom/projet) ou d’un site.');
  }
  if (url.username || url.password) throw new Error('Cette adresse contient un identifiant ou un mot de passe : enlève-le.');
  return url;
}

/** GitHub échange les fichiers en base64 ; le catalogue est en UTF-8. */
export const decode = (content: string): string => new TextDecoder().decode(Uint8Array.from(atob(content.replaceAll(/\s/g, '')), (c) => c.charCodeAt(0)));
export const encode = (text: string): string => btoa(Array.from(new TextEncoder().encode(text), (byte) => String.fromCharCode(byte)).join(''));
