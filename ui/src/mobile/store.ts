/** Ce que le launcher retient sur ce téléphone, sauf la connexion à GitHub, qui reste dans la coquille. */

/** Absent ou abîmé : la valeur d'origine. */
export function read<T>(key: string, fallback: T): T {
  try {
    return (JSON.parse(localStorage.getItem(key) ?? 'null') as T | null) ?? fallback;
  } catch {
    return fallback;
  }
}

/** Faux si le téléphone n'a plus de place : un cache s'en passe, un choix de l'utilisateur doit le dire. */
export function write(key: string, value: unknown): boolean {
  try {
    localStorage.setItem(key, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}
