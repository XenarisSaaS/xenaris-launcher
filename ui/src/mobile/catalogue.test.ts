import assert from 'node:assert/strict';
import { test } from 'node:test';
import embedded from '../../../catalogue.json' with { type: 'json' };
import type { AppInfo } from '../contrat.ts';
import { added, entries, parseCatalogue, readAddress } from './catalogue.ts';

const line = (id: string, repo: string, more = {}) => ({ id, name: 'A', tagline: '', description: '', kind: 'release', repo, ...more });

test('le catalogue embarqué est lu en entier', () => {
  assert.deepEqual(entries(embedded.apps).map(({ info }) => info.id), embedded.apps.map(({ id }) => id));
  assert.equal(entries(embedded.apps).some(({ info }) => 'restore' in info), false);
});

// Les mêmes cas que bibliotheque.rs : les deux launchers lisent le même catalogue.
test('catalogue lu avec prudence', () => {
  const lines = [line('a', 'a/a'), line('a', 'pirate/a'), line('../b', 'a/b'), null, line('d', 'a/../d'), line('c', 'a/c', { hidden: true, nouveau: 'champ d’une version suivante' }), line('e', 'a/..'), { id: 'f' }];
  assert.deepEqual(entries(lines).map(({ info, hidden }) => [info.id, info.repo, hidden]), [['a', 'a/a', false], ['c', 'a/c', true]]);
  assert.deepEqual(parseCatalogue('{"apps":[]}'), { connexion: '', apps: [] });
  for (const bad of ['', '[', '{}', '[]', 'null', '{"apps":{}}', '{"connexion":3}']) assert.throws(() => parseCatalogue(bad), Error, bad);
});

test('ajouts relus avec prudence', () => {
  const good = readAddress('github.com/a/b', []);
  const lines = [good, null, 'texte', ...[{ id: '../ailleurs' }, { id: '' }, { repo: 'a/../b' }, { repo: 'a/..' }, { kind: 'docker' }, { kind: 'web' }].map((patch, i) => ({ ...good, id: `x${i}`, ...patch }))];
  assert.deepEqual(added(lines).map(({ id }) => id), ['a-b']);
  assert.deepEqual(added('abîmé'), []);
});

test('adresses acceptées', () => {
  for (const address of ['https://github.com/XenarisSaaS/XenSecure', '  github.com/XenarisSaaS/XenSecure  ', 'http://www.github.com/XenarisSaaS/XenSecure.git', 'https://github.com/XenarisSaaS/XenSecure/releases/tag/v1?a=b#c']) {
    const app = readAddress(address, []);
    assert.deepEqual([app.kind, app.repo, app.id, app.added], ['release', 'XenarisSaaS/XenSecure', 'xenarissaas-xensecure', true], address);
  }
  for (const [address, id, url] of [
    ['exemple.fr', 'exemple-fr', 'https://exemple.fr/'],
    ['http://192.168.1.10:8123', '192-168-1-10-8123', 'http://192.168.1.10:8123/'],
    ['http://nas:5000/photos', 'nas-5000-photos', 'http://nas:5000/photos'],
  ] as const) {
    const app = readAddress(address, []);
    assert.deepEqual([app.kind, app.id, app.url], ['web', id, url]);
  }
});

test('adresses refusées', () => {
  const refused = ['', '   ', 'bonjour', 'localhost:3000', 'javascript:alert(1)', 'javascript://exemple.fr/%0aalert(1)', 'file:///etc/passwd', 'ftp://exemple.fr', 'https://', 'https://github.com', 'https://github.com/XenarisSaaS', 'https://github.com/../..'];
  refused.push('https://github.com/a%2Fb/c', 'https://github.com/a/b%20c', 'https://github.com@ailleurs.fr/a/b', 'https://moi:secret@exemple.fr', 'https://exemple.fr/a b', 'https://exemple.fr/\u0007', '/etc/passwd', 'C:\\Windows\\notepad.exe', `https://exemple.fr/${'a'.repeat(2000)}`);
  for (const address of refused) assert.throws(() => readAddress(address, []), Error, address);
});

test('ni doublon, ni identifiant pris', () => {
  const first: AppInfo = readAddress('https://github.com/a/b.c', []);
  assert.throws(() => readAddress('github.com/A/B.C', [first]), /déjà/);
  assert.deepEqual([first.id, readAddress('https://github.com/a/b-c', [first]).id], ['a-b-c', 'a-b-c-2']);
});
