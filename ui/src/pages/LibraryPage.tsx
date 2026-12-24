import { Plus, RefreshCw } from 'lucide-react';
import { useEffect, useState, type CSSProperties } from 'react';
import type { App } from '../contrat.ts';
import { useLaunched, useLauncher } from '../app/launcher.ts';
import { link } from '../app/route.ts';
import { cardNote, inkOf, refused } from '../lib/action.ts';
import { buttonClass } from '../lib/classes.ts';
import { quietFrom, sortApps } from '../lib/library.ts';
import { useAppEffects } from '../ui/effects.ts';
import { MainButton } from '../ui/MainButton.tsx';
import { Poster } from '../ui/Poster.tsx';
import { Broken, Skeleton, Waiting } from '../ui/States.tsx';

const GRID = 'grid grid-cols-[repeat(auto-fill,minmax(min(100%,19rem),1fr))] gap-4';

/** Toutes les applications, d'un coup d'œil : encrées si elles sont là, au trait sinon. */
export function LibraryPage({ onAdd }: { onAdd: () => void }) {
  const launcher = useLauncher();
  const apps = useLaunched((s) => s.library.apps);
  const broken = useLaunched((s) => s.broken);
  const refresh = useLaunched((s) => s.refresh);
  // Sans compte, une application privée ne montre aucune version : le dire une fois, avec le bouton qui règle tout.
  const guest = useLaunched((s) => Boolean(s.settings && !s.settings.account && s.library.apps?.some(({ info, state }) => info.repo && state.problem && !state.latest)));
  const installed = apps?.filter(({ state }) => state.installed) ?? [];
  // Rien d'installé, rien d'ajouté : c'est la première fois.
  const first = apps !== undefined && apps.length > 0 && installed.length === 0 && !apps.some(({ info }) => info.added);

  return (
    <div className="mx-auto max-w-350 px-5 pt-9 pb-16 sm:px-8 lg:px-10 lg:pt-16">
      <title>Bibliothèque, Xenaris Launcher</title>
      <header className="flex flex-wrap items-end justify-between gap-x-6 gap-y-4">
        <div className="min-w-0">
          <h1 tabIndex={-1} className="title-xl">
            {first ? 'Bienvenue' : 'Bibliothèque'}
          </h1>
          <p className="mt-2 min-h-6.5 max-w-[56ch] text-[17px] leading-snug text-pretty text-ink-2">
            {first ? 'Installe une application : le launcher la garde à jour et l’ouvre d’un clic.' : apps && apps.length > 0 && <Summary apps={apps} installed={installed.length} />}
          </p>
        </div>
        {apps && apps.length > 0 && (
          <div className="flex items-center gap-1.5">
            <button type="button" aria-haspopup="dialog" onClick={onAdd} className={buttonClass('secondary')}>
              <Plus className="size-4" strokeWidth={2.2} aria-hidden />
              Ajouter
            </button>
            <button
              type="button"
              onClick={() => void launcher.refresh()}
              aria-disabled={refresh === 'busy'}
              aria-label="Chercher des mises à jour"
              title="Chercher des mises à jour"
              className={buttonClass('ghost', 'size-9')}
            >
              <RefreshCw className={`size-4.5 ${refresh === 'busy' ? 'animate-spin' : ''}`} strokeWidth={2} aria-hidden />
            </button>
          </div>
        )}
      </header>

      <p role="status" className={typeof refresh === 'object' ? 'mt-4 flex items-start gap-2.5 text-[15px] leading-snug' : 'sr-only'}>
        {refresh === 'busy' && 'Recherche de mises à jour'}
        {refresh === 'done' && 'Recherche terminée'}
        {typeof refresh === 'object' && (
          <>
            <span className="mt-[0.4em] size-2 shrink-0 rounded-full bg-critical" aria-hidden />
            {refresh.error}
          </>
        )}
      </p>

      {guest && (
        <aside className="card mt-6 flex flex-wrap items-center justify-between gap-x-6 gap-y-3 px-5 py-4">
          <p className="max-w-[56ch] text-[15px] leading-snug text-pretty">Certaines applications sont réservées aux invités.</p>
          <a href={link.settings} className={buttonClass('primary', 'h-11 px-5 text-[15px]')}>
            Se connecter avec GitHub
          </a>
        </aside>
      )}

      <div className="mt-8">
        {broken ? (
          <Broken title="La bibliothèque ne s’ouvre pas" message={broken} onRetry={() => void launcher.load()} />
        ) : !apps ? (
          <Waiting label="Chargement de la bibliothèque" className={GRID}>
            <Skeleton className="h-81" />
            <Skeleton className="h-81" />
            <Skeleton className="h-81" />
          </Waiting>
        ) : apps.length === 0 ? (
          <Empty onAdd={onAdd} />
        ) : (
          <ul className={GRID}>
            {sortApps(apps).map((app, i) => (
              <Card key={app.info.id} app={app} order={i} />
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function Summary({ apps, installed }: { apps: App[]; installed: number }) {
  const updates = apps.filter(({ state }) => state.updatable && state.status !== 'working').length;
  const strong = 'font-medium whitespace-nowrap text-ink';
  if (installed === 0) return <>Aucune application installée pour l’instant.</>;
  return (
    <>
      <strong className={strong}>
        {installed} installée{installed > 1 ? 's' : ''}
      </strong>
      {updates > 0 ? (
        <>
          , <strong className={strong}>{updates > 1 ? `${updates} mises à jour prêtes` : '1 mise à jour prête'}</strong>.
        </>
      ) : (
        // Une version refusée : rien à installer, mais « tout est à jour » serait faux.
        !apps.some(({ state }) => refused(state)) && ', tout est à jour.'
      )}
    </>
  );
}

/** La bibliothèque a déjà été montrée depuis le lancement : ses cartes n'entrent en scène qu'une fois. */
let greeted = false;

function Card({ app, order }: { app: App; order: number }) {
  const { info, state } = app;
  const quiet = useLaunched((s) => quietFrom(s.library, app) !== undefined);
  const { text, tone } = cardNote(app, { quiet });
  const effects = useAppEffects(app);
  const [rises] = useState(!greeted);
  useEffect(() => void (greeted = true), []);
  return (
    <li className={`card card-live group relative flex flex-col overflow-hidden ${rises ? 'rise' : ''}`} style={{ '--i': Math.min(order, 8) } as CSSProperties}>
      <Poster id={info.id} ink={inkOf(app)} className="h-40 border-b border-line" {...effects} />
      <div className="flex flex-1 flex-col p-5">
        <h2 className="text-[19px] leading-tight font-semibold tracking-[-0.018em]">
          <a href={link.app(info.id)} className="outline-none after:absolute after:inset-0 after:rounded-[18px] focus-visible:after:shadow-[inset_0_0_0_2px_var(--ink)]">
            {info.name}
          </a>
        </h2>
        <p className="mt-1.5 mb-5 line-clamp-2 text-[14px] leading-snug text-pretty text-ink-2">{state.problem?.message ?? info.tagline}</p>
        <div className="mt-auto flex items-center justify-between gap-3">
          {/* Au-dessus du lien qui couvre la carte */}
          <span className="relative z-10">
            <MainButton app={app} small />
          </span>
          <span className="num flex min-w-0 items-center gap-2 text-[13px] text-ink-2">
            {(tone === 'good' || tone === 'critical') && <span className={`size-2 shrink-0 rounded-full ${tone === 'good' ? 'bg-good' : 'bg-critical'}`} aria-hidden />}
            <span className="truncate">{text}</span>
          </span>
        </div>
      </div>
    </li>
  );
}

function Empty({ onAdd }: { onAdd: () => void }) {
  return (
    <div className="flex flex-col items-start">
      <Poster id="bibliotheque-vide" ink={0} className="h-52 w-full rounded-[18px] border border-dashed border-ink-3" />
      <h2 className="title-md mt-7">Rien ici pour l’instant</h2>
      <p className="mt-2 max-w-[52ch] text-[15px] leading-relaxed text-pretty text-ink-2">Ajoute une application avec l’adresse de son dépôt GitHub, ou un site que tu ouvres souvent.</p>
      <button type="button" aria-haspopup="dialog" onClick={onAdd} className={buttonClass('primary', 'mt-5 h-11 px-6 text-[15px]')}>
        Ajouter une application
      </button>
    </div>
  );
}
