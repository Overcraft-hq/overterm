#!/usr/bin/env bash
# Frameworks/DuckDBKit.xcframework: DuckDB's own library (libduckdb.dylib,
# MIT) as its release ships it, for the database client's DuckDB kind
# (DuckDBDriver). Not committed; `make duckdb`, as GhosttyKit is made.
#
# Why the release's library and not a Swift package: duckdb-swift's last
# release is 1.1.3 — a 2024 DuckDB that may not open a file today's `duckdb`
# wrote. The release's universal dylib is SHA-checked here, thinned to this
# Mac's architecture (the app is built for its own), its local symbols
# stripped (65 MB → 52 MB for arm64) and signed ad hoc again — strip breaks
# the signature, and macOS kills a process loading it unsigned (the tests'
# too). Its install name is @rpath/libduckdb.dylib: make-app.sh copies it
# into Contents/Frameworks, where the binary's rpath finds it.
#
# The C API is used, through `CDuckDB.h`, which allows its deprecated
# materialised-result calls (`duckdb_value_varchar`) — every value as text,
# the shape every driver gives.
#
# `--rust`: the same release's library for the Rust app's DuckDB crate
# (core/crates/database-duckdb, docs/rust.md), for the system this runs on
# — macOS's the archive above, as it ships (no thinning, so its signature
# stands); Linux's and Windows' their own archives, each SHA-checked
# against its pin below. Put, with duckdb.h, in
# $OVERTERM_DUCKDB_DIR, else $CARGO_HOME/overterm/duckdb/<version>-<system>
# — the folder the crate's build.rs links from, never fetching anything
# itself. DUCKDB_PLATFORM names another system's archive.
#
# To bump: DUCKDB_VERSION and DUCKDB_SHA256 (the release's
# duckdb-shared-libs-osx-universal.tar.gz digest, on its release page), the
# other systems' digests beside it, then Scripts/fetch-licenses.sh and
# core/crates/licenses/pinned/duckdb (its version, pin and LICENSE).
set -euo pipefail

DUCKDB_VERSION="2.0.1"
# Bumped when the xcframework's layout changes, so a cached one is made again.
DUCKDB_LAYOUT="2"
DUCKDB_SHA256="9a4be5a2a31ad5bb8c92bf37f18d59b9c10a79b392d7848cabd6eb2e05837449"
DUCKDB_URL="https://github.com/duckdb/duckdb/releases/download/v${DUCKDB_VERSION}/duckdb-shared-libs-osx-universal.tar.gz"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# A download, tried three times, and its SHA-256 checked against the pin.
fetch() { # url pin file
  local attempt actual
  for attempt in 1 2 3; do
    curl -fsSL --retry 2 -o "$3" "$1" && break
    [[ $attempt == 3 ]] && { echo "error: couldn't fetch $1" >&2; exit 1; }
    sleep 5
  done
  if command -v sha256sum >/dev/null; then
    actual="$(sha256sum "$3" | awk '{ print $1 }')"
  else
    actual="$(shasum -a 256 "$3" | awk '{ print $1 }')"
  fi
  if [[ "$actual" != "$2" ]]; then
    echo "error: $1 has SHA-256 $actual, not the pinned $2" >&2
    exit 1
  fi
}

