import assert from 'node:assert/strict';
import { test } from 'node:test';
import { addRepo, addSite, decode, edit, encode, plug, remove, repoOf, systems, type Catalogue, type Repo } from './catalogue.ts';

const repo = (path: string, files: string[] = [], more: Partial<Repo> = {}): Repo => ({
  path,
  name: path.split('/')[1]!,
  description: '',
  private: false,
  aside: false,
  ...(files.length > 0 && { release: { version: 'v1', files } }),
  ...more,
});
const ids = ({ apps }: Catalogue) => apps.map(({ id }) => id);

test('les systèmes d’une version, comme fichiers.rs', () => {
  assert.deepEqual(systems(['FastStage-1.0.42-x86_64.AppImage', 'FastStage-1.0.42.exe', 'FastStage-1.0.42.msi']), ['Windows', 'Linux']);
  assert.deepEqual(systems(['XenClothes-android.apk', 'XenClothes-windows-x64.zip']), ['Windows', 'Android']);
  assert.deepEqual(systems(['Xenaris-Launcher_0.2.0_universal.dmg', 'Xenaris-Launcher_0.2.0_x64-setup.exe']), ['Windows', 'macOS']);
  for (const file of ['App.dmg', 'App.app.tar.gz', 'App-darwin-arm64.zip', 'App_macos_universal.zip', 'darwin.zip']) assert.deepEqual(systems([file]), ['macOS'], file);
  assert.deepEqual(systems(['source.zip', 'App.exe', 'App.dmg.sha256', 'App.app.tar.gz.sig', 'serveur-macos-arm64.tar.gz', 'App.AppImage.sig']), []);
});

test('ajouter, sans doublon, avec l’identifiant d’un ajout personnel', () => {
  const start: Catalogue = { connexion: 'Iv23', apps: [] };
  const once = addRepo(start, repo('xXxenarisXx/Xen.Clothes'));
  assert.deepEqual(ids(once), ['xxxenarisxx-xen-clothes']);
  assert.equal(once.connexion, 'Iv23');
  assert.equal(addRepo(once, repo('XXXENARISXX/xen.clothes')), once);
  assert.deepEqual(ids(addRepo(once, repo('xxxenarisxx/xen-clothes'))), ['xxxenarisxx-xen-clothes', 'xxxenarisxx-xen-clothes-2']);
  assert.deepEqual(ids(addSite(start, new URL('https://192.168.1.10:8123/photos'))), ['192-168-1-10-8123-photos']);
});

test('modifier et retirer gardent ce qu’on ne connaît pas', () => {
  const server = { id: 's', name: 'S', tagline: '', description: '', kind: 'docker' as const, repo: 'a/b', url: 'http://localhost:1', restore: ['api'] };
  const both: Catalogue = { apps: [server, { ...server, id: 'app', kind: 'release' }] };
  assert.deepEqual(edit(both, 's', { name: 'Serveur' }).apps[0], { ...server, name: 'Serveur' });
  // Le même dépôt sert encore à l'autre : il n'est pas « retiré ».
  assert.equal(remove(both, 's').removed, undefined);
  assert.deepEqual(remove(remove(both, 's'), 'app').removed, ['a/b']);
});

test('ajout automatique : public, installable, voulu', () => {
  const repos = [repo('a/une', ['une.apk']), repo('a/privee', ['p.apk'], { private: true }), repo('a/copie', ['c.apk'], { aside: true }), repo('a/vide'), repo('a/code', ['code.zip'])];
  const off: Catalogue = { apps: [] };
  assert.equal(plug(off, repos), off);
  const on = plug({ apps: [], auto: true }, repos);
  assert.deepEqual(ids(on), ['a-une']);
  assert.equal(plug(on, repos), on, 'rien de neuf : rien à écrire');
  const gone = remove(on, 'a-une');
  assert.equal(plug(gone, repos), gone, 'retirée à la main, elle ne revient pas');
  assert.equal(addRepo(gone, repos[0]!).removed, undefined, 'remise à la main, elle est oubliée des retirées');
});

test('reconnaître un dépôt', () => {
  assert.equal(repoOf(' https://github.com/XenarisSaaS/XenSecure.git '), 'XenarisSaaS/XenSecure');
  assert.equal(repoOf('github.com/a/b/releases'), 'a/b');
  for (const other of ['https://github.com/a', 'https://exemple.fr/github.com/a/b', 'https://github.com.pirate.fr/a/b']) assert.equal(repoOf(other), undefined);
});

test('accents et longues lignes de GitHub', () => {
  const text = 'état, œuvre, 日本, 🧵';
  assert.equal(decode(encode(text).replaceAll(/(.{10})/g, '$1\n')), text);
});
