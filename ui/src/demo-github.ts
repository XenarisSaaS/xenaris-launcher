/** Le GitHub de la démonstration : quelques dépôts, un catalogue qu'on peut modifier. Oublié au rechargement. */
import type { Commands } from './contrat.ts';

export function demoGithub(_request: Commands['github']['args']): Commands['github']['result'] {
  return { status: 404, body: {} };
}
