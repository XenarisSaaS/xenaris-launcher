import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { coquille, Panne } from './natif.ts';

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
const java = (name: string) => read(`../../../android/src/fr/xenaris/launcher/${name}.java`);
const all = (text: string, pattern: RegExp) => new Set([...text.matchAll(pattern)].map((match) => match[1]!));

test('natif.ts et la coquille Java ont les mêmes noms', () => {
  const twin = read('./natif.ts');
  const type = (name: string) => all(new RegExp(`export type ${name} = ([^;]+);`).exec(twin)![1]!, /'([^']+)'/g);
  assert.deepEqual(all(java('Pont'), /case "(\w+)" ->/g), all(twin, /(?:ask|send)\('(\w+)'/g));
  const codes = new Set(['Pont', 'Reseau', 'CoffreAndroid', 'Panne'].flatMap((name) => [...all(java(name), /(?:new Panne\(|rater\(numero, )"(\w+)"/g)]));
  assert.deepEqual([...codes].toSorted(), [...type('Code')].toSorted());
  const issues = new Set([...all(java('Regles'), /"(\w+)"(?:;| :)/g), 'refuse', 'demande']);
  assert.deepEqual([...issues].toSorted(), [...type('Issue')].toSorted());
});

test('le pont : réponses par numéro, avancement, pannes, annulation', async () => {
  const page = new EventTarget();
  const sent: [number, string, string][] = [];
  const stopped: number[] = [];
  const shell = { infos: () => '{"depot":"a/b","version":"1.0.0"}', connecte: () => true, connexionLimitee: () => false, appeler: (...call: [number, string, string]) => void sent.push(call), annuler: (id: number) => void stopped.push(id) };
  Object.assign(globalThis, { window: Object.assign(page, { XenarisAndroid: shell }) });
  const natif = coquille();
  const answer = (detail: object) => page.dispatchEvent(new CustomEvent('xenaris-android', { detail }));
  assert.deepEqual([natif.depot, natif.version, natif.connecte()], ['a/b', '1.0.0', true]);

  const [first, second] = [natif.paquets({ noms: ['x'] }), natif.lire({ chemin: 'user' })];
  assert.deepEqual(sent, [[1, 'paquets', '{"noms":["x"]}'], [2, 'lire', '{"chemin":"user"}']]);
  answer({ numero: 2, panne: 'reseau', detail: 'coupé' });
  answer({ numero: 1, valeur: [] });
  assert.deepEqual(await first, []);
  await assert.rejects(second, (reason) => reason instanceof Panne && reason.code === 'reseau' && reason.message === 'coupé');

  const stop = new AbortController();
  const steps: number[] = [];
  const file = natif.telecharger({ depot: 'a/b', fichier: 1, octets: 9, empreinte: '' }, (bytes) => void steps.push(bytes), stop.signal);
  answer({ numero: 3, avance: 4 });
  stop.abort();
  answer({ numero: 3, panne: 'annule', detail: '' });
  await assert.rejects(file, Panne);
  assert.deepEqual([steps, stopped], [[4], [3]]);
  await assert.rejects(natif.installer({ recu: 1, silencieux: false }, stop.signal), Panne);
  assert.equal(sent.length, 3, 'déjà annulée : rien ne part');

  const events: string[] = [];
  natif.ecouter((event) => void events.push(event));
  answer({ evenement: 'depart' });
  assert.deepEqual(events, ['depart']);
});
