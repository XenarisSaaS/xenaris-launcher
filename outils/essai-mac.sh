#!/usr/bin/env bash
# Sur un Mac : installe le launcher depuis son image disque comme on le fait à la main, l'ouvre, et vérifie qu'il reste ouvert.
#   outils/essai-mac.sh "Xenaris Launcher_1.4.0_universal.dmg"
set -euo pipefail
image=$1
appli="/Applications/Xenaris Launcher.app"
programme=$appli/Contents/MacOS/xenaris-launcher

point=$(mktemp -d)
monter() { hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$point" "$image"; }
monter || { sleep 10; monter; } # occupé, macOS demande parfois de revenir plus tard
trap 'hdiutil detach "$point" -force >/dev/null 2>&1 || true' EXIT
rm -rf "$appli"
ditto "$point/Xenaris Launcher.app" "$appli"
# Juste après la copie, macOS dit parfois l'image « occupée » (Spotlight la lit) : alors de force, il n'y a plus rien à y écrire.
hdiutil detach "$point" || hdiutil detach "$point" -force
trap - EXIT

# Un seul programme pour Intel et Apple Silicon, et une signature entière : ad hoc, ou celle d'Apple si le dépôt en a les secrets.
processeurs=$(lipo -archs "$programme")
[[ $processeurs == *x86_64* && $processeurs == *arm64* ]] || { echo "Le programme n'est pas universel : $processeurs" >&2; exit 1; }
codesign --verify --deep --strict "$appli"
codesign --display --verbose=2 "$appli" 2>&1 | grep -E '^(Signature|Authority|TeamIdentifier)=' || true

open "$appli"
sleep 20
if ! pgrep -f "$programme" >/dev/null; then
  echo "Le launcher ne s'est pas ouvert, ou s'est arrêté en moins de 20 secondes ($(uname -m))." >&2
  find ~/Library/Logs/DiagnosticReports -name 'xenaris-launcher*' -exec head -n 60 {} \; 2>/dev/null || true
  exit 1
fi
pkill -f "$programme"
echo "Installé depuis l'image disque, le launcher s'ouvre et reste ouvert ($(uname -m))."
