import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { App, AppInfo, AppState } from '../contrat.ts';
import { emptyLibrary, quietFrom, reduce, sortApps, type Library, type LibraryEvent } from './library.ts';

const at = (version: string) => ({ version, at: '2026-12-01T10:00:00Z', bytes: 1 });
const app = (id: string, state: Partial<AppState> = {}, info: Partial<AppInfo> = {}): App => ({
  info: { id, name: id, tagline: '', description: '', kind: 'release', added: false, ...info },
  state: { id, status: 'absent', updatable: false, ...state },
});
const play = (events: LibraryEvent[], from: Library = emptyLibrary()) => events.reduce(reduce, from);
const state = (id: string, patch: Partial<AppState>, when = 0): LibraryEvent => ({ type: 'state', at: when, state: app(id, patch).state });
const download = (id: string, done: number, when: number) => state(id, { status: 'working', progress: { phase: 'download', done, total: 100_000 } }, when);
const find = (library: Library, id: string) => library.apps!.find((a) => a.info.id === id)!;

test('un état arrivé pendant la lecture de la liste l’emporte sur la réponse, plus ancienne', () => {
  const library = play([{ type: 'asked-list' }, state('a', { status: 'running' }), { type: 'listed', apps: [app('a'), app('b')] }]);
  assert.equal(find(library, 'a').state.status, 'running');
  assert.equal(find(library, 'b').state.status, 'absent');
  // La liste suivante repart de zéro.
  assert.equal(find(play([{ type: 'asked-list' }, { type: 'listed', apps: [app('a')] }], library), 'a').state.status, 'absent');
});

test('un état ne touche que son application ; une inconnue est gardée pour la liste suivante', () => {
  const library = play([{ type: 'listed', apps: [app('a'), app('b')] }]);
  const next = reduce(library, state('a', { status: 'ready' }));
  assert.equal(find(next, 'b'), find(library, 'b'));
  assert.equal(reduce(library, state('z', { status: 'ready' })).apps, library.apps);
});

test('le geste envoyé disparaît à la première nouvelle, sauf annuler et arrêter, qui attendent leur effet', () => {
  const library = play([{ type: 'listed', apps: [app('a')] }, { type: 'sent', id: 'a', gesture: 'install' }]);
  assert.equal(library.sent.a, 'install');
  const started = reduce(library, download('a', 10, 0));
  assert.equal(started.sent.a, undefined);
  const cancelling = play([{ type: 'sent', id: 'a', gesture: 'cancel' }, download('a', 20, 100)], started);
  assert.equal(cancelling.sent.a, 'cancel');
  assert.equal(reduce(cancelling, state('a', { status: 'absent' })).sent.a, undefined);
  // La fin d'une commande n'efface pas le geste suivant.
  assert.equal(reduce(cancelling, { type: 'settled', id: 'a', gesture: 'install' }).sent.a, 'cancel');
});

test('ouvrir et désinstaller gardent leur nom jusqu’au bout, malgré les états intermédiaires', () => {
  const library = play([{ type: 'listed', apps: [app('a', { status: 'ready', installed: at('1.0') })] }, { type: 'sent', id: 'a', gesture: 'open' }]);
  // La coquille efface d'abord l'ancien problème, l'application n'est pas encore ouverte.
  assert.equal(reduce(library, state('a', { status: 'ready', installed: at('1.0') })).sent.a, 'open');
  assert.equal(reduce(library, state('a', { status: 'working', installed: at('1.0') })).sent.a, 'open');
  assert.equal(reduce(library, state('a', { status: 'running', installed: at('1.0') })).sent.a, undefined);
  assert.equal(reduce(library, state('a', { status: 'ready', problem: { message: 'Raté.' } })).sent.a, undefined);
  const removing = play([{ type: 'sent', id: 'a', gesture: 'uninstall' }, state('a', { status: 'working', installed: at('1.0') }), state('a', { status: 'working' })], library);
  assert.equal(removing.sent.a, 'uninstall');
  assert.equal(reduce(removing, state('a', { status: 'absent' })).sent.a, undefined);
});

test('annuler répond tout de suite, mais se voit jusqu’à l’arrêt du travail', () => {
  const library = play([{ type: 'listed', apps: [app('a')] }, download('a', 10, 0), { type: 'sent', id: 'a', gesture: 'cancel' }, { type: 'settled', id: 'a', gesture: 'cancel' }]);
  assert.equal(library.sent.a, 'cancel');
  assert.equal(reduce(library, state('a', { status: 'absent' })).sent.a, undefined);
});

test('un retour à la version d’avant n’est pas une mise à jour faite toute seule', () => {
  const library = play([
    { type: 'listed', apps: [app('a', { status: 'ready', installed: at('1.1') })] },
    state('a', { status: 'ready', installed: at('1.0'), updatable: true, problem: { message: 'La version 1.1 s’est arrêtée aussitôt.' } }),
  ]);
  assert.equal(quietFrom(library, find(library, 'a')), undefined);
});

test('une version refusée ne compte pas comme une mise à jour, et ne coupe pas court aux gestes', () => {
  const back = { installed: at('1.0'), latest: { ...at('1.1'), notes: '', page: '' }, problem: { message: 'La version 1.1 n’a pas démarré.' } };
  const library = play([{ type: 'listed', apps: [app('a', { status: 'ready', installed: at('1.1') })] }, state('a', { ...back, status: 'running' }), { type: 'sent', id: 'a', gesture: 'stop' }]);
  assert.equal(quietFrom(library, find(library, 'a')), undefined);
  assert.equal(reduce(library, state('a', { ...back, status: 'running' })).sent.a, 'stop');
  assert.equal(reduce(library, state('a', { ...back, status: 'ready' })).sent.a, undefined);
  assert.equal(reduce(library, state('a', { ...back, status: 'running', problem: { message: 'Docker ne répond pas.' } })).sent.a, undefined);
});

