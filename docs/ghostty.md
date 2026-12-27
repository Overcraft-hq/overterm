# Embedding libghostty

## Build

`Scripts/build-ghosttykit.sh` clones Ghostty at `GHOSTTY_REF`, refuses to build
if the tag no longer resolves to `GHOSTTY_SHA`, and runs

```
zig build -Demit-xcframework=true -Demit-macos-app=false -Dxcframework-target=native -Doptimize=ReleaseFast
```

producing `Frameworks/GhosttyKit.xcframework` (static lib + `ghostty.h` +
module map; ~135 MB, gitignored) and `Frameworks/GhosttyResources`
(`terminfo/`, `ghostty/` shell integration + themes), which `make-app.sh`
copies into `Contents/Resources`. libghostty finds its resources by climbing
from the executable to `Contents/Resources` with `terminfo/78/xterm-ghostty`
as the sentinel — so only a bundled app gets `TERM=xterm-ghostty` and shell
integration; a bare `.build/debug/Overterm` falls back to `xterm-256color`.

Pinned to **v1.4.0 / Zig 0.17.0**, built with Xcode 27.2 (CI's and the
release's, Swift 6.4) against the macOS 27.2 SDK, with no workaround — built
from scratch, every archive member and `ghostty_` symbol there. Ghostty's docs
ask for Xcode 26 and the macOS 26 SDK — for its macOS *app*; we take only the
library (GhosttyKit). libtool warns of
a duplicate member (`ext.o`) as it merges the archive; the app links with
nothing missing, which is what would show a member dropped.

Changes from v1.3.1 that reached Overterm:

- **The clipboard API.** `read_clipboard_cb` is asked for MIME types and
  answers whether it started (`ghostty_clipboard_read_result_e`); contents
  carry their length; `confirm_read_clipboard_cb` gets a
  `ghostty_clipboard_confirm_s`; a request is completed with a
  `ghostty_clipboard_complete_s`, or denied with
  `ghostty_surface_deny_clipboard_request` (see Clipboard, below).
- **Its themes**: 819, among them every one `Resources/themes` added
  (identical) — that folder stays for the next theme Ghostty doesn't ship.

With Xcode 26, v1.3.1's build (Zig 0.15.2) broke twice. v1.4.0's Zig 0.17.0
needs neither workaround with Xcode 27.2 — it links against the SDK's
arm64e-only stubs, and its archives survive libtool — so the script puts them
in front only for a Zig 0.15 (`Scripts/ghosttykit-xcode26.py`, on `PATH` as
`xcrun` and `libtool`):

- **The SDK's stubs.** From the 26.4 SDK, `libsystem_c.tbd`,
  `libsystem_malloc.tbd` and others list only `arm64e-macos`. Zig 0.15.2's
  linker wants an exact `arm64-macos` (ziglang/zig#31665), so not even
  `zig build`'s own runner links: `undefined symbol: _abort`, `_malloc_size`…
  Zig gets a copy of the SDK — symlinks, and `usr/lib`'s stubs with
  `arm64-macos` added — through an `xcrun` that answers `--show-sdk-path`
  with it.
- **libtool.** Zig doesn't pad an archive's members; Xcode 26's libtool drops
  a 64-bit member that isn't 8-byte aligned, with only a warning. The
  combined `libghostty-fat.a` came out without libghostty itself, imgui and
  wuffs, and the app's link failed on every `ghostty_` symbol. The `libtool`
  in front repacks each archive aligned first. The script then checks the
  archive has `ghostty_app_new`; a libtool run cached from a broken build
  needs `rm -rf vendor/ghostty/.zig-cache`.

Xcode 26 also no longer ships the Metal toolchain the shaders need:
`xcodebuild -downloadComponent MetalToolchain`, once.

`Package.swift` links `c++` and the system frameworks libghostty's Zig code
uses (Carbon, CoreText, Metal, QuartzCore, IOSurface, UniformTypeIdentifiers).
The `libtool: duplicate member name 'ext.o'` warning and dsymutil's "could not
find symbol ImGui…" are harmless.

**`+ssh`.** libghostty's CLI actions are in the embedded library
(`ghostty_cli_try_action`), and Overterm runs two of them, `+ssh` and
`+ssh-cache`, when it is started as `Contents/MacOS/ghostty` — the name
the shell integration's `ssh` wrapper calls (docs/architecture.md, SSH).

## Reference implementation

Ghostty's own macOS app is the reference for how libghostty wants to be fed —
`vendor/ghostty/macos/Sources/Ghostty/` after a build:

- `Surface View/SurfaceView_AppKit.swift` — key path (`performKeyEquivalent` →
  `keyDown` → `interpretKeyEvents` → `NSTextInputClient`), mouse, IME. Overterm
  ports it rather than simplifying it: translation mods, reusing the original
  NSEvent for Korean IME, the `lastPerformKeyEvent` round-trip for ⌘/⌃ keys.
- `Ghostty.App.swift` — runtime callbacks, action handling.
- `src/config/Config.zig` — default keybinds (search `.key = .{ .unicode`).

## Threads and isolation

- `ghostty_init` first (main.swift), then one `ghostty_app_t` (`GhosttyRuntime.shared`).
- `wakeup_cb` is called from **any thread** (the renderer's, typically) → hop
  to main and `ghostty_app_tick`. Every other callback runs inside a tick or a
  surface call, i.e. on main.
- Swift 6: the callback closures are built in a `nonisolated static` function.
  Written inside the `@MainActor` class they are inferred main-actor isolated,
  and Swift inserts an executor check that traps on the renderer thread (the
  app aborted on its first frame — `swift_task_isCurrentExecutorImpl` in
  thread `renderer`). Raw pointers crossing into `MainActor.assumeIsolated`
  are re-bound `nonisolated(unsafe)`.
- `ghostty_surface_new` gets the NSView (unretained) as `nsview` and
  `userdata`; libghostty installs its own Metal layer. Free the surface
  (`TerminalView.close()`) before the view goes away.

## Keybind collisions

A Ghostty binding is consumed in `performKeyEquivalent` before the menu sees
the key. If the action is then unhandled, the key does **nothing**. Checked
against v1.4.0 defaults (v1.4.0 added only ⌃⇧↑/↓, jump_to_prompt — free in
Overterm):

| Key | Ghostty action | Overterm |
|---|---|---|
| ⌘T / ⌘W / ⌥⌘W | new_tab / close_surface / close_tab | handled → Overterm tabs |
| ⇧⌘W, ⌥⇧⌘W | close_window, close_all_windows | handled → window close |
| ⇧⌘P | toggle_command_palette | handled → Overterm palette |
| ⌘K | clear_screen | handled → Overterm palette; clearing moved to ⇧⌘K, and `ghosttyLines` writes the unbind |
| ⌘N | new_window | handled → File ▸ New Window (TERM-G3) |
| ⌥⌘I | inspector | answered: the header says Ghostty's inspector isn't part of Overterm |
| ⌘⏎ | toggle_fullscreen | handled → the window's full screen (⌃⌘F, its other key, is Focus on This Group and unbound) |
| ⇧⌘, | reload_config | handled → the config read again, said in the header |
| ⌘D, ⇧⌘D | new_split | handled → Overterm splits, which pass the action back to Ghostty |
| ⌘B, ⌥⌘C/X/D/G/U, ⇧⌘N, ⌘S | — | free; Overterm menu items |

Every default the app is asked to carry out is listed with its answer in
`GhosttyDefaultKeys` (`Sources/Overterm/Ghostty/`); `GhosttyDefaultKeysTests`
fails when `Scripts/build-ghosttykit.sh` pins another Ghostty, so a bump reads
`Config.zig`'s macOS defaults again. When adding a shortcut, grep `Config.zig` first. The user's own
`~/Library/Application Support/com.mitchellh.ghostty/config` (or
`~/.config/ghostty/config`) applies too.

## Clipboard

A paste libghostty flags (a line break no bracketed paste frames, or the
bracketed-paste end sequence inside it) and a program reading the clipboard
(OSC 52, under the default `clipboard-read = ask`) come to
`confirm_read_clipboard_cb`. `ClipboardConfirmation` says what to ask, and
the window asks in a sheet over the selected tab, one sheet at a time, and
only a click hands anything over
(Return answers Deny, Esc answers Cancel). Allowed, the request is completed
*confirmed* with the text the sheet showed; denied, it is denied
(`ghostty_surface_deny_clipboard_request`, Ghostty 1.4): a denied OSC 52
read gets an empty reply from libghostty, a denied paste doesn't happen.
Before 1.4 there was no deny — a denial was completed confirmed with `""`,
since completed unconfirmed libghostty asks again at once, and Overterm once
looped that way until the stack overflowed. A read serves `text/plain`
alone (files as their quoted paths).
A write with `confirm = true` (`clipboard-write = ask`) is asked about the
same way (`ClipboardConfirmation(write:)`); allowed, exactly the text the
sheet showed is written, refused, nothing is.

A request from a tab out of sight, or one made while a sheet is up, is
neither asked about nor refused silently (TERM-U13,
`ClipboardConfirmation.decide`): it is kept unanswered — its pane's header
and its tab say so (`PaneBlocks.clipboardWord`, `TabActivity.clipboardAsked`)
— and asked when its tab is looked at (`showHeldClipboard`, from
`markSelectedSeen` and after each sheet). Nobody looks within
`ClipboardConfirmation.holdLimit` (60 s), it is denied and the header says
"refused in the background". One request a pane is kept; another from it,
or a paste behind a sheet, is denied at once and said — a paste handed over
later would land in whatever runs then.

The macOS "selection clipboard" is a private named pasteboard. An isolated
run (E2E) gets a private standard clipboard too, so tests never touch the
user's.

## Selection from outside, and scrolling

v1.4.0 has no call that sets a selection: `adjust_selection` moves the end of
one the mouse made, `select_all` copies as well, and a made-up mouse press
may be reported to the program, open a link or move the prompt's cursor. Copy
mode (`CopyModeSession`) therefore draws its own over two calls that answer at
once: `scroll_to_row:N` (0 the oldest row; the last screenful follows the
output, any other stays on its rows as output arrives) and
`ghostty_surface_read_text` over exact viewport points, one row or all of
them, a wrapped line read whole coming back as one. `scroll_to_top`,
`scroll_page_lines` and `jump_to_prompt` go through the IO thread and land
later; the scrollbar's numbers come a frame late. No call says where the grid
begins: `TerminalView.gridOrigin` works it out from `ghostty_surface_ime_point`.
