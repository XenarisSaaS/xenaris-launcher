/** Des histoires entières, avec un faux téléphone et un faux GitHub en mémoire. Le vrai pont est essayé à part (android/essais). */
import assert from 'node:assert/strict';
import { beforeEach, mock, test } from 'node:test';
import embedded from '../../../catalogue.json' with { type: 'json' };
import type { AppState } from '../contrat.ts';
import { refusalOf } from './github.ts';
import { createMobile } from './moteur.ts';
import { Panne, type Issue, type Natif, type Paquet, type Reponse } from './natif.ts';

const stored = new Map<string, string>();
Object.assign(globalThis, { localStorage: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => void stored.set(key, value) } });
beforeEach(() => stored.clear());

const DEPOT = 'xenaris/launcher';
const DIGEST = `sha256:${'ab'.repeat(32)}`;
const tick = (ms = 0) => new Promise((done) => setTimeout(done, ms));
const until = async (ok: () => unknown, what = 'la suite') => {
  for (let i = 0; i < 400; i++, await tick(1)) if (ok()) return;
  assert.fail(`${what} n’arrive pas`);
};

interface Apk { paquet: string; code: number; version: string }
const APP = 'fr.exemple.bidule';

/** Le calme revenu : plus rien en cours sur ces téléphones. Un délai fixe serait trop court là où l'horloge avance par pas de 15 ms (Windows). */
const calm = async (...phones: Phone[]) => {
  for (let still = 0; still < 3; await tick()) still = phones.some((p) => p.running.size) ? 0 : still + 1;
};

