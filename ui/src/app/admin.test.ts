import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Commands } from '../contrat.ts';
import { decode, encode, type Catalogue } from '../lib/catalogue.ts';
import { createAdmin } from './admin.ts';

type Request = Commands['github']['args'];

/** Un faux GitHub : le catalogue, et des réponses toutes faites pour le reste. */
function world(start: Catalogue | string, answers: Record<string, Commands['github']['result']> = {}) {
  const state = { text: typeof start === 'string' ? start : JSON.stringify(start), sha: 1, conflicts: 0, reloads: 0, pages: [] as string[], asked: [] as string[] };
  const github = async ({ method, path, body }: Request) => {
    state.asked.push(`${method} ${path}`);
    const answer = answers[`${method} ${path}`];
    if (answer) return answer;
    if (path !== 'repos/moi/launcher/contents/catalogue.json') return { status: 404, body: { message: 'Not Found' } };
    if (method === 'GET') return { status: 200, body: { content: encode(state.text), sha: `${state.sha}` } };
    const sent = body as { content: string; sha: string };
    if (state.conflicts > 0) {
      // Quelqu'un d'autre vient d'écrire.
      state.conflicts--;
      state.sha++;
      state.text = JSON.stringify({ ...JSON.parse(state.text), autre: true });
    }
    if (sent.sha !== `${state.sha}`) return { status: 409, body: {} };
    state.text = decode(sent.content);
    state.sha++;
    return { status: 200, body: {} };
  };
  const reloadCatalogue = async () => void state.reloads++;
  const admin = createAdmin({ github, reloadCatalogue, openGithub: (page) => void state.pages.push(page) }, 'moi/launcher');
  return { state, admin, saved: () => JSON.parse(state.text) as Catalogue };
}

const node = (nameWithOwner: string, files: string[], more = {}) => ({
  nameWithOwner,
  name: nameWithOwner.split('/')[1],
  description: null,
  homepageUrl: '',
  isPrivate: false,
  isArchived: false,
  isFork: false,
  viewerPermission: 'ADMIN',
  defaultBranchRef: { name: 'main' },
  latestRelease: { tagName: 'v1', releaseAssets: { nodes: files.map((name) => ({ name })) } },
  ...more,
});
const repos = (...nodes: (object | null)[]) => ({ 'POST graphql': { status: 200, body: { data: { viewer: { login: 'Moi', repositories: { nodes } } } } } });

test('un lien suffit, et rien d’écrit entre-temps n’est perdu', async () => {
  const { state, admin, saved } = world({ apps: [], connexion: 'Iv23' }, { 'GET repos/a/b': { status: 200, body: { full_name: 'A/B', name: 'B', description: 'Une phrase' } } });
  state.conflicts = 1;
  await admin.addAddress('github.com/a/b');
  assert.deepEqual(saved(), { apps: [{ id: 'a-b', name: 'B', tagline: 'Une phrase', description: '', kind: 'release', repo: 'A/B' }], connexion: 'Iv23', autre: true });
  assert.equal(state.reloads, 1);
  await assert.rejects(admin.addAddress('github.com/a/b'), /B est déjà dans le catalogue\./);
  await assert.rejects(admin.addAddress('github.com/a/inconnu'), /a\/inconnu est introuvable/);
  await admin.addAddress('exemple.fr');
  assert.equal(saved().apps[1]?.url, 'https://exemple.fr/');
  await assert.rejects(admin.addAddress('https://moi:secret@exemple.fr'), /mot de passe/);
  // Ni un dépôt écrit à moitié, ni une adresse illisible ne deviennent un site du catalogue ; la phrase est celle du launcher.
  await assert.rejects(admin.addAddress('github.com/a'), /^Error: Il manque le nom du dépôt : https:\/\/github\.com\/nom\/projet\.$/);
  for (const unreadable of ['exemple.fr:port', 'https://', 'https://exa%mple.fr']) await assert.rejects(admin.addAddress(unreadable), /^Error: Cette adresse n’est pas reconnue\./);
  assert.equal(saved().apps.length, 2);
});

test('un catalogue abîmé n’est jamais écrasé', async () => {
  for (const broken of ['{"apps": ', '{"apps": {}}', '[]']) {
    const { state, admin } = world(broken);
    await assert.rejects(admin.addAddress('exemple.fr'), /abîmé/);
    assert.equal(state.text, broken);
  }
});

test('ajout automatique : seulement s’il est voulu, et sans écrire pour rien', async () => {
  const mine = repos(node('moi/launcher', ['launcher-setup.exe']), node('moi/une', ['une.apk']), node('moi/privee', ['p.apk'], { isPrivate: true }), node('equipe/une', ['x-setup.exe']), node('moi/lue', ['l.apk'], { viewerPermission: 'READ' }), null);
  const off = world({ apps: [] }, mine);
  await off.admin.plugNew();
  assert.deepEqual(off.state.asked, ['GET repos/moi/launcher/contents/catalogue.json']);
  const on = world({ apps: [], auto: true }, mine);
  await on.admin.plugNew();
  await on.admin.plugNew();
  assert.deepEqual(on.saved().apps.map((app) => app.id), ['moi-une']);
  assert.equal(on.state.asked.filter((asked) => asked.startsWith('PUT')).length, 1);
});

test('préparer la publication ouvre une pull request, une seule', async () => {
  const [tree, ref] = ['GET repos/moi/appli/git/trees/main?recursive=1', 'GET repos/moi/appli/git/ref/heads/main'];
  const base = {
    [tree]: { status: 200, body: { tree: [{ path: 'pubspec.yaml' }, { path: 'android/x' }] } },
    [ref]: { status: 200, body: { object: { sha: 'abc' } } },
    'POST repos/moi/appli/git/refs': { status: 201, body: {} },
    'PUT repos/moi/appli/contents/.github/workflows/xenaris.yml': { status: 201, body: {} },
  };
  const target = { path: 'moi/appli', name: 'appli', description: '', private: false, aside: false, branch: 'main' };
  const first = world({ apps: [] }, { ...base, 'POST repos/moi/appli/pulls': { status: 201, body: { number: 4 } } });
  await first.admin.prepare(target);
  assert.deepEqual(first.state.pages, ['moi/appli/pull/4']);

  const again = world({ apps: [] }, {
    ...base,
    'POST repos/moi/appli/git/refs': { status: 422, body: {} },
    'POST repos/moi/appli/pulls': { status: 422, body: {} },
    'GET repos/moi/appli/pulls?state=open&head=moi:xenaris/publication': { status: 200, body: [{ number: 4 }] },
  });
  await again.admin.prepare(target);
  assert.deepEqual(again.state.pages, ['moi/appli/pull/4']);

  const noScope = world({ apps: [] }, { ...base, 'PUT repos/moi/appli/contents/.github/workflows/xenaris.yml': { status: 404, body: {} } });
  await assert.rejects(noScope.admin.prepare(target), /gh auth refresh -s workflow/);
  const other = world({ apps: [] }, { [tree]: { status: 200, body: { tree: [{ path: 'pom.xml' }] } } });
  await assert.rejects(other.admin.prepare(target), /Pas de modèle/);
});
