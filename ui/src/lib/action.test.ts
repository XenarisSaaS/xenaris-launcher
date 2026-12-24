import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { App, AppInfo, AppState } from '../contrat.ts';
import { canRemove, canUninstall, cardNote, diskSize, hint, inkOf, justInstalled, mainButton, progressOf, sideButton, statusLine } from './action.ts';

const plain = (text: string) => text.replaceAll(/[\u00a0\u202f]/g, ' ');
const installed = { version: '1.4.0', at: '2026-12-01T10:00:00Z', bytes: 214_000_000 };
const latest = { version: 'v1.5.0', at: '2026-12-20T10:00:00Z', bytes: 90_000_000, notes: '', page: '' };
const app = (state: Partial<AppState>, info: Partial<AppInfo> = {}): App => ({
  info: { id: 'essai', name: 'Essai', tagline: '', description: '', kind: 'release', added: false, ...info },
  state: { id: 'essai', status: 'absent', updatable: false, ...state },
});
const working = (phase: 'download' | 'verify' | 'install', done = 38_000_000, total: number | undefined = 90_000_000) => app({ status: 'working', progress: { phase, done, total }, latest });

test('le bouton suit l’état, d’Installer à Mettre à jour', () => {
  assert.deepEqual(mainButton(app({})), { label: 'Installer', gesture: 'install' });
  assert.deepEqual(mainButton(working('download')), { label: 'Téléchargement' });
  assert.deepEqual(mainButton(working('verify')), { label: 'Vérification' });
  assert.deepEqual(mainButton(working('install')), { label: 'Installation' });
  assert.deepEqual(mainButton(app({ status: 'ready', installed })), { label: 'Ouvrir', gesture: 'open' });
  assert.deepEqual(mainButton(app({ status: 'running', installed })), { label: 'En cours' });
  assert.deepEqual(mainButton(app({ status: 'ready', installed, updatable: true })), { label: 'Mettre à jour', gesture: 'update' });
  assert.deepEqual(mainButton(app({ status: 'unavailable' })), { label: 'Voir les versions', gesture: 'open_page' });
});

test('jamais de mise à jour proposée pendant que l’application tourne', () => {
  assert.equal(mainButton(app({ status: 'running', installed, latest, updatable: true })).gesture, undefined);
});

test('un site s’ouvre toujours, un serveur allumé aussi', () => {
  assert.equal(mainButton(app({ status: 'absent' }, { kind: 'web' })).gesture, 'open');
  assert.equal(mainButton(app({ status: 'running' }, { kind: 'docker' })).gesture, 'open');
});

test('un serveur se met à jour sans qu’on l’arrête', () => {
  const server = app({ status: 'running', installed, latest, updatable: true }, { kind: 'docker' });
  assert.deepEqual(mainButton(server), { label: 'Mettre à jour', gesture: 'update' });
  assert.equal(sideButton(server)?.gesture, 'stop');
  for (const autoUpdate of [true, false]) assert.equal(hint(server, { settings: { autoUpdate } }), 'Version 1.5.0. Coupure de quelques secondes, tes données restent.');
});

test('version refusée : l’explication reste, l’application marche', () => {
  const back = { installed, latest, problem: { message: 'La version 1.5.0 n’a pas démarré.' } };
  assert.equal(statusLine(app({ ...back, status: 'ready' })).text, 'Installée');
  assert.equal(statusLine(app({ ...back, status: 'running' }, { kind: 'docker' })).tone, 'good');
  // Le serveur n'est pas revenu non plus.
  assert.equal(statusLine(app({ ...back, status: 'ready' }, { kind: 'docker' })).tone, 'critical');
  assert.equal(hint(app({ ...back, status: 'ready' })), 'Version 1.4.0. La 1.5.0 n’a pas démarré ici.');
});

test('le bouton répond dès le clic, avant la première nouvelle du launcher', () => {
  assert.deepEqual(mainButton(app({}), 'install'), { label: 'Préparation' });
  assert.deepEqual(mainButton(working('download'), 'cancel'), { label: 'Annulation' });
  // Ouvrir la page des versions ne change rien à l'application : son bouton reste là.
  assert.equal(mainButton(app({ status: 'ready', installed }), 'open_page').label, 'Ouvrir');
});

test('à côté : annuler ce qui avance, arrêter ce qui tourne, sinon rien', () => {
  assert.equal(sideButton(working('download'))?.gesture, 'cancel');
  assert.equal(sideButton(app({ status: 'running' }))?.gesture, 'stop');
  assert.equal(sideButton(app({ status: 'ready' })), undefined);
  assert.equal(sideButton(app({ status: 'working', installed }), 'uninstall'), undefined);
  assert.equal(sideButton(working('download'), 'cancel'), undefined);
});

test('avancement et encre de l’affiche', () => {
  assert.equal(progressOf(working('download').state), 42);
  assert.equal(progressOf(working('verify').state), undefined);
  assert.equal(progressOf(app({ status: 'working', progress: { phase: 'download', done: 5 } }).state), undefined);
  assert.equal(inkOf(app({})), 0);
  assert.equal(inkOf(working('download')), 42);
  assert.equal(inkOf(working('install')), 100);
  assert.equal(inkOf(app({ status: 'ready', installed })), 100);
  const updating = working('download');
  updating.state.installed = installed;
  assert.equal(inkOf(updating), 100);
});

