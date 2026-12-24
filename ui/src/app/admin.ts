import { addRepo, addSite, decode, encode, entriesOf, plug, repoOf, siteOf, type Catalogue, type Repo } from '../lib/catalogue.ts';
import { recipe, WORKFLOW } from '../lib/publish.ts';
import type { Launcher } from './launcher.ts';

const FILE = 'contents/catalogue.json';
const BRANCH = 'xenaris/publication';
/** Formulaire de GitHub déjà rempli : les seuls droits dont l'administration se sert. */
export const NEW_APP = (home: string) =>
  `settings/apps/new?name=Xenaris%20Launcher&url=https://github.com/${home}&public=true&webhook_active=false&contents=write&pull_requests=write&workflows=write&metadata=read`;
/** shortcut: les 100 dépôts modifiés le plus récemment ; au-delà, l'ajout par lien marche toujours, sinon paginer. */
const REPOS = `query { viewer { login repositories(first: 100, affiliations: [OWNER, ORGANIZATION_MEMBER], ownerAffiliations: [OWNER, ORGANIZATION_MEMBER], orderBy: {field: PUSHED_AT, direction: DESC}) { nodes {
  nameWithOwner name description homepageUrl isPrivate isArchived isFork viewerPermission defaultBranchRef { name }
  latestRelease { tagName releaseAssets(first: 50) { nodes { name } } }
} } } }`;

interface Node {
  nameWithOwner: string;
  name: string;
  description: string | null;
  homepageUrl: string | null;
  isPrivate: boolean;
  isArchived: boolean;
  isFork: boolean;
  viewerPermission: string | null;
  defaultBranchRef: { name: string } | null;
  latestRelease: { tagName: string; releaseAssets: { nodes: { name: string }[] } } | null;
}

