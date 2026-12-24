import { useCallback, useEffect, useId, useRef, useState, type SubmitEvent } from 'react';
import type { Settings } from '../contrat.ts';
import { useLaunched, useLauncher } from '../app/launcher.ts';
import { buttonClass, inputClass } from '../lib/classes.ts';
import { mobile } from '../pont.ts';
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
          hint={
            mobile
              ? 'Une nouvelle version s’installe seule quand Android le permet, en Wi-Fi. Sinon, elle t’attend dans la bibliothèque.'
              : 'Une nouvelle version s’installe seule, dès que l’application est fermée. Un serveur Docker redémarre quelques secondes.'
          }
          checked={settings.autoUpdate}
          onChange={(autoUpdate) => launcher.saveSettings({ autoUpdate })}
        />
        {!mobile && (
          <Toggle
            label="Démarrer avec l’ordinateur"
            hint="Le launcher s’ouvre avec ta session : tes applications sont à jour quand tu arrives."
            checked={settings.startWithComputer}
            onChange={(startWithComputer) => launcher.saveSettings({ startWithComputer })}
          />
        )}
      </Section>

      <Section title="Compte GitHub">
        <AccountCard account={settings.account} />
      </Section>

      <Section title={mobile ? 'Sur ce téléphone' : 'Sur cet ordinateur'}>
        <dl className="divide-y divide-line text-[15px]">
          {!mobile && (
            <div className="flex flex-wrap justify-between gap-x-6 gap-y-1 px-5 py-4">
              <dt className="text-ink-2">Dossier des applications</dt>
              <dd className="min-w-0 font-medium wrap-anywhere select-text">{settings.folder}</dd>
            </div>
          )}
          <div className="flex flex-wrap justify-between gap-x-6 gap-y-1 px-5 py-4">
            <dt className="text-ink-2">Version du launcher</dt>
            <dd className="font-medium select-text">{settings.version}</dd>
          </div>
        </dl>
      </Section>
    </>
  );
}

/** Le compte GitHub : se connecter, voir qui l'est, se déconnecter. */
function AccountCard({ account }: { account: Settings['account'] }) {
  const launcher = useLauncher();
  const connection = useLaunched((s) => s.connection);
  const [error, setError] = useState<string>();
  const step = typeof connection === 'object' ? connection : {};
  const refusal = 'error' in step ? step.error : error;

  if (account) {
    const leave = () => launcher.saveToken('').then(() => setError(undefined), (reason: Error) => setError(reason.message));
    return (
      <div className="px-5 py-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0">
            <p className="flex items-center gap-2 text-[15px] font-medium">
              <span className="size-2 shrink-0 rounded-full bg-good" aria-hidden />
              <span className="truncate">{account.login}</span>
            </p>
            <p className="mt-0.5 text-[13px] leading-snug text-ink-2">
              {account.admin ? 'Administrateur : tu ajoutes, modifies et retires les applications pour tout le monde.' : 'Connecté : les applications où tu es invité s’installent.'}
            </p>
          </div>
          <button type="button" onClick={() => void leave()} className={buttonClass('ghost')}>
            Se déconnecter
          </button>
        </div>
        <FieldError id="account-error">{refusal}</FieldError>
      </div>
    );
  }

  return (
    <div className="px-5 py-4">
      <p className="max-w-[60ch] text-[13px] leading-snug text-pretty text-ink-2">
        Connecte-toi pour installer les applications réservées aux invités. La connexion reste dans le coffre de ton système et ne part que vers GitHub.
      </p>
      {'code' in step && step.code && step.page ? (
        <Code code={step.code} page={step.page} />
      ) : 'page' in step && step.page ? (
        <Token page={step.page} />
      ) : (
        <>
          <button type="button" onClick={() => connection !== 'busy' && void launcher.connect()} aria-disabled={connection === 'busy'} className={buttonClass('primary', 'mt-3.5 h-11 px-5 text-[15px]')}>
            {connection === 'busy' && <Spinner />}
            Se connecter avec GitHub
          </button>
          <FieldError id="account-error">{refusal}</FieldError>
        </>
      )}
    </div>
  );
}

/** Le code à taper sur GitHub. La suite arrive toute seule. */
function Code({ code, page }: { code: string; page: string }) {
  const launcher = useLauncher();
  const open = () => {
    // Le presse-papiers peut être refusé : le code reste à l'écran.
    void navigator.clipboard?.writeText(code).catch(() => {});
    launcher.openGithub(page);
  };
  return (
    <div className="mt-4">
      <p className="text-[15px]">Tape ce code sur GitHub :</p>
      <p className="num mt-1.5 text-[34px] leading-none font-semibold tracking-[0.06em] select-text">{code}</p>
      <div className="mt-4 flex flex-wrap items-center gap-2.5">
        <button type="button" onClick={open} className={buttonClass('primary', 'h-11 px-5 text-[15px]')}>
          Copier et ouvrir GitHub
        </button>
        <button type="button" onClick={launcher.closeConnection} className={buttonClass('secondary', 'h-11 px-5 text-[15px]')}>
          Annuler
        </button>
        <span role="status" className="flex items-center gap-2 text-[13px] text-ink-2">
          <Spinner className="size-3.5" />
          En attente de GitHub
        </span>
      </div>
    </div>
  );
}

/** Un jeton à créer puis à coller. Il s'écrit et s'oublie, mais ne se relit jamais : sa valeur ne passe pas par l'état de React. */
function Token({ page }: { page: string }) {
  const launcher = useLauncher();
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();

  const refuse = (message: string) => {
    setError(message);
    input.current?.focus();
  };
  const submit = async (e: SubmitEvent) => {
    e.preventDefault();
    if (busy) return;
    const token = input.current?.value.trim() ?? '';
    if (!token) return refuse('Colle le jeton avant de te connecter.');
    setBusy(true);
    setError(undefined);
    try {
      await launcher.saveToken(token);
    } catch (reason) {
      refuse((reason as Error).message);
    }
    setBusy(false);
  };

  return (
    <form onSubmit={(e) => void submit(e)} noValidate className="mt-4">
      <p className="text-[15px]">
        <button type="button" onClick={() => launcher.openGithub(page)} className="reach font-medium underline decoration-line underline-offset-4 hover:decoration-ink">
          Crée un jeton sur GitHub
        </button>
        , puis colle-le ici :
      </p>
      <div className="mt-3 flex flex-wrap gap-2.5">
        <input
          ref={input}
          type="password"
          aria-label="Jeton GitHub"
          autoComplete="off"
          spellCheck={false}
          placeholder="ghp_…"
          aria-invalid={error ? true : undefined}
          aria-describedby={`${id}-error`}
          onChange={() => error && setError(undefined)}
          className={`flex-1 basis-56 ${inputClass(error)}`}
        />
        <button type="submit" aria-disabled={busy} className={buttonClass('primary', 'h-11 px-5 text-[15px]')}>
          {busy && <Spinner />}
          Se connecter
        </button>
        <button type="button" onClick={launcher.closeConnection} className={buttonClass('secondary', 'h-11 px-5 text-[15px]')}>
          Annuler
        </button>
      </div>
      <FieldError id={`${id}-error`}>{error}</FieldError>
    </form>
  );
}