function phone(options: { android?: number; catalogue?: object | null; token?: string } = {}) {
  /** « propriétaire/dépôt » → ses fichiers, avec ce que contient chaque APK */
  const releases = new Map<string, { tag: string; files: { name: string; digest?: string | null; apk?: Apk }[] }>();
  const packages = new Map<string, Paquet>();
  const received = new Map<number, Apk>();
  /** Les demandes auxquelles le téléphone n'a pas encore répondu */
  const running = new Set<unknown>();
  const calls: string[] = [];
  let clock = Date.parse('2026-12-24T08:00:00Z');
  let notify: (event: 'retour' | 'depart') => void = () => {};
  const p = {
    releases,
    packages,
    calls,
    online: true,
    metered: false,
    allowed: true,
    /** Ce que répond l'utilisateur à la question d'Android, et ce qu'Android répond sinon */
    answer: 'fait' as Issue,
    token: options.token ?? '',
    goodTokens: new Set(['bon']),
    /** Le jeton que GitHub refuse : il ne part plus */
    muted: '',
    refresh: '',
    catalogue: options.catalogue === undefined ? embedded : options.catalogue,
    codeReplies: [] as Record<string, string>[],
    /** Une étape qui ne finit pas toute seule */
    hold: undefined as undefined | { step: 'download' | 'install' | 'uninstall'; end: Promise<void> },
    event: (event: 'retour' | 'depart') => notify(event),
    install: (apk: Apk, silencieux = true) => void packages.set(apk.paquet, { ...apk, modifie: (clock += 1000), octets: 5000, silencieux: silencieux && (options.android ?? 34) >= 31 }),
  };
  const step = (name: string) => (p.hold?.step === name ? p.hold.end : tick());
  const reply = (status: number, corps: unknown = {}, entetes: Record<string, string> = {}): Reponse => ({ status, corps: typeof corps === 'string' ? corps : JSON.stringify(corps), entetes });
  const network = () => {
    if (!p.online) throw new Panne('reseau', 'UnknownHostException');
  };
  const sent = () => p.token !== '' && p.token !== p.muted;
  const api = (chemin: string, etag?: string): Reponse => {
    if (sent() && !p.goodTokens.has(p.token)) return reply(401);
    if (chemin === 'user') return sent() ? reply(200, { login: 'gabin' }) : reply(401);
    const repo = /^repos\/([^/]+\/[^/]+)/.exec(chemin)![1]!;
    if (chemin.endsWith('/contents/catalogue.json')) {
      if (!p.catalogue) return reply(404);
      const text = JSON.stringify(p.catalogue);
      return etag === text ? reply(304) : reply(200, text, { etag: text });
    }
    const release = releases.get(repo);
    if (!chemin.endsWith('/releases/latest')) return release || repo === DEPOT ? reply(200, { permissions: { push: true } }) : reply(404);
    if (!release) return reply(404);
    if (etag === release.tag) return reply(304);
    const assets = release.files.map(({ name, digest = DIGEST }, i) => ({ id: i + 1, name, size: 90_000_000, digest, url: 'inutile' }));
    return reply(200, { tag_name: release.tag, published_at: '2026-12-20T10:00:00Z', body: '- Mieux', assets }, { etag: release.tag });
  };

  const natif: Natif = {
    depot: DEPOT,
    paquet: 'fr.xenaris.launcher',
    version: '1.0.0',
    abis: ['arm64-v8a', 'armeabi-v7a'],
    ecouter: (signaler) => void (notify = signaler),
    connecte: sent,
    connexionLimitee: () => p.metered,
    lire: async ({ chemin, etag }) => {
      await tick();
      calls.push(chemin);
      network();
      return api(chemin, etag);
    },
    administrer: async ({ methode, chemin }) => {
      calls.push(`${methode} ${chemin}`);
      network();
      if (methode === 'DELETE') throw new Panne('interdit', chemin);
      if (p.token && !p.goodTokens.has(p.token)) return reply(401);
      return methode === 'PUT' ? reply(409, { message: 'conflit' }) : reply(200, '');
    },
    connexion: async ({ chemin, champs }) => {
      await tick();
      calls.push(`${chemin} ${champs.grant_type ?? ''}`.trim());
      network();
      if (chemin === 'login/device/code') return { device_code: 'secret-du-code', user_code: 'ABCD-1234', verification_uri: 'https://github.com/login/device', expires_in: '900', interval: '5' };
      if (champs.grant_type === 'refresh_token' && !p.refresh) throw new Panne('coffre');
      const next = champs.grant_type === 'refresh_token' ? {} : (p.codeReplies.shift() ?? { error: 'authorization_pending' });
      if (!next.error) p.token = 'bon';
      return next;
    },
    garderJeton: async ({ jeton }) => {
      if (jeton.includes(' ')) throw new Panne('jeton');
      p.token = jeton;
      p.muted = '';
    },
    taire: async () => void (p.muted = p.token),
    telecharger: async ({ depot, fichier, octets, empreinte }, avance, signal) => {
      calls.push(`télécharger ${depot}`);
      assert.equal(empreinte, 'ab'.repeat(32));
      for (const part of [0.25, 0.5, 1]) {
        await step('download');
        if (signal?.aborted) throw new Panne('annule');
        network();
        avance(octets * part);
      }
      const { apk } = releases.get(depot)!.files[fichier - 1]!;
      if (!apk) throw new Panne('illisible', 'pas un APK');
      received.set(calls.length, apk);
      return { ...reply(200), recu: { recu: calls.length, paquet: apk.paquet, code: apk.code } };
    },
    jeter: async ({ recu }) => void received.delete(recu),
    autorisation: async ({ demander }) => {
      if (!p.allowed && demander) calls.push('réglages');
      return p.allowed;
    },
    installer: async ({ recu, silencieux }, signal) => {
      const apk = received.get(recu)!;
      received.delete(recu);
      calls.push(`installer ${apk.paquet} ${apk.version}${silencieux ? ' en silence' : ''}`);
      await step('install');
      if (signal?.aborted) return { issue: 'refuse' };
      if (silencieux && p.answer === 'refuse') return { issue: 'demande' };
      if (p.answer === 'fait') p.install(apk);
      return { issue: p.answer, detail: 'INSTALL_…' };
    },
    desinstaller: async ({ paquet }, signal) => {
      calls.push(`désinstaller ${paquet}`);
      if (p.hold?.step === 'uninstall') await new Promise<void>((done) => signal!.addEventListener('abort', () => done()));
      if (signal?.aborted) return { issue: 'refuse' };
      if (p.answer === 'fait') packages.delete(paquet);
      return { issue: p.answer };
    },
    ouvrir: async ({ paquet }) => {
      if (!packages.has(paquet)) throw new Panne('absent');
      calls.push(`ouvrir ${paquet}`);
    },
    navigateur: async ({ adresse }) => void calls.push(`navigateur ${adresse}`),
    paquets: async ({ noms }) => noms.flatMap((nom) => packages.get(nom) ?? []),
  };
  const watched = new Proxy(natif, {
    get: (target, name) => {
      const value: unknown = Reflect.get(target, name);
      if (typeof value !== 'function') return value;
      return (...args: unknown[]) => {
        const answer: unknown = value(...args);
        if (answer instanceof Promise) {
          running.add(answer);
          const end = () => void running.delete(answer);
          answer.then(end, end);
        }
        return answer;
      };
    },
  });
  p.install({ paquet: natif.paquet, code: 1, version: '1.0.0' });
  /** Le téléphone ne garde aucun fichier reçu : tout est installé ou jeté. */
  return { ...p, natif: watched, received, running, set: (patch: Partial<typeof p>) => void Object.assign(p, patch), token: () => p.token };
}
type Phone = ReturnType<typeof phone>;