test('l’état en deux mots', () => {
  assert.equal(plain(statusLine(working('download')).text), 'Téléchargement 42 %');
  assert.deepEqual(statusLine(app({ status: 'running' })), { text: 'En cours', tone: 'good' });
  assert.deepEqual(statusLine(app({ status: 'ready', updatable: true })), { text: 'Mise à jour prête', tone: 'ink' });
  assert.deepEqual(statusLine(app({ status: 'ready', problem: { message: 'Raté.' } })), { text: 'À régler', tone: 'critical' });
  assert.equal(statusLine(app({ status: 'ready' }), { quiet: true }).text, 'Mise à jour faite');
  // Le même mot que le bouton, entre le clic et son effet.
  assert.equal(statusLine(app({ status: 'working' }), { sent: 'open' }).text, 'Ouverture');
  assert.equal(statusLine(working('download'), { sent: 'cancel' }).text, 'Annulation');
});

test('sur une carte : la taille avant, la version après, l’état quand il compte', () => {
  assert.equal(plain(cardNote(app({ latest })).text), '90 Mo');
  assert.equal(cardNote(app({})).text, '');
  assert.equal(plain(cardNote(working('download')).text), '38 Mo sur 90');
  assert.equal(cardNote(working('verify')).text, '');
  assert.equal(cardNote(app({ status: 'ready', installed, latest })).text, 'Version 1.4.0');
  assert.equal(cardNote(app({ status: 'ready', installed, latest, updatable: true })).text, 'Version 1.5.0');
  assert.equal(cardNote(app({ status: 'running', installed })).tone, 'good');
  assert.equal(cardNote(app({ status: 'ready', installed, problem: { message: 'Raté.' } })).text, 'À régler');
});

test('la ligne sous le bouton', () => {
  assert.equal(plain(hint(app({ latest }))), '90 Mo à télécharger');
  assert.match(hint(app({ latest }), { offline: true }), /hors ligne/);
  assert.equal(plain(hint(working('download'), { speed: 4_000_000 })), '4 Mo/s, encore 15 s');
  assert.equal(hint(working('download')), '');
  assert.equal(plain(hint(app({ status: 'ready', installed, latest, updatable: true }))), 'Version 1.5.0, 90 Mo à télécharger');
  assert.match(hint(app({ status: 'running', installed, latest, updatable: true }), { settings: { autoUpdate: true } }), /s’installera quand/);
  assert.match(hint(app({ status: 'running', installed, latest, updatable: true }), { settings: { autoUpdate: false } }), /^Arrête-la/);
  assert.equal(hint(app({ status: 'ready', installed: { ...installed, version: '1.5.0' } }), { quietFrom: 'v1.4.0' }), 'Mise à jour toute seule, de la 1.4.0 à la 1.5.0.');
});

test('un serveur Docker n’affiche jamais la taille de son compose.yaml', () => {
  const server = { kind: 'docker', url: 'http://localhost:3000' } as const;
  const small = { ...latest, bytes: 3000 };
  assert.equal(cardNote(app({ latest: small }, server)).text, '');
  assert.equal(hint(app({ latest: small }, server)), 'Tourne sur cet ordinateur, avec Docker.');
  assert.equal(hint(app({ status: 'ready', installed, latest: small, updatable: true }, server)), 'Version 1.5.0');
  assert.match(hint(app({ status: 'working', progress: { phase: 'install', done: 0 } }, server)), /quelques minutes/);
  assert.match(hint(app({ status: 'working', installed, progress: { phase: 'install', done: 0 } }, server)), /quelques secondes/);
  assert.equal(diskSize(app({ status: 'ready', installed }, server)), undefined);
  assert.equal(diskSize(app({ status: 'ready', installed })), installed.bytes);
});

test('désinstaller et retirer', () => {
  assert.equal(canUninstall(app({ status: 'ready', installed })), true);
  assert.equal(canUninstall(app({ status: 'absent' })), false);
  assert.equal(canUninstall(app({ status: 'working', installed })), false);
  assert.equal(canRemove(app({}, { added: true })), true);
  assert.equal(canRemove(app({}, { added: false })), false);
  assert.equal(canRemove(app({ status: 'ready', installed }, { added: true })), false);
  assert.equal(canRemove(app({ status: 'ready' }, { added: true, kind: 'web' })), true);
});

test('la fin d’installation n’est fêtée que si elle a réussi sous nos yeux', () => {
  const during = app({ status: 'working', installed, progress: { phase: 'install', done: 0 } }).state;
  assert.equal(justInstalled(during, app({ status: 'ready', installed }).state), true);
  assert.equal(justInstalled(during, app({ status: 'running', installed }).state), true);
  // Annulée : retour à « pas installée ». Ratée : un problème à régler.
  assert.equal(justInstalled(app({ status: 'working' }).state, app({ status: 'absent' }).state), false);
  assert.equal(justInstalled(during, app({ status: 'ready', installed, problem: { message: 'Raté' } as AppState['problem'] }).state), false);
  // Déjà installée à l'arrivée sur la page : rien ne vient de se passer.
  assert.equal(justInstalled(app({ status: 'ready', installed }).state, app({ status: 'ready', installed }).state), false);
});
