#!/usr/bin/env bash
# Downloads the release binary for this machine and checks its checksum.
# Usage: install.sh VERSION FOLDER   (VERSION is a tag such as v1.0.0, or "latest")
set -euo pipefail

version=$1
folder=$2
repo=${CB_REPO:-ManasN10/column-breaker}

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) target=x86_64-unknown-linux-musl ;;
  Linux-aarch64 | Linux-arm64) target=aarch64-unknown-linux-musl ;;
  Darwin-arm64) target=aarch64-apple-darwin ;;
  Darwin-x86_64) target=x86_64-apple-darwin ;;
  *)
    echo "::error::Column Breaker has no binary for $(uname -s) $(uname -m)" >&2
    exit 2
    ;;
esac

file=column-breaker-$target.tar.gz
mkdir -p "$folder"
cd "$folder"
if [ -n "${GH_TOKEN:-}" ] && command -v gh >/dev/null; then
  tag=()
  [ "$version" = latest ] || tag=("$version")
  gh release download ${tag[@]+"${tag[@]}"} --repo "$repo" --clobber \
    --pattern "$file" --pattern "$file.sha256"
else
  base=https://github.com/$repo/releases
  if [ "$version" = latest ]; then base=$base/latest/download; else base=$base/download/$version; fi
  curl -fsSLO --retry 3 "$base/$file"
  curl -fsSLO --retry 3 "$base/$file.sha256"
fi
if command -v sha256sum >/dev/null; then sha256sum -c "$file.sha256"; else shasum -a 256 -c "$file.sha256"; fi
tar -xzf "$file"
./column-breaker --version
