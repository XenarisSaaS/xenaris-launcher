/**
 * L'affiche d'une application : un motif géométrique tiré de son identifiant, toujours le même, sans aucune image.
 * Tout est en formes fermées, dans un seul tracé : au trait, c'est un plan ; rempli, c'est l'affiche.
 */
export const WIDTH = 1600;
export const HEIGHT = 900;

/** FNV-1a : deux identifiants proches (xensecure, xensecure-serveur) donnent des motifs sans rapport. */
export function hash(text: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 0x01000193);
  h = Math.imul(h ^ (h >>> 16), 0x45d9f3b);
  return (h ^ (h >>> 16)) >>> 0;
}

/** Tirages reproductibles (mulberry32) */
function dice(seed: number): () => number {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296;
  };
}

type Draw = (random: () => number) => string;

const n = (value: number) => Math.round(value * 10) / 10;
const between = (random: () => number, min: number, max: number) => min + random() * (max - min);
const pick = <T>(random: () => number, items: readonly T[]): T => items[Math.floor(random() * items.length)]!;

/** Un anneau, ou un morceau d'anneau, d'un angle à l'autre (en radians, moins d'un tour). */
function ring(cx: number, cy: number, inner: number, outer: number, from: number, to: number): string {
  const large = to - from > Math.PI ? 1 : 0;
  const at = (r: number, angle: number) => `${n(cx + r * Math.cos(angle))} ${n(cy + r * Math.sin(angle))}`;
  return `M${at(outer, from)}A${n(outer)} ${n(outer)} 0 ${large} 1 ${at(outer, to)}L${at(inner, to)}A${n(inner)} ${n(inner)} 0 ${large} 0 ${at(inner, from)}Z`;
}

/** Carreaux d'arcs concentriques, tournés au hasard : là où deux carreaux s'accordent, la bande continue. */
const labyrinth: Draw = (random) => {
  const side = pick(random, [225, 300]);
  const bands = side === 300 ? 6 : 5;
  const step = side / bands;
  let d = '';
  for (let x = 0; x < WIDTH; x += side) {
    for (let y = 0; y < HEIGHT; y += side) {
      const corner = Math.floor(random() * 4);
      const cx = x + (corner === 1 || corner === 2 ? side : 0);
      const cy = y + (corner >= 2 ? side : 0);
      const from = (corner * Math.PI) / 2;
      for (let i = 0; i < bands; i++) d += ring(cx, cy, (i + 0.25) * step, (i + 0.75) * step, from, from + Math.PI / 2);
    }
  }
  return d;
};

/** Bandes ondulées dont l'épaisseur respire : l'œil y voit un relief. */
const waves: Draw = (random) => {
  const count = 22;
  const gap = (HEIGHT * 1.3) / count;
  const [a, b] = [between(random, 0.0028, 0.0042), between(random, 0.0065, 0.009)];
  const [p, q] = [random() * 6.3, random() * 6.3];
  const lean = between(random, 0.12, 0.2) * pick(random, [-1, 1]);
  const swell = between(random, 48, 72);
  const at = (x: number, row: number) => {
    const y = -HEIGHT * 0.15 + row * gap + swell * Math.sin(x * a + p + row * lean) + swell * 0.35 * Math.sin(x * b + q - row * lean * 0.7);
    return { y, thick: gap * (0.42 + 0.34 * Math.sin(x * a * 1.4 + q + row * lean * 1.8)) };
  };
  let d = '';
  for (let row = 0; row < count; row++) {
    const top: string[] = [];
    const bottom: string[] = [];
    for (let x = -40; x <= WIDTH + 40; x += 28) {
      const { y, thick } = at(x, row);
      top.push(`${x} ${n(y - thick / 2)}`);
      bottom.unshift(`${x} ${n(y + thick / 2)}`);
    }
    d += `M${top.join('L')}L${bottom.join('L')}Z`;
  }
  return d;
};

