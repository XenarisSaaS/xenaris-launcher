import { ArrowDown, LayoutGrid, Plus, Settings, SlidersHorizontal, WifiOff } from 'lucide-react';
import type { ReactNode } from 'react';
import type { App } from '../contrat.ts';
import { statusLine } from '../lib/action.ts';
import { quietFrom, sortApps } from '../lib/library.ts';
import { AppIcon, Logo } from '../ui/icons.tsx';
import { adminOf, useLaunched } from './launcher.ts';
import { link, useOffline, type Route } from './route.ts';

/** La barre de gauche : où je suis, mes applications et où elles en sont, de quoi en ajouter. */
export function Sidebar({ route, onAdd }: { route: Route; onAdd: () => void }) {
  const apps = useLaunched((s) => s.library.apps);
  const broken = useLaunched((s) => s.broken);
  const version = useLaunched((s) => s.settings?.version);
  const admin = useLaunched(adminOf);
  const offline = useOffline();

  return (
    <div className="flex h-full flex-col select-none">
      <a href={link.library} className="flex items-center gap-2.5 px-5 pt-5 pb-6">
        <Logo />
        <span>
          <span className="block text-[17px] leading-tight font-semibold tracking-[-0.02em]">Xenaris</span>
          <span className="block text-[12px] leading-tight text-ink-2">Launcher</span>
        </span>
      </a>

      <nav aria-label="Navigation principale" className="flex-1 overflow-y-auto px-3 pt-0.5 pb-6">
        <NavLink to={link.library} active={route.page === 'library'} icon={<LayoutGrid className="size-4" strokeWidth={2} aria-hidden />}>
          Bibliothèque
        </NavLink>

        <h2 className="mt-6 mb-1.5 px-3 text-[12px] font-semibold text-ink-2">Applications</h2>
        {apps ? (
          <ul className="space-y-0.5">
            {sortApps(apps).map((app) => (
              <li key={app.info.id}>
                <AppLink app={app} active={route.page === 'app' && route.id === app.info.id} />
              </li>
            ))}
          </ul>
        ) : (
          !broken && (
            <div className="fade-in space-y-3 px-3 py-1.5" style={{ animationDelay: '300ms' }} aria-hidden>
              {['w-24', 'w-32', 'w-20'].map((width) => (
                <div key={width} className="flex items-center gap-3">
                  <div className="size-8 animate-pulse rounded-[9px] bg-fill-strong" />
                  <div className={`h-3 animate-pulse rounded bg-fill-strong ${width}`} />
                </div>
              ))}
            </div>
          )
        )}
        <button type="button" aria-haspopup="dialog" onClick={onAdd} className="mt-0.5 flex w-full items-center gap-3 rounded-lg px-3 py-1.5 text-left text-[14px] text-ink-2 transition-colors hover:bg-fill hover:text-ink">
          <span className="flex size-8 shrink-0 items-center justify-center">
            <Plus className="size-4" strokeWidth={2} aria-hidden />
          </span>
          Ajouter
        </button>
      </nav>

      <footer className="border-t border-line px-3 py-3">
        {offline && (
          <p role="status" className="flex items-center gap-2.5 px-3 py-1.5 text-[14px] text-ink-2">
            <WifiOff className="size-4 shrink-0" strokeWidth={2} aria-hidden />
            Hors ligne
          </p>
        )}
        {admin && (
          <NavLink to={link.admin} active={route.page === 'admin'} icon={<SlidersHorizontal className="size-4" strokeWidth={2} aria-hidden />}>
            Administration
          </NavLink>
        )}
        <NavLink to={link.settings} active={route.page === 'settings'} icon={<Settings className="size-4" strokeWidth={2} aria-hidden />}>
          Réglages
        </NavLink>
        <p className="mt-1.5 min-h-4 px-3 text-[12px] leading-4 text-ink-2">{version && <>Version {version}</>}</p>
      </footer>
    </div>
  );
}

const itemClass = (active: boolean) => `flex items-center rounded-lg px-3 text-[14px] transition-colors ${active ? 'bg-fill-strong font-medium' : 'hover:bg-fill'}`;

function NavLink({ to, active, icon, children }: { to: string; active: boolean; icon: ReactNode; children: ReactNode }) {
  return (
    <a href={to} aria-current={active ? 'page' : undefined} className={`${itemClass(active)} gap-2.5 py-1.5`}>
      <span className="text-ink-2">{icon}</span>
      {children}
    </a>
  );
}

function AppLink({ app, active }: { app: App; active: boolean }) {
  const quiet = useLaunched((s) => quietFrom(s.library, app) !== undefined);
  const sent = useLaunched((s) => s.library.sent[app.info.id]);
  const { text, tone } = statusLine(app, { quiet, sent });
  return (
    <a href={link.app(app.info.id)} aria-current={active ? 'page' : undefined} className={`${itemClass(active)} gap-3 py-1.5`}>
      <AppIcon app={app} />
      <span className="min-w-0 flex-1">
        <span className="block truncate leading-tight">{app.info.name}</span>
        <span className="num mt-0.5 block truncate text-[12px] leading-tight font-normal text-ink-2">{text}</span>
      </span>
      {tone === 'ink' ? (
        <span className="flex size-5 shrink-0 items-center justify-center rounded-full bg-ink text-surface" aria-hidden>
          <ArrowDown className="size-3" strokeWidth={2.6} />
        </span>
      ) : (
        tone && <span className={`mr-1.5 size-2 shrink-0 rounded-full ${tone === 'good' ? 'bg-good' : 'bg-critical'}`} aria-hidden />
      )}
    </a>
  );
}
