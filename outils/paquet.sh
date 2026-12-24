#!/usr/bin/env bash
# Fabrique publier-launcher.sh : le script de publication avec tout le code dedans, un seul fichier à lancer.
set -euo pipefail
cd "$(dirname "$0")/.."
sortie=${1:-publier-launcher.sh}
paquet=$(mktemp)
git bundle create -q "$paquet" main
{ cat outils/publier.sh; base64 -w 120 "$paquet"; } >"$sortie"
rm -f "$paquet"
echo "$sortie"
