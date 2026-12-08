#!/usr/bin/env bash
# Release notes for a version: its CHANGELOG.md entry (the source of truth
# for what a version changed — CLAUDE.md, Commits), how to install, and the
# DMG's checksum. Fails when the changelog has no entry for the version.
# Usage: Scripts/release-notes.sh [version] [dmg]   (version: VERSION's)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${1:-$(tr -d '[:space:]' <"$ROOT/VERSION")}"
DMG="${2:-}"

# "## 1.11.0 — 2026-09-26" up to the next "## ".
entry="$(awk -v v="$VERSION" '
  $0 ~ "^## " { if (on) exit; if ($2 == v) { on = 1; next } }
  on' "$ROOT/CHANGELOG.md" | sed '/./,$!d')"
if [[ -z "$entry" ]]; then
  echo "error: CHANGELOG.md has no entry for $VERSION" >&2
  exit 1
fi

cat <<NOTES
## Overterm ${VERSION}

${entry}

### Install

1. Open \`Overterm-${VERSION}.dmg\` and drag **Overterm** to **Applications**.
2. The app is signed ad hoc and isn't notarized, so macOS blocks the first open
   (right-click → Open no longer gets past it on macOS 15):
   - Open Overterm and choose **Done** when macOS says it was not opened.
   - System Settings → Privacy & Security → **Open Anyway**, then your password
     and **Open Anyway** again.
   - Or run \`xattr -dr com.apple.quarantine /Applications/Overterm.app\`.

   Step by step: [README, The first open](https://github.com/Overcraft-hq/overterm#the-first-open).

   <img alt="Overterm Not Opened, with Done" src="https://raw.githubusercontent.com/Overcraft-hq/overterm/main/docs/assets/first-open-1-not-opened.png" width="240">
   <img alt="Privacy and Security, Open Anyway" src="https://raw.githubusercontent.com/Overcraft-hq/overterm/main/docs/assets/first-open-2-open-anyway.png" width="420">
3. Each update is a new app to macOS, so a permission such as the microphone may
   be asked for again.

Apple Silicon, macOS 15.4 or later. Your \`~/.config/ghostty/config\` applies as-is.
NOTES

if [[ -n "$DMG" && -f "$DMG" ]]; then
  echo
  echo "SHA-256 \`$(basename "$DMG")\`: \`$(shasum -a 256 "$DMG" | cut -d' ' -f1)\`"
fi
