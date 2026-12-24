#!/usr/bin/env bash
# Fabrique publier-launcher.sh : le script de publication avec tout le code dedans, un seul fichier à lancer.
set -euo pipefail
cd "$(dirname "$0")/.."
sortie=${1:-publier-launcher.sh}
# La première version publiée porte le numéro écrit dans les fichiers : « Nouvelle version » (outils/version.sh) compte à partir de lui.
premiere=$(sed -n 's/^VERSION=//p' outils/publier.sh)
for fichier in package.json src-tauri/tauri.conf.json; do
  grep -q "^  \"version\": \"${premiere#v}\",\$" <<<"$(git show "main:$fichier")" || {
    echo "outils/publier.sh publie $premiere, mais $fichier (sur main) porte un autre numéro : mets-les d'accord." >&2
    exit 1
  }
done
paquet=$(mktemp)
git bundle create -q "$paquet" main
{ cat outils/publier.sh; base64 -w 120 "$paquet"; } >"$sortie"
rm -f "$paquet"
echo "$sortie"
