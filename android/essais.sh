#!/usr/bin/env bash
# Essaie sur un ordinateur les classes Java qui ne doivent rien à Android : règles, réseau, empreintes, jetons ; puis cle.sh, coupé à chaque
# étape et relancé. Il faut Java 17 ou plus.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
travail=$(mktemp -d)
trap 'rm -rf "$travail"' EXIT
# Sans android.jar : une dépendance à Android ne compilerait pas.
javac --release 17 -Xlint:all -Werror -d "$travail" src/fr/xenaris/launcher/{Panne,Regles,Reseau}.java essais/fr/xenaris/launcher/Essais.java
java -Dstdout.encoding=UTF-8 -Dstderr.encoding=UTF-8 -Djava.io.tmpdir="$travail" -cp "$travail" fr.xenaris.launcher.Essais
bash ./essais-cle.sh
