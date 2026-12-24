#!/usr/bin/env bash
# Essaie cle.sh avec un faux « gh » : une première fois, une relance, puis une coupure avant chaque opération d'une première fois. Après une
# coupure, la relance doit finir seule, sans jamais demander une sauvegarde qui n'existe pas ni changer une clé déjà rangée.
set -euo pipefail
ici=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
travail=$(mktemp -d)
trap 'rm -rf "$travail"' EXIT
mkdir "$travail/bin"
printf '#!/bin/sh\ncat >/dev/null\n' >"$travail/bin/gh"
chmod +x "$travail/bin/gh"
dossier=$travail/config/xenaris
cle=$dossier/android.p12
secret=$dossier/android.mot-de-passe

lancer() { PATH=$travail/bin:$PATH XDG_CONFIG_HOME=$travail/config bash "$ici/cle.sh" essai/depot >"$travail/sortie" 2>&1; }
rater() { echo "cle.sh, $1 :" >&2; cat "$travail/sortie" >&2; exit 1; }
# La clé est rangée, son mot de passe l'ouvre, et rien de provisoire ne reste.
entiere() {
  lancer || rater "$1 : la relance échoue"
  MOT_DE_PASSE=$(cat "$secret") keytool -list -keystore "$cle" -storepass:env MOT_DE_PASSE >/dev/null 2>&1 || rater "$1 : le mot de passe n'ouvre pas la clé"
  [ -z "$(find "$dossier" -name '*.nouveau')" ] || rater "$1 : il reste un fichier provisoire"
}
empreinte() { sha256sum "$cle" "$secret"; }

entiere "une première fois"
avant=$(empreinte)
entiere "relancé"
[ "$avant" = "$(empreinte)" ] || rater "relancé : la clé a changé"

# Coupé entre les deux rangements : le mot de passe est rangé, la clé pas encore. La même clé doit finir rangée.
mv "$cle" "$cle.nouveau"
entiere "coupé entre le mot de passe et la clé"
[ "$avant" = "$(empreinte)" ] || rater "coupé entre le mot de passe et la clé : la clé a changé"

# Coupé juste avant de ranger le mot de passe : une clé entière et un mot de passe écrit, tous deux provisoires.
mv "$cle" "$cle.nouveau"
mv "$secret" "$secret.nouveau"
entiere "coupé avant de ranger le mot de passe"

# Coupé pendant keytool, ou pendant l'écriture du mot de passe : des fichiers provisoires à moitié écrits.
rm "$cle" "$secret"
head -c 1000 /dev/urandom >"$cle.nouveau"
printf 'moiti' >"$secret.nouveau"
entiere "coupé pendant la création"

# Une moitié perdue pour de bon : rien n'est écrasé, et c'est dit.
rm "$secret"
! lancer || rater "sans mot de passe : une nouvelle clé a été créée"
grep -q 'sauvegarde' "$travail/sortie" || rater "sans mot de passe : pas le bon message"
echo "Essais de cle.sh : tout va bien."