test('un refus s’affiche sur l’application, sans écraser ce que le launcher a déjà dit', () => {
  const library = play([{ type: 'listed', apps: [app('a'), app('b', { problem: { message: 'Docker ne répond pas.', detail: 'code 1' } })] }]);
  assert.equal(find(reduce(library, { type: 'refused', id: 'a', message: 'Plus de place.' }), 'a').state.problem?.message, 'Plus de place.');
  assert.equal(find(reduce(library, { type: 'refused', id: 'b', message: 'Raté.' }), 'b').state.problem?.detail, 'code 1');
});

test('vitesse : mesurée sur une demi-seconde, lissée, oubliée à la fin', () => {
  const library = play([{ type: 'listed', apps: [app('a')] }, download('a', 0, 0), download('a', 500, 100)]);
  assert.equal(library.pace.a?.speed, undefined);
  const measured = reduce(library, download('a', 5000, 500));
  assert.equal(measured.pace.a?.speed, 10_000);
  assert.equal(Math.round(reduce(measured, download('a', 15_000, 1000)).pace.a!.speed!), 13_000);
  assert.equal(reduce(measured, state('a', { status: 'ready' })).pace.a, undefined);
});

test('une mise à jour que personne n’a demandée se dit, jusqu’à ce qu’elle soit vue', () => {
  const library = play([{ type: 'listed', apps: [app('a', { status: 'ready', installed: at('1.0') })] }]);
  assert.equal(quietFrom(library, find(library, 'a')), undefined);
  const updated = reduce(library, state('a', { status: 'ready', installed: at('1.1') }));
  assert.equal(quietFrom(updated, find(updated, 'a')), '1.0');
  const read = reduce(updated, { type: 'read', id: 'a' });
  assert.equal(quietFrom(read, find(read, 'a')), undefined);
});

test('faite launcher fermé, elle se voit aussi : la version connue vient de la dernière visite', () => {
  const library = play([{ type: 'listed', apps: [app('a', { status: 'ready', installed: at('1.1') })] }], emptyLibrary({ a: '1.0' }));
  assert.equal(quietFrom(library, find(library, 'a')), '1.0');
});

test('une mise à jour demandée d’un clic ne s’annonce pas, une réinstallation non plus', () => {
  const library = play([
    { type: 'listed', apps: [app('a', { status: 'ready', installed: at('1.0'), updatable: true })] },
    { type: 'sent', id: 'a', gesture: 'update' },
    state('a', { status: 'working', installed: at('1.0') }),
    state('a', { status: 'ready', installed: at('1.1') }),
  ]);
  assert.equal(quietFrom(library, find(library, 'a')), undefined);
  const again = play([state('a', { status: 'absent' }), state('a', { status: 'ready', installed: at('1.2') })], library);
  assert.equal(quietFrom(again, find(again, 'a')), undefined);
});

test('lecteur d’écran : les étapes et les quarts, pas chaque pour cent', () => {
  let library = play([{ type: 'listed', apps: [app('Essai')] }]);
  const heard: string[] = [];
  const hear = (event: LibraryEvent) => {
    const next = reduce(library, event);
    if (next.said !== library.said) heard.push(next.said);
    library = next;
  };
  for (let done = 0; done <= 100_000; done += 1000) hear(download('Essai', done, done));
  hear(state('Essai', { status: 'working', progress: { phase: 'verify', done: 0 } }));
  hear(state('Essai', { status: 'working', progress: { phase: 'install', done: 0 } }));
  hear(state('Essai', { status: 'working', progress: { phase: 'install', done: 0 }, installed: at('1.0') }));
  hear(state('Essai', { status: 'ready', installed: at('1.0') }));
  hear(state('Essai', { status: 'running', installed: at('1.0') }));
  hear(state('Essai', { status: 'ready', installed: at('1.0'), problem: { message: 'S’est fermée toute seule.' } }));
  hear(state('Essai', { status: 'working', installed: at('1.0') }));
  hear(state('Essai', { status: 'working' }));
  hear(state('Essai', { status: 'absent' }));
  hear(download('Essai', 0, 0));
  hear({ type: 'sent', id: 'Essai', gesture: 'cancel' });
  hear(state('Essai', { status: 'absent' }));
  assert.deepEqual(heard, [
    'Essai : téléchargement en cours',
    'Essai : 25 %',
    'Essai : 50 %',
    'Essai : 75 %',
    'Essai : vérification',
    'Essai : installation',
    'Essai : installation terminée',
    'Essai : en cours',
    'Essai : S’est fermée toute seule.',
    'Essai : désinstallée',
    'Essai : téléchargement en cours',
    'Essai : annulé',
  ]);
});

test('tri : prêtes, à installer, puis indisponibles ; par nom, et stable pendant une mise à jour', () => {
  const apps = [
    app('Zèbre', { status: 'absent' }),
    app('Lune', { status: 'unavailable' }),
    app('Site', { status: 'ready' }, { kind: 'web' }),
    app('Appli 10', { status: 'working', installed: at('1') }),
    app('Appli 2', { status: 'running', installed: at('1') }),
    app('Écho', { status: 'absent' }),
  ];
  assert.deepEqual(
    sortApps(apps).map((a) => a.info.name),
    ['Appli 2', 'Appli 10', 'Site', 'Écho', 'Zèbre', 'Lune'],
  );
});