if [[ "${1:-}" == "--rust" ]]; then
  if [[ -z "${DUCKDB_PLATFORM:-}" ]]; then
    case "$(uname -s)-$(uname -m)" in
      Darwin-*) DUCKDB_PLATFORM=osx-universal ;;
      Linux-x86_64) DUCKDB_PLATFORM=linux-amd64 ;;
      Linux-aarch64 | Linux-arm64) DUCKDB_PLATFORM=linux-arm64 ;;
      MINGW*-x86_64 | MSYS*-x86_64 | CYGWIN*-x86_64) DUCKDB_PLATFORM=windows-amd64 ;;
      MINGW*-aarch64 | MINGW*-arm64 | MSYS*-aarch64 | MSYS*-arm64) DUCKDB_PLATFORM=windows-arm64 ;;
      *) echo "error: no DuckDB archive is pinned for $(uname -s) $(uname -m)" >&2; exit 1 ;;
    esac
  fi
  # The release page's digest of each duckdb-shared-libs-<system>.tar.gz.
  case "$DUCKDB_PLATFORM" in
    osx-universal) pin="$DUCKDB_SHA256" ;;
    linux-amd64) pin="e25502612fed533a243b61f23a2a574daad030e7e88906222a5f0ab30d06769e" ;;
    linux-arm64) pin="811e8b4d0226f5e531f583aadc798070ffb33b350e3823be563a2ebeb2c68593" ;;
    windows-amd64) pin="d51f23831423b82418ee1d5bae324484f9fbe4a2c2424fa5b6be3392453c62ce" ;;
    windows-arm64) pin="8b5a2b23f78f96bcf8b22204629f02f6b49e08383717338c6b5f951874d1f09e" ;;
    *) echo "error: no DuckDB archive is pinned for $DUCKDB_PLATFORM" >&2; exit 1 ;;
  esac
  OUT="${OVERTERM_DUCKDB_DIR:-${CARGO_HOME:-$HOME/.cargo}/overterm/duckdb/$DUCKDB_VERSION-$DUCKDB_PLATFORM}"
  if [[ -f "$OUT/version" && "$(cat "$OUT/version")" == "$DUCKDB_VERSION $DUCKDB_PLATFORM" ]]; then
    echo "==> DuckDB $DUCKDB_VERSION ($DUCKDB_PLATFORM) is in $OUT"
    exit 0
  fi
  WORK="$(mktemp -d)"
  trap 'rm -rf "$WORK"' EXIT
  echo "==> fetching DuckDB $DUCKDB_VERSION ($DUCKDB_PLATFORM)"
  fetch "https://github.com/duckdb/duckdb/releases/download/v${DUCKDB_VERSION}/duckdb-shared-libs-${DUCKDB_PLATFORM}.tar.gz" "$pin" "$WORK/duckdb.tar.gz"
  mkdir -p "$WORK/unpacked" "$WORK/lib"
  tar -xzf "$WORK/duckdb.tar.gz" -C "$WORK/unpacked"
  # Wherever the archive keeps them: the library (and Windows' import
  # library beside its DLL) and the header.
  found=0
  for name in libduckdb.dylib libduckdb.so duckdb.dll duckdb.lib duckdb.h; do
    file="$(find "$WORK/unpacked" -name "$name" -type f | head -1)"
    [[ -n "$file" ]] || continue
    cp "$file" "$WORK/lib/$name"
    [[ "$name" == duckdb.h ]] || found=1
  done
  [[ $found == 1 && -f "$WORK/lib/duckdb.h" ]] || {
    echo "error: the archive holds no DuckDB library and header:" >&2
    find "$WORK/unpacked" -type f >&2
    exit 1
  }
  echo "$DUCKDB_VERSION $DUCKDB_PLATFORM" >"$WORK/lib/version"
  # Made beside it and renamed into place: a build never sees half of it.
  mkdir -p "$(dirname "$OUT")"
  rm -rf "$OUT.partial" "$OUT"
  mv "$WORK/lib" "$OUT.partial"
  mv "$OUT.partial" "$OUT"
  echo "==> $OUT (DuckDB $DUCKDB_VERSION, $DUCKDB_PLATFORM)"
  exit 0
fi

OUT="$ROOT/Frameworks/DuckDBKit.xcframework"
STAMP="$ROOT/Frameworks/DuckDBKit.version"
ARCH="${ARCH:-$(uname -m)}"

# Made already, from this version for this architecture: nothing to do.
if [[ -d "$OUT" && -f "$STAMP" && "$(cat "$STAMP")" == "$DUCKDB_VERSION $ARCH $DUCKDB_LAYOUT" ]]; then
  echo "==> DuckDBKit $DUCKDB_VERSION ($ARCH) is there"
  exit 0
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "==> fetching DuckDB $DUCKDB_VERSION"
fetch "$DUCKDB_URL" "$DUCKDB_SHA256" "$WORK/duckdb.tar.gz"

mkdir -p "$WORK/unpacked" "$WORK/lib/include/CDuckDB"
tar -xzf "$WORK/duckdb.tar.gz" -C "$WORK/unpacked"
lipo "$WORK/unpacked/libduckdb.dylib" -thin "$ARCH" -output "$WORK/lib/libduckdb.dylib"
strip -x "$WORK/lib/libduckdb.dylib"
codesign --force --sign - "$WORK/lib/libduckdb.dylib"
[[ "$(otool -D "$WORK/lib/libduckdb.dylib" | tail -1)" == "@rpath/libduckdb.dylib" ]] || {
  echo "error: libduckdb.dylib's install name isn't @rpath/libduckdb.dylib" >&2
  exit 1
}

# In a folder of the module's name, as TreeSitterKit's: at the headers' top
# its module.modulemap and GhosttyKit's collided in Swift Build's include
# folder ("Multiple commands produce …/include/module.modulemap").
cp "$WORK/unpacked/duckdb.h" "$WORK/lib/include/CDuckDB/duckdb.h"
cat >"$WORK/lib/include/CDuckDB/CDuckDB.h" <<'EOF'
// The materialised result's calls (duckdb_value_varchar…) are deprecated,
// not gone: DuckDBDriver reads every value as text through them.
#define DUCKDB_API_ALLOW_DEPRECATED 1
#include "duckdb.h"
EOF
cat >"$WORK/lib/include/CDuckDB/module.modulemap" <<'EOF'
module CDuckDB {
    header "CDuckDB.h"
    export *
}
EOF

rm -rf "$OUT"
mkdir -p "$ROOT/Frameworks"
xcodebuild -create-xcframework -library "$WORK/lib/libduckdb.dylib" -headers "$WORK/lib/include" -output "$OUT" >/dev/null
echo "$DUCKDB_VERSION $ARCH $DUCKDB_LAYOUT" >"$STAMP"
echo "==> $OUT ($(du -sh "$OUT" | awk '{ print $1 }'), DuckDB $DUCKDB_VERSION, $ARCH)"
