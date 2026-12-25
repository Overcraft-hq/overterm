#!/usr/bin/env bash
# What reads STEP, IGES and BREP for the editor's 3D preview: occt-import-js,
# OpenCASCADE compiled to WebAssembly — pinned, SHA-checked, from npm's
# registry, into Resources/cad (checked in; make-app.sh copies it into the
# app). The helper `overterm-model` runs it in JavaScriptCore.
#
# Why WebAssembly and not OpenCASCADE built here: 7.6 MB against about 37 MB
# of its native libraries for one architecture, no 10-minute C++ build in
# every CI run, and nothing a file makes it do reaches past its own memory.
# With the JIT it takes what it takes in Chrome (a 9 MB STEP file: 5–8 s).
#
# Both are LGPL 2.1, OpenCASCADE with its exception. What that asks of us:
#   - their licences shipped (Resources/cad/licenses) and listed in Settings ▸
#     About ▸ Acknowledgements, by Scripts/fetch-licenses.sh;
#   - where their source is: Resources/cad/SOURCE.txt, shipped beside them;
#   - that another build of them can take their place: they are two files of
#     their own in Contents/Resources/cad, loaded by name, checked by nothing
#     at run time (sign the app again after changing it:
#     codesign --force --deep --preserve-metadata=entitlements --sign - Overterm.app).
# They are unmodified; keep them so.
#
# To bump: OCCT_IMPORT_VERSION, OCCT_IMPORT_SHA256 (the npm tarball's), and
# OCCT_VERSION and OCCT_COMMIT — the `occt` submodule's commit at that tag:
#   curl -s "https://api.github.com/repos/kovacsv/occt-import-js/contents/occt?ref=<version>"
# then this script and Scripts/fetch-licenses.sh.
set -euo pipefail

OCCT_IMPORT_VERSION="0.0.23"
OCCT_IMPORT_SHA256="eaab9ca7bf02799360d8fc70468dc8bf78eb2073c3fafb1ff982006e558fc1f3"
OCCT_VERSION="7.6.1"
OCCT_COMMIT="d2abb6d844231cb8f29be6894440874a4700e4a5"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$ROOT/Resources/cad"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

curl -fsSL --retry 2 "https://registry.npmjs.org/occt-import-js/-/occt-import-js-$OCCT_IMPORT_VERSION.tgz" -o "$WORK/occt.tgz"
actual="$(shasum -a 256 "$WORK/occt.tgz" | cut -c1-64)"
if [[ "$actual" != "$OCCT_IMPORT_SHA256" ]]; then
  echo "error: occt-import-js $OCCT_IMPORT_VERSION: sha256 $actual, expected $OCCT_IMPORT_SHA256" >&2
  exit 1
fi
mkdir "$WORK/unpacked"
tar xzf "$WORK/occt.tgz" -C "$WORK/unpacked"
FROM="$WORK/unpacked/package/dist"

rm -rf "$OUT"
mkdir -p "$OUT/licenses"
cp "$FROM/occt-import-js.js" "$FROM/occt-import-js.wasm" "$OUT/"
cp "$FROM/license.occt-import-js.txt" "$OUT/licenses/occt-import-js.txt"
# The LGPL, and the exception OpenCASCADE adds to it.
{
  cat "$FROM/license.occt.txt"
  printf '\n%s\n\n' "------------------------------------------------------------------------"
  curl -fsSL --retry 2 "https://raw.githubusercontent.com/Open-Cascade-SAS/OCCT/$OCCT_COMMIT/OCCT_LGPL_EXCEPTION.txt"
} >"$OUT/licenses/opencascade.txt"
chmod 644 "$OUT"/*.* "$OUT"/licenses/*
cat >"$OUT/SOURCE.txt" <<TXT
occt-import-js.js and occt-import-js.wasm are occt-import-js $OCCT_IMPORT_VERSION, unmodified,
as its author published it: Open CASCADE Technology $OCCT_VERSION compiled to
WebAssembly. Both are free software under the GNU LGPL 2.1 (Open CASCADE with
an exception): see licenses/ and Settings > About > Acknowledgements.

Source: https://github.com/kovacsv/occt-import-js/tree/$OCCT_IMPORT_VERSION
        https://github.com/Open-Cascade-SAS/OCCT/tree/$OCCT_COMMIT

You may put your own build of them here. Then sign the app again:
codesign --force --deep --preserve-metadata=entitlements --sign - Overterm.app
TXT
echo "==> $OUT ($(du -sh "$OUT" | cut -f1 | tr -d ' '))"
