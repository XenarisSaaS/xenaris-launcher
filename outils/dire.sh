#!/usr/bin/env bash
# outils/dire.sh commande… : lance la commande telle quelle. Si elle échoue, la fin de ce qu'elle a dit est reprise dans le résumé de GitHub,
# visible de tous : ses journaux, eux, ne s'ouvrent qu'aux personnes connectées.
set -uo pipefail
dit=$(mktemp)
"$@" 2>&1 | tee "$dit"
fin=${PIPESTATUS[0]}
if [ "$fin" -ne 0 ]; then
  texte=$(tail -n 40 "$dit" | cut -c1-300 | tr -d '\r')
  texte=${texte//'%'/%25}
  echo "::error title=$1 a échoué (code $fin)::${texte//$'\n'/%0A}"
fi
rm -f "$dit"
exit "$fin"
