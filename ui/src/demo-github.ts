/** Le GitHub de la démonstration : quelques dépôts, un catalogue qu'on peut modifier. Oublié au rechargement. */
import embedded from '../../catalogue.json' with { type: 'json' };
import type { Commands } from './contrat.ts';
import { decode, encode } from './lib/catalogue.ts';

let catalogue = JSON.stringify(embedded);
let sha = 1;

const node = (nameWithOwner: string, files: string[], more: object = {}) => ({
  nameWithOwner,
  name: nameWithOwner.split('/')[1],
  description: 'Un dépôt inventé pour la démonstration',
  homepageUrl: null,
  isPrivate: false,
  isArchived: false,
  isFork: false,
  viewerPermission: 'ADMIN',
  defaultBranchRef: { name: 'main' },
  latestRelease: files.length > 0 ? { tagName: 'v1.2.0', releaseAssets: { nodes: files.map((name) => ({ name })) } } : null,
  ...more,
});

const NODES = [
  node('XenarisSaaS/XenSecure', ['XenSecure_1.4.0_x64-setup.exe', 'XenSecure_1.4.0_amd64.AppImage'], { isPrivate: true }),
  node('xXxenarisXx/FastStage', ['FastStage-1.0.42.msi', 'FastStage-1.0.42-x86_64.AppImage'], { isPrivate: true }),
  node('xXxenarisXx/XenClothes', []),
  node('exemple/bidule', ['bidule-1.2.0-setup.exe', 'bidule-1.2.0.apk']),
  node('exemple/portfolio', [], { defaultBranchRef: null }),
];

const TREES: Record<string, string[]> = { 'xXxenarisXx/XenClothes': ['pubspec.yaml', 'lib/main.dart', 'android/build.gradle.kts', 'windows/CMakeLists.txt'] };

export function demoGithub({ method, path, body }: Commands['github']['args']): Commands['github']['result'] {
  const ok = (reply: unknown) => ({ status: 200, body: reply });
  if (path === 'graphql') return ok({ data: { viewer: { login: 'gabin', repositories: { nodes: NODES } } } });
  if (path.endsWith('contents/catalogue.json')) {
    if (method === 'GET') return ok({ content: encode(catalogue), sha: String(sha) });
    const sent = body as { content: string; sha: string };
    if (sent.sha !== String(sha)) return { status: 409, body: {} };
    catalogue = decode(sent.content);
    sha++;
    return ok({});
  }
  const [, owner, name, ...rest] = path.split('/');
  const repo = `${owner}/${name}`;
  const known = NODES.find((n) => n.nameWithOwner.toLowerCase() === repo.toLowerCase());
  if (!known) return { status: 404, body: {} };
  if (rest.length === 0) return ok({ full_name: known.nameWithOwner, name: known.name, description: known.description });
  if (rest[1] === 'trees') return ok({ tree: (TREES[known.nameWithOwner] ?? ['README.md']).map((file) => ({ path: file })) });
  if (rest[1] === 'ref') return ok({ object: { sha: 'abc' } });
  if (rest[0] === 'contents' && method === 'GET') return { status: 404, body: {} };
  return { status: 201, body: { number: 7 } };
}