/** Ce que l'administrateur fait sur GitHub, avec son compte. `home` : le dépôt du catalogue. Une erreur est toujours une phrase à afficher. */
export function createAdmin({ github, reloadCatalogue, openGithub }: Pick<Launcher, 'github' | 'reloadCatalogue' | 'openGithub'>, home: string) {
  const ask = async <T>(method: 'GET' | 'PUT' | 'POST', path: string, body?: unknown, allowed: number[] = []) => {
    const reply = await github({ method, path, body });
    if (reply.status >= 300 && !allowed.includes(reply.status)) throw new Error(refusal(reply.status, path, (reply.body as { message?: string } | null)?.message ?? ''));
    return { status: reply.status, body: reply.body as T };
  };

  const read = async () => {
    const { status, body } = await ask<{ content: string; sha: string }>('GET', `repos/${home}/${FILE}`, undefined, [404]);
    if (status === 404) return { catalogue: { apps: [] } satisfies Catalogue as Catalogue, sha: undefined };
    try {
      const catalogue = JSON.parse(decode(body.content)) as Catalogue;
      if (!Array.isArray(catalogue.apps)) throw new Error('apps');
      return { catalogue, sha: body.sha };
    } catch (cause) {
      throw new Error(`Le fichier catalogue.json de ${home} est abîmé. Corrige-le sur GitHub, ou remets sa version d’avant.`, { cause });
    }
  };

  /** Relit, change, écrit : ce qu'un autre a fait entre-temps n'est pas effacé. Rend le catalogue tel qu'il est maintenant. */
  const write = async (message: string, change: (catalogue: Catalogue) => Catalogue): Promise<Catalogue> => {
    for (let attempt = 1; ; attempt++) {
      const { catalogue, sha } = await read();
      const next = change(catalogue);
      if (next === catalogue) return catalogue;
      const content = encode(`${JSON.stringify(next, null, 2)}\n`);
      const { status } = await ask('PUT', `repos/${home}/${FILE}`, { message, content, ...(sha && { sha }) }, attempt < 3 ? [409] : []);
      if (status === 409) continue;
      // Écrit, donc publié : si ce launcher-ci tarde à le relire, il le fera à sa prochaine recherche.
      await reloadCatalogue().catch(() => {});
      return next;
    }
  };

  const repos = async (): Promise<Repo[]> => {
    const { body } = await ask<{ data?: { viewer: { login: string; repositories: { nodes: (Node | null)[] } } } }>('POST', 'graphql', { query: REPOS });
    const { login = '', repositories } = body.data?.viewer ?? {};
    // Simple membre d'une organisation : ce que les autres y publient n'entre pas tout seul chez tout le monde.
    const owners = [login, home.split('/')[0]].map((owner) => owner?.toLowerCase());
    const mine = (node: Node) => node.viewerPermission === 'ADMIN' && owners.includes(node.nameWithOwner.split('/')[0]?.toLowerCase());
    return (repositories?.nodes ?? [])
      .filter((node) => node !== null) // caché par son organisation
      .filter((node) => node.nameWithOwner.toLowerCase() !== home.toLowerCase())
      .map((node) => ({
        path: node.nameWithOwner,
        name: node.name,
        description: node.description ?? '',
        site: node.homepageUrl || undefined,
        private: node.isPrivate,
        aside: node.isArchived || node.isFork || !mine(node),
        branch: node.defaultBranchRef && !node.isArchived && node.viewerPermission !== 'READ' ? node.defaultBranchRef.name : undefined,
        release: node.latestRelease ? { version: node.latestRelease.tagName, files: node.latestRelease.releaseAssets.nodes.map(({ name }) => name) } : undefined,
      }));
  };

  /** Une adresse : un dépôt GitHub ou un site. */
  const addAddress = async (address: string): Promise<Catalogue> => {
    const path = repoOf(address);
    if (!path) {
      const url = siteOf(address);
      // Un dépôt écrit à moitié n'est pas un site : la phrase du launcher (bibliotheque.rs), pas une ligne « github.com » chez tout le monde.
      if (/^(www\.)?github\.com$/i.test(url.host)) throw new Error('Il manque le nom du dépôt : https://github.com/nom/projet.');
      return write(`Ajoute ${url.host}`, (catalogue) => {
        const next = addSite(catalogue, url);
        if (next === catalogue) throw new Error('Ce site est déjà dans le catalogue.');
        return next;
      });
    }
    const { body } = await ask<{ full_name: string; name: string; description: string | null }>('GET', `repos/${path}`);
    return write(`Ajoute ${body.name}`, (catalogue) => {
      const [known] = entriesOf(catalogue, body.full_name);
      if (known) throw new Error(`${known.name} est déjà dans le catalogue${known.hidden ? ', masquée' : ''}.`);
      return addRepo(catalogue, { path: body.full_name, name: body.name, description: body.description ?? '' });
    });
  };

  /** Ouvre une pull request qui apprend au projet à publier. Rend le numéro de la pull request. */
  const prepare = async ({ path, branch }: Repo): Promise<number> => {
    if (!branch) throw new Error('Ce dépôt est vide, archivé, ou tu ne peux pas y écrire.');
    const tree = await ask<{ tree: { path: string }[] }>('GET', `repos/${path}/git/trees/${branch}?recursive=1`);
    const plan = recipe(
      tree.body.tree.map((file) => file.path),
      path,
      branch,
    );
    if (!plan) throw new Error('Pas de modèle pour ce projet (Flutter et Tauri seulement). Il doit publier une version GitHub avec un fichier -setup.exe, .msi, .apk ou .AppImage.');
    const start = await ask<{ object: { sha: string } }>('GET', `repos/${path}/git/ref/heads/${branch}`);
    await ask('POST', `repos/${path}/git/refs`, { ref: `refs/heads/${BRANCH}`, sha: start.body.object.sha }, [422]); // 422 : déjà là
    const file = await ask<{ sha: string }>('GET', `repos/${path}/contents/${WORKFLOW}?ref=${BRANCH}`, undefined, [404]);
    await ask('PUT', `repos/${path}/contents/${WORKFLOW}`, {
      message: 'Publier une version à chaque changement',
      content: encode(plan.workflow),
      branch: BRANCH,
      ...(file.status === 200 && { sha: file.body.sha }),
    });
    const [owner] = path.split('/');
    const body = [
      `Ce projet ${plan.kind} publiera une version ${plan.targets} à chaque changement sur \`${branch}\`. Xenaris Launcher l’installera, puis la mettra à jour tout seul.`,
      plan.signed && `**Avant de fusionner**, une seule fois : \`bash android/cle.sh ${path}\` depuis le dossier du launcher. Android n’accepte une mise à jour que signée avec la même clé.`,
      'Fusionne pour publier la première version.',
    ];
    const opened = await ask<{ number: number }>('POST', `repos/${path}/pulls`, { title: 'Publier dans Xenaris Launcher', head: BRANCH, base: branch, body: body.filter(Boolean).join('\n\n') }, [422]);
    if (opened.status !== 422) return opened.body.number;
    const known = await ask<{ number: number }[]>('GET', `repos/${path}/pulls?state=open&head=${owner}:${BRANCH}`);
    if (!known.body[0]) throw new Error('La publication est déjà en place sur ce projet : sa prochaine version arrivera toute seule.');
    return known.body[0].number;
  };

  return {
    load: async () => {
      const [{ catalogue }, mine] = await Promise.all([read(), repos()]);
      return { catalogue, repos: mine };
    },
    write,
    addAddress,
    addRepo: (repo: Repo) => write(`Ajoute ${repo.name}`, (catalogue) => addRepo(catalogue, repo)),
    prepare: async (repo: Repo) => openGithub(`${repo.path}/pull/${await prepare(repo)}`),
    /** L'ajout automatique : ne fait rien si l'administrateur ne l'a pas voulu, ou s'il n'y a rien de neuf. */
    plugNew: async () => {
      const { catalogue } = await read();
      if (!catalogue.auto) return;
      const mine = await repos();
      if (plug(catalogue, mine) !== catalogue) await write('Ajoute les nouvelles applications', (fresh) => plug(fresh, mine));
    },
  };
}

export type Admin = ReturnType<typeof createAdmin>;

/** Ce que GitHub refuse, dit simplement. */
function refusal(status: number, path: string, detail: string): string {
  const repo = path.split('/').slice(1, 3).join('/');
  if (path.includes(WORKFLOW) && (status === 403 || status === 404)) return 'Ton compte est connecté sans le droit d’écrire des workflows. Dans un terminal : gh auth refresh -s workflow, puis reconnecte-toi dans les réglages.';
  if (status === 404) return `${repo} est introuvable, ou ton compte n’y a pas accès.`;
  if (status === 403) return `Ton compte GitHub ne peut pas écrire dans ${repo}.`;
  if (status === 409 || status === 422) return `GitHub a refusé ce changement dans ${repo}${detail ? ` : ${detail}` : '.'}`;
  return `GitHub a répondu de travers (${status}). Réessaie dans quelques minutes.`;
}

