#!/usr/bin/env bash
# Checks what package.sh made, from the packages alone (docs/rust.md,
# Packages): what each holds, where DuckDB's library is and how the app finds
# it, that every program's libraries resolve with LD_LIBRARY_PATH unset, the
# desktop file.
#
#   desktop/packaging/linux/verify.sh <the .deb> <the AppImage>
#
# Needs binutils (readelf), dpkg, desktop-file-utils. Installing the .deb
# and opening a window are the workflow's, not this.
set -euo pipefail

[[ $# -eq 2 ]] || { echo "usage: $0 <the .deb> <the AppImage>" >&2; exit 2; }
deb="$(realpath "$1")"
appimage="$(realpath "$2")"
ID="io.github.overcraft-hq.overterm"
PROGRAMS=(overterm-app overterm-model overterm-page overterm-picture)
unset LD_LIBRARY_PATH

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
failed=0
fail() { echo "FAIL: $*" >&2; failed=1; }

# One unpacked tree: usr/lib/overterm and what lies around it.
check_tree() { # name root
  local name="$1" root="$2" lib="$2/usr/lib/overterm" program runpath needed
  echo "==> $name"
  for program in "${PROGRAMS[@]}"; do
    [[ -x "$lib/$program" && ! -L "$lib/$program" ]] || fail "$name: no program usr/lib/overterm/$program"
  done
  [[ -f "$lib/libduckdb.so" ]] || fail "$name: no usr/lib/overterm/libduckdb.so"
  [[ -f "$lib/licenses/index.json" ]] || fail "$name: no usr/lib/overterm/licenses/index.json"
  grep -q '"DuckDB"\|duckdb' "$lib/licenses/index.json" || fail "$name: DuckDB's licence isn't in licenses/index.json"
  [[ -f "$root/usr/share/applications/$ID.desktop" ]] || fail "$name: no desktop file"
  [[ -f "$root/usr/share/icons/hicolor/256x256/apps/$ID.png" ]] || fail "$name: no 256 px icon"
  [[ -L "$root/usr/bin/overterm-app" && "$(readlink "$root/usr/bin/overterm-app")" == ../lib/overterm/overterm-app ]] \
    || fail "$name: usr/bin/overterm-app isn't a link to the app"
  if find "$root/usr/lib" -maxdepth 1 -name 'libduckdb*' | grep -q .; then
    fail "$name: libduckdb in usr/lib itself"
  fi

  runpath="$(readelf -d "$lib/overterm-app" | sed -n 's/.*(RUNPATH).*\[\(.*\)\]/\1/p')"
  echo "    overterm-app RUNPATH: ${runpath:-none}"
  # shellcheck disable=SC2016 # $ORIGIN is the loader's, not the shell's.
  [[ "$runpath" == '$ORIGIN' ]] || fail "$name: overterm-app's RUNPATH is '${runpath}', not \$ORIGIN"
  readelf -d "$lib/overterm-app" | grep -q '(RPATH)' && fail "$name: overterm-app has an RPATH (LD_LIBRARY_PATH would win over it)"
  needed="$(readelf -d "$lib/overterm-app" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | tr '\n' ' ')"
  echo "    overterm-app NEEDED: $needed"
  if [[ " $needed " == *" libduckdb.so "* ]]; then
    ldd "$lib/overterm-app" | grep -q "libduckdb.so => $lib/libduckdb.so" \
      || fail "$name: libduckdb.so isn't found beside the app: $(ldd "$lib/overterm-app" | grep duckdb)"
  else
    echo "    (overterm-app doesn't link libduckdb.so yet: the database drivers aren't in the app)"
  fi
  for program in "${PROGRAMS[@]}" libduckdb.so; do
    if ldd "$lib/$program" | grep -q 'not found'; then
      fail "$name: $program misses a library: $(ldd "$lib/$program" | grep 'not found' | tr '\n' ' ')"
    fi
  done
  desktop-file-validate "$root/usr/share/applications/$ID.desktop" || fail "$name: the desktop file isn't valid"
}

echo "==> $deb"
dpkg-deb --info "$deb"
dpkg-deb --contents "$deb" | awk '{ print "    " $6, $7, $8 }'
dpkg-deb --field "$deb" Depends | grep -q libvulkan1 || fail ".deb: Depends doesn't name libvulkan1"
mkdir "$WORK/deb"
dpkg-deb --extract "$deb" "$WORK/deb"
check_tree ".deb" "$WORK/deb"
if dpkg-deb --contents "$deb" | awk '{ print $2 }' | grep -vq '^root/root$'; then
  fail ".deb: a file isn't root's"
fi

echo "==> $appimage"
[[ -x "$appimage" ]] || fail "AppImage: not executable"
(cd "$WORK" && "$appimage" --appimage-extract >/dev/null)
app="$WORK/squashfs-root"
[[ -L "$app/AppRun" && "$(readlink "$app/AppRun")" == usr/lib/overterm/overterm-app ]] || fail "AppImage: AppRun isn't the app"
[[ -f "$app/$ID.desktop" && -f "$app/$ID.png" ]] || fail "AppImage: no desktop file or icon at its top"
check_tree "AppImage" "$app"
(cd "$app" && find . -type f -o -type l | sort | sed 's/^/    /' | grep -v '/licenses/')

[[ $failed == 0 ]] || { echo "==> failed" >&2; exit 1; }
echo "==> both packages are as they should be"
