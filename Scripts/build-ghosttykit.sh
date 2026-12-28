#!/usr/bin/env bash
# Build Frameworks/GhosttyKit.xcframework from a pinned Ghostty release.
#
# Why a release tag and not main: a release is what was tested. Ghostty's
# docs ask Xcode 26 / the macOS 26 SDK of its macOS app; v1.4.0's library
# builds with Xcode 27.2 (CI's and the release's) as it is, Zig 0.17.0 against
# the macOS 27.2 SDK. We only take the library — Ghostty's own macOS app is
# not built.
set -euo pipefail

GHOSTTY_REPO="https://github.com/ghostty-org/ghostty.git"
GHOSTTY_REF="v1.4.0"
GHOSTTY_SHA="83fb95624b0439ee660c2679b43b38c8b63769cd"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC="$ROOT/vendor/ghostty"
OUT="$ROOT/Frameworks/GhosttyKit.xcframework"
RES="$ROOT/Frameworks/GhosttyResources"

if [[ ! -d "$SRC/.git" ]]; then
  echo "==> cloning Ghostty $GHOSTTY_REF"
  git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$GHOSTTY_REF" "$GHOSTTY_REPO" "$SRC"
elif [[ "$(git -C "$SRC" rev-parse HEAD)" != "$GHOSTTY_SHA" ]]; then
  echo "==> moving Ghostty checkout to $GHOSTTY_REF"
  git -C "$SRC" fetch --quiet --depth 1 origin tag "$GHOSTTY_REF"
  git -C "$SRC" checkout --quiet "$GHOSTTY_REF"
fi

# A moved tag is a supply-chain surprise, not something to build through.
actual="$(git -C "$SRC" rev-parse HEAD)"
if [[ "$actual" != "$GHOSTTY_SHA" ]]; then
  echo "error: $GHOSTTY_REF resolves to $actual, expected $GHOSTTY_SHA" >&2
  exit 1
fi

# Xcode 26 broke v1.3.1's build (Zig 0.15.2) twice — its SDK's stubs, which Zig can't
# link against, and its libtool, which drops what Zig archived
# (Scripts/ghosttykit-xcode26.py). With it, Zig gets a fixed copy of the
# SDK and libtool a fixed copy of each archive, by tools in front on PATH.
# It is Zig 0.15's problem, not the SDK's alone: v1.4.0's Zig 0.17.0 links
# against the 27.2 SDK's arm64e-only stubs and its archives survive Xcode
# 27.2's libtool (built from scratch, every member and ghostty_ symbol
# there), so the shims go in front only for a Zig 0.15 with Xcode 26 or later.
xcode_major="$(xcodebuild -version 2>/dev/null | sed -n 's/^Xcode \([0-9]*\).*/\1/p')"
zig_version="$(cd "$ROOT" && mise exec -- zig version 2>/dev/null || true)"
if [[ "${xcode_major:-0}" -ge 26 && "$zig_version" == 0.15.* ]]; then
  echo "==> Xcode $xcode_major: an SDK and a libtool Zig 0.15.2 can work with"
  SHIMS="$ROOT/vendor/xcode26"
  rm -rf "$SHIMS"
  mkdir -p "$SHIMS/bin"
  python3 -I "$ROOT/Scripts/ghosttykit-xcode26.py" sdk "$(xcrun --sdk macosx --show-sdk-path)" "$SHIMS/MacOSX.sdk"
  cat > "$SHIMS/bin/xcrun" <<EOF
#!/bin/sh
# xcrun, with the macOS SDK's path the fixed copy's (ghosttykit-xcode26.py).
for arg in "\$@"; do [ "\$arg" = --show-sdk-path ] && { echo "$SHIMS/MacOSX.sdk"; exit 0; }; done
exec /usr/bin/xcrun "\$@"
EOF
  cat > "$SHIMS/bin/libtool" <<EOF
#!/bin/sh
exec python3 -I "$ROOT/Scripts/ghosttykit-xcode26.py" libtool "\$@"
EOF
  chmod +x "$SHIMS/bin/xcrun" "$SHIMS/bin/libtool"
  export PATH="$SHIMS/bin:$PATH"
fi

# Zig fetches a `git+` package from its own server at every cold build, and
# v1.4.0 takes arocc (through translate_c) from codeberg.org: codeberg's git
# answering 504 failed CI three times running (2026-12-28), and would fail a
# release the same way. Such a package is put in Ghostty's zig-pkg first from
# GitHub's archive of the same commit, kept only when Zig's own hash of it is
# the one the manifest pins — the same bytes, wherever they came from.
mirror_package() {
  local hash="$1" url="$2"
  local dest="$SRC/zig-pkg/$hash"
  [[ -d "$dest" ]] && return 0
  local tmp
  tmp="$(mktemp -d)"
  if curl -fsSL --retry 3 -o "$tmp/pkg.tar.gz" "$url"; then
    local got
    got="$(cd "$ROOT" && mise exec -- zig fetch "$tmp/pkg.tar.gz" 2>/dev/null | tail -1 || true)"
    if [[ "$got" == "$hash" ]]; then
      mkdir -p "$dest"
      tar -xzf "$tmp/pkg.tar.gz" --strip-components 1 -C "$dest"
      echo "==> $hash from GitHub's archive (hash checked)"
    else
      echo "warning: $url hashes as '${got}', not $hash; left to Zig's own fetch" >&2
    fi
  else
    echo "warning: $url unreachable; left to Zig's own fetch" >&2
  fi
  rm -rf "$tmp"
}
mirror_package aro-0.0.0-JSD1QtuBNwCASyBtNF3pqTl_W3oAJQGEVyFAtrBSE_Pa \
  https://github.com/Vexu/arocc/archive/d0c8c4d9c55daa7ef6e40cf0f630a5b5e900989b.tar.gz

echo "==> zig build (GhosttyKit, native arch, ReleaseFast)"
cd "$SRC"
mise exec -- zig build \
  -Demit-xcframework=true \
  -Demit-macos-app=false \
  -Dxcframework-target=native \
  -Doptimize=ReleaseFast

rm -rf "$OUT"
mkdir -p "$(dirname "$OUT")"
cp -R "$SRC/macos/GhosttyKit.xcframework" "$OUT"

# An archive that lost libghostty itself still "builds"; the app's link
# then fails on every ghostty_ symbol. A libtool run cached from before
# the fix above is one way to get it.
# (No grep -q: under pipefail, nm's SIGPIPE would fail the check.)
if ! nm -gU "$OUT"/*/libghostty*.a 2>/dev/null | grep " T _ghostty_app_new$" >/dev/null; then
  echo "error: $OUT has no ghostty_app_new — rm -rf vendor/ghostty/.zig-cache and build again" >&2
  exit 1
fi

# Runtime resources libghostty looks for next to the executable, in
# Contents/Resources: terminfo (its sentinel for finding the dir, and what makes
# TERM=xterm-ghostty work) and ghostty/ (shell integration, themes). Without
# them the shell gets xterm-256color and no shell integration.
rm -rf "$RES"
mkdir -p "$RES"
cp -R "$SRC/zig-out/share/ghostty" "$SRC/zig-out/share/terminfo" "$RES/"
echo "==> done: $OUT, $RES"
