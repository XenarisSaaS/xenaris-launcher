#!/usr/bin/env bash
# Fabrique l'APK du launcher, de l'interface à la signature. Il faut Node 24, Java 17 ou plus, et un SDK Android ; ni Gradle ni Android Studio.
#
#   ANDROID_HOME              le SDK ; la plateforme 36 et les outils 36.x s'ils y sont (ceux des essais), sinon les plus récents, avec un avis
#   LAUNCHER_DEPOT            « propriétaire/dépôt » du catalogue et des mises à jour ; vide : fabriqué à la main, il n'en cherche pas
#   VERSION                   v1.4.0 ; sinon, celle de package.json
#   ANDROID_CLE               la clé de signature (.p12 ou .jks, voir cle.sh) ; sans elle, une clé d'essai est créée
#   ANDROID_CLE_MOT_DE_PASSE  son mot de passe, qui ne passe jamais sur une ligne de commande
#
# Avec --verifier : toujours la clé d'essai, et rien à faire sur un ordinateur sans SDK.
set -euo pipefail
ici=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
racine=$(dirname "$ici")
sortie=$ici/sortie
travail=$(mktemp -d)
trap 'rm -rf "$travail"' EXIT
dire() { printf '\n→ %s\n' "$*"; }
arreter() { echo "$*" >&2; exit 1; }

# ---------------------------------------------------------------- Les outils
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}
dernier() { find "$sdk/$1" -mindepth 1 -maxdepth 1 -name "$2" 2>/dev/null | grep -E "$3" | sort -V | tail -n 1; }
# Toujours la même fabrication : la version avec laquelle la coquille est essayée, même si le SDK en a reçu une plus récente.
essayee=36
outils=$(dernier build-tools "$essayee.*" '/[0-9]+(\.[0-9]+)+$' || true)
[ -n "$outils" ] || outils=$(dernier build-tools '*' '/[0-9]+(\.[0-9]+)+$' || true)
plateforme=$sdk/platforms/android-$essayee
[ -f "$plateforme/android.jar" ] || plateforme=$(dernier platforms 'android-*' '/android-[0-9]+(\.[0-9]+)?$' || true)
if [ -z "$outils" ] || [ ! -f "$plateforme/android.jar" ]; then
  absent="Aucun SDK Android dans « $sdk ». Dis où il est avec ANDROID_HOME."
  [ "${1:-}" != --verifier ] || { echo "$absent L'APK n'a pas été construit."; exit 0; }
  arreter "$absent"
fi
android=$plateforme/android.jar
# Une plateforme jamais essayée peut faire dire à javac des choses nouvelles : elles s'affichent, sans arrêter une publication.
strict=(-Werror)
if [ "$(basename "$plateforme")" != "android-$essayee" ] || [[ $(basename "$outils") != "$essayee".* ]]; then
  strict=()
  avis="Fabriqué avec $(basename "$plateforme") et les outils $(basename "$outils"), pas avec la version $essayee des essais : installe « platforms;android-$essayee » et « build-tools;$essayee.0.0 »."
  [ -z "${GITHUB_ACTIONS:-}" ] || echo "::warning title=SDK Android jamais essayé::$avis"
  echo "Avis : $avis" >&2
fi

