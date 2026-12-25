#!/usr/bin/env bash
# Assemble Overterm.app from the SPM release build and ad-hoc sign it.
# CONFIG=debug assembles it from the debug build instead: the same bundle
# around an unoptimised binary, for the nightly end-to-end run in CI
# (.github/workflows/e2e-nightly.yml), which reuses CI's debug build cache
# rather than spend 35–60 min on a release build. Never shipped: releases,
# make install and make dmg take the default.
#
# TRAITS=E2E builds the end-to-end scenarios and the tests' fake servers into
# a release build (Package.swift's trait; a debug build always has them):
# make e2e's app. make-dmg.sh refuses such a bundle.
set -euo pipefail

CONFIG="${CONFIG:-release}"
case "$CONFIG" in
  release | debug) ;;
  *)
    echo "error: CONFIG is release or debug, not '$CONFIG'" >&2
    exit 1
    ;;
esac
TRAITS="${TRAITS:-}"
case "$TRAITS" in
  "" | E2E) ;;
  *)
    echo "error: TRAITS is empty or E2E, not '$TRAITS'" >&2
    exit 1
    ;;
esac
# Only a release build is given the trait: a debug build defines E2E itself,
# and the flag would make it another build than make test's.
TRAIT_ARGS=()
if [[ -n "$TRAITS" && "$CONFIG" == release ]]; then TRAIT_ARGS=(--traits "$TRAITS"); fi
if [[ "$CONFIG" == debug ]]; then TRAITS=E2E; fi

APP_NAME="Overterm"
# The SPM executable product (Package.swift: the OvertermApp target, its
# binary named as it always was).
PRODUCT="Overterm"
# Where the settings, the session and the privacy grants live. It is not
# the app's name and never was; renaming it would open a new, empty app.
BUNDLE_ID="io.github.overcraft-hq.overterm"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# What About Overterm shows (docs/architecture.md, Build metadata): the
# version from VERSION, the commit count as the build number (monotonic on
# main), the commit — "-dirty" with uncommitted changes — and the day.
# VERSION and BUILD in the environment override; without git, build 1 and
# commit "unknown".
if [[ -z "${VERSION:-}" ]]; then
  if [[ ! -f "$ROOT/VERSION" ]]; then
    echo "error: $ROOT/VERSION missing" >&2
    exit 1
  fi
  VERSION="$(tr -d '[:space:]' <"$ROOT/VERSION")"
fi
if git -C "$ROOT" rev-parse -q --verify HEAD >/dev/null 2>&1; then
  BUILD="${BUILD:-$(git -C "$ROOT" rev-list --count HEAD)}"
  COMMIT="$(git -C "$ROOT" rev-parse --short HEAD)"
  if [[ -n "$(git -C "$ROOT" status --porcelain)" ]]; then COMMIT="$COMMIT-dirty"; fi
else
  BUILD="${BUILD:-1}"
  COMMIT="unknown"
fi
BUILD_DATE="$(date +%Y-%m-%d)"
echo "==> Overterm $VERSION ($BUILD), commit $COMMIT, $BUILD_DATE"

echo "==> swift build -c $CONFIG ${TRAIT_ARGS[*]+${TRAIT_ARGS[*]}}"
swift build -c "$CONFIG" ${TRAIT_ARGS[@]+"${TRAIT_ARGS[@]}"}

BIN_PATH="$(swift build -c "$CONFIG" ${TRAIT_ARGS[@]+"${TRAIT_ARGS[@]}"} --show-bin-path)/${PRODUCT}"
if [[ ! -x "$BIN_PATH" ]]; then
  echo "error: built binary not found at $BIN_PATH" >&2
  exit 1
fi

# The SDK the binary says it was built with. AppKit and SwiftUI keep an
# older SDK's behaviour for a binary that names one: Swift 6.4's build
# system (Xcode 27) writes the deployment target there (13.0), and on
# macOS 27 the window's hidden overlays then took every click. Linked
# again with the real one when it is wrong; refused if it still is.
recorded_sdk() { otool -l "$1" | awk '/LC_BUILD_VERSION/ { found = 1 } found && $1 == "sdk" { print $2; exit }'; }
SDK_VERSION="$(xcrun --sdk macosx --show-sdk-version)"
if [[ "$(recorded_sdk "$BIN_PATH")" != "$SDK_VERSION" ]]; then
  # Package.swift's `.macOS("15.4")` — the same as Info.plist's LSMinimumSystemVersion.
  MIN_OS="$(sed -nE 's/.*\.macOS\("([0-9.]+)"\).*/\1/p' Package.swift | head -1)"
  if [[ -z "$MIN_OS" ]]; then
    echo "error: no .macOS(\"<version>\") in Package.swift" >&2
    exit 1
  fi
  echo "==> linking again against the macOS $SDK_VERSION SDK (it said $(recorded_sdk "$BIN_PATH"))"
  swift build -c "$CONFIG" ${TRAIT_ARGS[@]+"${TRAIT_ARGS[@]}"} -Xlinker -platform_version -Xlinker macos -Xlinker "$MIN_OS" -Xlinker "$SDK_VERSION"
  if [[ "$(recorded_sdk "$BIN_PATH")" != "$SDK_VERSION" ]]; then
    echo "error: $BIN_PATH says SDK $(recorded_sdk "$BIN_PATH"), not $SDK_VERSION" >&2
    exit 1
  fi
