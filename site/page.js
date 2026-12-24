/**
 * La page publique du launcher : le bon fichier pour l'appareil du visiteur, puis les applications du catalogue commun.
 * Tout vient de l'API publique de GitHub. Ce qu'elle rend est du texte à afficher (textContent), jamais du HTML ; une adresse n'est suivie
 * qu'après vérification.
 */
const API = 'https://api.github.com/repos/';
const REPO = /^[A-Za-z0-9-]{1,39}\/(?!\.{1,2}$)[A-Za-z0-9._-]{1,100}$/;

/** Le nom de chaque système, et le fichier du launcher qui lui va (application.yml). */
const SYSTEMS = {
  windows: { name: 'Windows', file: (name) => name.endsWith('-setup.exe') },
  android: { name: 'Android', file: (name) => name === 'xenaris-launcher-android.apk' },
  linux: { name: 'Linux', file: (name) => name.endsWith('.appimage') },
};

/** Ce que Windows et Android disent avant d'installer : l'utilisateur doit s'y attendre. */
const WARNING = {
  windows: 'Windows peut dire qu’il « a protégé votre ordinateur », car il ne connaît pas encore ce fichier : choisis « Informations complémentaires », puis « Exécuter quand même ».',
  android: 'Android 8 ou plus récent. Il te demandera d’autoriser ton navigateur à installer des applications : accepte, puis ouvre le fichier téléchargé.',
  linux: 'Rends le fichier exécutable (Propriétés, Permissions), puis ouvre-le.',
};

const APPLE = {
  ios: ['Pas de launcher sur iPhone et iPad.', 'Apple ne laisse installer des applications que depuis l’App Store et quelques boutiques agréées.'],
  mac: ['Pas encore de launcher sur Mac.', 'Il existe pour Windows, Android et Linux.'],
};

/**
 * Le dépôt du launcher, d'après l'adresse de la page : https://proprio.github.io/depot/. « ?depot= » le remplace, mais sous une adresse
 * publique il doit avoir le même propriétaire : sinon, un lien vers cette page suffirait à faire télécharger le programme de quelqu'un d'autre.
 */
function findRepo({ hostname, pathname, search }) {
  const owner = /^([a-z0-9-]+)\.github\.io$/.exec(hostname)?.[1];
  const asked = new URLSearchParams(search).get('depot') ?? '';
  const here = owner ? `${owner}/${pathname.split('/')[1] || `${owner}.github.io`}` : '';
  const trusted = owner ? asked.toLowerCase().startsWith(`${owner}/`) : ['localhost', '127.0.0.1'].includes(hostname);
  return [trusted ? asked : '', here].find((repo) => REPO.test(repo));
}

/** L'appareil du visiteur. Inconnu : tous les systèmes sont proposés à égalité. */
function findDevice({ userAgent, platform, maxTouchPoints }) {
  if (/iPhone|iPad|iPod/.test(userAgent)) return 'ios';
  // iPadOS se fait passer pour un Mac, mais aucun Mac n'a d'écran tactile.
  if (/Macintosh/.test(userAgent)) return maxTouchPoints > 0 ? 'ios' : 'mac';
  if (/Android/.test(userAgent)) return 'android';
  if (/Windows NT/.test(userAgent)) return 'windows';
  // L'AppImage est pour x86_64.
  return /Linux/.test(userAgent) && !/aarch64|armv/.test(userAgent + platform) ? 'linux' : undefined;
}

/** Les systèmes où une application s'installe. Les mêmes noms de fichiers que src-tauri/src/fichiers.rs et ui/src/mobile/apk.ts. */
function systemsOf(assets) {
  const names = assets.map(({ name }) => String(name).toLowerCase());
  const has = (test) => names.some((name) => test(name, name.split(/[^a-z0-9]+/)));
  const zip = ['win', 'windows', 'win64', 'win32', 'winx64', 'portable'];
  return [
    has((name, words) => name.endsWith('-setup.exe') || name.endsWith('.msi') || (name.endsWith('.zip') && words.some((word) => zip.includes(word)))) && 'Windows',
    has((name, words) => name.endsWith('.apk') && !words.includes('debug') && !words.includes('unsigned')) && 'Android',
    has((name) => name.endsWith('.appimage')) && 'Linux',
  ].filter(Boolean);
}

// ---------------------------------------------------------------- GitHub

/** Rend la réponse, ou undefined si GitHub est injoignable ou limite les demandes. `missing` : privé, ou qui n'existe pas. */
async function ask(path, accept = 'application/vnd.github+json') {
  try {
    const answer = await fetch(API + path, { headers: { accept }, signal: AbortSignal.timeout(15_000) });
    if (answer.status === 404) return { missing: true };
    return answer.ok ? await answer.json() : undefined;
  } catch {
    return undefined;
  }
}

/** La dernière version d'un dépôt, demandée une seule fois. « empty » : le dépôt est là, mais n'a rien publié. */
const releases = new Map();
function latest(repo) {
  if (!releases.has(repo)) {
    releases.set(
      repo,
      ask(`${repo}/releases/latest`).then(async (release) => {
        if (release?.missing) return (await ask(repo))?.missing ? release : { empty: true };
        return Array.isArray(release?.assets) ? release : undefined;
      }),
    );
  }
  return releases.get(repo);
}

// ---------------------------------------------------------------- Écrire dans la page

function make(tag, className, text) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text) element.textContent = text;
  return element;
}

function link(className, text, address) {
  const element = make('a', className, text);
  element.href = address;
  return element;
}

