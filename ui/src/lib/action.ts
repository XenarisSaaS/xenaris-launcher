import type { App, AppState, Phase, Settings } from '../contrat.ts';
import { amount, host, percent, remaining, size, speed, version } from './format.ts';

/** Ce qu'un clic demande au launcher : le nom de la commande. */
export type Gesture = 'install' | 'update' | 'open' | 'open_page' | 'cancel' | 'stop' | 'uninstall';

export interface Button {
  label: string;
  /** Absent : rien à cliquer, il faut attendre */
  gesture?: Gesture;
}

const PHASE: Record<Phase, string> = { download: 'Téléchargement', verify: 'Vérification', install: 'Installation' };

/** Entre le clic et la première nouvelle du launcher : le bouton répond déjà. */
const SENT: Partial<Record<Gesture, string>> = { install: 'Préparation', update: 'Préparation', open: 'Ouverture', stop: 'Arrêt', cancel: 'Annulation', uninstall: 'Désinstallation' };

/** LE gros bouton : un seul geste à la fois, celui qui fait avancer. */
export function mainButton({ info, state }: App, sent?: Gesture): Button {
  const waiting = sent && SENT[sent];
  if (waiting) return { label: waiting };
  if (state.status === 'working') return { label: state.progress ? PHASE[state.progress.phase] : 'Préparation' };
  if (state.status === 'unavailable') return { label: 'Voir les versions', gesture: 'open_page' };
  if (info.kind === 'web') return { label: 'Ouvrir', gesture: 'open' };
  // Un serveur allumé se met à jour sans qu'on l'arrête, et s'ouvre dans le navigateur autant de fois qu'on veut.
  if (state.status === 'running' && info.kind !== 'docker') return { label: 'En cours' };
  if (state.status === 'absent') return { label: 'Installer', gesture: 'install' };
  return state.updatable ? { label: 'Mettre à jour', gesture: 'update' } : { label: 'Ouvrir', gesture: 'open' };
}

/** Le petit bouton à côté : revenir en arrière. Une désinstallation ne s'arrête pas en route, et on n'annule pas deux fois. */
export function sideButton({ state }: App, sent?: Gesture): Required<Button> | undefined {
  if (sent === 'uninstall' || sent === 'cancel' || sent === 'stop') return undefined;
  if (state.status === 'working') return { label: 'Annuler', gesture: 'cancel' };
  if (state.status === 'running') return { label: 'Arrêter', gesture: 'stop' };
}

/** Part faite, de 0 à 100. Vérification et installation n'ont pas de durée connue : undefined. */
export const progressOf = ({ status, progress }: AppState) => (status === 'working' && progress?.phase === 'download' ? percent(progress.done, progress.total) : undefined);

/** L'encre de l'affiche : rien, la part téléchargée, ou tout. Une mise à jour part de l'ancienne version, déjà encrée. */
export function inkOf({ info, state }: App): number {
  if (state.installed || info.kind === 'web' || state.status === 'ready' || state.status === 'running') return 100;
  if (state.status !== 'working' || !state.progress) return 0;
  return state.progress.phase === 'download' ? (progressOf(state) ?? 0) : 100;
}

/** Une installation ou une mise à jour vient de réussir : on travaillait, c'est là, et rien n'est à régler. Annulée ou ratée : non. */
export const justInstalled = (before: AppState, after: AppState) =>
  before.status === 'working' && (after.status === 'ready' || after.status === 'running') && Boolean(after.installed) && !after.problem;

/** La dernière version n'a pas démarré, celle d'avant est revenue : `problem` l'explique jusqu'à la prochaine, mais l'application marche. */
export const refused = ({ installed, latest, updatable, problem }: AppState) => Boolean(problem && installed && latest && !updatable && installed.version !== latest.version);

export type Tone = 'good' | 'ink' | 'critical';

interface StatusContext {
  /** Mise à jour faite toute seule, pas encore vue */
  quiet?: boolean;
  sent?: Gesture;
}

/** Où en est l'application, en deux ou trois mots. La pastille double le texte, elle ne le remplace jamais. */
export function statusLine({ info, state }: App, { quiet, sent }: StatusContext = {}): { text: string; tone?: Tone } {
  const waiting = sent && SENT[sent];
  if (waiting) return { text: waiting };
  if (state.status === 'working') {
    const done = progressOf(state);
    const phase = state.progress ? PHASE[state.progress.phase] : 'Préparation';
    return { text: done === undefined ? phase : `${phase} ${done}\u00a0%` };
  }
  // Un serveur que personne n'a éteint et qui ne tourne plus : là, il y a quelque chose à faire.
  const settled = refused(state) && (info.kind === 'release' || state.status === 'running');
  if (state.problem && !settled) return { text: 'À régler', tone: 'critical' };
  if (state.status === 'running') return { text: 'En cours', tone: 'good' };
  if (state.status === 'unavailable') return { text: 'Indisponible ici' };
  if (info.kind === 'web') return { text: 'Site web' };
  if (state.status === 'absent') return { text: 'Pas installée' };
  if (state.updatable) return { text: 'Mise à jour prête', tone: 'ink' };
  return { text: quiet ? 'Mise à jour faite' : 'Installée' };
}