/** Ouvre le launcher : son pont, et tout ce qu'il a annoncé. */
async function open(p: Phone) {
  const bridge = createMobile(p.natif);
  const states: AppState[] = [];
  const events: string[] = [];
  await bridge.listen({ state: (state) => void states.push(state), apps: () => void events.push('apps'), account: (refusal) => void events.push(`compte ${refusal ?? ''}`.trim()) });
  const state = async (id: string) => (await bridge.call('list')).find(({ info }) => info.id === id)?.state;
  /** Attend la fin d'une action, d'après le dernier état annoncé */
  const done = async (id: string) => {
    await until(() => states.findLast((s) => s.id === id)?.status !== 'working', `la fin pour ${id}`);
    return (await state(id))!;
  };
  return { call: bridge.call, state, done, states, events };
}

const bidule = (tag: string, code: number, more: Partial<Apk> = {}) => ({ tag, files: [{ name: `bidule-${tag}.AppImage` }, { name: `bidule-${tag}.apk`, apk: { paquet: APP, code, version: tag, ...more } }] });
/** Bidule ajoutée et installée en 1.0.0 */
async function withBidule(options: Parameters<typeof phone>[0] = {}) {
  const p = phone(options);
  p.releases.set('exemple/bidule', bidule('v1.0.0', 1));
  const l = await open(p);
  const { info } = await l.call('add', { address: 'github.com/exemple/bidule' });
  await l.call('install', { id: info.id });
  await until(() => l.states.at(-1)?.id === info.id && l.states.at(-1)?.status === 'ready', 'Bidule');
  return { p, l, id: info.id };
}

test('première ouverture : le catalogue embarqué, même hors ligne', async () => {
  const p = phone();
  p.set({ online: false });
  const l = await open(p);
  const apps = await l.call('list');
  assert.deepEqual(apps.map(({ info, state }) => [info.id, state.status]), embedded.apps.map(({ id, kind }) => [id, kind === 'docker' ? 'unavailable' : 'absent']));
  await assert.rejects(l.call('refresh'), /^Error: GitHub est injoignable\. Vérifie ta connexion à Internet, puis réessaie\.$/);
});

