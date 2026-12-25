#!/usr/bin/env bash
# The Public Suffix List (publicsuffix.org) at a pinned commit of
# publicsuffix/list, SHA-checked, with its licence (MPL 2.0), into
# Resources/public-suffix (checked in; make-app.sh copies it into the app).
# Saved passwords read it for a host's registrable domain, so one hosting
# service's tenants are never one site (BrowserPublicSuffixes). Run again
# only to move the pin: bump the commit and both sha256s together.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/Resources/public-suffix"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

COMMIT="fb7b2f6c14cfb03225337305b59adbc9a0fadc1e"
FILES=(
  "public_suffix_list.dat|7ecd6f01abce58910eafb7c4c6995ef2110c2bb1c492e25744cc0c9f4546d041"
  "LICENSE|66a3107d5ad6a058aab753eaac2047ccb2ed0e39465dd0fe5844da3e300d5172"
)

for entry in "${FILES[@]}"; do
  IFS='|' read -r name sha <<<"$entry"
  curl -sfL "https://raw.githubusercontent.com/publicsuffix/list/$COMMIT/$name" -o "$WORK/$name"
  actual="$(shasum -a 256 "$WORK/$name" | cut -c1-64)"
  if [[ "$actual" != "$sha" ]]; then
    echo "error: $name: sha256 $actual, expected $sha" >&2
    exit 1
  fi
done

rm -rf "$OUT"
mkdir -p "$OUT/licenses"
cp "$WORK/public_suffix_list.dat" "$OUT/public_suffix_list.dat"
cp "$WORK/LICENSE" "$OUT/licenses/public-suffix-list.txt"
echo "$COMMIT" >"$OUT/COMMIT"
echo "==> Public Suffix List $COMMIT in $OUT"