/** Le poids d'un serveur Docker est dans ses images, que le launcher ne mesure pas : celui de son compose.yaml (quelques Ko) tromperait. */
export const downloadSize = ({ info, state }: App) => (info.kind === 'release' ? state.latest?.bytes : undefined);
export const diskSize = ({ info, state }: App) => (info.kind === 'release' ? state.installed?.bytes : undefined);

/** Sur une carte, à côté du bouton : ce que le bouton ne dit pas déjà. */
export function cardNote(app: App, context: StatusContext = {}): ReturnType<typeof statusLine> {
  const { status, installed, latest, updatable, problem, progress } = app.state;
  const bytes = downloadSize(app);
  if (status === 'working') return { text: progress?.phase === 'download' ? amount(progress.done, progress.total) : '' };
  const line = statusLine(app, context);
  if (problem || context.quiet || app.info.kind === 'web' || (status !== 'absent' && status !== 'ready')) return line;
  if (status === 'absent') return { text: bytes ? size(bytes) : '' };
  const shown = updatable ? latest : installed;
  return { text: shown ? `Version ${version(shown.version)}` : '' };
}

interface HintContext {
  /** Octets par seconde */
  speed?: number;
  settings?: Pick<Settings, 'autoUpdate'>;
  /** Version d'avant, quand le launcher a mis à jour tout seul */
  quietFrom?: string;
  offline?: boolean;
}

/** La ligne sous le bouton : ce qui va se passer, ou ce qui se passe. */
export function hint(app: App, { speed: pace, settings, quietFrom, offline }: HintContext = {}): string {
  const { info, state } = app;
  const { status, progress, latest, installed, updatable } = state;
  const bytes = downloadSize(app);
  const next = latest && version(latest.version);
  if (status === 'working') {
    if (progress?.phase === 'verify') return 'On vérifie que c’est bien le fichier publié.';
    if (progress?.phase === 'install') {
      if (info.kind !== 'docker') return 'Presque prêt.';
      return installed ? 'Le serveur s’éteindra quelques secondes, une fois la nouvelle version téléchargée.' : 'Docker prépare les conteneurs. La première fois, compte quelques minutes.';
    }
    if (!progress || !pace) return '';
    return progress.total ? `${speed(pace)}, ${remaining((progress.total - progress.done) / pace)}` : speed(pace);
  }
  if (status === 'unavailable') return 'Aucune version n’est publiée pour ce système.';
  if (info.kind === 'web') return info.url ? `S’ouvre dans ton navigateur : ${host(info.url)}` : 'S’ouvre dans ton navigateur.';
  const online = !offline;
  if (status === 'absent') {
    if (!online) return 'Tu es hors ligne : il faut Internet pour installer.';
    if (info.kind === 'docker') return 'Tourne sur cet ordinateur, avec Docker.';
    return bytes ? `${size(bytes)} à télécharger` : '';
  }
  if (updatable && next) {
    if (status === 'running' && info.kind !== 'docker') return settings?.autoUpdate ? `La ${next} s’installera quand tu l’auras fermée.` : `Arrête-la pour installer la ${next}.`;
    if (!online) return `La ${next} attend le retour d’Internet.`;
    if (status === 'running') return `Version ${next}. Coupure de quelques secondes, tes données restent.`;
    return bytes ? `Version ${next}, ${size(bytes)} à télécharger` : `Version ${next}`;
  }
  if (refused(state) && installed) return `Version ${version(installed.version)}. La ${next} n’a pas démarré ici.`;
  if (quietFrom && installed) return `Mise à jour toute seule, de la ${version(quietFrom)} à la ${version(installed.version)}.`;
  if (info.kind === 'docker' && info.url) return status === 'running' ? `Allumé : ${host(info.url)}` : `S’ouvre dans ton navigateur : ${host(info.url)}`;
  return installed ? `Version ${version(installed.version)}, à jour` : '';
}

/** On ne désinstalle pas une application qui tourne, et on ne retire de la liste que ce qui n'est plus sur le disque. */
export const canUninstall = ({ info, state }: App) => info.kind !== 'web' && Boolean(state.installed) && state.status !== 'working';
export const canRemove = ({ info, state }: App) => info.added && state.status !== 'working' && (info.kind === 'web' || !state.installed);
