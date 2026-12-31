#!/usr/bin/env bash
# Downloads the pinned cargo-deny and gitleaks into target/tools and checks them
# against the checksums below. Nothing is installed outside this folder.
set -euo pipefail
cd "$(dirname "$0")/.."

deny=0.22.3
gitleaks=8.30.1
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)
    deny_target=aarch64-apple-darwin
    deny_sum=be9bf38764d7b87998a27cd1897e507161bd6ac18fca12609cb292b6853ba4c9
    leaks_target=darwin_arm64
    leaks_sum=b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5 ;;
  Linux-x86_64)
    deny_target=x86_64-unknown-linux-musl
    deny_sum=f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c
    leaks_target=linux_x64
    leaks_sum=551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb ;;
  Linux-aarch64)
    deny_target=aarch64-unknown-linux-musl
    deny_sum=7058ed596d0c395c793f8b9da2a5f9c1701bcf80988bead0e3774b30fc15b68d
    leaks_target=linux_arm64
    leaks_sum=e4a487ee7ccd7d3a7f7ec08657610aa3606637dab924210b3aee62570fb4b080 ;;
  *) echo "no pinned tools for $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac

mkdir -p target/tools
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# fetch <url> <sha256> <path of the program in the archive>
fetch() {
  curl --proto '=https' --fail --silent --show-error --location --retry 3 \
    --output "$work/archive" "$1"
  local sum
  if command -v sha256sum >/dev/null; then
    sum="$(sha256sum "$work/archive")"
  else
    sum="$(shasum -a 256 "$work/archive")"
  fi
  if [ "${sum%% *}" != "$2" ]; then
    echo "checksum does not match for $1" >&2
    exit 1
  fi
  tar -xzf "$work/archive" -C "$work" "$3"
  mv "$work/$3" target/tools/
}

name="cargo-deny-$deny-$deny_target"
fetch "https://github.com/EmbarkStudios/cargo-deny/releases/download/$deny/$name.tar.gz" \
  "$deny_sum" "$name/cargo-deny"
fetch "https://github.com/gitleaks/gitleaks/releases/download/v$gitleaks/gitleaks_${gitleaks}_$leaks_target.tar.gz" \
  "$leaks_sum" gitleaks
echo "installed cargo-deny $deny and gitleaks $gitleaks in target/tools"
