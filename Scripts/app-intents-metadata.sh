#!/usr/bin/env bash
# app-intents-metadata.sh <built binary> <Resources folder>: what Shortcuts
# reads about the app's actions (Sources/OvertermApp/Intents.swift), as
# Metadata.appintents in the folder. Xcode's build makes it for an app
# target; SwiftPM leaves only what the compiler says of the types beside the
# objects (.swiftconstvalues), and Xcode's own tool does the rest.
set -euo pipefail

BIN="$1"
OUT="$2"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODULE=OvertermApp
INTENTS="$ROOT/Sources/$MODULE/Intents.swift"

# The build's folder: Products/<Config>/Overterm beside Intermediates.noindex.
PRODUCTS="$(cd "$(dirname "$BIN")" && pwd -P)"
OBJECTS="$PRODUCTS/../../Intermediates.noindex/Overterm.build/$(basename "$PRODUCTS")"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
if [[ -d "$OBJECTS" ]]; then
  # The target's folder is named for the product: found by the module in it.
  find "$OBJECTS" -name "$MODULE.swiftmodule" -type f | while read -r module; do
    find "$(dirname "$module")" -maxdepth 1 -name '*.swiftconstvalues'
  done >"$WORK/values"
fi
if [[ ! -s "$WORK/values" ]]; then
  echo "error: no .swiftconstvalues for $MODULE under $OBJECTS" >&2
  exit 1
fi
printf '%s\n' "$INTENTS" >"$WORK/sources"

ARCH="$(lipo -archs "$BIN" | awk '{ print $1 }')"
MIN_OS="$(sed -nE 's/.*\.macOS\("([0-9.]+)"\).*/\1/p' "$ROOT/Package.swift" | head -1)"
xcrun appintentsmetadataprocessor \
  --output "$OUT" \
  --toolchain-dir "$(xcode-select -p)/Toolchains/XcodeDefault.xctoolchain" \
  --module-name "$MODULE" \
  --sdk-root "$(xcrun --sdk macosx --show-sdk-path)" \
  --xcode-version "$(xcodebuild -version | awk '/^Build version/ { print $3 }')" \
  --platform-family macOS \
  --deployment-target "$MIN_OS" \
  --target-triple "$ARCH-apple-macosx$MIN_OS" \
  --source-file-list "$WORK/sources" \
  --swift-const-vals-list "$WORK/values" \
  --force --quiet-warnings >"$WORK/log" 2>&1 || { cat "$WORK/log" >&2; exit 1; }

# Every action of the source, or none is shipped half.
while read -r intent; do
  if ! grep -q "\"$intent\"" "$OUT/Metadata.appintents/extract.actionsdata"; then
    echo "error: Metadata.appintents names no $intent" >&2
    exit 1
  fi
done < <(sed -nE 's/^struct ([A-Za-z]+): AppIntent .*/\1/p' "$INTENTS")
