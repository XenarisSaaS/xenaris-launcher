import { Ellipsis, ExternalLink, Eye, EyeOff, Pencil, Trash2, X } from 'lucide-react';
import { useCallback, useEffect, useId, useMemo, useRef, useState, type SubmitEvent } from 'react';
import { createAdmin, NEW_APP, type Admin } from '../app/admin.ts';
import { adminOf, useLaunched, useLauncher } from '../app/launcher.ts';
import { link } from '../app/route.ts';
import { addressProblem } from '../lib/address.ts';
import { edit, entriesOf, remove, siteOf, systems, type Catalogue, type Entry, type Repo } from '../lib/catalogue.ts';
import { buttonClass, inputClass } from '../lib/classes.ts';
import { version } from '../lib/format.ts';
import { ConfirmDialog } from '../ui/ConfirmDialog.tsx';
import { Dialog } from '../ui/Dialog.tsx';
import { FieldError, Section, Spinner, Toggle } from '../ui/Form.tsx';
import { Menu } from '../ui/Menu.tsx';
import { Broken, Skeleton, Waiting } from '../ui/States.tsx';

/** L'administration : le catalogue que tous les launchers lisent. Ce qui change ici arrive chez tout le monde. */
export function AdminPage() {
  const home = useLaunched(adminOf);
  return (
    <div className="mx-auto max-w-350 px-5 pt-9 pb-16 sm:px-8 lg:px-10 lg:pt-16">
      <title>Administration, Xenaris Launcher</title>
      <h1 tabIndex={-1} className="title-xl">
        Administration
      </h1>
      {home ? (
        <>
          <p className="mt-2 max-w-[56ch] text-[17px] leading-snug text-pretty text-ink-2">Ce que tu changes ici arrive chez tout le monde.</p>
          <Board home={home} />
        </>
      ) : (
        <>
          <p className="mt-2 max-w-[56ch] text-[17px] leading-snug text-pretty text-ink-2">Cette page est réservée au compte GitHub qui tient le catalogue.</p>
          <a href={link.settings} className={buttonClass('primary', 'mt-6 h-11 px-5 text-[15px]')}>
            Se connecter
          </a>
        </>
      )}
    </div>
  );
}

function Board({ home }: { home: string }) {
  const launcher = useLauncher();
  const admin = useMemo(() => createAdmin(launcher, home), [launcher, home]);
  const [data, setData] = useState<{ catalogue: Catalogue; repos: Repo[] }>();
  const [error, setError] = useState<string>();

  const load = useCallback(() => {
    admin.load().then(
      (loaded) => {
        setData(loaded);
        setError(undefined);
      },
      (reason: Error) => setError(reason.message),
    );
  }, [admin]);
  useEffect(load, [load]);

  if (!data) {
    return (
      <div className="mt-8 max-w-2xl">
        {error ? (
          <Broken title="Le catalogue ne s’ouvre pas" message={error} onRetry={load} />
        ) : (
          <Waiting label="Chargement du catalogue" className="space-y-9">
            <Skeleton className="h-24" />
            <Skeleton className="h-52" />
            <Skeleton className="h-52" />
          </Waiting>
        )}
      </div>
    );
  }

  const { catalogue, repos } = data;
  const changed = (next: Catalogue) => setData((now) => now && { ...now, catalogue: next });
  return (
    <div className="mt-8 max-w-2xl space-y-9">
      <AddLine admin={admin} onChange={changed} />
      <Section title="Dans le catalogue">
        {catalogue.apps.length === 0 && <p className="px-5 py-4 text-[14px] text-ink-2">Rien pour l’instant. Ajoute ta première application.</p>}
        {catalogue.apps.map((entry) => (
          <EntryLine key={entry.id} entry={entry} repo={repos.find((repo) => entriesOf({ apps: [entry] }, repo.path).length > 0)} admin={admin} onChange={changed} />
        ))}
      </Section>
      <Section title="Tes dépôts GitHub">
        <Toggle
          label="Ajouter mes nouvelles applications toutes seules"
          hint="Un dépôt public qui publie une version entre dans le catalogue sans que tu fasses rien. Un dépôt privé attend ton clic, car son nom deviendra public."
          checked={catalogue.auto === true}
          onChange={async (auto) => {
            changed(await admin.write(auto ? 'Active l’ajout automatique' : 'Arrête l’ajout automatique', (now) => ({ ...now, auto })));
            if (auto) await admin.plugNew().then(load);
          }}
        />
        <Repos repos={repos.filter((repo) => entriesOf(catalogue, repo.path).length === 0)} admin={admin} onChange={changed} />
      </Section>
      <Section title="Connexion de tes invités">
        <SignIn key={catalogue.connexion} home={home} client={catalogue.connexion ?? ''} admin={admin} onChange={changed} />
      </Section>
    </div>
  );
}

