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
  // Un site ne s'installe pas ; un serveur allumé s'ouvre dans le navigateur autant de fois qu'on veut.
  if (info.kind === 'web' || (info.kind === 'docker' && state.status === 'running')) return { label: 'Ouvrir', gesture: 'open' };
  if (state.status === 'running') return { label: 'En cours' };
  if (state.status === 'absent') return { label: 'Installer', gesture: 'install' };
  return state.updatable ? { label: 'Mettre à jour', gesture: 'update' } : { label: 'Ouvrir', gesture: 'open' };
}

/** Le petit bouton à côté : revenir en arrière. */
export function sideButton({ state }: App): Required<Button> | undefined {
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

export type Tone = 'good' | 'ink' | 'critical';

/** Où en est l'application, en deux ou trois mots. La pastille double le texte, elle ne le remplace jamais. */
export function statusLine({ info, state }: App, quiet = false): { text: string; tone?: Tone } {
  if (state.status === 'working') {
    const done = progressOf(state);
    const phase = state.progress ? PHASE[state.progress.phase] : 'Préparation';
    return { text: done === undefined ? phase : `${phase} ${done}\u00a0%` };
  }
  if (state.problem) return { text: 'À régler', tone: 'critical' };
  if (state.status === 'running') return { text: 'En cours', tone: 'good' };
  if (state.status === 'unavailable') return { text: 'Indisponible ici' };
  if (info.kind === 'web') return { text: 'Site web' };
  if (state.status === 'absent') return { text: 'Pas installée' };
  if (state.updatable) return { text: 'Mise à jour prête', tone: 'ink' };
  return { text: quiet ? 'Mise à jour faite' : 'Installée' };
}

/** Sur une carte, à côté du bouton : ce que le bouton ne dit pas déjà. */
export function cardNote(app: App, quiet = false): ReturnType<typeof statusLine> {
  const { status, installed, latest, updatable, problem, progress } = app.state;
  if (status === 'working') return { text: progress?.phase === 'download' ? amount(progress.done, progress.total) : '' };
  const line = statusLine(app, quiet);
  if (problem || quiet || app.info.kind === 'web' || (status !== 'absent' && status !== 'ready')) return line;
  if (status === 'absent') return { text: latest?.bytes ? size(latest.bytes) : '' };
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
export function hint({ info, state }: App, { speed: pace, settings, quietFrom, offline }: HintContext = {}): string {
  const { status, progress, latest, installed, updatable } = state;
  const next = latest && version(latest.version);
  if (status === 'working') {
    if (progress?.phase === 'verify') return 'On vérifie que c’est bien le fichier publié.';
    if (progress?.phase === 'install') return 'Presque prêt.';
    if (!progress || !pace) return '';
    return progress.total ? `${speed(pace)}, ${remaining((progress.total - progress.done) / pace)}` : speed(pace);
  }
  if (status === 'unavailable') return 'Aucune version n’est publiée pour ce système.';
  if (info.kind === 'web') return info.url ? `S’ouvre dans ton navigateur : ${host(info.url)}` : 'S’ouvre dans ton navigateur.';
  const online = !offline;
  if (status === 'absent') {
    if (!online) return 'Tu es hors ligne : il faut Internet pour installer.';
    if (info.kind === 'docker') return 'Tourne sur cet ordinateur, avec Docker.';
    return latest?.bytes ? `${size(latest.bytes)} à télécharger` : '';
  }
  if (updatable && next) {
    if (status === 'running') return settings?.autoUpdate ? `La ${next} s’installera quand tu l’auras fermée.` : `Arrête-la pour installer la ${next}.`;
    if (!online) return `La ${next} attend le retour d’Internet.`;
    return latest.bytes ? `Version ${next}, ${size(latest.bytes)} à télécharger` : `Version ${next}`;
  }
  if (quietFrom && installed) return `Mise à jour toute seule, de la ${version(quietFrom)} à la ${version(installed.version)}.`;
  if (info.kind === 'docker' && info.url) return status === 'running' ? `Allumé : ${host(info.url)}` : `S’ouvre dans ton navigateur : ${host(info.url)}`;
  return installed ? `Version ${version(installed.version)}, à jour` : '';
}

/** On ne désinstalle pas une application qui tourne, et on ne retire de la liste que ce qui n'est plus sur le disque. */
export const canUninstall = ({ info, state }: App) => info.kind !== 'web' && Boolean(state.installed) && state.status !== 'working';
export const canRemove = ({ info, state }: App) => info.added && state.status !== 'working' && (info.kind === 'web' || !state.installed);
