#!/usr/bin/env bash
# Met Xenaris Launcher en ligne, puis l'installe ici. Se relance sans risque : il reprend où il en était.
#   1. crée le dépôt GitHub public (ses fichiers et son catalogue sont visibles de tous ; tes applications privées, non)
#   2. crée la clé qui signe les applications Android et la confie à GitHub
#   3. ouvre la page de téléchargement
#   4. publie la version : Windows, Android et Linux
set -euo pipefail

DEPOT=${DEPOT:-XenarisSaaS/xenaris-launcher}
VERSION=v0.2.0
DOSSIER=${DOSSIER:-$HOME/Documents/xenaris-launcher}
JOURNAL=$HOME/Documents/xenaris-launcher-journal.txt
MOI=$(readlink -f "$0")

export GIT_TERMINAL_PROMPT=0 GIT_CONFIG_COUNT=1
export GIT_CONFIG_KEY_0=credential.https://github.com.helper GIT_CONFIG_VALUE_0='!gh auth git-credential'

etape() { printf '\n\033[1m▸ %s\033[0m\n' "$*"; }

# De quoi comprendre un arrêt. GitHub masque ses secrets dans ses journaux.
arret() {
  local id
  {
    date
    echo "Arrêt : $1"
    git -C "$DOSSIER" log --oneline -3
    for id in $(gh run list -R "$DEPOT" --limit 5 --json databaseId,conclusion -q '.[] | select(.conclusion == "failure") | .databaseId'); do
      gh run view "$id" -R "$DEPOT" --log-failed | tail -n 300
    done
  } >"$JOURNAL" 2>&1 || true
  printf '\n\033[31m✗ %s\033[0m\nLes détails sont dans %s : envoie-moi ce fichier.\n' "$1" "$JOURNAL" >&2
  exit 1
}

# Le code est rangé à la fin de ce fichier (voir outils/paquet.sh).
code() {
  local paquet
  paquet=$(mktemp)
  sed '1,/^__CODE__$/d' "$MOI" | base64 -d >"$paquet"
  if [[ -d $DOSSIER/.git ]]; then
    git -C "$DOSSIER" pull -q --no-rebase --no-edit "$paquet" main || arret "Le dossier $DOSSIER a des changements qui ne se mélangent pas avec cette version."
  else
    git clone -q -b main "$paquet" "$DOSSIER" || arret "Le dossier $DOSSIER existe déjà et n'est pas ce projet."
    git -C "$DOSSIER" remote remove origin
  fi
  rm -f "$paquet"
}

# La fabrication en cours pour cette version, s'il y en a une.
fabrication() {
  gh run list -R "$DEPOT" --workflow application.yml --branch "$VERSION" --limit 1 --json databaseId,status -q '.[] | select(.status != "completed") | .databaseId' 2>/dev/null || true
}

main() {
  command -v gh >/dev/null || arret "Il manque l'outil GitHub en ligne de commande (gh) : https://cli.github.com"
  command -v keytool >/dev/null || arret "Il manque Java, qui crée la clé Android : installe un JDK, puis relance."
  gh auth status -h github.com >/dev/null 2>&1 || gh auth login -h github.com -p https -w -s workflow

  etape "1/5 Dépôt GitHub $DEPOT"
  code
  cd "$DOSSIER"
  if ! gh repo view "$DEPOT" >/dev/null 2>&1; then
    printf 'Je vais créer le dépôt PUBLIC %s. Entrée pour continuer, Ctrl+C pour arrêter. ' "$DEPOT"
    read -r
    gh repo create "$DEPOT" --public --disable-wiki --description "Installe, ouvre et met à jour les applications de Xenaris" || arret "GitHub refuse de créer $DEPOT."
  fi
  git remote get-url origin >/dev/null 2>&1 || git remote add origin "https://github.com/$DEPOT.git"
  # Le catalogue a pu changer depuis la page Administration.
  if git ls-remote --exit-code -q origin main >/dev/null 2>&1; then
    git pull -q --no-rebase --no-edit origin main || arret "Le dépôt en ligne ne se mélange pas avec cette version."
  fi
  if ! git push -q -u origin main; then
    gh auth refresh -h github.com -s workflow # le projet contient des workflows : GitHub demande une autorisation de plus
    git push -q -u origin main || arret "GitHub refuse l'envoi (message au-dessus)."
  fi

  etape "2/5 Clé de signature Android"
  bash android/cle.sh "$DEPOT" || arret "La clé Android n'a pas pu être confiée à GitHub."

  etape "3/5 Page de téléchargement"
  gh api "repos/$DEPOT/pages" >/dev/null 2>&1 || gh api -X POST "repos/$DEPOT/pages" -f build_type=workflow >/dev/null || arret "GitHub refuse d'ouvrir la page de téléchargement."
  gh workflow run site.yml -R "$DEPOT" || arret "La page de téléchargement ne part pas."

  etape "4/5 Version ${VERSION#v} : Windows, Android, Linux (compte une demi-heure, laisse tourner)"
  if ! gh release view "$VERSION" -R "$DEPOT" >/dev/null 2>&1; then
    local id="" _
    id=$(fabrication)
    if [[ -z $id ]]; then
      # Un essai précédent a pu échouer : l'étiquette repart de la version corrigée.
      git push -q origin ":refs/tags/$VERSION" 2>/dev/null || true
      git tag -f "$VERSION" >/dev/null
      git push -q origin "$VERSION" || arret "GitHub refuse l'étiquette $VERSION."
      for _ in {1..60}; do
        sleep 5
        id=$(fabrication)
        [[ -n $id ]] && break
      done
      [[ -n $id ]] || arret "GitHub n'a pas lancé la fabrication."
    fi
    gh run watch "$id" -R "$DEPOT" --interval 20 || true
    gh release view "$VERSION" -R "$DEPOT" >/dev/null 2>&1 || arret "La fabrication a échoué."
  fi

  etape "5/5 Installation sur cet ordinateur"
  local ici=$HOME/.local/share/xenaris-launcher-appli
  mkdir -p "$ici" "$HOME/.local/share/applications"
  gh release download "$VERSION" -R "$DEPOT" --pattern '*.AppImage' --output "$ici/xenaris-launcher.nouveau" --clobber
  chmod +x "$ici/xenaris-launcher.nouveau"
  mv "$ici/xenaris-launcher.nouveau" "$ici/xenaris-launcher.AppImage"
  cp src-tauri/icons/icon.png "$ici/icone.png"
  printf '[Desktop Entry]\nType=Application\nName=Xenaris Launcher\nExec="%s"\nIcon=%s\nCategories=Utility;\n' "$ici/xenaris-launcher.AppImage" "$ici/icone.png" >"$HOME/.local/share/applications/xenaris-launcher.desktop"
  (setsid "$ici/xenaris-launcher.AppImage" >/dev/null 2>&1 &)

  local proprietaire=${DEPOT%/*}
  etape "C'est en ligne"
  echo "Page à donner à tes amis : https://${proprietaire,,}.github.io/${DEPOT#*/}/"
  echo "Dans le launcher : Réglages, Se connecter avec GitHub, puis Administration."
}

main
exit
__CODE__
