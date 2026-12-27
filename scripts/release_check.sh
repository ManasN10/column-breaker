#!/usr/bin/env bash
# Everything a stranger would do, from a fresh clone, plus README and secret checks.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
if [ -n "$(git -C "$root" status --porcelain)" ]; then
  echo "release-check: commit your changes first" >&2
  exit 1
fi
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
git clone -q "$root" "$temp/column-breaker"
cd "$temp/column-breaker"

echo "== setup, verify and demo in a fresh clone"
make setup
make verify
make demo

echo "== README numbers"
.venv/bin/python scripts/readme_numbers.py

echo "== AI assistance note is the last thing in the README"
grep -v '^[[:space:]]*$' README.md | tail -2 | head -1 | grep -qx '## AI assistance'

echo "== secrets and personal paths in the full history"
pattern='gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|AKIA[0-9A-Z]{16}'
pattern="$pattern|-----BEGIN [A-Z ]*PRIVATE KEY|xox[abpr]-[0-9A-Za-z-]{10,}|/Users/[a-z]+/|/home/[a-z]+/"
if git log --all -p --no-color -- . ':!scripts/release_check.sh' | grep -E '^\+' | grep -nE -- "$pattern"; then
  echo "release-check: found something that looks private" >&2
  exit 1
fi

echo "== large files"
if git ls-files -z | xargs -0 du -k | awk '$1 > 10240 { print; bad = 1 } END { exit !bad }'; then
  echo "release-check: files over 10 MB" >&2
  exit 1
fi
echo "release-check passed"
