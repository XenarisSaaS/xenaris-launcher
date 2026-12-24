/** Le pont vers la coquille Rust : seul fichier qui connaît Tauri. Sur Android, mobile/ prend sa place ; dans un navigateur, la démonstration. */
import { invoke, isTauri, type InvokeArgs } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { ACCOUNT, APP_STATE, APPS, type AppState, type Commands } from './contrat.ts';

type Args<K extends keyof Commands> = Commands[K]['args'] extends void ? [] : [args: Commands[K]['args']];

export interface Bridge {
  /** Lance une commande. Un refus est toujours une Error dont le message s'affiche tel quel. */
  call<K extends keyof Commands>(command: K, ...args: Args<K>): Promise<Commands[K]['result']>;
  /** S'abonne aux événements du contrat ; prêt quand la promesse se tient, avant de demander la première liste. */
  listen(on: { state: (state: AppState) => void; apps: () => void; account: (refusal?: string) => void }): Promise<void>;
}

/** Le contrat promet une phrase prête à afficher. Tout le reste (panne de Tauri lui-même) n'en est pas une. */
const readable = (reason: unknown) =>
  new Error(typeof reason === 'string' && reason ? reason : 'Le launcher n’a pas répondu. Ferme-le, rouvre-le, puis réessaie.', { cause: reason });

const tauri: Bridge = {
  call: async (command, ...[args]) => {
    try {
      return await invoke(command, args as InvokeArgs | undefined);
    } catch (reason) {
      throw readable(reason);
    }
  },
  listen: async ({ state, apps, account }) => {
    try {
      await Promise.all([
        listen<AppState>(APP_STATE, (event) => state(event.payload)),
        listen(APPS, () => apps()),
        listen<string | null>(ACCOUNT, (event) => account(event.payload ?? undefined)),
      ]);
    } catch (reason) {
      // Refus de Tauri, pas d'une commande du contrat : son texte est technique.
      throw readable({ reason });
    }
  },
};

/** L'application Android : sa coquille pose cet objet dans la page, et le moteur est en TypeScript (mobile/). */
export const mobile = 'XenarisAndroid' in globalThis;

/** Choisi à l'exécution : dans le vrai programme, la démonstration n'est jamais chargée. */
export const connect = async (): Promise<Bridge> => {
  if (isTauri()) return tauri;
  if (!mobile) return (await import('./demo.ts')).demo();
  const [{ createMobile }, { coquille }] = await Promise.all([import('./mobile/moteur.ts'), import('./mobile/natif.ts')]);
  return createMobile(coquille());
};
