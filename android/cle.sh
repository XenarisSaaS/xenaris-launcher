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

# Coupé entre les deux rangements d'une première fois : le mot de passe est rangé, la clé attend encore sous son nom provisoire. Si ce mot
# de passe l'ouvre, c'est bien elle : on finit de la ranger.
if [ -f "$secret" ] && [ ! -e "$cle" ] && [ -f "$cle.nouveau" ] && MOT_DE_PASSE=$(cat "$secret") keytool -list -keystore "$cle.nouveau" -storepass:env MOT_DE_PASSE >/dev/null 2>&1; then
  mv "$cle.nouveau" "$cle"
fi

if [ -f "$cle" ] && [ -f "$secret" ]; then
  echo "Clé reprise : $cle"
elif [ -e "$cle" ] || [ -e "$secret" ]; then
  # Ne rien écraser : l'autre moitié est peut-être dans une sauvegarde.
  echo "Il manque « $cle » ou « $secret ». Remets-le depuis ta sauvegarde : une nouvelle clé couperait les mises à jour." >&2
  exit 1
else
  # Rien n'a encore servi : les restes d'une création coupée (clé à moitié écrite, mot de passe pas rangé) ne valent rien.
  rm -f "$cle.nouveau" "$secret.nouveau"
  MOT_DE_PASSE=$(head -c 32 /dev/urandom | base64 | tr -dc 'A-Za-z0-9')
  export MOT_DE_PASSE
  keytool -genkeypair -keystore "$cle.nouveau" -storetype PKCS12 -storepass:env MOT_DE_PASSE -alias xenaris \
    -keyalg RSA -keysize 4096 -validity 36500 -dname 'CN=Xenaris Launcher'
  # Le mot de passe d'abord, en entier, puis la clé : coupé entre les deux, la relance finit le travail (ci-dessus).
  printf '%s' "$MOT_DE_PASSE" >"$secret.nouveau"
  mv "$secret.nouveau" "$secret"
  mv "$cle.nouveau" "$cle"
  echo "Clé créée : $cle"
  echo "Son mot de passe : $secret"
fi
chmod 600 "$cle" "$secret"

# Par l'entrée standard : rien sur la ligne de commande, que d'autres programmes peuvent lire.
base64 <"$cle" | tr -d '\n' | gh secret set ANDROID_CLE_BASE64 --repo "$depot"
gh secret set ANDROID_CLE_MOT_DE_PASSE --repo "$depot" <"$secret"
echo "La prochaine version de $depot aura son APK. Copie $dossier en lieu sûr."
