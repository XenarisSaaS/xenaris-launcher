import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { AddDialog } from '../pages/AddDialog.tsx';
import { AdminPage } from '../pages/AdminPage.tsx';
import { AppPage } from '../pages/AppPage.tsx';
import { LibraryPage } from '../pages/LibraryPage.tsx';
import { SettingsPage } from '../pages/SettingsPage.tsx';
import { Logo } from '../ui/icons.tsx';
import { useLaunched, useLauncher } from './launcher.ts';
import { calmTransitions, link, parseRoute, useHash } from './route.ts';
import { Sidebar } from './Sidebar.tsx';

/** La fenêtre : la barre à gauche (ou derrière un bouton quand la place manque), la page à droite. */
export function Shell() {
  const launcher = useLauncher();
  const hash = useHash();
  const route = parseRoute(hash);
  const [menu, setMenu] = useState(false);
  const [adding, setAdding] = useState(false);
  const main = useRef<HTMLElement>(null);
  const drawer = useRef<HTMLElement>(null);
  const opener = useRef<HTMLButtonElement>(null);

  // Nouvelle page : on repart du haut, et le lecteur d'écran lit son titre. Rien au premier affichage.
  // Avant l'image suivante : la transition entre deux pages (route.ts) photographie la nouvelle déjà remontée.
  const shown = useRef(hash);
  useLayoutEffect(() => {
    if (shown.current === hash) return;
    const left = parseRoute(shown.current);
    shown.current = hash;
    // La page quittée a été vue : une mise à jour faite toute seule n'est plus une nouvelle.
    if (left.page === 'app') launcher.read(left.id);
    setMenu(false);
    window.scrollTo(0, 0);
    main.current?.querySelector('h1')?.focus({ preventScroll: true });
  }, [hash, launcher]);

  useEffect(() => {
    calmTransitions(menu);
    if (!menu) return;
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setMenu(false);
    document.addEventListener('keydown', onKey);
    const back = opener.current;
    const panel = drawer.current;
    document.body.classList.add('overflow-hidden');
    panel?.querySelector<HTMLElement>('nav a')?.focus();
    return () => {
      document.removeEventListener('keydown', onKey);
      document.body.classList.remove('overflow-hidden');
      // Refermé sans changer de page : le focus revient au bouton du menu.
      if (panel?.contains(document.activeElement)) back?.focus();
    };
  }, [menu]);

  const add = () => {
    setMenu(false);
    setAdding(true);
  };

  return (
    <>
      <button
        type="button"
        onClick={() => main.current?.querySelector('h1')?.focus()}
        className="fixed top-3 left-3 z-60 -translate-y-20 rounded-full bg-ink px-4 py-2 text-[14px] font-semibold text-surface focus:translate-y-0"
      >
        Aller au contenu
      </button>

      <aside className="sidebar-material fixed inset-y-0 left-0 z-30 hidden w-66 border-r border-line md:block">
        <Sidebar route={route} onAdd={add} />
      </aside>

      {/* Fenêtre étroite : barre du haut, et la même colonne qui glisse depuis la gauche */}
      <header inert={menu} className="glass sticky top-0 z-30 flex h-12 items-center gap-2 border-b border-line px-3 md:hidden">
        <button ref={opener} type="button" onClick={() => setMenu(true)} aria-label="Ouvrir le menu" aria-expanded={menu} className="pressable flex size-9 items-center justify-center rounded-full hover:bg-fill">
          <svg viewBox="0 0 18 18" className="size-4.5" aria-hidden>
            <path d="M2.5 5h13M2.5 9h13M2.5 13h13" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
          </svg>
        </button>
        <a href={link.library} className="reach flex items-center gap-2 text-[15px] font-semibold tracking-[-0.01em]">
          <Logo className="size-6" />
          Xenaris Launcher
        </a>
      </header>
      <div
        aria-hidden
        onClick={() => setMenu(false)}
        className={`fixed inset-0 z-40 bg-black/30 transition-opacity duration-300 md:hidden ${menu ? 'opacity-100' : 'pointer-events-none opacity-0'}`}
      />
      <aside
        ref={drawer}
        aria-label="Menu"
        inert={!menu}
        className={`sidebar-material sidebar-over fixed inset-y-0 left-0 z-50 w-66 transition-[transform,box-shadow] duration-300 ease-settle md:hidden ${
          menu ? 'translate-x-0 shadow-[0_0_40px_rgb(0_0_0/0.2)]' : '-translate-x-full'
        }`}
      >
        <Sidebar route={route} onAdd={add} />
      </aside>

      <main ref={main} inert={menu} className="md:pl-66">
        {route.page === 'library' && <LibraryPage onAdd={add} />}
        {route.page === 'settings' && <SettingsPage />}
        {route.page === 'admin' && <AdminPage />}
        {route.page === 'app' && <AppPage key={route.id} id={route.id} />}
      </main>

      <AddDialog open={adding} onClose={() => setAdding(false)} />
      <Announcer />
    </>
  );
}

/** Une seule voix pour les lecteurs d'écran : étapes, quarts du téléchargement, échecs. */
function Announcer() {
  const said = useLaunched((s) => s.library.said);
  return (
    <p role="status" className="sr-only">
      {said}
    </p>
  );
}
