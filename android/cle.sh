#!/usr/bin/env bash
# Crée la clé qui signe le launcher Android, et la confie aux secrets GitHub du dépôt. À lancer une fois, sur ton ordinateur :
#
#   android/cle.sh propriétaire/dépôt
#
# Relancé, il reprend la même clé, et c'est important : Android n'accepte une mise à jour que si elle est signée par la clé de la version
# installée. Une clé perdue, et chacun doit désinstaller le launcher puis le réinstaller. Garde une copie de ses deux fichiers ailleurs que sur
# cet ordinateur, et ne les donne à personne : qui les a peut fabriquer une fausse mise à jour.
#
# Il faut Java (keytool) et GitHub CLI connecté (gh auth login).
set -euo pipefail
umask 077

depot=${1:-}
[[ $depot =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] || { echo "Usage : $0 propriétaire/dépôt" >&2; exit 1; }
for outil in keytool gh; do
  command -v "$outil" >/dev/null || { echo "Il manque « $outil »." >&2; exit 1; }
done

dossier=${XDG_CONFIG_HOME:-$HOME/.config}/xenaris
cle=$dossier/android.p12
secret=$dossier/android.mot-de-passe
mkdir -p "$dossier"

if [ -f "$cle" ] && [ -f "$secret" ]; then
  echo "Clé reprise : $cle"
elif [ -e "$cle" ] || [ -e "$secret" ]; then
  # Ne rien écraser : l'autre moitié est peut-être dans une sauvegarde.
  echo "Il manque « $cle » ou « $secret ». Remets-le depuis ta sauvegarde : une nouvelle clé couperait les mises à jour." >&2
  exit 1
else
  MOT_DE_PASSE=$(head -c 32 /dev/urandom | base64 | tr -dc 'A-Za-z0-9')
  export MOT_DE_PASSE
  keytool -genkeypair -keystore "$cle.nouveau" -storetype PKCS12 -storepass:env MOT_DE_PASSE -alias xenaris \
    -keyalg RSA -keysize 4096 -validity 36500 -dname 'CN=Xenaris Launcher'
  printf '%s' "$MOT_DE_PASSE" >"$secret"
  mv "$cle.nouveau" "$cle"
  echo "Clé créée : $cle"
  echo "Son mot de passe : $secret"
fi
chmod 600 "$cle" "$secret"

# Par l'entrée standard : rien sur la ligne de commande, que d'autres programmes peuvent lire.
base64 <"$cle" | tr -d '\n' | gh secret set ANDROID_CLE_BASE64 --repo "$depot"
gh secret set ANDROID_CLE_MOT_DE_PASSE --repo "$depot" <"$secret"
echo "La prochaine version de $depot aura son APK. Copie $dossier en lieu sûr."
