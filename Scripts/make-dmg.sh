#!/usr/bin/env bash
# Package Overterm.app (built by make-app.sh) as dist/Overterm-<version>.dmg:
# the app and an Applications link, compressed. The version is VERSION's
# (the file), as make-app.sh's is; VERSION in the environment overrides.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${VERSION:-$(tr -d '[:space:]' <"$ROOT/VERSION")}"
APP="$ROOT/Overterm.app"
DMG="$ROOT/dist/Overterm-${VERSION}.dmg"

if [[ ! -d "$APP" ]]; then
  echo "error: $APP missing — run: make app" >&2
  exit 1
fi
built="$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$APP/Contents/Info.plist")"
# A debug bundle (make app CONFIG=debug, the nightly's) is never shipped.
config="$(/usr/libexec/PlistBuddy -c 'Print OvertermBuildConfiguration' "$APP/Contents/Info.plist" 2>/dev/null || true)"
if [[ "$config" != "release" ]]; then
  echo "error: Overterm.app is a ${config:-unknown} build, not a release one — run: make app" >&2
  exit 1
fi
traits="$(/usr/libexec/PlistBuddy -c 'Print OvertermBuildTraits' "$APP/Contents/Info.plist" 2>/dev/null || true)"
if [[ -n "$traits" ]]; then
  echo "error: Overterm.app has the end-to-end scenarios in it (traits: $traits) — run: make app" >&2
  exit 1
fi
# What ships answers overterm:// links; a plain make app doesn't claim them.
if [[ "$(/usr/libexec/PlistBuddy -c 'Print CFBundleURLTypes:0:CFBundleURLSchemes:0' "$APP/Contents/Info.plist" 2>/dev/null)" != overterm ]]; then
  echo "error: Overterm.app doesn't claim overterm:// links — run: make app dmg" >&2
  exit 1
fi
if [[ "$built" != "$VERSION" ]]; then
  echo "error: Overterm.app is version $built, not $VERSION — run: VERSION=$VERSION make app" >&2
  exit 1
fi

if [[ ! -s "$APP/Contents/Resources/Metadata.appintents/extract.actionsdata" ]]; then
  echo "error: Overterm.app has no Shortcuts actions (Metadata.appintents) — run: make app dmg" >&2
  exit 1
fi

# The app's binary is stripped (make-app.sh): the one it was made from, with
# every function's name, is packed beside the DMG for reading crash reports
# (docs/debugging.md). The same build, or none: another's names would lie.
uuid() { dwarfdump --uuid "$1" | awk '{ print $2; exit }'; }
FULL="$(cd "$ROOT" && swift build -c release --show-bin-path)/Overterm"
if [[ ! -x "$FULL" || "$(uuid "$FULL")" != "$(uuid "$APP/Contents/MacOS/Overterm")" ]]; then
  echo "error: $FULL is not the build Overterm.app was made from — run: make app dmg" >&2
  exit 1
fi

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"

mkdir -p "$ROOT/dist"
rm -f "$DMG"
hdiutil create -quiet -volname "Overterm ${VERSION}" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG"
echo "==> $DMG ($(du -h "$DMG" | cut -f1))"
SYMBOLS="$ROOT/dist/Overterm-${VERSION}-symbols.gz"
gzip -c "$FULL" >"$SYMBOLS"
echo "==> $SYMBOLS ($(du -h "$SYMBOLS" | cut -f1))"
