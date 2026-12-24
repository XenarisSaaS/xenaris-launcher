#!/usr/bin/env bash
# Relit les workflows et les scripts : actionlint (qui passe aussi chaque étape à shellcheck), shellcheck, puis zizmor pour la sécurité.
# Les outils sont ceux de outils/requirements.txt. Avec GH_TOKEN, zizmor interroge aussi GitHub ; sans lui, il s'en passe.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

actionlint
git ls-files -z -- '*.sh' | xargs -0 shellcheck
if [ -n "${GH_TOKEN:-}" ]; then
  zizmor --persona pedantic .github
else
  zizmor --persona pedantic --offline .github
fi
echo "Workflows et scripts : rien à redire."
