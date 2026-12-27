#!/usr/bin/env bash
# The Linux preview's packages (docs/rust.md, Packages): a .deb and an
# AppImage of what `make rust` built, for issue-tracker#166.
#
#   desktop/packaging/linux/package.sh --version <v> --duckdb <dir> [--out <dir>]
#
# Reads target/release (the four programs: the app and the three readers that
# lie beside it), target/licenses (`make rust-licenses`), and DuckDB's library
# from <dir> (Scripts/fetch-duckdb.sh --rust put it there). Writes into <out>,
# dist/ by default:
#
#   overterm_<v>_<arch>.deb          everything in /usr/lib/overterm
#   Overterm-<v>-<arch>.AppImage     the same tree inside, AppRun the app
#
# Both hold one tree: the programs, libduckdb.so and licenses/ in
# usr/lib/overterm, never the system's /usr/lib (a distribution's DuckDB would
# clash); the app's RUNPATH is $ORIGIN, so the loader finds the library beside
# it with LD_LIBRARY_PATH unset. /usr/bin/overterm-app is a link to the app:
# `overterm` is the CLI's name. Binaries are not stripped — a preview's panics
# keep their names.
#
# Needs dpkg-dev, patchelf, curl; the AppImage's tool and runtime are fetched
# at the pins below and checked. verify.sh checks what this made.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
ID="io.github.overcraft-hq.overterm"
PROGRAMS=(overterm-app overterm-model overterm-page overterm-picture)

# appimagetool 1.9.1 and type2-runtime 20251108, by their release pages'
# digests. The runtime is given to appimagetool, which otherwise fetches
# the newest "continuous" one.
APPIMAGETOOL_VERSION="1.9.1"
RUNTIME_VERSION="20251108"

version="" duckdb="" out="$ROOT/dist"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) version="$2"; shift 2 ;;
    --duckdb) duckdb="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    *) echo "usage: $0 --version <v> --duckdb <dir> [--out <dir>]" >&2; exit 2 ;;
  esac
done
[[ -n "$version" && -n "$duckdb" ]] || { echo "usage: $0 --version <v> --duckdb <dir> [--out <dir>]" >&2; exit 2; }
[[ "$version" =~ ^[0-9][A-Za-z0-9.+~-]*$ ]] || { echo "error: $version is not a Debian version" >&2; exit 1; }

case "$(uname -m)" in
  x86_64) deb_arch=amd64 appimage_arch=x86_64
    tool_pin="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
    runtime_pin="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d" ;;
  aarch64 | arm64) deb_arch=arm64 appimage_arch=aarch64
    tool_pin="f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158"
    runtime_pin="00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444" ;;
  *) echo "error: no package for $(uname -m)" >&2; exit 1 ;;
esac

release="$ROOT/target/release"
for program in "${PROGRAMS[@]}"; do
  [[ -x "$release/$program" ]] || { echo "error: $release/$program isn't built (make rust)" >&2; exit 1; }
done
[[ -f "$ROOT/target/licenses/index.json" ]] || { echo "error: target/licenses isn't written (make rust-licenses)" >&2; exit 1; }
[[ -f "$duckdb/libduckdb.so" ]] || { echo "error: $duckdb has no libduckdb.so (Scripts/fetch-duckdb.sh --rust)" >&2; exit 1; }
for tool in dpkg-deb dpkg-shlibdeps patchelf curl sha256sum; do
  command -v "$tool" >/dev/null || { echo "error: $tool is missing (dpkg-dev, patchelf, curl)" >&2; exit 1; }
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# A download, tried three times, and its SHA-256 checked against the pin.
fetch() { # url pin file
  local attempt
  for attempt in 1 2 3; do
    curl -fsSL --retry 2 -o "$3" "$1" && break
    [[ $attempt == 3 ]] && { echo "error: couldn't fetch $1" >&2; exit 1; }
    sleep 5
  done
  [[ "$(sha256sum "$3" | awk '{ print $1 }')" == "$2" ]] || { echo "error: $1 isn't the pinned $2" >&2; exit 1; }
}

# The one tree both packages hold, under a folder named as dpkg-shlibdeps
# wants the package being built (debian/<package>).
tree="$WORK/deb/debian/overterm"
lib="$tree/usr/lib/overterm"
mkdir -p "$lib" "$tree/usr/bin" "$tree/usr/share/applications" "$tree/usr/share/doc/overterm"
for program in "${PROGRAMS[@]}"; do
  install -m 0755 "$release/$program" "$lib/$program"
