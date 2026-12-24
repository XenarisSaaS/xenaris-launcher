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
  mac: { name: 'Mac', file: (name) => name.endsWith('.dmg') },
  linux: { name: 'Linux', file: (name) => name.endsWith('.appimage') },
  android: { name: 'Android', file: (name) => name === 'xenaris-launcher-android.apk' },
};

/** Sous le bouton, en plus de la version : ce qu'il faut savoir avant de télécharger. Le reste est dans les étapes, après le clic. */
const BEFORE = { android: 'Android 8 ou plus récent.', mac: 'L’application n’est pas signée par Apple : la suite t’explique comment l’ouvrir.' };

/** Sans fichier pour lui dans la dernière version, un appareil Apple n'a pas de launcher : on le dit, avec la raison. */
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
  const names = assets.map((asset) => String(asset?.name).toLowerCase());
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
    // Un navigateur sans AbortSignal.timeout (Safari avant 16) attend sans limite, plutôt que de croire GitHub en panne.
    const answer = await fetch(API + path, { headers: { accept }, signal: AbortSignal.timeout?.(15_000) });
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

/** Les fichiers du launcher dans une version, par système. */
function filesOf(release) {
  return Object.entries(SYSTEMS).flatMap(([system, { name, file }]) => {
    const asset = release?.assets?.find((one) => file(String(one?.name).toLowerCase()));
    return asset?.browser_download_url?.startsWith('https://github.com/') ? [{ system, name, address: asset.browser_download_url, size: asset.size, file: String(asset.name) }] : [];
  });
}

/** Un lien de téléchargement : le navigateur prend le fichier, et la page montre la suite pour ce système. */
function download(className, text, { system, address, file }) {
  const element = link(className, text, address);
  element.addEventListener('click', () => showSteps(system, file));
  return element;
}

/**
 * Un appareil Apple sans launcher : un iPhone ou un iPad, toujours ; un Mac, seulement si la dernière version a été lue et n'a pas de
 * .dmg. GitHub muet ne dit rien du Mac. Rend le titre et la raison (APPLE), ou undefined.
 */
function withoutLauncher(release, device) {
  const read = device === 'ios' || Array.isArray(release?.assets);
  return read && !filesOf(release).some(({ system }) => system === device) ? APPLE[device] : undefined;
}

/**
 * Ce que la page propose à cet appareil, d'après la réponse de GitHub (`latest`) : son fichier (`mine`), ceux des autres systèmes, sinon un
 * titre (pas de launcher pour lui) ou la page des versions (`versions`), et la phrase écrite dessous.
 */
function choose(release, device) {
  const files = filesOf(release);
  const mine = files.find(({ system }) => system === device);
  const others = files.filter((file) => file !== mine);
  const version = String(release?.tag_name ?? '').replace(/^v(?=\d)/, '');
  const [title, reason] = withoutLauncher(release, device) ?? [];

  let note;
  if (mine) note = [`Version ${version}, ${megabytes(mine.size)}.`, BEFORE[device]].filter(Boolean).join(' ');
  else if (title) note = reason;
  else if (release?.empty) note = 'Aucune version n’est encore publiée.';
  else if (release?.missing) note = 'Le launcher est réservé aux invités : connecte-toi à GitHub avec le compte invité.';
  else if (!release) note = 'GitHub ne répond pas pour l’instant : les fichiers sont sur la page des versions.';
  else if (device) note = `La version ${version} n’a pas de fichier pour ${SYSTEMS[device].name}.`;
  return { mine, others, title, note, versions: !mine && !title && files.length === 0 };
}

async function showLauncher(repo, device) {
  const { mine, others, title, note, versions } = choose(await latest(repo), device);
  const row = make('div', 'row');
  if (others.length > 0) {
    row.append(make('p', 'hint', mine || title ? 'Pour un autre appareil :' : 'Télécharger pour :'), ...others.map((file) => download('button', file.name, file)));
  }
  let lead;
  if (mine) lead = download('button main', `Télécharger pour ${mine.name}`, mine);
  else if (title) lead = make('p', 'title', title);
  else if (versions) lead = link('button main', 'Voir les versions sur GitHub', releasesPage(repo));
  fill('telecharger', lead, note && make('p', 'note', note), row.hasChildNodes() && row);
}

// ---------------------------------------------------------------- Les étapes, après le clic

/** Un nom de fichier qu'on peut écrire dans une commande sans guillemets : rien qu'un terminal comprendrait autrement. */
const PLAIN = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;

/** Les deux ou trois étapes d'installation de ce système (modèles d'index.html), avec le vrai nom du fichier. */
function showSteps(system, file) {
  const template = document.getElementById(`etapes-${system}`);
  const place = document.getElementById('etapes');
  if (!template || !place) return;
  place.replaceChildren(template.content.cloneNode(true));
  for (const name of place.querySelectorAll('[data-file]')) name.textContent = file;

  const command = place.querySelector('#commande');
  if (command && PLAIN.test(file)) {
    command.textContent = `chmod +x ${file} && ./${file}`;
    const copy = place.querySelector('#copier');
    copy.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(command.textContent);
        copy.textContent = 'Copié';
      } catch {
        // Presse-papiers refusé : la commande est sélectionnée, il reste Ctrl+C.
        getSelection()?.selectAllChildren(command);
      }
    });
  } else place.querySelector('.command')?.remove();

  place.hidden = false;
  // Le plan du logo s'encre : le téléchargement est parti.
  place.closest('.hero').classList.add('parti');
  // Un lecteur d'écran entend le titre des étapes ; la page descend juste assez pour les montrer.
  place.focus({ preventScroll: true });
  place.scrollIntoView({ block: 'nearest', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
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

  // Sur un appareil Apple sans launcher, seul ce qui s'ouvre dans le navigateur sert : on commence par là.
  const web = apps.filter(({ kind }) => kind === 'web');
  const browserOnly = Boolean(withoutLauncher(await latest(repo), device));
  if (browserOnly) {
    document.querySelector('#applications + .hint').textContent =
      web.length > 0 ? 'Celles qui ont un bouton « Ouvrir » marchent ici, dans ton navigateur.' : 'Aucune ne s’ouvre dans un navigateur pour l’instant : il faut un ordinateur ou un téléphone Android.';
  }
  const list = make('ul');
  // Safari oublie qu'une liste sans puces est une liste.
  list.setAttribute('role', 'list');
  list.append(...(browserOnly ? [...web, ...apps.filter((app) => !web.includes(app))] : apps).map(card));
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

// Sans page (ui/src/mobile/site.test.ts) : seulement les fonctions.
if (typeof document !== 'undefined') {
  const repo = findRepo(location);
  const device = findDevice(navigator);
  if (repo) {
    void showLauncher(repo, device);
    void showApps(repo, device);
  } else {
    fill('telecharger', make('p', 'note', 'Cette page ne sait pas de quel dépôt GitHub elle parle.'));
    fill('liste');
  }
}

export { ask, choose, findDevice, findRepo, systemsOf };
