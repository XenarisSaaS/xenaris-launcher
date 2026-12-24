/**
 * La page publique (site/page.js) : quel fichier elle propose à chaque appareil, et ce qu'elle dit quand GitHub ne donne rien. Rangé ici
 * parce que site/ est publié tel quel, sans outil : c'est le seul endroit où ses essais tournent avec les autres.
 */
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

interface File { system: string; name: string; address: string; size: number; file: string }
interface Choice { mine?: File; others: File[]; title?: string; note?: string; versions: boolean }
interface Page {
  ask(path: string): Promise<unknown>;
  choose(release: unknown, device?: string): Choice;
  findDevice(navigator: { userAgent: string; platform: string; maxTouchPoints: number }): string | undefined;
  findRepo(location: { hostname: string; pathname: string; search: string }): string | undefined;
  systemsOf(assets: { name: unknown }[]): string[];
}
// Du JavaScript sans types : chargé par son adresse.
const page = (await import(new URL('../../../site/page.js', import.meta.url).href)) as Page;

const HOME = 'https://github.com/xenaris/launcher/releases/download/v1.4.0/';
const asset = (name: string, address = HOME + name) => ({ name, size: 9_400_000, browser_download_url: address });
const NAMES = ['Xenaris.Launcher_1.4.0_x64-setup.exe', 'Xenaris.Launcher_1.4.0_universal.dmg', 'Xenaris.Launcher_1.4.0_amd64.AppImage', 'Xenaris.Launcher_1.4.0_amd64.deb', 'xenaris-launcher-android.apk', 'bidule-debug.apk'];
const release = (names = NAMES) => ({ tag_name: 'v1.4.0', assets: names.map((name) => asset(name)) });
const without = (ending: string) => release(NAMES.filter((name) => !name.endsWith(ending)));
const agent = (userAgent: string, maxTouchPoints = 0, platform = '') => page.findDevice({ userAgent, platform, maxTouchPoints });

test('l’appareil du visiteur', () => {
  assert.equal(agent('Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/131.0 Edg/131.0'), 'windows');
  assert.equal(agent('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Version/18.1 Safari/605.1.15'), 'mac');
  assert.equal(agent('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Version/18.1 Safari/605.1.15', 5), 'ios', 'un iPad se dit Mac, mais il a un écran tactile');
  assert.equal(agent('Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) Mobile/15E148 Safari/604.1', 5), 'ios');
  assert.equal(agent('Mozilla/5.0 (Linux; Android 14; Pixel 8) Chrome/131.0 Mobile Safari/537.36', 5), 'android', 'Android se dit aussi Linux');
  assert.equal(agent('Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0'), 'linux');
  assert.equal(agent('Mozilla/5.0 (X11; Linux aarch64; rv:133.0) Gecko/20100101 Firefox/133.0'), undefined, 'l’AppImage est pour x86_64');
  assert.equal(agent('Mozilla/5.0 (X11; Linux x86_64) Chrome/131.0', 0, 'Linux armv8l'), undefined);
  assert.equal(agent('Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) Chrome/131.0'), undefined);
});

test('à chaque appareil son fichier, et les autres à côté', () => {
  const files: Record<string, string> = { windows: NAMES[0]!, mac: NAMES[1]!, linux: NAMES[2]!, android: NAMES[4]! };
  for (const [device, file] of Object.entries(files)) {
    const { mine, others, title, versions } = page.choose(release(), device);
    assert.deepEqual([mine?.address, mine?.file, title, versions], [HOME + file, file, undefined, false], device);
    assert.deepEqual(others.map(({ system }) => system).toSorted(), Object.keys(files).filter((other) => other !== device).toSorted(), device);
  }
  assert.match(page.choose(release(), 'windows').note!, /^Version 1\.4\.0, 9\u00a0Mo\.$/);
  assert.match(page.choose(release(), 'mac').note!, /pas signée par Apple/);
  // Inconnu : tous à égalité, sans bouton principal.
  const unknown = page.choose(release(), undefined);
  assert.deepEqual([unknown.mine, unknown.others.length, unknown.title, unknown.note, unknown.versions], [undefined, 4, undefined, undefined, false]);
});

test('une version sans fichier pour ce système', () => {
  const linux = page.choose(without('.AppImage'), 'linux');
  assert.deepEqual([linux.mine, linux.title, linux.note, linux.versions], [undefined, undefined, 'La version 1.4.0 n’a pas de fichier pour Linux.', false]);
  assert.equal(linux.others.length, 3);
  // Un Mac sans .dmg dans une version qu'on a lue : pas encore de launcher. Avec un .dmg, c'est un appareil comme les autres.
  const mac = page.choose(without('.dmg'), 'mac');
  assert.deepEqual([mac.mine, mac.title, mac.versions], [undefined, 'Pas encore de launcher sur Mac.', false]);
  assert.equal(page.choose(release(['notes.txt']), 'windows').versions, true, 'rien à proposer : la page des versions');
});

