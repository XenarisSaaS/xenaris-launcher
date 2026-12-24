import { X } from 'lucide-react';
import { useId, useRef, useState, type SubmitEvent } from 'react';
import { adminOf, useLaunched, useLauncher } from '../app/launcher.ts';
import { go, link } from '../app/route.ts';
import { addressProblem } from '../lib/address.ts';
import { buttonClass, inputClass } from '../lib/classes.ts';
import { Dialog } from '../ui/Dialog.tsx';
import { FieldError, Spinner } from '../ui/Form.tsx';

/** Ajouter une application : une adresse, et c'est tout. */
export function AddDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const id = useId();
  return (
    <Dialog open={open} onClose={onClose} label={id}>
      <div className="p-6">
        <header className="flex items-start justify-between gap-4">
          <h2 id={id} className="title-md">
            Ajouter une application
          </h2>
          <button type="button" onClick={onClose} aria-label="Fermer" className={buttonClass('ghost', '-mt-1 -mr-1 size-8')}>
            <X className="size-4" strokeWidth={2} aria-hidden />
          </button>
        </header>
        {/* Démonté fermé : la fenêtre suivante repart d'un champ vide. */}
        {open && <Form onDone={onClose} />}
      </div>
    </Dialog>
  );
}

function Form({ onDone }: { onDone: () => void }) {
  const launcher = useLauncher();
  const admin = useLaunched(adminOf);
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);

  const refuse = (message: string) => {
    setError(message);
    input.current?.focus();
  };

  const submit = async (e: SubmitEvent) => {
    e.preventDefault();
    if (busy) return;
    const address = input.current?.value.trim() ?? '';
    const problem = addressProblem(address);
    if (problem) return refuse(problem);
    setError(undefined);
    setBusy(true);
    try {
      const { info } = await launcher.add(address);
      onDone();
      go(link.app(info.id));
    } catch (reason) {
      refuse((reason as Error).message);
    }
    setBusy(false);
  };

  return (
    <form onSubmit={(e) => void submit(e)} noValidate className="mt-1">
      <label htmlFor={id} className="block text-[14px] leading-relaxed text-pretty text-ink-2">
        L’adresse d’un dépôt GitHub, ou d’un site.
      </label>
      <input
        ref={input}
        id={id}
        type="text"
        inputMode="url"
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        placeholder="github.com/nom/projet"
        aria-invalid={error ? true : undefined}
        aria-describedby={`${id}-error`}
        onChange={() => error && setError(undefined)}
        className={`mt-4 ${inputClass(error)}`}
      />
      <FieldError id={`${id}-error`}>{error}</FieldError>
      {admin && (
        <p className="mt-3 text-[13px] leading-snug text-pretty text-ink-2">
          Pour toi seulement. Pour tout le monde, passe par l’
          <a href={link.admin} onClick={onDone} className="font-medium text-ink underline decoration-line underline-offset-4 hover:decoration-ink">
            administration
          </a>
          .
        </p>
      )}
      <div className="mt-6 flex justify-end gap-2.5">
        <button type="button" onClick={onDone} className={buttonClass('secondary', 'h-11 px-5 text-[15px]')}>
          Annuler
        </button>
        <button type="submit" aria-disabled={busy} className={buttonClass('primary', 'h-11 min-w-28 px-5 text-[15px]')}>
          {busy && <Spinner />}
          {busy ? 'Recherche' : 'Ajouter'}
        </button>
      </div>
    </form>
  );
}
