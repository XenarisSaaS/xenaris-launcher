import { useCallback, useEffect, useId, useRef, useState, type SubmitEvent } from 'react';
import type { Settings } from '../contrat.ts';
import { useLaunched, useLauncher } from '../app/launcher.ts';
import { buttonClass, inputClass } from '../lib/classes.ts';
import { FieldError, Section, Spinner, Toggle } from '../ui/Form.tsx';
import { Broken, Skeleton, Waiting } from '../ui/States.tsx';

export function SettingsPage() {
  const launcher = useLauncher();
  const settings = useLaunched((s) => s.settings);
  const [error, setError] = useState<string>();

  const load = useCallback(() => {
    launcher.loadSettings().then(
      () => setError(undefined),
      (reason: Error) => setError(reason.message),
    );
  }, [launcher]);

  // Relus à chaque visite : le démarrage avec l'ordinateur se change aussi dans les paramètres du système.
  useEffect(load, [load]);

  return (
    <div className="mx-auto max-w-350 px-5 pt-9 pb-16 sm:px-8 lg:px-10 lg:pt-16">
      <title>Réglages, Xenaris Launcher</title>
      <h1 tabIndex={-1} className="title-xl">
        Réglages
      </h1>
      <div className="mt-8 max-w-2xl space-y-9">
        {settings ? (
          <Loaded settings={settings} />
        ) : error ? (
          <Broken title="Les réglages ne s’ouvrent pas" message={error} onRetry={load} />
        ) : (
          <Waiting label="Chargement des réglages" className="space-y-9">
            <Skeleton className="h-40" />
            <Skeleton className="h-32" />
          </Waiting>
        )}
      </div>
    </div>
  );
}

function Loaded({ settings }: { settings: Settings }) {
  const launcher = useLauncher();
  return (
    <>
      <Section title="Fonctionnement">
        <Toggle
          label="Mises à jour automatiques"
          hint="Une nouvelle version s’installe seule, dès que l’application est fermée. Un serveur Docker redémarre quelques secondes."
          checked={settings.autoUpdate}
          onChange={(autoUpdate) => launcher.saveSettings({ autoUpdate })}
        />
        <Toggle
          label="Démarrer avec l’ordinateur"
          hint="Le launcher s’ouvre avec ta session : tes applications sont à jour quand tu arrives."
          checked={settings.startWithComputer}
          onChange={(startWithComputer) => launcher.saveSettings({ startWithComputer })}
        />
      </Section>

      <Section title="GitHub">
        <Token saved={settings.hasToken} />
      </Section>

      <Section title="Sur cet ordinateur">
        <dl className="divide-y divide-line text-[15px]">
          <div className="flex flex-wrap justify-between gap-x-6 gap-y-1 px-5 py-4">
            <dt className="text-ink-2">Dossier des applications</dt>
            <dd className="min-w-0 font-medium wrap-anywhere select-text">{settings.folder}</dd>
          </div>
          <div className="flex flex-wrap justify-between gap-x-6 gap-y-1 px-5 py-4">
            <dt className="text-ink-2">Version du launcher</dt>
            <dd className="font-medium select-text">{settings.version}</dd>
          </div>
        </dl>
      </Section>
    </>
  );
}

/** Le jeton GitHub : il s'écrit, se remplace et s'oublie, mais ne se relit jamais. Sa valeur ne passe pas par l'état de React. */
function Token({ saved }: { saved: boolean }) {
  const launcher = useLauncher();
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const change = useRef<HTMLButtonElement>(null);
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const open = editing || !saved;

  const send = async (token: string) => {
    setBusy(true);
    setError(undefined);
    try {
      await launcher.saveToken(token);
      if (input.current) input.current.value = '';
      setEditing(false);
      // Le champ disparaît : le focus passe à ce qui le remplace.
      requestAnimationFrame(() => (token ? change : input).current?.focus());
    } catch (reason) {
      setError((reason as Error).message);
      input.current?.focus();
    }
    setBusy(false);
  };

  const submit = (e: SubmitEvent) => {
    e.preventDefault();
    if (busy) return;
    const token = input.current?.value.trim() ?? '';
    if (token) void send(token);
    else {
      setError('Colle un jeton avant d’enregistrer.');
      input.current?.focus();
    }
  };

  return (
    <div className="px-5 py-4">
      <h3 className="text-[15px] font-medium">Jeton d’accès</h3>
      <p id={`${id}-hint`} className="mt-0.5 max-w-[60ch] text-[13px] leading-snug text-pretty text-ink-2">
        Il sert à télécharger les applications de tes dépôts privés. Il reste dans le coffre de ton système et ne part que vers GitHub.
      </p>
      {open ? (
        <form onSubmit={submit} noValidate className="mt-3.5">
          <div className="flex flex-wrap gap-2.5">
            <input
              ref={input}
              type="password"
              aria-label="Jeton GitHub"
              autoComplete="off"
              spellCheck={false}
              placeholder="github_pat_…"
              aria-invalid={error ? true : undefined}
              aria-describedby={`${id}-hint ${id}-error`}
              onChange={() => error && setError(undefined)}
              className={`flex-1 basis-56 ${inputClass(error)}`}
            />
            <button type="submit" aria-disabled={busy} className={buttonClass('primary', 'h-11 px-5 text-[15px]')}>
              {busy && <Spinner />}
              Enregistrer
            </button>
            {editing && (
              <button type="button" onClick={() => setEditing(false)} className={buttonClass('secondary', 'h-11 px-5 text-[15px]')}>
                Annuler
              </button>
            )}
          </div>
        </form>
      ) : (
        <div className="mt-3.5 flex flex-wrap items-center justify-between gap-3">
          <p className="flex items-center gap-2 text-[14px]">
            <span className="size-2 rounded-full bg-good" aria-hidden />
            Un jeton est enregistré
          </p>
          <div className="flex gap-2">
            <button
              ref={change}
              type="button"
              onClick={() => {
                setEditing(true);
                requestAnimationFrame(() => input.current?.focus());
              }}
              className={buttonClass('secondary')}
            >
              Remplacer
            </button>
            <button type="button" aria-disabled={busy} onClick={() => !busy && void send('')} className={buttonClass('ghost')}>
              Oublier
            </button>
          </div>
        </div>
      )}
      <FieldError id={`${id}-error`}>{error}</FieldError>
    </div>
  );
}