/** Trame de points : deux ondes se croisent, leur rencontre grossit le grain. */
const halftone: Draw = (random) => {
  const step = 40;
  const sources = [0, 1].map(() => ({ x: between(random, WIDTH * 0.35, WIDTH), y: between(random, 0, HEIGHT), k: between(random, 0.011, 0.017) }));
  let d = '';
  for (let row = 0; row * step * 0.5 < HEIGHT + step; row++) {
    const y = row * step * 0.5;
    for (let x = row % 2 ? step / 2 : 0; x < WIDTH + step; x += step) {
      const wave = sources.reduce((sum, s) => sum + Math.cos(Math.hypot(x - s.x, y - s.y) * s.k), 0) / 2;
      const r = n(step * 0.34 * Math.max(0.1, 0.5 + wave * 0.5));
      d += `M${n(x - r)} ${y}a${r} ${r} 0 1 0 ${n(2 * r)} 0a${r} ${r} 0 1 0 ${n(-2 * r)} 0Z`;
    }
  }
  return d;
};

/** Orbites : des anneaux interrompus autour d'un même point, chacun à son angle. */
const orbits: Draw = (random) => {
  const cx = between(random, WIDTH * 0.62, WIDTH * 0.78);
  const cy = between(random, HEIGHT * 0.36, HEIGHT * 0.62);
  const step = 44;
  let d = ring(cx, cy, 0.1, step * 0.55, 0, Math.PI) + ring(cx, cy, 0.1, step * 0.55, Math.PI, Math.PI * 2);
  let turn = random() * 6.3;
  for (let i = 1; i < 26; i++) {
    const parts = 1 + Math.floor(random() * 3);
    turn += between(random, 0.5, 1.3);
    for (let part = 0; part < parts; part++) {
      const from = turn + (part * Math.PI * 2) / parts;
      d += ring(cx, cy, i * step, i * step + step * 0.56, from, from + ((Math.PI * 2) / parts) * between(random, 0.45, 0.86));
    }
  }
  return d;
};

/** Damier bombé : une grille inclinée passe sur une sphère, qui grossit son centre et tasse ses bords. */
const sphere: Draw = (random) => {
  const step = 72;
  const radius = between(random, 340, 430);
  const cx = between(random, WIDTH * 0.62, WIDTH * 0.76);
  const cy = between(random, HEIGHT * 0.4, HEIGHT * 0.6);
  const tilt = between(random, 0.12, 0.6) * pick(random, [-1, 1]);
  const [cos, sin] = [Math.cos(tilt), Math.sin(tilt)];
  const at = (u: number, v: number) => {
    const [x, y] = [u * cos - v * sin, u * sin + v * cos];
    const d = Math.hypot(x, y);
    const k = d > 0 && d < radius ? (radius * Math.sin((d / radius) * (Math.PI / 2))) / d : 1;
    return [cx + x * k, cy + y * k] as const;
  };
  let d = '';
  const reach = Math.ceil(Math.hypot(WIDTH, HEIGHT) / step);
  for (let i = -reach; i < reach; i++) {
    for (let j = -reach; j < reach; j++) {
      if ((i + j) % 2) continue;
      const corners = [[i, j], [i + 1, j], [i + 1, j + 1], [i, j + 1], [i, j]] as const;
      const [mx, my] = at((i + 0.5) * step, (j + 0.5) * step);
      if (mx < -step || my < -step || mx > WIDTH + step || my > HEIGHT + step) continue;
      // Loin de la sphère les côtés sont droits ; dessus, douze segments suivent la courbe.
      const parts = Math.hypot(mx - cx, my - cy) < radius + step ? 12 : 1;
      const points: string[] = [];
      for (let c = 0; c < 4; c++) {
        const [[u0, v0], [u1, v1]] = [corners[c]!, corners[c + 1]!];
        for (let s = 0; s < parts; s++) {
          const [x, y] = at((u0 + ((u1 - u0) * s) / parts) * step, (v0 + ((v1 - v0) * s) / parts) * step);
          points.push(`${n(x)} ${n(y)}`);
        }
      }
      d += `M${points.join('L')}Z`;
    }
  }
  return d;
};

export const DRAWINGS: readonly Draw[] = [labyrinth, waves, halftone, orbits, sphere];

export function pattern(id: string): string {
  const seed = hash(id);
  return DRAWINGS[seed % DRAWINGS.length]!(dice(seed));
}

/** Pour une page de choix ou un test : un dessin donné, avec le tirage de cet identifiant. */
export const draw = (index: number, id: string) => DRAWINGS[index]!(dice(hash(id)));
