/**
 * L'ouverture du launcher, jouée une fois par lancement. Le début est en CSS (public/ouverture.css) : le X s'assemble
 * dès la première image, pendant que le programme se charge. Ici, la fin : le logo rejoint sa place dans la barre et
 * l'écran laisse voir la bibliothèque, dans le même mouvement.
 */
import { spring } from '../lib/spring.ts';

/** Ce qu'il faut savoir d'une animation en cours pour dire quand elle finit. */
export interface Timing {
  /** Millisecondes écoulées ; null : pas encore partie */
  currentTime: number | null;
  /** Millisecondes, délai compris */
  endTime: number;
}

/**
 * Le temps à laisser à l'assemblage du logo avant de partir, en millisecondes. Zéro s'il a fini : une interface prête
 * n'attend jamais l'ouverture, elle ne fait que la laisser finir.
 */
export function introLeft(timings: Timing[]): number {
  return Math.max(0, ...timings.map(({ currentTime, endTime }) => (Number.isFinite(endTime) ? endTime - (currentTime ?? 0) : 0)));
}

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** Le déplacement qui amène le rond du milieu de l'écran sur le logo de la barre : centre sur centre, à sa taille. */
export function flight(from: Box, to: Box): { x: number; y: number; scale: number } {
  return {
    x: to.left + to.width / 2 - (from.left + from.width / 2),
    y: to.top + to.height / 2 - (from.top + from.height / 2),
    scale: from.width > 0 ? to.width / from.width : 1,
  };
}

/** Le logo de la barre qui est à l'écran : colonne de gauche, ou barre du haut d'une fenêtre étroite. */
function findBrand(): HTMLElement | undefined {
  return [...document.querySelectorAll<HTMLElement>('[data-brand]')].find((brand) => {
    const { width, right, bottom } = brand.getBoundingClientRect();
    return width > 0 && right > 0 && bottom > 0;
  });
}

const frame = () => new Promise<void>((done) => requestAnimationFrame(() => done()));
const SEEN = 'xenaris.ouvert';
/** Passé ce délai sans interface à l'écran, l'ouverture s'efface quand même : elle ne cache jamais une panne. */
const PATIENCE = 3000;
/** Mouvement réduit : un fondu, rien d'autre. */
const FADE = 180;

/** À appeler une fois l'interface confiée à React. Ne rejette jamais : au pire, l'ouverture disparaît d'un coup. */
export async function playOpening(): Promise<void> {
  const root = document.documentElement;
  const overlay = document.getElementById('opening');
  if (!overlay || !root.classList.contains('opening')) return;
  const sheet = overlay.querySelector<HTMLElement>('.opening-sheet');
  const disc = overlay.querySelector<HTMLElement>('.opening-disc');
  const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
  try {
    // React dessine dans la foulée : une ou deux images, pas plus.
    const limit = performance.now() + PATIENCE;
    let brand = findBrand();
    while (!brand && performance.now() < limit) {
      await frame();
      brand = findBrand();
    }
    const left = introLeft(overlay.getAnimations({ subtree: true }).map((animation) => ({ currentTime: animation.currentTime as number | null, endTime: Number(animation.effect?.getComputedTiming().endTime) })));
    if (left > 0) await new Promise((done) => setTimeout(done, left));

    // Les listes en attente (index.css, `.rise`) partent maintenant, sous l'écran qui s'efface.
    root.classList.remove('opening');
    overlay.style.display = 'grid';
    if (!sheet || !disc || !brand || reduced || !('animate' in disc)) {
      await overlay.animate({ opacity: [1, 0] }, { duration: FADE, easing: 'ease-out', fill: 'forwards' }).finished;
      return;
    }

    // Le vrai logo attend le sien, caché : il n'y en a jamais deux à l'écran.
    root.classList.add('opening-flight');
    const { x, y, scale } = flight(disc.getBoundingClientRect(), brand.getBoundingClientRect());
    // Sans dépassement : personne n'a lancé ce logo, il se pose.
    const { easing, duration } = spring(1, 0.38);
    const smooth = CSS.supports('animation-timing-function', 'linear(0, 1)') ? easing : 'cubic-bezier(0.32, 0.72, 0, 1)';
    sheet.animate({ opacity: [1, 0] }, { duration: duration * 0.8, easing: 'cubic-bezier(0.25, 0.1, 0.25, 1)', fill: 'forwards' });
    await disc.animate({ transform: ['none', `translate(${x}px, ${y}px) scale(${scale})`] }, { duration, easing: smooth, fill: 'forwards' }).finished;
  } catch {
    // Un moteur sans Web Animations, une animation coupée : la fin ci-dessous suffit.
  } finally {
    root.classList.remove('opening', 'opening-flight');
    overlay.remove();
    try {
      sessionStorage.setItem(SEEN, '1');
    } catch {
      // Pas de stockage : elle se rejouera si la page est rechargée.
    }
  }
}
