# Debugging

## Look at the UI without touching the screen

Don't script clicks or keystrokes (osascript, System Events, CGEvent): they go
to whatever has focus, which may be the user's own terminal. Use the built-in
diagnostic mode instead — it only acts on its own window:

```sh
make app
OVERTERM_DUMP_LAYOUT=$PWD/README.md \
OVERTERM_DUMP_PNG=/tmp/overterm.png \
  ./Overterm.app/Contents/MacOS/Overterm
```

It starts a fresh window (no session restore, no autosave, divider positions
neither restored nor saved), opens the file in the editor after 1 s (an empty
`OVERTERM_DUMP_LAYOUT=` opens none), and after another 1.5 s:

1. prints the view tree with frames (and `HIDDEN`) plus each outer split
   item's width to stderr;
2. with `OVERTERM_DUMP_PNG`, writes a capture of the **composited window**
   (`CGWindowListCreateImage` of its own window — no Screen Recording
   permission needed). `cacheDisplay(in:to:)` is useless here: it misses
   layer-backed content (the editor text, AppKit headers) and draws a fake
   white strip;
3. drags both split dividers 80 pt with in-process mouse events (posted to
   its own queue) 3 pt off the drawn line, and prints widths before/after;
4. exits.

More switches, combinable:

| Variable | Does |
|---|---|
| `OVERTERM_DUMP_CWD=<dir>` | start the tab there (e.g. a scratch git repo) |
| `OVERTERM_DUMP_DIFF=1` | open the changes pane |
| `OVERTERM_DUMP_RENAME=1` | select the tab and start renaming it (as the UI does); 0.5 s later print whether it is still renaming and who has the keyboard |
| `OVERTERM_DUMP_CLOSE=<s>` | after `<s>` seconds, run Close Tab; print whether the confirmation sheet came up, its text, and the tab count; dismiss it |
| `OVERTERM_DUMP_PEEK=1` | open Tab Peek (making tabs if needed) before the dump, and print where each host's layer actually lands — how the peek's transform was got right |
| `OVERTERM_DUMP_GROUPS=1` | make an island of two tabs before the dump, and print the strip's islands with the tab and chip frames the context-click monitor needs |

The dump also prints a line for each Kubernetes chart on screen in its
window (`KubeChartRegistry`, `KubeChartSummary.dump`): `chart
kubernetes.chart.<subject>.<measure> series=… points=… drawn=… ymax=…
refs=[request=… limit=…] markers=… source=… tier=…` — what was asked
for, what the plot drew after decimation, and its reference lines.

