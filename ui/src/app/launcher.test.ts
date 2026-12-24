import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { App, AppState } from '../contrat.ts';
import type { Bridge } from '../pont.ts';
import { createLauncher } from './launcher.ts';

// Hors d'un navigateur : pas de stockage, la bibliothèque s'en passe.
Object.assign(globalThis, { localStorage: { getItem: () => null, setItem: () => {} } });

const state = (more: Partial<AppState> = {}): AppState => ({ id: 'a', status: 'absent', updatable: false, ...more });
const latest = { version: '1.0.0', at: '', notes: '', page: '' };

/** Un faux launcher : la recherche réussit ou non, et les états arrivent quand le test le décide. */
async function world() {
  const calls: { offline: boolean; hear: (state: AppState) => void } = { offline: true, hear: () => {} };
  const app: App = { info: { id: 'a', name: 'A', tagline: '', description: '', kind: 'release', repo: 'a/a', added: false }, state: state() };
  const bridge = {
    call: async (command: string) => {
      if (command === 'refresh' && calls.offline) throw new Error('GitHub est injoignable. Vérifie ta connexion à Internet, puis réessaie.');
      return command === 'list' ? [app] : undefined;
    },
    listen: async (on: { state: (state: AppState) => void }) => void (calls.hear = on.state),
  } as unknown as Bridge;
  const launcher = createLauncher(bridge);
  await launcher.load();
  return { launcher, calls };
}

test('la phrase d’une recherche ratée s’en va dès qu’une recherche réussit, même faite toute seule', async () => {
  const { launcher, calls } = await world();
  await launcher.refresh();
  assert.deepEqual(launcher.snapshot().refresh, { error: 'GitHub est injoignable. Vérifie ta connexion à Internet, puis réessaie.' });

  // Ce qui ne dit rien de GitHub la laisse : une installation qui commence, puis rate.
  calls.hear(state({ status: 'working', latest }));
  calls.hear(state({ latest, problem: { message: 'GitHub est injoignable.' } }));
  calls.hear(state());
  assert.equal(typeof launcher.snapshot().refresh, 'object');

  // La recherche du launcher, toute seule, réussit : une version lue, sans problème.
  calls.hear(state({ latest }));
  assert.equal(launcher.snapshot().refresh, undefined);

  // Demandée d'un clic, elle se dit comme avant.
  calls.offline = false;
  await launcher.refresh();
  assert.equal(launcher.snapshot().refresh, 'done');
  calls.hear(state({ latest }));
  assert.equal(launcher.snapshot().refresh, 'done');
});