fi

APP_DIR="$ROOT/${APP_NAME}.app"
CONTENTS="$APP_DIR/Contents"

echo "==> assembling $APP_DIR"
rm -rf "$APP_DIR"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources"
cp "$BIN_PATH" "$CONTENTS/MacOS/${APP_NAME}"
# Ghostty's shell integration runs `"$GHOSTTY_BIN_DIR/ghostty" +ssh` for its
# ssh features, and libghostty sets GHOSTTY_BIN_DIR to this folder: the
# executable again, which runs +ssh and +ssh-cache alone (GhosttyCLI).
ln -s "${APP_NAME}" "$CONTENTS/MacOS/ghostty"
# The `overterm` command (Sources/OvertermCommand): a pane's tools from a
# shell. In a folder of its own — on a case-insensitive volume `overterm`
# beside `Overterm` would be the app — which each of Overterm's panes has
# first on its PATH (OvertermCLIPath); nothing is installed elsewhere.
CLI_PATH="$(dirname "$BIN_PATH")/OvertermCommand"
if [[ ! -x "$CLI_PATH" ]]; then
  echo "error: the overterm command was not built at $CLI_PATH" >&2
  exit 1
fi
mkdir -p "$CONTENTS/Helpers"
cp "$CLI_PATH" "$CONTENTS/Helpers/overterm"
# The 3D preview's reader (Sources/OvertermModelReader), a process of its own.
MODEL_READER="$(dirname "$BIN_PATH")/OvertermModelReader"
if [[ ! -x "$MODEL_READER" ]]; then
  echo "error: the 3D reader was not built at $MODEL_READER" >&2
  exit 1
fi
cp "$MODEL_READER" "$CONTENTS/Helpers/overterm-model"

GHOSTTY_RES="$ROOT/Frameworks/GhosttyResources"
if [[ ! -d "$GHOSTTY_RES" ]]; then
  echo "error: $GHOSTTY_RES missing — run: make ghosttykit" >&2
  exit 1
