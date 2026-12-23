import { useId } from 'react';
import { buttonClass } from '../lib/classes.ts';
import { Dialog } from './Dialog.tsx';

/** Avant ce qui ne se défait pas. « Annuler » a le focus : un Entrée réflexe ne supprime rien. */
export function ConfirmDialog({ open, onClose, onConfirm, title, message, confirm }: { open: boolean; onClose: () => void; onConfirm: () => void; title: string; message: string; confirm: string }) {
  const id = useId();
  return (
    <Dialog open={open} onClose={onClose} label={id} alert>
      <div className="px-6 pt-7 pb-5 text-center">
        <h2 id={id} className="text-[17px] leading-snug font-semibold tracking-[-0.015em] text-balance">
          {title}
        </h2>
        <p className="mx-auto mt-2 max-w-[38ch] text-[14px] leading-relaxed text-pretty text-ink-2">{message}</p>
        <div className="mt-6 grid grid-cols-2 gap-2.5">
          {/* Le premier bouton d'un <dialog> reçoit le focus à l'ouverture. */}
          <button type="button" onClick={onClose} className={buttonClass('secondary', 'h-11 px-4 text-[15px]')}>
            Annuler
          </button>
          <button
            type="button"
            onClick={() => {
              onClose();
              onConfirm();
            }}
            className={buttonClass('danger', 'h-11 px-4 text-[15px]')}
          >
            {confirm}
          </button>
        </div>
      </div>
    </Dialog>
  );
}
