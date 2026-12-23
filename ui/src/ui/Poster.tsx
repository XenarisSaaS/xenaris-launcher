import { memo, type CSSProperties } from 'react';
import { HEIGHT, WIDTH, pattern } from '../lib/pattern.ts';

/** Le même tracé deux fois : au trait, puis à l'encre. Il ne se redessine que si l'application change. */
const Drawing = memo(function Drawing({ id }: { id: string }) {
  const d = pattern(id);
  const frame = { viewBox: `0 0 ${WIDTH} ${HEIGHT}`, preserveAspectRatio: 'xMaxYMid slice' };
  return (
    <>
      <svg {...frame}>
        <path className="poster-plan" d={d} />
      </svg>
      <div className="poster-ink">
        <svg {...frame}>
          <path d={d} />
        </svg>
      </div>
    </>
  );
});

/** L'affiche d'une application, encrée à `ink` pour cent. Pure image : son état est toujours écrit à côté. */
export function Poster({ id, ink, className = '' }: { id: string; ink: number; className?: string }) {
  return (
    <div aria-hidden className={`poster ${className}`} style={{ '--done': `${ink}%` } as CSSProperties}>
      <Drawing id={id} />
    </div>
  );
}
