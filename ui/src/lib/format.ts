const UNITS = ['o', 'Ko', 'Mo', 'Go', 'To'] as const;
const NBSP = '\u00a0';

/** L'unité qui donne un nombre court : 1000 octets = 1 Ko, comme les navigateurs et les disques. */
const unitOf = (bytes: number) => (bytes < 1000 ? 0 : Math.min(UNITS.length - 1, Math.floor(Math.log10(bytes) / 3)));

/** Une décimale quand elle dit quelque chose : 1,2 Go et 4,8 Mo, mais 38 Mo et 640 Ko. */
const digits = (value: number, unit: number) => (unit >= 2 && value < 10 ? 1 : 0);

const show = (value: number, decimals: number) => value.toLocaleString('fr-FR', { maximumFractionDigits: decimals });

export function size(bytes: number): string {
  const safe = Math.max(0, bytes);
  let unit = unitOf(safe);
  // 999,7 Mo s'arrondit à 1000 Mo : on passe à l'unité suivante.
  if (unit < UNITS.length - 1 && Math.round(safe / 1000 ** unit) >= 1000) unit++;
  const value = safe / 1000 ** unit;
  return `${show(value, digits(value, unit))}${NBSP}${UNITS[unit]}`;
}

/** « 38 Mo sur 90 » : dans l'unité du total du début à la fin, le texte ne saute pas. Total inconnu : « 38 Mo ». */
export function amount(done: number, total?: number): string {
  if (!total) return size(done);
  const unit = unitOf(total);
  const whole = total / 1000 ** unit;
  const decimals = digits(whole, unit);
  const part = Math.min(done, total) / 1000 ** unit;
  return `${show(part, decimals)}${NBSP}${UNITS[unit]} sur${NBSP}${show(whole, decimals)}`;
}

/** Part faite, de 0 à 100, jamais arrondie à 100 avant la fin. Durée inconnue : undefined. */
export function percent(done: number, total?: number): number | undefined {
  if (!total || total <= 0) return undefined;
  if (done >= total) return 100;
  return Math.max(0, Math.min(99, Math.floor((done / total) * 100)));
}

export const speed = (bytesPerSecond: number) => `${size(bytesPerSecond)}/s`;

/** « encore 40 s », « encore 3 min », « encore 1 h 10 » : arrondi, pour ne pas changer à chaque seconde. */
export function remaining(seconds: number): string {
  if (seconds <= 10) return 'encore quelques secondes';
  if (seconds < 60) return `encore ${Math.ceil(seconds / 5) * 5}${NBSP}s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `encore ${minutes}${NBSP}min`;
  const rest = minutes % 60;
  return `encore ${Math.floor(minutes / 60)}${NBSP}h${rest ? `${NBSP}${String(rest).padStart(2, '0')}` : ''}`;
}

/** « v1.4.0 » ou « 1.4.0 » : toujours « 1.4.0 » à l'écran. */
export const version = (tag: string) => tag.replace(/^v(?=\d)/i, '');

const valid = (iso: string) => !Number.isNaN(Date.parse(iso));

export const longDate = (iso: string) => (valid(iso) ? new Date(iso).toLocaleDateString('fr-FR', { day: 'numeric', month: 'long', year: 'numeric' }) : '');

const relative = new Intl.RelativeTimeFormat('fr', { numeric: 'auto' });

/** « il y a 3 jours », « hier » */
export function timeAgo(iso: string, now = Date.now()): string {
  if (!valid(iso)) return '';
  const minutes = Math.min(0, Math.round((Date.parse(iso) - now) / 60_000));
  if (minutes === 0) return 'à l’instant';
  if (minutes > -60) return relative.format(minutes, 'minute');
  const hours = Math.round(minutes / 60);
  if (hours > -24) return relative.format(hours, 'hour');
  const days = Math.round(hours / 24);
  if (days > -31) return relative.format(days, 'day');
  return days > -365 ? relative.format(Math.round(days / 30.4), 'month') : relative.format(Math.round(days / 365), 'year');
}

/** « localhost:3000 » plutôt que « http://localhost:3000/ » */
export function host(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}