function fill(id, ...children) {
  const place = document.getElementById(id);
  place.replaceChildren(...children.filter(Boolean));
  place.removeAttribute('aria-busy');
}

const releasesPage = (repo) => `https://github.com/${repo}/releases`;
const megabytes = (bytes) => `${Math.max(1, Math.round(bytes / 1e6)).toLocaleString('fr-FR')}\u00a0Mo`;

function safeSite(address) {
  try {
    const url = new URL(address);
    return /^https?:$/.test(url.protocol) && !url.username && !url.password;
  } catch {
    return false;
  }
}

// ---------------------------------------------------------------- Le launcher

async function showLauncher(repo, device) {
  const release = await latest(repo);
  const files = Object.entries(SYSTEMS).flatMap(([system, { name, file }]) => {
    const asset = release?.assets?.find((one) => file(String(one.name).toLowerCase()));
    return asset?.browser_download_url?.startsWith('https://github.com/') ? [{ system, name, address: asset.browser_download_url, size: asset.size }] : [];
  });
  const mine = files.find(({ system }) => system === device);
  const others = files.filter((file) => file !== mine);
  const version = String(release?.tag_name ?? '').replace(/^v(?=\d)/, '');

  const [title, reason] = APPLE[device] ?? [];
  const row = make('div', 'row');
  if (others.length > 0) {
    row.append(make('p', 'hint', mine || title ? 'Pour un autre appareil :' : 'Télécharger pour :'), ...others.map(({ name, address }) => link('button', name, address)));
  }
  let lead;
  if (mine) lead = link('button main', `Télécharger pour ${mine.name}`, mine.address);
  else if (title) lead = make('p', 'title', title);
  else if (files.length === 0) lead = link('button main', 'Voir les versions sur GitHub', releasesPage(repo));

  let note = reason;
  if (mine) note = `Version ${version}, ${megabytes(mine.size)}. ${WARNING[device]}`;
  else if (release?.empty) note = 'Aucune version n’est encore publiée.';
  else if (release?.missing) note = 'Le launcher est réservé aux invités : connecte-toi à GitHub avec le compte invité.';
  else if (!release) note = 'GitHub ne répond pas pour l’instant : les fichiers sont sur la page des versions.';
  else if (device && !reason) note = `La version ${version} n’a pas de fichier pour ${SYSTEMS[device].name}.`;
  fill('telecharger', lead, note && make('p', 'note', note), row.hasChildNodes() && row);
}

// ---------------------------------------------------------------- Les applications

async function showApps(repo, device) {
  const catalogue = await ask(`${repo}/contents/catalogue.json`, 'application/vnd.github.raw+json');
  if (!Array.isArray(catalogue?.apps)) return fill('liste', make('p', 'hint', 'La liste n’est pas disponible pour l’instant. Elle est aussi dans le launcher.'));
  const seen = new Set();
  const apps = catalogue.apps.filter((app) => {
    const known = app?.kind === 'web' ? safeSite(app.url) : ['release', 'docker'].includes(app?.kind) && REPO.test(app.repo);
    if (!known || app.hidden === true || typeof app.name !== 'string' || seen.has(app.id)) return false;
    return seen.add(app.id);
  });
  if (apps.length === 0) return fill('liste', make('p', 'hint', 'Aucune application pour l’instant.'));

  // Sur un appareil Apple, seul ce qui s'ouvre dans le navigateur sert : on commence par là.
  const web = apps.filter(({ kind }) => kind === 'web');
  if (APPLE[device]) {
    document.querySelector('#applications + .hint').textContent =
      web.length > 0 ? 'Celles qui ont un bouton « Ouvrir » marchent ici, dans ton navigateur.' : 'Aucune ne s’ouvre dans un navigateur pour l’instant : il faut Windows, Android ou Linux.';
  }
  const list = make('ul');
  // Safari oublie qu'une liste sans puces est une liste.
  list.setAttribute('role', 'list');
  list.append(...(APPLE[device] ? [...web, ...apps.filter((app) => !web.includes(app))] : apps).map(card));
  fill('liste', list);
}

function card({ name, tagline, kind, repo, url }) {
  const item = make('li');
  const foot = make('div', 'foot', kind === 'web' ? '' : '\u00a0');
  item.append(make('h3', '', name), make('p', '', typeof tagline === 'string' ? tagline : ''), foot);
  if (kind === 'web') {
    const open = link('button', 'Ouvrir', url);
    open.setAttribute('aria-label', `Ouvrir ${name}`);
    foot.append(open);
    return item;
  }
  void latest(repo).then((release) => {
    if (!release) {
      const versions = link('button', 'Voir les versions', releasesPage(repo));
      versions.setAttribute('aria-label', `Voir les versions de ${name}`);
      foot.replaceChildren(versions);
    } else if (release.missing) foot.textContent = 'Réservée aux invités, à installer depuis le launcher';
    else if (release.empty) foot.textContent = 'Pas encore publiée';
    else if (kind === 'docker') foot.textContent = 'Windows et Linux, avec Docker';
    else foot.textContent = systemsOf(release.assets).join(', ') || 'Pas de fichier à installer';
  });
  return item;
}

// ---------------------------------------------------------------- C'est parti

const repo = findRepo(location);
const device = findDevice(navigator);
if (repo) {
  void showLauncher(repo, device);
  void showApps(repo, device);
} else {
  fill('telecharger', make('p', 'note', 'Cette page ne sait pas de quel dépôt GitHub elle parle.'));
  fill('liste');
}
