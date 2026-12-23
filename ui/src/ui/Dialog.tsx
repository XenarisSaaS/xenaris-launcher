import { useEffect, useRef, type ReactNode } from 'react';

/**
 * Fenêtre modale : <dialog> natif (focus piégé, Échap, retour du focus à ce qui l'a ouverte).
 * Entrée et sortie en CSS : la fermer pendant qu'elle s'ouvre la fait repartir d'où elle en est.
 */
export function Dialog({ open, onClose, label, alert = false, children }: { open: boolean; onClose: () => void; label: string; alert?: boolean; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog || open === dialog.open) return;
    if (!open) return dialog.close();
    dialog.showModal();
    // Le navigateur choisit le premier bouton, souvent la croix : le champ à remplir passe avant.
    dialog.querySelector('input')?.focus();
  }, [open]);

  return (
    // Un clic sur le fond ferme aussi ; au clavier, Échap fait la même chose.
    // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions
    <dialog
      ref={ref}
      role={alert ? 'alertdialog' : undefined}
      aria-labelledby={label}
      onClose={onClose}
      onClick={(e) => e.target === ref.current && ref.current.close()}
      className="dialog m-auto w-[calc(100%-2rem)] max-w-md rounded-[22px] bg-surface p-0 text-ink"
    >
      {children}
    </dialog>
  );
}
