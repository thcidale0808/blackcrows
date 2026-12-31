#!/usr/bin/env bash
# Scans every change and commit message reachable from HEAD for secrets, in the
# repository in the current folder. Values are redacted from the output.
set -euo pipefail
gitleaks="$(cd "$(dirname "$0")/.." && pwd)/target/tools/gitleaks"

if [ "$(git rev-parse --is-shallow-repository)" != false ]; then
  echo "the full history is needed: run git fetch --unshallow" >&2
  exit 2
fi
options=(--no-banner --redact --ignore-gitleaks-allow --verbose)
# -m shows what a merge changed against each parent, which git hides by default.
"$gitleaks" git "${options[@]}" --log-opts="--full-history -m HEAD" .
git log --format=%B HEAD | "$gitleaks" stdin "${options[@]}"
