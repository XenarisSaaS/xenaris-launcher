import { memo, type CSSProperties } from 'react';
import { HEIGHT, WIDTH, pattern } from '../lib/pattern.ts';

/** Le même tracé deux fois : au trait, puis à l'encre. Il ne se redessine que si l'application change. */
const Drawing = memo(function Drawing({ id }: { id: string }) {
  const d = pattern(id);
  const frame = { viewBox: `0 0 ${WIDTH} ${HEIGHT}`, preserveAspectRatio: 'xMaxYMid slice' };
  return (
    <div className="poster-stage">
      <svg {...frame}>
        <path className="poster-plan" d={d} />
      </svg>
      <div className="poster-ink">
        <svg {...frame}>
          <path d={d} />
        </svg>
      </div>
    </div>
  );
});

/**
 * L'affiche d'une application, encrée à `ink` pour cent. Pure image : son état est toujours écrit à côté.
 * `launches` : les « Ouvrir » demandés sous nos yeux ; à chacun, elle s'approche puis se repose. `finished` : les installations
 * finies ; à chacune, un reflet la traverse (voir ui/effects.ts).
 */
export function Poster({ id, ink, className = '', launches = 0, finished = 0 }: { id: string; ink: number; className?: string; launches?: number; finished?: number }) {
  return (
    <div aria-hidden className={`poster ${className}`} data-fx={launches > 0 ? 'launch' : undefined} style={{ '--done': `${ink}%` } as CSSProperties}>
      {/* La clé change : l'animation repart, même si la précédente n'a pas fini. */}
      <Drawing key={launches} id={id} />
      {launches + finished > 0 && <span key={`${launches}-${finished}`} className="poster-sheen" />}
    </div>
  );
}