test('catalogue commun : adopté, masqué, retiré mais gardé tant qu’elle est installée, et relu sans rien redemander', async () => {
  const line = { id: 'bidule', name: 'Bidule', tagline: '', description: '', kind: 'release', repo: 'exemple/bidule' };
  const p = phone({ catalogue: { connexion: '', apps: [line, { ...line, id: 'site', kind: 'web', url: 'https://exemple.fr' }, { ...line, id: 'cachee', hidden: true }] } });
  p.releases.set('exemple/bidule', bidule('v1.0.0', 1));
  const l = await open(p);
  await until(() => p.calls.includes('repos/exemple/bidule/releases/latest'));
  assert.deepEqual((await l.call('list')).map(({ info }) => info.id), ['bidule', 'site']);
  assert.equal(p.calls.filter((c) => c === 'repos/exemple/bidule/releases/latest').length, 1, 'une seule demande par dépôt');
  await l.call('open', { id: 'site' });
  assert.equal(p.calls.at(-1), 'navigateur https://exemple.fr');
  await l.call('install', { id: 'bidule' });
  await until(() => l.states.at(-1)?.status === 'ready');

  p.set({ catalogue: { connexion: '', apps: [] } });
  await l.call('reload_catalogue');
  assert.deepEqual((await l.call('list')).map(({ info }) => info.id), ['bidule'], 'retirée du catalogue, mais installée');
  p.set({ online: false });
  const again = await open(p); // relu du téléphone
  assert.deepEqual((await again.call('list')).map(({ info, state }) => [info.id, state.status]), [['bidule', 'ready']]);
  await again.call('uninstall', { id: 'bidule' });
  assert.deepEqual(await again.call('list'), []);
  // Abîmé : la copie d'avant reste.
  p.set({ online: true, catalogue: { apps: 'non' } });
  await assert.rejects(again.call('reload_catalogue'), /GitHub a répondu de travers/);
});

test('installer : télécharger, vérifier, installer, puis ouvrir et désinstaller', async () => {
  const { p, l, id } = await withBidule();
  const steps = new Set(l.states.filter((s) => s.id === id).map((s) => (s.status === 'working' ? (s.progress?.phase ?? 'préparation') : s.status)));
  assert.deepEqual([...steps], ['préparation', 'download', 'verify', 'install', 'ready']);
  const state = (await l.state(id))!;
  assert.deepEqual([state.installed?.version, state.installed?.bytes, state.updatable, state.latest?.bytes], ['1.0.0', 5000, false, 90_000_000]);
  assert.equal(state.latest?.page, 'https://github.com/exemple/bidule/releases/tag/v1.0.0');
  await assert.rejects(l.call('install', { id }), /est déjà installée/);
  await assert.rejects(l.call('remove', { id }), /désinstalle-la avant/);
  await assert.rejects(l.call('stop', { id }), /rien à arrêter/);
  await l.call('open', { id });
  assert.equal(p.calls.at(-1), `ouvrir ${APP}`);
  assert.equal((await l.state(id))?.status, 'ready', 'pas de « en cours » sur Android');
  await l.call('open_page', { id });
  assert.equal(p.calls.at(-1), 'navigateur https://github.com/exemple/bidule/releases');

  p.set({ answer: 'refuse' });
  await l.call('uninstall', { id });
  assert.deepEqual([(await l.state(id))?.status, (await l.state(id))?.problem], ['ready', undefined]);
  p.set({ answer: 'fait' });
  await l.call('uninstall', { id });
  assert.equal((await l.state(id))?.status, 'absent');
  await l.call('remove', { id });
  assert.equal(await l.state(id), undefined);
  assert.equal(p.received.size, 0);
});

test('annuler, puis refuser la question d’Android : comme avant, sans message', async () => {
  const p = phone();
  p.releases.set('exemple/bidule', bidule('v1.0.0', 1));
  const l = await open(p);
  const { info: { id } } = await l.call('add', { address: 'github.com/exemple/bidule' });
  for (const step of ['download', 'install'] as const) {
    let release = () => {};
    p.set({ hold: { step, end: new Promise((done) => (release = done)) } });
    await l.call('install', { id });
    await assert.rejects(l.call('install', { id }), /Une action est déjà en cours pour bidule/);
    await until(() => l.states.at(-1)?.progress?.phase === step, step);
    await l.call('cancel', { id });
    release();
    const state = await l.done(id);
    assert.deepEqual([state.status, state.problem], ['absent', undefined], step);
  }
  p.set({ hold: undefined, answer: 'refuse' });
  await l.call('install', { id });
  await until(() => p.calls.at(-1)?.startsWith('installer'));
  const state = await l.done(id);
  assert.deepEqual([state.status, state.problem], ['absent', undefined]);
  assert.equal(p.received.size, 0);
});