Run it from the **bundle** (`Overterm.app/Contents/MacOS/Overterm`): a bare
`.build/debug/Overterm` crashes in `UNUserNotificationCenter` ("bundleProxy
ForCurrentProcess is nil") and lacks terminfo/shell integration.

Extend `dumpLayoutIfRequested()` in `TerminalWindowController` when a new
layout question comes up, rather than asking the user for screenshots first.

## Crashes

- Exit status 6 with no output = abort (often a Swift isolation trap). Get a
  backtrace:
  ```sh
  printf 'process launch\nthread backtrace all\nkill\n' > /tmp/lldb.cmds
  lldb -b -s /tmp/lldb.cmds .build/debug/Overterm
  ```
  (needs to run outside the Bash tool's sandbox).
- libghostty's embedded crash reporter writes
  `~/.local/state/ghostty/crash/*.ghosttycrash` (~800 KB each, local only).
  Clear them after a crash-debugging session.

### Crash reports from a release

A release's binary is stripped (`Scripts/make-app.sh`, `strip -x`): a report
from it names macOS's functions but gives Overterm's own as
addresses. Each release has the binary it was stripped from beside the DMG,
`Overterm-<version>-symbols.gz` (`Scripts/make-dmg.sh`). With it, `atos` gives
the names back; the load address is the one the report lists for Overterm
under Binary Images, and the UUID there must be the file's:

```sh
gunzip -k Overterm-2.0.2-symbols.gz
dwarfdump --uuid Overterm-2.0.2-symbols
atos -o Overterm-2.0.2-symbols -arch arm64 -l 0x104c50000 0x10f280eb0
```

For a `make app` or `make install` of one's own, `.build/release/Overterm` is
that binary until the next build. A debug build is never stripped.

## Logs

```sh
log stream --level debug --predicate 'subsystem == "io.github.overcraft-hq.overterm" OR subsystem == "com.mitchellh.ghostty"'
```

libghostty logs config diagnostics, the resources dir it found ("ghostty
terminfo not found" = not running from a bundle), shell integration, renderer.

## Tests

```sh
make test          # = swift test
```

Must run **outside the Bash tool's sandbox**: tests spawn git (`Process`) and
FSEvents, and the sandboxed run dies with signal 11. They create temp repos and
clean up. Async models (`DiffModel`) supersede older refreshes by design —
tests wait for the model to settle (`eventually { … }`) instead of asserting
right after one call.

A past bug the suite caught: `DirectoryWatcher` freed without stopping its
FSEvents stream → the next event called into freed memory. Watchers now stop
in `deinit`.

## State on disk

| Reset | How |
|---|---|
| Tabs | delete `~/Library/Application Support/Overterm/session.json` |
| Snippets | delete `…/Overterm/snippets.json` (the list starts empty) |
| Divider positions | `defaults delete io.github.overcraft-hq.overterm "NSSplitView Subview Frames OvertermColumns.v5"` |
| Panels shown | `defaults delete io.github.overcraft-hq.overterm sidebarVisible` / `diffVisible` / `sidebarPanel` / `overgitSections` |
| The app files open in (asked again next time) | `defaults delete io.github.overcraft-hq.overterm openWithApp` |

## Things that looked like bugs elsewhere

| Symptom | Cause |
|---|---|
| Right-click on a tab does nothing | Title bar eats right-clicks; handled by the window's event monitor, not SwiftUI `.contextMenu`. |
| Divider "can't be dragged" | 1 pt hit area; `WideDividerSplitViewController`. Also check a stale autosave with a different column count. |
| A pane shows only line numbers | Text container of width 0; or the text view autoresizing with the clip view (scrolled into the middle). |
| Something paints over a neighbour | macOS 14+ views don't clip; `clipsToBounds = true`. |
| Snippet "Run" doesn't run | Bracketed paste: newline is literal → `pressReturn()`. |
| A key does nothing | A Ghostty default binding consumed it and the action is unhandled — see docs/ghostty.md. |
| Esc in the find bar does nothing; the keyboard jumps back into the bar | Something takes the keyboard back whenever a terminal takes it. The bar rebinds on every terminal focus; only a search starting may focus its field (`bindSearchBar`, `dropFirst`). With text, Esc is two steps, as in Ghostty: back to the terminal, then Ghostty's `escape` → `end_search` closes it. |
| `git check-ignore -z` fails | `-z` only works with `--stdin`; parse lines. |
| App not in Launchpad | `make install` (the build lands in the repo). |
| The microphone is asked for again after every update | The install is ad hoc, a new app to macOS each time: set `SIGN_IDENTITY` (README, Build). |
| Tab rename ends as soon as it starts | Something took first responder after it began — re-selecting the tab used to (focus → terminal). `OVERTERM_DUMP_RENAME` checks it. |
| Diff empty in a fresh repo | No HEAD yet: diff against the empty tree (`DiffModel.emptyTree`); `restore --staged` needs HEAD, use `rm --cached --force`. |
| Idle shell reported as running | Shell integration hasn't reported the prompt yet (first seconds after launch). |
| The app aborts with `Swift/FlatMap.swift: Unexpectedly found nil` while an agent starts or exits | `lazy.compactMap(…).first` read a pane's process tree twice and force-unwrapped the second read, by which time the agent was gone. Read live state once, in a loop (`TerminalWindowController.firstAgent`). |
| Keyboard Shortcuts shows another key than `MainMenu` sets (Settings… as ⌘Ö) | AppKit localizes menu key equivalents to the keyboard layout, keeping the physical key (Turkish Q: ⌘, → ⌘Ö), once the app's run loop runs; `keyEquivalent` then reads the localized one. The list reads the live menus, so it matches what the menu shows — expect keys from the menu item, not a literal. |
