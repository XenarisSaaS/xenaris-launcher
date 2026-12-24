import { Ellipsis, ExternalLink, PackageX, Play, RefreshCw, Trash2 } from 'lucide-react';
import { useMemo, useRef, useState } from 'react';
import type { App } from '../contrat.ts';
import { useApp, useLaunched, useLauncher } from '../app/launcher.ts';
import { go, link, useOffline } from '../app/route.ts';
import { canRemove, canUninstall, diskSize, downloadSize, hint, inkOf, sideButton } from '../lib/action.ts';
import { buttonClass } from '../lib/classes.ts';
import { longDate, size, timeAgo, version } from '../lib/format.ts';
import { quietFrom } from '../lib/library.ts';
import { fold, parseNotes } from '../lib/notes.ts';
import { mobile } from '../pont.ts';
import { ConfirmDialog } from '../ui/ConfirmDialog.tsx';
import { useAppEffects } from '../ui/effects.ts';
import { MainButton } from '../ui/MainButton.tsx';
import { Menu, type MenuItem } from '../ui/Menu.tsx';
import { Poster } from '../ui/Poster.tsx';
import { Problem } from '../ui/Problem.tsx';
import { Broken, Skeleton, Waiting } from '../ui/States.tsx';

const FRAME = 'mx-auto max-w-350 px-5 sm:px-8 lg:px-10';

/** La page d'une application : son affiche, son nom, un bouton. Le reste est dessous. */
export function AppPage({ id }: { id: string }) {
  const launcher = useLauncher();
  const app = useApp(id);
  const listed = useLaunched((s) => s.library.apps !== undefined);
  const broken = useLaunched((s) => s.broken);

  if (app) return <Loaded app={app} />;
  return (
    <div className={`${FRAME} pt-10 lg:pt-16`}>
      {broken ? (
        <>
          <h1 tabIndex={-1} className="title-xl mb-6">
            Bibliothèque
          </h1>
          <Broken title="La bibliothèque ne s’ouvre pas" message={broken} onRetry={() => void launcher.load()} />
        </>
      ) : listed ? (
        <>
          <title>Introuvable, Xenaris Launcher</title>
          <h1 tabIndex={-1} className="title-xl">
            Introuvable
          </h1>
          <p className="mt-2 max-w-[60ch] text-[17px] text-ink-2">Cette application n’est pas dans ta bibliothèque. Elle a peut-être été retirée.</p>
          <a href={link.library} className={buttonClass('primary', 'mt-6 h-9 px-4 text-[14px]')}>
            Voir la bibliothèque
          </a>
        </>
      ) : (
        <Waiting label="Chargement de l’application" className="pt-60">
          <Skeleton className="h-16 max-w-md" />
          <Skeleton className="mt-8 h-14 max-w-80 rounded-full" />
        </Waiting>
      )}
    </div>
  );
}

function Loaded({ app }: { app: App }) {
  const { info, state } = app;
  return (
    <article className="fade-in">
      <title>{`${info.name}, Xenaris Launcher`}</title>
      <Hero app={app} />
      <div className={`${FRAME} pb-20`}>
        {/* Sous l'affiche : quand elle apparaît, ni le titre ni le bouton ne bougent. */}
        {state.problem && (
          <div className="pt-5">
            <Problem problem={state.problem} />
          </div>
        )}
        <Facts app={app} />
        <div className="mt-10 grid gap-x-16 gap-y-10 lg:grid-cols-[minmax(0,1fr)_18rem]">
          <Notes app={app} />
          {info.description && (
            <section aria-labelledby="about" className="row-start-1 lg:row-auto">
              <h2 id="about" className="title-md">
                À propos
              </h2>
              <p className="mt-3 max-w-[62ch] text-[15px] leading-relaxed text-pretty text-ink-2">{info.description}</p>
            </section>
          )}
        </div>
      </div>
    </article>
  );
}

/** Un nom plus long passe en plus petit */
const LONG = 20;