test('chaque refus a sa phrase', async () => {
  const p = phone();
  p.releases.set('exemple/bidule', bidule('v1.0.0', 1));
  const l = await open(p);
  const { info: { id } } = await l.call('add', { address: 'github.com/exemple/bidule' });
  const attempt = async () => {
    await l.call('install', { id });
    const latest = () => l.states.findLast((s) => s.id === id)?.problem; // d'autres applications parlent au même moment
    await until(latest, 'un problème');
    return latest()!.message;
  };
  p.set({ allowed: false });
  assert.match(await attempt(), /autorise Xenaris Launcher à installer des applications/);
  assert.equal(p.calls.at(-1), 'réglages');
  assert.equal(p.calls.some((c) => c.startsWith('télécharger')), false, 'rien n’est téléchargé sans ce droit');
  p.set({ allowed: true });
  for (const [answer, phrase] of [['signature', /Désinstalle-la puis réinstalle-la : ses données seront effacées/], ['place', /plus assez de place sur le téléphone/], ['incompatible', /ne marche pas sur ce téléphone/], ['bloque', /après l’avoir vérifiée/], ['echec', /n’a pas réussi/]] as const) {
    p.set({ answer });
    assert.match(await attempt(), phrase);
  }
  p.set({ answer: 'fait' });
  p.releases.set('exemple/bidule', { tag: 'v2', files: [{ name: 'bidule.apk', digest: null }] });
  assert.match(await attempt(), /ne donne pas l’empreinte/);
  p.releases.set('exemple/bidule', { tag: 'v3', files: [{ name: 'bidule.apk' }] });
  assert.match(await attempt(), /ne sait pas lire le fichier publié/);
  p.set({ online: false });
  assert.match(await attempt(), /GitHub est injoignable/);
});

test('une application pour un autre système, sans version, ou réservée aux invités', async () => {
  const p = phone();
  p.releases.set('exemple/ordinateur', { tag: 'v1', files: [{ name: 'app.AppImage' }, { name: 'app-debug.apk' }] });
  const l = await open(p);
  const { info, state } = await l.call('add', { address: 'github.com/exemple/ordinateur' });
  assert.equal(state.status, 'unavailable');
  await l.call('install', { id: info.id });
  const latest = () => l.states.findLast((s) => s.id === info.id)?.problem;
  await until(latest);
  assert.match(latest()!.message, /La version 1 de ordinateur n’est pas disponible sur ce système/);
  await assert.rejects(l.call('add', { address: 'github.com/exemple/prive' }), /^Error: Introuvable, ou réservée aux invités\. Connecte-toi avec GitHub dans les réglages\.$/);
  await assert.rejects(l.call('add', { address: 'github.com/exemple/ordinateur' }), /déjà dans la bibliothèque/);
  await assert.rejects(l.call('add', { address: 'bonjour' }), /pas reconnue/);
  await assert.rejects(l.call('install', { id: 'xensecure-serveur' }), /n’est pas disponible sur ce système/);
  await assert.rejects(l.call('remove', { id: 'xensecure' }), /fait partie du catalogue/);
  p.set({ online: false });
  const offline = await l.call('add', { address: 'github.com/exemple/plus-tard' });
  assert.match(offline.state.problem!.message, /GitHub est injoignable/);
});

test('Android dit la vérité : retirée ou mise à jour ailleurs', async () => {
  const { p, l, id } = await withBidule();
  p.install({ paquet: APP, code: 7, version: '1.7.0' });
  p.event('retour');
  await until(() => l.states.at(-1)?.installed?.version === '1.7.0');
  assert.equal(l.states.at(-1)?.updatable, false, 'plus récente que la dernière publiée');
  p.packages.delete(APP);
  p.event('retour');
  await until(() => l.states.at(-1)?.status === 'absent');
  await assert.rejects(l.call('open', { id }), /n’est pas installée/);
});

