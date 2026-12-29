#!/usr/bin/env bash
# Met Xenaris Launcher en ligne, puis l'installe ici. Se relance sans risque : il reprend où il en était.
#   1. crée le dépôt GitHub public (ses fichiers et son catalogue sont visibles de tous ; tes applications privées, non)
#   2. crée la clé qui signe les applications Android et la confie à GitHub
#   3. ouvre la page de téléchargement
#   4. publie la toute première version : Windows, macOS, Android et Linux
# Les versions suivantes ne passent plus par ici : sur GitHub, Actions → « Nouvelle version » calcule le numéro, pose l'étiquette et
# publie (.github/workflows/version.yml).
set -euo pipefail

DEPOT=${DEPOT:-XenarisSaaS/xenaris-launcher}
VERSION=v0.2.0
DOSSIER=${DOSSIER:-$HOME/Documents/xenaris-launcher}
MOI=$(readlink -f "$0")
JOURNAL=$(dirname "$MOI")/xenaris-launcher-journal.txt

export GIT_TERMINAL_PROMPT=0 GIT_CONFIG_COUNT=3
export GIT_CONFIG_KEY_0=credential.https://github.com.helper GIT_CONFIG_VALUE_0='!gh auth git-credential'
# Un git réglé pour tout signer ouvrirait un éditeur ou demanderait une phrase secrète en pleine publication.
export GIT_CONFIG_KEY_1=tag.gpgSign GIT_CONFIG_VALUE_1=false GIT_CONFIG_KEY_2=commit.gpgSign GIT_CONFIG_VALUE_2=false

etape() { printf '\n\033[1m▸ %s\033[0m\n' "$*"; }

# De quoi comprendre une panne. GitHub masque ses secrets dans ses journaux.
noter() {
  local id
  {
    date
    echo "$1"
    git -C "$DOSSIER" log --oneline -3
    for id in $(gh run list -R "$DEPOT" --limit 5 --json databaseId,conclusion -q '.[] | select(.conclusion == "failure") | .databaseId'); do
      gh run view "$id" -R "$DEPOT" --log-failed | tail -n 300
    done
  } >>"$JOURNAL" 2>&1 || true # à la suite : une simple coupure d'Internet n'efface pas une vraie panne
}

arret() {
  noter "Arrêt : $1"
  printf '\n\033[31m✗ %s\033[0m\nLes détails sont dans %s : envoie-moi ce fichier.\n' "$1" "$JOURNAL" >&2
  exit 1
}

# melanger <référence> <ours|theirs> : fusionne. Si le catalogue a changé des deux côtés, c'est la version en ligne qui reste.
melanger() {
  git -C "$DOSSIER" merge -q --no-edit "$1" >/dev/null && return
  git -C "$DOSSIER" checkout -q "--$2" catalogue.json && git -C "$DOSSIER" add catalogue.json && git -C "$DOSSIER" commit -q --no-edit && return
  git -C "$DOSSIER" merge --abort
  return 1
}

# publiee : la version est-elle en ligne ? Un brouillon ne compte pas, et une panne de GitHub n'est pas une réponse.
publiee() {
  local dit
  dit=$(gh api "repos/$DEPOT/releases/tags/$VERSION" --silent 2>&1) && return
  [[ $dit == *"HTTP 404"* ]] || arret "GitHub ne répond pas ($dit). Relance dans quelques minutes."
  return 1
}

