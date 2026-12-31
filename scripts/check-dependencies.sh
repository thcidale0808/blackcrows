#!/usr/bin/env bash
# Checks the dependencies of the repository in the current folder.
# usage: scripts/check-dependencies.sh advisories|licenses
set -euo pipefail
home="$(cd "$(dirname "$0")/.." && pwd)"

case "${1:-}" in
  advisories) checks=(advisories) ;;
  licenses) checks=(licenses sources) ;;
  *) echo "usage: $0 advisories|licenses" >&2; exit 2 ;;
esac
for manifest in Cargo.toml tools/checks/Cargo.toml; do
  echo "$manifest"
  "$home/target/tools/cargo-deny" --locked --manifest-path "$manifest" \
    --config "$home/deny.toml" check "${checks[@]}"
done