test('mise à jour seule : en silence, une fois par version, jamais sur une connexion payante', async () => {
  const { p, l, id } = await withBidule();
  p.releases.set('exemple/bidule', bidule('v1.1.0', 2));
  p.set({ metered: true });
  await l.call('refresh');
  assert.deepEqual([(await l.state(id))?.updatable, p.calls.filter((c) => c.startsWith('installer')).length], [true, 1]);
  p.set({ metered: false });
  await l.call('refresh');
  await until(() => l.states.at(-1)?.installed?.version === '1.1.0' && l.states.at(-1)?.status === 'ready');
  assert.equal(p.calls.findLast((c) => c.startsWith('installer')), `installer ${APP} v1.1.0 en silence`);

  // Android veut poser sa question : la mise à jour reste proposée, et n'est pas téléchargée à chaque recherche.
  p.releases.set('exemple/bidule', bidule('v1.2.0', 3));
  p.set({ answer: 'refuse' });
  for (let i = 0; i < 3; i++) {
    await l.call('refresh');
    const state = await l.done(id);
    assert.deepEqual([state.updatable, state.problem], [true, undefined]);
  }
  assert.equal(p.calls.filter((c) => c.includes('v1.2.0 en silence')).length, 1);
  p.set({ answer: 'fait' });
  await l.call('update', { id });
  await until(() => l.states.at(-1)?.installed?.version === '1.2.0' && l.states.at(-1)?.status === 'ready');

  // Réglage coupé : proposée, jamais posée seule.
  p.releases.set('exemple/bidule', bidule('v1.3.0', 4));
  assert.equal((await l.call('save_settings', { autoUpdate: false })).autoUpdate, false);
  await l.call('refresh');
  await calm(p);
  assert.equal((await l.state(id))?.installed?.version, '1.2.0');
  assert.equal((await (await open(p)).call('settings')).autoUpdate, false, 'retenu');
});

test('avant Android 12, une mise à jour attend qu’on la demande', async () => {
  const { p, l, id } = await withBidule({ android: 30 });
  p.releases.set('exemple/bidule', bidule('v1.1.0', 2));
  await l.call('refresh');
  await calm(p);
  const state = (await l.state(id))!;
  assert.deepEqual([state.updatable, state.installed?.version, state.problem], [true, '1.0.0', undefined]);
});

test('une version au nom de paquet différent, ou plus ancienne, ne remplace rien', async () => {
  const { p, l, id } = await withBidule();
  await l.call('save_settings', { autoUpdate: false });
  p.releases.set('exemple/bidule', bidule('v2.0.0', 9, { paquet: 'fr.exemple.autre' }));
  await l.call('update', { id });
  await until(() => l.states.at(-1)?.problem);
  assert.match(l.states.at(-1)!.problem!.message, /une autre application pour Android/);
  p.releases.set('exemple/bidule', bidule('v0.9.0', 0));
  await l.call('update', { id });
  await until(() => /plus récente/.test(l.states.at(-1)?.problem?.message ?? ''));
  assert.equal(p.received.size, 0);
  assert.equal((await l.state(id))?.installed?.version, '1.0.0');
});

test('la question d’Android quittée sans réponse n’est pas attendue pour toujours', async () => {
  const { p, l, id } = await withBidule();
  p.set({ hold: { step: 'uninstall', end: Promise.resolve() } });
  mock.timers.enable({ apis: ['setTimeout'] });
  const end = l.call('uninstall', { id });
  for (let i = 0; i < 20; i++) await Promise.resolve();
  p.event('retour');
  mock.timers.tick(5000);
  mock.timers.reset();
  await end;
  assert.deepEqual([(await l.state(id))?.status, (await l.state(id))?.problem], ['ready', undefined]);
});

test('le launcher se remplace quand il n’est plus à l’écran, une seule fois par version', async () => {
  const self = (tag: string) => ({ tag, files: [{ name: 'xenaris-launcher-android.apk', apk: { paquet: 'fr.xenaris.launcher', code: 2, version: tag } }] });
  const p = phone();
  p.releases.set(DEPOT, self('v1.1.0'));
  await open(p);
  await until(() => p.received.size === 1);
  assert.equal(p.calls.some((c) => c.startsWith('installer')), false, 'jamais sous les yeux de quelqu’un');
  p.set({ answer: 'echec' });
  p.event('depart');
  assert.equal(p.calls.at(-1), 'installer fr.xenaris.launcher v1.1.0 en silence');
  p.event('depart');
  await open(p); // même version : plus essayée
  await calm(p);
  assert.equal(p.calls.filter((c) => c === `télécharger ${DEPOT}`).length, 1);

  // Avant Android 12, il faut demander : une fois, à l'ouverture. Et jamais vers une version plus ancienne.
  for (const [tag, times] of [['v1.2.0', 1], ['v0.9.0', 0]] as const) {
    stored.clear();
    const old = phone({ android: 30 });
    old.set({ answer: 'refuse' });
    old.releases.set(DEPOT, self(tag));
    await open(old);
    await calm(old);
    await open(old);
    await calm(old);
    assert.equal(old.calls.filter((c) => c === `installer fr.xenaris.launcher ${tag}`).length, times, tag);
  }
});