done
install -m 0644 "$duckdb/libduckdb.so" "$lib/libduckdb.so"
# shellcheck disable=SC2016 # $ORIGIN is the loader's, not the shell's.
patchelf --set-rpath '$ORIGIN' "$lib/overterm-app"
cp -R "$ROOT/target/licenses" "$lib/licenses"
find "$lib/licenses" -type d -exec chmod 0755 {} + -o -type f -exec chmod 0644 {} +
ln -s ../lib/overterm/overterm-app "$tree/usr/bin/overterm-app"
install -m 0644 "$HERE/$ID.desktop" "$tree/usr/share/applications/$ID.desktop"
for size in 32 48 64 128 256 512; do
  install -D -m 0644 "$HERE/icons/$size.png" "$tree/usr/share/icons/hicolor/${size}x${size}/apps/$ID.png"
done
{
  echo "Overterm, a preview of the Rust app: https://github.com/Overcraft-hq/overterm"
  echo
  cat "$ROOT/LICENSE"
  echo
  echo "What it ships of others, and their licences: /usr/lib/overterm/licenses"
} >"$tree/usr/share/doc/overterm/copyright"
chmod 0644 "$tree/usr/share/doc/overterm/copyright"

mkdir -p "$out"

# --- .deb ---
# What the binaries link, as Debian's packages providing it; libduckdb.so is
# this package's own. Vulkan is loaded when the app starts, never linked, and
# without it the app can't draw; Wayland's libraries likewise, but X11 works
# without them.
echo "==> the .deb"
cat >"$WORK/deb/debian/control" <<EOF
Source: overterm
Maintainer: Overcraft <overterm@users.noreply.github.com>

Package: overterm
Architecture: $deb_arch
EOF
shlibs="$(cd "$WORK/deb" && dpkg-shlibdeps -O -e"debian/overterm/usr/lib/overterm/overterm-app" \
  -e"debian/overterm/usr/lib/overterm/overterm-model" -e"debian/overterm/usr/lib/overterm/overterm-page" \
  -e"debian/overterm/usr/lib/overterm/overterm-picture" -e"debian/overterm/usr/lib/overterm/libduckdb.so" 2>"$WORK/shlibdeps.log")" || {
  cat "$WORK/shlibdeps.log" >&2
  exit 1
}
depends="${shlibs#shlibs:Depends=}, libvulkan1"
size="$(du -sk "$tree" | awk '{ print $1 }')"
mkdir -p "$tree/DEBIAN"
sed -e "s|@VERSION@|$version|" -e "s|@ARCH@|$deb_arch|" -e "s|@SIZE@|$size|" -e "s|@DEPENDS@|$depends|" \
  "$HERE/control.in" >"$tree/DEBIAN/control"
deb="$out/overterm_${version}_${deb_arch}.deb"
dpkg-deb --root-owner-group -Zxz --build "$tree" "$deb"
rm -rf "$tree/DEBIAN"

# --- AppImage ---
echo "==> the AppImage"
appdir="$WORK/Overterm.AppDir"
mkdir -p "$appdir"
cp -a "$tree/usr" "$appdir/usr"
ln -s usr/lib/overterm/overterm-app "$appdir/AppRun"
cp "$HERE/$ID.desktop" "$appdir/$ID.desktop"
cp "$HERE/icons/256.png" "$appdir/$ID.png"
ln -s "$ID.png" "$appdir/.DirIcon"
fetch "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-$appimage_arch.AppImage" \
  "$tool_pin" "$WORK/appimagetool"
fetch "https://github.com/AppImage/type2-runtime/releases/download/$RUNTIME_VERSION/runtime-$appimage_arch" \
  "$runtime_pin" "$WORK/runtime"
chmod +x "$WORK/appimagetool"
appimage="$out/Overterm-${version//\~/-}-$appimage_arch.AppImage"
# Extracted and run: a CI machine has no FUSE.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$appimage_arch" VERSION="$version" \
  "$WORK/appimagetool" --no-appstream --runtime-file "$WORK/runtime" "$appdir" "$appimage"

echo "==> $deb"
echo "==> $appimage"