interface LineProps {
  admin: Admin;
  onChange: (catalogue: Catalogue) => void;
}

/** Un geste à la fois par ligne : occupé, puis fait ou refusé. */
function useTask() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const run = async (task: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setError(undefined);
    try {
      await task();
    } catch (reason) {
      setError((reason as Error).message);
    }
    setBusy(false);
  };
  return { busy, error, setError, run };
}

/** Une adresse, et c'est tout : le nom, les versions et les fichiers de chaque système viennent de GitHub. */
function AddLine({ admin, onChange }: LineProps) {
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const { busy, error, setError, run } = useTask();
  const submit = (e: SubmitEvent) => {
    e.preventDefault();
    const address = input.current?.value.trim() ?? '';
    const problem = addressProblem(address);
    if (problem) {
      setError(problem);
      input.current?.focus();
      return;
    }
    void run(async () => {
      onChange(await admin.addAddress(address));
      if (input.current) input.current.value = '';
    });
  };
  return (
    <form onSubmit={submit} noValidate className="space-y-2.5">
      <label htmlFor={id} className="block text-[15px] font-semibold">
        Ajouter une application
      </label>
      <div className="flex flex-wrap gap-2.5">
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
          className={`flex-1 basis-56 ${inputClass(error)}`}
        />
        <button type="submit" aria-disabled={busy} className={buttonClass('primary', 'h-11 px-5 text-[15px]')}>
          {busy && <Spinner />}
          Ajouter
        </button>
      </div>
      <FieldError id={`${id}-error`}>{error}</FieldError>
    </form>
  );
}

/** Une fois pour toutes : l'application GitHub qui permet de se connecter en tapant un code, sur ordinateur comme sur téléphone. */
function SignIn({ home, client, admin, onChange }: LineProps & { home: string; client: string }) {
  const id = useId();
  const launcher = useLauncher();
  const input = useRef<HTMLInputElement>(null);
  const { busy, error, setError, run } = useTask();
  const submit = (e: SubmitEvent) => {
    e.preventDefault();
    const value = input.current?.value.trim() ?? '';
    if (value && !/^[\w.]{10,40}$/.test(value)) return setError('Ce n’est pas un Client ID. Il est en haut de la page de ton application GitHub et commence par « Iv ».');
    void run(async () => onChange(await admin.write('Règle la connexion', (now) => ({ ...now, connexion: value }))));
  };
  return (
    <form onSubmit={submit} noValidate className="px-5 py-4">
      <p className="max-w-[60ch] text-[13px] leading-snug text-pretty text-ink-2">
        {client ? (
          'Ils se connectent en tapant un code sur GitHub.'
        ) : (
          <>
            Sans ce réglage, ils doivent créer un jeton. À faire une seule fois :{' '}
            <button type="button" onClick={() => launcher.openGithub(NEW_APP(home))} className="reach font-medium text-ink underline decoration-line underline-offset-4 hover:decoration-ink">
              crée ton application GitHub
            </button>
            , coche « Enable Device Flow », installe-la sur les comptes de tes dépôts, puis colle son Client ID ici.
          </>
        )}
      </p>
      <div className="mt-3 flex flex-wrap gap-2.5">
        <input
          ref={input}
          type="text"
          aria-label="Client ID"
          defaultValue={client}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="Iv23…"
          aria-invalid={error ? true : undefined}
          aria-describedby={`${id}-error`}
          onChange={() => error && setError(undefined)}
          className={`flex-1 basis-56 ${inputClass(error)}`}
        />
        <button type="submit" aria-disabled={busy} className={buttonClass('secondary', 'h-11 px-5 text-[15px]')}>
          {busy && <Spinner />}
          Enregistrer
        </button>
      </div>
      <FieldError id={`${id}-error`}>{error}</FieldError>
    </form>
  );
}

const KIND = { release: 'Aucune version installable', docker: 'Serveur Docker', web: 'Site web' };

