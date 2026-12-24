import type { AppState } from '../contrat.ts';

/** Un refus prêt à afficher : une phrase, quoi faire, et parfois le détail technique. */
export class Refusal extends Error {
  readonly detail: string | undefined;
  constructor(message: string, detail?: string) {
    super(message);
    this.detail = detail || undefined;
  }
}

/** Tout ce qui n'est pas un refus prévu a un texte technique : il passe dans le détail. */
export const problemOf = (reason: unknown): NonNullable<AppState['problem']> =>
  reason instanceof Refusal
    ? { message: reason.message, ...(reason.detail && { detail: reason.detail }) }
    : { message: 'Le launcher n’a pas répondu. Ferme-le, rouvre-le, puis réessaie.', detail: String(reason) };
