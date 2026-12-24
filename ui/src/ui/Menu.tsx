import { useId, useRef, type KeyboardEvent, type ReactNode, type ToggleEvent } from 'react';

export interface MenuItem {
  label: string;
  icon: ReactNode;
  onSelect: () => void;
  destructive?: boolean;
  /** Pourquoi on ne peut pas s'en servir maintenant */
  blocked?: string;
}

const WIDTH = 256;
const MARGIN = 8;

/**
 * Un bouton et son menu : popover natif (clic ailleurs, Échap, retour du focus). Il naît sous son bouton, ou au-dessus s'il n'y a pas la place.
 * Clavier : flèches, Début, Fin, Entrée.
 */
export function Menu({ label, items, className, children }: { label: string; items: MenuItem[]; className: string; children: ReactNode }) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);

  // Placé avant d'apparaître : la hauteur se déduit des lignes, sans mesure ni saut.
  const place = (e: ToggleEvent) => {
    if (e.newState !== 'open' || !trigger.current || !menu.current) return;
    const box = trigger.current.getBoundingClientRect();
    const line = matchMedia('(pointer: coarse)').matches ? 44 : 36;
    const height = 10 + items.reduce((sum, item) => sum + (item.blocked ? 52 : line), 0);
    const left = Math.max(MARGIN, Math.min(box.left, window.innerWidth - WIDTH - MARGIN));
    const below = box.bottom + MARGIN + height < window.innerHeight || box.top < height;
    Object.assign(menu.current.style, {
      left: `${left}px`,
      top: below ? `${box.bottom + MARGIN}px` : 'auto',
      bottom: below ? 'auto' : `${window.innerHeight - box.top + MARGIN}px`,
      transformOrigin: `${box.left + box.width / 2 - left}px ${below ? '0' : '100%'}`,
    });
  };

  const entries = () => [...(menu.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [])];

  const onKeyDown = (e: KeyboardEvent) => {
    const list = entries();
    const at = list.indexOf(document.activeElement as HTMLButtonElement);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: list.length - 1 }[e.key];
    if (e.key === 'Tab') menu.current?.hidePopover();
    if (to === undefined) return;
    e.preventDefault();
    list[(to + list.length) % list.length]?.focus();
  };

  return (
    <>
      {/* Pas de `title` : WebKitGTK laisse l'infobulle par-dessus le menu ouvert. */}
      <button ref={trigger} type="button" popoverTarget={id} aria-haspopup="menu" aria-label={label} className={className}>
        {children}
      </button>
      <div
        ref={menu}
        id={id}
        popover="auto"
        role="menu"
        tabIndex={-1}
        aria-label={label}
        onBeforeToggle={place}
        onToggle={(e) => e.newState === 'open' && entries()[0]?.focus()}
        onKeyDown={onKeyDown}
        className="menu w-64"
      >
        {items.map((item) => (
          <button
            key={item.label}
            type="button"
            role="menuitem"
            aria-disabled={item.blocked ? true : undefined}
            onPointerEnter={(e) => e.currentTarget.focus({ preventScroll: true })}
            onClick={() => {
              if (item.blocked) return;
              menu.current?.hidePopover();
              item.onSelect();
            }}
            className={`menu-item flex w-full items-center gap-2.5 rounded-[9px] px-2.5 text-left text-[14px] ${item.blocked ? 'h-13' : 'h-9'} ${item.destructive && !item.blocked ? 'text-[#ff8078]' : ''}`}
          >
            <span className={`flex size-4 shrink-0 items-center justify-center ${item.blocked ? 'opacity-50' : ''}`} aria-hidden>
              {item.icon}
            </span>
            <span className="min-w-0">
              <span className={`block truncate ${item.blocked ? 'text-white/60' : ''}`}>{item.label}</span>
              {item.blocked && <span className="block truncate text-[12px] text-white/70">{item.blocked}</span>}
            </span>
          </button>
        ))}
      </div>
    </>
  );
}