function EntryLine({ entry, repo, admin, onChange }: LineProps & { entry: Entry; repo: Repo | undefined }) {
  const id = useId();
  const launcher = useLauncher();
  const { busy, error, run } = useTask();
  const [editing, setEditing] = useState(false);
  const [asking, setAsking] = useState(false);
  const change = (message: string, next: (catalogue: Catalogue) => Catalogue) => run(async () => onChange(await admin.write(message, next)));
  const found = entry.kind === 'release' && repo ? systems(repo.release?.files ?? []).join(', ') : '';
  // Un dépôt qui n'est pas dans la liste (plus ancien, ou à quelqu'un d'autre) : on n'en sait rien, on ne prétend rien.
  const what = found || (entry.kind === 'release' && !repo ? '' : KIND[entry.kind]);

  return (
    <div className="px-5 py-3.5">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <h3 className={`truncate text-[15px] font-medium ${entry.hidden ? 'text-ink-2' : ''}`}>{entry.name}</h3>
          <p className="mt-0.5 truncate text-[13px] text-ink-2">{[entry.hidden && 'Masquée', what, entry.repo ?? entry.url].filter(Boolean).join(', ')}</p>
        </div>
        {busy && <Spinner className="size-4 text-ink-2" />}
        <Menu
          label={`Actions pour ${entry.name}`}
          className={buttonClass('ghost', 'size-10')}
          items={[
            { label: 'Modifier', icon: <Pencil className="size-4" />, onSelect: () => setEditing(true) },
            entry.hidden
              ? { label: 'Montrer', icon: <Eye className="size-4" />, onSelect: () => void change(`Montre ${entry.name}`, (now) => edit(now, entry.id, { hidden: undefined })) }
              : { label: 'Masquer', icon: <EyeOff className="size-4" />, onSelect: () => void change(`Masque ${entry.name}`, (now) => edit(now, entry.id, { hidden: true })) },
            ...(entry.repo ? [{ label: 'Voir sur GitHub', icon: <ExternalLink className="size-4" />, onSelect: () => launcher.openGithub(entry.repo ?? '') }] : []),
            { label: 'Retirer du catalogue', icon: <Trash2 className="size-4" />, destructive: true, onSelect: () => setAsking(true) },
          ]}
        >
          <Ellipsis className="size-5" strokeWidth={2} aria-hidden />
        </Menu>
      </div>
      <FieldError id={`${id}-error`}>{error}</FieldError>
      <EditDialog open={editing} onClose={() => setEditing(false)} entry={entry} admin={admin} onChange={onChange} />
      <ConfirmDialog
        open={asking}
        onClose={() => setAsking(false)}
        onConfirm={() => void change(`Retire ${entry.name}`, (now) => remove(now, entry.id))}
        title={`Retirer ${entry.name} du catalogue ?`}
        message="Elle quitte la bibliothèque de tout le monde, sauf chez ceux qui l’ont installée. Ton dépôt GitHub n’est pas touché."
        confirm="Retirer"
      />
    </div>
  );
}

function EditDialog({ open, onClose, entry, admin, onChange }: LineProps & { open: boolean; onClose: () => void; entry: Entry }) {
  const id = useId();
  return (
    <Dialog open={open} onClose={onClose} label={id}>
      <div className="p-6">
        <header className="flex items-start justify-between gap-4">
          <h2 id={id} className="title-md">
            Modifier {entry.name}
          </h2>
          <button type="button" onClick={onClose} aria-label="Fermer" className={buttonClass('ghost', '-mt-1 -mr-1 size-8')}>
            <X className="size-4" strokeWidth={2} aria-hidden />
          </button>
        </header>
        {/* Démonté fermé : rouvert, il repart de ce qui est publié. */}
        {open && <EditForm entry={entry} admin={admin} onChange={onChange} onDone={onClose} />}
      </div>
    </Dialog>
  );
}