fi
cp -R "$GHOSTTY_RES/." "$CONTENTS/Resources/"
# Beside Ghostty's own themes, where `theme = "<name>"` finds them and
# Settings ▸ Themes reads them (Scripts/fetch-themes.sh).
cp "$ROOT"/Resources/themes/* "$CONTENTS/Resources/ghostty/themes/"
rm -f "$CONTENTS/Resources/ghostty/themes/LICENSE" "$CONTENTS/Resources/ghostty/themes/README.md"
cp "$ROOT/Resources/themes/LICENSE" "$CONTENTS/Resources/THEMES-LICENSE"
# The editor's syntax queries (EditorLanguage looks for them here).
QUERIES="$ROOT/Frameworks/TreeSitterQueries"
if [[ ! -d "$QUERIES" ]]; then
  echo "error: $QUERIES missing — run: make treesitter" >&2
  exit 1
fi
cp -R "$QUERIES" "$CONTENTS/Resources/TreeSitterQueries"
cp "$ROOT/Resources/AppIcon.icns" "$CONTENTS/Resources/AppIcon.icns"
# A note's reading view: its page and the scripts it runs, offline
# (Scripts/fetch-notes-web.sh; NoteResources serves them).
cp -R "$ROOT/Resources/notes" "$CONTENTS/Resources/notes"
# The browser's Shields: EasyList and EasyPrivacy as WebKit rule lists
# (Scripts/fetch-content-rules.sh; BrowserShields compiles them once).
cp -R "$ROOT/Resources/content-rules" "$CONTENTS/Resources/content-rules"
# Saved passwords' registrable domains: the Public Suffix List
# (Scripts/fetch-public-suffix.sh; BrowserPublicSuffixes reads it).
cp -R "$ROOT/Resources/public-suffix" "$CONTENTS/Resources/public-suffix"
# Settings ▸ About ▸ Acknowledgements: what Overterm ships of others', and
# their licences (Scripts/fetch-licenses.sh).
cp -R "$ROOT/Resources/licenses" "$CONTENTS/Resources/licenses"
# What reads STEP, IGES and BREP for the 3D preview (Scripts/fetch-occt.sh):
# files of their own, so another build of them can take their place.
cp -R "$ROOT/Resources/cad" "$CONTENTS/Resources/cad"
# Kubernetes' new-resource templates (KubeTemplates), files as themes are.
cp -R "$ROOT/Resources/kubernetes" "$CONTENTS/Resources/kubernetes"
# The agent container's image (AgentContainers.buildContext): a Dockerfile
# and its gitconfig, files as themes are; built on the user's Mac, never here.
cp -R "$ROOT/Resources/agent-container" "$CONTENTS/Resources/agent-container"
# Settings ▸ About shows this version's entry; View Latest Changelog, all of it.
cp "$ROOT/CHANGELOG.md" "$CONTENTS/Resources/CHANGELOG.md"

cat > "$CONTENTS/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID}</string>
    <key>CFBundleExecutable</key>
    <string>${APP_NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${BUILD}</string>
    <!-- About Overterm's credits (AboutPanel): the commit built, and when.
         The keys keep the old name; the About panel reads them by it. -->
    <key>OvertermCommit</key>
    <string>${COMMIT}</string>
    <key>OvertermBuildDate</key>
    <string>${BUILD_DATE}</string>
    <!-- release or debug: make-dmg.sh packs only a release one. -->
    <key>OvertermBuildConfiguration</key>
    <string>${CONFIG}</string>
    <!-- E2E when the scenarios are in it: make-dmg.sh packs none. -->
    <key>OvertermBuildTraits</key>
    <string>${TRAITS}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>LSMinimumSystemVersion</key>
    <string>15.4</string>
    <!-- Docker's container names (Settings ▸ Docker ▸ Domains) over
         HTTP: App Transport Security lets plain HTTP through to IP
         addresses and bare "localhost" only, so http://web.app.localhost
         failed in the browser column and every URLSession. Loopback by
         RFC 6761; nothing else is exempted. -->
    <key>NSAppTransportSecurity</key>
    <dict>
        <key>NSExceptionDomains</key>
        <dict>
            <key>localhost</key>
            <dict>
                <key>NSIncludesSubdomains</key>
                <true/>
                <key>NSExceptionAllowsInsecureHTTPLoads</key>
                <true/>
            </dict>
        </dict>
    </dict>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSHumanReadableCopyright</key>
    <string>Overterm</string>
    <!-- macOS charges what a program in the terminal asks for to Overterm,
         and without a reason here refuses it without asking: Claude Code's
         /voice got no microphone. Worded as Ghostty's. -->
    <key>NSMicrophoneUsageDescription</key>
    <string>A program running within ${APP_NAME} would like to use your microphone.</string>
    <!-- The browser's pages ask for the camera too (getUserMedia): the
         person is asked per site first (BrowserMediaRequest), then macOS. -->
    <key>NSCameraUsageDescription</key>
    <string>A web page or a program running within ${APP_NAME} would like to use your camera.</string>
    <!-- A page's navigator.geolocation (macOS 27's WebKit): the person is
         asked per site first (BrowserSitePermissions), then macOS. -->
    <key>NSLocationUsageDescription</key>
    <string>A web page within ${APP_NAME} would like to use your location.</string>
    <key>NSLocationWhenInUseUsageDescription</key>
    <string>A web page within ${APP_NAME} would like to use your location.</string>
    <key>NSSpeechRecognitionUsageDescription</key>
    <string>A program running within ${APP_NAME} would like to use speech recognition.</string>
    <key>NSAudioCaptureUsageDescription</key>
    <string>A program running within ${APP_NAME} would like to access your system's audio.</string>
    <!-- Web links (browser, daily driver): http and https, so macOS lists
         Overterm among the browsers — never the default until the person
         picks it (Settings ▸ Browser ▸ Make Overterm the Default Browser).
         An outside link opens full size, locked (AppDelegate.openWebLinks). -->
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key>
            <string>Web site URL</string>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>CFBundleURLSchemes</key>
            <array><string>http</string><string>https</string></array>
        </dict>
    </array>
    <!-- Finder's Open With and the Dock icon: a folder opens as a tab, a
         file in the editor. Alternate rank: listed, never the default. -->
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Web page</string>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array><string>public.html</string><string>public.xhtml</string></array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Folder</string>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array><string>public.folder</string></array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key>
            <string>File</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.text</string>
                <string>public.plain-text</string>
                <string>public.source-code</string>
                <string>public.script</string>
                <string>public.json</string>
                <string>public.yaml</string>
                <string>public.xml</string>
                <string>net.daringfireball.markdown</string>
                <string>public.data</string>
                <string>public.item</string>
            </array>
        </dict>
    </array>
    <!-- Finder's right-click > Services / Quick Actions. NSRequiredContext
         makes it on by default. Handled by AppDelegate.newTabHere. -->
    <key>NSServices</key>
    <array>
        <dict>
            <key>NSMenuItem</key>
            <dict><key>default</key><string>New Overterm Tab Here</string></dict>
            <key>NSMessage</key>
            <string>newTabHere</string>
            <key>NSPortName</key>
            <string>${APP_NAME}</string>
            <key>NSRequiredContext</key>
            <dict/>
            <key>NSSendFileTypes</key>
            <array><string>public.folder</string><string>public.data</string></array>
        </dict>
    </array>
</dict>
</plist>
PLIST

# overterm:// links (OvertermLink) and Shortcuts' actions, only in a bundle meant to be installed:
# LaunchServices gives a scheme to any bundle it has seen that claims it, so
# a worktree's build, Overterm Dev or a scenario's app would take the links
# from the installed one. make install and make dmg ask for it.
if [[ "${LINKS:-}" == 1 ]]; then
  if [[ "$CONFIG" != release || -n "$TRAITS" ]]; then
    echo "error: LINKS=1 is for a release build without traits" >&2
    exit 1
  fi
  PLIST="$CONTENTS/Info.plist"
  # Before the web's http and https, which every bundle lists.
  /usr/libexec/PlistBuddy \
    -c "Add :CFBundleURLTypes:0 dict" \
    -c "Add :CFBundleURLTypes:0:CFBundleURLName string ${BUNDLE_ID}.link" \
    -c "Add :CFBundleURLTypes:0:CFBundleTypeRole string Viewer" \
    -c "Add :CFBundleURLTypes:0:CFBundleURLSchemes array" \
    -c "Add :CFBundleURLTypes:0:CFBundleURLSchemes:0 string overterm" "$PLIST" >/dev/null
  # Shortcuts' actions, for the same reason: macOS lists them by bundle.
  "$ROOT/Scripts/app-intents-metadata.sh" "$BIN_PATH" "$CONTENTS/Resources"
fi

# DuckDB's library (Scripts/fetch-duckdb.sh), which the database client
# loads by @rpath: in Contents/Frameworks — bundle-swift-libs.sh gives the
# binary that rpath and checks it. The xcframework's copy, the one linked.
DUCKDB_LIB="$(find "$ROOT/Frameworks/DuckDBKit.xcframework" -name libduckdb.dylib -print -quit 2>/dev/null || true)"
if [[ -z "$DUCKDB_LIB" ]]; then
  echo "error: Frameworks/DuckDBKit.xcframework missing — run: make duckdb" >&2
  exit 1
fi
mkdir -p "$CONTENTS/Frameworks"
cp "$DUCKDB_LIB" "$CONTENTS/Frameworks/libduckdb.dylib"
chmod u+w "$CONTENTS/Frameworks/libduckdb.dylib"

# Swift's back-deployment libraries the binary loads by @rpath (Xcode 26
# and later): in the bundle, or no bundle — 1.6.2 opened on no macOS
# before 26 without them.
"$ROOT/Scripts/bundle-swift-libs.sh" "$APP_DIR"

# The names of functions nothing outside the binary asks for: 100 MB of a
# release build that running never reads. Before signing, which strip would
# break; a debug build keeps them. The binary left in .build has them, and
# make-dmg.sh packs it beside the DMG, so a crash report can still be read
# (docs/debugging.md, Crash reports).
if [[ "$CONFIG" == release ]]; then
  for bin in "$CONTENTS/MacOS/${APP_NAME}" "$CONTENTS"/Helpers/*; do
    before="$(stat -f %z "$bin")"
    # It warns that the linker's signature is no longer good: signed below.
    strip -x "$bin" 2>/dev/null || { echo "error: strip failed on $bin" >&2; exit 1; }
    echo "==> stripped ${bin#"$CONTENTS/"}: $((before / 1000000)) MB, now $(($(stat -f %z "$bin") / 1000000)) MB"
  done
fi

# The command first, then the app over it: its seal covers Helpers.
codesign --force --sign - "$CONTENTS/Helpers/overterm"
# The 3D reader's one entitlement: JavaScriptCore compiles its WebAssembly
# only for a program that says so — interpreted, a STEP file takes thirty
# times as long. --deep signs it again, so it is told to keep that.
codesign --force --entitlements "$ROOT/Scripts/overterm-model.entitlements" --sign - "$CONTENTS/Helpers/overterm-model"
codesign --force --deep --preserve-metadata=entitlements --sign - "$APP_DIR"
codesign --verify --strict "$CONTENTS/Helpers/overterm"
codesign --verify --strict "$CONTENTS/Helpers/overterm-model"
codesign -d --entitlements - "$CONTENTS/Helpers/overterm-model" 2>/dev/null | grep -q allow-jit || {
  echo "error: the 3D reader lost its entitlement" >&2
  exit 1
}
echo "==> done: $APP_DIR"