# ---------------------------------------------------------------- La version et le dépôt
version=${VERSION:-$(node -p 'require(process.argv[1]).version' "$racine/package.json")}
version=${version#v}
[[ $version =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})$ ]] || arreter "Version « $version » : il faut trois nombres de trois chiffres au plus, comme 1.4.0."
# Android ne compare que ce nombre : il doit grandir à chaque version. 1.4.0 → 1004000
code=$((10#${BASH_REMATCH[1]} * 1000000 + 10#${BASH_REMATCH[2]} * 1000 + 10#${BASH_REMATCH[3]}))
depot=${LAUNCHER_DEPOT:-}
[[ -z $depot || $depot =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] || arreter "LAUNCHER_DEPOT « $depot » : il faut « propriétaire/dépôt »."

# ---------------------------------------------------------------- La clé
mkdir -p "$sortie"
nom=xenaris-launcher-android
[ "${1:-}" != --verifier ] || unset ANDROID_CLE
if [ -n "${ANDROID_CLE:-}" ]; then
  [ -f "$ANDROID_CLE" ] || arreter "La clé « $ANDROID_CLE » n'existe pas."
  [ -n "${ANDROID_CLE_MOT_DE_PASSE:-}" ] || arreter "Il manque ANDROID_CLE_MOT_DE_PASSE."
  # Avant de tout fabriquer, et en une phrase : sinon apksigner le dit à la fin, par une trace Java.
  export ANDROID_CLE_MOT_DE_PASSE
  keytool -list -keystore "$ANDROID_CLE" -storepass:env ANDROID_CLE_MOT_DE_PASSE >/dev/null 2>&1 || arreter "ANDROID_CLE_MOT_DE_PASSE n'ouvre pas la clé « $ANDROID_CLE »."
else
  # Le nom du fichier le dit : cet APK ne remplacera jamais celui d'une vraie version, signé avec une autre clé.
  nom=$nom-essai
  ANDROID_CLE=$sortie/cle-essai.p12
  ANDROID_CLE_MOT_DE_PASSE=essai-essai
fi
export ANDROID_CLE_MOT_DE_PASSE
if [ ! -f "$ANDROID_CLE" ]; then
  keytool -genkeypair -keystore "$ANDROID_CLE" -storetype PKCS12 -storepass:env ANDROID_CLE_MOT_DE_PASSE -alias xenaris \
    -keyalg RSA -keysize 2048 -validity 10000 -dname 'CN=Xenaris Launcher (essai)'
fi

# ---------------------------------------------------------------- Construire
dire "Interface"
npm run build --prefix "$racine/ui"
mkdir -p "$travail"/{assets,compile,java,classes,dex,depot/values}
cp -R "$racine/ui/dist" "$travail/assets/interface"

dire "Ressources ($(basename "$plateforme"), outils $(basename "$outils"))"
printf '<resources><string name="depot" translatable="false">%s</string></resources>\n' "$depot" >"$travail/depot/values/depot.xml"
"$outils/aapt2" compile --dir "$ici/res" -o "$travail/compile/res.zip"
"$outils/aapt2" compile --dir "$travail/depot" -o "$travail/compile/depot.zip"
"$outils/aapt2" link -I "$android" --manifest "$ici/AndroidManifest.xml" --version-code "$((code > 0 ? code : 1))" --version-name "$version" \
  -A "$travail/assets" --java "$travail/java" -o "$travail/nu.apk" "$travail"/compile/*.zip

dire "Coquille"
mapfile -t sources < <(find "$ici/src" "$travail/java" -name '*.java')
# Sans « deprecation » : une plateforme Android plus récente en ajoute, et une version ne doit pas échouer pour ça.
javac --release 17 -Xlint:all,-deprecation "${strict[@]}" -encoding UTF-8 -cp "$android" -d "$travail/classes" "${sources[@]}"
mapfile -t classes < <(find "$travail/classes" -name '*.class')
java -cp "$outils/lib/d8.jar" com.android.tools.r8.D8 --release --min-api 26 --lib "$android" --output "$travail/dex" "${classes[@]}"
(cd "$travail/dex" && zip -q -X "$travail/nu.apk" classes*.dex)

dire "Signature"
"$outils/zipalign" -f -P 16 4 "$travail/nu.apk" "$travail/aligne.apk"
# v1 ne sert qu'avant Android 7.
java -jar "$outils/lib/apksigner.jar" sign --ks "$ANDROID_CLE" --ks-pass env:ANDROID_CLE_MOT_DE_PASSE --min-sdk-version 26 \
  --v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true --v4-signing-enabled false --out "$sortie/$nom.apk" "$travail/aligne.apk"
java -jar "$outils/lib/apksigner.jar" verify --min-sdk-version 26 "$sortie/$nom.apk"
dire "$sortie/$nom.apk ($version, $(du -h "$sortie/$nom.apk" | cut -f1))"
