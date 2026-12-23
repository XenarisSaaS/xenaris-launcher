/** Une faute de frappe se dit tout de suite. Le launcher vérifie le reste, et lui seul décide. */
export function addressProblem(address: string): string | undefined {
  const text = address.trim();
  if (!text) return 'Écris l’adresse d’un dépôt GitHub ou d’un site.';
  if (/\s/.test(text)) return 'Une adresse n’a pas d’espace. Vérifie qu’elle est complète.';
  if (/^[a-z][a-z0-9+.-]*:/i.test(text) && !/^(https?:\/\/|localhost:)/i.test(text)) return 'L’adresse doit commencer par https://.';
  if (!/[./:]/.test(text)) return 'Il manque la fin de l’adresse, par exemple github.com/nom/projet.';
}