function EditForm({ entry, admin, onChange, onDone }: LineProps & { entry: Entry; onDone: () => void }) {
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const { busy, error, setError, run } = useTask();
  const submit = (e: SubmitEvent) => {
    e.preventDefault();
    if (!form.current) return;
    const data = new FormData(form.current);
    const text = (name: string) => String(data.get(name) ?? '').trim();
    if (!text('name')) return setError('Donne-lui un nom.');
    const problem = entry.url !== undefined && addressProblem(text('url'));
    if (problem) return setError(problem);
    void run(async () => {
      const wanted: Partial<Entry> = { name: text('name'), tagline: text('tagline'), description: text('description'), ...(entry.url !== undefined && { url: siteOf(text('url')).href }) };
      // Seulement ce qui a changé ici : le reste a pu l'être ailleurs entre-temps.
      const patch = Object.fromEntries(Object.entries(wanted).filter(([key, value]) => value !== entry[key]));
      if (Object.keys(patch).length > 0) onChange(await admin.write(`Modifie ${wanted.name}`, (now) => edit(now, entry.id, patch)));
      onDone();
    });
  };
  const line = (name: keyof Entry & string, label: string, max: number) => (
    <label className="block">
      <span className="text-[13px] text-ink-2">{label}</span>
      <input name={name} defaultValue={String(entry[name] ?? '')} maxLength={max} autoComplete="off" onChange={() => error && setError(undefined)} className={`mt-1 ${inputClass(undefined)}`} />
    </label>
  );
  return (
    <form ref={form} onSubmit={submit} noValidate className="mt-4 space-y-3.5">
      {line('name', 'Nom', 60)}
      {line('tagline', 'En une phrase', 140)}
      <label className="block">
        <span className="text-[13px] text-ink-2">Description</span>
        <textarea name="description" defaultValue={entry.description} maxLength={1000} rows={4} className={`mt-1 h-auto! py-2.5 ${inputClass(undefined)}`} />
      </label>
      {entry.url !== undefined && line('url', 'Adresse', 500)}
      <FieldError id={`${id}-error`}>{error}</FieldError>
      <div className="flex justify-end gap-2.5 pt-2">
        <button type="button" onClick={onDone} className={buttonClass('secondary', 'h-11 px-5 text-[15px]')}>
          Annuler
        </button>
        <button type="submit" aria-disabled={busy} className={buttonClass('primary', 'h-11 min-w-28 px-5 text-[15px]')}>
          {busy && <Spinner />}
          Enregistrer
        </button>
      </div>
    </form>
  );
}

/** Avant « Tout afficher » : les plus récents, ceux qu'on cherche presque toujours. */
const SHOWN = 6;

function Repos({ repos, admin, onChange }: LineProps & { repos: Repo[] }) {
  const [all, setAll] = useState(false);
  if (repos.length === 0) return <p className="px-5 py-4 text-[14px] text-ink-2">Tous tes dépôts sont dans le catalogue.</p>;
  return (
    <>
      {(all ? repos : repos.slice(0, SHOWN)).map((repo) => (
        <RepoLine key={repo.path} repo={repo} admin={admin} onChange={onChange} />
      ))}
      {!all && repos.length > SHOWN && (
        <div className="px-5 py-3">
          <button type="button" onClick={() => setAll(true)} className={buttonClass('ghost', '-ml-3 h-9 px-3 text-[14px]')}>
            Tout afficher ({repos.length})
          </button>
        </div>
      )}
    </>
  );
}

function RepoLine({ repo, admin, onChange }: LineProps & { repo: Repo }) {
  const id = useId();
  const { busy, error, run } = useTask();
  const found = systems(repo.release?.files ?? []);
  const ready = repo.release && found.length > 0;
  return (
    <div className="px-5 py-3.5">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2.5">
        <div className="min-w-0 flex-1 basis-48">
          <h3 className="truncate text-[15px] font-medium">{repo.name}</h3>
          <p className="mt-0.5 truncate text-[13px] text-ink-2">
            {[repo.private && 'Privé', ready && repo.release ? `${version(repo.release.version)} pour ${found.join(', ')}` : 'Rien à installer pour l’instant'].filter(Boolean).join(', ')}
          </p>
        </div>
        {ready ? (
          <button type="button" aria-disabled={busy} onClick={() => void run(async () => onChange(await admin.addRepo(repo)))} className={buttonClass('primary')}>
            {busy && <Spinner />}
            Ajouter
          </button>
        ) : (
          repo.branch && (
            <button type="button" aria-disabled={busy} onClick={() => void run(() => admin.prepare(repo))} className={buttonClass('secondary')}>
              {busy && <Spinner />}
              Préparer la publication
            </button>
          )
        )}
      </div>
      <FieldError id={`${id}-error`}>{error}</FieldError>
    </div>
  );
}
