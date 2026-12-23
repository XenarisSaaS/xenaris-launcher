/** Le contrat entre l'interface et la coquille Rust. Son jumeau : src-tauri/src/contrat.rs. Les deux changent ensemble. */

export type Kind = 'release' | 'docker' | 'web';

/** Ce qu'est une application : ne change pas pendant qu'on l'utilise. */
export interface AppInfo {
  id: string;
  name: string;
  tagline: string;
  description: string;
  kind: Kind;
  /** « propriétaire/dépôt », pour release et docker */
  repo?: string;
  /** Adresse ouverte par « Ouvrir », pour web et docker */
  url?: string;
  /** Nom d'une icône livrée avec le launcher ; absent : initiales */
  icon?: string;
  /** Ajoutée par l'utilisateur : peut être retirée de la bibliothèque */
  added: boolean;
}

export type Phase = 'download' | 'verify' | 'install';

/** Où en est une application, sur cet ordinateur. */
export type Status = 'absent' | 'working' | 'ready' | 'running' | 'unavailable';

export interface AppState {
  id: string;
  status: Status;
  installed?: { version: string; at: string; bytes: number };
  latest?: { version: string; at: string; bytes?: number; notes: string; page: string };
  updatable: boolean;
  /** Seulement quand status vaut working. total absent : durée inconnue */
  progress?: { phase: Phase; done: number; total?: number };
  /** Dernière action ratée. Une phrase, et quoi faire. Jamais de jeton ni de trace technique dans message */
  problem?: { message: string; detail?: string };
}

export interface App {
  info: AppInfo;
  state: AppState;
}

export interface Settings {
  autoUpdate: boolean;
  startWithComputer: boolean;
  /** Un jeton GitHub est enregistré. Sa valeur ne revient jamais ici */
  hasToken: boolean;
  /** Où vont les applications (affiché, pas modifiable) */
  folder: string;
  version: string;
}

/** Commandes : nom Tauri → arguments → réponse. Une erreur arrive comme une chaîne prête à afficher. */
export interface Commands {
  list: { args: void; result: App[] };
  /** Cherche de nouvelles versions tout de suite ; l'état arrive par l'événement */
  refresh: { args: void; result: void };
  install: { args: { id: string }; result: void };
  update: { args: { id: string }; result: void };
  cancel: { args: { id: string }; result: void };
  open: { args: { id: string }; result: void };
  stop: { args: { id: string }; result: void };
  uninstall: { args: { id: string }; result: void };
  /** Adresse d'un dépôt GitHub ou d'un site ; rend l'application ajoutée */
  add: { args: { address: string }; result: App };
  remove: { args: { id: string }; result: void };
  settings: { args: void; result: Settings };
  save_settings: { args: { autoUpdate?: boolean; startWithComputer?: boolean }; result: Settings };
  /** Chaîne vide : oublie le jeton */
  save_token: { args: { token: string }; result: Settings };
  /** Page des versions de l'application, dans le navigateur */
  open_page: { args: { id: string }; result: void };
}

/** Événement « app-state » : l'état complet d'une application, à chaque changement (progression : 10 fois par seconde au plus). */
export const APP_STATE = 'app-state';
/** Événement « apps » : la liste a changé (ajout ou retrait), à relire avec list. */
export const APPS = 'apps';