test('GitHub muet ne dit rien du Mac : la page des versions, pas « pas de launcher »', () => {
  const answers: [unknown, RegExp][] = [
    [undefined, /GitHub ne répond pas/],
    [{ empty: true }, /Aucune version/],
    [{ missing: true }, /réservé aux invités/],
  ];
  for (const [answer, note] of answers) {
    for (const device of ['mac', 'windows', undefined]) {
      const choice = page.choose(answer, device);
      assert.deepEqual([choice.mine, choice.title, choice.versions, choice.others], [undefined, undefined, true, []], `${device} ${JSON.stringify(answer)}`);
      assert.match(choice.note!, note);
    }
    // Un iPhone n'en aura jamais, quoi que réponde GitHub : la raison reste celle d'Apple.
    const phone = page.choose(answer, 'ios');
    assert.deepEqual([phone.title, phone.versions], ['Pas de launcher sur iPhone et iPad.', false]);
    assert.match(phone.note!, /App Store/);
  }
});

test('un fichier ne se télécharge que depuis github.com', () => {
  const trapped = { tag_name: 'v9', assets: [asset('x-setup.exe', 'javascript:alert(1)'), asset('x.dmg', 'https://github.com.exemple.fr/x.dmg'), asset('x.AppImage', 'http://github.com/x.AppImage'), null, { name: 12 }] };
  for (const device of ['windows', 'mac', 'linux']) assert.deepEqual([page.choose(trapped, device).mine, page.choose(trapped, device).others], [undefined, []], device);
});

test('le dépôt de la page, et « ?depot= » seulement chez le même propriétaire', () => {
  const at = (hostname: string, pathname: string, search = '') => page.findRepo({ hostname, pathname, search });
  assert.equal(at('xenaris.github.io', '/launcher/'), 'xenaris/launcher');
  assert.equal(at('xenaris.github.io', '/'), 'xenaris/xenaris.github.io');
  assert.equal(at('xenaris.github.io', '/launcher/', '?depot=Xenaris/autre'), 'Xenaris/autre');
  assert.equal(at('xenaris.github.io', '/launcher/', '?depot=mechant/programme'), 'xenaris/launcher', 'un lien ne fait pas télécharger le programme d’un autre');
  assert.equal(at('xenaris.github.io', '/launcher/', '?depot=xenaris/../x'), 'xenaris/launcher');
  assert.equal(at('localhost', '/', '?depot=a/b'), 'a/b');
  assert.equal(at('exemple.fr', '/launcher/', '?depot=a/b'), undefined);
});

test('les systèmes d’une application', () => {
  const names = (...list: string[]) => page.systemsOf(list.map((name) => ({ name })));
  assert.deepEqual(names('App_1.0_x64-setup.exe', 'app.apk', 'App.AppImage'), ['Windows', 'Android', 'Linux']);
  assert.deepEqual(names('app-debug.apk', 'app-unsigned.apk', 'source.zip'), []);
  assert.deepEqual(names('app-win64.zip', 'app.msi'), ['Windows']);
});

test('un navigateur sans AbortSignal.timeout lit quand même GitHub', async () => {
  const [realFetch, realTimeout] = [globalThis.fetch, AbortSignal.timeout];
  globalThis.fetch = async () => Response.json({ tag_name: 'v1.0.0' });
  Object.assign(AbortSignal, { timeout: undefined });
  try {
    assert.deepEqual(await page.ask('xenaris/launcher/releases/latest'), { tag_name: 'v1.0.0' });
  } finally {
    Object.assign(AbortSignal, { timeout: realTimeout });
    globalThis.fetch = realFetch;
  }
});

test('les étapes du Mac sont celles de macOS 15 et de la notice', () => {
  const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
  const steps = /<template id="etapes-mac">([\s\S]*?)<\/template>/.exec(read('../../../site/index.html'))![1]!;
  // Depuis macOS 15, le clic droit ne passe plus : c'est « Ouvrir quand même », dans les réglages (README, « la première ouverture »).
  assert.match(steps, /<h3>[^<]*Ouvrir quand même/);
  assert.match(steps, /Réglages Système, Confidentialité et sécurité/);
  assert.match(steps, /Avant macOS 15, un clic droit/);
  assert.match(read('../../../README.md'), /macOS 15 et plus récent.*Confidentialité et sécurité.*Ouvrir quand même/);
});
