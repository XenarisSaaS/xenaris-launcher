import type { App, AppState } from '../contrat.ts';
import { progressOf, type Gesture } from './action.ts';

const STARTS = { download: 'téléchargement en cours', verify: 'vérification', install: 'installation' } as const;

/**
 * Ce qu'un lecteur d'écran doit entendre d'un changement, ou rien. La progression arrive dix fois par seconde :
 * on ne dit que les étapes et chaque quart du téléchargement.
 */
export function announcement({ info, state: before }: App, after: AppState, sent?: Gesture): string | undefined {
  const say = (text: string) => `${info.name} : ${text}`;
  if (after.problem && after.problem.message !== before.problem?.message) return say(after.problem.message);

  // La version change avant que le travail se termine : c'est elle qui dit que c'est fait.
  if (after.installed && after.installed.version !== before.installed?.version) return say(before.installed ? 'mise à jour terminée' : 'installation terminée');
  if (before.installed && !after.installed) return say('désinstallée');

  if (after.status === 'working') {
    if (!after.progress) return undefined;
    const { phase } = after.progress;
    if (before.progress?.phase !== phase) return say(STARTS[phase]);
    const quarter = Math.floor((progressOf(after) ?? 0) / 25);
    return quarter > Math.floor((progressOf(before) ?? 0) / 25) && quarter < 4 ? say(`${quarter * 25} %`) : undefined;
  }

  if (before.status === after.status) return undefined;
  if (after.status === 'running') return say('en cours');
  if (before.status === 'running') return say('arrêtée');
  return sent === 'cancel' ? say('annulé') : undefined;
}