function Hero({ app }: { app: App }) {
  const { info } = app;
  const launcher = useLauncher();
  const main = useRef<HTMLButtonElement>(null);
  const speed = useLaunched((s) => s.library.pace[info.id]?.speed);
  const settings = useLaunched((s) => s.settings);
  const quiet = useLaunched((s) => quietFrom(s.library, app));
  const offline = useOffline();
  const sent = useLaunched((s) => s.library.sent[info.id]);
  const side = sideButton(app, sent);
  const line = hint(app, { speed, settings, quietFrom: quiet, offline });
  const effects = useAppEffects(app);

  // Un site n'a ni version ni nouveautés : son affiche prend toute la hauteur au lieu de finir dans le vide.
  const alone = info.kind === 'web' && !info.description && !app.state.problem;

  return (
    <header className={`@container relative ${alone ? '' : 'border-b border-line'}`}>
      <Poster id={info.id} ink={inkOf(app)} className="hero-poster" {...effects} />
      <div className={`${FRAME} relative flex flex-col justify-end pt-56 pb-9 ${alone ? 'min-h-[calc(100dvh-3rem)] md:min-h-dvh' : 'min-h-[clamp(27rem,64dvh,42rem)]'}`}>
        <h1 tabIndex={-1} className={`text-balance wrap-anywhere ${info.name.length > LONG ? 'title-hero-long line-clamp-4 max-w-xl pb-1' : 'title-hero'}`}>
          {info.name}
        </h1>
        {info.tagline && <p className="mt-3 max-w-[44ch] text-[17px] leading-snug text-pretty wrap-anywhere text-ink-2">{info.tagline}</p>}
        <div className="mt-7 flex flex-wrap items-center gap-2.5">
          {/* Étroit : le menu reste à côté du bouton, sauf si un troisième doit prendre la ligne suivante. */}
          <MainButton app={app} ref={main} className={`${side ? 'w-full' : 'flex-1'} sm:w-88 sm:flex-none`} />
          {side && (
            <button
              type="button"
              onClick={() => {
                // Ce bouton va disparaître : le focus passe au voisin, qui reste.
                main.current?.focus();
                launcher.run(side.gesture, info.id);
              }}
              className={buttonClass('raised', 'h-14 flex-1 px-6 text-[15px] sm:flex-none')}
            >
              {side.label}
            </button>
          )}
          <AppMenu app={app} />
        </div>
        <p className="num mt-3.5 min-h-5 text-[14px] leading-5 text-ink-2">{line}</p>
      </div>
    </header>
  );
}

/** Ce qui sert rarement, et ce qui ne se défait pas. */
function AppMenu({ app }: { app: App }) {
  const { info, state } = app;
  const launcher = useLauncher();
  const [asking, setAsking] = useState(false);

  const items: MenuItem[] = [];
  if (state.updatable && (state.status === 'ready' || (state.status === 'running' && info.kind === 'docker'))) items.push({ label: 'Ouvrir sans mettre à jour', icon: <Play className="size-4" />, onSelect: () => launcher.run('open', info.id) });
  if (info.repo) items.push({ label: 'Page des versions', icon: <ExternalLink className="size-4" />, onSelect: () => launcher.run('open_page', info.id) });
  if (info.kind !== 'web') items.push({ label: 'Chercher une mise à jour', icon: <RefreshCw className="size-4" />, onSelect: () => void launcher.refresh() });
  if (canUninstall(app))
    items.push({ label: 'Désinstaller', icon: <Trash2 className="size-4" />, destructive: true, blocked: state.status === 'running' && info.kind === 'release' ? 'Arrête-la d’abord' : undefined, onSelect: () => setAsking(true) });
  if (canRemove(app))
    items.push({ label: 'Retirer de la bibliothèque', icon: <PackageX className="size-4" />, destructive: true, onSelect: () => void launcher.remove(info.id).then((done) => done && go(link.library)) });

  if (items.length === 0) return null;
  return (
    <>
      <Menu label={`Autres actions pour ${info.name}`} items={items} className={buttonClass('raised', 'size-14 text-ink-2')}>
        <Ellipsis className="size-5" strokeWidth={2} aria-hidden />
      </Menu>
      <ConfirmDialog
        open={asking}
        onClose={() => setAsking(false)}
        onConfirm={() => launcher.run('uninstall', info.id)}
        title={`Désinstaller ${info.name} ?`}
        message={
          info.kind === 'docker'
            ? 'Ses conteneurs sont arrêtés et retirés. Tes données sont gardées dans Docker : tu les retrouveras en la réinstallant.'
            : mobile
              ? 'Android te le demandera aussi, puis effacera ses données. Elle reste dans ta bibliothèque : tu pourras la réinstaller.'
              : 'Elle est retirée de cet ordinateur. Elle reste dans ta bibliothèque : tu pourras la réinstaller d’un clic.'
        }
        confirm="Désinstaller"
      />
    </>
  );
}