# Le code est rangé à la fin de ce fichier (voir outils/paquet.sh).
code() {
  local paquet
  paquet=$(mktemp)
  sed '1,/^__CODE__$/d' "$MOI" | base64 -d >"$paquet"
  if [[ -d $DOSSIER/.git ]]; then
    { git -C "$DOSSIER" fetch -q "$paquet" main && melanger FETCH_HEAD ours; } || arret "Le dossier $DOSSIER a des changements qui ne se mélangent pas avec cette version."
  else
    rmdir "$DOSSIER" 2>/dev/null || true # vide, il ne gêne pas
    [[ ! -e $DOSSIER ]] || arret "Le dossier $DOSSIER existe déjà et n'est pas ce projet."
    # Préparé à côté, puis mis en place d'un coup : un arrêt en route ne laisse jamais un dossier à moitié réglé, que la relance
    # prendrait pour le bon.
    local neuf=$DOSSIER.nouveau moi
    rm -rf "$neuf"
    git clone -q -b main "$paquet" "$neuf" || arret "Le dossier $DOSSIER n'a pas pu être créé."
    git -C "$neuf" remote set-url origin "https://github.com/$DEPOT.git"
    # Ce dossier signe avec le compte GitHub connecté, pas avec l'identité git de l'ordinateur.
    moi=$(gh api user -q '"\(.id)+\(.login)"') || arret "GitHub ne répond pas. Relance dans quelques minutes."
    git -C "$neuf" config user.name "${moi#*+}"
    git -C "$neuf" config user.email "$moi@users.noreply.github.com"
    mv "$neuf" "$DOSSIER"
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
  [[ $(git config remote.origin.url) == "https://github.com/$DEPOT.git" ]] || arret "Le dossier $DOSSIER appartient à un autre dépôt : $(git config remote.origin.url)."
  # Le catalogue a pu changer depuis la page Administration.
  if git ls-remote --exit-code -q origin main >/dev/null 2>&1; then
    { git fetch -q origin main && melanger origin/main theirs; } || arret "Le dépôt en ligne ne se mélange pas avec cette version."
  fi
  if ! git push -q -u origin main; then
    gh auth refresh -h github.com -s workflow # le projet contient des workflows : GitHub demande une autorisation de plus
    git push -q -u origin main || arret "GitHub refuse l'envoi (message au-dessus)."
  fi

  etape "2/5 Clé de signature Android"
  bash android/cle.sh "$DEPOT" || arret "La clé Android n'a pas pu être confiée à GitHub."

  etape "3/5 Page de téléchargement"
  gh api "repos/$DEPOT/pages" >/dev/null 2>&1 || gh api -X POST "repos/$DEPOT/pages" -f build_type=workflow >/dev/null || arret "GitHub refuse d'ouvrir la page de téléchargement."
  # Sur un dépôt tout neuf, GitHub met quelques secondes à connaître les workflows qu'il vient de recevoir.
  local essai
  for essai in 1 2 3 4 5 6; do
    gh workflow run site.yml -R "$DEPOT" 2>/dev/null && break
    [[ $essai -lt 6 ]] || arret "La page de téléchargement ne part pas."
    sleep 10
  done

  etape "4/5 Version ${VERSION#v} : Windows, macOS, Android, Linux (compte une demi-heure, laisse tourner)"
  if ! publiee; then
    local id="" _
    id=$(fabrication)
    if [[ -z $id ]]; then
      # Un essai précédent a pu échouer : l'étiquette repart de la version corrigée.
      gh release delete "$VERSION" -R "$DEPOT" --yes >/dev/null 2>&1 || true # un brouillon resté en route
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
    # Une machine de GitHub a ses mauvais jours : ce qui a échoué est refait une fois, sans refaire le reste.
    if ! publiee; then
      noter "Fabrication en échec, relancée une fois"
      echo "Quelque chose a échoué : GitHub refait seulement cette partie."
      if gh run rerun "$id" -R "$DEPOT" --failed; then
        sleep 15 # le temps que GitHub la dise de nouveau en cours
        gh run watch "$id" -R "$DEPOT" --interval 20 || true
      fi
    fi
    publiee || arret "La fabrication a échoué."
  fi

  etape "5/5 Installation sur cet ordinateur"
  local ici=$HOME/.local/share/xenaris-launcher-appli
  mkdir -p "$ici" "$HOME/.local/share/applications"
  if [[ ! -f $ici/xenaris-launcher.AppImage ]]; then # déjà là, il se met à jour lui-même
    gh release download "$VERSION" -R "$DEPOT" --pattern '*.AppImage' --output "$ici/xenaris-launcher.nouveau" --clobber
    chmod +x "$ici/xenaris-launcher.nouveau"
    mv "$ici/xenaris-launcher.nouveau" "$ici/xenaris-launcher.AppImage"
  fi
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
# Ce qui suit n'est jamais exécuté : c'est le code, lu par « code » plus haut.
# shellcheck disable=SC2317
__CODE__