test('au retour, on ne cherche qu’une fois par demi-heure ; hors ligne, on réessaie', async () => {
  const p = phone();
  p.set({ online: false });
  await open(p);
  await calm(p);
  const asked = () => p.calls.filter((c) => c.endsWith('/contents/catalogue.json')).length;
  assert.equal(asked(), 1);
  p.set({ online: true });
  for (let i = 0; i < 3; i++) {
    p.event('retour');
    await calm(p);
  }
  assert.equal(asked(), 2);
});

test('un jeton collé : gardé s’il est bon, oublié si GitHub le refuse', async () => {
  const p = phone();
  const l = await open(p);
  assert.deepEqual(await l.call('connect'), { page: 'settings/tokens/new?scopes=repo,workflow&description=Xenaris%20Launcher' });
  assert.deepEqual((await l.call('save_token', { token: ' bon ' })).account, { login: 'gabin', admin: true });
  assert.ok(l.events.includes('compte'));
  await assert.rejects(l.call('save_token', { token: 'mauvais' }), /GitHub n’accepte pas ce jeton/);
  assert.equal(p.token(), '');
  await assert.rejects(l.call('save_token', { token: 'pas un jeton' }), /Ce n’est pas un jeton GitHub/);
  await l.call('save_token', { token: 'bon' });
  assert.equal((await l.call('save_token', { token: '' })).account, undefined);
  p.set({ online: false });
  await assert.rejects(l.call('save_token', { token: 'bon' }), /GitHub est injoignable/);
  assert.equal(p.token(), 'bon', 'gardé : il servira à la prochaine recherche');
  assert.equal([...stored.values()].some((value) => value.includes('bon"')), false, 'jamais dans la page');
});

const CODE = { connexion: 'Iv1.public', apps: [] };

test('connexion par code : lente, coupée, puis faite', async () => {
  const p = phone({ catalogue: CODE });
  const l = await open(p);
  await l.call('reload_catalogue');
  await calm(p);
  mock.timers.enable({ apis: ['setTimeout', 'Date'] });
  const step = async (ms: number) => {
    for (let i = 0; i < 40; i++) {
      await Promise.resolve();
      mock.timers.tick(0);
    }
    mock.timers.tick(ms);
    for (let i = 0; i < 40; i++) {
      await Promise.resolve();
      mock.timers.tick(0);
    }
  };
  const polls = () => p.calls.filter((c) => c.endsWith('device_code')).length;
  p.codeReplies.push({ error: 'slow_down' }, { error: 'authorization_pending' }, {});
  const asked = l.call('connect');
  await step(0);
  assert.deepEqual(await asked, { code: 'ABCD-1234', page: 'login/device' });
  await step(5000);
  assert.equal(polls(), 1);
  await step(5000);
  assert.equal(polls(), 1, 'GitHub a demandé d’aller moins vite');
  await step(5000);
  assert.equal(polls(), 2);
  p.set({ online: false });
  await step(10_000);
  p.set({ online: true });
  await step(10_000);
  mock.timers.reset();
  await until(() => l.events.includes('compte'));
  assert.deepEqual((await l.call('settings')).account, { login: 'gabin', admin: true });
});

