#!/usr/bin/env bash
# What a note's reading view runs, offline: markdown-it (and its footnotes),
# DOMPurify, KaTeX, highlight.js and mermaid — pinned, SHA-checked, from
# npm's registry, into Resources/notes/vendor (checked in; make-app.sh
# copies Resources/notes into the app). Run again only to change a version:
# bump it here with its new sha256.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/Resources/notes/vendor"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# name|registry path|sha256
#
# mermaid 13's mermaid.min.js is still a single-file classic script (the
# global `mermaid`, every diagram type, no chunks to fetch) and carries no
# DOMPurify of its own: its labels are SVG text, built escaped. Its HTML-label,
# math, icon and click plugins aren't in this file, and none is loaded.
PACKAGES=(
  "markdown-it|markdown-it/-/markdown-it-15.2.0|c767a19509fa52cbca8f0f9928fe7b4a9d02541301d10faee6d682a821697f0d"
  "markdown-it-footnote|markdown-it-footnote/-/markdown-it-footnote-4.1.0|522381c29319c8c9af88f364a33f54e677e6ba5f5a4605e03e30488dad2a2296"
  "dompurify|dompurify/-/dompurify-3.5.2|a246b080ef20370b5700c0c6aa49290c31b16ac71fe4a5d4eac84db691d363a0"
  "katex|katex/-/katex-0.19.1|24da5a599eb2fcede2e270b99a6ff48bca816beecc95feeb84e8cccbd1bb34fd"
  "highlight.js|@highlightjs/cdn-assets/-/cdn-assets-11.13.0|8e4c711599f5dc4fb4000ab3c3d4fe5ae6d5057405c7e8f99eea7850fa8c3f8c"
  "mermaid|mermaid/-/mermaid-13.0.0|b53f1c4cf2da9c6c17fc1f09c47e5468a53df95b946bf971de53fcd675e0400f"
)

for entry in "${PACKAGES[@]}"; do
  IFS='|' read -r name path sha <<<"$entry"
  tarball="$WORK/$name.tgz"
  curl -sfL "https://registry.npmjs.org/$path.tgz" -o "$tarball"
  actual="$(shasum -a 256 "$tarball" | cut -c1-64)"
  if [[ "$actual" != "$sha" ]]; then
    echo "error: $name: sha256 $actual, expected $sha" >&2
    exit 1
  fi
  mkdir -p "$WORK/$name"
  tar xzf "$tarball" -C "$WORK/$name"
done

rm -rf "$OUT"
mkdir -p "$OUT/fonts" "$OUT/licenses"
P() { echo "$WORK/$1/package"; }
# markdown-it 15 ships its browser build as UMD under dist/browser; the
# reader loads it by the old name.
cp "$(P markdown-it)/dist/browser/markdown-it.umd.min.js" "$OUT/markdown-it.min.js"
cp "$(P markdown-it-footnote)/dist/markdown-it-footnote.min.js" "$OUT/"
cp "$(P dompurify)/dist/purify.min.js" "$OUT/"
cp "$(P katex)/dist/katex.min.js" "$(P katex)/dist/katex.min.css" "$OUT/"
cp "$(P katex)"/dist/fonts/*.woff2 "$OUT/fonts/"
cp "$(P highlight.js)/highlight.min.js" "$OUT/"
cp "$(P mermaid)/dist/mermaid.min.js" "$OUT/"
for name in markdown-it markdown-it-footnote dompurify katex highlight.js mermaid; do
  license="$(ls "$(P "$name")" | grep -i '^licen[cs]e' | head -1)"
  cp "$(P "$name")/$license" "$OUT/licenses/$name.txt"
done
# What mermaid.min.js copies of d3 and others, with their licences (its
# opening comment holds the same text).
{ echo; cat "$(P mermaid)/THIRD_PARTY_NOTICES"; } >>"$OUT/licenses/mermaid.txt"
echo "==> $OUT"
du -sh "$OUT"
