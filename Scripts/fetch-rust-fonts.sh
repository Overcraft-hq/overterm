#!/usr/bin/env bash
# The fonts inside the Rust app: those Ghostty has inside it, from the
# packages its build pins (desktop/crates/fonts/ghostty), checked by Zig
# against their hashes, into desktop/crates/fonts/files, checked in as they
# are. Run again only to change a version: the pin first, then the hashes in
# desktop/crates/fonts/tests/files.rs and the licences' source.toml.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FONTS="$ROOT/desktop/crates/fonts"
LICENSES="$ROOT/core/crates/licenses/pinned"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

cp "$FONTS/ghostty/build.zig" "$FONTS/ghostty/build.zig.zon" "$WORK/"
# Zig puts what it fetched, or had in its cache, into zig-pkg/<hash>.
(cd "$WORK" && mise x "$(sed -n 's/^zig = "\(.*\)"/zig@\1/p' "$ROOT/mise.toml")" -- zig build --fetch)

package() {
  local hash
  hash="$(sed -n "/\.$1 = /,/}/s/.*\.hash = \"\(.*\)\".*/\1/p" "$FONTS/ghostty/build.zig.zon")"
  echo "$WORK/zig-pkg/$hash"
}
text="$(package jetbrains_mono)"
symbols="$(package nerd_fonts_symbols_only)"
install -m 644 "$text/fonts/variable/JetBrainsMono[wght].ttf" \
  "$text/fonts/variable/JetBrainsMono-Italic[wght].ttf" \
  "$text/fonts/ttf/JetBrainsMono-Bold.ttf" \
  "$text/fonts/ttf/JetBrainsMono-BoldItalic.ttf" \
  "$symbols/SymbolsNerdFont-Regular.ttf" "$FONTS/files/"
install -m 644 "$text/OFL.txt" "$LICENSES/jetbrains-mono/"
install -m 644 "$symbols/LICENSE" "$LICENSES/symbols-nerd-font/"
(cd "$FONTS/files" && shasum -a 256 ./*)
