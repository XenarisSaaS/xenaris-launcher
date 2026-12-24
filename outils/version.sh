#!/usr/bin/env bash
# Calcule le numéro de la version suivante, l'écrit dans les fichiers qui le portent, et le dit (v1.5.0). Ni commit ni étiquette :
# c'est le workflow « Nouvelle version » (.github/workflows/version.yml) qui les pose.
#
#   outils/version.sh patch|minor|major
#   DERNIERE=v1.4.0 outils/version.sh minor    sans demander au dépôt en ligne quelle est la dernière
#
# Le numéro publié vient de l'étiquette (application.yml) ; ces fichiers ne font que le suivre. src-tauri/Cargo.toml garde le sien :
# le launcher lit sa version dans tauri.conf.json.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

niveau=${1:-}
derniere=${DERNIERE:-$(git ls-remote --tags --refs origin 'v*' | sed 's#.*refs/tags/##' | { grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' || true; } | sort -V | tail -n 1)}
if [[ ! $derniere =~ ^v([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]; then
  echo "Aucune version « vX.Y.Z » dans le dépôt : la toute première se publie avec outils/publier.sh." >&2
  exit 1
fi
majeur=$((10#${BASH_REMATCH[1]})) mineur=$((10#${BASH_REMATCH[2]})) correctif=$((10#${BASH_REMATCH[3]}))
case $niveau in
  patch) correctif=$((correctif + 1)) ;;
  minor) mineur=$((mineur + 1)) correctif=0 ;;
  major) majeur=$((majeur + 1)) mineur=0 correctif=0 ;;
  *)
    echo "Dis ce qui change : patch (corrections), minor (nouveautés) ou major (rupture)." >&2
    exit 1
    ;;
esac
# Android range la version dans un seul nombre (android/construire.sh) : trois chiffres au plus par morceau.
if ((majeur > 999 || mineur > 999 || correctif > 999)); then
  echo "Après $derniere, « $niveau » dépasserait 999 : passe au niveau au-dessus." >&2
  exit 1
fi
numero=$majeur.$mineur.$correctif

npm version "$numero" --no-git-tag-version --allow-same-version >/dev/null
sed -i.avant -E "s/^(  \"version\": \")[^\"]*(\",)\$/\1$numero\2/" src-tauri/tauri.conf.json
rm src-tauri/tauri.conf.json.avant
for fichier in package.json package-lock.json src-tauri/tauri.conf.json; do
  grep -q "\"version\": \"$numero\"" "$fichier" || {
    echo "$fichier n'a pas pris le numéro $numero." >&2
    exit 1
  }
done
echo "v$numero"