test('connexion par code : refusée, expirée, ou remplacée par un jeton', async () => {
  for (const [reply, phrase] of [['access_denied', 'compte Tu as refusé la connexion sur GitHub.'], ['expired_token', 'compte Le code a expiré. Recommence pour en avoir un nouveau.'], ['autre', 'compte GitHub a refusé la connexion. Réessaie.']] as const) {
    stored.clear();
    const p = phone({ catalogue: CODE });
    const quick = p.natif.connexion;
    p.natif.connexion = async (request) => ({ ...(await quick(request)), ...(request.chemin === 'login/device/code' && { interval: '0.001' }) });
    p.codeReplies.push({ error: reply });
    const l = await open(p);
    await l.call('reload_catalogue');
    await l.call('connect');
    await until(() => l.events.includes(phrase), phrase);
  }
});

test('le jeton d’un code se renouvelle tout seul, une fois pour tout le monde', async () => {
  const p = phone({ catalogue: { ...CODE, apps: embedded.apps }, token: 'bon' });
  p.releases.set('XenarisSaaS/XenSecure', bidule('v1.0.0', 1));
  const l = await open(p);
  await l.call('refresh');
  p.set({ token: 'périmé', refresh: 'suite' });
  assert.deepEqual(await Promise.all([1, 2].map(() => l.call('github', { method: 'GET', path: 'repos/a/b' }))), [{ status: 200, body: null }, { status: 200, body: null }]);
  assert.equal(p.calls.filter((c) => c.endsWith('refresh_token')).length, 1);
  // GitHub en panne pendant le renouvellement : toujours connecté.
  p.set({ token: 'périmé' });
  const quick = p.natif.connexion;
  p.natif.connexion = async () => ({ error: 'code 503' });
  await assert.rejects(l.call('github', { method: 'GET', path: 'repos/a/b' }), /GitHub a répondu de travers/);
  assert.ok((await l.call('settings')).account && p.natif.connecte());
  p.natif.connexion = quick;
  // Plus rien pour le renouveler : déconnecté, et dit.
  p.set({ token: 'périmé', refresh: '' });
  await assert.rejects(l.call('github', { method: 'GET', path: 'repos/a/b' }), /GitHub t’a déconnecté/);
  await l.call('refresh');
  assert.equal((await l.call('settings')).account, undefined);
  assert.equal((await l.call('list')).find(({ info }) => info.id === 'xensecure')!.state.latest?.version, '1.0.0', 'ce qui est public reste lisible');
});

test('administration : la réponse de GitHub telle quelle, et rien hors des limites', async () => {
  const p = phone({ token: 'bon' });
  const l = await open(p);
  assert.deepEqual(await l.call('github', { method: 'PUT', path: 'repos/a/b/contents/x', body: {} }), { status: 409, body: { message: 'conflit' } });
  await assert.rejects(l.call('github', { method: 'DELETE' as 'GET', path: 'repos/a/b' }), /GitHub a répondu de travers/);
  await l.call('open_github', { path: 'xenaris/launcher/settings/secrets/actions/new?a=b' });
  assert.equal(p.calls.at(-1), 'navigateur https://github.com/xenaris/launcher/settings/secrets/actions/new?a=b');
  for (const path of ['/ailleurs', '//pirate.example', 'a b', 'a"b', 'a\nb']) await assert.rejects(l.call('open_github', { path }), /pas reconnue/, path);
});

test('les refus de GitHub', () => {
  const refusal = (status: number, entetes = {}, connected = false) => refusalOf({ status, entetes, corps: '' }, connected, 1_000_000);
  assert.equal(refusal(403, { 'retry-after': '61' }).message, 'GitHub limite le nombre de demandes. Réessaie dans 2 min, ou connecte-toi avec GitHub dans les réglages.');
  assert.match(refusal(403, { 'x-ratelimit-remaining': '0', 'x-ratelimit-reset': '1600' }).message, /Réessaie dans 10 min/);
  assert.equal(refusal(403, { 'x-ratelimit-remaining': '12', 'x-ratelimit-reset': '1600' }).about, 'access');
  assert.equal(refusal(404, {}, true).message, 'Introuvable, ou ton compte GitHub n’y est pas invité. Demande à son auteur.');
  assert.equal(refusal(401).about, 'token');
  assert.equal(refusal(500).detail, 'code 500');
});