/** Version, taille, date : les faits, sur une ligne. Rien d'inconnu n'est affiché. */
function Facts({ app }: { app: App }) {
  const { info, state } = app;
  const launcher = useLauncher();
  const { installed, latest } = state;
  const facts: { label: string; value: string; note?: string }[] = [];

  const shown = installed ?? latest;
  if (shown) {
    const behind = installed && latest && state.updatable;
    facts.push({
      label: 'Version',
      value: version(shown.version),
      note: behind ? `${version(latest.version)} disponible` : installed ? `Installée ${timeAgo(installed.at)}`.trimEnd() : 'Pas installée',
    });
  }
  const [onDisk, toDownload] = [diskSize(app), downloadSize(app)];
  if (onDisk) facts.push({ label: 'Taille', value: size(onDisk), note: 'Sur le disque' });
  else if (toDownload && !installed) facts.push({ label: 'Taille', value: size(toDownload), note: 'À télécharger' });
  if (latest && longDate(latest.at)) facts.push({ label: 'Dernière version', value: longDate(latest.at), note: `Publiée ${timeAgo(latest.at)}` });
  if (facts.length === 0) return null;

  return (
    <div className="flex flex-wrap items-end justify-between gap-x-10 gap-y-5 border-b border-line py-5">
      <dl className="flex flex-wrap gap-x-12 gap-y-5 lg:gap-x-16">
        {facts.map(({ label, value, note }) => (
          <div key={label}>
            <dt className="text-[13px] text-ink-2">{label}</dt>
            <dd className="num mt-1 text-[17px] font-semibold tracking-[-0.012em]">{value}</dd>
            {note && <dd className="num mt-0.5 text-[13px] text-ink-2">{note}</dd>}
          </div>
        ))}
      </dl>
      {info.repo && latest && state.status !== 'unavailable' && (
        <button type="button" onClick={() => launcher.run('open_page', info.id)} className="reach text-[13px] font-medium text-ink-2 underline decoration-line decoration-1 underline-offset-4 transition-colors hover:text-ink hover:decoration-ink">
          Toutes les versions
        </button>
      )}
    </div>
  );
}

/** Au-delà, on déplie : les nouveautés d'une version tiennent d'ordinaire sur un écran. */
const LINES = 9;

function Notes({ app: { info, state } }: { app: App }) {
  const source = state.latest?.notes;
  const blocks = useMemo(() => (source ? parseNotes(source) : []), [source]);
  const [open, setOpen] = useState(false);
  if (info.kind === 'web' || !state.latest) return null;

  const visible = open ? blocks : fold(blocks, LINES);
  return (
    <section aria-labelledby="notes" className="min-w-0">
      <h2 id="notes" className="title-md">
        Nouveautés de la {version(state.latest.version)}
      </h2>
      {blocks.length === 0 ? (
        <p className="mt-3 text-[15px] text-ink-2">Cette version est sortie sans notes.</p>
      ) : (
        <div className="mt-3 max-w-[68ch] space-y-3 text-[15px] leading-relaxed text-pretty wrap-anywhere select-text">
          {visible.map((block, i) =>
            block.kind === 'title' ? (
              // Rien ne se réordonne ici : la position identifie le bloc.
              // oxlint-disable-next-line react/no-array-index-key
              <h3 key={i} className="pt-2 font-semibold first:pt-0">
                {block.text}
              </h3>
            ) : block.kind === 'text' ? (
              // oxlint-disable-next-line react/no-array-index-key
              <p key={i} className="text-ink-2">
                {block.text}
              </p>
            ) : (
              // oxlint-disable-next-line react/no-array-index-key
              <ul key={i} className="space-y-1.5 text-ink-2">
                {block.items.map((item) => (
                  <li key={item} className="relative pl-4 before:absolute before:top-[0.72em] before:left-0 before:size-1 before:rounded-full before:bg-ink-3">
                    {item}
                  </li>
                ))}
              </ul>
            ),
          )}
          {visible.length < blocks.length && (
            <button type="button" onClick={() => setOpen(true)} className={buttonClass('secondary', 'mt-1 h-8 px-3.5 text-[13px]')}>
              Lire la suite
            </button>
          )}
        </div>
      )}
    </section>
  );
}
