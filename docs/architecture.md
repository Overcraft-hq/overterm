# Architecture

One process, one or more windows (TERM-G3: Windows, below), everything on the main thread except
libghostty's own threads and git calls.

## Targets

The app's code is a stack of library modules in one package, each over the
ones below it, so a release build optimises them on several cores (whole
module, each its own) and a change rebuilds what is above it only:

| Module | What |
|---|---|
| `OvertermCore` | what depends on nothing else of the app: the parsers and pure models (BruFile, Protobuf, TerraformPlan and its kin, EditCommands, Vim, LSPGlob, BSON, SQLText…), git's readers, the shell's words, the transport, `Secrets` |
| `Overterm` | the shell under the features: tabs, terminals and Ghostty, splits, the editor, settings, the sidebar's panels, Activity's census, the API client, notes, the browser — and the few pieces of a feature it holds itself (`Sources/Overterm/Kubernetes/`: `KubeForwardPill`, `KubeLogScrub`…) |
| `OvertermAPI` | the API client (Kubernetes reads a forward's API through it) |
| `OvertermDatabase` | the database client |
| `OvertermDocker` | Docker (over the databases: its containers' clients) |
| `OvertermKubernetes` | Kubernetes (over Docker — its images and CLI — and the API client) |
| `OvertermTerraform` | Terraform (over Kubernetes: a context's class) |
| `OvertermOvergit` | the git panel (⌥⌘G), beside the features: only the window shows it |
| `OvertermNotes` | the notes vault (⌥⌘N), beside the features; the editor reaches a note's Live Preview, reading view, drawing, completion and templates through `EditorNotes` (`NotesEditor`) |
| `OvertermSimulator` | the iOS simulator in the browser's column (the column itself is the window's) |
| `OvertermUsage` | what the agents have spent: the pane, and the strip's chip the window hands the tab bar (`TabBarView.usageChip`) |
| `OvertermSettingsPage` | ⌘,'s page, the themes' gallery, preview and editor (the settings store, the schema and the theme catalog are the shell's) |
| `OvertermAgents` | the agents' overview (⇧⌘A) and the Sessions panel (a tab's agent, `PaneAgent`, is the shell's) |
| `OvertermActivity` | the Activity page (⌥⌘A): its rows, filters, ports' holders, verbs' questions, and agents' `port_`/`proc_` tools (`ActivityFeature`); the census, `ProcessSignals` and a pill's port freeing are the shell's |
| `OvertermShell` | the window and what holds the features together: `TerminalWindowController` and its extensions, the app delegate, the menus, the right slot, the sidebar, Tab Info, the Inbox's view, the review page; `OvertermFeatures` |
| `OvertermE2E` | the end-to-end scenarios and their servers (`E2ERunner`, `E2E*Server`), over the shell: every file `#if E2E`, so a shipped app's module is empty; the app's `main.swift` hands the shell its start (`AppDelegate.e2eStart`) |

`OvertermApp` (`Sources/OvertermApp/main.swift`) calls `AppMain.run()`; its
product keeps the binary's name, `Overterm` (`.build/debug/Overterm`, what
`Scripts/make-app.sh` copies into the bundle). Each module re-exports the
ones below it (`Exports.swift`), so no file names them, and says
`Settings` and `Tab` are the app's (SwiftUI has both names too). The tests
`@testable import` every module.

What a module shares is `package`, not `internal`: every declaration a
type's members or the top level make, marked once by a SwiftSyntax rewriter
(a new one is written `package`). SwiftPM's implicit memberwise
initialiser is internal whatever the struct's access, so a struct built
from above says its own `package init`, with the same parameters and
defaults; a class with none says `init()`.

The shell can't name a feature above it. Where it asks one something, the
feature answers through a hook it sets in `OvertermFeatures.install`
(`Sources/OvertermShell/Features.swift`, each feature's `…Feature.install`),
which `FeatureHooks.ensure()` looks up by its Objective-C name the first time
a hook is read — the app and a unit test (which never runs `AppMain`) get
them alike; install sets storage only, never reads a hook. The editor's
(`EditorHooks`: a buffer's console, manifest, request or Terraform folder
attached, shown, completed, formatted, saved; a new request's draft), an agent's tools (`BrowserMCP.Provider`,
in the order they are offered), a tab's Kubernetes badge
(`Tab.kubeBadgeHook`), a setting's entry fields
(`SettingsSchema.entryFields`), terraform-ls's environment, what a pane's
command tells Kubernetes (`PaneBlocks.commandNoticed`). A feature's field on
a shell type is kept there untyped (`Tab.kubeAlertsStorage`,
`EditorBuffer.consolePart`, `TerminalView.kubePinStorage`) and read typed by
the feature's extension (`Tab+Kubernetes.swift`, `DatabaseEditor.swift`); a
window the shell reaches is a `TerminalWindowHost`. Resources are the
bundle's (`Bundle.main`): no module has SwiftPM's.

The end-to-end scenarios (`Sources/OvertermE2E`, the `OvertermE2E` module over the shell — `main.swift` sets `AppDelegate.e2eStart` where the build has them) and the tests' fake servers
(every `Fake*.swift`: `FakeDockerEngine`, `FakeSSHHost`, `FakeKubeAPI` and its
parts, `FakeTerraformBackend`) are `#if E2E`, about 45,000 lines a shipped app
never runs. Package.swift defines `E2E` in every debug build, and in a release
build only with the package's `E2E` trait (`swift build -c release --traits
E2E`, `make app TRAITS=E2E` — `make e2e`'s app). A release build without it,
the one released, carries none of them and doesn't spend its optimiser on
them; launched with `OVERTERM_E2E` it says it has no scenarios and quits (2).
`make-app.sh` writes the build's configuration and traits into Info.plist
(`OvertermBuildConfiguration`, `OvertermBuildTraits`) and `make-dmg.sh` packs
only a release one without traits. swift-format leaves `#if` blocks
unindented (`indentConditionalCompilationBlocks`), so a file wrapped whole
keeps its lines as they were.

## Window layout

```
┌─ tab strip (SwiftUI, in the title bar) ──── 3 waiting ── ± +N −M ─┐
│  ╭──────────╮ ╭──────────────────────────╮ ╭─────────╮ ╭────────╮ │
│  │ sidebar  │ │ pane header  ⊞ ⊟ ⤢ ✕     │ │ editor  │ │ right  │ │
│  │ Files /  │ ├──────────────────────────┤ │ pane    │ │ pane   │ │
│  │ Overgit /│ │ terminal container       │ │(opens on│ │(changes│ │
│  │Sessions /│ │ (every tab's SplitHostView;│ a file │ │ PR,    │ │
│  │ Snippets │ │  only the selected one   │ │  click) │ │ usage, │ │
│  │ (⌘B)     │ │  visible)                │ │         │ │ commit)│ │
│  ╰──────────╯ ╰──────────────────────────╯ ╰─────────╯ ╰────────╯ │
└───────────────────────────────────────────────────────────────────┘
      + ⌘K palette: an overlay over the whole content view
      + ⌘F search: an overlay over the terminal container; a compact find
        bar in its top-right corner while a terminal search is kept
      + Tab Peek (⇧⌘E, three fingers down): every tab's host scaled into a
        card inside the terminal container, chrome drawn over them
```

- **The keyboard between columns** (`TerminalWindowController+Columns`, A11Y-U3): Focus the Sidebar, Terminal, Editor, Right Pane, Inbox (⌃⌥⌘1–5, left to right) and Next/Previous Column (F6, ⇧F6) — ⌃⌥⌘ and F6 are none of Ghostty v1.4.0's defaults. A closed column is a beep, never opened for it; which column has the keyboard is the one whose view holds the first responder (`focusedColumn`). Only these commands, or a click, move it: a column appearing or its content changing never takes it. The sidebar's keys (A11Y-U2) are `SidebarKeyView`'s, a view behind the panel that takes the keyboard only when given it (`sidebarKeyTarget`) and hands keys to `sidebarKey`: in Files ↑↓/jk move (`FileTreeModel.moveSelection`), →/← open and close a folder or go to its child or parent, ↩ opens; in Overgit they stand on the sections' titles, an open Changes' files (GIT-U1: `KeyItem.conflict`/`.change`, in `OvergitChangeList.keyItems`' order — the order drawn) and an open Commits' commits (`OvergitModel.keyFocus`), ↩ opens the commit, the file's diff or a conflict at its first marker, or toggles the section; Space stages, unstages or marks resolved — markers left asked as the box asks — and stands on the next file of the group (`OvergitChangeList.after`); `c` asks the commit message for the keyboard (`wantsCommitFocus`, taken by the field once drawn); `m` or ⇧F10 opens the row's menu at the row (`OvergitKeyAnchor`) — one `OvergitMenuEntry` list drawn by SwiftUI for the right click and as an `NSMenu` for the key, its questions (`discarding`, `taking`, `markingAnyway`) the model's; a click on a row stands there and gives the sidebar the keyboard (`OvergitModel.clicked`); an open Worktrees' worktrees are rows too (`KeyItem.worktree`, by path, from the window's `WorktreeModel`), ↩ opening one as a click does; in Sessions and Snippets ↑↓/jk move the row the keyboard stands on (`SidebarModel.sessionKey`/`snippetKey`, walked by `SidebarKeyList`, pure), ↩ resumes a session (⇧↩ in a new tab) or types a snippet in without running it, as a click, `r` runs it and `e` edits it; Esc gives the keyboard back to the terminal everywhere. The row moved to is scrolled into view. `m` or ⇧F10 opens the row's menu in Files, Sessions, Snippets and Terraform's roots too (docs/vocabulary.md, rule 16): `OvergitMenuEntry` became the sidebar's `RowMenuEntry` (`Sources/Overterm/Sidebar/RowMenu.swift`; greyed entries `.unavailable`, Open With's apps a `.drawn` submenu each side builds from `ExternalOpener`), each panel's rows one list (`SidebarRowMenus`, `TerraformRootMenu`) drawn by `RowMenuEntries` for the right click and by `RowMenuEntry.menu` at the row the keyboard stands on (`RowMenuAnchor`, held by `SidebarModel.keyAnchor` and `TerraformPanelModel.keyAnchor`); a scenario reads the titles through `sidebarMenuRecorder`.
- **A pane's right-click menu** (`TerminalWindowController+PaneMenu`, TERM-U1): `TerminalView.menu(for:)` answers a right press — which AppKit asks only after `rightMouseDown` found libghostty didn't take it, so a program reading the mouse keeps it — and every ⌃-click, through the `TerminalView.contextMenu` hook each window's controller sets. Its entries are `PaneMenu.groups` (pure: the Edit, View and Panes menus' commands and the header's, greyed when they can't be done now, never left out); opening it gives the pane under the pointer the keyboard, so each acts on that pane.
- **A pane read by VoiceOver** (`TerminalWindowController+PaneAccessibility`, A11Y-G1): `TerminalView` is a text area — its label "Terminal, <tab>" (a split's "pane N of M"), its value the viewport's text (`visibleText`), its selection libghostty's, and the line and range calls AppKit asks for over that value; `TerminalAccessibility` (pure) trims each row's padding and finds the selection in the value. Both texts go through the `TerminalView.accessibilityText` hook first, which the window sets to `askSelection`'s scrub: a pinned tab's, a pod's or a pane that printed Terraform's secrets is read as ⌘L hands it on. A selection changed by the mouse posts `selectedTextChanged`; the screen is read when VoiceOver asks, never pushed.
- **Reduce Motion is asked in one place** (`Motion`, `Sources/OvertermCore/Motion.swift`, A11Y-U4): `NSWorkspace`'s `accessibilityDisplayShouldReduceMotion`, followed through `accessibilityDisplayOptionsDidChangeNotification`, with an `override` a test or a scenario sets — SwiftUI's own `accessibilityReduceMotion` can't be set from outside. Every animation asks it: the columns collapsing and opening (`setCollapsed`, never `animator()` directly), Tab Peek (opened and closed in one step, the cards not following the fingers), the tab status loops, and SwiftUI's through `withMotion` and `.motionAnimation`. With it on, a change lands at once.
- **A status dot never says its state by colour alone** (`StatusDot`, `Sources/OvertermCore/StatusDot.swift`, A11Y-U5): every dot that shows a state — a database or bucket connection, the SQL console's, an MCP server's, Docker's containers, projects, test runs, engine and toolkit clients, Kubernetes' proxy, contexts, forwards, the rail's workloads and pods, its GitOps owners, the resource tree, a marked app's members, the Overview's cards and phases, the pinned health cards, the Sessions panel's running mark, a log's Following — is a `StatusDot` of a `StatusDotKind` (good, failed, pending, idle) with a word VoiceOver reads. With Differentiate Without Colour on (`StatusShapes`, asked in one place as `Motion` is, its `override` for tests and scenarios) each kind takes a shape: a check, a cross, a ring, the plain dot; without it the dots look as they always did. The mapping is pure (`StatusDotKind.shape`), and each feature's states map to a kind and a word beside their colour (`DatabaseStatusDot.status`, `DockerStatusStyle.status`, `MCPServersSection.kind`/`word`, `KubeTreeHealth.dotKind`/`word`). Colour that names a thing rather than a state — a group's colour, a chart's series — is left as it is.
- **The strip's tabs and chips are elements** (`StripElement`, `Sources/Overterm/Tabs/StripAccessibility.swift`, A11Y-G2): the press view in front of each tab and island chip (`StripPressNSView`) is the one element a screen reader finds — a tab a radio button with the `AXTabButton` subrole, selected as the strip draws it; a chip a button whose value is "collapsed" or "expanded". The label comes from what the strip shows, pure: a tab's name as `Announcer.tabName` says it (masked, short), its agent or kind, "in <island>", pinned, suspended or its state's words (`GroupFocus.describe`; never a mark's note), its Kubernetes context ("production context …"); a chip's name, "group of N tabs", how many need you or work, "current". VoiceOver's press does what a click does (a tab selected, an island folded), and the rest are named actions — a tab's Close Tab, a chip's Go to Group and Rename Group; the × says "Close <name>". The drawn content behind is hidden from accessibility but for the name field while renaming, so nothing is said twice. None of it is asked by `hitTest` or AppKit's press handling, so what a click reaches is unchanged (`layout`). The attention, suspended and stashed chips carry a label and their count as the value. The `groups` and `attention` scenarios read the elements off the views (`E2ERunner+StripAccessibility`): SwiftUI builds the toolbar's accessibility tree lazily.
- **What VoiceOver is told, said in one place** (`Announcer`, `Sources/Overterm/Window/Announcer.swift`, A11Y-G4): `NSAccessibility.post(.announcementRequested)` with a priority, only while VoiceOver runs (`NSWorkspace.isVoiceOverEnabled`), app in front or not. A tab whose mark goes up to "needs you" (high) or "failed" (medium) is said from `notifyUnlessHeld`, after the focused island's hold — a finish is not; a Kubernetes write's end is said as the page shows it (`KubernetesPageModel.writeStatus`, `KubeWriteStatus.announcement`, a failure high). The words are short and masked (`spoken`: one line, no URL's password, 120 characters; a tab by its given name or its title's words through `Secrets.maskArguments`, `tabName`) — never a mark's note, which is the pane's or the agent's own text. The same words within 10 s are said once and medium ones at most three in 10 s (`admits`, pure); a high one is not held back by a burst. An isolated run or a unit test records instead of posting (`records`, `recorded` — `Motion`'s override in its place), which the `attention` scenario and `kubernetesVerbs` read.
- **Settings ▸ Accessibility** (`AccessibilityOptions`, `Sources/Overterm/Settings/AccessibilityOptions.swift`, A11Y-N1): four `SettingsSchema` entries, each following macOS until set — `accessibility.motion` (system, reduced, full) is `Motion.preference`; `accessibility.contrast` (system, standard, high) is `IncreaseContrast.preference` (`Sources/OvertermCore/IncreaseContrast.swift`, `Motion`'s pattern over the system's Increase Contrast), which the window hands to `ChromeTheme.apply(highContrast:)` — the secondary and tertiary text floored at 7:1 and 4.5:1 (`ChromeContrast.floors(high:)`), the hairlines, edges and selected row heavier — and repaints on a change; `accessibility.statusShapes` (system, always) is `StatusShapes.always`; `accessibility.announceAgents` is `Announcer.announcesMarks` (a tab's mark said or not; a write's outcome always is). `AccessibilityOptions.start()` applies them at launch and on each change (`Settings.changes`); a test's or a scenario's `override` still wins. Nothing changes for anyone who leaves them, but that Increase Contrast, followed by default, now raises the chrome's too. The `settings` scenario finds and draws the section, `appearance` shows each effect (`E2ERunner+AccessibilitySettings`).
- **Reduce Transparency is followed** (`ReduceTransparency`, `Sources/OvertermCore/ReduceTransparency.swift`, A11Y-G5; `IncreaseContrast`'s pattern — the other half of the item, Increase Contrast, is A11Y-N1's above): `NSWorkspace`'s `accessibilityDisplayShouldReduceTransparency`, followed through `accessibilityDisplayOptionsDidChangeNotification`, with an `override` a test or a scenario sets. On, the window is opaque whatever Settings ▸ Appearance ▸ Opacity says: `windowOpacity` is 1 (`ReduceTransparency.opacity`), so `ChromeTheme` paints its ground and the window its own background, and Ghostty's overrides leave `background-opacity` and its blur out (`Settings.windowLines(values:opaque:)`; a background image stays). The setting is kept and comes back when macOS lets it; a change rewrites the overrides and repaints the chrome. The `appearance` scenario turns it on and off over a translucent window.
- **The drawn views say what they draw** (A11Y-G6): a commit row in Overgit is one element whose label is `CommitRowRefs.accessibilityLabel` (pure: subject, short SHA, author and age, HEAD, its branches, remotes and tags, and the graph beside it in words — a merge of N parents, N branches joining here, a branch's newest commit); its `GraphGutter` is hidden. The scroll map is one element, "Scrollback map", its value `CommandLedger.accessibilitySummary` (pure: "N commands, M failed", one running; "No commands yet"), hidden while the map is. The notes graph's canvas offers its notes as elements of their own (NOTE-U9, `NotesGraph.spoken`, `accessibilityLabel`): the open note first, then what its filter finds, then the most linked, at most 200 — a press opens one. The time charts already carried a summary.
- **The git rows are buttons, said in words** (GIT-U15): Overgit's change, conflict, branch, pull request, stash and plain rows, and a review's file row, are each one element with a button's trait — its press what a click does (`.accessibilityAction(.default, …)`), its label `GitRowSpeech`'s (pure, OvertermCore: the name first, then what a letter, a mark or a glyph only shows — "app.swift, modified, in Sources, 3 lines added, 1 removed"; a branch's ahead/behind and a gone upstream; a pull request's marks and CI), the stage box's state its value ("staged", "partly staged", "not staged"; a review row's "viewed"), its menu its named actions (`overgitRowActions`, `OvergitMenuEntry.actions`: a submenu's items as "Copy ▸ Path"). Icon buttons in the changes and Pull Request panes are named by their tooltip, not their symbol; `CIGlyph` and a check's glyph say passing, failing, running. The `overgit` scenario's `gitRowsAccessibilityChecks` and the review scenario's `reviewRowAccessibilityChecks` read them with `accessibilityTree(true)`.
- **An accessibility audit as a scenario** (`AccessibilityAudit`, `Sources/OvertermCore/AccessibilityAudit.swift`, pure; scenario `accessibilityAudit`, A11Y-N2): the isolated app's window walked through each element's own accessibility methods — `accessibilityChildren` and visible subviews, a table's shown row views — on the terminal, each sidebar panel, Settings and the Docker, Kubernetes, Activity and Terraform pages; nothing pressed, posted or typed. It fails on a pressable element (button, checkbox, popup, menu button, link) that says nothing — a window's own buttons by their subrole, a stepper's arrows and a scroll bar's parts by their control —, a list row with no label, and something taking a click (`AXPress`) as a group, text or picture. Labels first: whether the app is a full VoiceOver target is decision D-16 (#38), and contrast has its own floor. What it can't judge, it says: a window that is never key — an E2E run's — builds no SwiftUI accessibility nodes, so SwiftUI's own content is out of reach, and the AppKit controls SwiftUI draws (a Toggle's switch, a Menu's popup cell, a split button's segment) carry their label on such a node: counted as not judged (`Report.unverified`), never passed as labelled. The image-only menus it found (Overgit's filter and More, the API, Notes and Database panels' headers, Docker's engine menu, the strip's +) and Settings' controls, whose own label is hidden, got `accessibilityLabel`s.
- **Numbers are said as written** (A11Y-U7): a string literal with an interpolation given to SwiftUI as a title (`Text`, `Button`, `Label`, `.help`, `.accessibilityLabel`…) is a `LocalizedStringKey`, which formats its numbers for the locale — Redis's MONITOR note read "2.000 commands" in Turkish, a port "8.080", a pull request "#1.234". Overterm has no translations, so every such literal is `Text(verbatim:)` or `"…" as String` (a date by `.formatted(…)` inside it). `VerbatimTextTests` scans `Sources` and fails on a new one.
- **The chrome's text has a contrast floor** (`ChromeContrast`, A11Y-U1): the secondary and tertiary text start at 62% and 54% of the foreground and are raised — more opaque, then mixed toward white or black, whichever reads better by the grounds' luminance — until they read at 4.5:1 and 3:1 on the window, the cards and the terminal's background. `ChromeContrastTests` checks every bundled theme; on grounds where no colour reaches the floor (a saturated red), the best one does.
- Each column is a **card** (`CardColumn`): rounded 10 pt, hairlined, clipping its content, and on a light ground casting a shadow. What shows between two cards is the window's own colour (`ChromeTheme.win`), and **each card keeps half the 10 pt gap on each side** (`CardColumn.gap`). The split view's divider measures and draws nothing (`GapSplitView`), and `WideDividerSplitViewController` widens it to a 10 pt grab band over that gap, so the columns can still be dragged.

  The gap was the divider first — one number, and a grab area for free — but **a divider is measured even for a collapsed item**: with the editor, the changes pane and the inbox all shut, 30 pt of window went dead down the right-hand side, and a shut column *between* two open ones doubled the gap there. A card's own margin is only spent when the card is on screen. The `layout` E2E scenario measures both.
- A card's top reaches into the title bar, which is taller than the strip. So it refuses to drag the window and zeroes the safe-area inset SwiftUI would otherwise add, and is otherwise transparent to what it wraps — flipped, and it hands on a context menu it does not have.
- One split (`split`, vertical, autosave `OvertermColumns.v5`): sidebar | terminal | editor | browser | inbox | right pane. Bump the key's version whenever a column's width means something new, or stale positions get applied.
- **The right of the window is one slot** (`RightSlot`, `TerminalWindowController+Browser`): the browser column (the simulator with it) and the pane the changes, the pull request and the usage share. Opening one takes the slot from the other and remembers it (`displacedSlot`); closing it gives the slot back. Open together, the browser sat between the terminal and the pane with all four columns too narrow to work in. A pane that only stepped aside is not a choice to close it — `setRightPaneShown(_:remember:)` writes the "changes pane is open" default for your own ⌥⌘D, not for the browser's.
- **The strip's empty space is the drag area, whatever is over it** (`TabStripHostingView.hitTest`). It is the title bar: it has to move the window, and zoom it when double-clicked. The tabs scroll, and the scroll view's clip view answered for the space beside them — `mouseDownCanMoveWindow` moves the window, but AppKit zooms no window for a background drag, so double-clicking the title bar quietly stopped zooming. Such an answer is handed to `WindowDragView`, which does both. The `layout` scenario checks the view that answers, in three places along the strip, and that that view zooms: "something draggable is under there" passed through the whole regression.
- The **tab strip is 52 pt** (`TabStripHostingView.height`). The unified toolbar's title bar measures 66, but AppKit centres the traffic lights in the top 52 — so the strip is that row and the tabs line up with the lights; the 14 pt below is title bar the cards take.
- Every terminal pane carries a **38 pt header** (`PaneHeaderView`): what is running there, its island, its status, its ports, and split / split / zoom / close. The terminal gives up the room, not the pane's share of the tab. The host frames it; the window supplies it (`SplitHostView.makeHeader`), because what goes in it needs the tab and the window's actions.
- **A mark is the pane's that raised it** (TERM-U8): a pane's bell, notification, progress or long command that raises the tab's mark records that pane (`Tab.marked(by:)`), with the mark and its note — a mark raised another way since (a cluster's, a CI run's, cleared and raised again) isn't the pane's (`markedTerminal`). That pane's header says the tab's state (`statusTerminal`, else the focused pane's), and going to the tab — the Inbox, the attention chip, ⌥⌘↓, a notification — focuses it (`reveal(tabID:)`), else the pane that last asked.
- **A tab out of sight that starts waiting says so in the window** (AGT-U9): macOS shows Overterm's notifications only while it is in the background, so in front the strip's mark was all there was. `notifyUnlessHeld` — past a group's focus, as the system's notification is — hands the mark to `noticeInApp` (`TerminalWindowController+InAppNotice`), which puts up `InAppNotice` in that window's top right corner when `InAppNotice.shows` (pure) says so: the mark `.waiting`, Overterm in front (`appIsActive`, a scenario's by hand), the tab not the one on screen and `notifications.inApp` on. It names the tab and its agent and says the question on its screen (`askedChoices`), else its note; Open reveals the tab and gives its terminal the keyboard, and it goes after 12 s, at ×, or once its tab is selected. It never takes the keyboard (`InAppNoticeHostingView`) and offers no answer — an answer is typed only from a card that reads the screen again. `notifications.sound` switches the system notification's sound. The `groups` scenario checks it (`E2ERunner+InAppNotice`).
- **A waiting agent is answered from its notification** (AGT-U9's second half, D-12 (b); no server, this Mac only). `notifyUnlessHeld` asks `notificationAnswers(for:)` (`TerminalWindowController+NotificationAnswers`) for the tab's own mark: the Inbox's card for it, read now — its choices (`AgentPrompt`), else a reply where `InboxModel.repliable` takes one —, made into `NotificationAnswers` (pure: only with an agent seen in the pane that asks, never at a Terraform ask or an MCP write's, at most four choices, the one that says no destructive, then Open; `notifications.answers`). `AttentionNotifier` registers a `UNNotificationCategory` a set of buttons (choices answer in the background, Open comes forward, a `UNTextInputNotificationAction` for the reply), keeps the question the buttons were made for (`asked`), and the body says the question with the lines above it, scrubbed by `askSelection`. The app delegate's `didReceive` — nonisolated, the response read there as plain values (`NotificationAnswers.response`) — hands it to `handleNotification`: a choice goes through `answer(_:in:asked:)` (Terraform and the screen read again, the same question and choice), a reply through `replyFromInbox` (control characters dropped); when either refuses, the tab opens instead. The `inbox` scenario checks it through those methods (`E2ERunner+NotificationAnswers`); nothing is posted in a test.
- Colours come from `ChromeTheme`, one object per window built from libghostty's background and foreground and held by every SwiftUI root. Three grounds a step apart — `win` (between the cards), `card` (a panel), `term` (the terminal) — then text in three weights, fills, and the status colours. A theme picked in Settings ▸ Themes reloads the config, and `TerminalWindowController.applyTerminalColors` recomputes the object: the views observe it, and the layers nobody binds (the window's background, the cards' fills, the pane dividers) are repainted by hand.
- **The sidebar's panels are a rail down its left edge** (`SidebarRail`, 44 pt): Files, Overgit, Sessions and Snippets, the open one marked by a bar on the edge the way VS Code's activity bar marks it, and Settings and Hide Sidebar at its foot. They were a row of icons across the top, which cost the panel a band of its height and read as part of whichever panel was open; the foot is somewhere for what belongs to no panel. The rail is chrome of a fixed width at every sidebar width, so the **column's minimum is the rail plus a panel that can still be read** (`SidebarRail.minimumSidebarWidth` = 44 + 176), not the old panel minimum with the rail taken out of it — that truncated every file name at the narrowest width. The `layout` scenario checks it.
- Sidebar, diff panel, tab strip, pane headers, palette: SwiftUI in `NSHostingView`/`NSHostingController`. Terminal, editor text, editor header: AppKit.

## Windows

More than one window (TERM-G3, decision D-10): File ▸ New Window (⌘N —
`window.new`, Ghostty's `new_window` too) opens another
`TerminalWindowController` beside the one in front, cascaded from it, with
a tab where a new tab of that window would open (`openWindow(beside:)`;
its tab joins no island — an island is a window's). `WindowList` lists the
controllers in the order they opened, each from its `init`, and takes one
off when its window closes while another stays (the last stays listed: the
app quits after it). Each window keeps its own models — tabs, sidebar,
changes, pages, `ChromeTheme` — and a slot (`WindowList.freeSlot`): the
first slot keeps the one window's frame and column keys
(`OvertermMainWindow`, `OvertermColumns.v5`), a later one its own
(`OvertermWindow<n>`, `OvertermColumns.v5.window<n>`), so two windows'
dividers never move each other.

What used to mean "the window" asks `WindowList`: the window in front
(`front`) for what is aimed at the app — Settings, What's New, a file from
Finder or a drop on the Dock, the editor's database hooks; the window
holding a tab (`owner(ofTab:)`, a controller's `holder(of:)`) for what is
about that tab — a notification's click and answers, an agent's browser and
API calls (`BrowserBridge.resolve`/`resolveAPI` through `locate(pane:)`);
every window for what the app shows once — the Dock badge and the menu bar
item count every window's tabs (`attentionCountsChanged`), and the Inbox
and the Agent overview list every window's tabs, each press answered in
the window holding its tab, the card the pressing window showed handed
along. Quitting asks once over every window's tabs, and every window's
unsaved files.

The session file is every window's (`writeAppSession`): the first
window's part at the top level, where every older file kept its one
window, the others in `otherWindows`. An older file loads as one window; an
older Overterm reads a newer file's first window and ignores the key — a
downgrade loses the other windows' tabs, never the file. Every window's
save writes the whole file, deduplicated; a window's save at quit keeps
its part (`finalSession`) and deletes only the saved texts no window points
at. A window closed while another stays leaves the file (`leaveSession`):
its tabs were closed with it. The last window's close keeps its tabs, as
quitting does. At launch the windows come back in order, only those with
a tab to restore (`SessionState.restoresAnyTab`), and saving starts once
all are back.

A tab moves between windows running (`TerminalWindowController+MoveTabs`):
Window ▸ Move Tab to New Window and Move Group to New Window
(`tabs.moveToNewWindow`, `groups.moveToNewWindow`, no default key, so ⌘K
lists them), and the tab's menu — those two and Move Tab to Window ▸ any
other window —, an island's menu its Move Group. Nothing is closed or
asked: each pane is taken out of its host and wired to the other window
(`releaseViews`/`adoptViews`), its command ledger and the tab's browser
pages go with it, and the tab lands at the end of the other strip,
selected. An island moves whole — name, colour, folder, theme — shown, not
stashed; a tab moved alone joins no island there. A window's only tabs
never move to a new window (nothing would change); moved into another
window, they leave theirs empty, and it closes as after its last tab.

## Ownership

`AppDelegate` → `WindowList`'s `TerminalWindowController`s, each of which owns:

| Object | Role |
|---|---|
| `TabStore` | ordered `Tab`s, selection, pinned-first invariant, drag reorder |
| `Tab` | a `TerminalView` + title, custom name, colour, pin, agent, cwd, `TabActivity` |
| `FileTreeModel` | tree of the selected tab's checkout; lazy listings, FSEvents invalidation, gitignore dimming |
| `WorktreeModel` | `git worktree list` of that repository |
| `DiffModel` | that checkout's changes — uncommitted, or everything on its branch (see Changes pane) — counts (always live — the ± badge), per-file diffs and why each file changed (only while the pane is open), stage/discard/commit; works before the first commit (empty-tree base) |
| `SnippetStore` | `~/Library/Application Support/Overterm/snippets.json` |
| `PaletteModel` | ⌘K query and ranking |
| `SpotlightModel` | ⌘F: one query over the selected terminal's scrollback, the checkout's file names and their contents |
| `EditorViewController` + `EditorDocument` | the file open in the editor pane |

"That checkout" is `Tab.checkoutSource`, in order: an **attached** checkout
(Worktrees → Attach to This Tab), else where the tab's **agent** works
(`Tab.agentDirectory`, the agent process's cwd (any `Agent`) as the census's light
tick reads it every 2 s for every tab of a window on screen, and — a window
off screen has no light tick — `OffScreenAgents` for its tabs where an
agent may work, and an agent's MCP call reads it again first, waiting for
it (`TerminalWindowController.paneCheckout`) — Claude Code chdirs into a
worktree on EnterWorktree, often while the person looks elsewhere), else
the **shell's**
directory (OSC 7 → `Tab.workingDirectory`). Each is turned into a root by
`FileTreeModel.treeRoot(for:)`: the nearest ancestor with a `.git` (a file in a
linked worktree), never promoted to `$HOME`.

## Terminal events → UI

libghostty → `GhosttyRuntime.perform(target:action:)` → the surface's
`TerminalView` → closures set by the window controller:

| Ghostty action | Goes to |
|---|---|
| `SET_TITLE`, `PWD` | tab title, tab cwd (→ tree, worktrees, diff follow) |
| `NEW_TAB`, `CLOSE_TAB`, `GOTO_TAB`, `MOVE_TAB` | the window's tab operations (the user's Ghostty keybinds drive Overterm tabs) |
| `CLOSE_WINDOW`, `CLOSE_ALL_WINDOWS` | window close (with confirmation) |
| `TOGGLE_COMMAND_PALETTE` | Overterm palette |
| `START_SEARCH` | the ⌘F overlay (with Ghostty's needle, if any) |
| `END_SEARCH`, `SEARCH_TOTAL`, `SEARCH_SELECTED` | `TerminalSearch` → the overlay's terminal row and the compact bar's `3/12` |
| `SECURE_INPUT` | `SecureKeyboardEntry` (TERM-N7): the pane's `passwordPrompt` (on, off, toggle — `SecureInput`, pure); macOS's secure input held only while Overterm is active and the key window's first responder is a protected pane — that prompt, or `terminal.secureKeyboardEntry` (Overterm ▸ Secure Keyboard Entry) —, one enable at most (`SecureInput.Latch`), given back on resign, a focus elsewhere and at quit; a lock in the focused pane's header |
| `RING_BELL`, `DESKTOP_NOTIFICATION`, `PROGRESS_REPORT`, `COMMAND_FINISHED` | `TabActivity`: `isWorking` + a ranked mark (waiting > failed > done) → tab strip (breathing glyph + sliding bar / ringing yellow dot / green check / red mark), notification, Dock badge; a bell marks and sounds as `terminal.bell` says (both, mark, sound, off), and a command's end is news after `notifications.longCommandSeconds` (10 by default), both read as the event comes |
| `OPEN_URL` | ⌘-click on a link libghostty matched: `FileLink` (shell dir, then checkout; `:line[:col]`, `(line,col)`) → the editor at that line; URLs, directories, binaries → system opener |
| `MOUSE_SHAPE`, `QUIT` | handled directly |
| `NEW_SPLIT`, `GOTO_SPLIT`, `RESIZE_SPLIT`, `EQUALIZE_SPLITS`, `TOGGLE_SPLIT_ZOOM` | the tab's splits (Ghostty's defaults: ⌘D, ⇧⌘D, ⌘[ ⌘], ⌥⌘arrows, ⌃⌘arrows, ⌃⌘=, ⇧⌘↩) |
| `TOGGLE_FULLSCREEN`, `RELOAD_CONFIG` | the window's full screen (⌘⏎); the config read again, "Reloaded the terminal's configuration" in the pane's header (⇧⌘,; a soft reload says nothing) |
| `NEW_WINDOW` | File ▸ New Window (TERM-G3): `newWindow:` sent down the responder chain, which ends at the app delegate |
| `INSPECTOR` | not Overterm's (no inspector): the pane's header says so, so ⌥⌘I is never swallowed silently (TERM-U9) |
| `SELECTION_CHANGED` | the selection bar follows a selection made without the mouse (⌘A, a search) — a drag's steps are left to its release (TERM-G9) |
| `RENDERER_HEALTH` | "Drawing Failed" in the pane's header while libghostty's renderer is unhealthy (`PaneBlocks.rendererUnhealthy`) |
| `KEY_SEQUENCE` | a multi-key binding's first keys in the pane's header, "⌃A … waiting for the next key", until the sequence ends (`PaneBlocks.pendingKeys`) |
| anything else | returns false: unhandled — `COLOR_CHANGE` among them on purpose: the chrome's colours are one `ChromeTheme` per window, not a pane's OSC 10/11 |

Every Ghostty macOS default the app is asked to carry out is listed in
`GhosttyDefaultKeys` with its answer — handled, unbound for a menu command
(⌃⌘F, Focus on This Group), or said to be unavailable — and its test is tied
to the Ghostty pin, so an upgrade's new default is a decision, not a dead key
(docs/ghostty.md, Keybind collisions).

`close_surface_cb` (shell exited, or Ghostty's ⌘W) → `closeTab` (pinned tabs
ignore it unless the process actually exited).

A pinned tab is only its icon (TERM-U12, `TerminalWindowController+PinnedTab`):
⌘W on it (`closeSelectedTab`) shows "Pinned: unpin to close" in a popover
under the tab, with Unpin, gone after 4 s — not a beep — and Rename Tab…
or a double-click (`beginRename`) edits its name in a popover too
(`PinnedRenameModel`), since there is no room to edit it in place. Both
commit a name by `TabRename.customTitle` (pure): trimmed, and empty or the
shell's own title back to following the shell.

## Tab groups (islands)

A group is a name, a colour and a set of tabs (`Sources/Overterm/Groups/`).
It owns nothing: the tabs stay in `TabStore.tabs`, each carrying its group's
id, and the store keeps two invariants — pinned tabs first and never grouped,
and **a group's tabs are one contiguous run** — so everything that walks the
tabs (the session, closing, tab peek, the agent overview) stays unaware that
groups exist. `TabStore+Groups` restores both in `normalize()` after every
operation.

**Which island a new tab joins** is one pure rule, `NewTabGroup.placement`,
and every way of opening a tab asks it (`TerminalWindowController.addTab`).
Chrome's rule — inherit the island of the tab you opened from — was wrong
here: a group is usually a checkout, so it ends up holding every tab, and
from then on ⌘T, the strip's +, the palette and the sidebar all dropped
their tab into it with no way out but a drag. So a tab joins only where the
intent is unmistakable:

| | |
|---|---|
| the strip is focused on an island (⌃⌘F) | it joins — a loose tab would open out of sight |
| **a folder** was opened (the sidebar, a worktree row, Finder) and it is under a folder someone bound to an island (`TabGroup.folder`, ticked in the group popover — never set by default) | it joins |
| the island was asked and said yes (`TabGroup.takesNewTabs`) | it joins |
| the island holds every tab in the strip | the tab opens **loose** and the window asks under the chip (`NewTabPrompt`); the answer is the island's, so it is asked once |
| anything else | loose — inserted after the anchor, which `normalize` then slides past the anchor's island |

Saying "in this island" outright is the island's own `+` and its chip menu
(`newTab(in:)`), which pass the group and never ask.

The binding is read only for an opening that **names** a folder
(`NewTabGroup.Opening.folder`), never for ⌘T, the strip's `+` or the palette
(`.here`). Those inherit their directory from the tab you are in, which
inside a bound island is always the island's own folder — so reading the
binding there sent every ⌘T straight back into the group, which is the thing
this rule exists to undo.

**What the strip hides is out of reach of anything that walks "the tabs".**
A stashed island's tabs, a collapsed one's and, while an island is focused,
every other — `TabStore.drawnTabs` is what the strip draws, and what moves
between tabs or acts on "the others" goes by it: next and previous (⇧⌘] ⇧⌘[),
⌘1–9, Close Other Tabs and Close Tabs to the Right (the menu's and
Ghostty's keybindings, `closeScope`), Suspend Other Tabs. A tab nobody can
see is never selected: stashing and collapsing move the selection out, and
going to one on purpose — a notification, ⌥⌘↓, the palette, an agent's
card, a session resumed, a worktree opened — goes through
`TabStore.reveal`, which takes its island off the shelf, expands it and
leaves focus first. Close Other Tabs and Close Tabs to the Right name what
they would also reach (`hiddenSummary`: "“shop-api” (stashed)") with a box,
unticked, and close those only when it is ticked — a terraform write among
them still asks. Suspend Other Tabs asks once, listing the tabs (an action
on several targets lists them, Activity's rule); Suspend Tab alone still
acts at once — and neither stops a terraform write: refused in Activity's
words, the other tabs' question says which it leaves running.
Suspend Tab and Resume Tab are also one command, `tabs.suspend` (TERM-U4):
File ▸ Suspend / Resume Tab, ticked while the selected tab is suspended,
⌘K's row made from that item, and no key by default — one bound in
keybindings.json lands on the item. It goes through the same
`suspendTab`/`resumeTab` as the tab's menu (`toggleSuspendTab`).

**Broadcast Input to Group** (⌥⌘I, `BroadcastModel`) types a line and a
Return into each of the island's tabs, so it leaves out the panes where a
Return does what nobody meant: one suspended, one whose agent or terraform
asks something, one pinned to a production context (`broadcastHold`). The
bar names each, and a production context is let in only with its name
typed (Include…). The tabs are read again at every send.

**Mirror Keys** (TERM-N8, View ▸ Panes ▸ Mirror Keys, ⌃⌘M, or an island's
menu; `KeyMirrorModel`) sends keystrokes rather than a line: every key
typed in one of the set's panes goes live to the others — a split tab's
panes, or each island tab's focused pane. The key mirrored is the event
the pane gives its own surface (`TerminalView.onKeySent`, from `sendKey`),
handed to the others' `ghostty_surface_key` (`receiveMirroredKey`), so
libghostty encodes it in each pane for that pane's modes — the layout, ⌥
as Alt, ⌃ keys, arrows, the IME's committed text. Not mirrored: a key
with ⌘, a key that is a binding in the receiving pane, the IME's
preedit, and what Overterm types itself (pastes, drops, snippets); text
the IME commits outside a key goes as text (`onTextSent`). The set is
read again at every key by broadcast's guard a pane at a time
(`mirrorHold`): locked, suspended, pinned to a production context or
running terraform on a production root, a terraform question, or its
tab's agent asking — never let in, said in the bar by name. Mirrored
panes are framed (`SplitHostView`'s mirror frames) and their headers say
"Mirroring Keys"; the bar's Stop, the header's label, the menu and the
same key turn it off. Memory only.

### The vertical tab list (the Tabs panel)

An option under the task board: Settings ▸ General ▸ Vertical tab list
(`general.verticalTabs`, off by default) puts a Tabs panel in the
sidebar's rail (`SidebarPanel.tabs`, View ▸ Tab List). It is a sidebar
panel rather than a column of its own: it needs the sidebar's width and
nothing beside it, and a new column would change the window's column set
(`OvertermColumns`) for an option most people leave off. The panel lists
`TabStore.strip` top to bottom — each island under its name, loose tabs
between — and each row (`TabList`, pure) says the tab's title, its
agent's state (`StatusWords`), its checkout's branch, that branch's pull
request, its ports and what it last asked (the mark's note, else its
agent's `set_status` line). Everything comes from what the window
already holds: the branch and the pull request from `WorktreeModel`
(a pull request only for a branch one of its worktrees has — another
repository's branch of the same name is another pull request), the ports
from the light tick (`Tab.ports`, `containerPorts`, `forwardPorts`), the
state from `TabActivity`. The one read of its own is a checkout's
`.git/HEAD` for a tab outside the window's repository, off the main
thread when its directories change, and only while the panel is drawn —
a hidden panel draws no rows. A press on a row is `reveal(tabID:)`, as a
notification's; the strip is unchanged.

## Splits

A tab is a `SplitTree<TerminalView>` (`Sources/Overterm/Splits/`): a
binary tree, panes at the leaves, each split an axis and a ratio. The tree is
pure (insert, remove, spatial neighbours, resize, equalize — unit-tested with
plain objects); `SplitHostView`, one per tab, lays it out: panes by frame,
1 pt gaps where its background shows as the divider, grabbable ±4 pt (its own
tracking loop, `acceptsFirstMouse`), unfocused panes under a dim.

- `Tab.terminal` is the **focused pane** — typing, ⌘F, links, the tab's title
  and directory follow it (`TerminalView.onFocus` → `Tab.focus`). What means
  the whole tab goes over `Tab.terminals`: closing and its warning, Tab Info's
  processes, finding the agent to follow, quitting.
- ⌘W closes the focused pane of a split tab (asking only if something runs in
  it), else the tab (always asking). `exit` closes just its pane.
- Zoom shows one pane alone; the others are occluded, not closed.
- The layout changes once made (TERM-G7, View ▸ Panes, no default keys —
  `splits.swap`, `splits.rotate`, `splits.moveToNewTab`): Swap with Next Pane
  trades the focused pane with the next in reading order (`swapping`, every
  split keeps its shape; the keyboard stays with the pane), Rotate Split
  turns the split right around it (`rotating(at:)`, its ratio kept), Move
  Pane to New Tab takes it out of the tree into a tab of its own placed by
  `NewTabGroup`, as any new tab — the view reparented, as `movePane` does, so
  its shell and text go with it (`TerminalWindowController+PaneLayout`).
- The session saves a split tab's layout (`PaneLayout`: each pane's
  directory, each split's axis and ratio) and which pane had the keyboard.
  On restore the first pane resumes the tab's agent.
- A pane can be locked by hand against typing into it by accident
  (TERM-N3, D-19 — opt-in, never automatic): the header's hand, its menu
  or Panes ▸ Lock Pane Input (`splits.lockInput`, no key by default).
  While `TerminalView.inputLocked`, every way in is refused and said in the
  header's notice (`PaneInputLock`, pure): keys (`keyDown`, the IME's
  `insertText`), a Ghostty binding unless it is one of Overterm's commands
  that writes nothing — copy, select all, text size, splits; never the
  paste nor Clear the Screen, nor Ghostty's own ⌘← that sends text —, Edit ▸
  Paste and the middle button, a drop, and whatever Overterm types for
  something else (`insertText(_:)` answers false: snippets, Rerun, Ask
  Agent, `pressReturn`, `pressControlC`). A broadcast leaves the tab out
  (`BroadcastModel.Held.locked`). The output keeps coming. The lock lives
  in memory: a restored session's panes come back unlocked, and the mouse
  a program reads (left clicks with mouse reporting on) still reaches it.

## Saved layouts

An island kept by name and opened again in any checkout (TERM-N2):
`SavedLayout` (`Sources/Overterm/Session/`, pure) holds its tabs, each
one's split tree, every pane's folder relative to the checkout it was saved
from (one outside it absolute), its agent or startup command, its
Kubernetes pin by context and namespace, the tabs' titles and colours and
the island's colour. `SavedLayouts` keeps them in the support folder's
`layouts.json` (`AppEnvironment.layoutsFile`, 0600) — never in a repository.

- **Saving** (File ▸ Save Tabs as Layout…, `TerminalWindowController+Layouts`):
  the selected tab's island, else the tab; each pane's agent as the light
  tick read it, else what it is running (`PaneBlocks.ledger.running`),
  offered in the sheet to change or clear. A name kept already is replaced,
  said before Save.
- **Opening** (Open Layout…, ⌘K's "Open Layout ‹name›", New Task's Layout):
  in the selected tab's checkout — New Task's, the new worktree, its tab
  first — as a new island (`addToNewGroup`, never `NewTabGroup`'s rule:
  the placement is `.loose` and the island made after). A folder the
  checkout hasn't, or a relative one with `..`, is the checkout's root
  (`SavedLayout.resolve`). An agent starts as a new tab's does
  (`agentCommand`: Terraform's guard); a shell's command is typed and run —
  but a pane whose pin is production now, or couldn't be made again
  (`KubeTerminalRestore`, the kubeconfigs as they are), has it typed with
  its `KUBECONFIG` exported first (`KubeTerminalLaunch.pinnedLine`) and no
  Return. One line only: a second line would run on its own. An isolated
  run types no agent's line; `layoutStartInputs` records each pane's.

## Merged worktrees

`MergedWorktrees` (`Sources/Overterm/Git/`) decides which linked worktrees
are done with; `WorktreeModel.merged` holds it, refreshed with the list.
A branch is merged when

- its upstream is `[gone]` (pushed, then deleted on the remote: GitHub's
  delete-on-merge) **and** its tip is on some remote ref — every commit is
  pushed (`pushedBranches`: one `rev-list --branches --not --remotes`);
  a gone branch with commits no remote has (made after a squash merge) is
  never deleted on that alone; or
- it has an upstream and its tip is reachable from the default branch
  (`origin/HEAD`, else the main worktree's branch); or
- `gh` reports a merged pull request whose head is exactly the branch's tip
  (`mergedByPullRequest`) — how a squash merge is recognised.

Never pushed never counts: a New Task branch with no commits is reachable
from main too. A worktree whose folder was deleted by hand (`prunable`) is
cleanable as well. Rows get a purple merge mark; the Worktrees header gets a
count that runs **Clean Up Merged Worktrees…** (also File menu, ⌘K, a row's
menu): `git fetch --prune` (ssh in BatchMode), then one sheet listing what
goes and what stays — kept: a tab in it (a shell's directory or where its
agent works), uncommitted changes, locked. It runs
`git worktree remove` without `--force` and, if ticked, `git branch -D`
(`-d` refuses a squash-merged branch). The Worktrees reload button fetches too.

What a worktree leaves besides its processes (FLOW-G8, `WorktreeLeftovers`,
pure): its compose projects (Docker's, by folder), the ports of its own kept
in `Compose/Ports`, its Kubernetes binding. Remove Worktree… (and Finish
Task's last step) lists them in the same question as its processes, a
checkbox each — the stack's `docker compose down` and the records ticked,
`--volumes` not —, and `WorktreeRemoval` runs them in order: each down first,
run here through `DockerCLI` with `ComposePortStore.arguments` and waited for
(never a tab, which would sit in the folder; a failure removes nothing), then
`git worktree remove`, then the override forgotten and the binding removed.
Clean Up Merged keeps a worktree with a stack ("its stack “x” is up") and
offers to forget what Overterm keeps for the ones it removes.
A worktree it keeps for its processes (ACT-G2, `CleanUpKept`, pure) lists
them under its Kept line — the read it already makes — and, where the
listing was whole, every one is stoppable and nothing is uncommitted,
offers "Also stop … and remove" (unticked); ticked, the stop is asked again
in a `WriteConfirmation` listing each process, then each worktree goes
through single removal's stop path (`stopThenRemove`: read again, SIGTERM by
identity, removed once every one has ended), its branch kept.

Each worktree's own state (GIT-N6) is a line under its row: how far it is
ahead of and behind `MergedWorktrees.base`, its uncommitted `+/−` against
HEAD, its last commit's age, its pull request's review verdict and its
compose stack ("stack 3/4 up", from Docker's model — `WorktreeActions.stack`).
`WorktreeModel.readStatuses` reads it only while Worktrees shows — on
appearing, when the list or the checkout's changes move — three git calls a
worktree (`rev-list --left-right --count`, `diff --shortstat HEAD`,
`log -1 --format=%ct`), four worktrees at a time, 10 s a call, 30 worktrees
at most, a list read in the last 15 s standing unless a write forces it;
`WorktreeStatus` (pure, `OvertermCore`) parses and says it. What needs you
comes first, worst first (`WorktreeAttention`: an agent waiting, failed
checks, changes requested), the rest in git's order. A row's menu acts in
that worktree, not the selected tab's checkout
(`TerminalWindowController+WorktreeVerbs`): Update from Base… (asked, then
`git merge --no-edit <base>` there; a conflict opens the worktree, where
Overgit resolves it), Push (its upstream, or published as `PushRemote`
picks), its Pull Request (shown, or Create Pull Request… once its checkout
is the tab's), Review Its Changes (a review tab against the base), Remove.

Finish Task… (AGT-N2: a row's menu, a linked worktree's tab menu) winds a
task down from the right slot (`RightPane.Mode.finish`,
`TerminalWindowController+FinishTask`): its review, its pull request, its
compose stack, its tabs and the worktree, in that order. `FinishTask`
(pure) says each step from `FinishTask.Facts` — what the window already
holds: `WorktreeModel`'s status, pull request and merged reason, the tabs
in it, Docker's projects — to do, done or blocked with why; the worktree
is never offered while a tab is in it, nor for the main checkout. Its
model reads again on those models' changes, debounced, only while it
shows. Every button is the verb that exists (Review Its Changes, Create
Pull Request…, Compose Down asked, `closeTabs`, `removeWorktree`) and
asks as it always has: nothing goes without that question's yes, and the
branch is never deleted here. A worktree gone is said removed, its branch
kept.

Would worktrees conflict (GIT-N7): with the statuses, `readConflicts` runs a
trial merge — `git merge-tree --write-tree --name-only --no-messages -z`, in
git's object store, no checkout touched — of every branch with commits of
its own against the base, then of the first of those branches against each
other (`maxConflictPairs`, 15 pairs), four at a time, 10 s each, answers
cached by the two tips until either moves. A conflict is said on the row's
state line, base first ("conflicts with main in auth.swift +2"); its
tooltip lists the files and says uncommitted work isn't compared. Git older
than 2.38 has no `--write-tree`: nothing is checked and the section says so
(`WorktreeConflicts`, pure, `OvertermCore`, reads the version and the answer —
an exit of 1 with no tree id is an error, never "clean").

## Changes pane

The fourth column (`Sources/Overterm/Diff/`): `DiffModel` for the selected
tab's checkout, `DiffPanelView` its Warp-style cards. A switch under its
header picks what it lists, remembered (`diffScope` in `AppEnvironment.defaults`):

| Scope | Against | From |
|---|---|---|
| Uncommitted | HEAD (the empty tree before the first commit) | `status --porcelain=v1 -z` + `diff --numstat -z HEAD`. Stage, discard and commit act here only |
| Branch | `merge-base(HEAD, base)` | `diff --name-status -z -M <mb>` + its `--numstat` (committed, staged and unstaged; renames paired), untracked files from status; above the cards the commits `<mb>..HEAD`, newest first (`BranchLog`: subject and short SHA; a click shows the date, message and files) |
| Since Checkpoint | one of the checkout's checkpoints | the checkout as a tree in the checkpoints' store, `diff-tree -M` (Checkpoints, below); no stage or discard, Restore… instead |

- The base is `MergedWorktrees.base`: origin/HEAD, else the main worktree's
  branch — the one merged worktrees are judged by. Where that is missing or
  is the branch itself — a repository pushed from a local init has no
  origin/HEAD, and its main checkout may be on a feature branch — it is the
  first of origin/main, origin/master, main, master that exists and isn't
  (`DiffModel.branchBase`; `MergedWorktrees.base` stays as it is, clean-up
  relies on it). With no HEAD, no base, HEAD on the base branch itself (main,
  or its own origin/main), or no merge-base (unrelated history), Branch has
  nothing to compare with: the pane says why ("On main — nothing to compare
  with") and lists Uncommitted.
- Both lists' counts are always live. The ± badge shows in any git
  repository, so the pane is one click away: the uncommitted totals while
  there are any, else the branch's — an agent's work stays in sight after it
  commits — else a plain ± (`DiffModel.badge`). A click on it opens the pane
  on the Changes view, in the scope it counts (`Badge.scope`, picked as the
  switch would; the plain ± keeps the one picked last). View ▸ Changes (⌥⌘D,
  the palette's Changes) toggles the pane on the scope picked last and is
  ticked while it shows. Diff text loads only while the pane is open, for the
  scope shown, from that scope's base — and only for a card that is open: a
  folded card's diff is read when it opens (`DiffModel.loadDiff`), so there
  is no cap on the files and nothing is read for a card nobody looks at.
- **A hunk at a time** (Uncommitted): a card shows what is staged (HEAD to
  the index, `diff --cached`) and then what isn't (the index to the file),
  labelled when it has both (`FileDiff(staged:unstaged:)`). Each hunk's `@@`
  line carries Unstage, or Stage and Discard… (asked first). A hunk is the
  file's header and that hunk, cut from git's own text with every byte kept
  — a `\r`, the no-newline marker, a rename's lines (`DiffPatch`, pure) — and
  applied with `git apply --cached`, `--cached --reverse` or `--reverse`
  (`DiffModel.apply`), written to a file first: `Git.run` takes no input. An
  untracked file and Branch's diffs have no hunk buttons; the stage box
  still takes the whole file. Lines rather than hunks are open.
- It refreshes on FSEvents under the checkout and, for a linked worktree,
  under its git dir (`.git/worktrees/<name>`: index, HEAD) and the
  repository's `refs/` — a commit there writes nothing inside the checkout.
  A burst of events is one refresh (400 ms debounce); the window becoming
  key refreshes too.
- With more than 8 files (`DiffModel.startFoldedAbove`) the cards start
  folded: the pane reads as a list of files with their +N −M, and a click on
  one opens it. A card starts as it is when first shown with the pane open
  (closed, none is: opened on many files, the pane is a list, however they
  came); after that only the user changes it — a click on its header, or
  Collapse All / Expand All in the pane's header, for every card and those
  shown after. So a refresh never folds or opens a card: the list growing
  past 8 folds only the cards that come then, not the one being read. The
  folds are the checkout's, in either scope; another checkout, or coming
  back, starts afresh.

### Checkpoints (Since Checkpoint)

ERA-N2, decision D-20 (c). When an agent's turn ends in a tab — its
progress went away, or it sent its waiting notification
(`Checkpoint.endsTurn`, from the pane's event path) — and before Overterm
types into an agent's tab (`type(_:intoAgent:)`: Ask Agent, Ask Why, Send
to Agent; an Inbox reply), the checkout where the agent works is
checkpointed (`TerminalWindowController+Checkpoints`, never waited for).
`agents.checkpoints` (on by default) switches it off.

- **Where**: a bare repository of Overterm's for each checkout under the
  support folder's `Checkpoints/` (`Checkpoints`, `CheckpointPlace`; an
  isolated run's own), never in the user's repository. Its
  `objects/info/alternates` names the repository's objects, so nothing git
  already has is copied; `info/exclude` is the repository's, laid again at
  each checkpoint; `info/attributes` unsets `text`, `filter`, `ident` and
  `working-tree-encoding`, so a checkpoint is the files' bytes as they are
  and a Restore writes those back. Every call is `Git.run` with
  `GIT_DIR`/`GIT_WORK_TREE`/`GIT_INDEX_FILE` (the store's own index — the
  user's index and stash list are never touched), `GIT_CONFIG_GLOBAL=/dev/null`
  and `GIT_CONFIG_NOSYSTEM`; of the user's config only `core.excludesFile` is
  read. A checkpoint is `add -A` (untracked files in, ignored out),
  `write-tree`, `commit-tree` and a ref `refs/checkpoints/<n>` in the store;
  its message carries the reason, the turn and the agent. A tree the same as
  the newest checkpoint's makes none. The store has no remote: nothing is
  pushed.
- **Bounds**: skipped while the user's own git holds `index.lock` or
  `HEAD.lock` in the checkout's git folder; skipped over 100,000 new or
  changed files or 1 GB of them (`CheckpointCap`, sized from `ls-files -m -o
  --exclude-standard` before anything is read) — the pane says why. 50 kept
  a checkout and none older than 7 days but the newest (`Checkpoint.expired`,
  then `prune --expire=1.hour.ago` in the store), well under the two weeks
  after which git may prune an unreachable object of the user's that a
  checkpoint borrows. A store goes with its worktree: after the window
  removes one, and at launch for any whose folder is gone
  (`Checkpoints.pruneGone`, by the store's `overterm-worktree` file).
- **Since Checkpoint**, the pane's third scope: the checkout as it is now
  made a tree in the store, `diff-tree -M` against the checkpoint's
  (`Checkpoints.read`), read only while it shows. It starts on the newest
  checkpoint that isn't the checkout as it is now — right after a turn, the
  one before it, so the turn's changes show (`Checkpoint.defaultPick`); a
  menu picks another ("After turn 4 · Claude · 14:32").
- **Restore…** asks, listing each file and what happens to it
  (`CheckpointRestorePlan.summary`), then takes a checkpoint of the checkout
  as it is ("Before Restore", unless the newest already is it), writes back
  each file that differs (`checkout-index` from a scratch index of the
  checkpoint's tree) and removes those made since, and their empty folders.
  A folder where the checkpoint had a file stops it, said. HEAD, the index
  and the stashes are left alone: git status shows what it changed.
- **The trial** (D-20's), on a synthetic checkout of 40,013 tracked files
  (544 MB, `.git` 327 MB packed, 20,000 ignored files beside it), M1 Max,
  git 2.56: the first checkpoint, which reads every file, 2.6 s; then 0.13
  s with nothing changed, 0.14 s after a turn of a dozen files; Since
  Checkpoint's read 0.10 s; the store 3.5 MB after four checkpoints (its
  index); the user's `.git` unchanged. The same commit made in the
  repository under `refs/overterm/checkpoints/` (option b) cost 0.14 s too —
  (c) costs nothing more, so it is (c).

### How a diff reads
### How a diff reads

As in the Claude Code desktop app: in the editor's colours, with what
changed inside an edited line marked. `DiffModel.FileDiff(parsing:path:)`
works it out as each file's diff loads, off the main thread
(`DiffModel.fileDiff`), into compact ranges per line
(`FileDiff.style(of:)`); `DiffLineView` only puts them on the text
(`DiffPalette`), once per line drawn — it is equatable, so a refresh that
leaves a line alone doesn't redo it.

- **Colours** (`DiffHighlight.syntaxTokens`): `SyntaxHighlighter` for the
  file's language over each hunk's two sides, each tokenized as one text —
  the old (context and removed lines) and the new (context and added) — so
  a block comment or a string spanning lines is one token, then split per
  line. Context lines take the new side's: they read as the file now does.
  Only the hunk is read: a comment opened above it isn't seen. The palette
  is the editor's (`SyntaxPalette`: comments the text colour faded, in
  italics); the line keeps its green/red tint. A file the highlighter
  doesn't know stays plain, and so does a side past the editor's limit
  (`SyntaxHighlighter.maxLength`).
- **What changed in a line** (`DiffHighlight.pairs`, `changedRanges`): in a
  hunk, a run of removed lines pairs in order with the run of added lines
  right after it (git writes a change as its removals, then its additions);
  the rest of the longer run has no pair. A pair's changed part is what lies
  between their common prefix and suffix, counted in characters — never
  splitting an emoji, a flag or a letter from its accent — and drawn as
  UTF-16 ranges, stronger than the line's tint. Lines sharing under 40% of
  the longer were replaced rather than edited, and get no mark; nor do
  lines over 10,000 UTF-16 units.
- **Cost**, one capped file (3,000 lines, 133 KB, a third of them changed and
  paired), release build: 11 ms off the main thread (parsing 1.6, tokens 8.3,
  changed parts 0.5); drawing adds about 6 µs a line. Kept as attributed text
  instead of ranges, such a file's lines would take 6 MB.

### Why each file changed

Under each card's header, quiet: what the agent said when it edited the file —
two lines of the newest and when, `+N` for more; a click (`toggleWhy`) shows
every one in full — and in Branch the commits that touched it
(`BranchLog.byFile`). Nothing when there is nothing to say. The card shows
`DiffModel.why(for:)` as it is; `reasons` is read only while the pane is open.

- **Which transcripts** (`ClaudeEditsReader`, `Sources/Overterm/Info/ClaudeEdits.swift`):
  the sessions started in the checkout or below it, found by folder name as
  the Sessions panel finds them (`ClaudeSessions.transcripts`; both spellings
  of a path under a symlink, `/var` and `/private/var` — Claude Code names
  the folder after its resolved cwd); in a linked worktree also those
  started in the main checkout: a session keeps its transcript where it
  started, also after EnterWorktree moved it. With each, its subagents'
  (`<session>/subagents/agent-*.jsonl`, whose edits count as the session's).
- **How much**: only transcripts written since the branch left its base — the
  merge-base or the branch's oldest commit, whichever is older (a rebase
  moves the merge-base, not the work) — else a week back; the newest 60.
  Edits from before then are dropped too.
- **How**: off the main thread, one read at a time (a refresh meanwhile asks
  for one more, so a busy agent can't starve a slow first read), incremental
  per transcript like `ClaudeUsageReader` — its byte offset and the parser's
  state are kept, so a refresh parses only what was appended. A byte search
  picks the lines worth parsing (assistant text, edit calls, an edit's
  result, prompts, titles); tool output, thinking and most attachments are
  never parsed as JSON. 200 MB: 0.3 s the first time, a millisecond after.
- **What** (`ClaudeEdits.Parser`, measured on 2.1.1xx–2.1.28x transcripts):
  an Edit, Write, MultiEdit or NotebookEdit call paired with its
  `tool_result` on a later line (`tool_use_id`); `is_error`, or no result,
  and it changed nothing. Its reason: the nearest assistant text before it
  since the last prompt typed — Claude writes a message's parts on lines of
  their own, and one text often covers several edits — else that prompt,
  else the session's title (`custom-title`, `ai-title`, an old `summary`).
  Thinking is never a reason. A slash command, a background task's notice
  start a turn nobody typed; reminders, caveats, command output and a
  compaction's summary are no turn at all; a coordinator's message is a
  subagent's prompt, a prompt queued while Claude worked (`queued_command`)
  one too. `ClaudeEdits.byFile` keys them by path in the checkout (symlinks
  resolved, a file's own name kept), newest first, one per reason, three per
  file.
- **Each agent's reader** (GIT-G6, D-24): `DiffModel` reads every
  `AgentEditsSource` it was given (`Sources/Overterm/Diff/AgentEdits.swift`)
  and merges their `AgentEdit`s — Claude Code's transcripts
  (`ClaudeEditsReader`) and Codex's rollouts (`CodexEditsReader`,
  `Diff/CodexEdits.swift`, self-contained from the usage meter's). A Codex
  rollout belongs to the checkout by its `session_meta` `cwd`; an edit is an
  `apply_patch` call (the freeform tool's `custom_tool_call`, or the patch
  handed to the shell tool in older rollouts) whose output says "Success.
  Updated the following files:" (or a `patch_apply_end` with `success`), one
  edit per file the patch names, relative paths against the turn's folder or
  the call's `workdir`. Its reason is the last assistant `message` since the
  prompt, else the prompt (Codex's own `<environment_context>` and AGENTS.md
  messages are no prompt); reasoning never. A rollout records no line
  numbers for a patch (its hunks are found by context), so By Reason gives a
  Codex edit's file whole unless a legacy-mode `patch_apply_end` carries the
  unified diff; and no session title. Each reason carries its `agent`: the
  row's symbol and tooltip name Codex for a Codex edit. opencode's, pi's and
  Gemini CLI's sessions aren't read (`Agent.editsAreRead`): a card with no
  reason in a tab with one of them (`DiffModel.agents`, from the tab's
  agent and each pane's `paneResumes`) says "pi's session isn't read: why
  it changed isn't shown" (`FileWhy.unreadNote`), as does By Reason's list.
- **By Reason** (GIT-N3; `ReasonGroups`, pure, and `DiffModel+Reasons`):
  Uncommitted's By Reason toggle (and Overgit's Changes ▸ By Reason) lists
  what is not staged as a card per reason instead of per file. One `git diff`
  of the checkout (index to files, `core.quotePath=false`) is cut into its
  files by their `diff --git` lines; each hunk goes to the newest edit whose
  lines it touches — an edit's `structuredPatch` lines, moved by the later
  edits of the same file (`currentLines`), every edit kept
  (`byFile(distinct: false)`) — a file whose edits carry no patch (a
  subagent's) and an untracked file go whole to the newest; what nothing
  covers is its own card, never guessed. Approximate once lines are edited
  again by hand, said under the list. Stage applies the reason's hunks as one
  patch with `git apply --cached` (the files never touched) and adds its
  untracked files; Commit Alone… unstages what else was staged (kept in the
  files), reads the groups again against the new index, stages the reason,
  counts again and opens the composer, its message the reason's first
  sentence (`ReasonGroups.message`; a message typed by hand is kept).
- **Draft** (GIT-N4; `CommitDraftWriter`, pure, and
  `DiffModel.draftCommitMessage`): the composer's Draft button writes the
  message on this Mac — no agent asked, nothing sent. What Commit would
  commit (the staged files, or all of them) is grouped by each file's newest
  reason as a subject; the one covering most files leads, the others follow
  as `- subject (files)` lines; no reason at all says "Update" and the
  files. One `git log -n 30 --no-merges -z --name-only` (names unquoted) gives the style by what
  most subjects do — `area: what changed`, lower case, a full stop — and the
  area: the earlier subjects' area whose files share the most folders with
  these, else their common folder's name. A message typed by hand is never
  replaced (`canDraftMessage`); its own draft may be drafted again.

## Settings (⌘,)

A tab, as Warp's; files behind it, as VS Code's (`Sources/Overterm/Settings/`).

**The tab.** `TabStore.settingsOpen` / `settingsShowing` put a Settings tab
after the terminal tabs (`SettingsTabItem` in the strip). It is a page, not
a terminal: `SettingsPageView` covers the window's body under the strip,
and the terminal tab under it stays `selectedID` — so nothing that assumes
"a tab has terminals" changes. Choosing any terminal tab (a click, ⌘T,
⇧⌘]) uncovers it; ⌘W while it shows closes only it (`closeSelectedTab`).
Ghostty's `open_config` (its ⌘,) opens it too.

**settings.json.** `Settings` reads `Application Support/Overterm/settings.json`
(isolated runs: their own). Only what differs from the defaults is in it —
`SettingsSchema` holds every setting: key, section, group, title, kind,
default, and for Ghostty's options the option it writes. The page's rows
are made from that list, and so are validation and search. The file is
JSON5 (comments, trailing commas); the page edits it in place
(`SettingsJSON.setting`: the key's own line, so comments and order stay),
rewriting it whole only when it isn't laid out one key per line. A
`DirectoryWatcher` applies a hand edit at once. A file that doesn't parse
is never written over: the last good settings stay, the page says why.
A value that doesn't fit its setting is listed and its default applies;
an unknown key is listed and left alone. A `list` setting is the user's own
names or paths; an `entries` one (`kubernetes.contexts`) is named entries
with fields of their own, each field checked on its own (Kubernetes,
below). `changes` names the keys that
changed, for whatever acts on them. Before 1.17 settings were UserDefaults
(`settings.*`): `Settings.migrate` carries them over once.

**Security settings, held.** settings.json is a plain file any agent can
write, so one edit could make production writable or name a context for
agents' writes. A spec marked `heldWhenEditedOutside` (`SettingsSchema.heldKeys`:
`kubernetes.contexts`, `kubernetes.agentWrites`, `kubernetes.agentAccess`,
and `kubernetes.kubectlPath`/`helmPath` — the binaries Overterm runs with the
user's kubeconfig, outside any agent's sandbox; Terraform's `roots`,
`productionPattern`, `productionAccounts` and `agent*` will be, as the
Terraform design's 5.8 says — a unit test holds them to it) changed in the
file by anyone but the app is held (`Settings.held`, a `HeldSetting` each):
the value before stays in `values`, so nothing that reads a setting sees
the new one and `changes` doesn't name it; the rest of the edit applies.
`apply(_:trusting:)` says whose text it takes: the app's own `set` of a key
(the page, the Kubernetes context sheet: that key applies), the JSON view's
Save (a security setting is the person's own only where the saved text
changes it from the file on disk before the save — the draft is the file,
an agent's edit included, and a file that didn't parse changes nothing),
or the watcher's reload (every change held). `set`, `save`, Keep and Revert
read the file again first, so an edit the watcher hasn't reported yet is
held before an in-app edit builds on it; `fileValue` answers a security
setting's last trusted value (`taken`), never what is on disk. `taken` is
kept on disk too, `settings-confirmed.json` beside settings.json (no
secret in it): at launch the file is held against it, so an edit left
unanswered at quit, or made while Overterm wasn't running, is held then
(with no record yet, the file is taken as it is). Every window shows
`SettingsHeldBanner` under the title bar — a line for each name or entry
changed, names quoted, every character visible (`DockerMCP.displayed`),
what widens first, never cut silently: when the change is longer than the
banner holds (`HeldBannerSummary`), the banner offers Review instead of
Keep, a popover with every line whose Keep turns on once each has been on
screen (`HeldReviewProgress`). Keep takes the shown values (a file changed
again since is shown again first); Revert writes the values before back in
place, comments kept.

Every feature's agent switch is held the same way — the browser's and the
API client's `agentControl`, the notes' `agentAccess`/`agentDrawings`, the
database's and Docker's `agentAccess`/`agentWrites`, beside Kubernetes',
Terraform's, Activity's and `agents.gitAccess` — and `SecurityPatchTests`
holds every key named `agent…` to it. Their keys stay as they were in
people's settings.json; only the titles on the page share one wording:
an `agentAccess` is "Agents can read …", an `agentWrites` "Agents can ask
to change …" (the browser's and the API client's, which act on their own,
"Agents can use …").

Appearance and Terminal are Ghostty's own settings: unset, the user's
Ghostty config decides; set, `writeGhosttyOverrides` puts them in
`ghostty-overrides.conf`, which `GhosttyRuntime.makeConfig()` loads after
the user's config, and `reloadConfig()` hands every open surface the new
config (`ghostty_app_update_config`). The chrome's colours (ChromeTheme)
are read at launch.

**keybindings.json.** VS Code's form: a list of `{ "key", "command" }`; a
`"-command"` entry removes that key from it; the last word on a command
wins (one key each: a menu item holds one). `KeyCommands` lists every
command — a menu item (its `identifier` is the command id, `MainMenu`
gives it the default key), a Ghostty action, or both. A command without a
default of its own takes Ghostty's (`GhosttyRuntime.defaultTrigger`: a
config built without Settings' overrides, so the user's Ghostty keybinds
count). `Keybindings.apply(to:)` puts the keys on the menus. Ghostty sees
keys first in the terminal (`performKeyEquivalent` asks
`ghostty_surface_key_is_binding`), so `ghosttyLines` adds to the overrides
file: for a menu command, `unbind` of its old key and of its new one (the
menu does it); for a terminal-only command, `unbind` of the old and the
new key bound to the action. Keys are written by position on a US layout
(`KeyCombo(event:)` reads key codes): AppKit shows ⌘, as ⌘Ö on a Turkish
Q, and it is still `cmd+,`.

Every menu item with an action is a command (CON-G6), most with no
default key — Pin / Unpin Tab, Pull Request, Clean Up Merged
Worktrees…, the rail's Docker and Kubernetes panels, About — so any of
them can be bound. `MainMenuTests.testEveryMenuItemWithAnActionIsACommand`
walks the built menu; its two exceptions are named there (Search
Terminal & Files, whose key is Ghostty's, and Help's mirror of View
Latest Changelog).

About: `UpdateChecker` asks `gh api repos/Overcraft-hq/overterm/releases/latest`
(private: the user's gh login), compares SemVer with CFBundleShortVersionString,
downloads the DMG with `gh release download`; once a day at launch when
allowed, a title-bar chip when newer (it opens Settings ▸ About).
`make-app.sh` bundles `CHANGELOG.md` for "What's new" and View Latest
Changelog. After an update the strip's "What's new in …" chip stays —
launch after launch — until it is opened or put away
(`onboarding.whatsNewSeen`): the version the update came from is kept
(`onboarding.whatsNewFrom`, `UpdateChecker.pendingFrom`), and About and
Help ▸ What's New list every version since it.

## Agent overview (⇧⌘A)

Every tab as a card over the window (`Sources/Overterm/Agents/`), refreshed
every 2 s while shown, waiting-for-you first, then failed, working, done,
idle agents, plain shells. Per card: the tab's `TabActivity` (and the
notification text), the agent — the tab's own, or one found running in any
pane (process tree, as Tab Info) — where it works and the branch (read from
`.git/HEAD`, following a linked worktree's `.git` file: no git process per
card every 2 s), the branch's PR from `WorktreeModel.pullRequests`, and for
Claude `ClaudeActivity` from the last 512 KB of the session transcript:
`ai-title` (Claude Code's title for the session), the last prompt, the last
reply, and the tool call after it if there is one — what it is doing now.
A card selects its tab; Esc (the host takes the keyboard) closes.

Which transcript (FLOW-G7, `ClaudeTranscriptPairing`, pure): two Claude
tabs in one folder each read their own. A Claude whose conversation is
known — its pane's, from `Tab.paneResumes` (the id its session file names,
`ClaudeProcessSession`), else its `--resume` — reads that conversation's
transcript; one whose conversation isn't known reads the folder's newest
transcript no other Claude there claims, only when it is the folder's one
such Claude. Two unknown ones in a folder get none rather than each other's.
Tab Info's token count reads its pane's conversation the same way.

The other agents (AGT-U4, decision D-24 (b)): a Codex card reads its
rollout the same way (`CodexSessionActivity`, `Sources/OvertermAgents/`) —
the newest rollout of the last seven day folders whose `session_meta` names
the card's folder (its first line's cwd kept by path), then the last 512 KB:
`event_msg` `user_message`/`agent_message` for the prompt and the reply, a
`response_item` `function_call`/`custom_tool_call`/`local_shell_call` after
both for what it runs now (`bash -lc`'s script, `apply_patch`'s file).
opencode, pi and Gemini CLI — and a Codex whose rollout isn't found — show
the last four lines of their agent's pane (`PaneAgent.pane`, else the pane in
front), a TUI's box drawing taken off (`AgentScreenLines`, pure), scrubbed as
⌘L's selection is (`refreshAgentOverview` → `askSelection`), and a sentence
saying the session isn't read (`Card.sessionNote`). The screen is read on
the main actor only in a refresh, and refreshes run only while the
overview shows.

The keyboard (AGT-U3, `AgentOverviewKeys`, pure): ← → ↑ ↓ and h j k l
move a highlight (`AgentOverviewModel.highlighted`) a card or a row at a
time — a row as many cards as the adaptive grid fits at the host's width
(`columns(width:)`), in bounds, never wrapping —, ↩ goes to the highlighted
card's tab, 1–9 to the nth card's (each card shows its digit), Esc closes;
a key with ⌘, ⌃ or ⌥ goes on to the menus. The highlight starts on the
first card, the most urgent, each time the overview opens. A waiting card
offers its agent's own choices as buttons and in its context menu — read as
the Inbox reads them (`askedChoices` → `InboxModel.choices`: only a choice
marked, AGT-G1; never a Terraform write's) — and a press goes through the
Inbox's `answer`, which types it only if the screen still asks that
question; the overview stays open for the rest.


Tasks (ERA-N1): New Task keeps a record of the task apart from its tab —
`TaskRecord` (`Sources/Overterm/Tasks/TaskRecord.swift`): its text, branch,
base, worktree, agent, the agent's conversation and its pull request, one a
worktree, in `AppEnvironment.taskRecordsFile` (0600, Overterm's folder,
never the repository — D-7 (a)). `TaskRecords` (the app's) learns what it
holds from what the window already reads: the conversation from the
census's `notePaneAgents` (`noteTaskAgent`), the pull request from
`WorktreeModel.pullRequests`; a worktree gone from disk takes its record
(`pruneGone`, on the list's change). The overview's card says its tab's
task, the tasks whose tab was closed are listed under the cards, and `t`
(or the header's Agents | Tasks) shows the board: `TaskBoard` (pure) puts
one row a worktree — every record, and this repository's linked worktrees
New Task didn't make — in Needs You, Working, In Review, Open, No Tab or
Done, from its tabs' marks and its pull request. A row's press goes to its
tab, or opens the task again (`reopenTask`): a tab in the worktree named
after the branch, its agent started with `AgentResume`'s command — Claude
its own conversation by id, any other its last in the folder.

Archive Task… (#61: a linked worktree's tab menu, its worktree row, a
board tile's menu) removes a task's worktree and keeps its git state:
`TaskArchive` (pure) refuses the main checkout, a detached HEAD and, unless
the sheet's box is ticked, anything `git status --porcelain` lists — ticked,
it is committed to the branch (`add -A`, one commit), never stashed: the
stash is the repository's, shared by every worktree. The repository's
archive command runs first in a tab of the worktree, a failure asked about.
The record is marked archived (`TaskRecord.archived`: when, its head,
whether Overterm committed) *before* `git worktree remove` (never
`--force`; a refusal puts the record back), so `pruneGone` keeps it; the
branch is never deleted. The board lists it in Archived. Restore
(`restoreTask`, a tile's press or menu) checks the branch is still there,
adds the worktree at its old path or the first free `<path>-N`
(`TaskArchive.restorePath`), copies the setup's files, reserves its ports,
makes the record live at the new path, and opens its tab with the setup
command, its agent resumed in its own conversation when the person says so.

Try with… (ERA-N9): New Task's "Try with several agents" gives one task to
two or three agents (`AgentComparison`, pure). `createComparison` checks
every sibling first — `<branch>-<agent>` new, its folder free, the base
there — then makes each through `createTask` (so each launch is
`agentCommand`'s, Terraform's and the kill guard's denials and all), each a
`TaskRecord` marked with the comparison's id, the tabs then put in one
island named after the branch (asked for, as a layout's are). The right
slot's `RightPane.Mode.agents` (`AgentComparisonModel`/`View`) shows each
sibling's agent, state (`TaskBoard`'s column), time, changes since the base
— the changes pane's own list for the checkout it follows, else
`DiffModel.branchFiles(in:base:)`, the same counting, every 15 s while
shown — and cost from the agent's own log as Tab Info reads it (Claude
Code's, Codex's; the others "not read"). Review opens a sibling's whole
change; Compare with… two heads (`ReviewSource.paths`, `a..b`, commits
only). Keep This One asks and only marks the record (`TaskRecords.keep`):
the others are offered Close Tabs… and Remove Worktree… — the existing
verbs, each asked, a dirty worktree's Force asked again, branches kept.

## Tab peek (⇧⌘E, three fingers down)

Every tab's terminal at once, live (`Sources/Overterm/Peek/`). Three fingers
down the trackpad opens it a stage at a time: first a row of previews under
the tab strip with the selected terminal pushed down below it, then — if the
fingers carry on — a grid. A card is the tab's **real** terminal, so it keeps
drawing, splits included.

- **No new rendering path, and no reflow.** Every tab's `SplitHostView`
  already fills `container`, pinned to its four edges; the peek only puts a
  `CATransform3D` on its layer. A layer transform moves pixels without
  changing a frame, so `TerminalView.setFrameSize` → `ghostty_surface_set_size`
  never runs and no pty is resized. Opening it un-occludes every pane
  (`setVisible(true)`), which libghostty answers with an immediate draw — so
  a card is current, not the frame left over from when the tab was hidden.
  Past `TabPeek.liveLimit` (12 panes) the rest stay occluded and are drawn
  by hand at 6 Hz (`TerminalView.drawNow` → `ghostty_surface_draw`, the one
  call that renders an occluded surface).
- **`TabPeek` is pure** — `Stage`, `placements(tabs:selected:progress:in:)`,
  `grid`, `move`, `transform` — in a top-left origin space, like
  `SplitTree.layout`. The controller turns a placement into a transform and
  the SwiftUI chrome draws that card's title bar and border from the same
  rectangle, so the two can't drift. `progress` runs 0…2 and the stages are
  interpolated, so there is no jump at 1.
- **Two measured AppKit facts the transform depends on** (both learned the
  hard way, both checked by `TabPeekTests`): AppKit anchors a layer-backed
  view's layer at (0, 0), not its centre; and the host's layer has its
  geometry flipped while its superlayer's is not, so x is top-left and y is
  mirrored. AppKit also **resets the transform** when it syncs the layer to
  the view's geometry — it had silently undone the scale on every host but
  the first — so `SplitHostView` owns it (`peekTransform`) and puts it back
  in `viewWillDraw`.
- **`container.clipsToBounds`** goes on when the peek opens: since macOS 14
  a view doesn't clip, and the pushed-down terminal would paint over the
  editor and changes panes.
- **The gesture is one direction.** `TabPeekGesture` is a pure state machine
  fed finger counts and positions (`NSTouch`, `allowedTouchTypes =
  [.indirect]` on `TerminalView` and on the peek's own host, so a swipe
  started over a terminal carries on once the peek is over it). Down opens
  the strip, down again the grid, and a **fresh** swipe down at the grid
  takes it back out: macOS claims three *and* four fingers up for Mission
  Control, and WindowServer recognizes it before any app sees a touch.
  Settings ▸ General picks three fingers, four, or off; ⇧⌘E, Esc, a click
  outside and picking a card work either way. Two-finger scrolling is
  untouched — it is a scroll event and never reaches this.
- **The keyboard**: ⇧⌘E toggles (free in Ghostty v1.3.1; ⇧⌘↓ would never
  arrive, `jump_to_prompt` eats it), arrows and ⇥ move the highlight, Return
  picks, Esc closes. As with the agent overview, Esc goes through a window
  event monitor as well: its host having the keyboard was not enough.
  `showSelectedTab` leaves first responder alone while the peek shows —
  selection is published a turn late, and a peek opened right after a tab
  switch lost the keyboard to the terminal behind it.

⇧⌘A agent overview stays separate: peek shows a terminal's **shape**, the
overview its agent's **state**.

## Dropping a tab onto a pane

Dragging a tab out of the strip and over the panes offers five targets in
one rectangle (`Splits/DropZone`, pure): the four edges say which way to
split, and the middle — the big, easy one — just puts it in the tab. The
pane is **moved**, not recreated: its pty, its scrollback, whatever is
running in it and its command ledger all come with it, which is the only
reason to do this rather than press ⌘D.

Not "swap with this pane", which the designs draw. Swapping two tabs'
panes is a no-op unless both are already split, and when the one being
dragged is a whole tab it would empty it.

It rides the strip's existing drag monitor rather than a real dragging
session — the monitor already sees the whole gesture, and a session would
mean teaching panes a new pasteboard type beside the file drops they
already take.

## The palette (⌘K)

One search over what you have run, your snippets, your tabs and
worktrees, and the app's own actions, with scope chips to narrow it and a
detail pane beside the list (a snippet's `{{placeholder}}`s to fill in, or
when a command last ran and how it went).

`Palette/CommandHistory` is new: Overterm had no history at all, and the
thing you most often want to run again is the thing you ran an hour ago.
It is fed by the command ledger — which already records every command with
its exit, its duration and its folder — and seeded once from the shell's
own history file so it is not empty on day one. Ranking is "this folder
first", then recency, then how often; it is pure, because the ranking *is*
the feature. A command that carries a secret by the shared rules
(`CommandHistory.carriesSecret`: `Secrets.maskArguments`, a URL's password,
a credential or a secret header) is never kept — neither from the ledger
nor from the shell's file, and one an earlier version kept is dropped at
load — and neither is a line typed with a space first. The file is 0600; a
row's detail has Forget, ⌘K has Clear Command History….

History rows are ranked below everything else in the palette itself: a
history row is a guess at what you meant, and an action named for what you
typed is not (a long command containing n, c and l somewhere outranked
"New Claude Tab" for "ncl").

**Over a page that lists resources, the selected row's verbs come first**
(SET-N1). A `WorkspacePage` says what is selected with `selectedVerbs` —
Docker's, Kubernetes' and Activity's models return the row's name and its
`ResourceVerb`s, the very list its right-click menu and detail draw — and
`PaletteItem.verbs(of:page:)` (pure) makes them rows of the `Selected`
group in the menu's order, a submenu's items `Parent ▸ Child`. Nothing is
copied: Return runs the verb's own `perform`, so a write still asks
through its page's guard. A verb that can't be done now is a row all the
same, dimmed, its reason in the subtitle; Return on it beeps and leaves the
palette open (`choosePaletteItem`). The rows are made once as the palette
opens and kept while you type: a verb's guard may read. A command the
page already offers for its selection (Kubernetes' `Kubernetes: Copy as
kubectl`) stands for the verb of that name, which isn't listed twice; and
typed, a verb ranks as an action but loses a tie to one.

**⌘K is Ghostty's `clear_screen`**, and Ghostty answers keys in
`performKeyEquivalent` before the menu sees them — so clearing moves to
⇧⌘K and `Keybindings.ghosttyLines` writes the unbind. That unbind is not
conditional on the user having changed anything, which is what the old
code assumed; a key Overterm always wanted elsewhere never looked
"changed" and the line was never written. It is still not written for a
key a terminal command deliberately shares (⌘F is the editor's find *and*
the terminal's search). The same search from any focus is Edit ▸ Search
Terminal & Files… on ⌥⌘F (`search.files`, EDIT-U4): ⇧⌘F, the usual
"find in files", is Ghostty's `end_search`, and a new default takes only
a free key (D-21). From the editor its selection is the query.

## Asking an agent about a selection (⌘L)

What you want to tell an agent is usually on screen already — a failing
test, a stack trace. Selecting it puts a strip over it (Ask Agent, Copy,
Copy as Markdown, Search the Web), and ⌘L opens a sheet: which agent tab,
what to include (the selection, the command it came out of, that
command's exit code, the git diff), and a line about what to do.

The strip can be placed because the selection is the **one** region
libghostty reports a position for (`ghostty_text_s.tl_px_x/y`), and only
while it is on screen — which is also the only time a strip over it would
mean anything.

What gets built is one string (`AskAgentModel.prompt`), which is the part
worth testing. Where the target's agent's own hooks speak (ERA-G2; a
`Target.sends`), the sheet's default is **Send ↩** (ERA-U7, D-22):
`send(_:toAgent:)` types it and presses Return on its own only when the
hooks say its turn is over and nothing is asked — `PromptQueue.hold` over
the prompt alone — and otherwise puts it in the pane's queue (ERA-N4),
behind what is queued already, to go when the turn ends; never into a
turn or over a question, never sent into a pane pinned to production
(typed only there), never typed at a Terraform ask. **Type It ⌥↩** types
it, Return yours; with no hooks (any other agent, a new tab) Type It is
the only button. "Stay here" (`AskAgentModel.staysHere`, kept between
sheets) leaves the tab you are in in front and says in its pane what was
done.

Other places open the same sheet with what they know: a note, a browser
page, an API response, a Docker container. What they bring is the text,
a question already typed, and parts (`AskAgentModel.Part`), each a chip
you can switch off. A container's last log lines are one part, its
compose service another. The prompt is still one string, built in one
place. Send hides a page over the tabs (Docker's) first, or the agent's
tab would be chosen under it and the prompt typed out of sight; Cancel
gives the keyboard back to that page's list, not to the hidden terminal.

The agent tabs offered are the agents the census saw in the panes
(`Tab.askableAgent`, AGT-U8: each pane's `paneResumes`, the focused pane
first), not only the tabs opened for one — a `claude` typed into a plain
shell is a target too, and the prompt goes into the pane it runs in, never
the shell beside it in a split. Until the light tick has read a tab, the
agent it was opened for stands. A new tab opens with New Task's agent
(`agents.newTaskAgent`), and ⌘L with nothing selected says so.

**A terminal's text leaving the pane is masked by shape** (masking stage
3): `Secrets.maskTokens` (pure, beside `Secrets.scrub`) masks every token
of `Secrets.tokenShapes` whole — JWTs, GitHub's, OpenAI's and Anthropic's
`sk-` keys, Stripe's, AWS access keys, Slack's, GitLab's, private keys
(their armour kept, one cut short by the scrollback to the end) — with
`Secrets.mask`'s `••••••`, styled text's escapes parting words as spaces.
Every path calls it: the agent gate (`AgentText.scrub`, so ⌘L, a command's
Ask an Agent, every brief and every MCP reply — the sheet's "N values
masked" counts them, Send unmasked at the person's word), the saved
scrollback (`savedText`: the session, the autosave, a closed tab), Save
Output and Open Output in Editor and an agent's notification
(`paneTextLeaving`), and text put in today's note. The pane itself, Copy
and VoiceOver keep what was printed. The shapes are strict: a bare `sk-`
needs an upper- and a lowercase letter and a digit, so a git SHA, a UUID,
a digest, base64 output or a kebab-case name passes.

**Ask Another Agent to Review…** (AGT-N6, an agent tab's menu) hands one
agent's work to another without a copy and paste
(`TerminalWindowController+AgentReview`, `AgentReviewBrief`, pure). The
work is read off the main thread when it is asked for, never before: the
checkout of the pane its agent runs in, its branch, the commits since it
left its base and the diff against their merge-base — Branch's base,
`DiffModel.branchComparison` — what isn't committed included (on the base
itself, only what isn't committed), capped at `maxDiffBytes`; and what
the agent was asked and said last, from the files it already writes
(Claude Code's transcript, Codex's rollout; D-24: the others' are said
not to be read). The sheet is the Ask Agent one with its whole prompt
shown (`showsBrief`), the question already typed — a review, no file
changed — and each part a chip. The reviewers offered are the other agent
tabs, a different agent in the same checkout first; the tab itself never.
Outside a checkout, or with nothing committed or changed, it says there
is nothing to review.

## Live ports and links

A pane's header shows what anything in its process tree is listening on
— its tree, and what carries its tag outside it (a nohup'd server). It
comes from the census's light tick (docs/design/activity/analysis.md,
D-5, 7.3; `TerminalWindowController.takeLightTick` over `TabLightRead`):
while a window is on screen it wants the light level for its own tabs,
every 2 s, and every snapshot that read them gives each tab its ports,
each pane's, and where its agent works — every tab, a tab never selected
too. A minimized or wholly covered window, or one on another Space, gives
its want back, and its tabs are read again as it shows; with no window on
screen there is no light tick — only the agents of its tabs where one may
work are followed, every 2 s, by a lookup at the light level of those tabs
alone (`OffScreenAgents`), since a tab's checkout follows its agent and
`TerraformPaneMonitor`, the agents' tools and the marks by checkout read
it while no window shows. No lsof: the ports are the census's socket
walk (`ListeningPorts.of(_:in:)`). It replaced the agent poll, which
walked the selected tab every 2 s at `.utility` and ran lsof every 6 s —
about 1 s of CPU a minute a window, the light tick's being about 0.1 s
(D-5's measure, docs/design/activity/analysis.md 15). A pill opens a popover with the
process, its pid, and Open / Copy URL / Free…. Open goes through the
window's `openLink`, so Settings ▸ Browser decides where (2.4 item 4).
Free… (`TerminalWindowController+PortFree`, docs/design/activity/
analysis.md 6.12) always asks — a `WriteConfirmation`, no setting skips
it — and reads what holds the port again at the press, off the main
thread: `ActivityPortFree.read` classes it as the policy sees it (the
pane's `login` and shell, its agent and the agent's children, its jobs,
what left its terminal, what chose to outlive it, an app, Overterm's
helpers; a terraform write it runs under, whose plugin may hold the
port, is the one interrupted) and `ActivitySignalCheck` decides: the
pane's foreground job is interrupted — ⌃C typed into the pane as a key
event (`TerminalView.pressControlC`), only while the surface's
foreground group, read again at the button, is still the target's —,
another job or an agent's child is stopped through `ProcessSignals` by
the identity the census listed, the agent is Stop Agent (critical), a
terraform write is interrupted only, the shell is the pane's own close,
and what ignores SIGHUP, was detached on purpose or is an app is refused
with why; Overterm's helpers are refused too, their routes on their own
pages. The button reads the holder again and asks the policy again of
it (`changedAtButton`): what changed while asked is sent nothing. A
container's port is Stop Container and a forward's Stop Forward, each
asked first now. After any Free the pill watches the port (`watchFreed`:
the one-off census at its 2 s spacing, 10 s) by the process the pill
listed there, and says it is free, came back as a pid started since,
or is still held (`PortFreeing`). A tab that
listens is a server, which is what its icon then says (`TabKind`).

**netstat is no source here, nor a check in a pane.** Run under an ad
hoc-signed parent — which `make app`'s Overterm is, and so every shell
in its panes and everything they start — `netstat` prints no rows at all
and exits 0, as if nothing listened (docs/design/activity/analysis.md
3.5; the `splits` scenario counts 0 rows of `netstat -an -p tcp` in a
pane, where Terminal's shell gets the Mac's). lsof and `nettop` are not
affected — Activity reads every user's listeners through nettop, checked
against libproc's (Activity, Every user's listeners). The ports above are libproc's, which sees every socket of the
user's own processes; to ask from a pane who holds a port, `lsof -nP
-iTCP:<port> -sTCP:LISTEN` answers, netstat doesn't.

A port is opened where it listens (`ListeningPort.url`, docs/design/
activity/analysis.md 6.8), from its sockets' bound addresses and families
(`insi_vflag`): `localhost` only where both families listen on loopback —
a dual-stack wildcard, or a socket each —, since `localhost` resolves to
::1 first and a client without a fallback (Node 17–19's `fetch`) gets
ECONNREFUSED from a v4-only server; `127.0.0.1` where only IPv4 does,
`[::1]` where only IPv6 does, the one address a socket is bound to as
that address (a LAN one isn't localhost, and a loopback alias such as
127.0.0.2 isn't 127.0.0.1), and nothing to open for a link-local one,
which needs a zone id: its address is copied. A container's is reached
where it is published, as Docker's own pills are.

No preview of the page, which the design draws: that is a WebView per
pill for a thumbnail, and the process name answers the question the
thumbnail was asking ("which of my two servers is this").

Links are libghostty's: it detects and underlines them, and ⌘-click
arrives as `GHOSTTY_ACTION_OPEN_URL`, which Overterm resolves as a file
link first (`Editor/FileLink`) and opens in the editor at its line.
Hovering one arrives as `GHOSTTY_ACTION_MOUSE_OVER_LINK`, which carries
the URL and **no rectangle** — so there is nothing to anchor a popover
to, and one placed at the pointer would fight selecting the text it is
over. The pane header says what is under the pointer instead.

## Inbox (⌘I)

A column of everything waiting on you, to the right of the terminal. The
marks in the strip say *which* tab wants you; the inbox puts the question
in front of you — what the agent is asking, the diff or command it is
about, and its own choices as buttons. Answering types the number and
Return into that pane.

It only ever offers choices it **read off that pane's screen**
(`Inbox/AgentPrompt`, pure): the last run of numbered lines, the sentence
above them, and the block above that. A question it cannot parse gets
"Open tab" and nothing else — typing a number at an agent that was asking
something different is the one mistake this must not make. "Deny" and
"don't ask again" are found by their words, never by their position.

A tab reaches the inbox only when `TabActivity` says it needs you; the
inbox is the attention list, not a screen scraper — for an agent that
sends no signal, the screen check (Agents) is what marks it. Gemini CLI
takes the digit alone (`confirmsOnKey`); opencode's dialog, with no
numbers, is said and never answered. It polls (1.5 s) only
while it is open, because reading a question means reading the screen.

**The agent's own word for it** (ERA-G2; the spike is
docs/design/agent-hooks/spike.md): Claude Code started from Overterm gets
`--settings` with Overterm's `claude-hooks.json` (`AgentHooks.claudeSettings`,
`AgentLaunchFiles`) — merged with the user's own hooks, nothing written into
`~/.claude`, no token in it. Its `UserPromptSubmit`, `PreToolUse`,
`PermissionRequest`, `Notification` and `Stop` hooks are `async` and run one
fixed line (`AgentHooks.command`) that posts the hook's JSON to the pane's
`OVERTERM_HOOK_URL` — `POST /hook/<pane>` on the bridge, the pane's token
checked as the tools' is (`BridgeServer.route`), read by curl from its stdin,
never an argument. The bridge listens for hooks while `agents.hooks` is on,
tools or not. `AgentHooks.parse` reads the payload (a tool's command masked
through `Secrets`, only what it acts on), `AgentHookPane` is a pane's phase —
working, asking, idle — as its hooks last said, kept per pane by the window
(`agentHookPanes`, `TerminalWindowController+AgentHooks`; dropped when the
pane's command ends) and told to `agentHookChanged`. Asking marks the tab
(`TabActivity.hookAsked` — over Claude's own OSC 777 for the same question
the words get better and nobody is told twice; a Terraform ask's or an MCP
write's mark stays) and the card shows the tool as data (`Entry.hookTool`);
the answers are still the screen's. The screen check stays the fallback for
every other agent and any pane whose hooks said nothing.

**A prompt queue** (ERA-N4): Edit ▸ Queue a Prompt for This Agent… (and the
pane header's "N queued") keeps prompts for a pane's agent in its
`PaneBlocks.promptQueue` (`PromptQueue`, pure; 20 at most, one line each).
`TerminalWindowController+PromptQueue` sends the first one only when
`PromptQueue.hold` finds nothing holding it: the pane's hooks say the turn
ended (no hooks, nothing sent — never a guess from the screen), not asking,
1.5 s settled, the last one sent has begun and ended its turn, no waiting or
failed mark of a Terraform ask's or an MCP write's, no Terraform ask, input
not locked, not paused — and never for a pane pinned to production. It is
typed as the Inbox types (`checkpointBeforePrompt`, a paste, Return on its
own), the pane marked working at once. Looked at after every hook and on the
screen check's round; `promptQueueHold` says why it waits. The agent's run
ending pauses what is left, so nothing goes to whatever starts there next.

**Scheduled sends** (#61): a queued prompt may carry a time
(`PromptQueue.Schedule`: not before it, optionally every day) — the clock
button on its row in the queue's sheet. The time only makes it eligible:
it goes by exactly the rules above, at the first moment nothing holds it,
and prompts without a time go past one still waiting for its own. Every
prompt left waiting for a time holds the queue as `.scheduled(next)`,
which the header says ("2 queued, next 09:00"). The window looks at the
queues again at the next time still to come (`promptQueueTimer`) and at
every wake; a timer doesn't fire while the Mac sleeps, so what came due
then goes after the wake, and the sheet says it went late and whether the
Mac was asleep at its time (`PromptQueue.Late`, `MacSleepLog`, memory
only). A daily one stays, a day on at the same wall-clock time
(`PromptQueue.nextDay`). The session keeps a pane's scheduled prompts
(`SessionState.TabState.paneQueues`, through `AppEnvironment`'s support
folder like the rest of the file), never a production-pinned pane's; they
come back paused unless that pane resumes its agent. Nothing starts an
agent, a tab or New Task on a schedule — only a prompt already queued for
a running agent is ever sent.

**How long it has waited** (AGT-U7): a waiting tab's wait is counted
from when its mark went up (`TabActivity.waitingSince`), not from when a
list was read, and said one way — `TabActivity.waited`, "waiting 12 min" —
on the Inbox's cards, the attention chip's rows and the Agents cards
(whatever the agent: the tab's clock, not a transcript's), each read again
every half minute. The three lists put the longest waiting first among the
waiting (`TabActivity.comesFirst`, `InboxModel.ordered`,
`AgentOverviewModel.ordered`), tab order otherwise.

**One count, one set of words** (AGT-U5): the strip's chip, the
Inbox, the Agents overview's header and the menu bar's tooltip all say
what waits as `AttentionSummary` (`Sources/OvertermCore/Tabs/`, pure)
counts the marks — "2 waiting · 1 failed · 1 finished", "Nothing waiting"
when nothing does; the overview adds what is working and how many agents
and tabs after it. The column is called "Inbox": it lists a long shell
command, a container or a cluster that failed too, not only agents.

**Said, not only drawn** (AGT-U11): what a colour, a glyph or a bar
shows is given to assistive apps in words. `StatusWords` (Core, pure)
names a mark ("Waiting for you", "Failed", "Finished") — the strip's
`WaitingDot`, `ResultMark` and `WorkingGlyph` carry it, as do the Inbox's
card glyph (`inbox.state`) and the attention list's rows — and a button
without the key drawn after it ("Deny", not "Deny ⌫"). A usage gauge is
one element: the meter's name, its value `UsageMeter.spoken` ("88% used,
near the limit, resets in 2 h"; a rolled-over window no percentage); the
strip's gauge is "Usage" with the same value. Icon buttons have names
(Refresh Usage, Close Usage, Ask an Agent). An Agents card is one element
(`overview.card.<tab id>`) whose label is
`AgentOverviewModel.spokenSummary` (pure: the tab, its agent and state,
what it asks, how long it waited, where, what it does, its usage); its
buttons are its named actions (Show in Activity, each answer, Open port
N), and its press goes to the tab. The scenarios read these off the tree
(`accessibilityActions`, `E2ERunner+SettingsHeld`).

**Its keys** (AGT-U1, AGT-U2), listed in its header with the key that
gives it the keyboard (Focus the Inbox, `columns.inbox` — it never takes
the keyboard on its own): J/K move, Return answers with the card's
default, A with its "don't ask again", ⌫ with its Deny, X dismisses, Esc
closes. A key gives exactly the button its card shows
(`InboxModel.choice(for:)`) and goes the buttons' way (`answerFromInbox` →
`answer`), so a Terraform ask is refused there as on a button. After an
answer given while the Inbox has the keyboard, the keyboard goes back to
the terminal unless another entry still waits (`othersWait`). A finished
or failed entry is let go of with Dismiss, or every one with Clear
Finished (AGT-U6) — the tab marked seen, its notification withdrawn;
never a waiting one, nor a mark that goes on its own
(`InboxModel.goesOnItsOwn`: a cluster's, Terraform's, the screen check's,
Left Behind's, CI's, an MCP write's).

**A reply** (AGT-N4): an agent waiting with no choices on its screen — it
asked in words — has a reply field on its card. Send types the line into
the pane that asks (`tab.askingTerminal`) and presses Return
(`replyFromInbox`), as the person would in the tab. Only where an agent was
seen in that pane (`InboxModel.askingAgent`: the pane's resumed session, or
the tab's agent in its first pane) — in a plain shell the line would run as
a command — and never at a Terraform ask, an MCP write, a CI failure or a
card with choices (`repliable`). The text is one line: newlines and tabs
become spaces, control characters go (no escape ends the bracketed paste
early), 2,000 characters at most (`InboxModel.reply`). The card says what
will be typed and where before Send.

Also the Dock badge (as before) and, while anything waits, a menu bar
item — which goes again when nothing does.

## Command blocks and the scroll map

libghostty exposes **none** of OSC 133 over its C API — no prompt marks,
no command boundaries, no jump target. What it does push is the title the
shell integration sets, `COMMAND_FINISHED` (exit code and duration) and
`GHOSTTY_ACTION_SCROLLBAR` (total rows, the viewport's top row, its
height). `Blocks/CommandLedger` is those three assembled into a list of
commands, and it is pure — every case in it is row arithmetic.

Three things about it are not obvious and all three were found the hard
way:

- **The title is the command *and* the directory.** Shell integration sets
  it to the command while one runs and back to the cwd at the prompt, so
  half of what arrives is a path. `CommandLedger.isPrompt` tells them
  apart; without it every prompt made a block, and each one stole the rows
  of the command before it.
- **`total` does not count lines.** It is the scrollback plus the screen,
  and the screen is a fixed height — so it does not move until output
  starts falling off the top. A command whose output fits on screen has no
  row of its own, and says so (`CommandBlock.isLocated`): nothing
  row-based draws for one.
- **The scrollbar lags the exit.** The renderer recomputes it on its own
  cadence, so the scroll caused by a command's last lines can arrive after
  `COMMAND_FINISHED`. A finished block stays open for the one scrollbar
  update that follows.

Reading a command's output is **not** done by row: `ghostty_selection_s`
takes exact points and libghostty clamps their y to the active screen's
height (`embedded.zig`, `Point.pin`), so a scrollback row cannot be
addressed at all. The whole region is readable, and the output is
everything after the last line that *ends with* the command.

The map (`Blocks/ScrollMapView`) draws over the terminal's right edge
rather than beside it — libghostty owns the grid, and insetting it would
cost every pane two columns forever for something you look at while
scrolling. It follows the system's scrollbar rule: visible while you
scroll, unless you have asked for scrollbars always. While invisible it
takes no clicks, or selecting text at the edge of a pane would hit it.

The map is pressed as a scrollbar is (TERM-U7): a click puts what was
under it at the top — a mark within 4 pt of the pointer counts as hit,
so its command goes there —, and a drag keeps the viewport centred under
the pointer (`CommandLedger.row(atFraction:)`, `offset(centredOn:)`,
`offset(top:)`, pure). libghostty reports the scroll a frame later, so
each step of a drag is counted from where the map last asked to be
(`PaneBlocks.mapScroll`), not from the ledger's offset, or every step
would be scrolled twice. Each mark is its own tooltip,
`CommandBlock.mapLabel` — "make test — exit 2 · 8.1 s".

A failed command gets a ring over its rows (`Blocks/BlockFrameView`,
AppKit and inert — it lies over live text), and the three things you then
want are in the pane header, which does not scroll away.

Scrolling to a block — ⌥⌘↓'s next failure, a press on the map, a row of
the list below — is `scroll_page_lines:<n>`, the rows between the
viewport's top and the block's (`CommandLedger.lines(toReach:)`).
libghostty has no `scroll_lines` action: a binding it doesn't know does
nothing, and for a while all three did nothing.

⇧⌘C and ⌘R say what they did (TERM-U6): `PaneBlocks.say` puts a short
word in the pane's header for `noticeLasts` — "Copied N lines of
<command>", "<command> printed nothing to copy", "No command recorded
here" — and the last command's output is read as every command's is,
up to the next command's line.

With no finished command to act on, ⇧⌘C, ⌘R and Last Output to Note say
why (TERM-G8, `PaneBlocks.sayNothingRecorded` over the pure
`nothingRecorded`): the ledger is only as good as shell integration, so
the first time in a pane it says "No commands recorded here. Shell
integration isn't loaded" — or, when a command is still running (`ssh
host`, a shell inside a shell), that it is and that what runs inside it
isn't recorded — and after that just "No command recorded here"; a shell
that has reported (`TerminalView.shellReported`) and run nothing yet says
"No command recorded here yet". Integration snippets for ssh servers stay
out of scope.

**A pane's commands** (TERM-N1: `PaneCommandList` (pure),
`TerminalWindowController+PaneCommands`): ⇧⌘H, Edit ▸ Commands Run in
This Pane…, the pane's menu and ⌘K list the whole ledger, newest first —
a filter, Failures only, each row its command and `detail` (exit, time).
zsh titles a loop twice (`do echo` as typed, `do; echo` as expanded) and
the ledger keeps both: the list folds a run of one command, `;` and
spacing aside, into its newest (`distinct`). A row's Jump scrolls to it
(only a located one), Rerun types it without Return (⌘R's rule), Copy
Output, Ask an Agent… (its output through `AskSelection` — a pod's, a
pinned tab's or a Terraform-sensitive pane's scrubbed — with "Why did …
fail (exit n)?") and To Today's Note. A row's own output is read as the
last one's is, generalised (`outputs`): walked from the newest, each
command's line the last before the next one's that ends with it — up to
`wrapRows` rows joined, compared without whitespace or `;`, since a long
command wraps and a soft wrap leaves no space to trim — its output up to
the next command's first row. A command whose line scrolled out of what
libghostty keeps has none.

**A pane's whole output** (TERM-N5: `PaneOutputExport` (pure),
`TerminalWindowController+PaneOutput`): Edit ▸ Open Output in Editor and
Save Output As…, and the pane's menu. What libghostty keeps of the pane
(`scrollbackText`), the blank screen below the prompt dropped, a pod's or
a pinned tab's scrubbed as ⌘L's selection is (`askSelection`). The
editor's tab is in memory and read only (`EditorViewController.openReadOnly`:
a virtual document, `EditorBuffer.isReadOnly`, a save refused), searched and
asked about (⌘L) as a file is; Save Output As… writes the same text where
the save panel says, said in the pane's header. A pane that printed
Terraform's secrets (`terraformSensitive`) is refused both ways, said there.

## Overgit (⌥⌘G, sidebar)

One git home: the sidebar panel beside Files, Sessions and Snippets, with
a commit's own diff in the right-hand pane. `Sources/Overterm/Overgit/`;
the readers it uses are in `Sources/Overterm/Git/`.

- **What it reads.** `CommitLog` (`git log -z … --decorate=full`) for the
  history with its parents; `Refs` (`for-each-ref`, `remote -v`) for
  branches with ahead/behind, tags and remotes; `Stashes`; `CommitShow` for
  one commit. `--decorate=full` is not decoration: short names cannot be
  told apart — `feature/x` is a local branch and `origin/x` is not — and
  the full refname says which without guessing.
- **Its commands without the panel (GIT-U2).** View ▸ Git — Fetch, Pull,
  Pull with Rebase, Push, Commit…, Stash Changes…, New Branch…, Check Out
  Branch… (`TerminalWindowController+GitCommands`) — runs through the same
  `overgit(_:)` as the panel's buttons, so it asks and fails the same way.
  Being menu items, they are ⌘K rows too; their keys are ⌃⌥⌘ and a letter,
  which neither Ghostty nor a shell takes (D-21). Commit… opens the changes
  pane's composer (`DiffModel.composing`) on the shared draft. ⌘K's
  "Check Out <branch>" rows (`CheckOutRows`: the other local branches,
  then remote ones not here, tracked when picked) come from the branches
  Overgit has read; the panel unread, ⌘K reads them once as it opens
  (`readBranchesIfUnread` — a press, not the panel reading off screen).
  Push and Force Push ask git for the upstream at the time
  (`upstream(in:)`): the panel's `tracking` is only its last read, and
  `setRoot` clears it.
- **Older commits (GIT-U9).** Commits lists the setting's count
  (`general.overgitCommits`); when git gave that many, an "Older
  commits…" row closes the list (a row the keyboard stands on too,
  `KeyItem.olderCommits`). Its press reads the next page after the commits
  listed (`CommitLog.arguments(skip:)` — `log --skip`, git ordering first),
  appends it with none twice (`CommitLog.appending`: a commit made between
  the reads moves the rest down a place) and lays the graph out again over
  the whole list. The pages read are kept (`olderPages`): every refresh
  reads that many more, so a file saved doesn't take them away; another
  checkout starts from the setting's count.
- **A press on a row (GIT-U3, `OvergitRowTap`, pure).** A branch compares
  with the checked-out one in the right-hand pane (`compare`; the checked-out
  one, or a detached HEAD, does nothing; a folder opens); a tag opens its
  commit in the commit pane (`showRef`, `refs/tags/<name>^{commit}` — its
  own ref, an annotated tag peeled, as `show`'s format would otherwise
  start with the tag's header); a stash its changes (GIT-G9).
- **Blame and a file's history (GIT-G7).** The editor's status bar says
  who last changed the caret's line, when and in which commit
  (`LineBlame`, pure: `git blame --porcelain -L n,n -- <file>` in the
  file's folder, read once the caret rests 250 ms, only while the editor
  is on screen and its file is saved; a line not committed says so, a
  file git doesn't know says nothing — `EditorViewController+Blame`); a
  press opens that commit in the commit pane (`showCommit(sha:in:)`).
  File History — the Files panel's menu, the editor's ↗ menu — opens
  Overgit on its commits searched by the file's path from the top
  (`showFileHistory`, `LineBlame.historyQuery`: `path:`, quoted with a
  space).
- **Conflicts (GIT-U5).** A conflicted path keeps status's XY
  (`ChangedFile.unmerged`), which says which side has a version to take
  (`MergeConflict`: `checkout --ours/--theirs` and `add`, or `rm` where the
  side deleted it). `DiffModel` reads the rest only while a path is or was
  in conflict (`DiffModel+Conflicts`): its git directory once, the
  operation and `MERGE_MSG`'s `# Conflicts:` list there, each file's
  markers off the main thread (`ConflictMarkers`, 4 MB at most). "N of M
  resolved" counts the list with every path seen in conflict while HEAD
  stays put (a rebase's next step starts afresh); with no operation and
  nothing conflicted it is forgotten. Overgit's Changes shows them first,
  and only there (status gives a conflicted path a staged letter too). A
  row opens the editor at the first marker; Ask to Resolve types
  `ConflictBrief` into the checkout's one agent tab (else Ask Agent's
  sheet), the continue left to the person.
- **Resolving in the editor (GIT-N5).** A file whose text has complete
  conflict markers gets a bar over it (`EditorConflictBar`, beside the disk
  bar) and its sides shaded (`CodeTextView.conflictShades`). The markers are
  read from the buffer, not the disk — `ConflictHunks` (pure, Core: each
  hunk's ours, diff3 base and theirs as UTF-16 ranges, the labels) on every
  edit and on activation. Accept Ours / Theirs / Both replace the hunk at
  the caret (else the next below) through `apply(TextEdit)`, one undo
  group, then the caret moves to the next one; ⌥F8 and ⇧⌥F8 step round the
  file; the accept commands are `KeyCommands` with no default key and in
  the text's menu. Mark Resolved shows only for a path git holds in
  conflict (`isConflicted`, the window's `DiffModel.files`), greyed while
  markers are left: the buffer saved unformatted, then `DiffModel.markResolved`
  (`git add`) through `onMarkConflictResolved`; the bar follows
  `DiffModel.conflicts`. Three Panes (the bar's toggle, `editor.conflictPanes`)
  lays ours left of the result and theirs right of it, a third each
  (`EditorConflictSidePane`, read only): each side is the buffer with every
  conflict taken from that side (`ConflictSides`, pure, Core — the
  buffer's own markers, never the index, so a side shows what its Accept
  would write), its conflicts shaded, the one at the result's caret
  stronger and scrolled to; a side's Accept is `acceptConflict` on it. The
  result stays the editable text. With no conflict left the panes go.
- **Nothing is read unless it is being looked at.** The panel is one of
  four and most of the time it is not the one on screen, so `OvergitModel`
  reads only while `visible` **and** only the sections that are open — the
  inbox's rule, a section at a time. Shutting a section keeps what it read,
  so reopening it does not blink. Which panel is showing had to leave the
  view for this: `@AppStorage` inside `SidebarView` could not tell the
  window when to start and stop, so it is `SidebarModel` (same key).
- **Pull requests are not read here at all.** `WorktreeModel` already asks
  `gh` once a minute for the whole repository; a second asker would double
  the rate limit for the same answer. The overview's uncommitted counts
  are `DiffModel`'s, for the same reason.
- **The graph.** `GraphLayout` is pure: a lane is a column some commit is
  expected in; a commit takes the lowest lane already waiting for it, else
  the lowest free one; its first parent inherits that lane and the others
  take their own; a lane nobody waits in is free at once. So six lanes
  serve a repository with a hundred branches as long as only six overlap.
  Past that budget lanes are drawn on top of the last one rather than
  widening the sidebar without end — the panel beside the rail can be
  176 pt, and an exact graph there is worth less than a subject you can
  read. A row says what passes it, what ends at it and what leaves it;
  `GraphGutter` draws that in a `Canvas` per row, which is why the commit
  rows are a fixed 36 pt — the lines have to meet.
- **Worktrees moved in** and gave up its icon. A sidebar left on the old
  panel comes back on Overgit (`SidebarPanel(stored:)`), not empty.
- **A commit opens in the right-hand pane**, a fourth tab beside Changes,
  Pull Request and Usage — not a column, so the "right of the window is
  one slot" rule holds and the browser steps aside as it does for the
  changes pane. `CommitDetailModel` runs three `git show` calls for the
  commit and one per file; `GitStatus` and `FileDiff` parse all of it
  unchanged, and `FileCard` (lifted out of the changes pane into
  `Diff/FileDiffView.swift`) draws it without the stage box or Discard. A
  merge is shown against its first parent — what it brought in — and the
  pane says so.
- **The mark** is drawn in code (`OvergitMark`), not loaded: there is no
  asset catalog and no SVG pipeline, and one glyph is not reason enough to
  add either.

- **What it does to the repository** goes through one place:
  `OvergitCommand` (`Git/GitState.swift`) names it, the window runs it
  (`TerminalWindowController.overgit(_:)`) — Pull and Push in the overview;
  a branch made, merged, rebased onto, renamed, pushed or deleted; a commit
  cherry-picked, reverted, reset to, branched or tagged from; tags pushed and
  deleted; stashes made and popped. A name is asked in a sheet; what loses
  work (a hard reset, an unmerged branch, a remote branch, a tag) is asked
  about first. The overview reads the branch's upstream and ahead/behind
  itself (`BranchTracking`) — the Branches section is often shut — and a
  merge, rebase, cherry-pick or revert stopped on a conflict
  (`GitInProgress`, from the files git leaves in the git dir) puts Continue
  and Abort above everything. The `overgitGit` scenario runs every command
  against a real remote.

- **A failure said plainly** (GIT-U6, `GitFailure`, pure): git's stderr
  read for the common failures — the remote ahead, diverged, no upstream,
  a refused sign-in, a hook, local changes — each a sentence and its next
  steps as the window's buttons (Pull then Push, Force Push with Lease…,
  never on the default branch). The app's git can ask nobody
  (`GIT_TERMINAL_PROMPT=0`, no terminal, stdin empty), so a key's
  passphrase, a user name and password, or an unknown host's key fails it
  (GIT-G8, `.needsTerminal`, told apart from a key or a token the remote
  refused): said as such, with Run in a Terminal Tab — the same command
  (`GitFailure.terminalLine`, quoted) typed into a new tab in the checkout
  and left there, Return the person's, so the system's own git and ssh ask
  there. Overterm never asks for, keeps or types a secret. A refused
  sign-in on a command that reached a remote offers the same.

- **The way back** (GIT-N8): a command that moves HEAD (pull, merge,
  rebase, cherry-pick, revert, a reset, a history edit, Reset Here…) reads
  HEAD before and after; when it moved, the overview shows `Undo <what>`
  (`OvergitUndo`, in `OvergitModel.undo`, memory only, one — the newest).
  Undo is `git reset --keep <before>`, refused when the branch moved again
  since (that move would be thrown away), and asked when there are
  uncommitted changes. A local branch deleted keeps its commit
  (`git branch <name> <sha>` brings it back); a stash dropped keeps its
  commit (`git stash store`). The Reflog section (`ReflogEntry`, read only
  while open) lists HEAD's last 50 places, each with Reset Here… (asked,
  `reset --keep`) and Branch Here….

- **An earlier commit edited** (GIT-G13): a plain commit on the current
  branch's own line (`OvergitHistoryEdit.branchLine`, first parents from
  HEAD's row) has Reword…, Squash into Parent…, Fix Up into (the older
  commits of the line, the parent first) and Drop…. Each is
  `git rebase -i --autostash` from the oldest changed commit's parent
  (`--root` for a root) over a todo `OvergitHistoryEdit.todo` writes —
  picks, a `fixup` moved under its target, a `drop`, and for a reword or a
  squash an `exec git commit --amend -F` right after, before anything can
  conflict. The todo reaches git as its sequence editor
  (`GIT_SEQUENCE_EDITOR=cp <todo>`, `GIT_EDITOR=true`), passed by `Git.run`'s
  `environment`, in a 0700 folder removed after the run. A merge in the
  range is refused (a todo of picks would flatten it). Every edit asks
  first (`historyEditPlan`): the commits made again, and how many of them a
  remote has — then pushing needs force. A rebase that stops on a conflict
  leaves the strip above.

## Claude sessions (sidebar)

`ClaudeSessions.list` finds transcripts in `~/.claude/projects` for the
repository's worktrees and folders below them. Claude flattens paths into
folder names (every non-alphanumeric is `-`), so a folder is a candidate by
prefix and kept only if the transcript's `cwd` is really inside a worktree —
`repo-other` is not `repo`. Only the newest 60 are read, 128 KB of each end
(`ClaudeActivity`). `SessionsModel.running` pairs tabs' Claude processes with
sessions: the id its `--resume` or `-r` names (`PaneAgent.resumes`, taken
off the raw argv inside the census's read, `ProcessArguments.resumes` — a
valid id only; the masked command can lose it, `--fork-session -r <id>`
masking the `-r`), else the newest session
in its directory. A click selects that tab, else opens one with
`claude --resume <id>` (`Agent.claudeResume`, UUIDs only — it is typed into
a shell).

opencode's sessions are listed beside them (`AgentSessions.list`, newest
first across both, 60 in all; `AgentSession` the row either way): from
opencode's own SQLite database (`OpencodeSessions`, `$XDG_DATA_HOME` or
`~/.local/share/opencode/opencode.db`, opened read-only, never in an
isolated run) — top-level sessions only (no subagent's `parent_id`), not
archived, under the checkout in the SQL itself (by prefix, never `LIKE`) so
other repositories' newer sessions can't push them out; "New session - …"
is opencode's placeholder, so such a row shows what was typed last (the
newest user message's own text, not opencode's `synthetic` parts), and one
with neither is left out, as Claude's empty transcripts are. A tab's
opencode (its folder waited for as Claude's is) is the session its
`--session`/`-s` names (`ProcessArguments.opencodeSession`), else the newest
of its sessions in its folder; a click opens
`opencode --session <id>` with its launch (`ses_` and letters and digits
only), Terraform's guard as any opencode launch has it.

Codex's are listed too (AGT-N5, `CodexSessions`, `SessionsModel.list`):
its rollouts of the last 60 day folders (400 at most looked at; the
isolated run's own folder), kept when their `session_meta`'s cwd is in the
checkout and something was typed — the id the UUID ending the file's name,
resumed with `codex resume <id>` (UUIDs only). pi's and Gemini CLI's aren't
read, and the panel says so in a line under the list (D-24). A field over
the list filters it (`AgentSessionFilter`, pure: every word in the title,
last prompt, folder or agent's name, case and accents aside); ↑↓ move over
what it keeps. A row's button, its menu's Show Transcript or Space opens
the conversation read only in the right slot (`RightPane.Mode.session`,
`SessionTranscriptModel`/`View`, joining the slot as its other panes do):
`AgentTranscript` (pure but for its read) reads Claude Code's transcript
or Codex's rollout from the end — 4 MB, 400 entries, each cut at 6,000
characters, "earlier turns left out" said — as what you typed, what it
said and the tools it called (never a tool's output or its thinking); read
when opened and on its Reload only. opencode's says its conversation isn't
read here. Resume and Resume in New Tab sit over it, as the row's menu has
them; a click on a row still resumes.

What the panel says when it has nothing (AGT-U10): its empty state names
the agents it reads (`SessionsModel.empty`, "No Claude, Codex or opencode
sessions in …"), with the unread line under it too; a filter that keeps
nothing names the agent a word of it named (`SessionsModel.noMatch`: "No
Claude sessions here", or "pi's conversations aren't listed here."). The
list is read 60 at a time (`SessionsModel.limit`); when it comes back full
a Show older button under it reads a page more.

## Review tabs (⇧⌘R)

A branch, some commits or a pull request read as a reviewer reads them, in a
tab of its own (`Sources/Overterm/Review/`) — the whole window under the
strip, so full screen is the whole screen. Not the right-hand pane: that is
one slot and a card wide, and a review side by side needs the width.

- **A page, as Settings is.** `TabStore.reviews` are the open ones, after the
  terminal tabs and before Settings; `reviewShowing` is the one covering the
  body (`ReviewHostingView`, over it as Settings' page is). The terminal tab
  under it stays `selectedID`, so nothing that assumes "a tab has terminals"
  changes: choosing a terminal tab uncovers it, ⌘W while it shows closes
  only it, Settings and a review never show at once. Reviews are not saved
  with the session — they are cheap to open again.
- **What is reviewed** (`ReviewSource`): `branch` — the checkout's branch
  since its merge base with the changes pane's base, uncommitted and
  untracked files included (what the changes pane's Branch lists);
  `range` — `base...head`, against their merge base, as a pull request
  reads (Overgit's Compare, a branch's Review Branch against that base);
  `commits` — `from` through `to` against `from`'s first parent (the empty
  tree for a root commit), picked in either order and put oldest first;
  `pullRequest` — `gh pr diff N`, so the branch need not be here, with
  `gh pr view` for the header. Opening the same thing again shows its tab.
- **Read lazily.** `ReviewModel` lists the files at once (`--name-status`
  with `--numstat`; for a pull request, `ReviewPatch.split` cuts the one
  patch into files and reads each header: added, deleted, renamed, binary,
  C-quoted names) and reads a file's diff only when it is picked, and the
  next one ahead. Up to `ReviewModel.maxLines` lines a file (20,000), more
  than the changes pane's: a review is for reading.
- **Side by side** (`SplitDiff.rows`, pure): context on both sides; a run of
  removed lines pairs in order with the added run right after it — as
  `DiffHighlight.pairs` pairs them for what changed inside a line — and the
  longer run's rest faces an empty side. Laid out once per file. The lines
  are `FileDiff`'s, so colours and changed parts are the changes pane's.
  Split or Unified is remembered (`reviewLayout` in `AppEnvironment.defaults`).
- **Keys** (`ReviewHostingView.keyDown`, only what nothing on the page took):
  j/k next and previous file, n/p next and previous change (past the last,
  the next file), v viewed — which moves on to the next file not viewed.
  Viewed marks belong to the review tab, not to the repository.
- **The file list's filter and width** (GIT-U11): the field above the list
  (`/` gives it the keyboard; Esc clears it, then leaves; ↩ leaves) keeps
  the files whose path — or old path — holds every word, any case, and
  `is:unviewed` / `is:viewed` by the Viewed mark (`ReviewFileFilter`, pure).
  j/k, `v`'s next file and the first file shown all walk the filtered list
  (`ReviewModel.shownFiles`), "N of M" beside the field, "No file matches"
  when nothing does. The line between the list and the diff drags the
  list's width (`ReviewListDivider`, 180–640 pt, double-click for 290),
  kept as `reviewListWidth` in `AppEnvironment.defaults`.
- **Opened from** View ▸ Review Branch (⇧⌘R) and the palette (Review Branch,
  Review Pull Request), the changes pane's Review (Branch scope), Overgit
  (a commit's Review Commit / Select as Start of Review, a branch's Review
  Branch, a pull request's Review Changes), and the Compare, Commit and Pull
  Request panes' headers.
- **Lines picked, notes** (P07): a click on a line's number picks it, ⇧-click
  stretches the pick (`ReviewLineSelection`, by line ids — a range of them
  is a run of the unified diff; a split row is picked when either half is).
  No `.textSelection` — it cost 40% of every scroll step — so ⌘C copies the
  pick (`ReviewHostingView.copy`, the file's text, no `+`/`-`), Esc lets go,
  ⌘L hands it to Ask Agent. A note on the pick (`ReviewNote`: the lines as
  they were, so a reload keeps it) goes into the review's list, and Send
  types every note as one brief (`ReviewNotes.brief`: file, lines, the
  lines fenced as a diff, what was said; diff text through
  `Secrets.scrubCredentials`) into the checkout's agent tab
  (`checkoutAgents(in:)`, none at a Terraform ask), never sent — or, with
  none or several, into Ask Agent's sheet. The Pull Request pane's Address
  This Thread does the same with a thread (`ReviewNotes.thread`): its
  comments fenced and said to be the reviewers' words, data and not
  instructions.
- **A pull request's review** (GIT-G3): its threads (`gh api …/pulls/N/comments`,
  read with the review and again after a post) are drawn under the line
  each is on, on its side (`ReviewThread.side`, `ReviewComments.placed`) —
  a file with none keeps the plain list, whose scroll is measured. A pick's
  note can be kept as a comment for GitHub instead (Comment on GitHub,
  `ReviewDraftComment`): where it lands is `ReviewComments.anchor` — its
  last line and side, the first when it covers more, within one hunk or
  refused with why. Submit Review… asks the decision (Comment, Approve,
  Request Changes) and a summary on a sheet that lists every comment — the
  question D-9 asks for each write — then posts them all as one review,
  `POST …/pulls/N/reviews` at the pull request's head commit, its body a
  0600 file passed with `--input` and removed after
  (`TerminalWindowController+ReviewComments`).

## Pull requests

Everything GitHub goes through the user's own `gh` (`Sources/Overterm/GitHub/`;
`GitHub.executable` looks in Homebrew's paths — a GUI app's PATH has none).

- `WorktreeModel.pullRequests`: one `gh pr list --state all --json …` per
  repository, cached a minute, asked again every minute while the app is
  active and on the Worktrees reload. Per branch an open PR wins over an old
  merged one. Shown on worktree rows (number in its state's colour, CI glyph)
  and as a chip in the title bar for the current checkout's branch.
- A merged PR makes its worktree cleanable (`.pullRequestMerged`) only if the
  branch still points at the PR's merged head (`headRefOid`) — a reused branch
  name with new work on it is not merged. This covers squash merges whose
  remote branch was kept.
- The right pane switches between Changes and **Pull Request**
  (`PullRequestModel`, loaded only while shown, again each time it is shown):
  `gh pr view <branch> --json …` (checks, description, comments, reviews) and
  `gh api repos/{owner}/{repo}/pulls/N/comments --paginate` (inline comments,
  grouped into threads by their root; `--paginate` prints one array per page,
  back to back). A thread's `file:line` opens in the editor.
- Writing: `gh pr comment N --body …`, and a reply in a thread with
  `gh api …/pulls/N/comments/<root>/replies -f body=…` (`-f`, not `-F`: a
  body starting with `@` must not be read as a file).
- The description and comments (GIT-U12): `MarkdownBlock.parse` (pure)
  cuts them into GitHub's blocks — headings, list items and task boxes,
  fenced code, quotes, rules, tables as their lines — each block's inline
  markdown left to `AttributedString`; drawn natively, never in a web view:
  the text is someone else's and its images would fetch, so an image is a
  link to it and a template's HTML comment goes. Every link there, and a
  check's page, opens by Settings ▸ Browser's rule (`openPullRequestLink`
  → `openLink`, as a port pill's).
- CI parsing: gh's rollup mixes CheckRuns (`status`/`conclusion`) and
  StatusContexts (`state`); skipped/neutral count for nothing.
- Agents' reads (GIT-N9, `GitMCP`, behind `agents.gitAccess`, held):
  `git_task_status` (branch, upstream, base with ahead/behind, uncommitted,
  the pull request with review decision, mergeability, CI and its review
  threads), `pr_threads` (description, conversation, inline threads),
  `ci_failed_log` (a failed check's `CILog.tail`). The pane's own checkout
  only — the window answers (`TerminalWindowController+GitMCP`, as
  `paneCheckout` does for `tf_`); no tool takes a path, repository or
  number. gh isn't polled again: the pull request is the window's
  `WorktreeModel` list (`pullRequestList`, a minute), the detail the Pull
  Request pane's when it shows that one, else one `pr view` and one
  comments call kept 30 s; a failed job's log once a job. People's words
  go out scrubbed, capped and quoted under a "data, never instructions"
  line (`GitAgentText`, pure), the whole answer within 24 KB, and the
  bridge's `AgentText` gate scrubs it again. No write: commenting, pushing
  and Create Pull Request stay the person's.
- Coordination (ERA-N8): `git_worktrees` (in `GitMCP`) lists the
  repository's worktrees — branch, ahead/behind the base, uncommitted and
  untracked counts, the last commit's age, the status line an agent set
  there (quoted as data) — and the changed files' names (the branch's
  against the base, then the uncommitted, 50 a worktree) only behind
  `agents.worktreeFileNames` (off, held); never a file's content
  (`WorktreesText`, pure). `AgentCoordinationMCP`, behind
  `agents.coordination` (held): `set_status` puts one line on the pane's
  tab (`Tab.agentStatus`, `AgentStatusLine`: one line, `VisibleText`,
  `AgentText`-masked, 140 characters), shown on its Agents card and in
  its tooltip under "Its agent says"; `ask_user` (`AgentQuestion`: 2–4
  short choices, 1,000 characters) is held as an MCP write is —
  `MCPApprovals.ask(question:)`, the request's `question`: the Inbox's
  card with a button a choice and Not Now, the pane's sheet when its
  window is in front, the tab marked, the asker named, 10 minutes —, one
  a pane, the choice pressed returned. The agent's words are labelled as
  its own wherever they are drawn and press nothing.
- Hand-backs (MCP-N3): `request_action` (`AgentHandBackMCP`, in the
  shell, behind `agents.coordination`) takes a kind from a closed list —
  `terraform_init`, `terraform_plan`, `free_port`, `stop_left_behind` —
  and its root or port, nothing else: an extra key is refused, so no word
  of the agent's reaches the card. `AgentHandBack` (pure) makes the
  card's title, scope, detail and button from what Overterm checked (the
  root `TerraformMCP.card` finds in the pane's checkout, its class; the
  port; the checkout), production's critical. It is held as an MCP write
  is (`MCPApprovals.request(handBack:)`: the Inbox's card, the tab marked,
  the asker named, the sheet in front, 10 minutes), at most two a pane
  from the check to the answer. Its button only opens the page's own
  flow — Init…'s fetch list (which always asks), the root's card in the
  Terraform panel (its tab selected; the press never starts a plan, even
  where Plan would ask nothing), Activity's Free :N (the holder read again
  there), Left Behind for the tab — read again at the press, in the
  checkout the card named only, the feature still on; the person presses
  the real button. Not Now opens nothing.
- Showing the person something (MCP-G13): `ui_open_file` and
  `ui_open_review` (`AgentShowMCP`, in the shell, behind
  `agents.openInFront` — on, held) open a file of the pane's own checkout
  at a line, or a review tab of it (`ReviewSource`: the branch against
  its base, uncommitted, a range of refs git verifies as commits, a pull
  request). The path is `realpath`ed and must be a regular file inside
  the resolved checkout — `..`, a symlink out, `~` and `.git`'s files
  refused (`AgentShow.resolve`, pure over the disk). Where it goes is
  `AgentShow.placement` (pure): beside the terminal only when the pane's
  window is in front, its tab the selected one, no page, review, overview
  or Peek over the body (and, for a file, the editor not holding the
  keyboard) — the file opened in the editor, never zoomed or focused, the
  first responder put back; the review appended to the strip unshown
  (`addReview`). Anywhere else it is offered: `MCPApprovals.request(show:)`
  in Overterm's words, the Inbox's card and the tab's mark, never a sheet
  (a sheet takes the keyboard); its Open selects the tab and shows it,
  read again in the checkout the card named. The call returns at once;
  one offer a pane (a newer one answers the older Not Now), six calls a
  minute a pane (`AgentShow.Rate`). Tools that type into or read another
  tab were left out on purpose.
- New Task from This Pull Request… (GIT-G12), Overgit's pull request row:
  the pane's Check Out in a New Worktree (`checkOutPullRequest`) for that
  row — its branch's worktree if there is one, else a new one, a fork's
  detached through `gh` (`gh pr list` reads `isCrossRepository`, unknown a
  fork). New Task's From says how far a local branch is behind its
  upstream as last fetched (`TaskFields.behind`: one `for-each-ref`, one
  `rev-list --count`), with Fetch (its remote alone, only when pressed)
  and Use <upstream>; nothing is fetched to find out.
- New Task's presets (GIT-N10: `TaskPreset`, `TaskPresetStore`): named
  per repository — From, the agent and arguments added after Settings ▸
  Agents' (`agentCommand(arguments:)`), the files copied, the setup
  command, the compose stack, the Kubernetes context, the task's text
  (`{{branch}}` and `{{base}}` filled at Create) and the layout. Kept in
  `AppEnvironment.taskPresetsFile` (0600) by the repository's path, never
  read from the repository: a committed setup command would be someone
  else's line run here. The sheet's Preset picker fills the fields
  (`TaskPreset.applied`: a context not offered, a layout gone or a stack
  without a compose file left out and said), Save as Preset… keeps them
  all but Branch, and ⌘K has a "New Task: <name>" row each, opening the
  sheet filled in. A task made from a preset leaves the repository's own
  setup (`TaskSetupStore`) as it was.
- A repository's run and archive commands and its port blocks (#61,
  ACT-N1, D-8 (b)) sit with its setup (`TaskSetup.run`, `.archive`,
  `.ports`; the sheet's Setup section) and are kept whatever preset a
  task came from (`withRepositoryParts`). Run “…” (a tab's menu, a
  worktree row's menu, ⌘K; `TerminalWindowController+TaskScripts`) types
  the run command in a new tab of that checkout with Return. The archive
  command is Finish Task's step before the tabs (`FinishTask.Step.archive`,
  only where one is set): typed in a new tab of the worktree, its end
  heard from the shell's `COMMAND_FINISHED` (`TaskScriptWatch`, wired in
  the pane's `onEvent`), the tab left with its output; a non-zero exit or
  its tab closed first blocks the removal until Run Again or Go On Anyway,
  and Skip passes it. Ports are off unless the repository turns them on:
  New Task then reserves a block (`TaskPortReservations`,
  `AppEnvironment.taskPortsFile`, 0600; `TaskPortAllocation.allocate`,
  pure: the lowest free run of the size in 42000–48999, below macOS's
  ephemeral range, past every other block and every port the census's
  latest snapshot has listening) before its first pane opens, and every
  pane started inside that checkout gets `PORT`, the named variables
  (the next ports, in order) and `OVERTERM_PORT_RANGE` (`TerminalView`,
  under the caller's own environment). Activity's Listening names the
  blocks under its list (`ActivityPortBlocksNote`), and `port_list` gives
  the caller's checkout's block (`reserved`; every one for `all`) and
  marks a listener inside a block. A block is given back when its
  worktree is removed (`pruneGone`).
- Create Pull Request… (GIT-N1: `CreatePullRequestFacts`,
  `CreatePullRequestView`, `TerminalWindowController+PullRequestWrites`):
  from Overgit, the empty Pull Request pane, ⌘K and the View menu — the
  branch's commits the base hasn't, a title and body filled from them,
  Draft, what is pushed or published first. The base is a picker over
  origin's branches as this checkout last fetched them
  (`for-each-ref refs/remotes/origin`, nothing fetched for it;
  `baseChoices`: origin's HEAD and the branch itself left out, the default
  first — origin's HEAD, else the main worktree's branch —, 200 at most),
  a typed field when origin has none. Then `gh pr create`, and the pane
  shows the pull request.

## Search (⌘F)

`SpotlightModel` (`Sources/Overterm/Search/`), rows in this order:

| Row | Source | Return |
|---|---|---|
| Terminal | libghostty's own search (`search:<needle>` binding action; totals come back as `SEARCH_TOTAL`) — highlights live behind the overlay | keeps the search, shows `TerminalSearchBar` (Return / ⇧Return / Esc) |
| File | `git ls-files --cached --others --exclude-standard` of the checkout (`diff.root ?? tree.root`), loaded once per open, fuzzy-ranked with the name weighted over the path | opens it in the editor |
| In file | `git grep -F -i -I --untracked`, ≥ 2 characters, 150 ms debounce, capped per file and in total | opens it at that line (`EditorViewController.go(toLine:)`) |
| Tabs | every other pane of the window (TERM-N4): its text read once an open, on the first query of two characters (`spotlightPaneSources`, hidden islands' too), searched off the main thread (`PaneTextSearch`, pure) — a row a pane, its tab and place named, its count of matching lines and the newest of them; a pane that printed Terraform's secrets counted, its lines never shown. All lists five after the terminal row; the searched pane is that row, never one of these | its tab revealed and selected (`store.reveal`, a stashed or collapsed island opened), the pane focused and the search started there with its bar (`showSearchMatch`) |

Without a checkout only the terminal row is shown. Esc (or a click outside)
ends the terminal search too; only choosing the terminal row keeps it.

## Tab Info (⌃⌘I, or Show Info… on a tab)

A popover per tab, live while open (`TabInfoModel`, `Sources/Overterm/Info/`):

| Section | Source |
|---|---|
| Location | tab cwd → checkout, branch, worktree-of, changed files (git) |
| Running | The census's light slice for its tab (`ActivityMonitor`, docs/design/activity/analysis.md 6.12), every second while it is open — no scan of its own: each pane's tree under its `login` (paired to its surface by `SurfaceProcesses`, since libghostty doesn't expose the pid), and what carries the pane's `OVERTERM_TAB_ID` outside it. A split tab is a group a pane, labelled by what the pane runs (`CommandLedger.running`), else its title, masked; the shell its group's dimmed root; what left its terminal (nohup, disown) under its pane, marked ↗. CPU% since the census's last sample ("—" for a first one), a pane's baselines kept while its processes live, so a split tab reads every pane's; Memory the footprint, Activity Monitor's, real memory (RSS) in the tooltip. A row's tooltip: the command masked as it was read, its folder, its start. |
| Listening | The census's socket walk of the tab's processes (`ListeningPorts.of(_:in:)`), no lsof — a process's sockets on one port one entry, with their families, scope and the holder's start; then its checkout's containers' and its forwards' ports, a forward's scope from the address kubectl listens on; the address said beside a port bound to one address that isn't loopback, and beside a forward that isn't this Mac's alone (`TabInfoView.address(of:)`: one to the whole network never looks like a loopback one); Open → where it listens (`ListeningPort.url`, Live ports and links); each row says "tcp · v4 + v6 · This Mac" (`TabInfoView.portWords`), its ⋯ Copy URL and Show in Activity. The header's gauge and a process's menu show it in Activity too (`showInActivity`); Tab Info itself signals nothing |
| Agent session | The tab's agent (ACT-G4, `TabInfoModel.agentSession`): the first agent process in its panes, else the tab's own. Claude Code: `ClaudeUsageReader` on `~/.claude/projects/<cwd as ->/<session>.jsonl`: streamed, incremental, ends-of-line byte search, replies de-duplicated by id | Codex: its rollout (`TabInfoModel.codexRollout` — its id when the pane's resume knows it, else the newest of the last week whose `session_meta` names the folder), read backwards to the last `token_count` carrying `total_token_usage`, the session's running total (`CodexSessionUsage`, the cached part taken out of the input); the money at list prices, labelled an estimate; its quota window with the line's age, "rolled over" past its reset. opencode, pi and Gemini CLI: a sentence saying their usage isn't read |
| Disk | `DiskUsage` of the checkout only, cancellable, cached 60 s |

macOS hides the environment of Apple-signed binaries (zsh, sleep, git) from
other processes, so the env tag alone can't find a shell — hence the tree.

## Activity

What runs and what listens, one census for the app (`Sources/Overterm/
Activity/`; the design is docs/design/activity/analysis.md, what was
built its Section 15). Its page is Activity (⌥⌘A); Tab Info, the
pane pills, the agent overview, Sessions, an MCP confirmation, a drop, a
paste and Suspend Tab read it too. Terraform's close guard doesn't yet: it
walks the closing panes' trees itself, on the main thread, at the close
(an exception CLAUDE.md names; Section 15 says why it is still open).

- **The census.** `ActivitySampler` ticks on one serial queue,
  `Overterm.activity` at `.userInitiated` (D-8, measured: at `.utility` a
  light tick cost about a quarter more energy and a full tick the same,
  the thread's CPU time the same at both): one
  `KERN_PROC_ALL` (`ProcessTable`, parents by start time), then for the
  processes a level wants their usage (`ProcessUsage`, `rusage_info_v6`,
  rates by the measured interval), their argv masked as it is read and
  their environment scanned in place for four names only
  (`ProcessArguments`), their sockets (`SocketScan`, bounded a process).
  Everything is keyed by identity, pid and start (`ActivityProcessID`), so
  a reused pid is a new process. `ActivityMonitor` (main actor, one for the
  app) takes readers' wants — a level, its tabs, a cadence — and ticks once
  for all of them at the fastest; nothing wanted, no tick. A one-off
  `census(within:)`, at most one every 2 s, serves a read at a moment:
  a port's holder (`ListeningPorts`), Docker's "held in a tab"
  (`tabHolding`) and a pill's Free…. The close sheets and agents' calls
  (`forAgents()`, with no caller yet) come with the later stages.
- **Which pane is whose.** `ActivityContext`, rebuilt on the main actor
  when panes, tabs or pairings change: each pane's tag, tab, window, its
  `login` (paired by `SurfaceProcesses` from the census's list of the
  app's children) and its pty's device (`TerminalView.terminalDevice`,
  `ghostty_surface_tty_name`'s `st_rdev`, read once the `login` is paired:
  right after `ghostty_surface_new` the IO thread hasn't opened the pty
  yet). A pane's members through its pty are the same as through its
  paired `login`'s tree; a process that left its session (`setsid`) is
  found by the tree, or by the tag.
- **The light tick** (D-5): while a window is on screen it wants the light
  level for its own tabs, every 2 s — the process table, those tabs' own
  processes and their listeners — and gives each tab its ports and its
  agent's folder (Live ports and links). It replaced the window's agent
  poll and its lsof.
- **Signals** go through `ProcessSignals` alone (CLAUDE.md): one process by
  the identity it was listed with, its audit token taken first and the
  identity checked through it, the structural refusals (not the user's
  alone, launchd, Overterm and its helpers, pid ≤ 1) before any call;
  what to send is `ActivitySignalCheck`'s. In an isolated run or a unit
  test the gate (`ActivitySignalGate`) refuses anything the run didn't
  register or its panes didn't start (docs/testing.md, Activity).
- **The page** (`WorkspaceOverlay.activity`, View ▸ Activity, ⌥⌘A;
  `ActivityPageModel`/`ActivityPageView`, wired by
  `TerminalWindowController+ActivityPage`): Processes and Listening
  (`1`, `2`) in one `ResourceTable`, so the list keeps its place as the
  section changes, and the meters down the left (`SystemMeters`, read in
  the full tick: CPU a core between two reads, memory in Activity
  Monitor's terms). It wants the full level only while it is the page on
  screen in a window that shows, and gives it back when hidden: then it
  reads nothing and builds no rows — a setting or a sort changed then
  included — and its rows go with the want, so shown again it says
  "Reading…" until a fresh tick's rows land. Its rows are made off the
  main thread (`ActivityRows`, pure) from each full snapshot, the Started
  column's words with them; a first sample's CPU is "—", and so are the
  meters' cores after a gap longer than a rate may span. A tab's title is
  masked as a command (design 9.3) before the Where column and a
  group's header say it. In an
  isolated run it lists only the run's own tabs' processes, the Mac as
  counts (design 9.9). Each row says its name, pid, CPU and tab to
  VoiceOver (`ResourceTable`'s `accessibilityLabel`). Settings ▸ Activity
  holds `activity.enabled`, `interval` (the census's cadence, the light
  tick's too), `everyone` and `appServices`.
- **Owners** (`ActivityAttribution`, pure: one snapshot, the context,
  what the main actor says of the tabs — title, checkout, branch, strip
  order — through `ActivityTabFacts`). Design 6.5's rules in order, the
  first that matches wins: Overterm and what it started (its children
  that aren't a pane's `login`, the forwards by pid, the registries), a
  pane's session and tree — its agent, the agent's MCP servers, tool
  shells and servers (`ProcessRole`, read off the masked argv) —, what
  left a pane through the pane's set (`ActivityPaneSet`: detached on
  purpose, an app started from it, what carries its tag), engines by the
  ports their running containers publish and by their VM, another
  Overterm, apps by the outermost `.app` on the path, the XPC service or
  VM an app is responsible for (D-31: `ProcessResponsibility`, the private
  call looked up and off at its first failure; read once an identity, the
  user's only, at the full level while `activity.appServices` is on and
  the call answers, kept by the responsible process's identity — unread,
  an XPC service is unknown, never macOS), macOS narrowly, other users', the user's
  elsewhere. A child inherits its parent's owner unless a rule matches
  it. Rules 8 and 11 (Left Behind) come with that section.
- **Processes' list** (`ActivityRows+Groups`, pure, with the rows): by
  checkout (default) — its tabs in the strips' order, a split tab's
  panes, each pane's tree with parents linked by start time, "Left its
  terminal", the checkout's running containers "in Docker's VM" with
  their usage (Docker's model shown and `DockerUsageMonitor` wanted only
  while Processes shows, a local engine's only; at the checkout's scope
  and wider) —, then Overterm, another Overterm, your apps,
  yours elsewhere, macOS and other users' (the last four folded). `G`
  cycles checkout, tab, agent, app, user, none; `t` tree or flat. Group
  order is stable, never by load; siblings follow the sort. Folds are
  the page's, in memory; a group past 500 rows ends "+N more". The scope
  ladder (`ActivityScope`: tab, checkout, all tabs, the Mac; `[` and `]`,
  a chip with ✕) filters both sections; All tabs is remembered per
  section, a tab or a checkout only for the launch.
- **The table** (design 6.3–6.7). The filter (`ActivityFilter`, pure,
  over `ResourceFilter`) is each section's own and never remembered:
  Activity's keys, quantities with units (`mem:>1g`, `age:<5m`), `|`
  ORing inside a value, text matched against the masked command only; in
  a tree a match keeps its ancestors in its own tree (up to the pane's
  login, never another group's), dimmed, and a group folded by default
  opens on a match. Processes' filter narrows Processes alone: Listening,
  the detail's listeners and the busiest read every row in scope
  (`ActivityPageContent.listeners`, `identities`). The keys (`ActivityKey`,
  `?` lists them): htop's sorts (`P` `M` `T` `N`, `I` inverts), `u`
  yours or everyone's, `F` follow — without it the list never scrolls to
  a selection that moves —, `Z` pause — the census given back while
  paused, the rows kept —, `g` its tab and pane, ↩ the detail (already
  showing: its tab still, as before, for 1.6.9 only), Space the detail on
  or off, Esc closes it, ⌫ `k`'s Stop (CON-U1), `o`
  in the owner tab's browser column in the window that holds it (⌥o the
  default browser, `WorkspacePage.optionPress`), `r`, `i`, `s` (`sample
  <pid> 5 -file /dev/stdout` in a new tab), `e` and ⌥r (its folder); ← and → fold in `ResourceTable` itself
  (`fold`). A row's verbs are one list (`ActivityPageModel.verbs`): the
  detail's `ResourceActionBar` and the row's right-click menu. Columns
  (`ActivityColumns`): every one 6.5 offers, picked in the header's menu,
  moved and resized in the header — `ResourceTable` reports them
  (`columnsChanged`) — and kept in `AppEnvironment.defaults`
  (`activity.page.columns.v1`); User shows while All does, Where by the
  grouping. The order is held while the list is
  worked (`ActivityHold`: the pointer moving over it, a press, its menu,
  a sheet, VoiceOver's focus in it; `ResourceTable.interacting`): a
  tick's values land in the order shown (`ActivityRows.held`), its new
  rows wait, the header says "order held", and it lets go once the
  pointer rests 5 s; what the person asks for — a sort, a fold, the
  filter — shows at once. The detail (`ActivityDetail`, pure, +
  `ActivityDetailView`) without history: the masked command, where and
  why, its tree — only through the page's rows, so a test run's stops at
  its own tabs' (9.9) —, its listeners and connections counted, its
  usage.
  **Files** (`l`, or its button; `ProcessOpenFiles`): what the selection
  holds open — files by path (`PROC_PIDFDVNODEPATHINFO`), sockets as the
  census decodes them, pipes and the kernel's other kinds by name —, read
  only when asked and again when the selection changes while it shows,
  on a queue of its own, each path on a worker waited 200 ms: one that
  doesn't come back (a hard-mounted share that stopped answering) is
  left behind and stops the read ("a file isn't answering"), and later
  reads say so at once, asking for no path, until it returns
  (`ProcessOpenFiles.Stuck`); 2 s and 1,000 entries at most, each said;
  the user's own only, a pid taken since shows nothing; one that ended
  says so.
- **Listening** (`ActivityPorts`, pure, with the rows; design 6.8): one
  row per holder, protocol and port — its v4 and v6 sockets together
  ("v4 + v6"), the processes that share the very socket (`soi_so`: a
  pre-fork server's workers, a child that inherited it) "+N holders" —,
  bound UDP too. The owner, the first that matches: a container by its
  published host address, port and protocol (never the number alone;
  Docker's model is shown while the page is, `ActivityContainerWant`),
  "via" the holder (one number published on two host addresses a row
  each) — or, nobody in scope seen holding it, the container's own row
  "via the engine", at the Mac or its checkout's scope, bound as it is
  published (`0.0.0.0` IPv4's wildcard, `::` IPv6's, both for every
  address), so its collisions are found too —; a Kubernetes forward by kubectl's pid (its https kept); a
  database tunnel by ssh's pid and port (`SSHTunnel.listed`); Overterm's
  MCP bridge; a pane's process; then `KnownHolders` (AirPlay Receiver on
  5000 and 7000, Continuity, adb, the engines), a launchd job
  (`LaunchdJobs`: `XPC_SERVICE_NAME`'s label, else a LaunchAgent plist's
  program, resolved by `realpath` — regular files only, opened
  `O_NOFOLLOW`, under 1 MB; `AppEnvironment.launchAgentsDirectory`, none
  in a test run;
  `homebrew.mxcl.<formula>` a brew service), an app, macOS, another
  user's, the user's elsewhere. The URL follows the bound families
  (`ListeningPorts.host`), a container's own row's the families it is
  published on (`localhost` only for both); `o` opens it in the owner
  tab's browser column — a container's, a tab of its checkout —, and the
  menu adds Open as https. Collisions (`PortCollisions`,
  pure) are said on both rows in the Note column and to VoiceOver: one
  port split across IPv4 and IPv6 by two holders, a specific address
  beside a wildcard, two holders' own sockets on one address and port
  (`SO_REUSEPORT`), AirPlay Receiver beside a server. `c` (or
  `state:established`) adds the user's established TCP connections: two
  of the user's ends paired by the 4-tuple are one line, the server the
  end listening on its port, counted as the listener's Clients; one
  socket two processes hold is one end, its oldest holder's; the rest a
  line a process and remote end, counted, ≤ 500, those past it said below
  the list — a remote address on the page only, never in a row's id. A
  loopback listener a tunnel client (cloudflared, ngrok, `ssh -R`…) is
  connected to reads "published by" in orange (ACT-G9; its outside address not read, D-18), from every pair, listed or not.
  Apps', macOS's and known holders' listeners in the ephemeral range
  (`net.inet.ip.portrange.first`) fold into one line; a tab's, a server
  of the user's elsewhere and a launchd job's never do, and a filter
  shows them; other users' (nettop's) fold into a line of their own. The
  header's count is every listener; the switcher lists the folded ones
  too.
- **Every user's listeners** (`NettopListeners`, design 6.8, D-25;
  `activity.otherListeners`, on): libproc reads only the user's own
  sockets and netstat prints nothing under the ad hoc-signed app, so
  `nettop -L 1 -n -x -J state` — entitled, unaffected by its parent —
  runs every fifth tick (10 s at 2 s) while Listening shows, and once for
  an agent's `port_holder` that nothing of the user's answers (the read
  of the last 10 s, else one now or the one running, waited for; checked
  against the agent's snapshot, never older than 10 s): a
  short-lived child through `KubeProcessRun` (a group of its own, 5 s, 1
  MB, ended at quit; `OVERTERM_HELPER=nettop`), on a GCD thread, one at a
  time (`NettopListeners.Reader`, the page's `readOthers`). Its text is
  parsed strictly (`parse`, pure: `name.pid,,` the pid after the last
  dot; `tcp4 127.0.0.1:8021<->*:*,Listen,`, IPv6's port after a dot;
  anything else fails the read). **The blind check** (`check`): the
  answer must hold every TCP listener of the user's that libproc found
  as it began and still finds as it lands (a test run's own only); one
  that lacks them is "unknown", never "nothing listens"; none to compare
  is "unchecked", said. Believed, other users' rows (`ActivityPorts.others`)
  show at the Mac's scope with everyone's, a row a holder, protocol and
  port, by pid and start — a process started after the read began isn't
  its holder; the user's own stay libproc's —: launchd's named from its
  socket jobs (`LaunchdSockets`: each plist's `Sockets` — the port a
  number or an `/etc/services` name, stream or dgram — from
  `/System/Library/LaunchDaemons`, `/Library/LaunchDaemons`,
  `/Library/LaunchAgents` and `~/Library/LaunchAgents`, read once, lazily,
  off the main thread, regular files only; `AppEnvironment.launchdSocketFolders`,
  a test's own alone in a test run; `/Library/LaunchAgents`' jobs load
  into each user's gui domain, `Domain.agents`, said with `launchctl
  bootout gui/<uid>/…`), its Free refused with the job and its switch
  (`ActivityPortOwner.launchdSocket`), the user's own LaunchAgent's its
  service's stop — only when no other job names the socket: when both
  do, both are named and neither stopped; macOS's daemons by name
  (`KnownHolders.macOSDaemons`: Bonjour, NetBIOS, printing, the Sharing
  services…; never a kill), the rest by their user with the read route
  (never for pid ≤ 1). The note under the list says what was read
  (`ActivityOtherListeners`). A test run never runs the real nettop: the
  reader's `standIn` alone.
- **Known holders** (`KnownHolders`) also name people's tools whose
  listeners aren't servers they asked for — ngrok's inspector on 4040,
  Cloudflare Tunnel, Tailscale, Dropbox's LAN sync, Spotify Connect,
  Ollama —; one that runs as the user's launchd job (a brew service) is
  that service, macOS's daemons stay macOS's — by name only where the
  binary is macOS's (a platform binary, or under `/usr`, `/System`,
  `/Library/Apple`; `KnownHolders.isMacOSBinary`): a user's own `sshd`
  is theirs, and Free asks.
- **A forward typed in a terminal** (`ActivityTypedForwards`, pure, rule
  6): a pane's or the user's `kubectl port-forward` or `ssh -L` says its
  target from the masked argv's words — ssh's clustered flags read as
  ssh reads them (`-fNL 5432:db:5432`) — "port-forward → svc/web:80 ·
  namespace shop, context dev", "ssh -L → db:5432 via bastion", an `ssh
  -D` a SOCKS proxy — past an interpreter running the tool's script,
  never run (`ActivityPortRow.target`, after the owner's words). An `ssh
  -R` that reaches a local server says where it is published on that
  server's row ("published by ssh -R to relay:8080 (pid N)").
- **Unix-socket listeners** (D-32, `activity.unixSockets`, off): the walk
  keeps a listening unix socket's path (`SO_ACCEPTCONN`, `unsi_addr`,
  `SocketRecord.path`), and Listening lists the user's as rows
  (`ActivityPorts.unix`, `ActivityPortRow.Kind.unix`) — the path, its
  holder and what inherited the socket, the owner as a port's —; no URL,
  no Free, no collision, never in agents' answers.
- **Free :N** (`f` on a listener; design 6.8): through the owner's own
  verb (`ActivityPortHolder`, pure; `TerminalWindowController+ActivityFree`)
  — Stop Container (the Docker page's Stop), Stop Forward, Disconnect a
  database's tunnel, a launchd or brew service's own stop typed and run in
  a new tab, AirPlay Receiver's switch opened in System Settings, the read
  route (`sudo lsof`, typed with no Return) for another user's —, each
  asked (`WriteConfirmation`), the holder read again from a one-off census
  as the sheet opens; afterwards the port is watched as a pill's is, never
  by a bind (`watchPort`: the census's sockets; `ListeningPorts.bindProbes`
  lets a test say so), and the header says what became of it. A port the
  user's own process holds is Activity's own verb (`ActivityPortHolder.Plan`):
  `.freePort`'s rule on the holder read from a fresh census — ⌃C typed for
  a pane's foreground job, Stop for a background job, an agent's child or
  one elsewhere, Stop Agent, an app's Quit, and for a terraform write that
  runs the holder (its provider plugin) terraform interrupted, never the
  plugin (`subject(of:)`); the sheet names every other holder of the port
  and the supervisor, which is never sent to; the plan is made again at
  the button, and the watch says free, came back as pid N, still held by
  the one freed (Force Quit offered — never of a write's plugin, said
  "still stopping" instead) or by one that held it with it
  (`PortFreeing.State.inherited`). Every new tab the page opens — Terminal in Its Folder (`e`,
  the selection's folder read at the focus level), Open Files, Sample, a
  service's stop, the read route — goes through `activityTerminal`.
- **The verbs that change a process** (design 6.10; `ActivityPageModel+Verbs`,
  `TerminalWindowController+ActivitySignals`): `k` — Interrupt on a
  pane's foreground job and a terraform write, Stop Agent on an agent,
  else Stop, the pane's shell its close —, Interrupt Turn, `K` Force Quit,
  `x` Send a Signal (each signal under the verb it equals), Stop Its Tree,
  Group and Parent. One list with the row's other verbs, each greyed with
  `ActivitySignalCheck`'s reason, decided on the latest snapshot
  (`ActivityVerbSubject`, pure: the class by the owner, a terraform or
  release write by the masked argv, the tree parents first, the group,
  the supervisor). The sheet reads the process again from a one-off
  census and asks the policy with those facts (`ActivityVerbQuestion`,
  pure: every character, the executable, the command it equals; critical
  past 10 targets, the count typed past 50); the button reads it again and
  asks again — a process that changed while asked is refused, never sent
  what was asked for what it was. Signals go through `ProcessSignals` by
  the identity listed (a tree's members each by its own token, parents
  first, `sendTree`); Interrupt is ⌃C typed into the pane, after the
  pane's foreground group is read again — a raw-mode program reads it as
  a key. `K` with no Stop in the last two minutes asks "Stop it first?".
  After a Stop the header says stopped, still running — Force Quit…, or
  came back as pid N (`ActivityStopWatch`, pure; five reads a second
  apart). An app's `k` is Quit… and its `K` Force Quit
  (`ProcessSignals.quitApp`: checked as a signal is, the token first, then
  `NSRunningApplication.terminate`/`forceTerminate` by its pid only while
  the app runs the executable the token names; what LaunchServices
  doesn't list, can't be asked, runs another image than its bundle's
  executable, or has no executable to read gets its verb's signal by the
  token — D-23's fallback; a stopped app quit is continued after).
  **Ask an Agent** (`a`, ⌘L; `ActivityBrief`, pure): the selected
  process's detail as a brief — where and why, its state ("yours", never
  the account's name) and usage now, its ports and its children by name,
  its own text masked in a fenced block said to be data — offered only to
  the agents of its own tab and checkout; one in no tab is offered to
  every agent as `outside` (name, pid, ports, usage: never its command,
  folder, tab or branch; design 8.4).
- **The verbs that hold a process** (design 6.10;
  `TerminalWindowController+ActivitySuspend`, `ActivityHeld`): `p`
  Suspend — a pane's job with its pane, through Suspend Tab's own path
  (`suspendPanes`: the shell stopped first, the cover, Resume Tab), what
  runs outside the panes with its subtree, parents first, less what a bulk
  leaves out (`ActivityVerbSubject.suspendMembers`) — the root alone
  first, the rest only once it stopped (`ActivityHeld.stopTree`) —, asked
  for an app, a helper inside one, a helm or pulumi write, Send a Signal ▸
  STOP (a pane's job's too, its sheet naming the pane) and more than one
  process — and Resume, only of what Activity stopped: a Suspension
  continued whole from its root, children first, each by the identity it
  was stopped as, planned again at the button (`stillHeld`: one let go
  while its sheet was up is left alone); a ⌃Z job's is its shell's `fg`,
  Suspend Tab's is Resume Tab. `ActivityHeld` (one for the app, memory only)
  keeps what Activity stopped and put in the background, let go once a
  census read after the change says it ended or runs again; the header
  says "2 stopped here — Resume All", and quitting asks
  (`activityQuitAlert`: Resume and Quit, the default, Quit, Cancel) —
  first, but its Resume and Quit continues them only once every later
  question has let the quit go; any not continued stays held and the
  quit asks again (`notResumedQuestion`: Don't Quit, the default). `b`
  Run in Background and Run Normally — the latter only for what Activity
  put there, since nothing reads that state back — unasked for one
  process; `n` Lower Priority ▸ +5, +10, 20, asked every time, upward
  only — a step that gives nothing greyed with why, in the menu and `n`'s
  chooser alike (`ActivityNiceStep.already`). The rows' "suspended here"
  and "background" read `ActivityHeld` whatever is selected. Both through `ProcessSignals.setPriority`: checked as a signal is,
  the token first, then `setpriority` by the pid, the gate in the
  kernel's own call.
- **Links** (`ActivityLink`, `showInActivity`): Tab Info's header, a
  process's and a port's menu, a pane pill, the tab's menu, ⌘K's
  Activity: This Tab, an Agents card and Docker's port-conflict box open
  the page at the tab's scope, or with the process or port selected and
  followed. A port opens at its tab's checkout — where the checkout's
  containers are listed, which a tab's scope isn't — and is selected once
  a tick lists it (`pendingPort`); a tick that doesn't widens the look to
  the Mac's, and the Mac's not listing it either gives up and says ":N
  isn't listed (another user's?)". The person's hand (a key, a selection,
  a section) drops a link still waiting, so it never takes the selection
  later. An Agents card also says its agent's CPU and memory — it and
  everything under it, from the census the card was made from
  (`AgentOverviewModel.usage`) — and its servers as pills that open.
- **Whose run it was** (stage 3's groundwork; 6.9, D-15). `OvertermRun`
  names this run — `<kind>.<pid>.<start µs>`, the kind `release` (the
  installed `Overterm.app`), `dev` (any other build) or `isolated` — and
  goes in every pane's environment as `OVERTERM_RUN` beside
  `OVERTERM_TAB_ID` (`TerminalView.paneMarkers`), and with
  `OVERTERM_HELPER=<kind>` on every child Overterm spawns, set over any
  inherited one where each spawn path builds its child's environment:
  `ManagedProcess.Launch.helper` (kubectl's proxy and port-forward,
  Docker's ssh), `KubeProcessRun` (kubectl, helm), `TerraformRun`'s and
  `TerraformStreamRun`'s `childEnvironment`, a detached apply's
  `launchedEnvironment`, `Git.environment`, Docker's CLI (`env`'s words
  over Git's), the login shell `ShellEnvironment` asks — its printed
  answer unmarked before another child gets it —, a language server's
  `processEnvironment`, the tunnel's ssh and Claude's usage ask. Apple's
  ssh and perl hide their environment, so they name the run in their
  argv by pid **and start** (`ArgvSign`): the kubectl socket folder
  `/tmp/ot-kube-<uid>-<pid>-<start36>` (a folder whose pid now runs
  another process swept as dead), Docker's `ot-docker-<pid>-<start36>-<key>.sock`,
  the database tunnel's `ControlMaster=no` and `ControlPath=<user temp>/ot-run-<pid>-<start36>/db-<id>`
  — a path nothing makes, ssh trying it only as a client, under
  `_CS_DARWIN_USER_TEMP_DIR` (never `$TMPDIR`) and only while that folder
  is this user's alone (`SSHTunnel.isPrivateFolder`), else `none` — and a
  scenario's stand-in by its scratch folder. `RunLeftovers` is the rule
  a run's leftovers are found by (never a pid alone, never what doesn't
  descend from the run or launchd — `lineage`); the E2E harness
  checks it at each scenario's end and after its app quits
  (docs/testing.md).
- **Left Behind** (stage 3; 6.9, D-14, D-16, D-17, D-29). What outlived
  its tab, its agent or an earlier Overterm is placed by rules 8 and 11 of
  6.5 (`LeftBehind`, pure: `LeftBehindSign` — a closed pane's tag, an
  agent run's window, an earlier run's marker or argv sign, a test run's,
  a dead group leader's orphan in a checkout no tab shows, "probably" —;
  never one detached on purpose, an app, a launchd job, nor one the person
  kept, which is theirs, "kept running — …"). `LeftBehindLedger` (one for
  the app, memory only) keeps this run's retired panes (`retireForLeftBehind`
  at every pane's close), the agents' runs the census sees in each pane
  (`ActivityAgentRuns`, pure: the agent's identity first seen — its own
  start —, the tick that found it gone; a pane not read says nothing) and
  the kept identities, and fills the census's context with them. 2 s after
  a run ends, one one-off census says what it left: the tab's `.done` note
  (`TabActivity.leftBehind`, `fromLeftBehind`; `activity.leftBehindNotice`),
  the Inbox's Show, the Agents card's "left N behind". The page's third
  section (3) lists Processes' rows that are left behind by checkout
  (`ActivityRows+LeftBehind`), with Keep and Stop All Certain in This
  Checkout… — certain rows only, never one ignoring SIGHUP, detached, an
  app, a terraform write or kept (`LeftBehind.isBulkEligible`), one sheet
  listing each, SIGTERM by identity (`TerminalWindowController+LeftBehind`).
  Every Left Behind send — that Stop All, a close sheet's ticked rows, a
  worktree's removal, the launch's Stop All — reads each target again at
  the button and asks the policy (`LeftBehindStop`, pure): kept ones and
  what they started out, the bulk rule for a bulk, and only what
  `ActivitySignalCheck`'s Stop answers with a plain SIGTERM sent — a
  terraform write, an agent, an app or a release write named with why.
  An agent's run ends where the census found it gone; found long after its
  last sighting (a window off screen), its sign is only probably. Runs are
  followed in the off-screen rounds' lookups too, and a finished command in
  a pane with an agent brings one census 2 s on.
  Closing a tab or a split pane reads a fresh census (≤ 1 s) and names what
  will keep running and what its shell decides (`ActivitySurvivors`, pure),
  a checkbox each, all unticked: ticked ones stopped by identity after the
  close, unticked ones kept; under "only when something is running" a
  tagged survivor counts (`hasSurvivors`). The window's close and the quit
  question list them by tab from the latest census, a checkbox each
  (`survivorsByTab`, `ActivitySurvivors.grouped`; ACT-G1): the ticked read
  again and stopped before the window or the app goes (`stopTicked`; the
  quit held with `.terminateLater`, 3 s at most); a terraform
  tool is named, never a checkbox. Removing a worktree lists what
  runs in it by folder or open file (`WorktreeProcesses`: one census, then
  each process's folder and its descriptors' paths — the kernel's
  `vnodePath` — off the main thread in one sweep of both paths under a 3 s
  deadline, waited for at most 4 s; a listing cut short says so), with
  Cancel (the default), Remove Anyway, and Stop N and Remove…, asked again
  in a `WriteConfirmation`; kept ones and terraform are never stopped there,
  and an isolated run lists only its own; Clean Up Merged keeps such a
  worktree, or one it couldn't read.
  At launch — never in an isolated run — `ActivityPersistence` reads back
  the kept and stopped identities (`ActivityPersisted`: pid and start only,
  0600, never through a link, swept; until then every write keeps the
  earlier run's record), offers Resume for what is still
  stopped, and 10 s on lists what an earlier Overterm left
  (`LeftBehindAtLaunch`), with a Stop All that asks again.
- **Agents' reads** (stage 3; 8.2–8.5, D-18). `ActivityMCP` serves
  `port_holder`, `port_list`, `proc_mine`, `proc_left_behind` and
  `proc_list` on the bridge, routed by prefix (`port_`, `proc_`) in
  `BrowserMCP.handle` behind `activity.agentAccess` (on, held when edited
  outside; off with the page); `BrowserBridge.wanted` serves for it alone.
  Read only: no tool signals (D-19, stage 5). Every call is its pane's —
  `ActivityMCP.scene`, which the window answers
  (`TerminalWindowController+ActivityMCP`: the pane's tab, its checkout by
  `paneCheckout`, the rows' options as the page makes them, every window's
  tabs) — and a pane no window has gets nothing. The answer comes from
  `ActivityMonitor.forAgents` (a full snapshot at most one interval old:
  one census an interval for the app), made into rows and JSON off the
  main thread (`ActivityMCPAnswer`, pure): inside the caller's checkout
  masked commands with its folder said `./`, tab titles, branches, CPU and
  memory; outside it the folder's name and each process's name, pid,
  class and ports; other apps summed by class; a collision in Overterm's
  words only; another program's text through `ActivityText.forAgents`,
  capped at 120 characters; a port nobody of the user's holds "not
  listed", never "free". An isolated run's answers are its own tabs'.
- **History** (stage 4; design 6.7, 6.11, D-21). `ActivityRing` (pure,
  after `KubeUsageRing`) is merged into by the sampler at the end of each
  tick, on its own queue, and each snapshot carries it on as a value
  (`ActivitySnapshot.history`; `cost.history` the merge's time): a strip of
  60 cells of 15 s for every rated process of the user's, each pane's
  agent's subtree summed, each tab and the Mac — a cell's highest and
  lowest CPU and its last footprint, 8 bytes, all ones where nothing was
  read, so a gap is drawn as a gap; every strip's cells one flat buffer
  written in place, so a tick copies it once (the last snapshot still holds
  the old one), never an array a key. For at most 50 keys, picked once a
  merge (`detailKeys`: the selection, the Mac, the agents, then the
  busiest tabs — a key the merge feeds never pushes out another it feeds),
  every sample for 15 minutes with breaks past
  `ProcessUsage.maximumInterval`, and the minutes folded for an hour.
  Times are the continuous clock (`ActivitySnapshot.historyTime`,
  `CLOCK_MONOTONIC_RAW`, which runs while the Mac sleeps — a sleep is a
  gap, never minutes moved up to now; a fake kernel's `sleep` drives it),
  the rates still uptime's; `ActivitySnapshot.date(of:)` turns them into
  the wall clock's. What is fed is what a level read: the visible windows'
  tabs on every light tick, everything only while the page shows. A
  process's history goes 15 minutes after it ends, a tab's when nothing fed
  it for as long; both copies alive at once stay under 4 MB as `heldBytes`
  counts them — ended strips first, then the quietest, then the details.
  The rows draw their strip with `KubeHeatStripView.draw` (CPU, 15 min, on
  by default); the detail and the meters draw `Charts/`' `TimeChartView`
  (`ActivityHistoryCharts`, `activity.chart.<subject>.<measure>`, Copy
  Values as CSV in their menu). The selection's charts and the summary Ask
  an Agent sends (`ActivityDetailHistory`: CPU over 15 minutes and the
  hour, least, mean and most, the footprint's trend, an agent's subtree's
  too) are made off the main thread with the rows (`Options.historyOf`),
  or on their own queue for a row just selected, from its strip's cells
  until its own samples come. The same ticks give the Energy, Idle
  Wake-ups, Disk Read and Write columns — the meters' Energy, the user's
  processes' summed, shown while the Energy column is — and Preventing
  Sleep from `IOPMCopyAssertionsByProcess` at the full level
  (`ActivitySleepHold`, the assertions' types only). New and ended rows: a
  process absent from the rows shown last (`ActivityRows.Options.previous`)
  that started after their census (`shownAt`) is tinted for a tick, or 3 s
  when ticks are faster, whatever its age at the tick; one gone since is
  shown once more, dimmed, "ended" — never counted (a group's header, an
  agent's counts, Left Behind's and a bulk Stop's), never in Listening, the
  detail or its verbs but Copy and Copy PID. Chips (`ActivityChips`, pure):
  a process of the user's that held a core (every cell's lowest 90% or more
  for 5 minutes), an agent burning 50% or more for 5 minutes while its tab
  waits — counted from the later of the two (`ActivityTabFacts.waitingSince`,
  `TabActivity.waitingSince`, the agent's own waiting mark) —, and a moved
  server (`ActivityMovedServers`: asked for P and listens on P+1…P+10, or
  the later of two checkouts of one repository running the same server).
- **The switcher** (⌃⌘A, `ActivitySwitcher`): the palette on the
  listening ports, by number, then the ten busiest processes. It holds
  the full level every second while the palette shows it, page or no
  page, and stocks its rows until a read has rates, then keeps them as
  ranked and lets the full level go — the palette re-ranks on a reorder,
  which would move the selection. It follows the palette's scope: held on Activity's tab,
  reached by ⌃⌘A or ⇥, let go on any other; with Activity off ⌘K has no
  such tab. ↩ shows the row on the page; ⌥↩ opens a port where
  Settings ▸ Browser says, or goes to a process's tab. Activity:
  Listening (`activity.listening`, View menu, no key by default) opens
  the page on its ports. Free a Port… (`activity.freePort`, View menu, no
  key by default) opens ⌘K on its item, the port typed into its field
  (`3000`, `:3000`, `5353/udp` — `ActivityPageModel.typedPort`): the page
  on Listening at the Mac's scope, the port's row selected and its Free
  asked as `f` asks it, the holder read again as the sheet opens.

## Agents

`Agent` is a closed enum — Claude Code, Codex, opencode, pi, Gemini CLI —
and adding one is that enum: its name, command and resume, symbol, Settings
key (`agents.<agent>Arguments`), how its process is recognised, whether it
reads a clipboard image on ⌃V (`ImagePaste`; not opencode, unestablished),
and its launch's handoffs (`AgentLaunch`). The menus (File, the arrow by +,
Overgit's worktree menu), ⌘K, New Task's picker and Settings list
`Agent.allCases`. An agent starts by typing its command into a fresh login
shell (`initial_input`), so quitting it leaves a shell. Restore types
`resumeCommand`, each CLI's own: `claude --continue`, `codex resume --last`,
`opencode --continue`, `pi --continue` (the directory's newest session),
`gemini --resume latest` (sessions are per project).

**Recognised** (`Agent.of(processName:)`, `Agent.of(arguments:)`, pure) by
process name — `claude`, `codex` (its npm wrapper execs the native binary),
`opencode` (a compiled Bun binary, no child), `pi` (it sets
`process.title`) — or by argv: the first word's base name, or under `node`
the script past the interpreter's flags. Gemini CLI is `node
/opt/homebrew/bin/gemini`, and relaunches itself as `node
--max-old-space-size=… …/@google/gemini-cli/bundle/gemini.js`; both are it.

**The bridge, per agent** (`AgentLaunch`, pure; Browser has the server).
Each the way the CLI takes a server for one launch, nothing written into
its configuration, the pane's token only in the pane's environment, by
name: a pane has `OVERTERM_MCP_CONFIG` (its Claude file),
`OVERTERM_MCP_TOKEN` and `OVERTERM_MCP_URL` (its own path).
- Claude Code: `--mcp-config "$OVERTERM_MCP_CONFIG"`.
- Codex: `-c "mcp_servers.overterm-browser.url=\"$OVERTERM_MCP_URL\""
  -c 'mcp_servers.overterm-browser.bearer_token_env_var="OVERTERM_MCP_TOKEN"'`
  — a `-c` overrides that key path only (`config_override.rs`), and
  `bearer_token_env_var` names the variable Codex sends as the bearer.
- opencode: `OPENCODE_CONFIG_CONTENT='{"mcp":{"overterm-browser":{"type":
  "remote","url":"{env:OVERTERM_MCP_URL}","headers":{"Authorization":
  "Bearer {env:OVERTERM_MCP_TOKEN}"}}}}'` — inline config merged last over
  the user's ("settings that do not conflict are preserved"), `{env:…}`
  substituted. One text for every pane; a user's own
  `OPENCODE_CONFIG_CONTENT` is replaced for that launch.
- Gemini CLI: `GEMINI_CLI_SYSTEM_DEFAULTS_PATH=<Overterm's file>` — the
  lowest settings layer, its `mcpServers` shallow-merged with the user's;
  the server an `httpUrl` of `${OVERTERM_MCP_URL}` and a header `Bearer
  ${OVERTERM_MCP_TOKEN}` (Gemini expands `$VAR`/`${VAR}` in every layer).
  Not where a real system defaults file is installed, or the variable is
  already set: that would be replaced. `mcp.allowed` or
  `--allowed-mcp-server-names` in the user's own settings can still leave
  it out.
- pi: none — no MCP, by design (its README).
The files of Overterm's an agent's launch names (`AgentLaunchFiles`, the
support folder's `agents/`, 0600): Gemini's two defaults files, pi's
extension, Gemini's Terraform policy — the same text for every pane, no
token and no URL (those are the pane's variables), so nothing a pane owns
is left behind when it closes; the pane's Claude file goes with the pane
as before.

**An agent started by hand** (MCP-U5, `AgentBridgeHint`, pure): `claude`
typed into a plain tab gets none of this. At each light tick
(`notePaneAgents`) the pane's agent is checked — Claude by `--mcp-config`
in its argv, Codex by its `mcp_servers.overterm-browser.` override,
opencode and Gemini CLI (their bridge is a variable the census doesn't
read) by whether the tab is one Overterm started for that agent, pi never —
and only while the bridge serves. One without it is said
in the pane's header ("Claude has no Overterm tools", `PaneBlocks.bridgeHint`)
with Copy: the line a new agent tab would type in that folder
(`agentCommand` — the arguments, the bridge, Terraform's guard), and a word
on what to do with it. Dismissed for that run (by its identity) only.
Overterm never restarts the agent: that would end its session and type
into the pane.

**Kept awake during a turn** (ERA-N7, `AgentTurnAwake`): while any tab's
agent works — its progress (OSC 9;4, `TabActivity.isWorking`) in a tab
with an agent (`askableAgent`), not marked waiting — Overterm holds one
`PreventUserIdleSystemSleep` assertion (`IOPMAssertionCreateWithName`), so
the Mac doesn't idle-sleep mid-turn; the display may still sleep. Each
window reports its count at `updateAttentionBadge` — every terminal event
and tab close — and forgets it at `windowWillClose`; the last turn ending,
waiting on you, or its tab closing gives it back, and quit releases it.
`agents.keepAwake` (on by default) switches it off at once. Activity's
Preventing Sleep column shows it on Overterm's own row
(`ActivitySleepHold`); `pmset -g assertions` names it.

**Saying when they wait.** Claude Code needs no configuration for tab
flags: with `TERM_PROGRAM=ghostty` its default notification channel is
OSC 777 and its progress bar (OSC 9;4) is on by default (checked against
2.1.280). Codex sends OSC 9 on an approval and at a turn's end by default
(`tui.notifications`, its auto method picks OSC 9 for Ghostty), while the
terminal isn't focused. Gemini CLI's are off by default
(`general.enableNotifications`): its defaults file above turns them on, as
OSC 777. pi has none: `-e <Overterm's extension>` (pi's own `notify.ts`
example, its OSC 777 branch) says "Ready for input" at `agent_end`.
opencode's are off by default and live in its TUI config
(`OPENCODE_TUI_CONFIG`, whose merge wasn't established): left alone.
For any of them that sends nothing — opencode, an agent typed in a shell —
the screen check (`AgentScreenCheck`, below).

**The screen check** (`AgentScreenCheck`, pure;
`TerminalWindowController+AgentScreen`). Every 3 s a window looks at the
panes of its tabs that aren't in front of you, where something runs (an
agent tab, or the ledger's running command), that haven't sent a
notification or progress since their last command began. Which agent is
in a pane's foreground group is a lookup in the census off the main
thread (`foregroundAgent(in:snapshot:)`: the pane's slice, the terminal's
foreground group as the table read it — no walk of its own), at most
every 10 s a pane; only a pane with an agent has its screen read —
the viewport's text, on the main thread (a `ghostty_surface_read_text`,
under a millisecond for a screenful) — and parsed off it. A question
there — an approval in numbers (`AgentPrompt.isApproval`: a question, one
choice marked, one that says no — never an answer's numbered list), or
opencode's `△ Permission required` dialog with its Allow once / Reject —
marks the tab waiting with its words (`TabActivity.agentAsked`), and
notifies as an agent's notification would; gone from the screen, the
mark goes (`agentAnswered`), unless something else marked the tab since.
A tab in front of you is read only while such a question stands, to see
it go. The cost, then: nothing for a tab you look at or one at its
prompt; for a background agent that signals, one lookup at its start; for
one that doesn't, a lookup every 10 s and a screen read every 3 s.

**A quiet agent** (`AgentQuiet`, pure; `TerminalWindowController+AgentQuiet`,
AGT-N8). Each screen-check round also asks of every tab not in front of
you whether its agent has gone quiet: it says it works — its progress
(`TabActivity.isWorking`, since `workingSince`) or, for one that sends no
signal, "esc to interrupt"/"esc to cancel" on the screen the check read
anyway — yet nothing new came for `notifications.quietMinutes` (10 by
default, 0 never): no new lines in any pane (`PaneBlocks.linesChangedAt`,
the scrollbar's total; never a title, which an agent may animate), no
change in that screen's letters (`AgentQuiet.digest`: a ticking timer or a
spinner is no change), and no write to Claude Code's newest transcript or
Codex's rollout of the folder (a stat, at most every 10 s a tab, off the
main thread). A tab waiting for you that long is quiet too. `Tab.quiet`
puts a moon in the tab's corner, its tooltip saying how long; no screen is
read for it that the check wouldn't read, and nothing else is. Told only
with `notifications.quiet` on (off by default), once a spell, as any
notice is (`GroupFocus` may hold it).

**Their questions** (`AgentPrompt`): Claude Code's `❯ 1. Yes`, Codex's
`› 1. Yes, proceed (y)` with the command between the question and the
choices (the question is the nearest line above ending in "?"), Gemini
CLI's `● 1. Allow once` inside its round box (`│ … │` taken off), whose
list takes the digit with no Return (`Choice.confirmsOnKey`: a Return
would reach its prompt). opencode's dialog has no numbers: the Inbox says
it and offers no answer. pi asks nothing.

**Terraform's guard** (`TerraformAgentGuard.launch(for:)`): Claude Code's
`--disallowedTools`; opencode's `OPENCODE_PERMISSION` (its `bash` rules,
merged after the user's; the last match wins); Gemini CLI's
`--admin-policy <Overterm's policy file>` — admin tier, the user's own
policies kept (`--policy` would replace them), not where an
administrator's policies are installed (Gemini then ignores it: said).
Codex and pi: not guarded, said on the pane.

What each was checked against: Claude Code 2.1, Codex at
openai/codex `c08843a` (its docs and source; not installed here),
opencode 1.18.31 (its `--help` and the strings of its binary), pi 0.73.1
(its npm package's README, docs and dist), Gemini CLI 0.40.1 (`--help` and
its installed bundle). None was run: a session reaches its model provider.

Settings ▸ Agents shows all of it side by side (AGT-N7, `AgentCapabilities`,
pure but for its hook): a row an agent, made from the launch code rather
than written out — the line `AgentLaunch` types with Settings' arguments;
the bridge as what a launch adds when it serves against one that doesn't
(the variable or the flag named; Gemini's held where a real system
defaults file is installed); waiting as the switch a launch turns on (pi's
`-e`, Gemini's defaults file), else the agent's own OSC, else the screen
read; the Inbox's buttons for the agents whose questions `AgentPrompt`
reads (Claude Code, Codex, Gemini CLI), a typed reply for the rest; and
Terraform's guard from `TerraformAgentGuard.support` — the guard's own
`launch` decision, set as a hook by `TerraformFeature` (guarded: opencode,
Gemini CLI; unverified: Claude Code, its rules checked against its
splitter, not run; not possible: Codex, pi, Gemini under an
administrator's policies). The installed CLI's version is left out: no
version is kept in the code, and asking each CLI would run it.

**Mass process kills denied at launch** (ACT-N3, D-13; `AgentKillGuard`,
pure). One worktree's agent freeing "its" port with `pkill node` kills
every worktree's server. With `agents.killGuard` (on by default, held when
edited outside the page) `agentCommand` — new, resumed, restored and
saved-layout agents alike — adds deny rules for `pkill` and `killall`
whatever their arguments, `kill` of a group or of everything (`kill -9 -1`,
`kill -TERM -4242`, `kill -- -4242`, `kill 0`), and `kill` of what a
command or a pipe found (`kill -9 $(lsof -ti :3000)`, a backquoted one,
`… | xargs kill`); `kill <pid>` stays, the pid Activity's `proc_mine` and
`port_holder` name. Terraform's guard and this one are one set of rules
(`AgentDenials`): Claude Code's in one `--disallowedTools` word, last (it
takes every word after it); opencode's in one `OPENCODE_PERMISSION`;
Gemini's in one `--admin-policy` file named by the guards in it
(`gemini-terraform-kill-deny.toml`). Codex and pi have no per-command deny:
`.notGuarded`, their pane's header says "kills not guarded"
(`KillsNotGuardedLabel`); Settings ▸ Agents' table has a row for it.
The spike, read in Claude Code 2.1.322's bundled code (not run: a session
reaches its model provider): a rule with `*` is an anchored regex, `*` any
run, blanks collapsed; `X:*` matches `X`, `X …` and `xargs X …`; a deny
rule is tried against the whole command and each command of a pipe or
chain, with redirections, leading assignments, the wrappers it knows
(`sudo`, `env`, `nohup`, `timeout`, `nice`, `exec`, `command`…) and a
path's directory taken off first — so `sudo pkill -f x`, `/usr/bin/pkill`
and `cd a && pkill x` meet the prefix rules. `denies` is the tests' model
of that, not Claude Code's code; whether the rules hold under
`--dangerously-skip-permissions` is its documentation's word. A seat belt:
a script, `bash -c`, `make` or a typed-out list of pids get around it.

Agent policy profiles (ERA-N6, `Sources/Overterm/Tabs/AgentPolicy.swift`,
pure) are named deny sets on the same path: `productionClusterWrites`
(kubectl's writes — `apply`, `delete`, `scale`, `rollout restart`, `exec`,
`cp`… — and helm's `install`, `upgrade`, `uninstall`, `rollback`), `forcePush`
(`--force`, `-f`, `--force-with-lease`, a `+refspec`), `pullRequestMerge`
(`gh pr merge`, the API's merge endpoint and `mergePullRequest`) and
`dockerPrune` (`system`, `volume`, `image`). Each is an `agents.deny…`
toggle, on by default and held when edited outside the page;
`AgentPolicy.applicable` keeps the production cluster's only where the
agent's kubectl reaches one — `KubePaneWarning.reachesProduction`: the
tab's pin (New Task's, a restored or saved-layout pane's), else with
Kubernetes on the plain kubectl's files' current context
(`KubeAmbientContexts`), classed as the page classes it; files not read yet
count as production (the safe side, as Terraform's guard) and are read for
the next launch, and New Task waits for them (`readOnce`). `agentCommand`
adds `AgentPolicy.denials` to the same `AgentDenials` — the Gemini file is
then `gemini-terraform-kill-policy-deny.toml` — and returns the
`AgentPolicy.Launch` the pane keeps (`TerminalView.policyGuard`). Codex and
pi are `.notGuarded`: one chip with the kill guard's
(`KillsNotGuardedLabel.said`: "kills not guarded", or "not guarded" once a
profile is involved), its help naming what isn't blocked. Settings ▸
Agents' table says each agent's support in words with the seat belt
sentence (`AgentPolicy.support`). A `--context` naming production from a
pane whose kubectl reaches another is not caught, nor a script, `bash -c`
or `make`.

The permission mode is picked, not typed: `Agent.permissionModes`
(Claude Code's `--permission-mode acceptEdits`/`plan`, Codex's
`--sandbox read-only`, `--ask-for-approval untrusted`, `--full-auto`,
Gemini CLI's `--approval-mode auto_edit`, each agent's own default first and
adding nothing), `agents.<agent>PermissionMode` (a choice, held), and New
Task's Permissions picker for one task (`NewTaskRequest.permissionMode`,
over Settings'). No mode that skips every permission is offered, and a
value not offered is the default (`AgentPermissionMode.skipping`, the
tests). Its flags go before Settings' arguments (`Settings.launchArguments`);
opencode and pi have none to pick, said beside the field.

**The agent's own sandbox** (stage 1 of docs/design/sandbox/macos-analysis.md,
Claude Code's and Codex's halves; `Sources/Overterm/Tabs/AgentSandbox.swift`, pure but
for the checkout's few file reads). A task has one Isolation choice
(`AgentIsolation`, Decision Y15: none or the agent's own sandbox; the Linux
container joins it later), off unless New Task picks it (Y2). For Claude
Code, `sandboxedLaunch` reads the checkout's `AgentSandbox.Profile` — the
main repository's `.git/info` (a linked worktree's `.git` file, its
gitdir's `commondir`; no git run), whether it is a macOS project
(`Package.swift`, an `.xcodeproj` or `.xcworkspace`), and
`agents.sandboxLoopback` (held when edited outside) — and
`AgentLaunchFiles.facts` writes one `--settings` file in the hooks file's
place: the hooks' settings with a `sandbox` block beside them —
`enabled`, `filesystem.denyWrite` of `.git/info` (Claude already refuses
`config` and `hooks`, Spike H1; Y4) and `network.allowLocalBinding` (Y6).
It is named by its content's hash (`claude-sandbox-<hash>.json`, 0600, in
`AppEnvironment.supportDirectory`'s `agents/`), so two checkouts' never
replace each other; a file that can't be written goes inline, never
unsandboxed. `allowUnsandboxedCommands` is left out: the retry outside is
asked through Claude's permissions (Y11), and a stricter setting of the
user's stays theirs. `agentCommand` returns the `AgentSandbox.Launch` the
pane keeps (`TerminalView.sandbox`): its header's `SandboxLabel` ("sandbox
· loopback open · builds outside", the rest in its help — Y12's builds
and tests run outside, asked, for a macOS project), and the census's
`AgentResume.isolation`, so a restored pane resumes sandboxed. Whether an
agent takes a sandbox is read from `AgentLaunch.make` itself
(`AgentSandbox.added`): New Task offers the picker only then, saying why
not otherwise, and Settings ▸ Agents' Isolation row is made the same way
(Y13). For Codex the same profile, read further — the shared git folder
and, in a linked worktree, its own gitdir (`gitDirectories`) — becomes a
permission profile of Overterm's in four `-c` overrides after the
bridge's, nothing written (`AgentSandbox.codexOverrides`, pure; Section
11's D shape, checked with Codex 0.174.0): `permissions.overterm.extends=
":workspace"`, its `filesystem` granting the shared `.git` and the
gitdir `write` and their `config`, `hooks`, `info` `read`
(`codexFilesystem`; in the main checkout its `.git` is the gitdir, granted
once with the same three read; outside a repository plain `:workspace`),
`network.enabled` and `default_permissions="overterm"`. The paths are
TOML basic strings (`tomlString`: `"`, `\` and control characters
escaped) inside one single-quoted shell word each. Codex's network is all
or nothing without its experimental managed proxy (Y5), so
`agents.sandboxLoopback` turns its whole network on or off and its chip
says "network open"/"network closed", never "loopback". `TMPDIR` stays in
the pane (Codex's builds need it, H4). Arguments that pick Codex's sandbox
themselves — `-s`/`--sandbox`, `--full-auto`, `--yolo`,
`--dangerously-bypass-approvals-and-sandbox`, a `-c` of `sandbox_mode`,
`sandbox_workspace_write`, `default_permissions` or `permissions.*`, in
the permission mode, Settings ▸ Agents' arguments or the task's
(`codexOwnSandbox`) — make the launch `.conflicting(flag)`: Overterm's
profile isn't added (which would win was never checked), the chip says "no
sandbox · <flag>", New Task says it in red under the picker and Settings ▸
Agents' row says it for Settings' own arguments; a restore still asks for
the sandbox. Gemini
CLI is stage 3; opencode and pi have none (Y3). Scenario: `agents`'
`sandboxChecks`.

**Stage 2, the denies** (the same `Profile` for both launches). Y8's
fixed list (`credentialPaths`: `~/.ssh`, `~/.aws`, `~/.kube`, `gh`'s and
gcloud's folders, `~/.azure`, Docker's `config.json`, `.netrc`,
`.git-credentials`, `~/Library/Keychains`), those that exist, is denied
reading; the repository's other linked worktrees (`otherWorktrees`: the
shared folder's `worktrees/*/gitdir` files, the pane's own and pruned ones
left out — from the main checkout, every one under it) are denied reading
and writing. The main checkout is never among them: the shared `.git` is
in it, and its files are outside the writable roots anyway. Claude Code:
`filesystem.denyRead`, `denyWrite` beside `.git/info`. Codex: `deny`
entries after the git grants in the profile's `filesystem` [code; not run
with a model]. The bridge's token is kept out of the commands' environment
(Y7, as Spike H6 settled it, `strippedVariables`): Claude's
`credentials.envVars` `deny` (its MCP client and hooks still authenticate,
[run]), Codex's `-c shell_environment_policy.filters.OVERTERM_MCP_TOKEN=
"exclude"` (`codexTokenFilter`; its MCP client reads the variable from its
own process, [code]) — a first layer, not a wall: H6 read the token back
out of the agent's environment. What failed because of the sandbox: the
sandbox file adds a `PostToolUse` hook for Bash (only where hooks are on;
an unsandboxed launch never posts results), `AgentHooks.parse` reads a
result whose output says "Operation not permitted" or holds Claude's
`<sandbox_violations>` block (`refusalLine`, masked) as `.refused`, and
`receiveAgentHook` keeps it on the pane's `PaneBlocks.sandboxRefusal`
(`AgentSandbox.Refusal`, counted, cleared when the agent goes): the
header's `SandboxRefusalLabel` ("refused · <command>", the line and the
way out in its help). Codex tells nothing back while it runs. Try with
several agents takes New Task's Isolation for every sibling (an agent
without a sandbox says so on its pane), and a saved layout keeps each agent
pane's (`SavedLayout.Leaf.isolation`), its profile made anew for the
checkout it opens in; a layout New Task opens takes the task's too.

**The agent's Linux container** (the container stage's first code; the
design is the container analysis, Sections 5–6 and 12, and
docs/design/sandbox/container-spikes.md; Linux projects only, Y15's
other half). New Task offers it (`AgentIsolation.container`); "As a task"
below says how.
`AgentContainerSpec` (`Sources/OvertermDocker/`, pure) makes, from a
worktree's `Checkout` (`--show-toplevel`, `--git-dir`, `--git-common-dir`
and what is there, read by `AgentContainers.checkout(of:)`), the container's
name, image and task, the `docker create` request (`createBody`) and its
Copy as `docker run` line (`line`, quoted for zsh). Every mount is at its
host path: the worktree and the common git folder writable; over them,
read-only, `config`, `hooks/`, `info/`, the other worktrees' git folders
and the submodules', and the linked worktree's own `.git` file,
`commondir`, `gitdir` and `config.worktree` — each of which says where git
finds a config, so the agent pointing one elsewhere would be the same
escape to the host as a `core.fsmonitor` in `config`. `refusal` checks
what is never mounted (the home folder or above, `~/.ssh`, `~/.aws`,
`~/.kube`, gh's, Docker's, `.claude`, `.codex`, the Docker socket) and
that the environment is its closed set (`environmentNames`: `HOME`, the
terminal's three, git's identity — no token, no key, no agent socket). The
container runs as `--user 1000:1000`, `--init`, `sleep infinity`, every
capability dropped, `no-new-privileges`, within `Limits` (half the VM, at
most 4 GiB and 4 CPUs, 2,048 pids), on the network its task chose
(`AgentContainerNetwork`, "The network" below): open is Docker's default
network with its ports published on 127.0.0.1 at creation; a policy puts it
on an internal network of its own behind an egress. A pane's exec gets
`execEnvironment(paneTag:bridge:)` — `TERM_PROGRAM=ghostty`, its own MCP
config in the container's read-only `mcp/` folder and `OVERTERM_MCP_URL`
(Codex's), the token by name only — and reaches the bridge at `bridgeURL`
(`host.docker.internal` when open, spike 1; the egress's forward behind a
policy).
`AgentContainers` makes one (Docker Desktop only, `engineRefusal`; the
empty `hooks/`, `info/` and `config.worktree` made first so the agent
can't make them; links refused), starts, stops and removes it through
`DockerEngine.create(agentContainer:)` and its siblings, and keeps
`AgentContainerStore` (`agent-containers/containers.json` in the support
folder, 0600). The records fill `ContainerWorktrees`
(`Sources/Overterm/Git/`, at launch by `DockerFeature.install` and as one
is made or removed): `Git.runBlocking` puts its `options` —
`core.checkStat=minimal`, `core.trustctime=false` (VirtioFS's two inodes
made each side rewrite the whole index after the other's),
`core.fsmonitor=false`, `core.hooksPath=/dev/null` — before every git run
in such a worktree, by real path and whole components. The image is
`Resources/agent-container` (`Dockerfile`, `gitconfig` with the same two
and `repack.updateServerInfo=false`, `branch.autoSetupMerge=false`), copied
into the bundle, built on the user's Mac, never by a test. Tests:
`AgentContainerTests`; the `docker` scenario's `agentContainerChecks`
against `FakeDockerEngine`.

**As a task.** `AgentContainerOffer` (pure) says whether New Task's
Isolation lists the container: Claude Code and Codex (the image holds no
other agent), not in a macOS project (`AgentSandbox.isMacOSProject` — the host
sandbox is offered there), and only where Docker Desktop answers
(`AgentContainers.offer`: `/info`, then the image looked for in the Engine
API's image list). Off by default, never offered to try-with. Build Image…
hands `AgentContainers.buildCommand` (`docker build -t overterm/agent:3` of
the bundled context, its base image pinned by digest) to Docker's command
path — a visible tab, recorded in a scenario, never run by a test.
`createTask` makes the worktree first, then asks for the image
(`AgentContainerNotOpened(imageMissing:)` — the worktree stays, the sheet
closes, an alert offers the build; Open in Container on the worktree's row
does the rest later), then `AgentContainers.make` and start, then the tab
(`TerminalWindowController+AgentContainer`).

The pane is this Mac's shell with one line typed into it:
`AgentContainerSpec.execLine` — `docker exec -it -w <worktree> -e … <name>
bash -lc '<the agent's launch>; bash -l; true' && exit`, quoted for zsh,
`DOCKER_HOST` in front for an engine that isn't the default. The pane's
tag is the host shell's own `$OVERTERM_TAB_ID` and the bridge's token is
passed by name (`-e OVERTERM_MCP_TOKEN`), so neither value is in the line.
The exec ends 0 whenever the container was reached, so the pane closes
with the container's shell; if Docker refuses, the host shell stays with
Docker's words. An isolated run never types the line: it is kept in
`TerminalView.containerCommand`. Inside, the agent's launch is
`AgentLaunch.make` with its arguments and the bridge's config alone — no
hooks file, no host sandbox settings — and a restore's is `claude
--continue` (`codex resume --last`).

The pane's fact is `AgentSandbox.Launch.contained(AgentContainerPane)`:
its header's chip says "container · " and its network ("network: open,
this Mac's local services too", "network: internet only", "network:
allowed hosts only"), its help what is mounted, which tools the agent gets
and what the network reaches. A split of a contained
pane execs a shell into the same container (`containerSplit`). The session
keeps `AgentResume.isolation == .container`; a restore
(`reattachContainerPane`) asks the engine: the container there is started
and attached again, one that is gone leaves the host shell with a "no
container" chip and no agent started on this Mac. `AgentContainerPanes`
holds the contained panes by tag: the last one of a container closing
stops it after a grace (`installAgentContainerStop`), and a worktree's
removal — Finish Task, Archive Task, Clean Up — removes the containers
whose worktree is gone (`AgentContainers.pruneGone`, beside the
checkpoints' prune) with their records, git options and MCP folders.

MCP: each pane's config is a file in the container's own folder on the
host (`AgentContainerPanes.writeConfig`, 0600, mounted read-only at
`/home/agent/.overterm/mcp`), the bridge at `host.docker.internal`, the
token `${OVERTERM_MCP_TOKEN}`. The bridge gives a contained pane's agent
the browser's and the API client's tools only (`AgentContainerTools`:
`tools/list` filtered, any other `tools/call` refused) — Database, Docker,
Notes, Kubernetes, Terraform, Activity and git's reach what the container
keeps from it.

**While it runs.** Claude Code's identity is a named volume a repository
(`AgentContainerSpec.claudeVolumeName`: `overterm-claude-<name>-<hash of
the path>`, labelled `overterm.agent-identity`), mounted at
`/home/agent/.claude` with `CLAUDE_CONFIG_DIR` naming it, so its
`.claude.json` is in the volume too: `/login` once in a repository's first
container, kept for every task after it. Per repository, not per app: an
agent in one project never reads another's transcripts. Nothing of this
Mac's `~/.claude` or keychain is copied or read; the image (`overterm/agent:3`)
makes the folder the agent's so a new volume takes its owner. A container
made before keeps working without one, and its chip says its sign-in isn't
kept. `claude setup-token` (a token pasted into a sheet, kept in Overterm's
keychain item, passed by `docker exec -e` name only) is not built: spike 3
hasn't run, so nothing says the token works there.

Attention: the exec is a terminal, so Claude Code's OSC 777 notification and
OSC 9;4 progress reach the pane as a local agent's do (`TERM_PROGRAM=ghostty`
is in `execEnvironment`) and mark the tab through `TabActivity`; the screen
check (`AgentScreenCheck`) takes a contained pane's agent from its box when
its foreground is the `docker` that execs into it
(`AgentContainerPane.foregroundAgent(names:)`,
`TerminalWindowController.foregroundNames`), so a question with no signal
is read off the screen too. What needs the agent's hooks — the task's text
sent on its own, the turn's end — doesn't reach a container. Spike 5 (the
owner's own window) is still the real check.

Ports: the task's port block (`TaskPortReservations`) is published at
creation on 127.0.0.1 at the same numbers (`ports`, `HostPort` the port
itself), and the exec passes `PORT`, `OVERTERM_PORT_RANGE` and the named
variables by name from the pane's host shell, so `$PORT` inside is
`localhost:$PORT` here. A container made without a block publishes nothing:
removing it on Docker's page and Open in Container again makes one with the
block. While one of a window's panes is in a publishing container,
`startAgentContainerPorts` execs `cat /proc/net/tcp /proc/net/tcp6` every 5 s
(the window on screen) and `AgentContainerListening` (pure) keeps the
published ports listened on every address — one bound to the container's
own loopback can't be reached through publishing and is left out, said in
the chip's help; they become the pane's pills (`mergeAgentContainerPanePorts`,
after each light tick) and the tab's `containerPorts`, so Tab Info, the
browser column and the tab list see them.

Tab Info's processes: `docker top` of each container its panes are in
(`agentContainerTops`, `AgentContainerTop` the rows by the titles the
engine sent), every 3 s while it is open, under "In the container"; the
pids are the VM's. Suspend Tab stops the pane's host processes as before
and, once every pane in a container is suspended, `docker pause`s it
(`AgentContainerPanes.suspension`); Resume unpauses. A paused container is
unpaused before a stop, and `AgentContainers.wake` unpauses rather than
starts at Open in Container or a restore.

The launch sweep (`sweepAgentContainersAtLaunch`, outside isolated runs,
only where `agent-containers/` exists): the containers whose worktree is
gone (`pruneGone`), then `AgentContainers.leftovers` (pure) — those labelled
with this app's `overterm.owner` (its support folder, hashed, so Overterm
and Overterm Dev never sweep each other's) that no record wants. An
unlabelled one, another app's, and the identity volumes are kept.

**The network.** New Task's container option has a Network picker
(`NewTaskRequest.containerNetwork`, its first value
`agents.containerNetwork` — open by default, the owner's call), kept in the
container's record and said by its chip:

- open — Docker's default network: the internet, and this Mac's loopback
  through `host.docker.internal` (today's behaviour);
- internet only — any public host, never this Mac's local services, a
  private range, link-local or shared address;
- allowed hosts only — `agents.containerAllowedHosts` (a name, `*.name`
  any name under it, `*`), ports 80 and 443. The default list: Anthropic's
  (api.anthropic.com, claude.ai, claude.com, platform.claude.com,
  mcp-proxy.anthropic.com), OpenAI's (api.openai.com, auth.openai.com,
  chatgpt.com), the package registries (npm, Yarn, PyPI, crates.io, the Go
  proxy and sum database, RubyGems, Maven Central), GitHub's
  (github.com, api.github.com, codeload, objects, raw and release-assets
  .githubusercontent.com) and the toolchains' (nodejs.org, mise.jdx.dev,
  mise-versions.jdx.dev).

Both settings are held when edited outside the page (D-7). A policy
(spike 6): `AgentContainers.make` writes the egress's config
(`agent-containers/<name>/egress/config.json`), makes `<name>-net`
(`Internal: true`: no route out, Docker's DNS answering only its
containers), then the egress `<name>-egress` (`AgentEgressSpec`, pure:
the same image, `python3 -I egress.py`, on Docker's default bridge, joined
to `<name>-net` as `egress`; read-only root, every capability dropped,
128 MiB, half a CPU, 64 pids; the task's port block published on 127.0.0.1
and forwarded to the agent's container, which publishes nothing), then the
agent's container on `<name>-net` with `HTTP(S)_PROXY=http://egress:3128`
and `NO_PROXY=egress,localhost,…`. `egress.py`
(`Resources/agent-container`, the standard library only) is the proxy —
CONNECT and absolute `http://` URLs; the name checked against the mode,
then resolved there and only `is_global` addresses dialled, so a public
name pointing at 192.168.65.254 doesn't reach this Mac (why not tinyproxy,
which checks the name only); a refusal a 403 and one line of its log — and
the bridge's one way in: port 8765 forwarded to `host.docker.internal` at
the bridge's port of this launch, read from the config at each connection
(the bridge's token is still its check). The config is read again when it
changes: `AgentContainers.refreshEgress` writes it at a wake, a pane's
adoption and a change of the allowed hosts (`AgentContainerEgressFacts`,
`installAgentContainerEgressSettings`). `wake` starts the egress first;
`stop`, `remove` and the launch sweep take it and the network with the
agent's container (`leftovers` by `overterm.agent-egress`). A tool that
ignores `HTTPS_PROXY` has no network; plain DNS answers nothing outside.

**Codex.** The image installs Codex's CLI (`CODEX_VERSION`, the musl
release for the build's architecture, checked against its pinned SHA-256
before it is unpacked). Its home is a second volume a repository
(`codexVolumeName`, `CODEX_HOME=/home/agent/.codex`): `codex login
--device-auth` once, never this Mac's `~/.codex`. Codex's own sandbox on
Linux is bubblewrap, which needs user and mount namespaces that Docker's
default seccomp profile refuses a container with no capabilities — so the
container is its sandbox: `containerAgentLine` adds `--sandbox
danger-full-access` (`AgentContainerLaunch.added`) unless the person's
arguments chose a sandbox themselves; approvals stay with the permission
mode. The bridge is Codex's `-c mcp_servers…url="$OVERTERM_MCP_URL"`, the
URL the exec passes.

Not built: the setup-token path (spike 3 needs the owner's account). Tests:
`AgentContainerTaskTests`, `AgentContainerRuntimeTests`,
`AgentContainerNetworkTests` (the create requests per mode, the egress's,
`egress.py` decided and run on 127.0.0.1, Codex's line read back through
zsh); the `docker` scenario's `agentContainerTaskChecks`,
`agentContainerRuntimeChecks` and `agentContainerNetworkChecks`.

## Usage

What is left of each agent's quota, and what the work would have cost, in
the right pane beside Changes and Pull Request (⌥⌘U, or the gauge at the
right of the strip). Nothing is asked over the network: both agents write
their own numbers down.

| | Where it comes from |
|---|---|
| Claude's windows | `~/.claude.json` → `cachedUsageUtilization`: `five_hour`, `seven_day`, and whatever code-named allowance is live beside them (one of them is a real $250). Claude Code caches the API's answer there and refreshes it only while it runs, so `fetchedAtMs` is shown as an age. The newer `limits` array wins when it is there. These are **account-wide** — the same file's breakdown counts chat and the desktop app — which is why the pane says "Claude", not "Claude Code". |
| Codex's windows | the last `event_msg`/`token_count` in the newest `~/.codex/sessions/**/rollout-*.jsonl`: `rate_limits` with `used_percent`, `window_minutes` and `resets_at`, plus `plan_type`. Which window is which is read off the minutes — "primary" is the weekly one early in a session. |
| What it cost | the tokens in those same logs, priced by `ModelPricing` (list prices, the two cache TTLs apart, an unknown model left unpriced rather than free). |

`UsageTailScanner` reads a log **backwards** in 256 KB steps and stops at the
first line with usage older than the window — a day costs about 0.1 MB a
file, where reading forwards would cost the 643 MB those transcripts come
to. It is safe because the lines that carry usage are written in order;
other lines are not, by up to five hours, so only those may stop the walk.
A scan is kept against the file's size and modification date.

Three ways to count the same tokens twice, all of them avoided and all of
them tested: Claude repeats a reply once per content block (deduped by
`message.id`), a Task agent's tokens are in `…/<session>/subagents/*.jsonl`
and nowhere else (walked as well), and Codex's `total_token_usage` is a
running total for the session with `cached_input_tokens` *inside*
`input_tokens` (so the per-turn `last_token_usage` is what counts, cached
part taken out and charged at the cache rate).

`UsageModel` reads in two tiers: the meters whenever the app is in front
(for the strip's gauge), the walk over the logs only while the pane shows.

Where it went (AGT-N3): the same walk, kept a log at a time —
`UsageBreakdown.Entry`: its provider, its session (a transcript's name, a
subagent's under the session that started it; a rollout's id) and the
folder its agent ran in (`UsageLogHeads`: the first `"cwd":"…"` in its
first 256 KB, an absolute path only, kept by path) — and cut by
`UsageBreakdown` (pure): by worktree (a folder under the deepest of the
window's worktrees, `UsageModel.worktreeRoots`, else itself), by session,
by model, and a bar a day for 7 or 30 days (money only when every token
has a price, else tokens). No log is read twice for it, and no file is
read but the agents' own logs. Settings ▸ General ▸ Usage ▸ Notify when a
limit is nearly used (`general.usageWarnAt`, off by default): `UsageAlert`
(pure) picks the windows past it from the meters as read — never one whose
reset has passed, nor one with no reset to tell — once a window (by its
reset, `UsageModel.alerted`, app-wide), and the notice says how old the
figures are (`AttentionNotifier.notifyUsage`, under Notifications'
switch).

Spend budgets (ERA-N5): Settings ▸ General ▸ Usage ▸ Budget a day and
Budget a task (`general.usageDayBudget`, `general.usageTaskBudget`,
dollars at list prices, 0 none) and Offer to stop an agent past its task
budget (`general.usageBudgetStop`, off) — all four of the group's caps
held when edited outside the page. `UsageBudget` (pure) reads a week's
`UsageBreakdown`: today's spend against the day's cap, each session's
(its logs together, a week) against the task's; a breach once a day or a
session (`sent`), every sentence an estimate, tokens with no price named
and never counted; `concerns` says which tabs — a task's by its session
id, else its agent and folder (a subfolder's log counts), the day's by the
folders that spent today. `UsageBudgetWatch` (OvertermShell, one for the
app): while a cap is set, every two minutes, its own `UsageTailScanner`
over both agents' logs off the main thread — no network —; a breach is
posted (`notifyUsage`), its tabs marked (`TabActivity.budgetPassed`,
`.failed`) and, for a task with the offer on and its agent running
(`PaneAgent.lookup`), asked in its window (`UsageBudgetQuestion`): Stop
Agent… is Activity's `activityStop`, which reads it again and asks its own
question before anything is sent; Keep Going sends nothing. Tab Info's
session lines carry the estimate and "≈ $X of your $Y a task".

What isn't read is said (AGT-U10, `UsageReadability`, pure): a line an
agent the app starts — Claude Code's and Codex's what is read and from
where, opencode's, pi's and Gemini CLI's "usage not readable" and why.
The empty pane lists all five; with cards shown, "Not shown here" lists
the agents without one (a readable one that has written nothing yet says
so).

## Opening from Finder

`Info.plist` (`Scripts/make-app.sh`) declares folders and text/source/any
files at `LSHandlerRank` Alternate — listed under Open With, never the default
— and an `NSServices` entry, "New Overterm Tab Here" (`NSRequiredContext`
makes it on by default). `AppDelegate.application(_:open:)` and
`AppDelegate.newTabHere` (the service; `NSApp.servicesProvider = self`) both
call `TerminalWindowController.open(_:)`. `make install` runs `lsregister -f`
and `pbs -update` so Finder sees a change at once. `public.data` alone did not
get files listed; the explicit text types did.

## Onboarding

Learn as you go (docs/design/onboarding/analysis.md, D-1): nothing is shown
on a first launch only; the dead ends get a next step instead.
`Sources/Overterm/Onboarding/`:

- `FirstRun` decides a launch — `.fresh`, `.upgraded(from:)`, `.same` —
  from the last version run (`onboarding.lastRunVersion`), session.json,
  settings.json and `updates.lastCheck`. `AppDelegate` reads it right
  after `carryOverFormerDefaults()`, before the session's autosave and the
  update check write anything, and writes this version once the window
  shows. The key is in `AppEnvironment.defaults`, never settings.json (any
  agent writes that file; it is synced; Settings' search would list it).
  Nothing reads the decision yet: later stages do.
- `AgentFinder` says whether an agent's CLI is where a new tab's shell
  looks: the login shell's PATH as `ShellEnvironment.known()` has it
  (never asked, never waited for — `.unknown` until it answers, and in an
  isolated run), then Claude Code's installers' places, shared with
  `AgentUsageCommand` — a folder under Desktop, Documents, Downloads or
  iCloud Drive never looked in (`SetupProbe.isProtected`). `newAgentTab` asks before typing: missing — found
  neither on the PATH nor in a known place — is a sheet with Open the Tab
  Anyway, never a refusal, since an alias or a shell function is invisible
  to the lookup; New Task's picker marks it and starts on Shell only. Found
  only off the PATH (Claude Code's local install, reached by an alias) is
  neither warned about nor fallen back from: the picker notes "not on
  PATH", the Setup page says where. Check Again asks the login shell again
  even when it answered (`ShellEnvironment.login(askingAgain:)`), so an
  agent installed since is seen without a relaunch. No CLI is run.

File ▸ Open Folder… (`file.openFolder`, no key by default — D-10) and its
⌘K row pick a folder in `NSOpenPanel` and hand it to `open(_:)`
(`TerminalWindowController+Start`); New Task's alert outside a repository
offers it. Overterm never runs `git init`. Help holds Keyboard Shortcuts
(`help.shortcuts`), Keys Here and a plain, id-less mirror of View Latest
Changelog, so no id or key is on two menus; `NSApp.helpMenu` brings
macOS's menu search.

The empty states teach (7.5, `EmptyStates`): a sentence, one action, the
key bound now. Overgit outside a repository, and Kubernetes' and
Terraform's panels with no checkout or outside a repository's top folder
(`canBind` false, `.notGit`), offer `OpenFolderButton` (through
`WorktreeActions.openFolder`, `KubernetesPanelView`'s `openFolder`,
`TerraformPanelActions.openFolder`); Files rooted at the home folder shows
`HomeFolderStrip` when the window's `DiffModel` — already read for the
badge — said that folder is no repository (`EmptyStates.showsHomeStrip`,
pure; `EmptyStates.home`, a scenario's scratch home in `homeOverride`). No
empty state runs a tool to decide what it says. Every key such a state,
the Inbox's header, a rail tooltip or a ⌘K row shows is read from
`Keybindings` (`KeyHint`, `KeyHints`): a ⌘K row names its command
(`PaletteItem.command`) and `PaletteCommands.withLiveKeys` appends that
command's key as bound now, so no row writes one into its words. So does
every tooltip and line that names a rebindable command's key — the strip's
New Tab, close ×s, browser and simulator switches, ± badge, "need you" chip
and usage chip; the Changes, Pull Request and commit panes' close; the pane
header's buttons and Rerun; Tab Info, the agent cards, the port pill; the
selection bar; the group bars; the panels' and pages' "Pick … in the …
panel" lines; the lists' `?` foot (`ResourceKeys.listNote`, Edit ▸ Copy's
key) —, each view observing `Keybindings.shared` so a rebinding shows at
once. The editor's AppKit header (`EditorHeaderView`, below Overterm) asks
`EditorHeaderView.boundKey`, set by `EditorViewController`, and redraws its
tooltips on `Keybindings.changes`. Settings' help texts name a command, never
its key. `KeysInTextTests` scans `Sources` (not the scenarios) for a string
literal with a modifier and a letter: only keys that are no command's — ⌃C
and ⌃Z typed into a terminal, Activity's ⌥o and ⌥r, the plan pane's ⇧A, the
browser column's Safari keys, the Kubernetes page's own ⌘R on GitOps — are
allowed, each with why.

The Start card (7.3, 7.10) is the one thing a fresh install shows by
itself (D-2): at the foot of the sidebar's panel column — the last child of
`SidebarView`'s column, under whichever panel shows, never a rail icon or a
`SidebarPanel` — what the app is in one sentence and five steps that tick
themselves. Hidden with the sidebar — its second step asks the login
shell only while the column is open (`SidebarModel.columnOpen`), and a
shell that didn't answer is said, with Check Again, A shell only and Check
Setup —; past 40% of the column's height it scrolls inside itself; nothing
is added to the window or a split. Its foot is Check Setup · Turn Off Tips.

- `StartState` (pure) holds every rule: the steps done and when
  (`onboarding.steps`, D-12), the card open, collapsed or closed
  (`onboarding.card`), `general.tips` (D-11, a `SettingsSchema` entry: off,
  neither the card nor a tip shows). `applying(event, now:)` marks a step
  the first time its event comes, in any order; `launched(_:)` opens the
  card on `.fresh`, collapses an open one on later launches, and offers
  none after an update.
- `Start` is the app's one learner: the state kept in
  `AppEnvironment.defaults` — never settings.json — and `note(_:)`, a
  one-line call where the work is done (`WorktreeModel.refresh` for a
  checkout, `createTask`, an agent's tab made, the Inbox opened while a tab
  needs you, a waiting tab selected — `markSelectedSeen` —, the changes pane
  on screen — `updateRightPaneVisibility`). A step already done publishes
  nothing. Inert in an isolated run unless the scenario is `onboarding`
  (`Start.isActive`), so no other scenario or picture looks like a first
  launch.
- `StartText` (pure) makes every sentence and button from the state, the
  window's facts and the keys bound now, passed in as a map; an unbound
  command is said by its name. `StartCardView` draws it, observing `Start`,
  the window's theme and `Keybindings` — never all of `Settings.shared`.
- `SetupCheck` (pure: `SetupFacts` → `SetupRow`s) has the Setup page's
  core rows — the shell, git, the GitHub CLI, one per agent
  (`Agent.allCases`), notifications, the bridge —, each with what was
  found, where Overterm looked and its action: a command to copy or type
  into a new tab, an agent's own install page (one table, `installPage`,
  never a fixed command), a Settings page, Allow…. The second step shows
  git's and gh's when they are wrong (`StartText.problems`). `SetupProbe`
  fills the facts off the main thread with the features' own finders:
  `ShellEnvironment.login()`'s PATH, `AgentFinder`, the existence of
  `~/.claude/projects` and `~/.codex/sessions` ("used here before"), of
  Command Line Tools or Xcode, of Gemini CLI's system defaults (as the
  launch tests it), and `GitHub.executable`; for the page also
  notifications as macOS says now and the bridge as Settings has it. It
  runs no tool — no agent's CLI, no `git`, no `gh` — but may start the
  login shell once for its PATH (`ShellEnvironment.login()`, which runs
  the person's rc files); it skips PATH folders under Desktop, Documents,
  Downloads and iCloud Drive (`SetupProbe.isProtected`), and writes
  nothing; a scenario sets `SetupProbe.override`.
- The Setup page (7.7) is a `WorkspacePage` (`WorkspaceOverlay.setup`)
  opened only by the person: Help ▸ Check Setup… (`help.setup`, no key),
  its ⌘K row, the card's Check Setup and the "isn't on your PATH"
  warning's. `SetupPageModel` reads while it shows (`visibilityChanged`)
  and on Check Again, and drops what it read when it goes. `SetupView`
  says what runs by itself (`general.usageAsk`, its switch, D-7) and the
  person's step times from `onboarding.steps` and
  `onboarding.firstLaunch`, kept on this Mac only (D-12). Its presses go
  through `performSetupAction`: Put in a New Tab types the command with
  `newTab(in:typing:)` and presses no Return. Its host
  (`SetupHostingView`) takes the keyboard when shown; Esc hides the page
  and gives it back to the selected terminal.
- "Tools the panels use" is folded until opened, and read then only for
  the panels that are on (`SetupPanelProbe`, in the shell, above the
  features whose finders it calls): `DockerCLI.locate` and `hasPlugin`,
  the engine `DockerEndpoint.current()` names and its socket's existence
  (never a ping), `KubectlLocator` and `KubeHelmLocator`, the contexts
  the Kubernetes page read this launch — else the kubeconfig files'
  existence; `reloadContexts()` is never called —, their credential
  plugins by `KubeProxyPlanner.isInstalled`, `terraform.path` or
  `TerraformCLI.binary()` (never `binary(forRoot:)`'s `mise which`),
  `ServerDiscovery` without xcrun, Xcode's and CoreSimulator's existence,
  the Ghostty config's; gcloud for Kubernetes or Database
  (`BigQueryDriver.gcloudCandidates`, and `gke-gcloud-auth-plugin` on the
  login shell's PATH as a GKE context's proxy looks) and protoc for the
  API client (`GRPCProtoc.locate(environment:)`, as gRPC looks). Every
  finder's `isExecutable` passes over Desktop, Documents, Downloads and
  iCloud Drive (`SetupProbe.isProtected`), as `AgentFinder` and
  `SetupProbe` do, but for a path the person set in a setting —
  `kubernetes.kubectlPath`, `kubernetes.helmPath`, `terraform.path`
  (`SetupPanelProbe.chosenPaths`) —, looked at wherever it is. The
  credential plugins' row is never silent: before the Kubernetes page has
  read the contexts it says "Open Kubernetes once to check its contexts'
  plugins". A panel a fresh install hid is a row of its own, in the card's
  words (`SetupCheck.hiddenAtInstallDetail`). Its words are
  `SetupCheck.panelRows`' (pure), the features' own where they have them.
  An isolated run looks at none of them (`SetupProbe.panelsOverride`
  stands in).

`AppDelegate` hands the launch to the window after `showWindow`
(`beginStart`), never in an isolated run. Every press on the card goes
through `TerminalWindowController.performStartAction`: a step's button
runs its menu item's action — the opening half where the item toggles —
and a click that left the keyboard on a control in the card hands it back
to the selected terminal (a key press, Full Keyboard Access, leaves it).
Help ▸ Getting Started (`help.gettingStarted`, no key) and its ⌘K row show
the sidebar, open the card whatever the flags say, and give the sidebar
the keyboard — the one way in that moves it, and the person asked. Done's
ticks are the optional panels' own switches (`SidebarPanel.toggleKey`,
DISC-N4), every optional panel listed; a tick never changes for the person.

A fresh install sets two things once (`FreshInstall`, pure — the owner
reversed D-8 —; `FreshInstallSetup`, in the shell for the features'
finders), only on `.fresh`, each never over a setting the person has in
settings.json and remembered as made in `AppEnvironment.defaults`
(`onboarding.panelsDecided`, `onboarding.themeDecided`):

- The panels whose tool isn't on this Mac start hidden: Docker with no
  `docker` in its folders (`DockerCLI.folders`) and no Docker Desktop or
  OrbStack app, Kubernetes with no `kubectl` where `KubectlLocator` looks,
  Terraform with neither `terraform` nor `tofu` on the PATH or in Homebrew's
  folders. API, Database, Notes, Sessions and Snippets are left alone.
  Existence and executability only — no socket, no kubeconfig, no tool run.
  `decidePanels` runs once the window shows (`decideFreshPanels`), on a
  queue of its own, with `ShellEnvironment.login()`'s PATH — the answer it
  keeps, so the card's second step and the Setup page read the same one
  and the shell is asked once; unanswered, nothing is hidden. What it hid
  is kept (`onboarding.panelsHidden`): the card's open and done states say
  those still off in one line with Show (`Start.stillHidden`,
  `showHidden`), the Setup page agrees.
- The terminal follows macOS between `FreshInstall.darkTheme` and
  `lightTheme` (Catppuccin Mocha and Latte: one palette drawn as a pair),
  set by `chooseTheme` in `applicationDidFinishLaunching` before the window
  writes Ghostty's overrides — unless the Ghostty config libghostty loads
  names a theme (`AppEnvironment.ghosttyConfigFiles` and what they include,
  read as Ghostty reads `theme =`, bounded) or settings.json has an
  appearance theme key. The done state says the theme in force
  (`StartText.themeLine`) with Change… to Settings ▸ Themes, through
  `performStartAction`.

An isolated run decides neither unless a scenario hands over what it would
have found (`FreshInstallSetup.toolsOverride`, `ghosttyThemeOverride`).

Then the welcome sheet, once (`Welcome`, pure; `WelcomeView`; the owner's
call while trying 1.6.9): on a fresh install's first launch `Start.begin`
sets `welcome` and keeps `onboarding.welcomeShown` at once — a quit with it
up doesn't bring it back —, and the window that holds the tips puts it up
as a sheet (`installWelcome`, `TerminalWindowController+Start`). It asks two
things before anything else: the panels — every optional one a tile ticked
as its own switch says, a press that switch (`Start.setPanel`), the tools
the look above didn't find marked "Not found on this Mac", "Looking…"
until it has looked (`Start.panelsDecided`; a switch pressed meanwhile is
the person's, which `decidePanels` leaves alone) — and the look: Match
macOS, Dark or Light in the Catppuccin pair, drawn in their own colours,
written as Settings ▸ Themes writes them (`Welcome.ThemeChoice`,
`Start.chooseTheme`), More Themes… to Settings ▸ Themes. Every press writes
its setting at once, so Continue (Return, Esc) only puts it away, and gives
the keyboard back to the selected terminal (`performWelcomeAction`). It is
the one piece of onboarding that takes the keyboard by itself; the
sidebar's Start card is there behind it, unchanged.

The tips (7.6, D-9) are four — T1 needs you, T2 production, T3 Clear
moved, T4 agents' tools —, each shown once, never more than five
(`StartState.Tip`, the cap a test's). Their rules are `StartState.apply`'s
(pure): a tip comes from its event — `markRaised(kind)` at the three places
a mark goes up (`TabActivity.handle`, `agentAsked`, `terraformAsked`, all
through `noteMarkRaised`) and with every notice told
(`notifyUnlessHeld`: a container's, a cluster's, Left Behind, CI…), `productionPane` when a pane header's production
label appears (`KubeRunWarningLabel`, `TerraformRunWarningLabel`),
`paletteOpened` as ⌘K shows (`showPalette`; never a switcher's opening,
`openPalette(countingTip: false)`), `agentTabStarted`; it waits while a sheet,
⌘K, Tab Peek or the held-settings banner covers its place, or the app is
behind another, and is seen once placed (`onboarding.tipsSeen`); an Inbox
opened first makes T1 needless; one banner tip a launch, T1 and T2 past
that limit — and in front of a placed T4, which waits to come back
(`displaced`, not counted again); `general.tips` off, none; an update
counts every tip seen. No timer: T1 goes with the Inbox, or its tab
selected once it has been on screen a moment (`StartState.seenAfter`) —
one still waiting, or placed in the same turn as the app came back and
selected its tab, stays —, T2 and T4 with ×. T3 is
⌘K's own hint row (`PaletteModel.tip`) on its first three showings
(`onboarding.paletteOpens`); the others are `TipBannerView`, hosted as the
held banner is — one view under the title bar, over the body, resizing
nothing — by `TipBannerHostingView`, shown only in the window that holds
the tips (`holdsTips`: the key window, else the main one) and moving with
key status; that window alone says the room. The host refuses first responder; its
buttons take no focus and it binds no key. Its presses go through
`performTipAction`; a placed tip is announced to VoiceOver
(`announcementRequested`) without moving the focus. Help ▸ Reset Tips
(`help.resetTips`, no key) and its ⌘K row clear what was seen, asked first.

The notification permission is asked by a click on a fresh install (D-6):
on its first launch, while T1 is unseen and tips are on
(`Start.holdsNotificationAsk`), `AttentionNotifier.notify` and `summarize`
read macOS's answer first and ask nothing while it is "not asked"
(`asksLazily`, pure) — the Dock bounce and the badge still say it; T1's
Allow Notifications… asks then (`requestNow`). From the second launch on,
or with T1 seen, the lazy ask is as before. The state is read live each
time (`authorizationState`), every UserNotifications completion built in a
`nonisolated` function; an isolated run asks macOS nothing
(`permissionOverride`, `requestedNow`).

## Microphone and other privacy prompts

macOS charges what a program in the terminal asks for to Overterm, the app
it runs in. `Info.plist` therefore carries `NSMicrophoneUsageDescription`,
`NSSpeechRecognitionUsageDescription` and `NSAudioCaptureUsageDescription`
(Ghostty's wording): without them macOS refused the microphone without asking
— Claude Code's `/voice` got silence, and Overterm never appeared in System
Settings ▸ Privacy & Security ▸ Microphone. Now the first request asks; the
setting is there to change it. The `terminal` scenario checks the keys.
An ad-hoc signed build is a new app to macOS each time, so the answer would
not survive a reinstall; `make install` re-signs the installed copy with
`SIGN_IDENTITY` (environment or the untracked `local.mk`) when it is set, and
one identity keeps the grant (README, Build). The simulator pane asks for
nothing: it reads the device's own framebuffer rather than the Mac's screen,
so no Screen Recording grant is involved (Simulator).

## Build metadata

`Scripts/make-app.sh` writes what About Overterm shows into `Info.plist`:

| Key | From |
|---|---|
| `CFBundleShortVersionString` | `VERSION` — SemVer, bumped by each commit that changes the app (CLAUDE.md, Commits) |
| `CFBundleVersion` | `git rev-list --count HEAD`: the build number, growing with every commit on main |
| `OvertermCommit` | `git rev-parse --short HEAD`, plus `-dirty` when `git status --porcelain` lists anything |
| `OvertermBuildDate` | the day it was built, `YYYY-MM-DD` |

`VERSION` and `BUILD` in the environment override the first two. Without git
(a copy of the tree, no repository) the build is 1 and the commit `unknown`.

About Overterm (`AppDelegate.showAbout` → `AboutPanel.show`) is the standard
panel, which prints "Version 1.10.0 (103)" from the first two keys itself,
with credits from the other two: `commit 7e68283 · 26 Sep 2026`
(`AboutPanel.credits`, pure: English in any locale, what is missing left out,
no credits for a bundle with neither key). The credits get an explicit
colour: the panel draws them as given, black in dark mode otherwise.

`CHANGELOG.md` is the history; the commit a version is released from carries
the tag `v<version>`, made when releasing (CLAUDE.md, Commits) — the
pre-commit hook (`.githooks`, `make hooks`) reads the newest one to know
what is released.

## Dropping onto a terminal

Every pane (`TerminalView`) is a drag destination for file URLs, file
promises and text (`Sources/Overterm/Ghostty/TerminalDrop.swift`). A drop is
a paste (`insertText`), never Return: the references separated by spaces,
with a trailing space; the pane gets the keyboard.

- **What a drag carries** (`TerminalDrop.payload`), in order: file URLs
  (Finder, the Desktop, the sidebar — reference URLs resolved to paths);
  else file promises (Photos, Safari, the screenshot thumbnail), received
  into a folder of their own under `AppEnvironment.dropsDirectory`
  (~/Library/Caches/io.github.overcraft-hq.overterm/Drops; an isolated run's own);
  else web URLs, else text, both inserted as they are, less line breaks at
  either end.
- **What goes in** (`TerminalDrop.insertion`, pure) depends on what has the
  pane's keyboard. Claude Code: an image (png, jpg, jpeg, gif, webp) as its
  absolute path, whitespace and backslashes escaped with a backslash; any
  other file or a folder (with a `/`) as `@path`, relative to where Claude
  works when inside it, else absolute — `@"path"` where the plain form would
  be cut (whitespace; an ending that isn't a letter, digit or `_`), the plain
  quoted path where neither carries it (`#`, a quote with whitespace).
  Anything else — a shell, vim, Codex — and any drop with ⌥ held: shell-quoted
  absolute paths (`shellQuoted`), as Terminal does.
- **Why those forms** (Claude Code 2.1.282, read from its bundle): a paste is
  split before each ` /` and at line breaks; a part that, trimmed, stripped of
  one pair of surrounding quotes and backslash-unescaped, ends in an image
  extension is read and becomes `[Image #N]`, placed before what is left of
  the paste. Only backslash escapes survive several images (a quoted path
  isn't split off), so images go last and the rest starts with a space — an
  `@` right after `]` is no mention. On submit it attaches
  `(^|\s)@"([^"]+)"` and `(^|\s)@([^\s]+)\b`, cutting a `#L…` range off;
  its own completion quotes a path with a space.
- **What runs in a pane** (`TerminalDrop.program`): the pane's process tree
  (its slice of the census, docs/design/activity/analysis.md, 7.8) holds a
  Claude process — by name or argv[0], as the agent overview finds one — in
  the tty's foreground process group (the surface's own,
  `ghostty_surface_foreground_pid`); one left running in the background
  doesn't count. Per pane, looked at afresh at each drop and on entering, on
  a serial queue: the light tick's snapshot of its tab while it is fresh and
  has a member of that group, else one tick. Drops are typed in the order they came
  (`pendingDrops`), whatever each waited for.
- **While dragging**: `DropHighlightView`, over the pane's frame in its
  superview, above a split's dims — an accent border and a label, "Drop to
  insert path" / "Drop to insert @ reference" / "Drop to insert text", with a
  count for several files. It clips to the pane, never takes a click, a drag
  or the keyboard, and goes on exit or drop.
- **The sidebar**: file tree rows (files and folders) drag their file URL
  (`FileTreeDrag`, SwiftUI `onDrag`); click, double-click and the row's menu
  are unchanged.

## SSH: terminfo on the host, and why sessions don't survive sleep

Ghostty's shell integration has two ssh features, `ssh-env` and
`ssh-terminfo` (both off by Ghostty's default). With either on, every shell
it loads into (zsh, bash, fish, elvish, nushell) wraps `ssh` in a function
that runs `"$GHOSTTY_BIN_DIR/ghostty" +ssh -- …`: `ssh-env` sets `TERM` to
`xterm-256color` on the host and sends `COLORTERM`/`TERM_PROGRAM*` if its
sshd accepts them; `ssh-terminfo` writes the `xterm-ghostty` entry into
`~/.terminfo` on the host with its `tic` at the first connection (over a
one-off ControlMaster), remembers the host in
`$XDG_STATE_HOME/ghostty/ssh_cache` (Ghostty's own, `~/.local/state`) and
keeps `TERM=xterm-ghostty`. libghostty sets `GHOSTTY_BIN_DIR` to the folder
of the executable it runs in, `Overterm.app/Contents/MacOS`, where there was
no `ghostty` — so a user whose Ghostty config turned either feature on got
`no such file or directory` for every `ssh` in an Overterm pane. The bundle
now has `Contents/MacOS/ghostty`, a link to Overterm's executable
(`Scripts/make-app.sh`); `AppMain` asks `GhosttyCLI.decide` before anything
else and, for `+ssh` or `+ssh-cache` alone, runs libghostty's own action
(`ghostty_cli_try_action`, in the embedded library) and exits — no window,
nothing of Overterm's state touched. Started as `ghostty` with anything
else (a bare `ghostty` typed in a pane: the `path` feature puts the folder
on `PATH`), it refuses with exit 64 rather than open a second app. Settings
▸ Terminal ▸ SSH sets both (`terminal.sshEnv`, `terminal.sshTerminfo`;
unset, the Ghostty config decides). A `shell-integration-features` line
resets every feature it doesn't name, so Settings writes one line naming
all six, the others as the user's config has them
(`ShellIntegrationFeatures`, read from `GhosttyRuntime`'s config without the
overrides). They stay off by default as Ghostty's do: the wrapper sends every
`ssh` through libghostty's argument parser, which reads `--version` or a
second `+word` anywhere in the command line as its own (`ssh host cmd
--version` prints Ghostty's version), and a terminfo entry is written on
someone else's machine — both worth choosing, not finding. The `terminal`
scenario runs the whole path against a stand-in `ssh` in its scratch folder
(`E2ERunner+SSH`), never a host.

Sessions that survive the Mac sleeping (Wave's durable sessions) are not
built. A pane's ssh is a process of the pane's shell on this Mac: when the
Mac sleeps, the TCP connection goes and ssh exits with it, and libghostty
has no notion of a session apart from its pty. Wave keeps the shell alive
on the remote host (its own server, `wsh`, installed there) and reattaches
the terminal to it after wake, replaying what was missed. Doing that here
would mean installing and running a program of Overterm's on every host
(or depending on tmux/mosh/zellij being there), a protocol between it and
the app for output kept while away, reconnecting on wake
(`NSWorkspace.didWakeNotification`) and feeding the replay into the surface
without the shell's own scrollback doubling it — a feature of its own, and
one that puts Overterm's code on others' servers, which is the owner's
decision, not this item's. Until then, `mosh` or `tmux`/`zellij` on the host
is the way, and they work in a pane as they are.

## Editor

The pane beside the terminal is meant to save the trip to Zed: Zed's colours,
keys, pickers and language servers, over an `NSTextView` (TextKit 1) — IME,
undo, accessibility and find come with it, and none of what makes Zed feel
like Zed needs a GPU renderer.

- **Files** are `EditorBuffer`s: a text storage each (the layout manager
  swaps it in), an undo manager, a syntax tree, the selection and scroll to
  come back to, problems and git marks. A file opens in a tab after the one
  showing; ⌘W in the editor closes a tab (asking about edits), not the
  terminal.
- **With the session** (EDIT-G2, `EditorSession`,
  `EditorViewController+Session`): the window's open files are saved in
  `session.json` under `editor` — each path, caret, selection and scroll,
  which one showed, whether the column was open. Paths only: an unsaved
  buffer's edits are written nowhere, and what is no file (a cluster
  object's YAML or Overterm's copy of one, a pane's output, a comparison,
  a new request not saved — the API client's `ephemeral` hook) is never
  kept. The key is optional, so older files read as no editor and an older
  version ignores it. At launch only the file that showed is read; the
  others are named in their tabs (`EditorDocument.isPending`, which refuses
  a save, so an unread buffer never writes over its file) and read when
  first shown. A file gone from disk is left out and said in the bar over
  the editor, with an OK — the column opens for that sentence even when no
  file came back. Autosaved when a tab opens, closes or is shown
  (`filesChanged`); the caret's moves wait for the next save.
- **Zoom**: a file opens beside the terminal; ⇧⎋ or the header's ⤢ shuts
  the terminal, inbox and changes columns (Settings ▸ Editor can open every
  file that way). ⇧⎋ or ⤢ again, choosing a tab,
  searching the terminal or giving it the keyboard brings them back as they
  were. Instant, not animated: an animated collapse finishing after a quick
  un-zoom hid the terminal again.
- **Colours** (`Syntax/`): tree-sitter with Helix's queries, and the grammar
  revisions that Helix release pins (`Scripts/build-treesitter.sh`), so the
  queries compile. `SyntaxDocument` parses on its own queue, in UTF-16 (a
  byte offset is twice an `NSRange` location); edits in one run-loop pass
  merge into one tree edit (`SyntaxEdit`). Injections are parsed as their
  language over just their ranges of the document: markdown's inline text,
  a fence's language, HTML's script, the HTML around PHP's `<?php` (PHP's
  scanner is C++, linked by the libc++ Ghostty already needs). Only what is on screen (and a screen
  either side) is coloured, after each parse and on scroll; spans for an
  older text are dropped. Later patterns win, as Helix 25.07's queries
  expect. The palette is Zed's One Dark / One Light (`EditorTheme`), picked by
  the terminal's background; a capture takes its nearest named ancestor.
- **Line height** is a layout-manager delegate (`EditorLineHeight`), not a
  paragraph style, so the extra space is shared above and below the text.
- **Keys**: the editor's commands are `KeyCommands` with `editor: true` —
  Zed's (VS Code keymap) defaults, a scope of their own. `CodeTextView` takes
  them in `performKeyEquivalent` (⌘ keys, before the menu: ⌘D is Add Next
  Match here and Split Right in the terminal) and in `keyDown` (the rest:
  ⌥↑, F12, ⌃G). They are never menu key equivalents: ⌥↑ there would be taken
  from the terminal too. ⌘F is left as it was: the editor's find bar (the
  menu's Find…) there, the terminal's search overlay in the terminal. Order in `keyDown`: the completion list, vim, the
  shortcuts. The editing itself (auto-indent, pairs, comments, moving and
  duplicating lines, ⌘D) is `EditCommands`: pure, text and selections in, one
  undoable change out.
- **Language servers** (`LSP/`): one per language and project root, started
  on a file's first open, found on Homebrew/Go/Cargo paths, through `xcrun`,
  or among the servers Zed downloaded. Full-text sync, debounced, flushed
  before any request; UTF-16 positions. Diagnostics, completion (with the
  file's own words, `CompletionMatch`), hover, definition, references,
  symbols, formatting, and parameter hints (EDIT-G4,
  `EditorViewController+SignatureHelp`: `signatureHelp` asked at the
  server's trigger characters and again at every character while they
  show, its answer placed by `LSP.SignatureHelp` and said by
  `SignatureHelpText`, both pure, in `SignatureHelpPopup` over the caret —
  a panel that never takes the keyboard; gone at Esc, an empty answer, or
  the caret off the call's line or before its start). PHP's is Intelephense (`npm i -g intelephense`),
  else Phpactor, rooted at `composer.json`. Nothing launches in tests or isolated runs unless
  `discoveryOverride` hands in a fake.
  - **Watched files.** The client says it can watch
    (`workspace.didChangeWatchedFiles.dynamicRegistration`, relative
    patterns too), so servers leave it to us: gopls watches nothing itself,
    rust-analyzer stops its own watcher, sourcekit-lsp asks for `**/*`,
    clangd for nothing, and terraform-ls (#953) hears of an `init` or an
    agent's files only this way. A server's `client/registerCapability` is
    kept (`LSPWatchedFiles`, pure: the registrations by id, their `LSPGlob`s
    — `*`, `?`, `**`, `{a,b}`, `[!a-z]`, a `RelativePattern`'s base, matched
    as one anchored regular expression), and one `DirectoryWatcher` with
    `fileEvents:` (FSEvents' file events, its flags passed through) watches
    the root and any folder a pattern names outside it — never `/`, a
    volume's top, the home folder or above it, the root included (a file
    opened from `~` with no marker makes `~` its root: then only the
    registered folders that pass are watched) — only while something is
    registered. The watcher is stopped on the main queue, always: the stop's
    hop holds the server, and a server freed elsewhere hands its watcher to
    main. Events are
    matched off the main thread; whether a file came or went is what the
    disk says now (FSEvents' flags are coalesced and sticky); git's objects
    and the inside of node_modules' packages are never sent (VS Code's
    `files.watcherExclude`); paths go back under the root as the server was
    given it, not `/private/var`, and under a folder outside it as the
    server spelled it (`/tmp`, a link), not its real path. Each server's
    registration is a fixture in `LSPWatchedFilesTests` (pyright's library
    folders and vtsls's tsserver watches among them).
  - **A spec's options and environment.** `Spec.initializationOptions` (a
    `JSONValue`: Spec is a dictionary key) goes in `initialize`;
    `Spec.environmentAdded` is set over the app's environment and the
    command's (terraform-ls: `CHECKPOINT_DISABLE=1`, a scratch `HOME`);
    `Spec.environmentRemoved` (names, `AWS_*` for a prefix) is taken out of
    all three after, so a removed name wins and a server that runs tools
    hands them no credentials (`*_TOKEN` for an ending, `*_SECRET*` for a
    part). `ServerDiscovery.zedTerraformLS` finds
    the newest terraform-ls Zed's Terraform extension downloaded
    (`extensions/work/terraform/terraform-ls-<version>/`), run as `serve`.
- **Vim** (`Vim/`, Settings ▸ Editor): a pure engine over a `VimBuffer`, which
  the pane is; Zed's choices — yanks go to the clipboard.
- **Markdown preview** (⇧⌘V, the header's eye on a markdown file): the
  file rendered by Foundation's own parser (`AttributedString(markdown:)`,
  full syntax — no web view, no bundled script) into TextKit 1 blocks
  (`MarkdownRenderer`): code and quotes on a surface, tables as
  `NSTextTable`s. A block needs a width (`setContentWidth` 100 %), or it is
  as narrow as it can be. It follows the file as it changes; a relative
  link opens in the editor.
- **Git gutter**: the file at HEAD (`git show HEAD:./name`), diffed by line
  (`LineDiff`) off the main thread a moment after typing stops.
- **Inline diff (EDIT-N2).** The header's ± (`editor.inlineDiff`, no
  default key) shows the buffer against HEAD, or the branch's merge base
  (`DiffModel.branchComparison`), inside the text: `InlineDiff` (pure, Core)
  cuts `LineDiff.blocks` into hunks carrying the base's removed lines, and
  `EditorLineHeight` makes the line under them taller by a gap that many
  lines high, its text at the bottom — the removed lines are drawn there
  (`CodeTextView.inlineDiff`), never put in the buffer, which stays the
  file. `lineRect(at:)`, the caret and the gutter keep to the line's own
  part; the gutter draws a red bar down each gap. The base is read once
  (`git show <commit>:./name`, a file the commit lacks all new); the hunks
  are recounted off the main thread a moment after an edit, and on a
  reload. `EditorInlineDiffBar` counts the change at the caret, picks the
  base, steps ‹ › (Next/Previous Change), and Revert Hunk — asked, then
  `InlineDiff.revert` through `apply(TextEdit)`, one undo group, unsaved.
  A clean file rewritten on disk offers it in the same bar.

## Browser

A browser beside the terminal (⇧⌘B, View ▸ Browser; off entirely with
Settings ▸ Browser), so a dev server's page, its console and an agent
driving it are in the same window as the code.

- **WebKit, the system's**: a WKWebView per page — nothing bundled. Web
  Inspector is the toolbar's 🔨 (or a right-click).
- **Web Inspector, first-class** (`BrowserInspector`, browser Stage 1;
  docs/design/browser/spikes.md, Section 2): Safari's own, through
  WebKit's private `_inspector` — every call guarded by `responds(to:)`,
  nothing from a "for testing" header, never `attach` or `detach` (they
  write the dock side into the app's defaults). ⌥⌘I, ⌥⌘C (its Console) and
  ⇧⌘C (element selection) are `KeyCommand`s scoped to the browser
  (`KeyCommand.browser`): `BrowserViewController.handleKey` takes them
  before the menu while the browser has the keyboard, View ▸ Develop's
  inspector rows carry no key, and Ghostty keeps ⌥⌘I in the terminal.
  Develop also has Safari's Show Page Source (⌥⌘U in the browser; the
  inspector at its Sources, the main resource) and Start Timeline
  Recording (⇧⌥⌘T; `_WKInspector.togglePageProfiling`, the item reading
  Stop Timeline Recording while `isProfilingPage`); like every menu
  command they are ⌘K rows too. The page's
  web view sits in a frame-based container (`pageContainer`) named with
  `_setInspectorAttachmentView:`, so WebKit docks the inspector beside it
  in the page area; the side and the size are WebKit's, one for the app,
  set by the inspector's own buttons and divider. Open or shut is the
  page's (`BrowserSession.inspectorWanted`): read from the inspector when
  the page leaves the screen — parked, the column shut, narrowed or given
  to the simulator — then closed, and opened again when the page shows if
  it fits (`BrowserInspectorMemory`); `setZoomed` closes it before the
  column narrows. Leaving wide grew the window (1400 → 2140 pt), which
  Spike P1 put down to the docked inspector; measured again it grew with
  none: the terminal's column holds least (250), so uncollapsing it could
  take nothing from the wide column (255) and the split view widened the
  window. `setZoomed` now drops the zoomed column's holding priority below
  every other while the rest come back, holds it at its width from before
for that one layout, and keeps the window's frame. Room is
  `BrowserInspectorPlace`: under 500 pt WebKit only opens its own window,
  so the person's press widens the column first; after `show`, a page left
  under 320 × 160 widens it too. Without `_setInspectorAttachmentView:`
  WebKit docks where it likes or opens its window; without `_inspector`
  the right-click's Inspect Element is the way in.
- **The Browser Page** (browser Stage 3; docs/design/browser/analysis.md,
  4.1, 4.2, 4.6): `WorkspaceOverlay.browser`, a page over the body declared
  as a `WorkspacePage` (`TerminalWindowController+BrowserPage`), View ▸
  Browser Page, ⌥⌘L (`browser.page`). It holds the window's own browser,
  `BrowserPageHost`: a `BrowserWorkspace` that belongs to no tab and a
  second `BrowserViewController` showing it — the same toolbar, tab strip,
  find bar, console, network list and inspector, with the room of the whole
  body (`setZoomed(true)`, no zoom button) — never the column's workspace.
  No agent reaches it: the bridge resolves a pane only to its tab's
  workspace (`agentBrowser(forPane:)` over `browserWorkspaces`), so
  `browser_tabs` never lists these pages; its ✦ hands a page to the selected
  tab's agent as the person's own act, masked by that tab's secrets. Its
  workspace is made the first time the page shows — a session's addresses
  wait until then (`pending`) —, its showing page is parked off screen while
  the page is hidden (`setShowing`) and back when it shows; its ✕ asks
  nothing and leaves the pages behind it, parked, until closed one by one
  or with the window (`windowClosing`). The right slot and the columns are
  untouched (`OvertermColumns` not bumped). While it shows, Develop
  (`developPage`) and its inspector rows act on it (`activeBrowser`).
  Saved with its window: `SessionState.browserPage`, a `BrowserPageSession`
  (pure: the addresses `BrowserPageSession.kept` keeps, which showed,
  whether it was in the strip — `TabStore.addOverlay` puts it back there
  unshown). ⌘K: Browser Page, New Private Page, Open in the Browser Page….
  Seams: the rail's panel (Stage 4) lists `BrowserPageHost.workspace`;
  Move (Stage 5) takes a `BrowserSession` from one workspace into the other,
  its web view re-parented; the web-extension host (Stage 10) hears of
  every workspace's pages, a tab's or the window's, as they open, close
  and are selected (`BrowserExtensions.pageOpened`…), so the Browser
  Page's workspace is one more extension window and its toolbar has the
  same extension buttons; a Private Page gets none unless allowed.
  `BrowserWorkspace.onMake` stays a seam for a host that must hear of a
  workspace before its first page.
- **Private Page** (decision 6; View ▸ New Private Page,
  ⇧⌥⌘N, `browser.privatePage`): on the Browser Page while it shows, else in
  the tab's column. `BrowserSession(isPrivate:)` gets a store of its own,
  `WKWebsiteDataStore.nonPersistent()`, whatever the workspace's store is;
  a popup and a duplicate of one are private too. Its tab says "Private ·"
  (`BrowserTabStrip.title`); it is never in the session (`savedPages`) nor
  in Reopen Closed Tab's list, and closing it drops its store with it.
- **Cookies and site data** (`BrowserDataStores`, BROW-G8): one store
  shared by every page — WebKit's default, as before — or, with
  Settings ▸ Browser ▸ Cookies and site data (`browser.isolation`), one
  per checkout: `WKWebsiteDataStore(forIdentifier:)` with a UUID made from
  the checkout's real path (`browserCheckout(of:)`: the tab's
  `checkoutSource`, only a git checkout; anything else the shared store),
  so two worktrees of one app on one address stay signed in apart. A
  workspace asks for its store at each new page (`BrowserWorkspace.dataStore`);
  a popup keeps its opener's, and an agent's pages (BrowserMCP) are the
  tab's, so they use the same store. The toolbar's eraser clears the
  showing page's site in its store at once (WebKit's records by
  registrable domain, `record(_:holds:)`) and, asked first, every site's
  (`clearAllQuestion` names whose store it is). An isolated run's stores
  are in memory, their identifiers from `AppEnvironment.browserDataStoreNamespace`
  — this run's alone, never the user's. A checkout's store stays on disk
  after its worktree goes (WebKit's `remove(forIdentifier:)` isn't called yet).
- **Web extensions** (`Browser/Extensions/`, Stage 10; macOS 15.4 and
  later, `BrowserExtensions.isAvailable` — below that Settings says so and
  no page carries a controller): `BrowserExtensionHost` owns one
  `WKWebExtensionController` for the app, its default store the shared
  profile's. It is set on a page's configuration in `BrowserSession.init`
  before the web view is made, and only while the list holds an extension
  (with a controller even an empty one, the page's world has a `browser`
  object a site could see). Every `BrowserWorkspace` is an extension
  window (`ExtensionWindow`) and each page a tab (`ExtensionTab`): the
  workspace tells the host a page opened, closed or was selected, the host
  follows each page's address, title and loading, and the column showing
  a workspace focuses its window (`BrowserExtensionBar.show`). A Private
  Page — a page whose store is in memory and is neither the shared one
  nor a checkout's (`BrowserExtensions.isPrivate`) — gets the controller
  only when an extension allowed there runs, and is then a private window
  of its own. The list (`BrowserExtensionStore`, `browser-extensions.json`
  in the support folder) keeps each extension's folder — loaded in place;
  a `.zip` opened by `ditto` into `BrowserExtensions/<id>` —, on or off,
  the API permissions it was turned on with, the sites granted (a day or
  always) and refused, and Private Pages. Its `id` is the context's
  `uniqueIdentifier` and the host of its fixed `baseURL`, so
  `storage.local` lasts across launches (WebKit's folder for the user's
  controller, `Configuration(identifier:)` with a fixed UUID; an isolated
  run's in its own support folder through the guarded
  `_setStorageDirectoryPath:`, else in memory). Each record's digest is
  sealed in the keychain (`KeychainExtensionSeal`; memory in an isolated
  run): one written outside Overterm is held off, its sites forgotten,
  until the person turns it on in Settings, and `browser.extensions` is
  held when edited outside — an agent can neither add nor turn on nor
  grant one, and no MCP tool names extensions. Sites are never granted in
  advance: the toolbar's button (`BrowserExtensionBar`: icon, label,
  badge, a dot while it waits for this site) asks when pressed
  (`BrowserExtensionSites`, pure: Allow for One Day, Always on This
  Website, Don't Allow), as do WebKit's three `promptForPermission…`
  calls; every website only from Settings. Grants are given to WebKit
  whole each load (`grantedPermissionMatchPatterns`): it keeps none of
  its own across launches. The popup is WebKit's popover, shown from the
  button; options pages and `tabs.create` open as pages of the workspace
  showing; a command's key reaches `performCommand(for:)` while the
  browser has the keyboard; a `devtools_page` runs when the page's
  inspector opens (contexts are `isInspectable`). Native messaging is
  denied. `runtime.onInstalled`: WebKit counts every load within 5 s of
  making the controller as the browser starting (`onStartup`, never an
  install — `freshlyCreatedTimeout` in WebKit's source), so an extension
  added in Settings is loaded after that window.
- **A page's basics** (browser plan, Stage 2; `BrowserSession+PageBasics`):
  everything a page waits on the person for is a `BrowserPageDialog`
  (pure: its title, words, buttons, and the sentence an agent reads) queued
  on its session (`dialogs`, `ask`, `answer`) and shown as a sheet on the
  browser's own window (`BrowserDialogSheet`), never app-modal; a parked
  page keeps its question until it shows (`BrowserWebView` says when it
  moves between windows), and a closing page cancels what is still open,
  since WebKit waits on every answer. JavaScript's `alert`, `confirm` and
  `prompt`; the file chooser (`runOpenPanelWith`, an `NSOpenPanel` sheet at the tab's checkout or folder — `BrowserWorkspace.fileFolder`);
  HTTP Basic and Digest (`BrowserAuthRequest`: realm, "sent readable" over
  plain HTTP, asked again after a wrong answer up to three times) — the
  credential goes to WebKit `.forSession`, never into a log or the console,
  and to the keychain only when Remember is ticked (`BrowserPasswords`,
  memory in an isolated run); a client certificate picked with Security's
  identity chooser from the keychain's identities, kept for the run
  (`BrowserClientIdentities`; none read in an isolated run). A certificate
  this Mac doesn't trust (`BrowserTrust`, pure): the server-trust challenge
  goes to the system; when the load fails with a certificate error the page
  shows what was refused, Show Certificate (`SFCertificatePanel`) and, only
  for a local address (loopback, `*.localhost`, `*.test`, `*.local`, a
  private network's) whose name doesn't read as production
  (`ProductionNames`), Proceed — asked again on a sheet, then that host,
  port and certificate fingerprint are let through until quit
  (`BrowserTrustExceptions`, memory only; never a global bypass). The
  page's buttons post with a nonce, only from that page, and do nothing
  during an agent's step. Downloads (`BrowserDownloads`, `WKDownload`): a
  response with `Content-Disposition: attachment` or one WebKit can't show,
  or `<a download>`, goes to `AppEnvironment.downloadsDirectory` (the
  person's Downloads; Settings ▸ Browser can ask where each time) under a
  name made safe and unique the Finder's way (`BrowserDownloadNaming`,
  pure), marked quarantined as a web download, never opened; progress in
  the browser's bar (`BrowserDownloadBar`, Show in Finder) and on the file
  in Finder (a published `Progress`). The camera and microphone
  (`requestMediaCapturePermissionFor`): asked per origin and device, the
  answer kept for the run (`BrowserMediaGrants`); the app's Info.plist has
  `NSCameraUsageDescription` and `NSMicrophoneUsageDescription`, so macOS
  asks after Overterm does. **Agents** get no new power: a download their
  step starts is asked of the person first (`agentActing`, from the
  workspace's guard), and while any dialog is open — or the moment one
  opens — a `browser_` tool that runs script in the page, or waits on it,
  ends at once with `BrowserError.dialog`, the dialog's `agentSentence`:
  what waits, and that only the person answers it — but for an alert,
  confirm or prompt, which Stage 9's `browser_dialog` may answer (below).
- **The network log** (Stage 6 of docs/design/browser/analysis.md,
  `BrowserNetworkLog`, pure): each page's requests, fed by WebKit's private
  resource-load delegate — `-[WKWebView _setResourceLoadDelegate:]`,
  set only when the web view answers it (decided, 5), its four callbacks
  (`webView:resourceLoad:didSendRequest:`, `…didPerformHTTPRedirection:newRequest:`,
  `…didReceiveResponse:`, `…didCompleteWithError:response:`) taken by
  `BrowserResourceLoadDelegate`, outside the main actor, which reads
  `_WKResourceLoadInfo`'s properties only where they answer and hands
  values to `BrowserNetworkRecorder` on the main thread. It records
  whether or not the inspector is open: method, address, type, status,
  timing, request and response headers, a request's body (64 KB each, 2 MB
  a page, older ones let go first); never a response's body. Without the
  selector the fallback records by script (`BrowserNetworkScript`, the
  analysis's 3.2): a `fetch`/`XMLHttpRequest` wrapper in the page's world —
  the only world whose `fetch` the page calls — says each request and its
  end as a JSON string on a `CustomEvent` named for that page alone
  (`overterm-network-<uuid>`), and a listener in Overterm's own content
  world (`OvertermNetwork`, out of the page's reach, the only one that can
  post to the app's handler) takes them, adds the document and every other
  load from `PerformanceObserver` resource timing (address and time, no
  headers), and posts them; `BrowserNetworkScript.event` checks and bounds
  every field, ids above WebKit's. The rows are the delegate's: the same
  log, failed first, masked the same way; the request headers are only
  those the page set, and a page could add rows to its own log, never read
  another's. The Network tab says "by script" and `browser_network` starts
  with the same note. `BrowserNetworkRecorder.prefersDelegate` off makes a
  new page take the fallback where the delegate is there — the `browser`
  scenario's second page. With neither, the tab and `browser_network` say
  the log is unavailable and point to the inspector's Network tab.
  Memory only: at most 1,000 requests a page — past it the oldest
  successful ones go first, failed ones outlive them —, a new main-frame
  document starting a new log unless Preserve Log is on, dropped with the
  page; never in the session file or a log. The console area's Network
  tab (`BrowserNetworkPanel`) lists them, failed ones (an error, a 4xx or
  5xx) in the error colour and counted on the strip's Network button, a
  filter and a Failed chip over it, the selection's detail whole beside
  it (the person is the one looking). Copy as cURL
  (`BrowserNetworkText.curl`) masks `Authorization`, `Proxy-Authorization`,
  `Cookie`, `Set-Cookie` and any header `Secrets.isSecret` names whole,
  other values' token shapes and credential pairs, an address's password
  and secret-named query and fragment values, and the body's credential
  pairs; Copy as cURL with Credentials asks first. `browser_network` gives
  an agent the same list, failed first, masked the same way, an unlisted
  host's addresses without their query, and one request's headers by its
  id — bodies never, only its tab's pages (the pane's own workspace, the
  bridge's per-pane token) on a host the gate allows.
- **Links to the rest of the window** (Stage 8 of docs/design/browser/analysis.md;
  the browser can't import the features above it, so `TerminalWindowController+BrowserLinks`
  sets its hooks). (a) A console line's `file:line[:column]` addresses
  (`BrowserSourceLink.frames`, pure) are links; one followed goes through
  `BrowserSourceLinker`: only a page of this Mac's (loopback, `*.localhost`,
  a file) has its script read — an ephemeral session, no cookies, 3 s,
  16 MB —, its `sourceMappingURL` (or `SourceMap` header) followed only
  inline (`data:`) or on the script's own origin, decoded by
  `BrowserSourceMap` (v3, VLQ, no index maps), the source named placed in
  the tab's checkout by `BrowserSourceLink.candidates`: a bundler's
  `webpack://…/./src/x` relative, Vite's `/@fs/` absolute, a served path as
  itself then under `public/`, `static/`, `src/`, `app/`; never `..`, a
  regular file inside the checkout once links are resolved. Without a map
  the script's own path is tried the same way. Placed, the file opens in
  the editor at the line; else the strip says why and the Web Inspector
  opens on its Sources, docked as its keys dock it
  (`BrowserViewController.showInspectorSources`).
  (b) A Network row's Open in API Client makes an unsaved draft
  (`BrowserRequestBru`) of the panel's collection, else My Requests, through
  the masked cURL and `CurlParser`: credential headers left out and said;
  with Credentials (asked first) each is a `{{variable}}`, its value a
  secret of the environment picked for that collection (keychain), or left
  out when none is picked; never a secret value in the file. (c) A page of
  this Mac's that logs an error or fails a request marks its tab
  (`TabActivity.pageFailed`, no notification); Ask Why (the console strip,
  an error's or a failed row's menu) gives the tab's agent
  `BrowserAgentBrief.why` — the newest 5 errors with their stacks, 8 failed
  requests without headers or bodies, capped, fenced as the page's data,
  the tab's secret values, addresses' credentials and the agents' gate out.
  (d) Ask an Agent About This Element… ends WebKit's right-click menu
  (`BrowserWebView`); a script in a world of Overterm's own
  (`BrowserElementPick`) remembered the element, and its selector, text,
  outer HTML (secret inputs' values masked), box and a cropped picture
  masked as `browser_screenshot`'s go to the Ask Agent sheet. The Web
  Inspector's selection will reach the same path through
  `askAboutElement(of:selector:)`.
- **Agents' tools at Safari's level** (Stage 9, `BrowserAgentTools`, pure;
  `BrowserMCP+AgentTools`, `BrowserSession+AgentTools`,
  `BrowserWorkspace+AgentTools`): Safari's `safaridriver --mcp` is the
  yardstick, run on script and WebKit's delegates only — no automation
  session. `browser_wait` (a selector, text, an address or network idle
  from the network log; 10 s by default, 30 at most, ended by a dialog),
  `browser_scroll`, `browser_hover`, `browser_press` and
  `browser_select` act through the page's own script events
  (`dispatchEvent`, untrusted to the page, never OS-level input — the tool
  descriptions say so). Their scripts, the snapshot's, click's and type's
  run in a content world of the app's own (`BrowserAgentWorld`; on macOS 27
  it reads closed shadow roots, `allowAccessingClosedShadowRoots`); the
  snapshot goes through open shadow roots and same-origin frames (bounded:
  depth 12, 300 controls, 8,000 characters), gives each control's states
  and a select's options, and names the cross-origin frames it did not
  read. Dialogs are Stage 2's (`BrowserSession.dialogs`, a sheet when the
  page shows): the script waiting on one ends with its description
  (`BrowserPageDialog.agentDialog`), other tools say the page is paused,
  and `browser_dialog` reads it or answers an alert, confirm or prompt as
  the sheet's button would; every other question (a password, a file, a
  certificate, a download) stays the person's. `browser_cookies` gives names and
  flags of the page's cookies, never a value, HttpOnly ones not listed;
  `browser_storage` lists localStorage/sessionStorage keys, their values
  only once `BrowserStorageGate` has asked for the origin (once a run;
  every time on a tab pinned to production; a no sticks), secret-named
  keys' values always masked; `browser_storage_set` is asked every time.
  `browser_evaluate` naming `document.cookie`, `localStorage`,
  `sessionStorage`, `indexedDB` or `caches` is asked as a storage read
  first, and every answer is checked after: cookie values are masked
  always, stored values unless the origin was allowed, so storage reached
  under another name still leaves masked. No viewport or emulated-media
  tool: an agent that asks is told there is no device mode (decision 8).
- **The camera** (`PaneScreenshot`, BROW-G4): the browser's and the
  simulator's toolbars each have one. The browser's takes the page, masked
  (below; ⌥-click for it as it shows) — `BrowserSession.screenshot(masking:)`,
  the picture `browser_screenshot` gives agents — and the simulator's the booted device's screen at its own
  resolution (`SimulatorControl.screenshotPNG`, `simctl io … screenshot
  --type png`). The PNG goes to the clipboard as an image and as the file
  (an isolated run's own clipboard, `GhosttyRuntime.pasteboard`), and is
  written to this run's folder, `AppEnvironment.screenshotsDirectory`
  (`$TMPDIR/<bundle id>.screenshots-<pid>`), removed at quit (`endRun`).
  `ScreenshotThumbnailView` shows it small in the pane's corner for eight
  seconds (kept while the pointer is on it): dragged, it hands over the
  file; clicked, it opens in its app, its foot saying how many regions
  were hidden ("Not masked" for an ⌥-click). The simulator's picture is
  masked by OCR (below). Recording and full-page capture are not here.
- **View ▸ Develop** (`BrowserDevelop.swift`,
  `TerminalWindowController+BrowserDevelop`; docs/design/browser/analysis.md,
  Stage 7): Safari's Develop menu for the selected tab's page
  (`developPage`), always in the menu, its items enabled with a page
  (`validateDevelopMenuItem`) and in ⌘K. Per page, never saved
  (`BrowserSession.develop`, `BrowserDevelopSettings`): User Agent —
  Safari's presets in Safari's order, the Safari rows at the installed
  Safari's version (`BrowserUserAgents`), and Other… (one header line,
  `custom`) — through `customUserAgent`, the page loaded again so its
  server hears it; Disable JavaScript through
  `WKWebpagePreferences.allowsContentJavaScript`, laid on each navigation
  by the policy call that takes preferences (which then asks the plain one,
  so the agents' guard is unchanged; Overterm's own scripts still run);
  Disable Images, a `WKContentRuleList` blocking `image` loads, compiled once
  into the support folder (`BrowserImageBlocking`). Empty Caches… asks
  first, naming whose store, and removes caches only — cookies and storage
  stay (`BrowserCaches`). Save Page as Web Archive… and as PDF…
  (`createWebArchiveData`, `createPDF`), Print Page…. Decision 8: no device
  mode of Overterm's own, User Agent the one emulation kept. No default
  keys (Safari's ⌥⌘E is Terraform's here); each is a `KeyCommands` entry,
  bindable. Show Web Inspector and its siblings are the inspector stage's.
- **Open in Safari** (`BrowserOpenIn`, decision 10): the page's address
  only — http, https or a file — through `NSWorkspace.open(_:withApplicationAt:)`
  with the app found by bundle identifier; never a cookie or the session,
  so the page opens signed out there, in the person's own profile (the
  item's tooltip says so). Safari Technology Preview's row only when it is
  installed (hidden by validation). Open in Simulator: `simctl openurl`, the
  column's device when booted, else `booted`. An isolated run records both
  (`BrowserOpenIn.recorded`) and opens nothing.
- **Safari's own Develop menu on Overterm's pages**: every page is
  `isInspectable`, so Safari lists it under Develop ▸ (this Mac) ▸ Overterm,
  and Safari's inspector opens on the page as it is here, signed in, with
  the controls Safari offers a remote page (its Device Settings among
  them). For a phone- or tablet-sized view use Safari's Responsive Design
  Mode: Develop ▸ Open in Safari, then Safari's Develop ▸ Enter Responsive
  Design Mode — on the address, signed out. Whether Responsive Design Mode
  can be entered for another app's page from Safari is unverified (the
  browser spikes' by-hand item 8); expect it not to be.
- **Screenshot masking** (`ScreenshotMask`, stage 1): opaque boxes, never a
  blur, drawn in Swift over the captured picture — the page is never
  changed. In order: the sensitive places are read by a script in a
  `WKContentWorld` of its own (`ScreenshotMask.world`: the page's scripts
  neither see it nor change its answer), the snapshot is taken, the boxes
  are drawn; the viewport read again after the snapshot, and a page that
  scrolled or changed between the reads is read again (three tries). If
  the places can't be read, no picture leaves — the camera says why, the
  tool answers an error — never an unmasked one in its stead. Boxed: a
  password input; an `autocomplete` of `current-password`, `new-password`,
  `one-time-code` or `cc-*`; a field whose name or id `Secrets.isSecret` or
  `namesPassword` finds, or whose label says password, token, PIN, API
  key… (`labelWords`); a field whose value holds a token or a secret
  value; and in the text on screen, by a DOM Range's own rectangles (the
  match, not its element), the token shapes of `Secrets.tokenShapes`
  (`Sources/OvertermCore/SecretShapes.swift`: JWTs, GitHub's, `sk-`, AWS
  keys, Slack's, GitLab's, private keys — one pure list for ⌘L and the
  terminal later) and the tab's environment's secret values
  (`ScreenshotMask.secretValues(of:)`: the app's environment, each pane's
  own and a pod tab's, through `Secrets.values(in:)`; what a shell
  exported later isn't known). The text is matched in Swift — the values
  never enter the page's process —, frames of the page's origin and open
  shadow roots included; a cross-origin frame is counted as unread and
  said, a closed shadow root, a canvas or an image is not read. Every
  picture says "N regions hidden" and that masking may miss some, never
  that it is complete. Agents' screenshots are always masked unless
  `browser.agentScreenshotMasking` (held when edited outside) is off, and
  on a tab pinned to production (its red context badge) each one is asked
  first through `MCPApprovals` (`BrowserMCP.screenshotAsk`), naming the tab
  and agent; the ✦ that hands the page to an agent masks as the tool does.
- **Screenshot masking by OCR** (`ScreenshotOCR`, stage 2): the
  simulator's picture has no DOM behind it, so its text is read off the
  pixels — `VNRecognizeTextRequest` on the device, accurate, without
  language correction (tokens aren't words), three readings a line, off
  the main thread — and every recognized string holding a token shape or
  one of the selected tab's secret env values (`SimulatorViewController.secretValues`,
  `ScreenshotMask.secretValues(of:)`) is boxed with stage 1's opaque
  boxes: the match's own rectangle where Vision gives one for the range
  (`boundingBox(for:)`), else its line's, padded by a fifth of its height.
  Best effort, and said so: the caption is "N regions hidden · read by OCR,
  may miss some" (a captioned thumbnail is never narrower than 120 pt, so
  the words wrap under a phone's portrait picture). When recognition
  fails, no picture leaves and why is said; ⌥-click takes it unmasked.
  No agent tool takes the simulator's picture yet; one would go through
  `ScreenshotOCR.masked` under `browser.agentScreenshotMasking`. The
  `simulator` scenario feeds a rendered picture to the camera's own
  `keepScreenshot`, since no device need be booted; CI's virtual Macs
  can't recognize text, so `ScreenshotOCRTests`' rendered picture skips
  there (the picture refused, as the rule says) and runs on a real Mac.
- **Per terminal tab**: each tab has a `BrowserWorkspace`, its pages as the
  browser's own tabs (strip under the toolbar; ⌘T ⌘W ⌘L ⌘R ⌘[ ⌘] ⌃⇥ ⌘1…9
  while the browser has the keyboard — and ⌘F ⌘G ⇧⌘G, a find bar over
  the page through WebKit's own find, and ⌘+ ⌘− ⌘0, the page's
  `pageZoom` in Safari's steps, kept per site in `AppEnvironment.defaults`
  (`BrowserZoom`, BROW-U12); target=_blank and window.open open a
  page, with WebKit's configuration so the opener keeps its handle). The
  column shows the selected tab's; a background tab's pages are parked in
  an off-screen window, so they keep running and an agent can still use
  them. The session keeps every page's address (not file: pages). A
  page's tab, right-clicked, has Reload, Duplicate, Copy Address (an
  isolated run's own clipboard), Open in Your Browser, Close Tab, Close
  Other Tabs and Reopen Closed Tab; the last ten pages closed are kept,
  memory only (`BrowserWorkspace.closedPages`), and ⇧⌘T while the browser
  has the keyboard opens the newest again (BROW-U7). Tabs aren't
  reordered by dragging yet.
- **Links**: ⌘-click in the terminal, Tab Info's and a pane's ports open
  here or in your browser by `BrowserLinks.Policy` — localhost and private
  addresses here by default. Here, a link takes the page showing only when it is on
  the link's scheme, host and port (or blank); else that site's open page
  shows, else a new one — `BrowserLinks.placement`, pure (BROW-U5). The empty column offers the tab's ports,
  followed while it shows (`followPorts(of:)`, BROW-U4).
- **Console**: an injected script reports console calls, uncaught errors
  and rejections; the strip at the bottom counts errors and opens the log.
  Open, it has level chips (Errors, Warnings, Info, Debug) and a text
  filter (`BrowserConsoleFilter`, pure), each line's time, a height dragged
  by its top edge (`BrowserConsoleHandle`, kept in `AppEnvironment.defaults`)
  and Preserve Log (`BrowserSession.preservesLog`): a new page's log goes
  on under a line naming it rather than starting empty. The page's 500
  newest lines are kept; a change reaches the text as lines added at the
  end and lines let go off the top (`BrowserConsoleFilter.update`), built
  again only when the filter or the page changes (BROW-U6). No JavaScript
  prompt: Web Inspector has one.
- **Reload on save** (off by default): an editor save, or the checkout's
  files changing under an agent, reloads a local page. A page's tab menu
  turns it on or off for that page alone (`BrowserSession.reloadsOnSave`,
  memory only), and `browser.reloadPatterns` names the files that matter
  (`BrowserReload`, pure: a name pattern, or a path matched at its end;
  the files are the saved one, or those whose entry in the changes moved
  since the last read, `changedPaths`). Only the showing page of the
  selected tab reloads; a dev server's own hot reload isn't detected.
- **Agents** (`BrowserBridge`, `BrowserMCP`): an MCP server (streamable
  HTTP, JSON answers) on 127.0.0.1, a random port, one path per pane —
  `/mcp/<the pane's OVERTERM_TAB_ID>` — so an agent reaches its own tab's
  browser. Each pane has a bearer token of its own (`PaneTokens`: 32 random
  bytes, made with its config, dropped when it closes), and a token opens
  only its own pane's path: any other is a 401 before a tool is reached
  (`BridgeServer.route`). The token is in no file: every config sits in
  one folder the same user can list, so a token there let an agent in
  worktree A read B's file and call B's Docker, Kubernetes or database
  tools — the window's confirmation naming B's checkout (Terraform
  analysis, D-15). The file's header is `Bearer ${OVERTERM_MCP_TOKEN}`,
  which Claude Code expands, and `OVERTERM_MCP_TOKEN` is in that pane's
  environment only (`BrowserBridge.environment(forPane:)`), with
  `OVERTERM_MCP_URL`, the pane's own address, for the agents that take a
  server another way — Codex, opencode, Gemini CLI (Agents, the bridge per
  agent); pi has no MCP. Every write an
  MCP call asks about says who asks — "Asked through MCP by Claude in the
  tab “…”" (`MCPAsker`: the call's pane as a task-local, its tab by
  `tab.terminals`, the agent by `tab.agent` or its process). Where it is
  asked is `MCPApprovals` (D-6 (b), P09): every agent write — Docker's,
  Kubernetes', the databases', Terraform's `tf_plan` and real `tf_test` —
  is a request held for the calling pane, shown as the sheet only when
  that pane's window is key in the active app; otherwise an Inbox card
  (`InboxModel.Entry.approval`: who asks, the scope, the whole detail, the
  name to type, Allow and Don't — Return answers nothing there) with the
  pane's tab marked waiting (`TabActivity.mcpAsked`/`mcpAnswered`) and a
  notification. The sheet comes when the tab is looked at
  (`showSelectedApproval`); an answer from either closes the other. The
  app never brings itself forward. Unanswered for `MCPApprovals.timeout`
  (ten minutes), the call ends in an error the agent reads. Every call a
  pane makes is kept, newest first and 50 a pane, by `MCPCallLog` — tool,
  arguments masked (`Secrets`) and cut, outcome, the answer's size, asked
  and allowed — in memory only, dropped with its pane; Tab Info lists a
  tab's, and Settings ▸ Agents shows every feature's switch
  (`AgentToolsSummary`) and whether the bridge serves. Left open: a same-user process outside a
  sandbox can read another process's environment (`KERN_PROCARGS2`), and
  so another pane's token; the sheet then names the pane it pretends to
  be. Each pane gets `OVERTERM_MCP_CONFIG`, a Claude Code
  config file (0600) written for it, and Overterm starts `claude` with
  `--mcp-config "$OVERTERM_MCP_CONFIG"`. Tools: navigate, snapshot (text and
  the controls, each with a ref), click, type, press, wait, screenshot,
  console, network, evaluate, back, reload, and the tabs (list, new,
  select, close). Ask Agent (✦) sends a page's address, errors and a
  screenshot the ⌘L way.
- **The snapshot** (BROW-G7, deepened by Stage 9): `BrowserAgentScripts`'
  prelude walks the document, each shadow root — closed ones too on
  macOS 27, in `BrowserAgentWorld` — and each same-origin frame (a frame
  from another site counted and said unread, with its host; depth 12, 200
  roots), and refs are found in all of them. Each control says its state
  — checked, unchecked, mixed, pressed, selected, expanded/collapsed,
  disabled, read-only, required, invalid, focused, in a component, in a
  frame — and a select its first 20 choices, the chosen marked (never a
  secret field's). Past 300 controls the rest are counted ("N more
  controls not listed"), and text past 8,000 characters says it was cut.
  `browser_press` and `browser_wait` are Stage 9's (below).
- **How a call that gets no answer ends** (MCP-U6): one rule for every
  feature. A call the agent made wrong — a missing or malformed argument,
  an unknown tool — is a JSON-RPC error (-32602); what the tool decided —
  the user declined or didn't answer, a setting refused it, nothing by that
  name, the server didn't answer — is a result marked `isError` with the
  sentence. `BrowserMCP.ToolError(message:)` is the first,
  `ToolError.result(message:)` the second (`ToolError.kind`); any other
  error a tool throws is an error result too.
- **A setting changed under a running agent** (MCP-U4): an agent reads
  `tools/list` once, when it connects, and the server says
  `listChanged: false` — a switch turned off is refused at the call but
  stays in its list; one turned on isn't seen until it connects again.
  `MCPToolListings` (memory only) keeps when each open pane last read the
  list and when each of `AgentToolsSummary.keys` last changed; a key
  changed after the oldest pane's read shows a note beside its setting
  (`MCPToolListings.note`) until every such pane has read the list again
  or closed. Announcing the change itself — a GET stream and
  `notifications/tools/list_changed` — is left for later.
- **One name a concept** (MCP-U7, `MCPArgumentAliases`, pure): a text
  filter, a count, a size and a statement had a name per group (`contains`,
  `grep`, `filter`; `limit`, `tail`; `max_chars`, `max_body_chars`,
  `max_bytes`; `sql`, `statement`). Before a call, another name of a group
  is read as the one the tool's schema takes — its own wins when both are
  given — and the server's instructions say so. Additive: no tool or
  argument renamed. Not folded: "only errors" (`errors_only`,
  `warnings_only`, `failing_only`, Docker's `level`), whose meanings
  differ; one name for those would be a breaking change.
- **The server's name** (MCP-U8): `overterm-browser` (`AgentLaunch.serverName`),
  from when it carried only the browser. Kept: Claude Code names each tool
  `mcp__overterm-browser__<tool>`, and people's permission rules and
  agents' habits use those names; an alias would list every tool twice.
  `initialize` gives `serverInfo.title` "Overterm", and the instructions
  open with what it carries for the pane (`serverIntroduction`, the groups
  `AgentToolsSummary` says are on; Activity's `port_`/`proc_` named).
  Renaming it is the owner's call at a version boundary, with a CHANGELOG
  line: the config key in `BrowserBridge`, the three agents' launch lines
  and every tool's qualified name change with it.
- **What a tool does to the world** (MCP-U9, `MCPToolAnnotations`, pure):
  one table classes every tool — reads, reads outside (a page, a cloud,
  GitHub), changes, destroys, acts outside — and `tools/list` lays MCP's
  `readOnlyHint`, `destructiveHint` and `openWorldHint` on each. Hints,
  not the guard: every write is still asked and refused by its setting.
  A tool not in the table gets MCP's defaults, and
  `MCPToolAnnotationsTests` fails until it is classed. The answers keep
  their shapes (plain text; the database's tables; Activity's JSON).
- **Where an agent's browser goes** (P11, D-4 (b); `AgentHosts`,
  `AgentHostGate`): the column shares one cookie store with the person, so
  an agent able to open anything could act wherever they are signed in.
  Agents keep to `browser.agentHosts` (held when edited outside; default
  this Mac's own — `localhost`, `127.0.0.1`, `[::1]`, `0.0.0.0`,
  `*.localhost`; `*.name`, `*` all). Any other http(s) host is asked
  through `MCPApprovals` — the tab and agent named, the URL without query,
  fragment or credentials — once a run and for every agent (the question
  says so): allowed, not asked again; declined, refused without asking,
  the agent reading why as a tool result (`AgentHostRefused`, not a
  protocol error). Two calls about one host wait on one question.
  `BrowserMCP` checks the URL before navigate and a new tab, the page's host
  before any tool reads it or acts on it (snapshot, click, type, evaluate,
  console, screenshot, reload; after a tab is picked; a tab closed), and
  lists other tabs' unlisted addresses without their query. For a call that
  can move the page — navigate, click, type, evaluate, back, reload, a new
  tab — and `AgentHosts.guardTail` (2 s) after it, the page it acts on and
  the pages that one opens are held (`AgentBrowser.holdAgentGuard`; holds
  nest, so concurrent calls keep it until the last ends): in
  `BrowserSession`'s navigation policy a main-frame navigation to a host it
  doesn't allow is cancelled before its request leaves (a link, a form's
  POST, a script, a server's redirect) and kept (`takeBlockedNavigation`);
  asked, a GET is followed in the page it came from, still held, so a
  redirect from there to a third host is stopped and asked too (three at
  most); anything else is left to the agent to do again — nothing was sent.
  What it doesn't cover, said plainly: a page that navigates on its own
  later than the tail sends that request — the next read asks before the
  agent sees the page; and only the top-level page is held — a frame's,
  a `fetch`'s or an image's request from an allowed page goes out unasked
  (a content rule list per call would be the next step). The person's own
  loads (`BrowserSession.load`: the address bar, a terminal link, a
  restored page) are never held, nor their other pages; a click of theirs
  on the page an agent is acting on, within its call and tail, is held as
  the agent's would be. Pages on no host (file:, about:, data:) are never
  asked. Scenario `browserHosts`.

## API client (⌥⌘R, sidebar)

Bruno's collections, sent and tested beside the terminal (the rail's ⇄,
View ▸ API Client; off entirely with Settings ▸ API Client). The point is
that it is **Bruno's files**: a collection is a folder with `bruno.json`,
its requests `.bru` files committed with the code, and the same collection
opens in Bruno and runs under `bru run` — nothing of Overterm's own on disk.

- **The format** (`BruFile`, `BruRequest`): blocks — `name { … }`, or
  `name [ … ]` for a list — and whatever is between them, kept as read. A
  file read and written back with nothing changed is the same bytes; an
  edit rewrites only its block, laid out as Bruno's writer lays it (two
  spaces in; every line of a text block indented, empty ones too), so the
  diff is the edit. A new block goes where Bruno's writer puts it
  (`BruFile.order`). Requests, `folder.bru`, `collection.bru` and
  environments are all this one format.
- **A collection** (`BrunoCollection`): found under the checkout (four
  folders down at most, never in node_modules, never inside another);
  its tree in Bruno's sidebar order — folders first, each list by `seq`
  then name; `folder.bru` names and orders a folder; `bruno.json`'s
  `ignore` honoured.
- **Variables** (`APIVariables`): runtime over request over folder over
  environment over collection, as Bruno's docs layer them;
  `{{process.env.X}}` from the collection's `.env` first; `{{$guid}}` and
  the like fresh each send; an unknown name left as written, so it shows
  in what was sent (and the timeline names it). **Secrets** — the names an
  environment lists under `vars:secret` — live in the keychain
  (`KeychainSecretStore`), never in the file, as Bruno keeps them in its
  app data; an isolated run gets a store that forgets.
- **Sending** (`APIRequestPlan`, `APIClient`): the plan is pure — the
  collection's, each folder's, then the request's headers (the nearest
  wins, case aside), auth from the request or inherited from the nearest
  folder that sets one, every body Bruno has — so tests and Copy as cURL
  see exactly what Send would. AWS Sig v4 is signed in the plan, last,
  over its headers and body (`APIRequestPlan.signAWS` through `S3Signer`,
  the path encoded twice but for S3; `Context.signedAt` fixes the moment
  for tests; a profile isn't read from `~/.aws` — API-G4). Digest, NTLM
  and OAuth 2 are kept in the file and say "run with bru". One `URLSession` per collection keeps
  its cookies together; its delegates are plain classes, called on the
  session's queue (CLAUDE.md). A body is read as it comes
  (`bytes(for:)`): a `text/event-stream` response's events
  (`APIEventParser`, the HTML standard's rules) are handed on one by one
  (`onEvent` → `APIWorkspace.streaming`, the response pane's live list),
  with the time to the first; Stop ends it, the events that came kept as
  the response (`streamEnd`), which then has an Events tab (API-G11).
  WebSocket requests are a later step. A collection's cookies are listed
  by name and domain in a request's … menu — one deleted, or all — and
  the `Cookie` header the session added is the timeline's
  (`APIResponse.sentCookie`, API-G6).
- **Scripts and tests** (`APIScriptRuntime`, `APIScriptPrelude`,
  `APIExecution`): each script in a fresh JavaScriptCore context on a
  queue of its own, with JSC's execution time limit (looked up with
  `dlsym` — it is only in the private headers) so a loop that never ends is
  stopped, not the app. The prelude is Bruno's API — `bru`, `req`, `res`,
  `test` (async ones awaited), a Chai-style `expect`, `assert` — over JSON
  handed in and read back. A run is Bruno's: pre-request scripts on the
  request as written (variables filled in after them), the request as they
  left it, `vars:post-response`, post-response scripts, the assert block,
  tests — "sandwich" or "sequential" as `bruno.json`'s `scripts.flow` says.
  `require` of an npm package says to use bru, and so does any `bru.*`
  call Overterm lacks (API-G5: `sendRequest` and `runRequest` and the
  cookie jar throw, the global environment's getters and setters and an
  unknown name warn once, `sleep` returns at once saying it didn't
  wait); with bru installed, the
  Runner's Run with bru runs the same in a terminal tab.
- **In the editor** (`APIRequestModel`, `APIRequestView`,
  `EditorViewController+API`): a request `.bru` opens as a request over its
  text, as Markdown's preview does — the eye shows the text. The file stays
  the editor's buffer: every edit in the request view is a minimal edit to
  its text, through the text view, so ⌘S, undo, the unsaved mark and an
  agent's rewrite on disk work as for any file. The URL's query and the
  params are kept in step; `:name` segments are the path params.
  `folder.bru` and `collection.bru` open as the request's tabs that apply
  (`APIRequestModel.kind`, `APIFileKind`: headers, auth in `auth { mode: }`,
  vars, scripts, tests, docs), an environment as a table
  (`APIEnvironmentModel`, `APIEnvironmentTable`, pure): a variable marked
  secret has its value moved to the keychain store at once and only its
  name in `vars:secret`; the eye shows the text of each.
  The response's body is shown by what it is (`APIResponse.bodyKind`: the
  media type, else the first bytes) — text with AppKit's find bar
  (`APICodeView.findable`, Edit ▸ Find…), an image, a PDF (PDFKit), or a
  note with the size of bytes that aren't text; Save Body As… writes the
  bytes as they came (`writeBody`), never the indented text. Each
  response is kept for the session (`APIHistory`, `APIHistoryEntry`,
  API-G3): the last 20 a request, bodies cut at 200,000 characters, in
  memory only (`APIWorkspace.responseHistory`, following a rename); the
  response bar's clock compares one with the latest by `LineDiff.unified`.
- **The panel and the Runner** (`APIWorkspace`, `APIPanelView`,
  `APIRunner`): one workspace per window, following the checkout the
  selected tab shows, reading the disk only while its panel is on screen
  (`updateAPIVisibility`). A run of the collection or a folder goes to the
  right-hand pane's Runner tab — the slot the changes and the browser share
  — with `setNextRequest`, skip and stop honoured and a thousand steps at
  most. Its options row (`APIRunner.Options`, API-G8) stops at the first
  failure, pauses between requests and goes round the list up to 100
  times (each round its own rows; `setNextRequest` jumps within its
  round); an agent's `api_run` takes none of them. Copy Report gives the
  run as Markdown or JUnit XML (`APIRunReport`): statuses, times and
  failing tests, never a URL or a body, every secret masked. A data file
  feeding each round's variables is a later step.
- **Importing** (`APIImport`, `OpenAPIImporter`, `PostmanImporter`,
  `HTTPFileImporter`, `CurlParser`, `APIDiscovery`): each importer makes
  an `APIImport`, written as the checkout's collection (`bruno/`) or as a
  folder of the one it has, its environments added and none replaced.
  YAML is read by the editor's tree-sitter grammar (`YAMLReader`). The
  panel offers what it finds: documents in the checkout, and the API the
  selected tab serves, asked for at the paths frameworks publish their
  OpenAPI document at (localhost only; Settings can turn it off). Update
  from OpenAPI (`OpenAPIUpdate`, API-G13) reads a document again against
  the picked collection, matching requests to operations by method and
  path (parameters as `{}`): what is new is added to the folder named
  after the document, nothing there is written over, and what differs
  or is gone is said in the import's strip. Insomnia, HAR and Postman
  environments are later steps.
- **Agents** (`APIMCP`): the browser's MCP server carries the API client's
  tools too — `api_collections`, `api_send`, `api_request`, `api_run` —
  about the agent's own tab's checkout (`agentAPI(forPane:)`). The server
  runs while either tool set is given (`BrowserBridge.update`). The
  response's ✦ hands a request and what came back to an agent.
- **Production** (API-G1, #20; decision D-3 (b), Kubernetes' model):
  an environment is production by its name — `APIEnvironmentClass`,
  over the shared rule (`ProductionNames`), a space a word break — or marked so by hand in the environment menu,
  which only raises. The mark lives in Overterm's folder
  (`APIEnvironmentMarks`, `AppEnvironment.apiEnvironmentsFile`), by the
  collection's and the environment's names so it holds in every worktree;
  the collection's files are never written for it. The address bar says
  PRODUCTION beside the chip. A person's request that isn't GET, HEAD or
  OPTIONS, and a run of a folder or of anything that changes something,
  is asked on production with the environment's name typed
  (`APIWorkspace.send`, `confirmRun` — the runner's Run Again too), then
  sent to the environment asked about; a gRPC call is asked there every
  time, its method saying nothing of whether it writes (`sendGRPC`,
  `grpcQuestion`); elsewhere nothing is asked. An
  agent's call goes through `APIAgentGate` (pure): GET, HEAD and OPTIONS
  go, every other method and every `api_run` is asked through
  `MCPApprovals` naming the tab, the agent and the environment;
  production is refused — the agent reads why, nothing is sent — unless
  `api.agentProduction` (off, held when edited outside) lets it ask, and
  then every call is asked, the name typed.
  The window has one Runner: an `api_run` while a run is going on is
  refused (`APIMCP.runBusy`), before it is asked and again after — it
  never cancels the user's (API-G9).

### GraphQL

Bruno's GraphQL requests (`meta type: graphql`, `body:graphql` and its
vars) are sent as JSON as they were; what was added is the schema
(`GraphQLSchema`, pure). It is read by introspection — GraphiQL's query,
sent with the request's own URL, headers and auth (`APIWorkspace.loadGraphQLSchema`)
— kept per endpoint for the session, and shown in a Schema tab
(`GraphQLSchemaView`). The query completes from it (`APICodeView.complete`,
AppKit's completion with nothing picked first): the place of the caret is
read from the text alone — the type at each `{`, a field's parentheses, a
type after `on` or a variable's colon — strings and comments skipped, so a
query that doesn't parse yet still completes. Prettify lays the query out
(`GraphQLFormat`, pure: tokens kept, only the space between them and
GraphQL's ignored commas changed — a field a line, arguments ", " apart)
and indents the variables (API-G12).

### MCP servers

MCP Inspector's work beside the editor. Servers come from the agents'
configs, read never written (`MCPServerConfig.discover`): the checkout's
`.mcp.json`, Claude Code's `~/.claude.json` (the user's, and this
checkout's under `projects`), Codex's `~/.codex/config.toml` (`TOMLLine`,
as much TOML as those tables use); `${VAR}` and `${VAR:-default}` expanded;
opencode's `$XDG_CONFIG_HOME/opencode/opencode.json(c)` (`mcp`: `local`
with its `command` array, `remote` with `url` and `headers`; `{env:VAR}`),
Gemini CLI's `~/.gemini/settings.json` (`mcpServers`: `httpUrl`, `url`,
`command`; `$VAR` and `${VAR}`, an unset one left as written).
Servers added here are Overterm's (`MCPAddedServers`, `API/MCPServers.json`
in its folder), their headers' and env's values in the keychain — and
nothing goes into a Bruno collection, which has no MCP request. The
client offers roots when there is a checkout and answers `roots/list`
with it; a server's `notifications/*/list_changed` reads the inspected
server's lists again (API-G14). Sampling and elicitation, answered by
hand, and OAuth are later steps; any other request is refused.

`MCPClient` (an actor) is JSON-RPC 2.0 over stdio (a process run with the
user's shell environment, ended at quit), Streamable HTTP (its
`Mcp-Session-Id`, answers as JSON or an event stream) or the 2024 SSE
transport; `initialize`, then what `capabilities` says the server has. An
event stream is read by `SSELines`, which keeps the empty lines that end
events — `AsyncBytes.lines` drops them. A request unanswered in 60 s fails.
`MCPInspector` (the API workspace's) lists tools, resources (and templates)
and prompts, calls a tool with JSON arguments started from its input schema,
logs every message and stderr; a flat schema's arguments are a form over that
JSON (`MCPArgumentForm`, pure: strings, numbers, booleans, enums of strings —
anything deeper keeps the JSON editor), and Call checks required arguments
and the top level's types first (`argumentProblems`); `MCPPageView` is the right-hand slot's page.

### gRPC

Bruno's gRPC request (`meta type: grpc`; `grpc { url, method, methodType,
protoPath, auth }`, `metadata`, a `body:grpc { name, content }` a message —
`BruFile.setBlocks` keeps several blocks of one name, and a content always in
triple quotes, as Bruno writes it). No gRPC library:

- **`Protobuf`** (pure): the wire format; FileDescriptorProto and
  FileDescriptorSet read into a `Registry`; a message as proto3's JSON to
  bytes and back by its descriptor — 64-bit numbers as strings, enums by
  name, bytes in base64, maps, oneofs, Timestamp, Duration, the wrappers,
  Struct/Value/ListValue — and a skeleton to start a message from.
- **`GRPCConnection`**: HTTP/2 on swift-nio-http2 — a stream a call, the
  HEADERS with `te: trailers` and the metadata, a DATA frame a message with
  gRPC's five-byte prefix, the status in the trailers (or the headers alone,
  trailers-only). TLS by ALPN h2, h2c to a local server; `grpc://` and
  `grpcs://` as Bruno reads them. Messages are handed on as they arrive.
  A call says `grpc-accept-encoding: gzip`, and a message compressed so
  is unpacked (`GRPCCompression`, pure: RFC 1952's wrapper, raw DEFLATE by
  Compression, 64 MB at most; API-G10) — any other encoding is named.
- **Where methods come from**: the collection's `.proto` files (the
  request's `protoPath`, else bruno.json's `protobuf`) compiled by the
  `protoc` on this Mac (`GRPCProtoc`, not shipped), else the server's
  reflection, v1 then v1alpha (`GRPCReflection`; what the files import asked
  for by name).
- **`GRPCPlan`** fills variables as an HTTP request's plan does; the
  collection's and folders' headers become metadata, and the auth
  (inherited too) a header. **`GRPCRequestView`**: the method picker, the
  messages, metadata, auth, docs; the status, every reply, headers and
  trailers. One message for a unary call or a server stream, all of them
  for a client or bidi stream (sent, then the stream half-closed).
- **Tested** against `E2EGRPCServer` (h2c, `Fixtures/grpc/shop.proto`'s
  service with its descriptors embedded, reflection v1 and v1alpha) and
  `E2EMCPServer` (a stdio script, a Streamable HTTP server) — the
  `apiGraphQL`, `apiMCP` and `apiGRPC` scenarios.

## Notes (⌥⌘N, sidebar)

A notes vault beside the terminal: a folder of Markdown that is an
Obsidian vault as it is — the same folder opens in Obsidian, on the phone
through iCloud, and here (Settings ▸ Notes names it; empty is "Overterm
Notes" in iCloud Drive; the panel's header switches between the vaults
Obsidian lists in its `obsidian.json`). Overterm keeps nothing of its own
in it, and `.obsidian/` is read for where things go, never written. Beside that one
vault, a checkout's `docs/` can be opened as a second, clearly labelled
one (below).

- **Writing** (`NoteWriting`, `NoteSlashCommands`, `NoteFolding`, pure): Return
  in a list, task or quote line begins the next item (a number one more, a
  task's box empty), an empty item ends the list; a URL pasted over a
  selection is `[selection](url)`; Bold, Italic and Toggle Task (Markdown)
  are the editor's commands (`editor.markdownBold`…, `NoteWriting.emphasis`,
  `toggleTask` — Obsidian's toggle; no key by default, ⌘B being Toggle
  Sidebar; NOTE-G3), in any Markdown file. `/` at a line's start offers what can go
  there — headings, lists, a callout, a fenced or runnable block, a table, a
  notes table, the date — through the note completion's list. In the
  properties block (`NoteCompletion.isInFrontmatter`, an unclosed one too)
  it completes the keys the vault's notes use (`NotesIndex.propertyKeys`)
  and tags in `tags:`, links still; `#` and `/` are YAML's there (NOTE-G11).
  Fold Heading
  (⌘K) hides a heading's lines in Live Preview: `.noteFolded`, no glyphs,
  and `EditorLineHeight` gives a line all folded no height; the heading
  underlined dotted, the fold kept by the heading's level, text and
  occurrence, opened when the caret goes in.
- **Runnable blocks** (`NoteRunbook`, pure): a `bash`/`sh`/`zsh`/`shell`
  block — `console`'s `$ ` lines — has ▶ Run in terminal in the reading
  view, and ⌘K's Run Code Block in Terminal runs the one at the caret. The
  command is shown whole and asked about, naming the tab, Return on Cancel
  (`runNoteCommand`), then typed into the selected tab with Return.
- **Notes tables** (`NoteQuery`, pure): a ```dataview block, Dataview's
  language as far as a table over properties needs — `TABLE [WITHOUT ID]
  fields [AS "title"]` or `LIST`, `FROM "folder"`/`#tag` with AND/OR,
  `WHERE` (= != < <= > >=, `contains`, `!`, AND, OR, parentheses), `SORT`,
  `LIMIT` — run over the index as the payload is made (`queries`, by the
  fence's line) and drawn by the page, a note's name its link; 500 rows at
  most. The same block reads in Obsidian with the plugin.
- **The files** (`NotesVault`, `NoteFiles`): every read and write goes
  through `NSFileCoordinator`, so a write never lands in the middle of a
  sync or of Obsidian's own; a file iCloud hasn't downloaded (a
  `.Name.md.icloud` placeholder) is listed under its real name and fetched
  when opened. The tree is Obsidian's order — folders first, names as
  Finder sorts them — without hidden files and "Excluded files".
  `ObsidianSettings` reads `app.json`, `daily-notes.json` and
  `templates.json`: where new notes and attachments go, Markdown links or
  wikilinks, the "New link format", strict line breaks, daily notes and
  templates (moment.js formats, `MomentFormat`).
- **A note** (`NoteParser`, pure): frontmatter (through `YAMLReader`),
  `[[links#heading|alias]]`, `#^blocks`, embeds, Markdown links into the
  vault, tags by Obsidian's rule, headings, tasks with the range of their
  status character — nothing from code. Ranges are UTF-16, as the editor
  counts; the text is parsed as a native `NSString` and code ranges are
  binary-searched (agents' transcripts are 2.6 MB notes).
- **The index** (`NotesIndex`, `LinkResolver`): a value built off the main
  thread, the notes whose date is unchanged kept. A link means what
  Obsidian decides: a path from the note's folder, then the vault's root,
  then a name — the closest file with it, in the note's own folder, else
  the shortest path. Backlinks, tags (nested ones counted for their
  parents), tasks and unresolved links are lookups.
- **`NotesModel`** is one for the app — the vault isn't a checkout's — and
  reads only while some window shows the panel, or when something needs
  the index now (a note open, ⌘F, an agent): `whenLoaded`. Obsidian's
  settings are read again with every reload; its workspace file, rewritten
  on nearly every click, wakes nothing.
- **A checkout's docs as a second vault** (NOTE-N10): beside the one
  vault, the Notes panel's header offers the selected tab's checkout's
  `docs/` folder ("This Checkout"), opened as a vault of its own —
  `NotesModel.docs(of:)`, one model a folder for the app, made only for a
  folder that is there (never created), never the setting's and never
  switched by it (`settingsChanged` leaves it), read through `NoteFiles`
  with the same index and `LinkResolver`: wikilinks, backlinks, outline,
  tags, the reading view and the graph. The window's choice is
  `NotesVaultChoice` (memory only; the app's vault untouched by it), the
  panel and the graph (`NotesGraphHost`) follow it, and only the vault on
  screen reads for that window. The header labels it "<checkout> docs"
  with a book, and drops Today's Note, which is the app vault's. A
  Markdown file in an opened docs vault is a note in the editor
  (`NotesModel.owning`), its links resolved in that vault. Overterm writes
  nothing of its own there — no `.obsidian/`, no index; the only writes
  are the person's own (an edit, New Note, a rename and the links it
  rewrites, a move). Agents' notes tools stay on the app's vault: a
  checkout's docs is off for them (its files are the checkout's, which the
  agent reads as files anyway).
- **Reading view** (`NoteReaderView`, `Resources/notes`): a WKWebView with
  markdown-it, DOMPurify, KaTeX, highlight.js and mermaid, bundled, pinned
  and SHA-checked (`Scripts/fetch-notes-web.sh`). Swift resolves every link
  and cuts every embed (`NoteRenderPayload`, `NoteSections`); the script
  only draws and posts back what was clicked. The page loads only through
  `overterm-note:` — the app's files and the vault's, a path leaving either
  refused — and a note's HTML is sanitized, because the page talks back to
  the app. DOMPurify drops any attribute value with `-->` in it: a mermaid
  diagram's source is kept in a table, not an attribute. Nothing remote
  loads: the policy has no `https:` (a note's image on a server told it
  the reader's address and when the note was read). A remote image's place
  is a Load button — the app fetches it (`NoteRemoteImage`: no cookies, an
  image, 20 MB at most; an isolated run only from this Mac) and hands it
  back as `data:` —, every one of them as the note draws with
  `notes.remoteImages`; a remote video or audio is a link to the browser.
  The vault's own audio and video embedded (`![[clip.m4a]]`) is a player
  (NOTE-G4), served by `NoteResources` by byte ranges
  (`NoteResources.byteRange`, 206) as a player asks; a PDF embed and
  `.canvas` files are still links. View ▸ Notes ▸ Print Note… and Export Note as PDF… (`notes.print`,
  `notes.exportPDF`, no key; NOTE-G13) print this page —
  `EditorViewController.printNote`: the reading view switched to first and
  waited for, WebKit's `printOperation`, a PDF in pages by the print
  system's save; `reader.css`'s `@media print` puts ink on white whatever
  the theme.
- **Live Preview** (`NoteLivePreview`): the note's own text, styled with
  attributes — nothing inserted. Markup carries `.noteHidden`, which the
  layout manager's delegate (`EditorLineHeight`) lays out as nothing, on
  every line but the ones the selection touches; in Live Preview the same
  delegate makes each line as tall as its largest font. Boxes, dots, quote
  bars and rules are `.noteDecoration`, drawn by `CodeTextView`; links carry
  `.noteLink`/`.noteURL` for a click. An attribute, not a list of ranges:
  it moves with every edit. The caret moving restyles the lines it left
  and the ones it is on.
- **Writing** (`NoteRename`, `NoteEdits`, `NoteTemplate`, `NoteAppend`):
  a rename writes again only the links it would break, in the shape they
  were written; a task ticked anywhere is its `[ ]` in the text (the open
  buffer's, else the file's); templates, daily notes, pasted images,
  terminal text and branch notes go where Obsidian's settings put them.
  The + menu's New Note from Template lists the templates folder from the
  index (`NotesModel.templateNotes`, no read) and fills the one picked as
  Insert Template does; a branch note starts from the note
  `notes.branchTemplate` names, `{{branch}}`, `{{repo}}` and `{{checkout}}`
  filled in (`BranchNote.text(…template:)`, read off the main thread),
  else Overterm's own properties (NOTE-G9). View ▸ Notes ▸ Previous and
  Next Daily Note (`notes.previousDaily`/`nextDaily`, no key; NOTE-G8) step
  from the daily note open — else today — to the nearest the vault has:
  `DailyNotes` (pure) reads which paths are daily notes, by the folder and
  format strictly, from the index's paths, nothing read.
- **Quick Note** (`QuickNote`, pure; `TerminalWindowController+QuickNote`,
  NOTE-N4): View ▸ Notes ▸ Quick Note… and ⌘K, no key by default
  (`notes.quickNote`), open a one-line field in a popover over the
  selected pane. Return puts the line at the end of today's note — or,
  when the tab is in a checkout, its branch note (`branchNote(in:)`, made
  the first time) — as a list item, `- [ ] ` when Task is ticked, under a
  `#### <time>` heading in the vault's time format; today's heading names
  the tab's checkout and branch. A second line in the same minute and
  place joins the heading above it. The write is `appendToNote`'s, the
  same as terminal text's: the note's open buffer (an undoable edit), else
  the file through `NoteFiles`; the note isn't opened and the keyboard goes
  back to the terminal. The last choice of note and Task is kept for the
  window's session, nothing of it on disk.
- **Drawings** (`DrawingFile`, `DrawingView`, `EditorViewController+Drawing`):
  Excalidraw, in Obsidian Excalidraw's own file, so a drawing made in either
  opens in the other. A `.excalidraw.md` is markdown: the frontmatter and
  anything written above `# Excalidraw Data`, the text elements under
  `## Text Elements` (search and links see them), the plugin's other
  sections, then the scene under `## Drawing` — JSON, or lz-string's base64
  in lines of 256 (`compressed-json`) when the plugin's "compress" is on.
  Only the text elements and the scene are ever written again; every other
  byte is kept (`DrawingFileTests` round-trips the plugin's file). New
  Drawing reads the plugin's `data.json` for its folder, name, template and
  compression, and never writes `.obsidian/`.

  The canvas is a WKWebView (`Resources/notes/draw.html`) running
  Excalidraw 0.18 offline: Excalidraw is ESM that imports bare packages, so
  `Scripts/fetch-excalidraw.sh` bundles it with React and lz-string into one
  script (esbuild; every package pinned with its hash in
  `Scripts/excalidraw/package-lock.json`, mermaid and the other locales left
  out, the 12 MB Chinese font left out) into `Resources/notes/excalidraw`.
  A change on the canvas goes back as the scene's text, the editor writes it
  into the buffer (`replaceText`, as a `.bru` request does) and saves a
  second later: a drawing has no Save to forget. A change on disk (Obsidian,
  an agent) is redrawn. ⇧⌘V shows the text. View ▸ Notes ▸ Copy Drawing
  as PNG / SVG and Export Drawing… (`notes.copyDrawingPNG`…, no key;
  NOTE-G12) take Excalidraw's own `exportToBlob`/`exportToSvg`, light with
  its background, through `DrawingView.exportImage`
  (`callAsyncJavaScript`); Excalidraw's own Export and Save as Image are
  hidden — they save through downloads the page has none of.

  A note embedding a drawing (`![[Board.excalidraw]]`) shows its picture:
  Swift hands the reading view the scene (`NoteRenderPayload.drawings`), and
  the page loads Excalidraw the first time it needs it and draws it with
  `exportToSvg`.
- **Agents** (`NotesMCP`): `notes_search` and `notes_read` beside the
  browser's and the API client's tools on the same MCP server, read-only,
  naming only the index's notes. Settings ▸ Notes ▸ "Agents can read the
  notes". `notes_draw` (Settings ▸ Notes ▸ "Agents can add drawings") is the
  one tool that writes: a new drawing, never over a file, from Excalidraw's
  element skeletons, converted by Excalidraw itself on a page no window shows
  (`DrawingConverter`) and opened in the front window's editor.
  Every tool keeps to the folders Settings ▸ Notes ▸ "Folders agents can
  read" opens (`notes.agentFolders`, held when edited outside; NOTE-G5,
  D-47): `NotesAgentScope` (pure) allows a path as written — no `..`,
  inside a listed folder, case ignored — and as the disk resolves it, its
  symlinks and the folders' own followed, so a link in an open folder to a
  closed note is refused; a note whose properties say `agents: false` is
  never handed on — checked on the index and again on the text read, which
  an iCloud placeholder was indexed without. A closed note is answered as a
  missing one and never named in search results or a note's "Links to" and
  "Linked from" lists (an open note's own text goes as written, its
  `[[links]]` too, but what looks like a credential masked —
  `NotesMCP.masked`, `notes_add`'s masking — in a read, a search's lines and
  a branch note's tasks); a volume that is case-sensitive is compared exactly; `notes_branch` asks the folder
  before the index; `notes_draw` writes only into an open folder, the drawing's own path
  checked before it is converted and again once named. `*` is
  the whole vault — the setting's default, so an install from before keeps
  what it had — and a fresh install starts with `Branches` alone
  (`FreshInstall.agentNoteFolders`, written once by
  `FreshInstallSetup.chooseAgentNoteFolders`, never over the person's own
  value). What a tool returns still leaves through the agents' one text
  gate (`AgentText`), secrets masked.
  `notes_add` (NOTE-N2, D-14 (b); Settings ▸ Notes ▸ "Agents can ask to change
  the vault — new notes only", `notes.agentWrites`, off by default and held when edited outside)
  is the second tool that writes: a new Markdown note, asked every time
  through `MCPApprovals` — the calling pane's sheet or Inbox card — with its
  title, folder and first lines (`NoteAddition`, pure: the name from the
  title, never a path; what looks secret masked by `Secrets` before it is
  shown or written; a header of properties — `added-by`, `checkout`,
  `branch`, `added` — from the pane's agent, `GitMCP.scene` and its HEAD).
  Only into a folder open to agents (the first the setting lists by
  default), its path checked before asking and again once named; written by
  `NoteFiles.add`, which refuses a file that is there, here or in iCloud.
- **Elsewhere**: ⌘F lists notes after the checkout (`NotesSearch`: a
  coordinated read that never asks iCloud for a note — `readIfDownloaded`;
  a note only in iCloud, a placeholder or a dataless file, is counted and
  said under the chips and in `notes_search`'s answer, NOTE-G7); the
  Graph View (`NotesGraph`, deterministic force layout off the main thread)
  joins the right-hand slot; the panel's lower half is backlinks, outline,
  tags and tasks (`NotesDetailView`); the backlinks pane says too what the
  note links to — the notes, then the names no note has yet, "not written
  yet" with Create (`NotesIndex.outgoing`, from the index;
  `NotesModel.createLinkedNote`, where a click on the link would write it;
  NOTE-G1). The vault's tasks have a filter field (`NotesTaskGroups.filtered`:
  a task's words, or its note's title or path), and a task's row shows its
  date as the Tasks plugin (📅 ⏳ 🛫 ✅) or Dataview (`[due:: …]`) writes it,
  overdue in orange (`NoteTaskDates`, pure; NOTE-G10).
- **The branch note** (NOTE-N1): `Branches/<repo>/<branch>.md`
  (`BranchNote.path`, `<repo>` the main checkout's folder) is the task's
  context. `BranchNotes` (`Sources/Overterm/Tasks/`) holds which branches
  have one and each one's open tasks — taken from the index the vault
  already loaded (`installBranchNotes`, a sink on `NotesModel.index`), never
  a read of its own, so a vault nothing has loaded marks nothing yet — and
  each worktree's repository from the windows' worktree lists. Overgit's
  worktree row and the strip (the selected tab's branch) mark it with its
  open tasks and open it; the row's menu makes one. New Task offers the
  note as the agent's first prompt (`BranchNoteBrief`: its Brief section,
  else the note without frontmatter and title), filled only when pressed;
  the Pull Request pane lists its open tasks; `notes_branch` gives the
  calling pane's agent its checkout's note, as data, with its open tasks.
  Reads go through `NoteFiles`; nothing is written but by Open Branch Note
  and Save Session to Note.
- **A session's result** (NOTE-N3): Save Session to Note — an agent tab's
  menu, its Agents card's menu, ⌘K — writes a new note,
  `Sessions/<repo>/<branch> <yyyy-MM-dd HHmm>.md` (numbered, never over
  one), on the person's command only: the task (its record's text, quoted),
  the branch, its base and pull request, its commits and changed files
  against the merge base with the worktree list's base (uncommitted and
  untracked included; 100 commits and 200 files at most), and the cost from
  the agent's own log as Tab Info reads it — Claude Code's transcript,
  Codex's rollout, an estimate at list prices said so; any other agent's
  "not read". `SessionNote` (`Sources/Overterm/Tasks/`, pure) makes the
  path, the text and the branch note's line, which goes at the end of that
  note's `## Sessions` (made when missing; the note made as Open Branch
  Note makes it) — in its buffer when it is open, else through `NoteFiles`
  (`TerminalWindowController+SessionNote`). Everything is read locally and
  sent nowhere; what the agent last said isn't included — what a session's
  last message gives was never checked.

## Database (⌥⌘B, sidebar)

A database client beside the terminal, DataGrip's work in the sidebar and
the editor: PostgreSQL, MySQL, MariaDB, SQLite, DuckDB, Kafka, Redshift, ClickHouse, BigQuery,
Redis, MongoDB and Amazon DocumentDB, DynamoDB, InfluxDB, Neo4j, Oracle, Prometheus, Loki and Tempo, and Elasticsearch and OpenSearch (Settings ▸ Database turns it off; its rows fetched and asking before a
destroying statement are there too).

- **Connections** (`DatabaseConnection`, `DatabaseStore`): a name, a kind,
  host, port, user, database, an SSL mode as libpq names them, SQLite's
  file, BigQuery's project, location and how it signs in (a service
  account's key, or `gcloud` on this Mac), read-only. `connections.json` in
  Application Support/Overterm/Database holds them; **a password or a
  service account key is never in it** — the login keychain holds it
  (`KeychainDatabaseSecrets`, account `<id>|password`), and loses it with
  the connection. An isolated run keeps secrets in memory.
- **Drivers** (`DatabaseDriver`): one actor a connection, the same four
  things each — a statement (columns, types, rows as text, the row limit
  kept and whether there were more) and the catalog (schemas, tables, a
  schema's every column, at once, for the tree and completion).
  PostgreSQL and Redshift are PostgresNIO: results come binary even for a
  simple query, so `PostgresText` says each type as psql would; an empty
  read's columns are asked of a temporary view. MySQL is MySQLNIO, reads as
  simple queries (text), writes as queries (rows changed). SQLite is the
  system's libsqlite3; DuckDB its own release's library (DuckDB, below). ClickHouse is HTTP (JSONCompact; the server stops at
  the limit). BigQuery is REST (`jobs.query`, its results until done), the
  service account's JWT signed with swift-crypto's RSA. Read-only is the
  database's own where it has one, and refused before sending everywhere.
- **The model** (`DatabaseModel`, `DatabaseSession`): one for the app; a
  session a connection, opened when the panel or a console needs it — a
  statement run while it opens waits for that; tables and columns read a
  schema at a time, as the tree opens or completion asks; the history —
  every statement's password literals masked as it is kept, whoever ran it
  (`OpsText.maskSecrets`: SQL's `PASSWORD '…'` and kin, Redis's `AUTH`,
  `HELLO … AUTH`, `CONFIG SET requirepass`, `ACL SETUSER`'s `>pass`,
  MongoDB's `pwd:` and `db.auth`), an older file masked at load, the file
  0600. A statement that destroys is asked with the connection's name and
  where it is, every character shown (`SQLConsole.destructiveQuestion`), as
  an agent's write is.
- **What agents may do, a connection at a time** (DB-G3,
  `DatabaseAgentAccess`): off (never listed nor named), schema only (the
  catalog and a bucket's listing), read, or ask every time (each query,
  file read and server read asked — `DatabaseMCP.allowRead`, nothing to
  type); unset, production asks and any other reads. Settings ▸ Database's
  switches stay over it. `db_query`'s rows mask columns named like secrets
  (`Secrets.isSecretColumn`) unless the connection's `agentSeesSecrets`,
  and the answer says it is a guess by name.
- **Explain** (DB-G5, `QueryPlan`, pure; `SQLConsole.explain`,
  `QueryPlanView`): the console's Explain menu on PostgreSQL, MySQL,
  MariaDB, SQLite and ClickHouse — `EXPLAIN`, MySQL's `FORMAT=TREE`,
  SQLite's `EXPLAIN QUERY PLAN` — the answer read as a tree (SQLite's rows
  by parent, a text plan by its indentation, MariaDB's table a row a line)
  in a tab of its own, Copy Plan. Explain Analyze (PostgreSQL's
  `ANALYZE, BUFFERS`, MySQL's, MariaDB's `ANALYZE`) runs the statement, so
  it is always asked — destructive for a write, refused for one on a
  read-only connection, the name typed on production. A Slow Queries row's
  Explain in Console puts its normalized text in the console, said so.
- **Looking into a result** (DB-G6, `ResultInspection.swift`, pure; the
  grid's `search` and `selectionChanged`): Load N More runs a cut read again
  for another row limit's worth (`SQLConsole.loadMore`, `nextLimit`; a read
  only, never over unsaved row edits), said in its tooltip; the status
  bar's search keeps the fetched rows holding every word
  (`ResultSearch`), never asking the database; the selection's count, and
  the last clicked column's sum and mean when its values are numbers
  (`ResultSelection.summary`); the inspector beside the grid reads the
  selected row whole, JSON laid out (`ValueInspector`).
- **A table's structure** (DB-G4, `TableStructure`, pure;
  `DatabaseSession.loadStructure`): PostgreSQL's `pg_attribute`,
  `pg_constraint` and `pg_indexes` (its DDL built from them — it keeps no
  CREATE TABLE —, a view's `pg_get_viewdef`), MySQL's and MariaDB's
  `information_schema` and `SHOW CREATE TABLE`, SQLite's `pragma_*`
  functions and `sqlite_master` — plain reads on the open driver, kept out
  of the history, read only when a table opens in the panel, Copy DDL asks
  or `db_schema` names a table; dropped with the catalog. The panel marks a
  column PK, UNIQUE or FK → table(column), its default in the tooltip, and
  lists the table's Indexes; `db_schema` with a table says them.
  `TableStructureDriverTests`: SQLite always, the others with
  `OVERTERM_DB_TESTS=1`.
- **Parameters** (DB-G7; `SQLText.placeholders`, pure, `SQLParameters`):
  a SQL console's `:name` outside strings, quoted names, comments and
  `$tag$` bodies — never `::type`, `:=`, a slice's `[1:n]`, `$1` or `?`
  — asked for before the run (`SQLConsole.askParameters`, a field each),
  remembered by the console in memory only, written in by the
  connection's `SQLDialect`: a plain number as it is, NULL, else a string
  literal.
- **Groups and import** (DB-G13, `DatabaseConnectionGroups`,
  `DatabaseURLImport`, pure): a connection's `group` (its form), else
  Production for a production one, lists it under a header the panel folds
  (`DatabaseModel.collapsedGroups`, the keyboard's rows too); Move Up and
  Move Down reorder within a group (`DatabaseStore.move`). Import
  Connection URLs… reads pasted `ServerURL`s only — never another client's
  files — a password in one to the keychain, what wasn't read said by
  count, never echoed.
- **Observability's windows** (DB-G12): `TimeRange` has `.custom(start:end:)`
  beside the last-so-longs — the range menu's Custom… (two date pickers),
  or a span dragged across a series graph (`SQLConsole.zoom`, the run asked
  again over it); every driver takes it as before, `window()` fixed for a
  Custom one. A Prometheus console's refresh (`ObservabilityRefresh`,
  `SQLConsole.refreshEvery`) asks the shown graph again only while the
  console shows (`visible`) and its window runs up to now.
- **Signing in** (DB-G10): an AWS profile with no key in
  `~/.aws/credentials` — SSO, `credential_process`, a role — is resolved by
  the user's own `aws configure export-credentials --profile … --format
  process` (`AWSProfile.prepare`, `AWSProfileExport.swift`: a `Git.run`
  child, 30 s; never in an isolated run or a unit test), its answer held in
  memory until a minute before it expires; S3, DynamoDB and
  OpenSearch's SigV4 ask it before signing. The profile lists read
  `~/.aws/config`'s `[profile …]` too. PostgreSQL, Redshift, MySQL and
  MariaDB's Verify Full takes a CA bundle (`DatabaseTLSFiles`), named,
  never copied. A client certificate for them, and RDS IAM tokens, are
  still to come.
- **A stored file's verbs** (DB-G11): Rename…, Move… and Copy… copy on
  the server (`StorageClient.copy` — S3's CopyObject, its 200-with-an-error
  read; GCS's rewrite, its token followed), Rename and Move deleting the
  old key only once the copy reads back (`StorageSession.copy`); the keys
  from `StorageCopy` (pure). S3's Copy Link picks how long it stays good,
  up to SigV4's week. Multipart upload and a folder's download are still
  to come.
- **A transaction open** (DB-G8, `SQLTransactions`, pure;
  `DatabaseSession.noteTransaction` after each console run): SQLite's
  `sqlite3_get_autocommit`, PostgreSQL's `now() <> statement_timestamp()`
  (an aborted one, which refuses the question, stays open), else read from
  the statements — BEGIN/START TRANSACTION, COMMIT/END/ROLLBACK (not to a
  savepoint), MySQL's and MariaDB's self-committing DDL, Oracle's first
  change. The console's bar says it with Commit and Roll Back; a row save
  waits (`SQLConsole.transactionRefusal`); closing the console asks
  (`EditorConsole.closeQuestion`, the editor's `confirmDiscard`), and so
  does Disconnect, which rolls it back.
- **Import CSV…** (DB-G9, `CSVImport`, pure; `CSVImportFlow`): a table's
  menu on PostgreSQL, MySQL, MariaDB and SQLite — the file (≤ 50 MB,
  100,000 rows) read by `FilePreview.delimited`, its header matched to the
  table's columns by name, case ignored (a file's column the table hasn't
  said and skipped), multi-row INSERTs of 200 in the table's `SQLDialect`,
  an empty field NULL; asked with the mapping and the first statement
  (production's name typed), then one transaction through the driver's
  `apply`, each INSERT checked to add its rows, kept in the history.
  Refused while the console holds a transaction. Mapping by hand is still
  to come; dump and restore are the servers' own tools'.
- **A console** (`SQLConsole`, `SQLConsoleView`, `EditorViewController+Database`):
  any `.sql` file in the editor, its connection remembered by its path; a
  connection's own console is a file in Overterm's folder. Under the text,
  in `consoleHost` between it and the status bar: the connection and
  schema, Run (⌘↩ — the statement at the caret, `SQLText.statement`, or
  the selection; elsewhere ⌘↩ inserts a line) and Run All; a tab a
  statement; the rows in `ResultGrid` (NSTableView — a SwiftUI list of
  thousands of rows doesn't scroll), sorted, copied (`ResultExport`).
  Stop asks the server to stop the statement where the driver can
  (`DatabaseCancelling`: PostgreSQL's `pg_cancel_backend` and MySQL's
  `KILL QUERY` from a second, short-lived connection by the id read at
  connect, ClickHouse's `KILL QUERY` by the query id each statement is
  sent with, SQLite's `sqlite3_interrupt` from outside its actor,
  ksqlDB's stream closed); the tab says which (`DatabaseSession.stopped`).
  BigQuery's statement runs on — `jobs.query` names no job until done.
- **SQL as text** (`SQLText`, `SQLCompletion`, pure): statements split
  outside strings, quoted names, comments and `$tag$` bodies; whether one
  only reads, whether it destroys; what the caret is writing — a table
  after FROM, a column after `alias.` — and the candidates from the
  catalog, a schema not read yet read and the list asked again.
- **Tests**: `DatabaseDriverTests` run PostgreSQL, MySQL, MariaDB and
  ClickHouse in Docker (`Scripts/database-test-servers.sh`, then `OVERTERM_DB_TESTS=1`);
  SQLite always; BigQuery's signing and answers offline. The `database`
  scenario runs the panel and a console on SQLite. The Server page,
  editing and users: `DatabaseOperationsTests` (the pure parts) and
  `DatabaseOperationsDriverTests` (SQLite always; PostgreSQL, MySQL,
  MariaDB with the script's pg_stat_statements and performance_schema on —
  a session cancelled, a lock waited on, a user made and signed in with
  its password); the `databaseOps` scenario edits and saves a SQLite
  result in the grid and opens its Server page — and PostgreSQL's Server
  and Users pages when :55432 answers. Oracle's, ClickHouse's and BigQuery's:
  `DatabaseOperationsKindsTests` (pure) and `DatabaseOperationsKindsDriverTests`
  (ClickHouse from the script — its user may manage access, so SQL users are
  made and signed in with — and Oracle Database Free, as `ot`, who reads no
  `v$` view, and as SYSTEM; BigQuery has no server to test against); the
  `databaseOpsClickHouse` scenario edits a ClickHouse result as mutations,
  stops a query on its Server page and reads its Users page, against
  `E2EClickHouseServer` — a fake that keeps one table and changes it by the
  statements a Save sends.

### Redis (Redis Insight's work, in the panel and the right-hand pane)

- **The driver** (`RedisDriver`, `RedisProtocol`): RESP on SwiftNIO, no
  client library — a command is an array of bulk strings, a reply one
  `RedisValue`. TLS is on from the first byte or off (Redis doesn't
  negotiate, so Prefer is plain): Require encrypts without checking,
  Verify Full checks the certificate against the host — `rediss://` pasted
  in the form is that. AUTH (ACL user, or the password alone), PING, then
  SELECT. **One operation at a time** (`exclusive`): the browser SELECTs
  another database and the console's next command SELECTs back, and an
  actor gives way at every await — two operations interleaved would run a
  command on the wrong database. `pipeline` writes many commands at once (a
  page of keys' TYPEs is one round trip). Pub/Sub and MONITOR take a
  connection over, so each is a `listener()` of its own, its pushes handed
  to `RedisReplyHandler.onPush`.
- **The console**: a line a command, as redis-cli splits it (`RedisText`;
  quotes, `\xHH`), no semicolons; `DatabaseKind`'s `statements`, `verb`,
  `onlyReads`, `danger` and `subject` say SQL or Redis, and every console,
  history and agent path asks it, never `SQLText` directly. `VIEW key` is
  Overterm's: a key's value whatever its type. SUBSCRIBE and MONITOR are
  refused there — they never return; the server's page has them.
  Completion (`RedisCompletion`): a command at a line's start, a key after
  one that takes it, from the browser's keys.
- **The browser** (`RedisBrowser`, `RedisKeyTree`, `RedisPanelView`): a
  database's keys by SCAN — never KEYS — a page of 500 at a time, MATCH and
  TYPE on the server, each key's type in the same round trip, folders on
  `:` (a folder of one key is just the key).
- **A key's page** (`RedisKeyModel`, `RedisSlotView`, the right-hand slot):
  TTL, MEMORY USAGE, encoding, length; a string or a JSON document as text
  (SET … KEEPTTL); a hash, list, set, sorted set or stream a page at a time
  (HSCAN/SSCAN/ZSCAN with a filter, LRANGE, ZRANGE, XREVRANGE), each row
  edited, added, deleted — a list's element removed by marking it (LSET)
  then LREM; a rename is RENAMENX. A new key is refused over an old one.
- **The server's page** (`RedisServerModel`): INFO read again every 5 s
  while it shows, the slow log, the clients (CLIENT KILL asked first),
  Pub/Sub (PSUBSCRIBE, PUBLISH) and the Profiler (MONITOR, stopped after
  2000 commands).
- **Tests** run against a redis-server of their own (`E2ERedisServer`: a
  free port, nothing on disk, TLS with a certificate made for it) —
  `RedisDriverTests` and the `redis` scenario; skipped without one (CI).

### MongoDB and Amazon DocumentDB

- **The driver** (`MongoDriver`): OP_MSG on SwiftNIO, no client library —
  a command is a BSON document (`BSON.swift`: values, documents in their
  order, decimal128, ObjectIds made as drivers make them), its answer one
  (`MongoWire`, `MongoReplyHandler`: replies matched to requests by id).
  `hello` (`isMaster` before 4.4), then SCRAM (`MongoSCRAM`, pure,
  CryptoKit and CommonCrypto's PBKDF2): SHA-256 when the server says the
  user has it, SHA-1 otherwise — MongoDB's SHA-1 password is its MD5
  digest of `user:mongo:password`; the server's signature is checked.
  The user's database is `authSource` (the form's Auth database, admin
  when empty). TLS is on from the first byte or off, as Redis's; Verify
  Full checks against the system's roots or the connection's CA bundle
  (`caFile`). A replica set's hosts (`a,b:27018` in Host) or an srv name's
  (`MongoSRV`: dnssd's SRV and TXT records, the hosts checked to be in the
  name's domain, read at every connect) are tried in order and the
  primary followed; one host, or a tunnel's local end, is spoken to
  directly — reads on a secondary say `primaryPreferred`. A tunnel takes
  one host, never an srv name or a list.
- **The console** (`MongoShell.swift`, pure): the mongo shell's
  statements, read — never evaluated: `show dbs`, `use x`,
  `db.<c>.find(…).sort(…).limit(n)`, `findOne`, `aggregate`,
  `countDocuments`, `distinct`, the writes, `findOneAnd…`, indexes,
  `db.runCommand`/`adminCommand`, `getSiblingDB`, `getCollection`. Values
  in the shell's notation (`ObjectId()`, `ISODate()`, `NumberLong()`,
  `NumberDecimal()`, regex literals, unquoted keys) and Extended JSON's
  `$oid` forms. A variable or a function is said to be unsupported. A
  statement is a line or a bracketed block; `;` ends one, a line starting
  with `.` goes on with the one above. `MongoCommand.onlyReads` is an
  allow-list of commands (an aggregate with `$out`/`$merge` writes;
  anything unread writes); `danger` names `deleteMany({})`, an
  `updateMany({})`, drops, `$out`. The driver refuses a write on a
  read-only connection too. Completion: a collection after `db.`, a
  method after `db.<c>.`.
- **Answers** (`MongoResult`): documents a row each, their top-level
  fields as columns across the page (`_id` first), a nested value as the
  shell writes it — what the console reads back; a string as itself, a
  date as its ISO time. One past the row limit is read (getMore across
  batches) to say there are more, the cursor then killed. A write says
  what it did (inserted with the ids made for it, matched/modified,
  deleted).
- **The catalog**: databases (admin, config, local left out unless the
  connection's), a database's collections (views marked), and as columns
  the fields of each collection's first 20 documents — a collection has
  no schema to read. Find First 100 names its database
  (`getSiblingDB`): `use` may have moved `db`.
- **DocumentDB** is the same driver: TLS on by default, Verify Full
  against Amazon's `global-bundle.pem` chosen in the form; nothing is
  retried, as its `retryWrites=false` asks. A command it refuses that
  MongoDB takes is said so. Not tested against a real cluster here.
- **Docker and Kubernetes**: a `mongo` container or pod is a connection —
  `MONGO_INITDB_ROOT_*`, in admin; Bitnami's app user in its own database.
- **Tests**: `MongoTests` (BSON, the shell, the RFCs' SCRAM examples,
  connection strings, SRV records), `MongoFakeServerTests` against
  `E2EMongoServer` (an in-memory mongod: OP_MSG, batches of 100) — and
  the `mongodb` scenario —, `MongoDriverTests` against mongo:7 in Docker
  (`OVERTERM_DB_TESTS=1`; plain and TLS on one port, verified against a CA
  the script makes in `$TMPDIR`).

### MariaDB

MySQL's driver (MySQLNIO): the same handshake, SQL and catalog;
backquoted names. A user signed in with MariaDB's own plugins (ed25519,
PARSEC) is refused with what to do — MySQLNIO speaks only
`mysql_native_password` and `caching_sha2_password`. Docker's `mariadb`
image, Kubernetes' pods and Terraform's outputs give the MariaDB kind.
Tested against mariadb:11.4 (`DatabaseDriverTests.testMariaDB`).

### Prometheus, Loki, Tempo (metrics, logs, traces)

- **One driver** (`ObservabilityDriver`): their HTTP APIs, sharing a base
  URL (TLS or not, `basePath` behind a proxy, a tunnel's local end), Basic
  auth with a user or a bearer token without one, and a tenant
  (`X-Scope-OrgID`, the connection's Database field). Every query looks at
  the session's window (`TimeRange`, the console's clock menu), passed by
  `execute(_:limit:range:)` — the other drivers ignore it.
- **Queries**: a console's block (lines to a blank one) is one query
  (`ObservabilityText`). PromQL runs as a range query at ~300 points; a
  range vector falls back to an instant query's samples. `.targets`,
  `.alerts`, `.rules` are Prometheus's own pages. LogQL runs backwards from
  now: lines, or series for a metric query. TraceQL is a search; a 16/32-hex
  id is that trace (v2, then v1 on a 404).
- **What came back** (`Observability.swift`, pure): `QueryResult.payload`
  carries the series, lines, traces or a trace beside rows for the grid,
  the export and agents (`ObservabilityRows`). Tempo's trace JSON is OTLP —
  `batches` or `resourceSpans`, `scopeSpans` or the old
  `instrumentationLibrarySpans`, ids base64 or hex.
- **Views** (`ObservabilityResultView`): series as a Swift Charts graph
  (40 drawn, a legend that hides, the value under the pointer) or a table;
  log lines with their level (a label, `level=`, JSON, a bare ERROR),
  filtered, followed **Live** (`SQLConsole.follow`: polled forward every
  2 s — no websocket, so proxies don't matter); a trace id in a line opens
  it in a Tempo connection's console; traces as a list; a trace as its
  waterfall, a span's attributes beside it.
- **The panel** (`ObservabilityPanelView`): metric names (a click graphs,
  their labels group), Loki's labels and values, Tempo's tags and values —
  a value a click away from its query (`DatabaseSession.selector`).
- **Tested** against `E2EObservabilityServer`, a fake answering in each
  API's documented shapes (`ObservabilityTests`, the `observability`
  scenario) — no servers are run here.

### Elasticsearch, OpenSearch (search engines)

- **One driver** (`SearchDriver`): their shared REST API over URLSession —
  a base URL (TLS as the other HTTP kinds, `ClickHouseTrust`: Require
  takes Elasticsearch 8's own certificate, Verify Full checks it;
  `basePath` behind a proxy; an SSH tunnel's local end). Basic auth with a
  user; without one the password field holds an API key (`ApiKey`,
  Elastic's encoded form, or `id:key` encoded here) or `Bearer …`
  (`SearchAuth`). OpenSearch on AWS signs with SigV4 (`S3Signer`, service
  `es`, or `aoss` for Serverless) from an AWS profile, the region from the
  endpoint's name. A URL or an Elastic Cloud ID pasted in the form fills it
  (`SearchAddress`).
- **The console** (`SearchText`, `SearchRequest`, pure): Kibana Dev
  Tools' syntax — `GET /orders/_search`, its JSON body below; a request
  ends at the next method line, or a blank line once its braces close (a
  blank line inside a body doesn't end it); `#` and `//` comments;
  `"""…"""` as a JSON string; `_bulk`/`_msearch` bodies compacted to a
  line an object. URLSession sends no body with a GET, so a GET with one
  to an API that reads by POST too (`_search`, `_count`…) goes as that
  POST; to any other it is refused, never sent without its body.
- **What came back** (`SearchResults`, pure): a search's hits as rows —
  `_index`, `_id`, `_score` (not when sorted), then `_source`'s top-level
  fields, nested ones as JSON — the total and took in the message; with
  no hits, one aggregation of buckets as rows (key, doc_count, each
  sub-aggregation's value), else the aggregations' JSON; `_cat/*` with
  `format=json` added, as rows in the server's column order; SQL's,
  OpenSearch SQL/PPL's and ES|QL's columns as theirs; a count; anything
  else its JSON pretty in one cell, `acknowledged`/`result`/`deleted`
  said in the message. An error is the server's `type: reason — cause`.
- **Reads and writes**: GET and HEAD read, and a POST only to the APIs
  that read (`_search`, `_count`, `_msearch`, `_cat`, `_sql`, `_query`,
  `_eql`, `_field_caps`…) — never a POST to `_mapping` (it changes it),
  `_pit` or `_async_search` (they keep something). Agents read the same
  but not the security APIs. Asked first: DELETE of an index (a pattern
  or `_all` said so) or a data stream, `_delete_by_query`,
  `_update_by_query`.
- **The catalog**: folders for indices (hidden ones, `.`-named, left
  out; each with its documents counted, or closed), data streams and
  aliases (only the folders that have any); an index's mapping as its
  columns — dotted (`address.city`), multi-fields (`note.keyword`), the
  type as the column's — a data stream's from its newest backing index,
  an alias's from its first. One `GET /_mapping` a catalog read.
- **Docker**: `elasticsearch` and `opensearch` images (not Dashboards,
  Kibana or an exporter) open as a connection — `elastic` and TLS
  unless the env turns security off; `admin` and its demo certificate for
  OpenSearch unless `DISABLE_SECURITY_PLUGIN`.
- **Tested**: the pure parts always (`SearchTextTests`); the driver
  against Elasticsearch 8 (security on, user `ot`, an API key, a wrong
  password, Verify Full refused) and OpenSearch 2 (security off) with
  `Scripts/database-test-servers.sh search` and `OVERTERM_DB_TESTS=1`
  (`SearchDriverTests`).

### DynamoDB, InfluxDB, Neo4j (REST APIs, their own console languages)

- **Shared** (`KindConsoleText`, `HTTPDriverTransport`): each kind's
  console language is a `KindConsoleText` (`DatabaseKind.consoleText`),
  asked first by `statements`, `verb`, `onlyReads`, `agentReads`, `danger`
  and `subject`; the panel's Select Top is `DatabaseKind.browseStatement`.
  The drivers share a base URL (TLS Off, Require or Verify Full —
  `ClickHouseTrust`; Prefer is plain), a failure to reach the server said
  as one (nothing there, no such host, TLS), JSON values as text. A pasted
  address fills the form (`KindAddress`, `HTTPKindFields`). Docker:
  `neo4j` maps to its HTTP port, and InfluxDB and DynamoDB Local — which
  have no client in `DockerClient` — through `DockerDatabaseGuess.panelOnlyWords`.
- **DynamoDB** (`DynamoDBDriver`, `DynamoDBText`): the JSON API
  (`X-Amz-Target: DynamoDB_20120810.*`) signed by `S3Signer` as service
  `dynamodb`; an AWS profile, or the access key (User) and its secret (the
  keychain's password); AWS's endpoint for the region (Location), or
  DynamoDB Local's — signed with placeholders when no key is given. The
  console is PartiQL (`ExecuteStatement`), followed page by page to the row
  limit (100 pages at most); items are rows — the table's keys first, then
  every attribute by name; S and N as written, B base64, BOOL a word, NULL
  NULL, sets, lists and maps as JSON (`DynamoItems`). The tree: one folder,
  the region; its tables; a table's keys (partition, sort) and indexes. Only
  SELECT reads; a DELETE or UPDATE without WHERE is asked about. No tunnel to
  AWS's endpoint (it is signed for its own host).
- **InfluxDB** (`InfluxDBDriver`, `InfluxDBText`): the version is Location
  (`1`, `2`, `3`) or `/ping`'s `X-Influxdb-Version`. 1.x: InfluxQL at
  `/query` (a read a GET, a write a POST), Basic auth. 2.x: Flux at
  `/api/v2/query` (annotated CSV, `InfluxParse.flux`), a token and an
  organization (Project); a statement that starts as InfluxQL goes through
  the 1.x compatibility API, the bucket its database. 3.x: SQL at
  `/api/v3/query_sql`, SHOW at `query_influxql`, as CSV. A block of lines
  up to a blank one is a statement, a `;` ends one too; `USE db` alone or
  leading a statement says the database (bucket); `WRITE` and line protocol
  — the only write outside the query languages — posts the points. Flux
  reads unless it calls `to()`/`wideTo()` or a package that posts. Series
  are flattened: the measurement when several, tags, then columns. The
  tree: databases or buckets (InfluxDB's own `_…` last) → measurements →
  fields with their types and tags (2.x by InfluxQL's SHOW … KEYS, else
  Flux's `schema` a measurement at a time, 50 at most).
- **Neo4j** (`Neo4jDriver`, `Neo4jText`): the transactional HTTP API
  (`/db/<db>/tx/commit`, rows and graph), else the Query API
  (`/db/<db>/query/v2`, 5.19+ and Aura) where the first answers 404; Basic
  auth. A node is `{"labels", "properties"}`, a relationship `{"type",
  "properties"}`, a path the list of both. Statements end at `;` or a
  blank line; `:use db` switches. Read-only is Neo4j's own read mode
  (`access-mode: READ`, `accessMode: Read`) and a clause that writes
  (CREATE, MERGE, SET, DELETE, REMOVE, DROP, LOAD CSV, FOREACH, `IN
  TRANSACTIONS`…) refused before sending — a property `n.set` or a label
  `:Create` isn't one; an agent's procedures only from a list that reads
  (`db.labels`, `db.schema.*`…). A DELETE with no WHERE, property or LIMIT
  is asked about. The tree: databases → labels and `[:TYPES]` → their
  property keys and types (`db.schema.nodeTypeProperties`).
- **Tested**: pure parts always (`DynamoDBTests`, `InfluxDBTests`,
  `Neo4jTests`); the drivers against DynamoDB Local, InfluxDB 2.7, 1.11 and
  3 Core and Neo4j 5 in `Scripts/database-test-servers.sh` with
  `OVERTERM_DB_TESTS=1`.

### RabbitMQ (the management API, a console language of ours)

- **RabbitMQ** (`RabbitMQDriver`, `RabbitMQText`): the management plugin's
  HTTP API (15672, 15671 with TLS; Path for one behind a proxy), Basic
  auth, through `HTTPDriverTransport` like the REST kinds — TLS, the
  tunnel, the address pasted (`KindAddress`: `http(s)://` as the API's
  place, `amqp(s)://…/vhost` as the broker's — the vhost, the API's port,
  443 for CloudAMQP). AMQP itself is never spoken. The vhost is the
  connection's Database (`/` unless set). The console is `RabbitText`'s
  language, a command a line (a payload may go on below), `#` comments —
  a new console starts with them as its help (`KindConsoleText.help`):
  `USE <vhost>`, `PEEK <queue> [n]` (`POST …/get` with
  `ackmode=reject_requeue_true`: the messages stay, marked redelivered —
  on a quorum queue a peek counts as a delivery, said; a stream refused),
  `PUBLISH <exchange> <key> <payload>` (the payload as written; "routed"
  or dropped, said), `PURGE <queue>`, and `GET|PUT|POST|DELETE /api/…`
  with a JSON body below. A message is a row: payload (UTF-8, else
  `base64:`), key, exchange, redelivered, properties and headers as JSON;
  any other answer a row an object (`name` and the counts first), an
  object as keys and values. The management API's counts are sampled
  (every 5 s): PEEK's "of N" comes from the `get`'s own `message_count`,
  PURGE says none. Read-only: only USE, PEEK and GET are sent; an agent
  is asked about a PEEK (its messages go back redelivered, counted on a
  quorum queue) and a GET of `/api/users`, `/api/definitions` or the
  parameters (password hashes, a shovel's URI); PURGE and DELETE ask.
  No `Accept` header: RabbitMQ refuses a purge that sends one (406). The
  tree: vhosts → queues (type, ready, unacked, consumers) and
  `exchange:<name>`s (the default one `amq.default`) → their bindings
  with their keys, the default exchange's implied ones left out. Docker:
  `rabbitmq` images through `panelOnlyWords` on 15672 — only an image
  with the management plugin publishes it — with `RABBITMQ_DEFAULT_*`
  (Bitnami's `RABBITMQ_USERNAME`…), else `guest`. Tested: `RabbitMQTests`,
  against `rabbitmq:3-management` with `Scripts/database-test-servers.sh
  queues` and `OVERTERM_DB_TESTS=1`.
### DuckDB

- **The library** (`Scripts/fetch-duckdb.sh`, `make duckdb`): DuckDB's own
  `libduckdb.dylib` from its release (2.0.1), the universal archive
  SHA-checked, thinned to this Mac's architecture, its local symbols
  stripped (65 → 52 MB for arm64) and signed ad hoc again, as
  `Frameworks/DuckDBKit.xcframework` — a binary target, `CDuckDB` its C
  module, not committed. Not the duckdb-swift package: its last release is
  1.1.3, a 2024 DuckDB that may not open a file today's `duckdb` wrote.
  `make-app.sh` copies it into Contents/Frameworks and `bundle-swift-libs.sh`
  gives the binary `@executable_path/../Frameworks`; CI keeps it with the
  frameworks' cache (its script in the key) and checks the bundle has it.
  The app grows by its 52 MB, the DMG by ≈19.
- **The driver** (`DuckDBDriver`, the C API): a file, or `:memory:` (the
  form's "In memory" — nothing kept). Opened with `autoinstall_known_extensions`,
  `autoload_known_extensions` and `allow_community_extensions` off — nothing
  fetched or loaded by itself; CSV, Parquet, JSON and ICU are the library's
  own, and a person's `INSTALL`/`LOAD` still works — and `access_mode =
  READ_ONLY` when the connection is read-only (memory can't be). Values as
  text: a SELECT (what preparing it says it is) runs as
  `SELECT CAST(COLUMNS(*) AS VARCHAR) FROM (…) LIMIT n+1` (`DuckDBOps.asText`),
  so a LIST, STRUCT or MAP reads as `duckdb` prints it and no more rows
  than the limit are made; its columns' names and types are the prepared
  statement's (an alias — JSON — by its name, DECIMAL with its width and
  scale). A SELECT that can't be a subquery, and anything else, runs as it
  is through the materialised result (`duckdb_value_varchar`, deprecated
  and allowed by `CDuckDB.h`); a write's one `Count` column is its rows
  changed, a transaction's `Success` nothing; a SELECT never runs twice.
  A cancelled run is `duckdb_interrupt`ed. A file is opened through one
  instance cache for the app (`duckdb_get_or_create_from_cache`, the path
  with its links resolved): DuckDB's lock is `fcntl`'s, the process's, so
  a second open here — another connection, the form's Test — would not be
  refused, and its close would drop the first one's lock; the cache gives
  both the same database and refuses read-only beside writable. Memory is
  each its own. The file's lock — one program at a time may open
  a file it can write — is DuckDB's own message, which names the holder,
  and one sentence (`DuckDBOps.explainOpen`). The catalog: the current
  database's schemas (`duckdb_schemas()`, main first), tables and views,
  columns (`information_schema`).
- **The Server page**: the overview — the library's version, the file,
  `pragma_database_size()` (size, blocks, WAL, memory and its limit),
  tables and views, threads.
- **Editing rows** (`DuckDBOperations`): by the primary key, else a unique
  key over NOT NULL columns (`duckdb_constraints()`, each key's columns in
  its order); never `rowid`, which DuckDB may give another row once
  deleted rows are compacted. LIST, ARRAY, STRUCT, MAP and UNION columns
  aren't written back (`DuckDBOps.isNested`). A Save is one transaction,
  each statement's rows changed checked.
- **Agents** (`DuckText`): SQL's rules, DuckDB's reads (`FROM t`,
  `SUMMARIZE`, `PIVOT`) and PRAGMAs that only say something — and a
  statement that reaches outside the database is held as a write is:
  `read_*`, `glob`, `query()` (text run as SQL) and kin, their names
  quoted or not, any string — `'…'`, `$$…$$` — or quoted name that looks
  like a path, a URL or a file (`FROM 'orders.csv'`). On a read-only
  connection such a read is asked too, not refused.
  DuckDB reads whatever a query names, the user's ssh key too; a person's
  console never asks, an agent's statement says why (`DuckText.outside`),
  refused unless Settings ▸ Database lets agents write, then asked.
- **Tests**: `DuckDBTests` against the library itself, always — values,
  the catalog, keys and a Save, read-only, memory, a CSV and a Parquet
  file, a cancelled scan, what an agent runs without asking.

### Kafka

- **No client library** (`KafkaWire`, `KafkaDriver`): `swift-kafka-client`
  1.0.0 wanted macOS 15 (the app then ran from 13) and swift-tools 6.2.3, the
  last that builds for 13 (1.0.0-alpha.9) links the system's OpenSSL and
  reads no metadata — so the protocol is spoken here on SwiftNIO, as
  MongoDB's and Redis' are (issue-tracker#134). The APIs the panel uses —
  ApiVersions, Metadata, ListOffsets, Fetch, Produce, FindCoordinator,
  ListGroups, DescribeGroups, OffsetFetch, SaslHandshake, SaslAuthenticate
  — each from the oldest a Kafka 4 broker still takes (KIP-896) to the
  newest whose fields Kafka 4.4's message specs give, the version both
  speak picked from ApiVersions, a broker outside the range said in words
  (`KafkaWire.version`). The flexible versions (KIP-482) and the classic
  ones are one reader and one writer (`Writer(flexible:)`,
  `Reader(flexible:)`): compact strings, arrays and bytes, a request's
  header v2 and an answer's v1 (ApiVersions' always v0, so it stays the
  first thing said, at v0), and tagged fields — none sent, every one
  received passed over by its size, the count and size checked against
  what is left. Fetch 13+ and Produce 13 name a topic by the id Metadata
  10+ gives; a topic without one is asked by name, at 12 at most
  (`lastFetchByName`). OffsetFetch stops at 9: 10 answers by topic id.
  An older broker keeps the classic versions (`testVersions`). Record batches (magic 2)
  read with their CRC-32C checked, a transaction's markers left out, a
  batch cut at the fetch's end left for the next, LogAppendTime's records
  stamped with the batch's time; the old message format (before 0.11) is
  said, not read. Whatever a broker says is checked before it is used — a
  count, a length, a name — so a lying one fails a read, never the app; a
  fetch decodes at most 128 MB and stops once it has what PEEK wants, a key
  or value keeps its first 64 KB, and PEEK keeps its newest n across
  partitions as they come. A connection the broker dropped (idle 10 min) is
  opened again on the next command; one open a broker at a time.
- **Codecs** (`KafkaCompression`): gzip by the system's zlib (the header
  read here), LZ4 frames and Snappy (raw, or the Java client's xerial
  framing) by decoders of ours — an LZ4 frame's blocks may reach into
  earlier ones, which Apple's raw decoder can't — and zstd by the zstd in
  DuckDB's library (`DuckDBKit`, already in the app), its C-convention
  functions found by their names (`dlsym`); a batch opens to 64 MB at most.
  Tested against the tools' own output (`Fixtures/kafka-codec.*`) and, with
  the script's broker, against batches Kafka's console producer wrote.
- **Connecting**: the bootstrap servers (`host`, several `a:9092,b:9092`),
  then each partition's leader at the address Metadata advertises — one
  this Mac can't reach is said as `advertised.listeners`' doing. Through an
  SSH tunnel, the one broker given for everything (`problem` refuses
  several). TLS from the first byte or none (a CA bundle for Verify Full);
  SASL PLAIN or SCRAM-SHA-256/512 (`authSource` holds the mechanism;
  `MongoSCRAM` signs, SHA-512 added for it — the password as it is, no
  SASLprep, as Kafka's ScramFormatter), the password in the keychain; SNI
  sent even when the certificate isn't checked (managed clusters route by it).
- **The console** (`KafkaText`): `TOPICS`, `DESCRIBE`, `PEEK <topic> [n]
  [PARTITION p] [FROM BEGINNING | FROM <offset>]`, `PUBLISH <topic>
  [PARTITION p] [KEY k] <value>`, `GROUPS`, `LAG <group>`, and the topic's
  verbs below. PEEK fetches by
  offset from each leader and never joins a group or commits: nobody's
  position moves. A value as text when it is UTF-8, else hex and its size.
  PUBLISH writes one record (its partition the Java partitioner's murmur2
  of the key, else the one named, else any), `acks=all`; refused on a
  read-only connection, asked of an agent as a write is.
- **Topics managed** (`KafkaAdmin`, KAFKA-2): `CONFIGS <topic>` (every
  config, those set on the topic first, where each value comes from, a
  sensitive one never shown nor kept), `CREATE TOPIC <name> [PARTITIONS n]
  [REPLICATION r] [CONFIG k=v]…` (the broker's defaults otherwise),
  `ALTER TOPIC <name> SET k=v… | RESET k…` (IncrementalAlterConfigs: one
  config changed, never the whole set rewritten) and `DELETE TOPIC
  <name>`; CreateTopics and DeleteTopics asked of the controller Metadata
  names. All three writes are refused on a read-only connection (in the
  session and the driver), asked of an agent as PUBLISH is, and the
  delete is confirmed by typing the topic's name — whatever Settings say
  of destructive statements: `KindConsoleText.typedName` makes the
  console's question (`SQLConsole.namedQuestion`) and an agent's
  (`DatabaseMCP.allow`) carry the field, and a name that doesn't match
  runs nothing. The tree's menus write the same statements into the
  console and run them there: Create Topic… on `topics`, Show Configs and
  Delete Topic… on a topic (greyed on a read-only connection). A database
  connection has no production class of its own: read-only is the switch.
- **Group offsets reset** (`KafkaOffsets`, KAFKA-3): `RESET OFFSETS
  <group> [TOPIC t] TO EARLIEST | LATEST | TIMESTAMP <ms or ISO 8601> |
  OFFSET <n> [EXECUTE]`. Without EXECUTE it only reads and shows what would
  move: every partition of the topics the group has committed for (or of
  the one named), each partition's current and new offset — ListOffsets' earliest,
  latest or first at the time (none after it: the end), an offset kept
  within the partition's bounds (`KafkaWire.resetPlan`, pure); a partition
  without a leader refuses the whole reset, never a part. With EXECUTE it
  is a write: refused on a read-only connection, asked of an agent, and
  always asked with that preview first — `KindConsoleText.preview` names
  the statement that reads, which the console (`SQLConsole.previewQuestion`)
  and `db_query` (`DatabaseMCP.allow`) run and show as old → new before the
  question. Then the group is checked empty again — DescribeGroups, or
  ListGroups' state for a group the classic API doesn't describe
  (`resetRefusal`: anything but Empty with no member, or a state not read,
  refuses) — and the offsets are committed as an admin's OffsetCommit (no
  member, generation -1, which a coordinator takes only for an empty
  group); a partition it refused is named. Neither this nor PEEK joins a
  group. A group's menu in the tree: Show Lag, Reset Offsets to
  Earliest…/Latest… (greyed on a read-only connection).
- **The tree**: `topics` (their partitions, with offsets and leader) and
  `groups` (their partitions' lag); Select Top is `PEEK`/`LAG`. The Server
  page's overview (`KafkaOps.health`): cluster id, brokers, controller,
  topics, partitions, under-replicated and leaderless ones, groups. A Kafka
  container on the Docker page opens as a connection (`isKafka`: Apache's,
  Bitnami's, Confluent's, Redpanda's — never Connect, a registry or a UI).
- **Schema Registry** (`KafkaSchemaRegistry`, `KafkaAvro`, `KafkaProtobuf`,
  issue-tracker#136 KAFKA-4): a connection may name a registry (its address,
  a user for Basic auth — Confluent Cloud's API key —, the password in the
  keychain as `DatabaseSecretKind.registry`; an address with credentials in
  it is refused by `problem`). PEEK's values and keys framed as Confluent's
  serializers write them — magic 0, the schema id — are fetched by id
  (`/schemas/ids/<id>`, its references by subject and version, 8 deep, 32 in
  all) and kept for the connection, a failure tried again after a minute,
  and shown as JSON: Avro's binary encoding against the schema's JSON
  (named types, unions, logical dates, timestamps and decimals), Protobuf's
  wire format against the `.proto` text — read here for messages, nested
  ones, enums, oneofs and maps; options, services and extensions skipped;
  the message indexes pick the message — and JSON Schema's text as it is.
  No library: the API client's `Protobuf` reads binary descriptors and has
  no bound on nesting; these keep the schema's field order, show a field the
  schema doesn't know by its number, and bound everything a message's bytes
  can make them do (64 deep, 100,000 items, a 1 MB schema, a 4 MB answer).
  A `schema` column says how each was read; a Protobuf schema that can't be
  read decodes by field number, said; anything else undecodable — an id the
  registry lacks, a value cut at 64 KB, bytes that aren't the schema's — is
  shown as before, hex or text, and said once under the grid. The registry
  is reached directly, never through the SSH tunnel. Tested against
  `FakeSchemaRegistry` and hand-written values, and against the script's
  Confluent registry with values its console producers wrote.
- **A live topic** (`KafkaTail`, `KafkaTopicTail`, issue-tracker#136
  KAFKA-7): `TAIL <topic> [PARTITION p] [FROM BEGINNING | <offset> | <time>
  | -15m]` in the console, or Follow New Messages on a topic in the tree,
  makes the run's tab a log tab (`KafkaTailView` over `LogsPane`). Its
  `KafkaTopicLogSource` is a `LogSource` over `Logs/`: each stream on a
  driver of its own (`KafkaDriver.sibling` — the console's connection never
  waits behind a fetch the leader holds up to a second), the starts from
  ListOffsets (the ends, the first kept, or by timestamp — none that late,
  the end), then a round at a time: one Fetch to each leader for its
  partitions, 500 records a partition, 1 MB grown to 16 MB for a big batch,
  decoded as PEEK decodes them (the registry's JSON). As no group: nothing
  joined, nothing committed. A record is a line — its time, the value as
  the message, offset, key, headers and schema as fields the filter reads,
  `p<n>` its source when more than one partition is read (the pane's
  picker shows one) — merged into the feed by time (5,000 kept). The source
  keeps each partition's next offset (`resumesItself`: the follower drops
  nothing by time), so a dropped connection is followed again from there,
  waiting longer each time, nothing twice; a missing topic, a refused user
  end it. Read only while the tab shows; shown again, a partition further
  behind than the feed keeps skips to its newest, said; an offset retention
  took restarts from the first kept, said; closing the tab or another
  connection stops it. Agents read with PEEK (`db_query` refuses TAIL).
- **Other ways in** (`KafkaClientIdentity`, `KafkaOAuth`, `KafkaKerberos`,
  issue-tracker#136 KAFKA-5). mTLS: a PEM chain (its file named — it is
  public) and its key, or a PKCS#12 bundle; the key or the bundle is read
  once when chosen into the keychain (`.clientKey`; a bundle as base64),
  its passphrase beside it (`.clientPassphrase`), and given to NIOSSL
  in memory — a PEM key always with a passphrase callback, or BoringSSL
  would ask on stdin. `problem` wants TLS on for one. SASL OAUTHBEARER:
  the client credentials grant at the token URL (https, or http to this
  Mac only; no credentials in it), the client ID the connection's user,
  its secret the password, by Basic auth form-encoded as RFC 6749 and
  Kafka's client send them; the token kept for the driver and fetched
  again at 80 % of its life (Kafka's refresh window, never later than a
  minute before it ends) — `expires_in`, else the JWT's `exp`, else five
  minutes —, one fetch at a time; RFC 7628's message; a refusal's
  challenge answered with ^A and said. Every SASL session's end
  (SaslAuthenticate v1's `session_lifetime_ms`, a token's expiry) closes
  the connection 10 s early and the next command signs in again
  (`KafkaConnection.isActive`), before a broker with
  `connections.max.reauth.ms` would. GSSAPI: macOS's GSS.framework —
  no dependency, no keytab or password of Overterm's: the ticket kinit got
  (its default cache, or the principal named), its lifetime asked first
  since macOS acquires lazily (no ticket says to run kinit); the service
  `kafka@<broker host>` (the service name settable), mutual
  authentication, then RFC 4752's security-layer offer answered "none".
  GSS blocks while it asks the KDC, so each step runs on a queue of its
  own, never on the cooperative pool; the OIDs are passed by their bytes
  (GSS's globals aren't concurrency-safe to Swift).
- **Tests**: `KafkaTests` — the bytes, versions, codecs, the language,
  always; a broker's topics, PEEK, PUBLISH, each codec and every SASL
  password mechanism with `Scripts/database-test-servers.sh kafka` and
  `OVERTERM_DB_TESTS=1`. `KafkaAuthTests` — the token client against
  `FakeOAuthServer`, certificates openssl makes, a Kerberos sign-in with
  no ticket (its own krb5.conf and file cache, never this Mac's), always;
  with the script, its broker's mTLS listener (PEM and PKCS#12),
  OAUTHBEARER with Kafka's unsecured tokens and GSSAPI against the
  script's KDC (realm OT.TEST, kinit into a file cache of the test's).

### Kafka Connect and ksqlDB (their REST APIs)

Beside a cluster, two kinds of their own (KAFKA-6), each over its own REST
API with `KafkaREST` (`HTTPDriverTransport`'s TLS and proxy path, Basic
auth only when a user or password is set — the password in the keychain,
as every kind's). Both answer `onlyReads`/`agentReads` through their
`KindConsoleText`, so the console, the session, the history and
`DatabaseMCP`'s `db_query` refuse a write on a read-only connection and
ask an agent's (Settings ▸ Database) as any kind's; the drivers refuse it
again before sending.

- **Kafka Connect** (`KafkaConnectDriver`, `ConnectText`, :8083): a
  console language of ours — `INFO`, `CONNECTORS` (`/connectors?expand=
  status&expand=info`: type, state, tasks running, the first error's
  line), `STATUS <c>` (the connector and each task with its whole trace),
  `CONFIG <c>`, `PLUGINS`; the writes `CREATE <c> {config}` (or Connect's
  own `{"name", "config"}`), `UPDATE <c> {keys}` — a merge: the driver
  reads the connector's config (`GET …/config`, unmasked, never shown),
  lays the keys given over it (`ConnectText.merged`; a key given `null`
  is taken out, so it goes back to its default) and PUTs the result,
  nothing sent when nothing changes; a missing connector refused, CREATE
  or REPLACE makes one —, `REPLACE <c> {config}` (the whole config, PUT;
  a key left out goes back to its default), `PAUSE`, `RESUME`, `RESTART
  <c> [FAILED | TASK n]` (`includeTasks`, `onlyFailed`) and `DELETE <c>`,
  confirmed by typing the connector's name (`typedName`, as Kafka's topic
  delete). An UPDATE or a REPLACE is asked — the console's question and an
  agent's alike — with its `DIFF UPDATE`/`DIFF REPLACE` (`preview`, a read
  anyone may run): each key that changes, old → new, masked as CONFIG
  masks (`ConnectText.changes`; a secret that changes said so), the
  config read again when it runs. A config value is masked as it
  is read (`ConnectText.shown`: `Secrets.isSecretColumn`'s words — so
  `key.converter` stays —, `*jaas.config`, a URL's password; a
  `${provider:…}` reference shown), traces' URLs too; a CREATE or REPLACE
  still carrying the mask is refused — an UPDATE's only in the keys it
  sends —, so a config read and written back never sets a password to
  the dots. `STATUS` of a connector Connect lists but has no status for
  yet (just made: real Connect answers 404 a moment) says STARTING. The tree: `connectors` (state and
  tasks; each task's state below it) and `plugins`; a connector's menu
  runs Status, Config, Pause, Resume, Restart, Restart Failed Tasks and
  Delete Connector… in the console.
- **ksqlDB** (`KsqlDBDriver`, `KsqlText`, :8088): ksqlDB's own statements,
  split as SQL's. A query (`SELECT`, `PRINT`) goes to `/query`, read a line
  at a time (`KsqlText.queryLine`: the header's schema into columns, rows,
  the final message, an error mid-stream, PRINT's text); a pull query to
  its end, a push query (`EMIT CHANGES`, `PRINT`) until the row limit or
  `KsqlText.pushSeconds` (30), then its connection closed — ksqlDB ends a
  transient query whose client is gone — and Stop cancels it sooner.
  Everything else goes to `/ksql` and is read by its `@type` (streams,
  tables, queries, topics, properties — masked —, DESCRIBE, EXPLAIN,
  command status; warnings said). Only SHOW, LIST, DESCRIBE, EXPLAIN,
  SELECT and PRINT read; TERMINATE and DROP are destructive (Settings ▸
  Database asks first). The tree: `streams` and `tables` (their columns
  from `SHOW … EXTENDED`), `queries` (Explain, Terminate…), `topics`
  (Print 100).
- **Docker**: `DockerDatabaseGuess.isKafkaConnect` (`cp-kafka-connect`,
  `debezium/connect`) and `isKsqlDB` (`ksqldb-server`, never its CLI) —
  a broker's `isKafka` still leaves both out — open such a container as
  its connection.
- **Tests**: `KafkaConnectTests` — the languages and every answer's
  decoding from fixtures, both drivers against `FakeKafkaREST` (one fake
  for both APIs: connectors made, failed, restarted, deleted; a push query
  counted closed), always; Connect and ksqlDB of `Scripts/database-test-
  servers.sh kafka` (:58083, :58089) with `OVERTERM_DB_TESTS=1`. The
  `database` scenario's `kafkaRESTChecks`.

### Oracle Database

- **The driver** (`OracleDriver`): OracleNIO (`lovetodream/oracle-nio`,
  TNS on SwiftNIO, Apache-2.0 — no Instant Client), its tracing trait off;
  on NIOPosix's loop, as Network.framework's waits out the timeout on a
  refused port. Host, port, user, password; the Database field is the
  **service name**, or a SID when "Connect by" says so (`location` is
  `sid`). TLS is TCPS from the first byte (Oracle doesn't negotiate, so
  Prefer is plain): Require doesn't check the certificate, Verify Full
  checks it against the host (the tunnel's `serverName`). An Easy Connect
  string pasted fills the form (`OracleAddress`: `host:port/service`,
  `//host/service`, `tcps://…`, `host:port:SID`, JDBC's thin URL, and
  SQL*Plus's `user/password@…` — its password to the keychain); a
  `(DESCRIPTION=…)` descriptor isn't spread. A failure is said: a refused
  login (ORA-01017), locked or expired, nothing at the port, the listener
  closing before sign-in — a service it doesn't serve (OracleNIO reads the
  listener's REFUSE as the connection closing), TLS.
- **The console** (`OracleText`, pure): as SQL*Plus splits it — SQL ends at
  `;`; a PL/SQL block (`BEGIN`, `DECLARE`, `<<label>>`, `CREATE …
  PROCEDURE/FUNCTION/PACKAGE/TRIGGER/TYPE/…`) keeps its `;`s and ends at a
  line of `/` alone, or the text's end; `'…'`, `q'[…]'`, `"…"`, `--` and
  `/* */` skipped, `#` a name's letter. SQL is sent without its `;`, a block
  with its last one; `EXEC p(…)` is `BEGIN p(…); END;`; `DESC [owner.]t`
  is answered from ALL_TAB_COLUMNS as SQL*Plus lays it out. Each
  statement commits itself (`autoCommit`). After a block, DBMS_OUTPUT's
  lines (enabled before the first) follow "PL/SQL procedure successfully
  completed." in the message. History puts a `/` after a block.
- **Values as text** (`OracleValueText`, pure, from the bytes): NUMBER
  exactly (base-100 digits, never through a Double), DATE `2024-02-29`
  (with a time when it has one), TIMESTAMP to its nanoseconds, WITH TIME
  ZONE at its own offset, intervals as Oracle writes them, RAW in hex,
  BINARY_FLOAT/DOUBLE, BOOLEAN. LOBs are fetched as locators: a CLOB's
  first 200 characters and its length (the first 50 CLOBs of a result;
  the rest by length), a BLOB by its size — never dumped whole. JSON,
  VECTOR and objects are named, with the function that shows them. An
  empty read's columns come from `DBMS_SQL.DESCRIBE_COLUMNS3` (parsed,
  never run — OracleNIO describes none without rows).
- **Reads and writes**: SELECT, WITH and DESC read — not with `FOR
  UPDATE`; a block, EXEC, DML and DDL write. A read-only connection
  refuses the rest before sending, and runs each read inside `SET
  TRANSACTION READ ONLY`, ended after it (the next read sees what was
  committed since). Agents (`agentReads`): no write's word anywhere, no
  `WITH FUNCTION`, no `SELECT … INTO`. Asked first: DROP, TRUNCATE,
  DELETE or UPDATE without WHERE — inside a block too, and a DROP or
  TRUNCATE as `EXECUTE IMMEDIATE`'s literal.
- **The catalog**: the user's own schema first, then every one not
  `oracle_maintained`; its tables (not nested, secondary or in the
  recycle bin) and views; ALL_TAB_COLUMNS's columns with their types as
  DESC says them (`VARCHAR2(40 CHAR)`, `NUMBER(12,2)`). Select Top is
  `FETCH FIRST n ROWS ONLY`, names quoted unless upper-case.
- **Docker**: gvenzl's `oracle-free`/`oracle-xe`, Oracle's registry's
  `database/free|express|enterprise` and `oracle/database` (not Oracle
  Linux or GraalVM) open as a connection — APP_USER over SYSTEM, the
  default pluggable database (FREEPDB1, XEPDB1, ORCLPDB1) unless
  ORACLE_DATABASE/ORACLE_PDB names one.
- **Tested**: pure parts always (`OracleTests`); the driver — every type
  above, the limit, PL/SQL, DESC, the catalog, read-only, a wrong
  password, an unknown service, a closed port, TLS to a plain listener —
  against Oracle Database Free with `Scripts/database-test-servers.sh
  oracle` and `OVERTERM_DB_TESTS=1` — its Server page, editing and users in
  `DatabaseOperationsKindsDriverTests`.

### What a driver does beyond statements (DatabaseOperations)

Three protocols a driver conforms to, as far as its engine supports it —
`DatabaseMonitoring` (the Server page), `DatabaseTableEditing` (rows
edited), `DatabaseUserManagement` (the Users page) — in
`DatabaseOperations.swift`, with the values every kind fills in: a
session (`DatabaseActivity`: an id cancelling names, who, a database or
none, where from, state, statement, how long, `isOwn`), a statement's
record (`SlowQuery`), a wait (`LockWait`), sizes, headline numbers
(`ServerFact`); a table's key (`TableKey`: primary, a unique key over NOT
NULL columns, SQLite's rowid); a user or role (`DatabaseUser`, never a
password or its hash) and its grants. A read whose source isn't there
says so — `Monitored.unavailable(MonitorGap)`: the reason and the line
that turns it on — never an empty table. The UI asks the driver's *type*
(`DatabaseDrivers.features(of:)`, through `driverType(of:)`): a kind whose
driver doesn't conform shows no item; a static on the protocol says it of
a kind (Redshift, PostgreSQL's driver, edits no rows). A new kind fills
them in its own file (`PostgresOperations`, `MySQLOperations`,
`SQLiteOperations`); a document store's "row" is a document by `_id`, a
session may have no database. Every read goes through the driver's own
connection — the session's actor, never a second connection — and isn't
recorded in the history. PostgreSQL's, MySQL's and Oracle's drivers run one
operation at a time (`exclusive`, as Redis's): a Save's transaction is
BEGIN, its statements, COMMIT, and a read of the Server page between
them would run inside it.

A kind whose words aren't SQL's — Neo4j, InfluxDB, RabbitMQ, Redis
(`Neo4jOperations`, `InfluxDBOperations`, `RabbitMQOperations`,
`RedisOperations`), MongoDB and DocumentDB, Elasticsearch and OpenSearch,
DynamoDB (`MongoOperations`, `SearchOperations`, `DynamoDBOperations`) —
and a SQL engine whose ways differ — Oracle, ClickHouse, BigQuery
(`OracleOperations`, `ClickHouseOperations`, `BigQueryOperations`) —
fills a few hooks, each with a default that is the SQL engines' way:

- `sessionStops` — how a session is stopped, as `SessionStop`s: the menu
  item, the confirmation's question, what is sent, what it does (Neo4j's
  TERMINATE TRANSACTION, Redis's CLIENT KILL, RabbitMQ's connection
  closed, MongoDB's `killOp` — an operation, never its session —, a
  search task's `_cancel`); empty, none offered (DynamoDB); nil, the SQL
  engines' two (`SessionStop.sql`: cancel the statement, terminate the
  session).
- `editableResult(for:result:)` finds a result's rows itself — a graph's
  nodes, a find's documents, a search's hits, a SELECT's items — and their
  key (`TableKey.Kind.identity`, said as given: `elementId`, `_id`,
  `_index and _id`, a partition and sort key) with each column's type
  (`EditableResult.types`, from `QueryResult.types` — a column of several
  types is `mixed`); nil, the SQL way (`EditableQuery`, `key(of:)`, the
  catalog's columns). `editStatements` makes the Save's statements in the
  kind's console language (SQL's default: `EditStatements` in
  `editDialect`), each with its `terminator` in the listing
  (`EditStatement.listing`: `;`, or a blank line after a JSON body) and a
  `note` the confirmation says once (Neo4j's "its relationships go too");
  `editSaveNote` says how they run together. Each statement is written as
  its console writes it and read back by the console's own parser to run —
  what the preview shows is what runs. A document's field can be removed,
  not only set to null (`CellValue.absent`, the grid's Remove Field, where
  `EditableResult.removesFields`).
- `userStatements()` — a `UserStatementMaking` (`UserStatementMaking.swift`):
  the statements, or requests, its Users page makes, and what its sheets
  ask (`UserForm`: an account field — MySQL's host, MongoDB's database it
  signs in to, filled with the connection's —, toggles, grant kinds, the
  password note; `offers` which buttons a user or role gets;
  `roleCandidates`). `SQLUserStatements` wraps `UserStatements` for the SQL
  engines; `Neo4jUserStatements`, `InfluxUserStatements`,
  `Influx2UserStatements`, `RabbitUserStatements`, `RedisUserStatements`,
  `MongoUserStatements`, `SearchUserStatements` are the others';
  `OracleUserStatements` and `ClickHouseUserStatements` are SQL of their
  own (`UserForm.sql`: listed with `;` as SQL's are). A
  request-shaped user change (RabbitMQ's, InfluxDB 2's) is a `UserRequest`
  line, `METHOD /api/path {json}`, `NEW` before it where it must not
  replace what is there.

A size that counts things rather than bytes (nodes, relationships) says
its `unit`. A slow statement may say what else its record does
(`SlowQuery.detail`: BigQuery's bytes and slot time, Oracle's CPU and
buffer gets, ClickHouse's bytes read) — a "cost" column for agents. A key
may carry a word for the edit bar and its help (`TableKey.label`/`note`:
"mutations", "key not enforced", "by ROWID") and columns a new row sets but
an UPDATE never changes (`fixedColumns`, `EditableResult.isUpdatable`:
ClickHouse's sorting and partition keys). `SQLDialect` quotes Oracle's
names as PostgreSQL's, ClickHouse's and BigQuery's with backslash escapes
(`` `a\`b` ``, `'it\'s'`, no raw newline). `OpsText.maskSecrets` masks
Oracle's `IDENTIFIED BY "…"` (or a bare word) too.

### Server page (monitoring)

A connection's page in the right slot (`DatabaseSlotModel`,
`DatabaseServerModel`, `DatabaseServerView`; `RightPane.Mode.database`),
from its row's menu (Server) or ⌘K (Server: name). Its tabs are the
driver's `monitorParts`: Overview, Activity, Slow Queries, Locks, Sizes.
**Read only while it shows**: the tab on screen is read again every 5 s
(Pause stops it); Slow Queries and Sizes, heavier, when their tab opens
and on Refresh. A session is cancelled or terminated from its menu — asked
first (`WriteConfirmation`), refused on a read-only connection, never
offered on the page's own session (the driver refuses it too).

- **PostgreSQL**: `pg_stat_activity` (client backends; `pg_cancel_backend`,
  `pg_terminate_backend`); `pg_stat_statements`, the hundred costliest by
  total and the hundred by mean (`total_exec_time` from 13, `total_time`
  before) — not installed, or installed but not preloaded, said with
  `shared_preload_libraries` and `CREATE EXTENSION`; `pg_blocking_pids`
  against `pg_stat_activity`, the lock from `pg_locks`; sizes from
  `pg_database_size` (where CONNECT is allowed), `pg_total_relation_size`,
  indexes; version, uptime, connections of `max_connections`, the shared
  buffers' hit rate, replica and its lag, commits, deadlocks. Another
  user's statement is `<insufficient privilege>` without
  `pg_read_all_stats` — said under the list.
- **Redshift** (not tested against a cluster): `stv_sessions` with
  `stv_recents`, `sys_query_history` grouped by text, `svv_transactions`'
  waits, `svv_table_info`; no indexes.
- **MySQL, MariaDB**: `information_schema.PROCESSLIST` (`KILL QUERY`,
  `KILL`; other users' sessions need PROCESS — said);
  `performance_schema.events_statements_summary_by_digest`, else MariaDB's
  `mysql.slow_log` when `log_output` is TABLE, else what to turn on; MySQL's
  `performance_schema.data_lock_waits`, MariaDB's
  `information_schema.INNODB_LOCK_WAITS` (PROCESS); sizes from
  `information_schema` (MySQL caches them up to a day — said) and indexes
  from `mysql.innodb_index_stats`; `SHOW GLOBAL STATUS`, the variables,
  `SHOW REPLICA STATUS`.
- **SQLite**: the overview alone — the library's version, the file, pages,
  free pages, journal mode, encoding — and Check Integrity
  (`PRAGMA integrity_check`, on request).
- **Neo4j** (`Neo4jOperations`): `SHOW TRANSACTIONS YIELD *` is Activity
  (the page's own told by its statement; TERMINATE TRANSACTION), Slow
  Queries (what runs now, longest first — finished ones are in query.log
  on the server's disk, not read over HTTP, said) and Locks (each
  transaction's `Blocked by: […]`); `dbms.components()`, the databases,
  nodes and relationships from the count store; Sizes are each label's
  and relationship type's count (a `unit`, not bytes — the store's bytes
  only where JMX says them, 4.x).
- **InfluxDB** (`InfluxDBOperations`): 1.x `SHOW DIAGNOSTICS`/`SHOW STATS`
  (version, uptime, series, heap, queries, points written), `SHOW QUERIES`
  (`KILL QUERY`), shards' `diskBytes` by database and retention policy —
  each an admin's, else said with the GRANT; 2.x `/health` and
  `/metrics`' headline numbers, the buckets with their retention and
  their shards' bytes (`storage_shard_disk_size` by bucket id); its
  running queries aren't listed (said). 3.x: its health only — said.
- **RabbitMQ** (`RabbitMQOperations`): `/api/overview` and `/api/nodes`
  (memory of the high watermark, disk free, file descriptors, alarms
  said), the connections as sessions with their channels' consumers and
  unacked messages (Close Connection: `DELETE /api/connections/<name>`;
  none is the page's own — Overterm speaks HTTP), the queues by bytes
  with their rates and each vhost's sum. Another user's connections are
  shown to a user tagged monitoring or administrator — said.
- **Redis** (`RedisOperations`): its own page stays Server Info
  (`RedisSlotView`) — the panel and ⌘K offer no second one — but its
  reads are the shared ones too, with the same parsers (`RedisInfo`,
  `RedisClients`, `RedisSlowEntry`), so agents' tools say what the page
  does: INFO, CLIENT LIST (CLIENT KILL; its own client marked), SLOWLOG
  GET with the same command line together and AUTH's and ACL's secrets
  masked.
- **MongoDB**: `serverStatus` (version, uptime, connections of current +
  available, opcounters, the WiredTiger cache used, memory, network) and
  hello's topology; `$currentOp` with `allUsers` (this user's own without
  the inprog privilege; the page's own operation by hello's
  `connectionId`; a command's `pwd` and secret-named fields masked; an
  operation with no client is a daemon) — cancelled with `killOp`, no
  session ended; the profiler of the console's database (`system.profile`,
  its last 1,000 entries summed by namespace, kind and query hash, shown as
  shapes — every value `?`), `$queryStats` first where the server has it,
  the profiler off said with `runCommand({ profile: 1, slowms: 100 })`;
  waits from `$currentOp`'s `waitingForLock` — MongoDB doesn't say on
  whom, so the blocker named is the longest-running operation holding an
  exclusive lock on the same database, else "?"; sizes from `listDatabases`
  and each collection's `$collStats` (collStats on DocumentDB), the console's
  database, 100 collections at most. **DocumentDB** (not tested against a
  cluster): `currentOp` with `$all`; no Slow Queries (its profiler writes to
  CloudWatch Logs) and no Locks — the overview says so.
- **Elasticsearch, OpenSearch**: `_cluster/health`, `_nodes/stats` (the
  fullest heap, the busiest CPU, disk), hot_threads' headline lines;
  `_tasks?detailed` (the listing's own task marked; cancelled with
  `POST /_tasks/<id>/_cancel`, an id checked to be `node:number`); the
  search slow log is the nodes' files, not readable over the API — said,
  with each index's thresholds and the `_settings` line that sets one;
  OpenSearch's Query Insights (`_insights/top_queries?type=latency`) where
  installed, its record off said with the cluster setting; `_cat/indices`
  by store size. No Locks.
- **DynamoDB**: no sessions, slow-query record or locks: the overview
  (region, tables, `DescribeLimits`) and Sizes — each table's
  `DescribeTable` (items, size, billing, capacity, status, GSIs and LSIs as
  indexes), `DescribeTimeToLive`, `DescribeContinuousBackups` (PITR); 100
  tables at most. Consumed capacity is CloudWatch's — said.
- **Oracle** (`OracleOperations`): `v$session` with its statement from
  `v$sql` (INACTIVE is idle); Cancel Statement… is `ALTER SYSTEM CANCEL SQL
  'sid,serial#'`, Kill Session… `ALTER SYSTEM KILL SESSION '…' IMMEDIATE`
  (ALTER SYSTEM's; the id checked to be digits before it is put in a
  statement). One of Overterm's own connections (`program` Overterm) is
  offered Cancel only, and the driver refuses its kill: OracleNIO never
  answers a statement on a killed session — it is disconnected in the
  panel. `v$sqlstats`, the hundred costliest by elapsed time and the
  hundred by a call's, with CPU and buffer gets; locks from `v$session`'s
  `blocking_session`, the object from the row it waits on, an idle
  blocker's last statement; sizes from `dba_segments` — schemas as the
  "databases", the biggest tables and indexes outside Oracle's own schemas
  — else `user_segments` (this user's own, said); `v$instance`,
  `v$database`, sessions and processes of their `v$parameter`, the buffer
  cache's hit rate. A user who may not read `v$`/`dba_` views is told the
  grant (SELECT_CATALOG_ROLE); the overview falls back to `v$version`.
- **ClickHouse** (`ClickHouseOperations`): no Locks (it takes no row
  locks). `system.processes` — every running query, the page's own read
  marked (`queryID()`); Kill Query… is `KILL QUERY WHERE query_id = …`, its
  one stop — HTTP has no session to end. `system.query_log`'s last seven
  days grouped by `normalized_query_hash`, the page's own reads left out
  (they start with `ClickHouseOps.marker`) — no query log, said with the
  setting; sizes from `system.parts` (active, on disk) and
  `system.data_skipping_indices`; version, uptime, connections of
  `max_connections` (`system.server_settings`), memory, the mark cache's
  hit rate, merges and mutations not done, replicated tables' delay.
- **BigQuery** (`BigQueryOperations`): no server — the project's jobs.
  Overview and Activity from the REST API's `jobs.list` (running and
  pending; everyone's with `bigquery.jobs.listAll`, else this account's —
  said), free; Cancel Job… is `jobs.cancel` at the job's location, never a
  job the page's own reads started. Slow Queries
  (`region-<location>.INFORMATION_SCHEMA.JOBS_BY_PROJECT`, the last seven
  days grouped by the normalized query, by slot time, with bytes processed
  and slots) and Sizes (`TABLE_STORAGE`, datasets as the "databases") are
  queries, billed as any — the overview says so. No location on the
  connection: US, said. No Locks.

### Editing rows

A console result whose rows are one table's is edited in its grid
(`ResultEditor`, `ResultGrid`): Select Top from the tree, or any
`SELECT * | columns FROM [schema.]table [alias] [WHERE …] [ORDER BY …]
[LIMIT …]` — `EditableQuery` (pure) refuses a join, a comma, GROUP BY,
DISTINCT, UNION, a subquery in FROM, and any expression or alias in the
select list (an alias could pass another column off as the key). Its key
(`key(of:)`: the primary key, else a unique key over NOT NULL columns, not
partial or on expressions; SQLite's rowid for a rowid table, which needs
`SELECT rowid, *`) must be among the result's columns, each of which must
be the table's (`EditableResult.match`). Otherwise the status bar says why
(Read only, its reason on hover). A read-only connection, or a kind whose
driver doesn't edit, offers nothing.

- **Changes are pending** (`PendingEdits`, pure) until Save: a cell
  (double-click; several lines, or Edit Value…, in a sheet; Set to NULL,
  Set to Empty String — NULL and `''` are two), a row added (its columns
  DEFAULT until set), duplicated (the key and generated columns left to
  the new row), deleted; Revert. The grid tints an edited cell, strikes a
  deleted row, greens an added one; it keeps where each row came from
  (`sortedIndexes`), so a sorted grid edits the right row. Generated
  columns, and those whose text isn't their value (a SQLite BLOB, MySQL's
  binary and spatial types), aren't written.
- **The statements** (`EditStatements`, pure): deletes, updates, inserts,
  each row found by its key's values as read; every name quoted and every
  value a literal the engine's way (`SQLDialect`; MySQL's backslashes as
  the session's sql_mode has them). Preview shows them; Save asks with
  them all (`WriteConfirmation`), then applies them in one transaction —
  each must change the one row it names (MySQL's UPDATE counts only rows
  it changed, so a 0 is checked by counting the key's rows), else
  everything rolls back and the error says which. Then the statement is
  run again and its rows replace the old; what ran goes in the history.
  Redshift doesn't enforce its keys, so its rows aren't edited.
- **Neo4j's nodes** (`Neo4jEdits`, pure): `MATCH (n:Label) [WHERE …]
  RETURN n [ORDER BY …] [SKIP …] [LIMIT …]` — one label, the node itself
  returned — comes back as rows of its nodes' properties (`flatten`:
  `elementId(n)`, then each property, sorted), each found again by its
  `elementId` (`TableKey.Kind.identity`). A cell is written as the type
  the catalog has seen for its property (`db.schema.nodeTypeProperties`:
  String, Long, Double, Boolean, or a list of one); a date, a point, or a
  property seen with two types is read-only — its text isn't its value.
  NULL is `REMOVE n.p`, `''` an empty string; a node added is `CREATE
  (n:Label {…})`, deleted `DETACH DELETE` (its relationships with it —
  the confirmation says so). Each statement `RETURN count(n)`, all in one
  explicit transaction (`/db/<db>/tx`), each checked to count 1, else
  rolled back. Over the transactional API only.
- **MongoDB, DocumentDB** (`MongoEdits`): a `find()` on one collection —
  not an aggregate, not a projection that computes — whose `_id` is shown
  and of one type. A cell is a top-level field: `$set` to a value or null,
  `$unset` by Remove Field; a field with a dot or a leading `$` refused (a
  path, an operator); a new document `insertOne` (its `_id` made at run
  time unless set), a deleted one `deleteOne`, an `_id` never changed. Typed
  text is read by its column's type (a string as itself, an int an int, a
  date its ISO time, an ObjectId its hex), else as the shell writes a value.
  Each write must find exactly its document; on a replica set, mongos or
  DocumentDB all go in one transaction (`lsid`, `txnNumber`,
  `commitTransaction`), on a standalone server one by one — the
  confirmation says which.
- **Elasticsearch, OpenSearch** (`SearchEdits`): a `_search`'s hits, found
  by `_index` and `_id` (and `_routing`); with `"seq_no_primary_term": true`
  (Select Top asks for it) on the version read — `if_seq_no`,
  `if_primary_term`, a 409 said as changed since read. `_update` with `doc`,
  a painless script where a field is removed; `POST /<index>/_doc`, or
  `_create/<id>` when the new row's `_id` is set, into its `_index` cell or
  the one index the search named; `DELETE`. Each `refresh=wait_for`, so the
  hits read again show it; no transactions — one by one, said. A `_source`
  filter refuses (a part of each document). Values by the field's JSON type.
- **DynamoDB** (`DynamoEdits`): a `SELECT` from a table (not an index) whose
  partition and sort key are shown, in PartiQL run by `ExecuteTransaction`
  (100 statements at most): `UPDATE … SET … REMOVE … WHERE` the key and each
  edited scalar as read, `INSERT … VALUE` (fails where the key is taken),
  `DELETE … WHERE` the key — PartiQL checks no condition of a missing item,
  so one already gone is a no-op. S, N, BOOL, NULL; a map,
  list or set as JSON; a binary attribute read only.
- **Oracle**: the SQL way, in Oracle's quoting — the primary key, else an
  enabled unique key over NOT NULL columns, else a heap table's ROWID
  (`SELECT ROWID, t.* FROM … t`; the bar says "by ROWID", the confirmation
  that it holds until the table is moved or shrunk); an unquoted name is
  found upper-case. CLOBs, BLOBs, LONG, JSON, object types, virtual and
  identity ALWAYS columns aren't written. A Save sets the session's date,
  timestamp and number formats to the grid's (`OracleOps.nlsSetStatements`)
  so a value's text reads back as itself, and puts the session's own back
  after. Oracle keeps `''` as NULL — said. No DEFAULT VALUES: a new row
  sets one column at least.
- **ClickHouse**: only a plain MergeTree (Replicated, Shared too) whose
  primary key is plain columns, none Nullable — its rows are found by it,
  and ClickHouse doesn't keep it unique. A change is a mutation
  (`ClickHouseOps.editStatements`: `ALTER TABLE … UPDATE`, a lightweight
  `DELETE FROM`, `INSERT`), sent one at a time with `mutations_sync`, each
  UPDATE and DELETE only after counting the key's rows and finding one; no
  transaction: one that fails stops the rest, the error says which ran.
  The bar says "mutations". The sorting and partition keys are set by an
  INSERT, never changed in a row (`fixedColumns`); MATERIALIZED and ALIAS
  columns, arrays, maps, tuples, JSON aren't written.
- **BigQuery**: only a table with a primary key declared
  (`INFORMATION_SCHEMA.TABLE_CONSTRAINTS`) — BigQuery enforces none, the
  bar says "key not enforced". Its own `editableResult` reads the key and
  every column's type (`EditableResult.types`); each literal is cast to
  its column's (`BigQueryOps.editStatements`: `CAST('5' AS INT64)`, a type
  only as the catalog's words); nested, BYTES and GEOGRAPHY columns aren't
  written. A Save is one script (`BigQueryOps.script`): a transaction whose
  every statement is checked by `@@row_count`, any failure rolled back and
  raised again.
- **Not edited**: InfluxDB — a point isn't updated in place (a write of
  the same series and time overwrites it) and a delete is by time range
  and predicate, never a row; RabbitMQ — messages aren't rows; Redis — a
  key has its own page.

### Users and roles

A connection's Users page in the right slot (`DatabaseUsersModel`,
`DatabaseUsersView`), from its row's menu or ⌘K: users and roles with their
attributes (superuser, logs in, creates databases or roles, replication,
locked, password expired, valid until, connection limit) and memberships;
a picked one's grants. New User…, Change Password…, Grant…, Grant Role…,
Drop… (its name typed), Revoke… from a grant's menu: each made by
`UserStatements` (pure — names quoted, privileges only from the engine's
list, never typed), shown in the sheet as it will run, asked
(`WriteConfirmation`), sent once; refused on a read-only connection.

- **A new password** is typed in SecureFields, lives in the sheet's state
  until its statement is sent, and is never kept — not the keychain, a
  log, the history. PostgreSQL's goes as its SCRAM-SHA-256 verifier
  (`scramVerifier`, as psql's `\password` makes it) and Redshift's as its
  md5 form, so neither is in the clear on the wire or in a server log;
  MySQL's goes as `IDENTIFIED BY` over the text protocol (MySQLNIO logs a
  prepared statement's text, a simple query's never). Every preview,
  confirmation and error shows `shown` — the statement with the password
  masked — and an error is scrubbed of it (`UserStatement.scrub`).
- **PostgreSQL**: `pg_roles` (never `pg_authid`), `pg_auth_members`; grants
  from the catalog's ACLs (`aclexplode` of databases, schemas and this
  database's tables — readable by anyone) and what the role owns. CREATE
  ROLE … LOGIN PASSWORD, ALTER ROLE … PASSWORD, GRANT/REVOKE on a
  database, schema, all tables in a schema or a table, GRANT role, DROP
  ROLE. **Redshift**: `pg_user`, `pg_group` as roles, `svv_relation_privileges`.
- **MySQL, MariaDB**: `mysql.user` without `authentication_string` (or
  MariaDB's `Password`), MariaDB's lock flag from `mysql.global_priv`;
  roles from `mysql.role_edges` (MySQL 8) or `mysql.roles_mapping`; grants
  by `SHOW GRANTS FOR`, read with any `IDENTIFIED …` (MariaDB prints the
  hash) cut out first (`MySQLOps.redact`). A user who may not read
  `mysql.user` is told so, with the grant an administrator would give.
- **Neo4j**: `SHOW USERS` (and Enterprise's `SHOW ROLES`, `SHOW ROLE|USER
  … PRIVILEGES AS COMMANDS`) on `system`. CREATE USER … SET ENCRYPTED
  PASSWORD — its stored form, `1,<hash>,<salt>` (SHA-256 of salt and
  password, hashed 1024 times), so the password is never in the clear
  on the wire or in the query log — ALTER USER, DROP USER; Enterprise:
  CREATE ROLE, GRANT ROLE, a privilege granted to a role on a database or
  graph, a listed privilege revoked in the server's own words (`GRANT … TO
  r` → `REVOKE GRANT … FROM r`). Community has no roles or privileges —
  said.
- **InfluxDB**: 1.x InfluxQL — `SHOW USERS`, `SHOW GRANTS FOR`, CREATE
  USER (admin: WITH ALL PRIVILEGES), SET PASSWORD (InfluxDB redacts it
  from its log), GRANT/REVOKE READ, WRITE, ALL on a database, DROP USER.
  2.x API — users created, their password set and made members of the
  connection's organization (`{user:name}` and `{org}` in the request are
  ids looked up just before sending), dropped; a user's tokens listed as
  its grants by description and permissions — the token's value is never
  decoded — and revoked (deleted); tokens aren't made here, since a new
  one's value would have to be shown. 3.x has tokens, not users — said.
- **RabbitMQ**: `/api/users?columns=name,tags` (never `password_hash`),
  permissions per vhost and topic permissions. A user is a PUT with its
  password's `rabbit_password_hashing_sha256` hash (salt and SHA-256,
  RabbitMQ's own — never the password), its tags (administrator its
  superuser); a new one never replaces one (`NEW`); a password change
  PUTs its tags with it. Permissions on a vhost: configure, write, read —
  each `.*` or `^$`; revoked and dropped with DELETE. Only an
  administrator lists users — said, with `rabbitmqctl set_user_tags`.
- **Redis**: ACL — `ACL LIST`, each line's password hashes counted ("a
  password set"), never kept; its commands, key patterns (`~`, `%R~`,
  `%W~`), channels and selectors as its grants. ACL SETUSER with each
  word one argument, the password as `#<sha256>` (never in the clear, in
  MONITOR or the slow log); a new user's line starts with `reset` and is
  refused over one that exists; a row revoked whole (nocommands,
  resetkeys, resetchannels, clearselectors); ACL DELUSER. Changes are the
  running server's — ACL SAVE or CONFIG REWRITE keeps them (said).
- **MongoDB, DocumentDB** (`MongoUserStatements`): `usersInfo` with
  `forAllDBs` (else the auth database's), custom roles by `rolesInfo` —
  never `showCredentials`; a user is `name@database` (`DatabaseUser.host`
  carries the database). Grants: its roles (each revocable) and what they
  give by resource (`showPrivileges`; DocumentDB's roles alone). Grant… is
  a built-in role on a database (admin's cluster-wide ones too); Grant
  Role… one of the server's own. `createUser`, `updateUser` (the password,
  once, inside the command — the server keeps its SCRAM verifiers),
  `grantRolesToUser`, `revokeRolesFromUser`, `dropUser`/`dropRole`, as
  `db.getSiblingDB(…).runCommand({…})`.
- **Elasticsearch** (`SearchUserStatements`): `_security/user` and
  `_security/role` (a password never in either answer); a user's grants are
  its roles' cluster and index privileges. Create (`POST`), change password
  (`_password`), Grant Role/revoke by writing the user's roles whole (its
  name and email kept), `DELETE`. **OpenSearch**: the security plugin's
  `internalusers` (its `hash` never read), `roles`, `rolesmapping` — mapped
  roles said, not changed; a user's own `opendistro_security_roles` and its
  password by `PATCH`. Security off, or a user without `manage_security`
  (OpenSearch: the REST API's admin), is said. No Grant…: privileges are
  roles'.
- **DynamoDB** has no users of its own (IAM's): no page.
- **Oracle** (`OracleUserStatements`): `dba_users` (Oracle's own left
  out; never a password column), `dba_roles` (those made here, and
  CONNECT, RESOURCE, DBA and the catalog roles — Oracle's own granted,
  never dropped), `dba_role_privs`; grants from `dba_sys_privs` (a system
  privilege each), `dba_role_privs` and `dba_tab_privs` — this user's own
  from `user_*` without SELECT_CATALOG_ROLE, another's said. CREATE USER …
  IDENTIFIED BY `"…"` (Oracle's password is a quoted identifier: no `"` in
  it; sent once, encrypted only over TCPS) and GRANT CREATE SESSION when it
  logs in; a plain name typed is upper-cased as Oracle reads it. Grants: a
  system privilege (WITH ADMIN OPTION) or a table's (WITH GRANT OPTION);
  roles only as roles; DROP USER/ROLE — what it owns must go first.
- **ClickHouse** (`ClickHouseUserStatements`): `system.users` (never
  `auth_params`), `system.roles`, `system.role_grants`, `system.grants` by
  `*.*`, `db.*`, `db.table`. A user from the server's users.xml or LDAP
  can't be changed by SQL: said among its attributes, offered no write.
  CREATE USER … IDENTIFIED WITH `sha256_hash` BY the salted hash — the
  password never on the wire — and VALID UNTIL, or CREATE ROLE for one that
  doesn't log in; GRANT/REVOKE on the server, a database or a table (a
  column's grant and a partial revoke left alone); roles; DROP USER/ROLE.
- **BigQuery** has no Users page: who may do what is Google Cloud IAM, not
  SQL.

### Saved queries

Any connection's (`DatabaseModel.saved`, `Database/saved.json` in
Overterm's folder — text only, never a secret): the console's bookmark
keeps the statement at the caret by name, the panel lists them under the
connection (Saved), a click runs one in its console; a connection deleted
takes its own.

### SSH tunnels (SSHTunnel)

A server connection can go through a bastion: `/usr/bin/ssh -N -L`
forwarding a free local port to host:port as the bastion sees them, so
the user's `~/.ssh/config`, keys and agent work unchanged. The driver
connects to `127.0.0.1:<port>`; `serverName` keeps TLS on the database's
own name (PostgresNIO's `tlsServerName`, MySQL's `serverHostname`,
ClickHouse's trust policy). A password or key passphrase is a keychain
secret (`.ssh`) handed to ssh by SSH_ASKPASS — a script that prints an
environment variable set for that one process; with none, BatchMode, so a
prompt never hangs. A new host key is accepted and remembered
(`accept-new`), a changed one refused. Ready when the local end answers;
if ssh exits first, its last line is the error (lines end `\r\n` — one
Character in Swift). The session closes its tunnel; the app closes every
one on quit. Tested against an Alpine sshd beside PostgreSQL
(`SSHTunnelTests`, the `databaseTunnel` scenario).

### Production connections

A connection can be production (issue #20, DB-G2; decision D-3's option
b, Kubernetes' model). Its name, host, database, project, file, SSH host or
AWS profile suggests it through the shared rule (`ProductionNames`, in
OvertermCore: `prod`, `prd`, `production` or `live` as a word, a digit run
allowed after it — Terraform's default pattern too); the form's Production
switch raises a connection the names don't, and is greyed on where they
do — a hand change only raises. The flag (`DatabaseConnection.production`)
is kept in connections.json beside the rest, never a secret. A production
connection is labelled on its panel row (`TreeRow`'s `production`), in its
console's toolbar and on each result tab (`DatabaseProductionLabel`). Its
writes are not locked; they are asked with its name typed
(`DatabaseProduction.guarded`, the sheet's button greyed until the name
matches — `DestructiveKeys.enables`): a statement that destroys (always,
whatever `database.confirmDestructive` says), a preview's write, a Save of
edited rows, a session's cancel or end on the Server page and a Users
page statement (`UsersConfirm.question`: a grant, a revoke, a password,
a new user). A question that already asks a name (a Kafka topic's delete,
a user's drop) keeps it. Elsewhere
nothing changes: the same questions, no name. The console's destroying
statement is asked as an agent's is (DB-U2, `SQLConsole.destructiveQuestion`):
the connection by name, its kind and server, every character of the
statement. An agent's write on production is refused unless
`database.agentWritesOnProduction` allows it (held when edited outside,
off by default; `DatabaseMCP.productionRefusal`), and then asked every
time with the tab and agent (`MCPAsker`), the connection named and typed
(`DatabaseMCP.question`); `db_connections` says which are production. The
`database` and `databaseAgent` scenarios check the labels, the typed name
and the agent's refusal.

### Agents (DatabaseMCP)

On the MCP server the browser's tools are on (BrowserBridge), with
`database.agentAccess`: `db_connections`, `db_schema`, `db_query`,
`db_server`, `db_activity`, `db_slow_queries`, `db_locks`,
`storage_connections`, `storage_list`, `storage_read`. The four Server
tools are the page's reads as Markdown tables (`ServerText`), statements
on one line and cut (a slow statement's `detail` — BigQuery's bytes and
slots — as a "cost" column when a kind says one); no tool cancels a
session, edits a row or changes a user, and none reads a password or its
hash. Connections are
named, never their secrets. `db_query` takes one statement and reads only:
`SQLText.agentReads` is stricter than a person's check — a WITH hiding a
write, `SELECT … INTO` and `EXPLAIN ANALYZE` of a write all count as
writes. Text can't see what a function does; a read-only connection is the
database's own guarantee. With `database.agentWrites`, a write is put to
the user in the window (`DatabaseMCP.allow`) and runs only on yes; a
read-only connection refuses it anyway. What an agent runs goes into the
history like anything else. Storage is read-only for agents. The
`databaseAgent` scenario drives it through `BrowserMCP.handle`.

### Storage

S3 and GCS are connections in the same panel (`DatabaseKind.s3`, `.gcs`),
their buckets where a database's schemas would be.

- **S3** (`S3Client`, `S3Signer`): every S3-compatible service — AWS,
  DigitalOcean Spaces, MinIO, R2, B2, Wasabi, any endpoint
  (`StorageProvider` fills the endpoint from the region and says whether
  the bucket goes in the path). SigV4 is ours, checked against AWS's own
  examples (`S3SignerTests`); no SDK. Keys come from the form (the secret
  in the keychain, as a password) or a profile in `~/.aws/credentials`
  (`AWSProfile`). Uploads stream from the file with their SHA-256 worked
  out first, downloads go to a file; a batch delete carries its
  Content-MD5 and falls back to one at a time where a server lacks it.
- **GCS** (`GCSClient`): the JSON API, signed in as BigQuery is — a
  service account's key or `gcloud` (`BigQueryDriver.token`, by scope).
- **The session** (`StorageSession`): buckets, each folder's listing by
  `bucket/prefix` a page at a time, the transfers with their progress.
  A folder is a prefix: New Folder writes a `name/` marker, and deleting a
  folder lists every key under it first and says how many. A read-only
  connection refuses every write here too.
- **A file** (`StorageObjectModel`, `StorageObjectView`) opens in the right
  of the window — the right slot's `.object` mode, read only while it
  shows. Its metadata, then a preview (`FilePreview`, pure): CSV/TSV as
  rows in `ResultGrid`, JSON(L), logs and code as text — the first 2 MB,
  by a ranged read — images and PDFs whole up to 30 MB. Open in Editor
  opens a copy from the cache.
- **Tests**: `StorageClientTests` against the RustFS container
  (`Scripts/database-test-servers.sh`); the `storage` scenario makes a
  bucket, uploads a file and a folder, previews both, deletes — skipped
  when nothing answers on :59000.

## Docker (⌥⌘P, a page; the rail's shippingbox)

Docker Desktop's work on a page of its own, over the body like Settings
(`WorkspaceOverlay.docker`, made the first time it opens; the window wires
it from its declaration, `dockerWorkspacePage` — a `WorkspacePage`): the engine the
user's `docker` reaches — Docker Desktop, OrbStack, Colima — and its
containers, grouped by compose project. Settings ▸ Docker turns it off
(nothing is read then) or points it at another engine.
An agent's own container for a worktree (`AgentContainerSpec`,
`AgentContainers`, labelled `overterm.agent-container`) is made through
the same `DockerEngine`; see Agents, The agent's Linux container.

- **Where the engine is** (`DockerEndpoint`, pure once the files are read):
  as the CLI finds it — `DOCKER_HOST`, `DOCKER_CONTEXT` or `config.json`'s
  `currentContext`, that context's record (`contexts/meta/<sha256>/meta.json`),
  the default socket. `docker.endpoint` overrides it with a host, and
  `docker.context` (the engine menu's list) with a context — for Overterm
  alone: the CLI's current context is never changed, and the commands
  Overterm types carry `DOCKER_CONTEXT=`; an isolated run
  reaches none unless `OVERTERM_DOCKER_HOST` names one (a scenario's fake).
  `DockerRuntime` says which engine it is from the socket's path, the
  context and `/info`, how to start, stop and restart it, and the rest its
  own CLI does for it (`extras`: Docker Desktop's update check, update,
  Kubernetes status, diagnose, logs; OrbStack's and Colima's status) —
  the engine menu runs them in a terminal tab. Rancher Desktop is
  `rdctl`'s: `start` (which opens the app), `shutdown`, and its app's
  `/v1/backend_state` for whether the VM is up (`DISABLED` is up, with
  Kubernetes off). Podman answers the same API (podman-compose writes
  Compose's labels too, but never `oneoff`).
- **Events kept** (`DockerEventLog`, DOCK-G10): the containers' events
  the model already listens to, the last 1,000 in memory, forgotten when
  the engine changes; only name, project, service, exit code, signal and
  health are kept of an event's attributes. A container's and a
  project's Events tab (`DockerEventsPane`) lists them newest first.
- **A remote engine** (`ssh://user@host`, a context's or `DOCKER_HOST`;
  `DockerSSH`): the system's ssh forwards a socket here to the engine's on
  the host (`-L local.sock:/var/run/docker.sock`, the local end the user's
  alone), so the transport talks to a unix socket as it does for a local
  engine and one ssh carries every call and stream — the CLI's own way,
  `docker system dial-stdio`, is an ssh per connection. The engine's socket
  there is the URL's path, else what the host's `docker context inspect`
  says, else `/var/run/docker.sock`. BatchMode, its own connection
  (ControlMaster off), the user's ~/.ssh/config, keys and agent: whatever
  `docker -H ssh://` does works; nothing is asked. A forward whose ssh has
  gone is opened again by the next call, one per host, closed when it is
  no longer the engine and when the app quits. What ssh says is the
  engine bar's reason — a refused key, or the host's socket refused
  (`connect failed: Permission denied`: the user isn't in its docker
  group). A remote engine is `.engine` whatever `/info` calls it (Docker
  Desktop's commands would start this Mac's); its ports open on the host
  (`publishedHost`, the name `ssh -G` resolves; one bound to the host's
  loopback has no link), aren't a checkout's servers or a port conflict
  here, and a database in it is reached through the Database client's
  own SSH tunnel to the host. The engine menu adds a shell on the host and
  its `daemon.json` and log there, in a terminal tab.
- **Production engines** (DOCK-G1, decision D-3 (b): Kubernetes' model;
  `DockerEngineClass`). An engine's class is suggested by
  `DockerEngineClassifier`: production when a word of its context's name
  or its host matches `ProductionNames`, the rule every target shares (`prod`,
  `prd`, `production`, `live`, a digit run allowed), local when it is on
  this Mac (its own socket, a loopback address), else remote. Its entry in
  `docker.engines` — by the context's name, else the host, else the
  `DOCKER_HOST` spelling; a security setting, held when edited outside —
  sets `class` (it only raises the suggestion), `writable` and
  `agentWrites`. `DockerEngineGuard` is the engine as writes see it, and
  `gate` the one rule: nothing more on an engine that isn't production;
  on production, remove (every resource's), compose down, Clean Up's
  prunes and a shell, debug shell or client inside a container ask with
  the engine's name typed (`DockerActions.confirmTyped`, the window's
  `WriteConfirmation` in production's red; a wrong name does nothing), stop
  and restart a plain question naming it, and so do Run (the Run window,
  an image's Run in a Tab, a service's one-off), a pull (an image's, a
  project's or a service's, Pull Updates once for all) a tag and a
  rebuild (`DockerWrite.change`, `guardedChange`); an Up, Watch, a rename,
  `docker update`, a volume's import or clone, a network's connect and a
  file copied in ask nothing more on production. `writable: false` means
  the engine takes no write from Overterm, production too — nothing is
  locked otherwise: `DockerEngine.checkWrite` refuses every request but GET
  and HEAD before it is sent (`writeRefusal`, set by `DockerModel` from
  the settings; a pull's stream ends with it), except what only reads
  through a write — a folder listed by exec, a volume's helper made and
  removed — marked `DockerEngine.reading`; every verb that writes is
  greyed with the reason (`readOnly`, each `verbs(for:)`; logs, inspect,
  copies, exports, scans and files out stay), the page's own paths and
  keys say it before a sheet or a tab (`refusedReadOnly`), a file dropped
  into a Files tab or saved back from the editor is refused at its foot,
  and DockerMCP's writes are refused by `agentRefusal`.
  `DockerPageModel+Engine` (`guarded`, `askDestroying`, `guardedAct`,
  `guardedExec`) is where the page and the panel's verbs ask. The card
  says Production or Read-only (`DockerEngineClassMark`). Agents: a local
  engine keeps `docker.agentWrites`; a remote or production one refuses
  agents' writes unless its entry sets `agentWrites: true`
  (`agentRefusal`, before anything is asked); every agent's question
  names the engine, production's with its name typed for remove, down and
  exec, and one whose engine or settings changed while asked does
  nothing.
- **Talking to it** (`DockerEngine`, `DockerAPI`): the Engine API over the
  unix socket with SwiftNIO's HTTP/1.1 (one connection a call, ~30 ms),
  the API version settled with `/_ping`. Streams — events, followed logs,
  stats, a pull — are `AsyncThrowingStream`s that close their connection
  when the reader leaves. A request's body can be written as it is read,
  its length said first: each piece is flushed before the next is read,
  so the socket sets the pace (a folder copied in). A response's body can
  be read the same way (`receive`, NIO's async channel): the socket is
  read further only as the reader takes the pieces, so a folder copied
  out to a slow disk slows the engine down rather than piling up in
  memory, as a stream's unbounded buffer would. Pure helpers beside
  it: log frames demuxed across any cut and lines read for their level
  (`DockerFrames`), a plain ustar writer and an incremental reader for
  `archive` (macOS's `tar` adds xattrs the engine fails on), stats as
  `docker stats` works them out, ports once rather than once per
  address family, secret-looking env values masked (`DockerStats`). A `;`
  in a query is encoded: Go refuses one there, and a commit's comment may
  hold one.
- **`docker` itself** (`DockerCLI`): for what the API doesn't answer — a
  runtime's own status while its socket is silent (`docker desktop
  status`, `orb status`, `colima status`), and a checkout's compose file as
  Compose resolves it (`compose config`, run in the checkout:
  `DockerCLI.run(in:)`). Found where installers put it (an app from the
  Dock has none of it on its PATH), run through `Git.run`, told the context
  or host Overterm uses. Its stderr can be followed as it comes, while its
  stdout is kept whole (Scout's progress, then its report).
- **The model** (`DockerModel`, one for the app): whether the engine
  answers, its containers, the compose projects among them
  (`ComposeProjects` — Compose's only record is its labels; a checkout's
  stack is the projects run in it or from a compose file in it, compared by
  real path). Events keep it current, a burst read as one list 120 ms after
  it starts, filtered to what changes a list (healthchecks' `exec_*` are
  most of the traffic). It starts when the page first shows; a page on
  screen adds a 15 s poll for "Up 2 minutes". An engine that goes away
  empties the lists and is tried again at growing intervals.
- **A checkout's project before it runs** (`ComposeConfig`, pure;
  `ComposeFileModel`, one per window): Compose keeps no record of a project
  until its containers exist. So the selected tab's checkout's compose file
  is read the way `up` will read it: `docker compose config --format json
  --no-env-resolution`, in the checkout, without `-f` (Compose before 2.35
  doesn't know the flag, and is asked again without it). That is the only way
  to get what `up` gets: the name as Compose settles it
  (`COMPOSE_PROJECT_NAME` in `.env`, then `name:`, then the folder's,
  lowercased), the override merged, `include` and `extends` resolved, `.env`
  filled in, only the active profiles' services. It reaches no engine; that
  was checked against a socket that counts connections. Only names, images,
  build folders, published ports, dependencies, replicas and whether a
  service has a `develop.watch` are kept, never `environment`: it holds the
  variables' values. It is read while the
  rail's panel or the page shows Docker: when one comes up, when the
  checkout changes and its files did, and when a `.yaml`, `.yml` or `.env`
  at the checkout's top changes (FSEvents, filtered to the top folder and
  stamped by size and mtime). An isolated run asks only a scenario's stub.
  When Compose can't read it, its own words are shown, warnings left out,
  and the services read last are kept. An answer with no service (each
  under a profile that isn't on) is no project: its Up could only fail.
  The project is stopped, its services "Not created"; Up (`u`) is `docker
  compose up -d` in a tab in the checkout. It names no project: Compose
  takes the name from the files as they are then, so a name read earlier
  never pins it. Once one of its containers exists, the project from
  labels takes its place: one of its name, or one made from its compose
  file under another (`-p`, the shell's `COMPOSE_PROJECT_NAME`), since its
  Up would make the same services again, their ports taken
  (`ComposeProjects.replaces`). On the page, one of that name from another
  folder does too, and Up from here asks first: Compose would make that
  stack again from this checkout's files (with Docker Compose 2.24.4 or
  later, the question offers a name of its own — below). A checkout with
  ports of its own is read with its override, under its name, so its plan
  is the stack Overterm's Up makes; read again when an override comes or
  goes (`readAgain`). Show Resolved Config is `docker
  compose config` as YAML, in the editor: a copy, removed when its tab
  closes. A copy is a file, so env files' contents aren't asked for, and
  what Compose filled in from the variables is masked first
  (`ComposeConfig.masked`): secret-looking values in `environment` and a
  build's `args`, a URL's password, and `.env`'s secrets wherever they
  landed.
- **The page** (`DockerPageModel` per window, `DockerPageView`): sections
  and the engine on the left, the list in the middle, the selected
  container's detail (`ContainerDetailView`, `ContainerSession`) at the
  right — the list keeps its place in the view tree whether or not the
  detail is beside it, or SwiftUI makes its table again and the keyboard
  and the scroll position go with it. The filter is `DockerFilter`
  (`status:running project:api image:postgres port:5432 is:test`, `-`
  negates).
- **One filter language** (CON-U5). Every page's filter is a
  `ResourceFilter` over its own keys, and what they share reads alike:
  `-word` negates, `a|b` inside a value is either (`Term.alternatives`,
  `matchesAny(by:)` — Activity's htop-style `|`, now Docker's, the
  Kubernetes lists', GitOps' — beside its commas — and the Terraform plan's
  `type:`/`module:`/`provider:`), `status:` the lifecycle (`state:` too),
  `is:` the flags, `name:`/`n:` the name. No old name was taken away, so
  short ones still differ: Docker's `s:` is the service, Kubernetes' the
  status; Docker's `is:` still reads a status, Kubernetes' reads
  `is:failing` and any other word as a status. Each key's help is its
  `ResourceFilterKey.help` (`ResourceFilterWord`: the name, its other
  names from `names`, what it takes — `FilterWordsTests` holds every name
  to it), shown as the `?` sheet's "Filter words (/)" group
  (`KeySheet.filterWords`; Kubernetes' follows the GitOps section) and the
  field's tooltip (`ResourceFilterWord.tooltip`). Units (`mem:>1g`) stay
  Activity's.
- **The containers list** is a `ResourceTable` (shared in `ResourcePage/`;
  `DockerTableRow`, the rows): an AppKit table whose rows are the page's
  SwiftUI rows, a view only while on screen and reused as they scroll (as
  a SwiftUI `List`, 160 containers took 39 ms a scroll step). A cell is
  reused only for a row of its kind in its column (`reuseKind`: a
  project's, a container's, a planned service's), never another SwiftUI
  view under the `AnyView`; a container's port pills in the list are
  tapped labels (`DockerPortPill(inList:)`, accessibility buttons), not
  `Button`s, identified by place — the detail's stay `Button`s, reached
  with Tab and Full Keyboard Access — as
  `Button`s identified by port, every reused row made its pills again
  (`dockerPerf`: 18.5 ms a step, now ~9). A press goes
  to the row's view whole — a project's chevron is its button — and
  selects the row on release (⌘ adds or takes away, ⇧ extends); the
  right-click menu is the clicked rows' verbs. Docker's has one column
  under its own SwiftUI header (CPU and memory sort there); given several
  `ResourceColumn`s the table draws their header and sets a
  `ResourceSort`, a group's row laid across them — Kubernetes' lists, with
  the server's columns.
- **What VoiceOver hears of a row** (A11Y-G3): the page hands the table a
  label for each row (`accessibilityLabel`, either initialiser), set on the
  row's view as it comes on screen and whenever it is shown again, always
  through `ResourceRowLabel.masked` (`Secrets.scrubCredentials`, then a
  URL's password) — the table masks, so a page can't forget to. Docker's
  is `DockerTableRow.accessibilityLabel` (pure): a container's name as the
  row titles it, "container", the status dot's word, Docker's status (its
  age), the image, the project; a project's state and how much of it runs;
  a test run's; a planned service's. Kubernetes' is `KubeRowLabel` (pure):
  a row's name, the kind listed, its namespace, its status — "failing:"
  and the reason where `KubePodSummary` finds one, else Status, else a
  Deployment's hint —, Ready as "1 of 3 ready", restarts, the age the page
  counts; a GitOps row's name, kind said whole, state, where it deploys
  and why. Activity's rows give their own (`ActivityListRow.accessibilityLabel`).
- **The page kit** (`ResourcePage/`, CON-N3): what Docker's, Kubernetes'
  and Activity's pages build alike lives once. A list with its detail is a
  `ResourceDetailSplit` (the list first in it, always, so it keeps its place
  in the view tree) and the detail a `ResourceDetailPane` — the hairline
  and one width rule, `ResourceDetailWidth` (45% of the room (at most 560 pt unasked) between
  320 and 640 pt, the list keeping 320), on every section of the three
  pages and Helm's. What a page shows instead of its list is a
  `ResourceStateView` (the page's symbol, title, own sentence, buttons —
  Docker's empty and down states, Kubernetes' failed and empty ones), a
  line over it a `ResourceBanner` (a failure's with Copy beside the page's
  own Dismiss or Try Again; a success's), and a wait worth naming a
  `ResourceLoadingView` (Docker's "Connecting to Docker…"); a short wait
  keeps its bare spinner. The `docker`, `kubernetes` and `activity`
  scenarios check the pane (`resource.detail`) and Docker's banner.
  The pane's edge is a 7 pt band over the hairline (CON-U6, A11Y-U6):
  dragged, the detail follows it within the same limits on every page
  (`ResourceDetailWidth.dragged`); let go, the width is kept for that
  page — `ResourceDetailSplit(page:)` names it, `docker`, `kubernetes`
  (Helm's too) or `activity` — in `ResourceDetailWidths`, under
  `AppEnvironment.defaults` so an isolated run keeps its own; a
  double-click forgets it and the page's share comes back. VoiceOver
  hears the edge as "Detail width" and adjusts it 40 pt a step.
  Activity's header now spans the page, the detail beside the list
  under it.
  Copy Rows and Export List (CON-G2) are the table's too: a page hands
  its `ResourceTable` a `ResourceListExport` (`export`), and the rows'
  menu ends with Copy Row(s) as TSV, Copy Row(s) as CSV and Export List
  as CSV… — the right-clicked rows, else every shown one; the whole list
  to a file. What they copy is a `ResourceListText`, pure: the shown
  columns' titles, then each shown row's cells as drawn, every cell inert
  (`ListExport`). Kubernetes' is its columns (`listText`, `cellText`);
  Docker's containers list a row's own columns (`DockerPageModel.cells`:
  name, project, image, state, status, ports, CPU, memory — never its
  command, environment or labels); Activity's the cells `ActivityCells`
  draws (`ActivityListExport`: the command only ever as masked when it
  was read — no row holds the raw argv —, the 15-minute strip left out,
  a checkout's or tab's own row no line). File ▸ Export List as CSV…
  (`exportShownList`, its id still `kubernetes.exportCSV` so a key bound
  to it stays) is the page on screen's; every page writes through
  `TerminalWindowController.saveListFile` — a save panel, or an isolated
  run's own `Exports` folder, where the `docker`, `kubernetes` and
  `activity` scenarios read it.
  `:` is every list page's command bar (CON-G4). Kubernetes keeps its
  own, k9s's (`KubeCommandBar`: kinds, namespaces, contexts); Docker and
  Activity, whose sections are their kinds, share `ResourceCommandBar`
  (pure) and `ResourceCommandBarView` (the palette's field, as
  Kubernetes' bar looks): a section by its name — the singular too
  (`:image`), Activity's Left Behind `left` — then the page's own filter
  words, handed over as typed: `:containers status:running`,
  `:listening port:3000`, `:/web` the section shown. Tab completes the
  section, ↩ on a word that isn't whole completes it first, a word that
  names nothing leaves the bar open saying so; Esc gives the list the
  keyboard back. Docker offers Apple Containers only where its tool is
  (`commandSections`). The `docker` and `activity` scenarios check it.
- **Verbs** (`ResourceVerb`, shared in `ResourcePage/`;
  `DockerPageModel+Verbs`): what can be done to a container, a project,
  an image, a volume, a network, a build or a model is one list, drawn twice — as the buttons under its detail's title
  (`ResourceActionBar`: the used ones labelled, the rest behind ⋯, removal
  last as a red bin) and as its right-click menu (`ResourceVerbMenu`;
  `ResourceVerbMenuArea` where the verbs are dear to make: an AppKit menu
  over a SwiftUI view, made only as it opens) — so
  nothing is only in the menu and the two never disagree. A verb that
  can't be done now (a mounted volume's removal, the shell of a stopped
  container) is greyed with the reason in its help. Too narrow for the
  words, the bar keeps them on its first two buttons, then on none
  (`ViewThatFits`; the right-hand pane). The panel's menus and pane use
  the page's verbs acting through the panel (`DockerPanelModel.verbs`),
  whose errors are its own. A network's detail puts a container on it and
  takes one off (`/networks/{id}/connect`, `…/disconnect`): the engine
  sends no event a list reads for that (it sends one at every start), so
  both lists are read again after it.
- **A container's detail**: Overview (ports, command, health, mounts,
  networks, env with secrets masked), Logs, Inspect, Stats. A session
  (`ContainerSession`) reads logs only while Logs shows and stats only
  while Stats does — nothing while the page is hidden. The log is the last
  500 lines, then followed; Docker ends a followed log when the container
  stops, and the session follows it again on the container's own `start`
  event (a list read after a quick restart can look as before), from the
  last line's second, dropping what it already has (timestamps compared
  padded to nine digits: Docker trims a fraction's zeros). Lines go into an
  NSTextView (`LogTextView`), only the new ones drawn; 5000 kept.
  Inspect is the engine's JSON with the env's secret values taken out.
- **CPU and memory in the list** (`DockerUsageMonitor`, one for the app;
  `DockerUsageReadings`, pure): each running or paused container's use,
  a compose project's added up, sorted by either at a click on its
  column — read only while a page's Containers section is on screen, and
  stopped when the last such page goes (another section, the page hidden,
  the window closed: `DockerPageModel.close`, or the window under another
  app's, minimized or hidden: its occlusion, `windowVisible`; an isolated
  run's window, often under the user's own, counts as shown). Every 3 s
  each container is read once, four at a time, with
  `/containers/{id}/stats?stream=false&one-shot=true` (API 1.41): it
  answers at once but carries no `precpu_stats`, so the CPU is the read
  set against the one before it, over the seconds between; `stream=false`
  alone has the engine wait for two of its own samples, a second or two a
  call. A container read for the first time is read again a second later,
  so its columns fill quickly. A read has 5 s: one that hangs (moby's
  stats have, for a container whose shim stopped answering) is cancelled,
  which closes its connection, and the round ends — else nothing is read
  again and every cell keeps its last number. A failed read keeps what it
  showed one round, then a dash, never an old number as if current; it
  doesn't hurry the next round as a first read does. `docker stats
  --no-stream` was the other way, and lost: a process every interval, the
  same calls without one-shot (all at once, each waiting), numbers
  printed for people (`2.352MiB / 982.5MiB`) and read back, and over
  `ssh://` an ssh a call.
  A page takes the values only while it wants them (`DockerPageModel.usage`):
  a hidden page in another window draws nothing again for them. The
  detail's Stats tab keeps its own stream, a sample a second.
- **Images, volumes, networks** (the page's sections 2–4,
  `DockerResourceViews`): read only while their section shows
  (`DockerModel.want`) and then kept current by their own events (the
  event filter takes images, volumes and networks too, but not a volume's
  mount or a network's connect at every start). Volumes come from
  `/system/df`, the only place that says each one's size and users. An
  image pulls with its layers' progress summed (`DockerPull`); one a
  registry won't give without credentials says to pull it in a terminal
  tab, where the credential helper signs in — Overterm never handles a
  registry password. Typing in the pull field asks Docker Hub through
  the engine's own `/images/search` (as `docker search` does) and suggests
  images with their stars and the official mark. Tag, remove (asked first; never what a running
  container uses), a shell on a volume in a tab (a throwaway container);
  its files in the detail's Files tab. Overterm's own helpers are never
  listed: one mounting a volume would make it look in use.
- **Emulation** (`DockerPlatform`, `DockerEmulation`, pure): an image built
  for another architecture than the engine's — amd64 on Apple silicon —
  runs translated (Rosetta or QEMU), often several times slower. The
  engine's architecture is `/info`'s (`uname -m`: `aarch64`, `x86_64`),
  read once a connection; an image's is its inspect data's `Architecture`
  and `Variant`. `/images/json` doesn't say it. It is read only for what
  is on screen: the badge (`DockerEmulationBadge`) on a container's row,
  an image's row and a detail asks as it appears, eight images at a time,
  once an id (`DockerModel.platforms`). The page's overlay is hidden, not
  removed, and the sidebar's panel stays while it is collapsed, so their
  views live on: each host says whether it is on screen
  (`\.dockerShown`), and a badge off screen asks nothing.
- **What a container runs** is not what its image says now. In the
  containerd image store (Docker Desktop's default) an id is the image's
  index, a pull can add the engine's own platform to it, and inspect then
  describes that one — while the container made before still runs amd64.
  From API 1.48 a container says its own (`ImageManifestDescriptor` in
  `/containers/json` and inspect): the list and inspect are asked at 1.48
  when the engine speaks it, every other call at 1.47. Before that, a
  container is kept to what its image said when first read for it
  (`containerPlatforms`) — read since the last image event, never after
  one, which may have changed the index. After an image event an image's
  row asks again (`platformEpoch`); a container's, once known, never does.
  An agent asking waits for the read, a view's on its way too.
- **Running it natively**: a container marked says `amd64` on its row; its
  detail says why, and its verb runs it natively in a terminal tab. A
  service its compose files build (`ComposeFacts.built`, from `docker
  compose config`) is built again with DOCKER_DEFAULT_PLATFORM and never
  pulled: `image:` may name what `build:` makes, and a pull would put a
  registry's image in place of the checkout's. Its image's name can't
  tell: a tag moves on. Any other service's image is pulled for the
  engine's platform, then the service recreated alone (Compose applies
  DOCKER_DEFAULT_PLATFORM only to the services it builds). The verb waits
  for the files' answer; files that can't be read get `--build` and no
  pull. A lone container's image is only pulled: making it again is Run
  Another Like It's. An image's own verb pulls its variant through the
  engine (`/images/create?platform=`), and one with no such variant says
  so.
- **Builds** (section 5; `DockerBuildRecord`/`DockerBuildDetail` and
  `DockerBuildProgress`, pure; `DockerBuildSession`): what `docker buildx
  history` keeps — Docker Desktop's Builds view reads the same records —
  through the CLI. The list is read every 3 s while the section shows and
  its window can be seen (10 s over ssh, where each read is a
  connection). So a build started anywhere — a tab, an agent, compose —
  is there while it runs, and selected when nothing is, once.
  A build's steps are BuildKit's own account: `buildx history logs
  --progress rawjson <ref>` replays a finished record's stored progress
  and follows a running one to its end. BuildKit answers from the record
  once it is written and from the running job before, replayed from its
  start either way. The JSON is on stderr, a SolveStatus a line, read by
  `DockerCLI.lines` (no thread blocked) and decoded off the main thread.
  It is folded as the plain printer folds it: a step numbered when it
  first starts; its time its intervals merged; cached, failed or
  canceled as BuildKit says; its output in lines (a half line waits for
  the rest, colour and `\r` redraws out, 2 MB a step); Dockerfile
  warnings with their line. The detail redraws at most five times a
  second and reads only while it shows; hidden, the follow's process is
  terminated, and shown again it reads from the start.
  Overterm never starts a build to watch it: compose has no rawjson (its
  `--progress json` is its own), and BuildKit records every build anyway.
  Build args are masked as env is, and a secret one's value is taken out
  of step names, output and Copy Log too — BuildKit expands an ARG into a
  RUN step's name. So nothing of the steps is drawn or copied until
  `buildx history inspect` has said the build args (`secretsKnown`); it is
  asked again until it answers. buildx 0.20 has no `inspect --format`,
  and its plain table is read instead (`parsePlain`). BuildKit ends the
  stream before it writes the record's end, so the inspect is asked again
  after the end until it says how the build ended, and once more when the
  list says the record is over. Whether a build runs is the record's say
  (the list) or the inspect's, never a guess. A follow that breaks off
  keeps the steps it read and says why over them; a step still open then
  is drawn as not known, not running. A list read that fails stands in
  for the list and the detail, and the follow stops with them; Read Again
  brings both back, and the poll. The steps are a table, but not the
  list: the page's keys act only on its first table, and ⌫ asks before a
  record goes. Follow Logs in a Tab (`t`) is the plain alternative. A
  scenario points `DockerCLI.override` at a stub `docker`; a test process
  or an isolated run reads builds from nothing else (`buildsCLI`).
- **Image updates** (`DockerImageUpdates`; `DockerImageReference`, pure):
  Check for Updates — the Images header, an image's menu, a project's, `C`
  — asks each tag's registry what the tag names now. It goes through
  `docker buildx imagetools inspect <ref>`, so the CLI's own credential
  helpers sign in and Overterm never sees a password. The answer is
  compared with the tag's repo digest (`RepoDigests`), an index's children
  too, for an image pulled by its platform's digest. It reads the default
  output, not `--format`: a template makes buildx fetch every platform's
  config. It runs only when asked, since every answer is a GET of the
  registry's manifest, which Docker Hub counts as a pull; four at a time,
  a tag once however many names it has. A registry that doesn't answer
  isn't asked about its other tags: behind a firewall each would wait out
  its 30 s. Stop ends the check, and what it asked stays. In the classic
  store a tag with no repo digest for its own name was built or tagged
  here, and isn't asked. The containerd store records one for every named
  image, a build's too (its own ID; `/info` says which store), so there it
  proves nothing. Such a tag is asked, and "no such image", or a 401 to a
  question asked without credentials, makes it "not in its registry"
  rather than a failure. Another image in the registry is an update only
  once an answer has named the one here, or a project's files pull it (an
  `image:` they don't build); else it "differs", and nothing pulls over
  it. A service its project's files build is never asked, from the project
  or the Images section: a project's check reads its files first, and a
  plan's say it themselves. Answers are kept in memory with their time,
  for the app's run. The local side is read again when an image changes
  (an image event, once something has been checked, unless the Images
  section reads them anyway), so a pull — the page's, or `compose pull` in
  a tab — makes an update current with no second question. The header
  counts what wasn't asked: "Up to date" only when every image there was
  to ask is current. Pull Updates pulls Docker Hub's through the engine,
  with its progress. The engine pulls without credentials, so another
  registry's goes to a terminal tab (`docker pull`), where the CLI signs
  in as it did for the check; a project's runs `docker compose pull
  <services>` in a tab. Each project's services' images are kept as the
  engine lists its projects, for the services they have now: once a tag
  moves, the engine lists a container by its image's ID (moby's
  `refreshImage`, which the fake imitates when `refreshesImages` is on).
  Its detail says "Up recreates web" when a container runs another image
  than its tag names now. No buildx stops the check with how to get it.
  Agents read the last answers (`docker_image_updates`) and never ask a
  registry. A scenario's stub `docker` answers as buildx would, and the
  fake engine's `setRegistryDigest` makes a pull bring a new image.
- **Models** (section 6, `ModelRunner`, pure but for `read`): Docker
  Model Runner's models — pulled, loaded, on disk — read from the
  runner's own API and never `docker model`: on Docker Engine (OrbStack,
  Colima) every one of its commands, `list` and `status` too, installs a
  runner first — pulls its image, makes a container and a volume.
  Docker Desktop's runner answers over the engine's socket under
  `/exp/vDD4.40` (503 while it is off); an engine's is a
  `docker/model-runner` container already there, at its published port;
  a remote engine's isn't read. Enabling, installing, a pull and a chat
  (`n`, `docker model run`) go to a terminal tab; a removal is asked
  first and is the runner's `DELETE /models/…`. The header copies the
  OpenAI-compatible base URL for a container and, for a runner
  container, for this Mac; agents get the same in `docker_models`.
- **Apple Containers** (section 7, `AppleContainers` and
  `AppleContainerCommands`, pure; `AppleContainerModel`, one for the app;
  `DockerPageModel+Apple`, `AppleContainersView`): Apple's `container`
  (github.com/apple/container, 1.7.1, Apple silicon, macOS 26) — Linux
  containers in light VMs, beside whatever engine the page reaches, and
  shown whether Docker answers or not. It speaks no Engine API: its
  service is XPC, so it is read through its CLI's `--format json` —
  `system status` (exit 1, still JSON, while its service is stopped),
  `list --all`, `image list`, `volume list` — read field by field from
  untyped JSON, a missing field or another type left out, never fatal:
  before 1.7 a container's `status` was a word with its networks beside
  it, and both shapes are read. The env's secret-looking values and the
  command's are masked as they are read. The tool is looked for only where
  its installer puts it and Homebrew's (`AppleContainerCLI.installed`),
  never a `container` on the PATH; the section is listed only while it is
  there, looked for again each time the page shows. It sends no events, so
  what shows is read every 3 s while the section is on screen (`want`,
  counted like `DockerModel.want`; images only on their tab — the tool
  resolves each one's manifests), after each thing done, and never while
  nobody looks. Start, Stop, Kill and the removals are the CLI's (a
  removal asked first; an image a container is made from, or a volume one
  mounts, greyed with who); a shell, a run, a pull, its log followed and
  the service's start and stop go to a terminal tab, typed with the
  tool's full path. A container's Logs tab is `container logs --follow -n
  500` through `DockerCLI.lines`: its lines carry no timestamps, so it is
  read afresh — never resumed from a time — when the tab shows again or
  the container starts again. A volume's `sizeInBytes` is its sparse disk
  image's limit, said "up to". Compose, builds, stats, events and agents'
  tools are Docker's alone. A guarded run (isolated, a unit test) reaches
  only `OVERTERM_APPLE_CONTAINER`'s stand-in or
  `AppleContainerCLI.override`; `OVERTERM_APPLE_CONTAINER_TESTS=1` reads
  the real tool, nothing made or removed.
- **Vulnerabilities** (`DockerScout`, pure; `DockerScoutScans`;
  `DockerScoutView`): an image's detail has two tabs, Overview and
  Vulnerabilities. A scan is `docker scout cves --format sarif
  local://<name>` through `DockerCLI`, and it runs only when Scan is
  pressed (or the image's Scan for Vulnerabilities): Scout sends the
  image's packages to Docker's service, signed in as the user. `v` and
  the tab itself run nothing, and Scan is no default button: Return is
  the page's ↩, pressed out of habit. `local://` scans the engine's own copy and
  never asks a registry; `--platform` is the image's own, when its
  inspect says one. A scan may take ten minutes at most. The last line
  Scout writes on stderr is its progress (`Git.run` hands stderr over as
  it comes, while stdout is kept whole), and Cancel stops the process.
  SARIF, because its rules carry the fixed version, the affected range,
  the package URLs, the severity, a score and the advisory's link;
  GitLab's format gives the fix only as prose, and `cves` has no json.
  One rule covers every package a CVE is in, but its properties describe
  only the first package, so each result's message wins
  (CVE-2023-44487 is fixed in nghttp2 but not in nginx). Older Scouts
  write no package URLs (`name version`), and text after the JSON is
  tolerated (scout-cli#78). Every field is read on its own, and a wrong
  type is ignored, never fatal. `security-severity` is the advisory's CVSS
  where it has one, but Scout puts 3.1 where there is none: the page calls
  it Scout's score, never CVSS, and hides it for Unspecified. Scans are
  kept in memory for the app, by image ID: a rebuilt image starts
  unscanned, two windows show the same scan, and the Images list's row
  says `1C 2H 5M`. Signed out is said so, with `docker login` in a tab;
  a missing plugin, an image the engine doesn't have and the timeout are
  said in words too, and anything else is Scout's own last lines, with
  Run in a Tab. An isolated run or a test process never runs the real
  Scout (`DockerScout.mayRunReal`); a scenario's stub runs through
  `DockerCLI.override`. Quitting cancels every scan. The three "in a
  Tab" verbs stay in the image's Docker Scout menu (`quickview`, `cves`,
  `recommendations`), when the plugin is there (`DockerCLI.hasPlugin`).
- **MCP Toolkit** (`DockerMCPToolkit`, pure but for `read`): whether
  Claude Code, Codex, opencode and Gemini CLI (the Toolkit's
  `claude-code`, `codex`, `opencode`, `gemini`) reach Docker's MCP gateway — `docker mcp client
  ls --global --json`, which reads their config files and nothing else,
  each time the page shows (an isolated run asks only a scenario's stub).
  Connect and Disconnect are `docker mcp client connect|disconnect
  --global <agent>` in a terminal tab: they rewrite that agent's config,
  so the user sees them do it. Without Docker Desktop's plugin the block
  isn't there.
- **Export and import**: a container's filesystem (`/export`, `docker
  export`) and an image (`/images/…/get`, `docker save`) stream to a file
  as they come. A volume goes through a helper: a container created with
  the volume at `/volume` and never started — the archive endpoint mounts
  it anyway (the live test checks that against the real engine) — so any
  image on the Mac will do and nothing runs; it is named
  `overterm-helper-…`, labelled, recorded in `DockerHelpers` and removed
  before the call returns — one left by a quit mid-export is removed at
  quit too. Export reads `/volume`, import makes the volume and writes the
  tar back at `/`, a clone is both.
- **Clean Up** (`c`, `DockerPrunePlan`, pure): what the engine's prunes
  would remove, listed before anything goes — the prunes say what they
  removed only afterwards. It follows their rules: stopped containers
  first, so an image or a network only they kept counts as unused; images
  untagged only unless asked; volumes only when asked, anonymous ones only
  unless named ones are asked for; a network stays while any container,
  stopped too, is on it (`/containers/json`'s `NetworkSettings`, since a
  network's own record lists only running members).
- **Ports in the panes** (`ComposeProjects.ports`, `Tab.containerPorts`):
  Docker's own process (`com.docker.backend`) holds a container's
  published ports, so the census's socket walk never finds them under a
  tab. What the compose projects of a tab's checkout publish is shown
  beside its own ports, with a shippingbox, reached where it is published;
  Stop goes through the engine, Docker shows it on the page.
  Kept apart from `ports`: a stack running doesn't make the shell a server.
  Tab Info lists them too, and the API client's discovery asks them for
  an OpenAPI document as it asks the tab's own ports.
- **Files of the Mac in the editor**: a project's compose file (its
  `config_files` label), what Compose makes of it — `docker compose
  config`, variables filled in and overrides merged, written to a copy
  under Overterm's folder — and the engine's own settings
  (`DockerRuntime.configFile`: Docker Desktop's `daemon.json`, which is
  its Settings ▸ Docker Engine; OrbStack's `docker.json`; Colima's
  profile), applied when the engine restarts.
- **Run** (`n`, `DockerRunSpec`, pure; `DockerRunSheet`): an image in a
  new container — name, ports, env, volumes, command, restart policy,
  in the background or in the tab — the `docker run` written out as it is
  filled in, run in a terminal tab where it pulls and starts. Copy as
  `docker run` and Run Another Like It read a container's own settings
  back: its env less what its image sets (the image's inspect data), its
  published ports, mounts (`:ro` kept), restart policy, network, and its
  command when it isn't the image's.
- **A container's settings** (`,`, `DockerContainerSettings`, pure;
  `DockerSettingsSheet`): its memory limit, CPUs and restart policy, read
  from inspect and changed in place with `POST /containers/{id}/update`,
  running or stopped — what `docker update` does, written out in the sheet
  as it is edited. The engine reads every zero as "unchanged", so a limit
  can be changed but never taken away; the sheet says so rather than send
  an empty one. A new memory limit always goes with its swap: the engine
  refuses a limit above the swap it has when none is given, and a
  container with no limit has a swap of 0 — so the swap keeps what it was
  (none, unlimited, the same on top), or is twice the limit, as
  `docker run -m` makes it. A container made with `--cpu-quota` (Compose's
  `cpu_quota`) is changed by its quota: the engine won't put NanoCpus over
  one. What the engine would refuse — under 6m, more CPUs than it has, a
  restart policy for a `--rm` container — is said before it is sent; a
  number of CPUs is held inside an Int before it is converted, since a
  byte count pasted there would trap as nano-CPUs. The `,` key goes
  through the verb, so a container Docker is removing has none. A
  running container's memory in use is one sample (`one-shot`), read when
  the sheet opens. The detail reads itself again at the `update` event, so
  a change from the CLI shows too. A compose service's container keeps
  these until Compose makes it again from its file, and the sheet says to
  write them there.
- **Rename and Save as Image** (`DockerCommit`, pure): Rename is
  `/containers/{id}/rename`; a name Docker would refuse, or one that is
  taken, is asked again with the reason. Compose finds its containers by
  their labels, so a service's container renamed still runs as the
  service, but the next up that makes it again gives it its old name back:
  that is asked about first. Save as Image is `/commit` — the running
  container paused while it is copied, its volumes not in it. Its env and
  labels can only be overridden there, not removed, so the image gets
  `ENV KEY=""` for each value that looks like a secret (by its name, or a
  URL's password) and that its own image didn't set, and `LABEL key=""`
  for Compose's and Testcontainers' labels: kept, a container run from the
  image would be counted as one of the service's replicas by the next
  `compose up`, or reaped by Ryuk. An emptied label reads as none
  (`composeProject` is nil for `""`), so such a container is no service of
  a project called "". The classic image store also writes the committed
  container's own config into the image (`container_config`, the secrets
  in it), and `docker save` and `docker push` carry it; no parameter
  changes that. There (`EngineInfo.containerdStore` is false, or unknown)
  the commit is made twice (`commitAnew`): untagged with the changes, then
  from a container of that one, never started and removed after — whose
  own config is the changed one. The first image stays as the second's
  parent, which the engine lists no more than a layer. The containerd
  store keeps nothing of the container, and one commit does. What a
  commit can't change is said instead: a password in the command or the
  health check (Compose puts `.env`'s values there) stays in the image,
  and the question says so before, the note after. The inspect is read
  before the question for that. Both verbs bring the page up first from
  the panel's menu and the right-hand pane, where their progress and
  failures are shown.
- **New Task's stack**: with Docker on and a compose file at the
  repository's top (`ComposeProjects.composeFile`), New Task offers to
  start the new worktree's own stack — through the same Up as everywhere,
  which looks at its ports and its name first (below).
- **Port conflicts** (`PortConflicts`, pure; `ContainerSession.conflict`):
  worktrees of one repository run the same compose file, and its fixed
  host ports (`5432:5432`) leave the second stack's container `created`,
  Docker saying only "port is already allocated" (or, for a process,
  "address already in use"). The detail says who holds the port — another
  container (its project and folder, usually another worktree's), a
  process in one of the windows' tabs (a one-off census of every pane,
  `ListeningPorts.tab(holding:)`: a tab never visited, a hidden window's,
  a server started since the last tick), or one outside them (the
  census's socket walk, `ListeningPorts.holder`: any process of the
  user's) — and
  offers the way out: stop that one and start this one, or show the tab.
  A compose container's detail also offers Up on Free Ports for its stack.
- **A worktree's stack on its own ports** (`ComposePorts`, pure;
  `ComposePortStore`; `DockerPageModel+Ports`): worktrees of one repository
  run one compose file, so their stacks want the same host ports — and,
  with a `name:` in the file or `COMPOSE_PROJECT_NAME` in `.env`, the same
  project, which an Up would take over. Before any Up of a checkout's stack
  (the project's `u`, its row's play button, the panel's, View ▸ Compose
  Up, the palette's, New Task's, a rebuild, Up With Profiles…) Overterm
  asks Compose what it would publish: `docker compose -f … --profile '*'
  config --no-env-resolution --format json` — variables filled in, the
  overrides merged, ranges spread, no env file read. The files are the
  checkout's as Compose finds them (`ComposeProjects.composeFiles`):
  `COMPOSE_FILE` in `.env`, else `compose.yaml` and its
  `compose.override.yaml`. Given `-f`, Compose discovers nothing itself.
  Each port is looked for among the other stacks' containers (their own
  containers' ports are theirs: Docker binds them), then on this Mac: a
  bind with SO_REUSEADDR on 0.0.0.0, 127.0.0.1, :: and ::1, then on each
  of this Mac's own addresses (a listener bound to one LAN, VPN or
  link-local address alone is met only binding that one) —
  `ListeningPorts.isBound` — meets what Docker's own bind would, TIME_WAIT
  aside, and never listens, so no firewall asks. It is a probe at a
  decision, never a watch: it binds the very port, and a bind during a
  supervisor's rebind fails the restart (a port is watched with the
  census's socket walk, `ListeningPorts.holder`); the census names the
  holder for the question (`ListeningPorts.holder`, a one-off census). A remote engine's are its containers only. A taken port of
  a service that starts, or a name another checkout's stack has, asks
  first: Up on Free Ports, Up as Written, Cancel. Free Ports writes an
  override into Overterm's folder (`Compose/Ports`, never the repository),
  passed with `-f` after the checkout's files. It holds the moved services'
  ports under `!override`, because an override's `ports` are added to the
  file's and the taken one would stay (Compose 2.24.4 and later; an older
  one goes up as written), and a project name of its own when the files'
  is another checkout's (the worktree's folder, `shop-wt-feat-x`). A
  moved port goes 10 000 up while that stays below the system's ephemeral
  range (8080 → 18080), else to the next free one; no two overrides give
  out the same port, and an answer given long after the question looks at
  the ports again before it writes anything (another window may have given
  one out meanwhile). A project run from the checkout's folder is its
  stack only when it was made from these files, or takes the plan's
  place: a test stack started there from others (`-f compose.test.yaml
  -p shop-test`) is another stack, whose ports are taken. A compose file
  is passed as named, its folder a real path (`composePath`): Compose
  resolves no link, so a linked `compose.yaml` keeps the checkout as its
  project folder. The override is remembered per Compose folder (a plan
  finds it by that folder too, which `COMPOSE_FILE` can put in a
  subfolder) and written again from the files before each Up, which asks
  nothing more; a moved port stays where it was put while it is free, so
  its URL doesn't change, and one taken since moves again or goes back to
  the file's (the page says so). With nothing left to move and the files'
  name its own, it is forgotten rather than kept empty. When the files
  change, it is written again before whatever reads them next — Pull,
  Watch, Run, the plan's read, Compose's facts, Show Resolved Config, an
  agent's up (`ComposePortStore.refresh`, by the files' sizes and dates):
  Compose refuses an override naming a service the files no longer have,
  and `!override` would pin a service's old ports. That reads the base
  files and keeps each move whose port they still ask for; only an Up
  moves ports. Every compose command that reads files is made by
  `ComposePortStore.command`, which leaves out a forgotten override that
  the containers' `config_files` label still names; Down, Stop and Restart
  go by name. The project's detail, the pane headers' pills
  (`:8080→18080`) and `docker_projects` say what moved, and an agent's
  `docker_compose up` uses the override. ⋯ ▸ Back to the File's Ports
  forgets it; `U` moves ports without asking. Settings ▸ Docker ▸ Compose
  turns the check off. A Compose that doesn't say its version, or one too
  old, leaves a kept override as it was — its name, its ports — rather
  than let the files' name take another checkout's stack over, and says
  so. Up on Free Ports where the files aren't on this Mac (a remote
  engine's project) moves nothing and says why; its verb and a conflict's
  button are greyed with the reason. What an Up says shows on the page,
  and in an alert when the page isn't on screen (an Up from the panel,
  the right slot, a menu or New Task). An Up with nothing to look at (no
  files on this Mac, the check off) is typed at once; the rest about
  0.3 s later, the project's row busy meanwhile. Unit tests never look
  (`mayCheckPorts`) unless one asks with a stub `docker` of its own.
- **A project's detail** (`ProjectDetailView`, `ProjectSession`): a
  compose project's row selected shows its verbs, its services, and their
  logs merged by time — `docker compose logs -f`, in the app. Logs go
  through a feed (`LogFeed`: the lines, a revision when they must be
  drawn again) filled by one follower a container (`LogFollower` over a
  `DockerLogSource`: the tail, then the stream, again after a restart from
  where it stopped, nothing twice); a project's lines are merged in time
  order, at the end when they are the newest, else merged and drawn again.
  Each service's name has a colour of its own. The feed, the follower, the
  pane and the text view are shared (Logs, below). As a pod's (DOCK-U1),
  a container's and a project's log keep their options for the window —
  `DockerPageModel.logOptions` on the page, `DockerPanelModel.logOptions`
  in the right slot, handed in with Save As and ⌘F's bump as
  `DockerLogPaneParts` —, save through the page's `saveList` under
  `DockerLogSource.fileName`'s name, and scrolled to the top ask the
  engine for older lines: `logs` with `until` (the first line's time to
  the nanosecond, `DockerLogSource.until`; moby keeps that time's own
  lines, so `older(_:than:)` drops the ones shown) and a tail of 1,000,
  every service's merged by time for a project; fewer than asked is the
  log's start (`reachedStart`), and nothing more is asked. ⌘F is the
  page's `commandPress` while a log shows in its detail, and the slot's
  (`handleDockerSlotCommandKey`) while the right column has the keyboard.
- **Testcontainers** (`Testcontainers`, pure; `DockerPageModel+Testcontainers`):
  a test run's containers say so in their labels — `org.testcontainers=true`
  and the run's session, which Java and Go write as
  `org.testcontainers.sessionId` and Node, Python and .NET as
  `org.testcontainers.session-id`. Reading only one key would miss three
  libraries. Ryuk, the reaper (`testcontainers/ryuk`), carries no session
  where Java and Python start it, so its name says it instead
  (`testcontainers-ryuk-<session>`; Go's `reaper_<session>`). They are
  taken out before the compose projects are grouped (`DockerModel.reload`):
  Go's compose module labels a stack both ways, and a test's stack is not
  a checkout's — not its panel, its pane headers' ports, nor
  `docker_projects`. The list keeps them last, a block a run, newest first,
  folded the first time a run shows: `DockerPageModel.folding` seeds
  `collapsed` once a session, from the runs the model emits (a turn later,
  a new run would show unfolded for a frame). A filter doesn't unfold one;
  revealing one of its containers does. A run's row stands for its
  containers less Ryuk, so `s` and Stop All leave Ryuk to remove them when
  the run ends. Its age is `UsageFormat.age` in a `TimelineView` — once a
  minute, only while it shows. Remove All (⌫ on the row, asked first) does
  what Ryuk does at a run's end, in its order: the containers forced out
  with their anonymous volumes (`?force=1&v=1`), then the networks, the
  volumes and the images labelled with the session — each list read once,
  at the yes — and Ryuk last, only when everything else went. Ryuk prunes
  all four kinds once the run is over; killed before the rest goes, it
  would leave a built image or a named volume on the engine for good, and
  kept, it still removes what couldn't go. A 404, or Ryuk's own removal
  racing ours ("already in progress"), counts as gone. Containers kept for reuse carry no session and are a
  block of their own. `is:test` and `session:` filter them; in the rail's
  panel, "Running elsewhere" sums the runs up in one row; an agent's
  `docker_containers` says which run a container is for.
- **A project's services** (the Services tab, `DockerPageModel+Compose`):
  each service has its verbs on its header and in its right-click menu.
  Rebuild and Start (`up -d --build <service>`), Pull, Run a One-Off
  (`run --rm`) and its logs followed go to a terminal tab in the project's
  folder. Restart goes through the engine, on that service's containers, as
  the project's does. Show Its Logs narrows the merged log to that service
  (`LogFilter.source`); every service is still followed, so All
  services comes back at once. The feed keeps its last 5,000 lines and each
  service's last 1,000 before them (`LogFeed.trimmed`): a service that
  logs every request would otherwise push a quiet one's lines out, and the
  picker would show it blank. A service with nothing to show says so. The
  choice is kept on the `ProjectSession`,
  so another project starts with all of them, and the pane's "Follow in a
  Terminal Tab" follows the same one. `b` rebuilds the selected
  containers' services, or all of a project's row: one command a project,
  four at most. A one-off is no service's.
- **What the files say** (`ComposeFacts`): the labels don't say what a
  service watches or which profiles there are. So Compose is asked, with
  `docker compose -p … -f … config --format json` (the services `up`
  starts, read by `ComposeConfig`, and which of them have `develop.watch`)
  and `config --profiles`, both with `--no-env-resolution` where Compose
  knows it. Both read the files and never the engine. They are asked when
  something on screen draws a project's verbs (the page, the panel's menu,
  the palette), once a change of its files or its `.env` (their sizes and
  dates; a link's target's, since that is what is edited), and kept by the
  page. A failure that is the files' (Compose ran and said no) is kept the
  same way, so a fixed file is read again, and the Services tab says what
  Compose said in one dim line. One that isn't (no answer in 15 s, no
  `docker`, a `docker` that didn't start) is asked again: by a view after
  30 s, by a key or a menu item at once. A key or a menu item asks on demand. A view's body only starts
  a read: the answer is published later, never during the update. Nothing
  is asked for a project none of whose files are on this Mac (a remote
  engine's), nor in an isolated run without a stub `docker`. A project
  before it runs is its plan's: `ComposeConfig` already read its JSON.
  Watch (`w`, `compose watch` in a tab) is offered only when a service has
  `develop.watch`, because Compose refuses a project with none; it is
  typed plainly, with no profiles, so it watches exactly the services in
  that JSON. Up With Profiles… lists the profiles in a sheet, ticked as last
  time in this run (never on disk), and types `--profile a --profile b up
  -d`.
- **A container's files** (the detail's Files tab, `DockerFiles`, pure):
  a folder at a time, listed by a plain `sh` script run with `exec` —
  `archive` hands a folder over as its whole tree. `exec start` hijacks
  the connection and the output comes framed until it closes; the live
  test checks that against the real engine. An image without a shell
  can't be listed, but a file in it can be opened by its path. A file
  opens in the editor as a copy under Overterm's folder
  (`Containers/<name>/<path>`, `.` and `..` left out) and is written back
  through `archive` when the editor saves it — asked first when it
  changed in the container since it was opened (its stat's size and
  mtime), and kept with its mode and owner. Its Changes view is the engine's
  `/changes`: what was added, modified and deleted since it started, a
  file a click from the editor. Stats shows its processes (`top`, every
  other sample while the tab shows).
- **Files dragged in and out** (`DockerFileTransfers`, `DockerFileDrag`;
  a container's Files tab and a volume's): files and folders dropped from
  Finder, or picked with Copy Here…, go into the folder shown, or a folder
  row they are dropped on, as one plain ustar archive made as it is sent
  (`DockerTar.Plan`, `DockerTarWriter`). Its length is said first, so
  nothing is held in memory and a bar follows it. A file that changes size
  while it goes fails the copy: the length was said. The archive is sent
  with `noOverwriteDirNonDir`, as `docker cp` sends it: a file never
  replaces a folder, nor a folder a file. Names already there are asked
  about first: from the list when it is the folder shown and listed, else
  a stat each, at most 20 — while a folder is being listed, the list is
  another folder's, or this one's before the last copy (a folder's
  entries go as soon as another is opened, so no row names a file that
  isn't there). Files of the same name are replaced. A folder there is
  merged into without the dropped folder's own entry: the engine gives a
  folder it merges into the entry's owner and mode, so node's
  `/home/node/app` would become root's. The folder is looked at before
  anything is sent, so a path that isn't
  there or isn't a folder is said at once — and the engine, refusing
  partway (a read-only rootfs), may close before reading it all: the
  write's failure then waits for its answer, which is what is said.
  Links stay links, but one that points above the drop is left out: the
  engine refuses the whole archive for it. Owners are root's, as with
  `docker cp` without `-a`; `copyUIDGID` fails on engines before moby 29
  for a numeric `USER`. GNU's long names and links are used past ustar's
  name and prefix. A file over ustar's 8 GB is refused, with `docker cp`
  in a tab as the way. A stopped or distroless container still takes a
  drop: the archive endpoint needs no shell and nothing running.
  A row dragged out is a file promise. SwiftUI's drags can't promise a
  file, so the row's drag is AppKit's (`DockerFileDragSourceView`): it
  takes only a left press, opening the row on a click, so the menu, the
  pointer and the scroll wheel still reach SwiftUI. The list is a lazy
  stack in a scroll view, as a bucket's folders are, rather than a
  `List`, whose table has row drags of its own. Finder names the place,
  and the archive's GET is read into it as it comes, the next piece only
  once this one is written (`DockerTar.Reader`, `DockerTarExtractor`), a
  folder's tree kept inside it: `..`, absolute names and anything under a
  link it wrote are left out, a folder entry of a link's name replaces the
  link, and what is there is looked at without following one — a folder's
  mode set through a link would change the folder outside. Modes and
  times are kept, owners never, a folder's mode set last so one that
  can't be written still gets what is in it. Save to the Mac… streams the
  same way, folders too; over something the user said to replace, it is
  written beside it first and swapped in once whole, with its own mode
  and times (the swap keeps the old item's by default). The promise's
  delegate isn't the main actor's: AppKit asks it to write on its own
  queue. The copies are the app's (`DockerFileTransfers`), not a
  detail's: one outlives its container being deselected. Each is a row in
  its pane's strip, a container's matched by its id so a rename keeps it
  — a finished one goes after 3 s, a failed one keeps the engine's words
  until OK. A volume's go through a helper made for the copy and removed
  after (`DockerEngine.reaching`), so the tab's own helper coming and
  going can't take it away under one.
- **A volume's files** (the volume detail's Files tab, `VolumeFilesSession`,
  `DockerVolumeFiles` pure; the list is `DockerFolderList`, a container's
  too): its folders are listed as a container's are, by the same `sh`
  script through `exec`, so they need a container that runs. `archive` on
  a folder hands over its whole tree, written as it is walked in name
  order: a folder's entries are spread through its subfolders' until the
  end, so a database's volume would be gigabytes a click. The helper is a
  container of an image already here that has a shell (busybox, alpine,
  debian, ubuntu, the debug shell's image, what mounts the volume, then the
  rest by size; at most three tried, each checked with `sh -c true`). It
  has the volume at `/volume`, runs `exec sleep 1800` as root with no
  network, and is labelled `overterm.helper=1`. It is made when the tab
  first lists, and removed when the tab stops showing: another tab,
  another volume, the page hidden, the window closed. A helper gone under
  the tab (its sleep ended) is made again at the next listing. At quit,
  what is left is removed (`DockerHelpers`), before a remote engine's
  forward closes. After a crash, its sleep ends and AutoRemove takes it.
  A file opens, saves and downloads through a helper made for the call and
  never started, as export's is (`DockerEngine.reaching`): any image will
  do, and the editor's copy (`Volumes/<name>/<path>`) still saves after the
  tab has gone. A save keeps the file's owner: the engine gives what
  `archive` writes the tar's uid and gid, and a database won't read a
  config that root now owns. The copy saves only to the engine it was
  read from: a volume's name is on every engine, and the context may have
  changed since. With no image with a shell here, the tab offers to pull
  busybox, and only when asked; a failure of another kind (a volume that
  won't mount, a full disk) is said as the engine said it, since busybox
  would fail the same way.
- **Helpers** (`DockerHelpers`): a helper is made only for a volume the
  engine has (`GET /volumes/<name>`). Bound by its name, one would make
  the volume again, empty: a volume pruned or removed in a terminal would
  come back, and a save would land in it. The tab makes none for a volume
  the list no longer has, as its detail isn't drawn then. A helper is
  removed once however many ask, and the removal returns only when the
  engine no longer has it: the engine refuses a second at once (409,
  already in progress) while the first still kills the container, which
  still holds its volume. Its anonymous volumes go with it (`v=1`): an
  image's `VOLUME` (postgres', redis') makes one at create, and the volume
  it was given by name is never one of them. A running helper holds its
  volume, so Remove and Clean Up remove the helpers holding one first and
  wait for them, and the Files tab makes none meanwhile. They ask the
  engine too, by the mount: one a crash left, or a version before
  `overterm.volume`, is in no list and in no record. Each helper carries
  its run (`overterm.run`); when an engine connects, the helpers of
  another run that don't run and were made over ten minutes ago are
  removed — a never-started one would hold its volume for good, and
  another Overterm may still be reading through a newer one.
- **Open in Database** (`d`, `DockerDatabaseGuess`, pure): a PostgreSQL,
  MySQL, MariaDB, ClickHouse, Redis or MongoDB container as a connection — the kind from
  its image, user, password and database from the variables its image's
  documentation asks for, the host port it publishes — in the Database
  panel's form, filled in. Nothing is saved until the form is, and then
  the password goes to the keychain as any connection's does. A port not
  published can't be reached from the Mac (the containers live in a VM),
  and says so.
- **A database's own client** (`q`, `DockerClient`, pure): a running
  PostgreSQL, MySQL, MariaDB, Redis, Valkey, MongoDB, ClickHouse,
  Cassandra or Scylla, Neo4j or SQL Server container opens its own
  client — psql, mysql, redis-cli, mongosh… — in a terminal tab,
  `docker exec -it` into it. The image says which, by the words of its
  name; one named for a tool beside a database (an exporter, a UI,
  PostgREST, a keeper) is not one, and `DockerDatabaseGuess` reads the
  same table. A compose project's name leading an image's is dropped
  first: Compose names a built image `<project>-<service>`, and New
  Task's worktree carries its branch into the project — a branch about
  Redis gave every built service a redis-cli. Docker lists an image by
  its ID once its tag names a newer one (a pull); then the name inspect
  keeps (`Config.Image`) says, when a detail has read it or `q` reads
  it. The env says who to sign in as, and only by name: Overterm
  reads which variables the container has, and the command says
  `"$POSTGRES_PASSWORD"` inside `sh -c '…'`, which the container's own
  shell expands — so no secret is on the tab's command line, in the
  shell's history or in Overterm. A client is given it the way it takes
  it off argv where there is one (PGPASSWORD, REDISCLI_AUTH,
  SQLCMDPASSWORD, clickhouse-client's own variables); mysql and mongosh
  take it on argv inside the container, as the images' documentation
  does, and blank it there. A `_FILE` variable — a Docker secret — is
  read inside too. The users are the ones the image made: MySQL's app
  user only with its password (else root), Bitnami's PostgreSQL database
  `postgres` whoever the user. With no password in the env, mysql,
  mariadb, sqlcmd, cypher-shell — and mongosh and cqlsh given a user —
  ask for one; psql asks if the server wants one (the official image
  trusts its socket); redis-cli and clickhouse-client connect without,
  as a server with no password expects. A client renamed between
  versions (mariadb, mongosh) falls back to the old name, decided in the
  container. Nothing to expand, no shell: an image without one still
  gets its client. Inspect is read when the button is pressed, never to
  draw it; a failure off the page (the panel's menu, the right-hand
  pane) is an alert, as the page isn't there to say it.
- **A failing container marks its tab** (`DockerAttention`, pure;
  `TabActivity.containerFailed`): a container of a tab's checkout that
  exits non-zero, runs out of memory or turns unhealthy marks the tab
  failed — the strip, the Dock badge, a notification while you are
  elsewhere, as a long command failing does. A stop someone asked for
  isn't news: Docker sends `kill` before such a `die`, and a crash gets
  `die` alone. Whose checkout is the compose project's working folder
  against each tab's (`DockerAttention.belongs`), the selected tab first.
  Settings ▸ Docker ▸ Attention turns it off.
- **Why did it fail? Ask an agent** (`DockerAgentBrief`,
  `DockerAttention.trouble`, pure but for the reads). A container that
  exited non-zero, ran out of memory, is dead or is unhealthy — what the
  list paints red — and one that keeps restarting, or was created and
  couldn't start (the engine's error), has Ask Why among its buttons
  (`a`; ⌘L while the list has the keyboard). It reads the container
  once, when asked; nothing polls for it. Its inspect data says how it
  ended: the exit code and what 137 or 127 means, OOMKilled with its
  memory limit, restarts and the policy, the health check and its last
  output, ports, mounts, the other services, and the env masked. A
  stopped container's health is said only as a failing streak: the
  engine calls every stopped container with a check unhealthy. Its ports
  are its bindings while it is stopped, since the list's exist only while
  it runs — a port conflict is exactly a container that never ran. Its
  last 80 log lines are one chip, the newest cut rather than dropped when
  it alone is over the budget. Its compose service is another, as `docker
  compose config --no-interpolate --no-env-resolution --format json` has
  it: variables as written, env files unread, so a .env password never
  comes in. With --no-interpolate Compose ignores a service name and
  renders the whole model, so the service is picked here. Lines picked
  out of a log go the same way with ⌘L, as whole lines, the container (or
  the project) as context. The log's text view answers ⌘L itself
  (`LogLinesTextView`), so the menu's action reaches it before the
  terminal hidden under the page; without a selection it passes the
  action on. Every word that can carry a secret goes through
  `DockerSecrets.scrub` (`Secrets`, shared with Kubernetes): the env's
  secret values and every URL's password come out, since the prompt is typed into an agent and lands
  in its transcript. A command and a health check are masked by their
  flags too (`maskArguments`: `--requirepass`, redis-cli's `-a`): Compose
  has put `.env`'s values into them, and the container's env needn't
  hold those. The names, paths and states come from the engine and
  Compose's labels and are said as they are, and a secret value that is
  one of those names (`POSTGRES_PASSWORD=postgres`) is left alone: taking
  it out would blank the container's name and its log, not a secret. A
  brief that can't be scrubbed — no engine, no inspect, so no env to
  take out — isn't made.
  The agents of the container's checkout come first, the closest first
  (`DockerAttention.closeness`): a folder above it that is no repository,
  such as `~`, holds every project, so its agent isn't this one's. A new
  one opens in its compose folder.
- **Agents** (`DockerMCP`, on BrowserBridge's server beside the
  browser's, the API client's, the notes' and the databases' tools):
  `docker_containers`, `docker_projects`, `docker_logs` (levels read,
  filtered), `docker_inspect` (state, error, health, its limits and
  restart policy, platform — emulated or not, and what runs it natively —
  ports, mounts, env) and `docker_stats` read; `docker_containers` marks
  what runs emulated, reading the platforms it needs first;
  `docker_action`, `docker_update` (a container's limits or restart
  policy, checked as the sheet checks them), `docker_compose` and
  `docker_exec` act, each asked about in the window first (`allow`; a
  test answers through `askOverride`), compose up, rebuild (`up --build`)
  and down in a terminal tab the user sees. `docker_compose` takes a
  `service` too, for all but down. `docker_vulnerabilities` reads a scan
  the user ran (from memory, without the engine) and never starts one,
  even with agents allowed to act. A name means the image that holds it
  now: after a rebuild the old image's report is not the image's. A long
  list is cut at its end, never its head — the worst come first. Settings ▸ Docker ▸ Agents: reading, and asking to
  act — on by default, as decided. No secret leaves in an answer: env
  values that look like secrets are masked, and their values taken out of
  logs and exec output.
- **Watched in the background**: the model starts when Docker is shown,
  or when the selected tab's checkout has a compose file at its top. While
  nothing shows Docker, a retry asks Docker Desktop's own CLI first (the
  host's side) and doesn't ping a VM that Resource Saver has paused, or
  one that is stopped — the ping would wake it; showing Docker tries at
  once.
- **The rail's panel** (`DockerPanelView`, `DockerPanelModel` per window):
  the selected tab's checkout's stack — its compose projects
  (`DockerModel.projects(in:)`) — then what else runs. A container picked
  opens in the right-hand pane (`RightPane.Mode.container`,
  `DockerSlotView`), the same detail as the page's, which reads its logs
  and stats only while that pane shows it — the models that own a session
  start and stop its streams (`ContainerSession.follow`), not the view's
  appearing: SwiftUI swaps a view's instances, and the one leaving
  stopped what the next had started. A project's row opens the project
  there too (DOCK-U5; its chevron still folds): `pickedProject`, never
  beside `picked` — each clears the other —, drawn by the page's
  `ProjectDetailView` with what the panel hands it (`projectTab`, the
  page's verbs through `projectVerbs`/`serviceVerbs` — a service's Restart
  and Show Its Logs the panel's own —, the page's `composeFacts` through
  `facts`, the window drawing the slot again when they change); its merged
  logs (`DockerPanelModel.projectSession`) are followed only while the
  slot shows its Logs tab, no column of its own. By keyboard (DOCK-U4),
  only while the sidebar has it — a click on a row stands there and gives
  it (`clicked`, `takeKeyboard`): `DockerPanelKey` (pure) walks
  `keyRows` (the rows drawn, a folded project's containers left out),
  ←/→ fold, ↩ opens the row on the right, `l` `y` `f` a container's tabs
  there, `m` the row's verbs as an `NSMenu` at `keyAnchor`, and the
  page's letters for a row's verbs (`DockerPanelKey.verbKeys`), one that
  can't act saying why on the panel's line (`TerminalWindowController+DockerKeys`).
  A verb the panel runs marks its container's row and its project's busy
  until the engine answers (`busy`); the panel's line has a × to dismiss
  it. Outside the checkout (DOCK-U6), what runs is listed when
  `docker.showAllContainers` says so, and what went wrong while the panel
  watched whether or not (`DockerElsewhereFailures`, pure: one seen up
  that exits non-zero or dies kept 5 minutes, one unhealthy while it is,
  a test run's never, until its × — `elsewhere(showAll:)`): red, its exit
  code beside it, Ask Why in its menu. Until a project of its name (or one
  made from its files) runs here, the checkout's compose file is also
  listed as its stack before it runs (above); when Compose can't be asked,
  the file still offers `up`. The panel, like the page,
  starts the model and holds its poll only while it is on screen.
- **Keys** (`DockerKey`, a pure table, `?` shows it): single letters while
  the list's table has the keyboard — `s` start/stop, `r` restart, `p`
  pause, `e` a shell, `t` logs followed, `o` its port, `u`/`D` compose
  up/down, `b` rebuild, `w` watch, `v` an image's vulnerabilities (on a
  container, its image's; nothing is scanned for a key), `⌫` remove, `/`
  the filter. The structural keys are the same on Docker's, Kubernetes'
  and Activity's pages (CON-U1): ↩ the selection's detail (in every
  section), Space shows or hides it, Esc closes it (with none, the list's),
  ⌫ the page's destructive verb, asked as before, `y` the raw view —
  Inspect here, YAML on Kubernetes. A key that moved keeps working as an
  alias (`ResourceKey.aliases`, listed on its line by `?`): Docker's `i`
  beside `y`, Activity's ⌫ beside `k`. What the pages share — keys,
  filter words, confirmations, agent settings — is written in
  docs/vocabulary.md and held as tables by `VocabularyTests` (CON-N1). The window's key monitor
  (`handlePageKey`, the page's declared `press`) hands them over: SwiftUI's `onKeyPress` was macOS 14
  when this was built (the app now needs 15), and an AppKit table would eat letters for type-select.
- **The switcher** (⇧⌥⌘P): the palette scoped to its Docker group —
  every container and compose project (`dockerPaletteItems`), restocked as
  they come and go. ↩ shows one on the page, selected and unfolded; ⌥↩ is
  a shell in a running container, a start for a stopped one, `up` for a
  project. Compose Up, Down…, Restart and Watch act on the selected tab's
  checkout's stack (View menu, palette; no keys); the palette offers Watch
  only for a stack with something to watch, and is restocked when Compose
  answers. With no stack, Compose
  Up is the plan's Up — asked first when that name runs from another
  folder — if the plan was read from the files as they are
  (`ComposeFileModel.isCurrent`: nothing reads them while Docker is
  hidden); else `docker compose up -d` in the checkout. Compose Watch
  with no stack is the plan's, the same way. A tab running
  `docker exec -it …` (or attach, debug, an interactive run, Compose's
  exec and run, past Compose's own `-p`/`-f`/`--profile`) is a
  `TabKind.container`, its icon the shippingbox. The title is read in the
  shell's words (`ShellCommandLine.words`): a path with a space is quoted, and
  split on spaces its second half would pass for the command.
- **A debug shell** (`E`, `DockerCommands.debugShell`): for an image
  with no shell of its own (distroless, scratch), a toolbox container
  beside it in a tab — `--pid` and `--network` its own, its volumes
  mounted, its files at `/proc/1/root`; Docker Debug's work without its
  subscription. The toolbox is `docker.debugImage` (netshoot), pulled in
  the tab where the user sees it.
- **What runs in a terminal** (`DockerCommands`, pure): compose up, down,
  pull and logs, watch, up with profiles, a service rebuilt, pulled, run
  once or its logs followed, a shell in a container, its logs followed —
  typed into a new tab in the project's folder, where the user sees them
  and can run them again. `-f` goes with up, pull, build, run and watch,
  and with every command that has profiles: those read the files; the
  rest find the project by name. A command is told the engine (`DOCKER_HOST=`) only when the
  shell wouldn't find the same one by itself.
- **Tests**: `FakeDockerEngine` plays the API on a socket of its own
  (containers, events, logs framed, files as tar; `/info`'s Architecture
  and each image's platform, a platform pull of `amd64only/…` refused;
  `containerdStore` for the containerd store's indexes and, at
  `apiVersion` 1.48, each container's own platform; one-shot stats from a
  use a test sets, `setUsage`, and a stopped container's empty, as the
  engine answers them — or a 500, or no answer at all, `setStatsAnswer`);
  `DockerTransportTests`,
  `DockerModelTests` and the `docker` scenario run against it, which records
  rather than types what would reach a real `docker`; a stub `docker`
  answers `compose config` for the scenario (a checkout's plan, a
  project's watch and profiles), and plays Compose before 2.35 too.
  Scout's SARIF is a fixture written after real 1.17 reports
  (`Fixtures/scout-cves.sarif.json`) and the fake's `scoutReport`, which
  a stub `docker` prints with its progress, for the store's tests and the
  scenario; a stub signed out, a slow one and a timeout are tested too.

## Logs (shared: Docker's and a pod's)

A log tab's pieces, whoever writes the log (`Sources/Overterm/Logs/`):

- `LogLine` (pure): a line read — its timestamp, its level (a JSON
  line's `level`, Pino's numbers, `level=`, `[ERROR]`…), its message (a
  JSON line's `msg` pulled out, its other fields kept as `key=value`),
  colour codes out, and whose it is in merged logs (`source`).
- `LogFeed`: the lines, and a revision when they must be drawn again;
  added at the end, or merged by time with other sources'; older ones put
  in front (`prepend`, as many as there is room for, `prepended` bumped
  so the view keeps its place); the last 5,000 kept, and each source's
  last 1,000 before them (`trimmed`).
- `LogFollower` over a `LogSource`: the source opens the stream (its last
  lines, or from the newest line's time) and parses its lines off the main
  actor, and says whether one that ended is followed again. Followed again
  from a time, what comes before that time is dropped, and of that time
  only the lines already shown — the same time and text, once each: two
  lines can share a time, and the second may have been written while the
  stream was down. Past that time nothing is dropped. Docker's source is
  `DockerLogSource` (the engine's frames, `since` in whole seconds, a
  restart followed again), a pod's `KubePodLogSource` (Kubernetes,
  below), a Kafka topic's `KafkaTopicLogSource` (Database, Kafka — it
  keeps its own offsets, `resumesItself`, so nothing it brings is dropped
  by time); what a source may do is read.
- `LogsPane` (filter, level, the source picker, Following/Stopped, wrap,
  timestamps, newest first, Save As when the page gives it a place,
  Follow Logs in a Tab), `LogFilter` (pure: the text plain or a
  regular expression — case aside; one that isn't is said and picks
  nothing out — and picking the lines it matches or marking them,
  `highlight`; `matcher()` makes the expression once for the thousands of
  lines), `LogViewOptions` (what a page keeps for its window — Kubernetes'
  does — else the pane's own), `LogStyle` (the time dim, a level's
  colour, a source's colour, a search's matches marked), and
  `LogTextView`: an NSTextView that draws only the lines added — on top,
  newest first, where it keeps to the top as it keeps to the bottom
  otherwise; older lines put in front are drawn again with the line read
  kept where it was; scrolled to the oldest line it says so (`onOldest`,
  only where something older can be asked for). Its `LogLinesTextView`
  answers ⌘L with the whole lines picked, to a closure the page gives —
  which scrubs them (Docker's: `DockerSecrets.scrub`; a pod's:
  `KubeLogScrub`) before an agent sees them.

## Kubernetes

The design is `docs/design/kubernetes/analysis.md` (its Section 15 says
what was built and where the build departs from it); this is what exists,
in `Sources/OvertermKubernetes/`. Overterm reads the kubeconfigs kubectl
reads and tells production apart (Contexts), and reaches a cluster only
through a `kubectl proxy` of its own per context, whose flags refuse what
Overterm never sends and, on a read-only context, every method but GET —
kubectl keeps the credentials (Reaching a cluster). Over that one client:

- **the page** (⌥⌘J): any kind or custom resource as a live list in the
  server's own columns, an object's detail beside it (Overview, YAML,
  events, its tree, history and health), a pod's or a workload's logs,
  Secrets shown only when asked, Helm's releases, usage and the Overview,
  the `:` bar, the pickers and the ⌃⌘J switcher;
- **terminal tabs pinned to a context**: Terminal in this context, a
  pod's shell, attach and followed log, and every write that is a process
  (kubectl, helm, flux, argocd) — each typed into such a tab, never run
  behind the user's back; files copied in and out of a pod the same way;
  port-forwards are managed processes;
- **writes** through one guard path: a writable context, the cluster's
  access review, a confirmation in the window naming the context and
  namespace, the name typed where it destroys; a manifest in the editor
  diffed with its cluster before it is applied, the cluster's own API
  docs on its fields;
- **the checkout**: bound to the context and namespace it deploys to —
  the rail's panel, attention marks on its tab, the deployed commit,
  Helm upgrade from its chart;
- **agents**: typed `k8s_` MCP tools, and Ask Why's brief handed to one;
- **the Docker page**: a pod's container run locally, its image scanned.

Everything reads only while something on screen asks for it; the
attention marks' background watches are the one exception, with a budget.
The parts below start underneath — the contexts, the proxy and the
client, the model and the page — then take each feature in turn; the
scenarios that check them close the section.

### Contexts and settings

**Which files.** `AppEnvironment.kubeconfigs(extra:)` is the one place the
list is built (`KubeconfigSources.paths`): the shell's `KUBECONFIG`
(`ShellEnvironment`; a Dock-launched app has none of its own),
colon-separated, empty entries and repeats passed over — else
`~/.kube/config` — then `kubernetes.kubeconfigs`' files, a folder giving
every file in it. Missing files are passed over, as kubectl does.

**The guard.** This Mac's current context is production, so an isolated run
(`OVERTERM_E2E`, `OVERTERM_DUMP_LAYOUT`) and a unit test
(`AppEnvironment.isUnitTest`: XCTest is loaded) read only
`OVERTERM_KUBECONFIG`'s files — a scenario's fake clusters — and without it
none: no contexts, so nothing can start a proxy. The shell isn't asked
there, so an inherited `KUBECONFIG` never comes through, and the setting's
extras are ignored. A file under `~/.kube` (a symlink followed) is refused
twice: when the list is built and when `KubeContextList.load` reads it.
`KubeconfigTests` and the `settings` scenario check it.

**Reading.** `Kubeconfig.parse` reads YAML (or JSON) through `YAMLReader`,
the API client's tree-sitter reader. Overterm only has to tell contexts
apart — kubectl signs in — so the credential keys (`client-key-data`,
`token`, `password`, an auth provider's tokens and secret) are blanked in
the text first (`Kubeconfig.redacted`), and only names, servers,
namespaces and the kind of auth leave the parser (`KubeAuth`: an `exec`
plugin (`KubeExec`), an auth provider, a token, a client certificate, basic, none). An
exec plugin keeps its command, arguments, the names (not values) of its
env, `apiVersion`, `interactiveMode` and `installHint`: the arguments are
for showing (an `aws sso login --profile` to offer), and `description`
names the plugin alone (`exec: aws`, `exec: kubectl oidc-login`) so none
reaches a log. `Kubeconfig.merged` is kubectl's merge: the first file to
name a context, cluster or user wins, and the current context is the first
file's that sets one. `KubeContextList` holds the resolved contexts (the
cluster's server, the user's auth, the file), kubectl's current context,
the files read and what couldn't be — by path, never a value.

**Classes** (`KubeClassifier`, decision 31), first match wins: a class set
by hand in `kubernetes.contexts`; production by name — the context's or
the cluster's, `prod`, `prd`, `production` or `live` as a word split on
`-_/.:@`, case aside (decision 25), so `…:cluster/acme-prod`,
kubeadm's `kubernetes-admin@prod` and `kind-prod-copy` are production; local by name (`docker-desktop`,
`orbstack`, `minikube`, `rancher-desktop`, `colima`, `kind-…`, `k3d-…`);
else remote. A loopback server never makes a context local: a tunnel to a
remote cluster is on 127.0.0.1 too. `isWritable`: every class — production,
remote, local — is writable unless its `writable` flag says no (the
owner's decision, 1.6.0: there is no session switch; production's writes
are asked, never locked — Writes below).

**Settings** (Settings ▸ Kubernetes): `kubernetes.enabled` (on; nothing runs
until the page or the panel opens, or an agent calls a `k8s_` tool — which
reads the kubeconfig and starts that context's proxy), `kubernetes.kubeconfigs` and
`kubernetes.pinnedContexts` (lists), `kubernetes.maxProxies` (4), `kubernetes.logStreams` (10, a merged log's streams), and
`kubernetes.contexts` — one entry per context name, the only place a
context's own settings live (`KubeContextSettings`: `class`, `writable`,
`displayName`, `defaultNamespace`, `accessibleNamespaces`,
`favouriteNamespaces`, `terminalDirectory`, `shells`, `debugImage`, `nodeShellImage`, `nodeShell`, `applyOnProduction`, `metrics` and `prometheus` (Usage and Prometheus, below)).
It is the first `entries` setting: `SettingValue.entries`, written on one
line and edited in place there, its fields checked one by one
(`SettingSpec.fitted`) — a field that doesn't fit is reported and left
out, the rest of the entry kept, so a typo never takes a hand-set
production class with it. The page lists the entries and sends you to
settings.json to edit them; one written there over several lines by hand
is still edited where it stands (`SettingsJSON.endOfValueOverLines`), the
file's other lines and comments kept, and written over several lines
again (`SettingsJSON.overLines`): an entry (or a list's item) a line, each
with its comments — above it, after it on its line, and those inside it
moved above it —; an entry taken out takes its comments with it, and
those before the closing bracket stay. A context's settings are also in
one place on the Kubernetes page: Context Settings… on the context card
and the sidebar context row's menu (not the `c` picker) opens a sheet (`KubeContextSettingsDraft`,
pure, + `KubeContextSettingsSheetView`, `KubernetesPageModel+ContextSettings`)
with its class (unset: by name, said), writes (its class's default, said),
`metrics` and `prometheus`, `nodeShell` and `nodeShellImage`,
`defaultNamespace`, whether `kubernetes.agentWrites` names it and — on
production — `applyOnProduction` (agents' `k8s_apply` there). Save reads both settings again as the
file has them (`Settings.fileValue`, not fitted: a field this build
doesn't know, or can't use, in any entry is written back as it was),
changes only those fields of that entry (its other fields and every other
entry kept; an entry left empty taken out), checks the values (an image as a
reference, the Service as `namespace/service:port`, the namespace's
name) and then the fields it writes by `SettingsSchema` (`problem`,
`fitted`), and writes through `Settings.set` — refused, the sheet says why
and nothing is written. A production context — by its name or its
entry's class — saved as remote or local is asked first, in red in the
sheet (`lessStrict`, `lessStrictSaid`: its changes no longer asked as
production's, the band gone, agents if ticked), its name typed
(`typedName`). `writable` is a field like any other on every class:
Read-only writes `writable: false`, the default takes the field out.
The sheet also holds what used to need settings.json by hand (K8S-U7):
`displayName` (Shown as; empty: its own name) and `favouriteNamespaces`
(typed comma- or space-separated, each a namespace's name, kept in order
and once — first in the `n` picker, marked), and Pinned —
`kubernetes.pinnedContexts`, as the sidebar context row's Pin Context /
Unpin Context does: written at once through `Settings.set`, not by Save
(`KubernetesPageModel.setPinned`; appended after those pinned before, the
others' order kept; a file that doesn't parse writes nothing and says
so). `kubernetes.contexts` stays held when edited outside the page; these
writes are the page's own. The sidebar's context list (K8S-U8) is
`KubeContextGroups.listing` (pure): the pinned contexts first, in
`kubernetes.pinnedContexts`' order, then production, remote and local,
each in kubectl's merge order, headed only when there is more than one
group; a context whose entry says `hidden: true` is left out and counted
at the foot (Show N Hidden, `KubernetesPageModel.showHiddenContexts`, in
memory), except the one picked. The row menu's Hide Context / Show Context
in List writes that one field (`setHidden`: the entry's other fields and
the other entries kept, an emptied entry taken out); ⌘K and the pickers
still name a hidden context. The list scrolls past 320 pt.
`kubernetes.proxyIdleMinutes` (10) and
`kubernetes.kubectlPath` (empty: found) are the proxies'
(`Settings.kubernetesProxyConfiguration`). `kubernetes.agentAccess` (on)
gives agents the `k8s_` tools (Agents' tools, below);
`kubernetes.agentWrites` (a list, empty: agents only read) names the
contexts whose agents get the write tools — a local one unless set
`writable: false`, a remote or production one only where its entry sets
`writable: true` (agents' rule as it was before production's switch went);
`kubernetes.debugImage` (`busybox:1.36`) is what `E` runs unless the
context names its own (Writes in a tab, below). `kubernetes.notifyOnFailure`
(on) and `kubernetes.backgroundWatches` (4) are the attention marks';
`kubernetes.helmPath` (empty: found) is the `helm template` a bound
release's diff runs (Attention marks and Helm upgrade from the checkout, below).

### Reaching a cluster

**The proxies** (`KubeProxies`, one for the app). Everything Overterm asks a
cluster goes through the context's own long-lived `kubectl proxy --context
C --unix-socket S`, started by its first request (`KubeProxy.open`, a
`ManagedProcess`: ready on kubectl's `Starting to serve on` line, its
socket removed before and after, spawned in a process group of its own
(`ProcessGroup`) and closed by it — an exec plugin kubectl started ends
with it, even one reparented — and at quit) and kept
in a `ManagedProcessPool` keyed by the whole `KubeProxySpec`, so a dead
one is opened again on the next use. kubectl keeps the credentials — exec
plugins, certificates, token refresh — and Overterm speaks plain HTTP on
the socket (`UnixHTTPTransport.kubernetes`: `Host: localhost`, readiness
`/version`).

- **The flags** (`KubeProxyFlags`, decision 12): every proxy refuses
  exec, attach, port-forward and the pod, service and node proxy
  subresources (and KubeVirt's console) with `--reject-paths` — which
  replaces kubectl's defaults, so the list repeats them — and answers only
  `Host: localhost` (`--accept-hosts=^localhost$`); a read-only context's
  (`!KubeContext.isWritable`: production and remote by default) also
  `--reject-methods` every method but `GET`, POST included, since a path
  can't tell a permission review from a create — named as the one let
  through, because kubectl matches the method as sent: against kind's
  1.37, `post`, `Delete` and `PROPFIND` passed a list of write methods and
  reached the apiserver (which said 405; an aggregated server needn't). A context that becomes
  writable, or stops being, gets a new proxy with the other flags. No
  kuberc can switch the filters off: kubectl (1.33+) reads `~/.kube/kuberc`,
  whose `defaults` set any flag the command line leaves out, so every
  proxy gets `--disable-filter=false` and runs with `KUBERC=off` (and
  `KUBECTL_KUBERC=false`), whatever the login shell exported. kubectl
  redirects `//api/…` and `/./` before it proxies anything, and decodes
  `%2F` before the filter: `KubeProxyTests` runs the real kubectl (when
  installed) against a server of its own on 127.0.0.1 through a
  kubeconfig of its own and checks that GET passes, every write and every
  listed subresource is 403 on a read-only context, writes pass on a
  writable one while exec stays 403, a wrong Host is 403, and nothing else
  reached the server.
- **The socket** (`KubeSocketFolder`): `/tmp/ot-kube-<uid>-<pid>/`, 0700,
  checked to be a folder (not a link) of this user's; not the support
  folder, where the spike's path was 132 bytes and the bind failed. The
  socket is named by the first 12 hex digits of the context's SHA-256, its
  path checked against the 103 bytes a unix socket has. The folder is
  removed at quit, and a dead run's swept when the next one makes its own.
- **The environment** (`KubeProxyEnvironment`): the login shell's
  (`ShellEnvironment`; `aws` and `kubectl-oidc_login` must be found), with
  `KUBECONFIG` set to exactly `AppEnvironment.kubeconfigs`' files. Guarded
  (an isolated run, a unit test) it is the process's own environment, no
  `AWS_*`, `KUBECONFIG` only `OVERTERM_KUBECONFIG`'s files — never one under
  `~/.kube` — and a cache folder and a `HOME` of the run's own (in the
  socket folder), so nothing under the user's home is read; without those files the
  planner throws `noKubeconfig` before it looks for kubectl or asks any
  shell (`KubeProxyTests`, and the `settings` scenario).
- **Which kubectl** (`KubectlLocator`, decision 22): `kubernetes.kubectlPath`
  if set (it overrides), else `/usr/local/bin`, `/opt/homebrew/bin`, Docker
  Desktop's bundle, `~/.rd/bin`, then the login shell's PATH, one each with
  symlinks followed; once a `/version` answer gave the server's minor, the
  next proxy gets the copy closest to it (`Kubectls` asks each `version
  --client` once). An isolated run uses only the setting.
- **Before it starts** (`KubeProxyPlanner`): a plugin with
  `interactiveMode: Always` needs a terminal the proxy hasn't
  (`needsTerminal`: run `kubectl --context C version` in a tab), and a
  plugin that isn't on the PATH says so with its `installHint`.
- **Slots**: at most `maxProxies`, one always the page's (`setPage`, or a
  `.page` request): background requests (`.background`: the rail,
  agents, Ask Why; `.watch`: the attention watches) use `maxProxies − 1`
  at most, the least recently used idle one's slot first; a
  `.background` one, none idle, takes the least recently used proxy only
  watches hold (its watch says "not watched" and tries again), a
  `.watch` is refused (`noSlot`) — so watches never fill the background's
  slots for good. The page takes an idle background slot first, then the
  least recently used idle one, else — every slot busy — a background
  one's (an entry whose last request was the background's), the least
  recently used of them, before another busy context's; every background
  proxy closed for the page is noted (`closedForPage`). A `.watch` never
  opens a browser sign-in: an oidc context it reaches only once a request
  someone made has signed in (`needsPageSignIn`, "Sign in on the page
  first"). A proxy no
  request has used for `idleTime` is closed (a sweep every minute while any
  is open); a request or stream in flight keeps it. A request counts
  itself in its context's entry by the entry's id: two first requests
  that wait for a slot share one entry, and one whose entry was closed
  while it waited (another's slot, `retry`, `close`) ends with
  `closedWhileOpening` — a retry may go — and the kubectl that finished
  opening for it is ended, not left uncounted.
- **oidc one at a time**: kubelogin opens a browser and listens on
  127.0.0.1:8000, so a context whose user signs in with it holds a gate
  until its first answer; others wait (`status`: `signingIn` — "Waiting
  for the browser sign-in" — and `waitingForSignIn(behind:)`).
- **Errors** (`KubeProxyProblem.classify`): the server's own errors pass
  through as Status JSON and stay responses; the proxy's own failures are
  a 500 with plain text. "getting credentials: exec: …" stops the
  context's requests — each would run the plugin again (the spike: 1.3–4.6 s
  of `aws` apiece) — until `retry`: for `aws`, "Sign in again: aws sso
  login [--profile p]" (`command`, to run in a tab later); for kubelogin a
  sign-in that timed out or failed; a missing plugin. A dial error is "the
  cluster can't be reached (VPN?)" and doesn't stop anything.

**The client** (`KubeClient`) reads a cluster over a `KubeConnection`: a
context's proxy (`KubeProxyConnection`, through `KubeProxies`) or any
transport (`KubeSocketConnection`: a socket spoken to directly, the
tests'). A read has no method to pass — it is a GET; a write is a path
of its own (`KubeConnection.write`, `KubeClient.write`), refused unless
the connection's context is writable (Writes, below).

- **Discovery** (`discover`, `KubeDiscovery`): aggregated discovery when
  the server has it (always since 1.33) — `/api` and `/apis` asked for
  `APIGroupDiscoveryList`, two requests — else the legacy walk: the core
  version's resource list, then each group's preferred version's, eight
  at a time. A group that is down is noted in `failedGroups` rather than
  thrown: the aggregated list marks an aggregated API that is down
  (metrics.k8s.io's, often) with `freshness: Stale` — that version is
  skipped, the group's next one used, as client-go does — and the legacy
  walk's list answers 503. A kind (`KubeResourceKind`)
  says its group, version, plural, Kind, scope, verbs, short names and
  subresources (legacy's `pods/log` folded into `pods`); `kind(_:)` finds
  one by any of kubectl's names (`po`, `pod`, `Pod`, `deploy`,
  `deployments.apps`), the core group first, as kubectl resolves `events`.
- **Lists are Table rows only** (`list`): `Accept: application/json;as=Table;
  v=v1;g=meta.k8s.io, application/json` and `includeObject=None` — the
  spike's 2886 pods were 885 KB that way, 35 MB with the default metadata —
  paged with `limit=500` and `continue`; an expired `continue` (410) lists
  again from the start. Selectors go to the server. Across all namespaces
  a namespaced kind's rows carry their metadata (`includeObject=Metadata`,
  `KubeClient.includeObject`): no core kind's Table has a Namespace column
  — `kubectl get -A` adds it from the metadata — and with rows only, two
  pods called `postgres-0` in two namespaces would be one row, a DELETED
  for one removing the other. In one namespace the request's is the
  row's, and rows stay cells only. `KubeTableReader` reads
  a Table (columns with their `priority`: 0 is the default view, the rest
  `-o wide`'s; `format: name` the identifier) or, from an API without
  Table support, a plain List as Name and Created At. A row
  (`KubeRow`) is known by its namespace and name (`KubeRowID`): a
  Namespace column (a CRD's printer column may have one), else the
  embedded metadata's, else the request's. A Flux source's rows
  (`KubeGitOps.isFluxSource`: GitRepository, OCIRepository,
  HelmRepository…; the reader is told the kind, by `KubeClient`'s lists
  and watches and `k8s_get`) lose a URL's credentials as they are read
  (`KubeTableReader.withoutCredentials`): the URL column, `spec.url`,
  can be `https://user:token@…` — a token with no `:` too, which
  `Secrets.maskURL` doesn't see — so it goes through
  `GitRemoteURL.withoutUserinfo` (`Git/GitRemoteURL.swift`, pure: the
  whole userinfo, cut at the authority's last `@`; the scp form, a user
  and no secret, as written), and every other text cell (the Ready
  message quotes the URL) through `stripUserinfo(inText:)`. The page,
  the watches' changes and an agent never see the token: what else an
  agent reads — `k8s_describe`'s conditions, events, Ask Why — goes
  through `stripUserinfo(inText:)` too, in `KubeMCPText.scrubbed` and
  `KubeAgentBriefing.scrubber` (gitops.md 5.3: the whole userinfo, not
  just a password after a `:`).
  `KubePodSummary` reads a pod's Ready, Status and Restarts cells
  (`7 (2m ago)` since 1.22) into whether it is ready, failing and why
  (`CrashLoopBackOff`, `OOMKilled`, `Init:…` said as the init container's).
- **One object** (`object`) is one plain GET, whole, when its detail opens.
  **Its events** (`events`) are the core Events `kubectl describe` lists,
  picked by the server: `fieldSelector=involvedObject.name=…,namespace=…,
  kind=…,uid=…` in its namespace, across all of them for a cluster-scoped
  object (a node's are in `default`), plain JSON (`KubeEvent.list`:
  newest first — last seen, a series' last, `eventTime` —, warnings
  marked).
- **Following a list** (`follow`) is the informer's loop, as
  `KubeFollowUpdate`s a `KubeRows` applies: `.listed` (the whole list),
  then the watch from the list's resourceVersion (`watch=1`,
  `allowWatchBookmarks`, `includeObject=None`, `timeoutSeconds` 5–10
  minutes at random) — `.changed` rows, `.bookmark` where it has got. A
  watch on a Table sends `columnDefinitions` in its first event only, so
  `KubeWatchDecoder` keeps the list's headers for the rest. A watch the
  server ends is watched again from the last resourceVersion, not listed;
  a 410 — an in-stream `ERROR` event or the watch's answer — lists again.
  Where the server takes them the first list is a streaming list — a
  watch with `sendInitialEvents=true&resourceVersionMatch=NotOlderThan`,
  bookmarks, as a Table — its ADDED events the list until the bookmark
  annotated `k8s.io/initial-events-end` (another bookmark before it only
  moves the version on). On a Table the end is a Table too, as kind's
  1.37 sends it: its own metadata only the version, the annotation on its
  one row's object (whatever `includeObject` asked), its cells empty —
  `KubeWatchDecoder` reads it there, and the columns an empty list's end
  carries. Which servers do is `KubeStreamingLists` (the
  model's, one for the app; every client it makes carries it with its
  context, `KubeClient.streaming`): a context's `/version` says (1.32,
  1.34+: `servesStreamingLists`; read when a context is picked or retried;
  the page's list waits for it on a retry and while the context's is
  unknown), unknown is list and watch; a name that stops naming the same
  cluster on a kubeconfig read is forgotten. A streaming list that doesn't
  reach its end — any error in it, a 410, cut, nothing said within
  `streamingListDeadline` (30 s: a proxy still starting or waiting for a
  slot) — is listed and watched instead for that follow; a 429 or 5xx in
  it first says `.retrying` and waits its Retry-After or the backoff. One
  refused (400, 406, 422: the gate off) or whose events go quiet for
  `streamingListQuiet` (5 s) without its end (a server whose Tables'
  bookmarks lose the annotation) makes the context list and watch for the
  run, until a version read says another minor. The quiet is decided by
  the consumer after every piece before it, so an end still buffered at
  the deadline stands. An empty streaming list's end carries the columns
  on a real server; one that doesn't takes the kind's from the context's
  last list (`KubeStreamingLists` keeps them), else a plain list says them. Once whole, the list's own
  rules apply: resumed from its bookmark, a 410 listed (streamed) again.
  A list without a resourceVersion (metrics.k8s.io's, which has no watch)
  is listed again every `unversionedPoll` (30 s), never watched from "".
  A 429 or the server's 5xx — on the list, as the watch's answer or in
  the stream — is `.retrying` and tried again from where it got: after
  the `Retry-After` (10 s at most), else backing off. A watch that ends at
  once, again and again, waits longer each time (to `maxBackoff`).
- **Errors**: a proxy's own 500 in plain text is `KubeProxyProblem`
  (`classify`, with the connection's `KubeSignIn`: an expired AWS session
  is "aws sso login --profile p"), and a follow ends at it — no retry runs
  the plugin again; so is a 401 on a context whose user signs in with a
  plugin (kubectl throws a refused token away and runs the plugin again
  for the next request — five runs for four against kind); the server's own Status is `KubeAPIError` (status,
  reason, message); a 429 is retried after its `Retry-After`, three times.
  A stream's error keeps its answer whole (`HTTPError.response`: the
  `Content-Type`, the Status, the `Retry-After`), so a watch's JSON 500 is
  the server's `KubeAPIError`, not the proxy's plain text.

### What it is tested against

**The fake** (`FakeKubeAPI`, `Sources/`, for the tests and the scenario):
an API server on a unix socket of its own and on 127.0.0.1
(`listenTCP`, for a real `kubectl proxy` in front of it), holding objects
of any kind it serves as values versioned as the server versions them —
pods (`addPod`), and with `add`/`update`/`delete` deployments, services,
configmaps, secrets (a Table row of Type and how many keys; only a plain
GET carries `data`), nodes, events — and with `fields` (or `setFields`)
the rest of an object as a GET answers it (`spec`, `status`,
`metadata.ownerReferences`, merged over a pod's own), and `addEvent`, a
core Event about an object by its Kind and uid — each in the columns `kubectl get`
shows (`columns(for:)`, priority 1 for `-o wide`'s; an event's Name is a
wide column, `format: name`). `addCRD` serves a new kind from then on, in
both discoveries and in paths, with its `additionalPrinterColumns`, and
adds the CRD itself (ADDED to CRD watches); `removeCRD` takes the kind away
(a 404 after), ends its watches and DELETEs the CRD. One version a group:
a group's kinds are served at its first kind's. It also serves kinds that
can't be listed and watched (`componentstatuses`, `bindings`,
metrics.k8s.io's), for the page to leave out. It answers
`/version`, both discoveries (`aggregatedDiscovery`; `failingGroups`
`Stale` in the aggregated list, 503 in the walk),
lists as Tables (`includeObject` None, Metadata or Object) or plain JSON,
paged (`expireContinueTokens`), with a field selector on any dotted path
of the object (`involvedObject.uid=…`), one object, and watches: replayed from a
version, sent as `addPod`/`updatePod`/`deletePod` change things,
`bookmark()`, a 410 for a version before `compact()` (in the stream, or
as the answer with `goneAsAnswer`), `expireWatches` (an in-stream 410),
`endWatches` (the server's timeout), `sendInitialEvents` (refused with a
422 without `streamingLists`; `interimBookmarks` puts a plain bookmark
among the initial events; without `streamingTables` a Table's end isn't
annotated; its bookmarks are shaped as kind's 1.37 sends them — a Table's
end on its row's object, the columns on an empty list's, unless
`bookmarkColumns` is off), and `minor` the version it says (34; 33 serves none). `unversionedLists` answers lists without a
resourceVersion. A pod's log (`appendLog`, `setLog`; `previous` for the
last terminated instance's) is served at `pods/{p}/log` as the API serves
it — `container` (a 400 without one when the pod has several, or for one
it hasn't), `previous` (a 400 when it never restarted), `timestamps` (nine
digits of fraction), `sinceSeconds` or `sinceTime` (whole seconds),
`tailLines` — and with `follow` kept open, a line appended written to it;
`dropLogStreams` closes the follows mid-stream (a network blip),
`endLogStreams` ends them as the server does, and a pod deleted ends its
own. It serves EndpointSlices too (`discovery.k8s.io`, a forward's). A pod can have init and ephemeral containers, declared ports (`ports`), its first container
ended (`terminatedReason`), env. `failCredentials` makes every answer the proxy's 500 in
plain text, `throttle` 429s, `failWatches` answers the next watches with a
429 or a 5xx. What a test sets is behind the fake's lock, as its state
is. It records every request
(method, path, query, Accept), so a test shows that no write method and
no subresource reached it, and which kinds are watched (`watched`)
(`writes`, `subresourceRequests` — a
Namespace's own `finalize` and `status` included; a pod's `log`, the one
Overterm reads, is `isLog`); it has no
exec, attach or port-forward. `KubeClientTests` checks all of the client
against it — every test ends by asserting only GETs arrived — and runs
the real kubectl (when installed) as a read-only context's proxy in
front of it through a kubeconfig of its own: discovery, a list, a followed
change and a 410 pass through. A unit test also shows the app's own
proxies reach nothing from a unit test: no kubeconfig, so no kubectl.

**Against a real cluster** (`KubeRealClusterTests`, opt-in with
`OVERTERM_KUBE_TESTS=1`; docs/testing.md, Kubernetes): the app's own
`KubeProxies`, `KubeClient`, `KubeCanIRunner`, `KubeDetailSession`'s tree
and `KubeHealthSession` against a kind cluster made only for it
(`Scripts/kube-test-cluster.sh`: cluster `fake`, context `kind-fake`, a
kubeconfig file of its own, the node container labelled
`overterm.test`), in a namespace of its own deleted after. It answered
analysis.md Section 12's questions about the proxy (Kubernetes v1.37.0),
and three fixes came of it: the read-only filter's methods, a Table's
streaming-list end, a plugin context's 401.

### The model and the page

**The model** (`KubernetesModel`, one for the app, as `DockerModel` is):
the contexts, the one the page shows and its namespace, that context's
pods, how its proxy stands. Each window's page holds it while it shows in
a window on screen (`show`/`hide`, counted, through
`updateKubernetesPageHold` — the emitted visibility, since
`showingOverlay` isn't set yet); nothing is read until then — not the
kubeconfig, not a cluster — and the last `hide` ends the watch and the
status poll (a proxy is left to its idle close, so coming back needs no
new sign-in). The kubeconfig is read on a GCD thread
(`KubeContextList.fromEnvironment`, so `AppEnvironment`'s guard holds)
each time a page first shows, and again when `kubernetes.kubeconfigs` or
`kubernetes.contexts` change while one does; the model follows
`kubernetes.*` itself, and `kubernetes.enabled` off stops everything and
closes every proxy. The context shown is the one it showed, else the
one last picked (remembered in the model's `defaults`, `AppEnvironment.defaults`
— a unit test's own suite), else the first
pinned, else kubectl's current, else the first (`choose`); its namespaces
are the ones last picked for it (kept per context in
`AppEnvironment.defaults`, `kubernetes.namespaces`), else `defaultNamespace`, else the
context's own, else `default`, as kubectl has it (`defaultScope`); `0`
is all of them. A scope (`KubeScope`, pure) is `.all`, `.namespace` or
`.namespaces` — two or more; `KubeScope.of` makes one or none the
others, so a scope has one spelling. Several are a follow each, merged
(`KubeScopeMerge`: one `.listed` once each has been heard from, of
those that listed, then each namespace's changes; a namespace listed
again as what changed in it; one refused, a 403, left out and said —
`.unlisted`, the page's `unlistedNote` — the follow failing only when
every one refuses; one waiting for the server keeps the list `.retrying`
whatever the others' changes, and its return always says something, so
the list is live again), up to `KubeScope.watchCap` (10); past it, the
follow across the cluster kept to them (`KubeScopeMerge.filtered`) —
refused where that list is, `KubeScopeRefused` saying to pick fewer.
The cap is the page's budget: the Overview's parts share it
(`KubeClusterOverviewSession.watchCap`, the namespaces a part may watch
one by one), so ten namespaces are a watch a part across the cluster,
not a hundred. `KubeClient.list` does the same,
so every reader of the scope follows it: the Overview, the health
checks and the pinned cards (a list each, `KubeScope.reads`), metrics
(`KubeMetricsTarget.paths`), Helm's records, the agents' tools. What
needs one namespace (a template, a manifest's default, a tab's `-n`)
takes the context's own when it is one of them, else the first
(`KubeScope.one`); Copy as kubectl is a command a namespace. The list is `KubeClient.follow(kind)` of the kind shown
(`kind`, Pods until another is picked — `setKind`; the app's, as the
scope is) over the context's `KubeProxyConnection` (a test's or the
scenario's stand-in connection through `connectOverride`): the first list is applied at
once, the watch's changes in batches every `flushInterval` (120 ms), one
published change each; a `.retrying` says so while the rows stand, and
a failure (a `KubeProxyProblem`, a 403) is the list's state with its
reason and, for a sign-in, the command to run. The server's version,
what it serves and the namespaces (the context's `accessibleNamespaces`,
else the server's list; a 403 means one is typed, `namespacesRefused`)
are read once a context is picked.

- **What a context serves** (`discovery`, and `catalog`, below) is kept
  per context (`discoveries`) for `rediscoveryInterval` (5 minutes): back
  on a context within it, nothing is read again, and the kind shown is
  taken as that context serves it — at its version there — else Pods.
  Discovery read again moves the kind with it: another version (or scope)
  is followed there; one no longer served stops the list, saying so. What
  was read for a context is kept only while its name reaches the same
  cluster (`sameCluster`: server, cluster, user, sign-in): the kubeconfig
  read again with a name pointing elsewhere drops it.
- **CRDs without a reconnect** (decision 28). While a page shows, the
  context's CustomResourceDefinitions are followed (rows only, cluster
  scope) where discovery says they can be listed and watched: their first
  list naming one discovery hadn't, a later change, or a list again after
  a 410 that differs, reads discovery again — once a burst
  (`rediscoveryDelay`), and the kind shown listed again when its own CRD
  changed (its printer columns). Where the watch is refused (RBAC) or the
  CRD kind isn't served, discovery is read again every
  `rediscoveryInterval` instead. And a 404 for the kind followed reads it
  again once (`lookedUpAfter404`, cleared by the next list): gone, the
  list says so (Pods too, when discovery has none); at another version, it
  is followed there. Hidden, the CRD
  watch ends with the rest. `selectors` (`KubeListSelectors`: a
`labelSelector` and a `fieldSelector`) are what the list is asked for with
(a page's `label:` and `field:` words), the list and its watch: set to
something else, the list is asked for again with them. They belong to the page that asked last
(`selectorOwner`): the list is the app's, and two windows can show the
page at once, so the one that asked last has it and the other says so
(`listIsOurs`, a line over its list), and a window becoming key asks
with its page's filter. A page that hides gives it back
(`releaseSelectors`) and a hidden one asks for nothing, so the ⌃⌘J
switcher, or another page, never gets a list narrowed by a filter not on
screen; the last `hide` drops it, and a page held again asks anew. The
proxy's state (`KubeProxies.status`: open, signing in, waiting behind
another context's browser sign-in, stopped with its reason) is asked
once a second while a page shows. The model reads only; it holds the
writes' access reviews (`writeAccess`), and the page's guard path writes.

**Ages** (`KubeAge`, pure). The server renders Age when it answers, so a
cell is stale once it arrives. A row across all namespaces carries its
metadata (`KubeRow.created`, from the embedded `creationTimestamp`) and
its age is that one's; with rows only (one namespace) the cell is all
there is, so the age is what it said (`seconds` reads kubectl's
`2d3h`) plus the time since the row came (`Anchor`, kept per row as
rows arrive and change). `format` is apimachinery's `HumanDuration`.
Each visible Age cell is a `TimelineView` a second apart — a cell
scrolled away isn't drawn, so only the visible ones are recomputed.

**The page** (⌥⌘J, `kubernetes.page`; `WorkspaceOverlay.kubernetes`,
declared as a `WorkspacePage` in `TerminalWindowController+Kubernetes`):
`KubernetesPageModel` (a window's: section, filter, selection, sort,
`wide`, the pickers, the `:` bar, the keys) and `KubernetesPageView`. Left: the contexts, each
with its class's colour and kubectl's current marked, the sections
(each with its digit and how many kinds it has; the one showing open on
its kinds, custom resources under their API group) and the context's card (class, writable or
read-only, how it signs in, its server). Middle: the kind's list as a
`ResourceTable` of the server's columns — those `kubectl get` shows for
it (a CRD's printer columns), `-o wide`'s too with `w`, a namespaced
kind's Namespace first across all of them as `kubectl get -A` adds it
(a cluster-scoped kind has none, its count "cluster-wide"); on Deployments,
whose Table has no Status, a Status of the page's before Age
(`KubeDeploymentHint`, pure, off the row's Ready, Up-to-date and Available:
Available, Rolling out 1/3, Unavailable 0/1 in red, Not ready, Scaled to 0
— the conditions aren't in a row; the detail's Rollout says why) — sorted by any column (numbers as numbers, ages
— `Age`, or a CRD's `Created At` — by age) or by namespace and name — each kind's sort, its
`w` and the columns its header's menu took out kept a kind apiece (K8S-U5:
`KubeListLayout`/`KubeListLayouts`, pure, by the kind's full name and the
list's column ids — a server column's place in the Table, `c3`; the app's
`KubernetesModel.listLayout`, kept in `AppEnvironment.defaults` under
`kubernetes.page.lists.v1`, none in a unit test; a list left as it came is
no entry, the oldest of 200 goes first), so Pods sorted by Restarts are so
after a look at Deployments; the header's right-click menu offers every
column, wide's too — one picked while the list isn't wide makes it so —,
never Name —, filtered by text (the name, the
namespace, the Status — or that hint, or Type — cell), `name:`, `status:`
(`state:`, `s:`), `is:failing`, `restarts:>3`, `age:<10m` (K8S-U9: the
seconds the Age column counts, s m h d as Activity's `age:` reads them —
`ResourceFilterQuantity`), `ns:`,
`label:`, `field:`, `node:`, `a|b` and `-` (`KubeFilterKey`, through `ResourceFilter`).
`node:worker-1` is `field:spec.nodeName=worker-1` said short (K8S-U9),
asked of the server like it and named on the "Asked of the server" line. A row is
only cells — no labels, no fields — so `label:` and `field:` words are the server's:
`KubeLabelSelector` reads them as typed (labels are case-sensitive) into
the list's `labelSelector` — `label:app=web`, `app!=web`, `-label:app`
(`!app`), `label:a=1,b=2` — refusing what the server wouldn't take (a
negated pair, a bad key) and saying so; `KubeFieldSelector` reads `field:`
words into its `fieldSelector` as `kubectl get --field-selector` takes
one — `field:status.phase=Running`, `field:spec.nodeName==fake-node-1`,
`-field:status.phase=Running` (`!=`), several with commas — refusing what
has no operator (a field has no "exists"), a negated pair, a bad path or
a value with the grammar's own characters; which fields a kind takes is
the server's to say, its 400 said over the list (every kind
`metadata.name` and `metadata.namespace`, pods `spec.nodeName`,
`status.phase`…). The list is asked for again once
the typing stops (`selectorDelay`, 350 ms) or on ↩, and the page says what
went to the server (`label app=web, field status.phase=Running`). The rest of the filter matches the rows that came. On the Pods list a failing pod's
Status is its reason in red (`KubePodSummary.exitReason`:
`CrashLoopBackOff`, `OOMKilled`, `… (init container)`), and the header
counts the failing ones. Bottom: the context bar — the proxy's state,
the server's version, a stopped context's reason with Try Again and the
command that signs in again (in a terminal tab), the class. On a
production context a red band runs across the top of the whole page,
above the sidebar and the list, with the context's name, and its card is
edged in red. The empty states: Kubernetes off (Settings ▸ Kubernetes),
no kubeconfig (an isolated run says only OVERTERM_KUBECONFIG's file is
read; what couldn't be read is listed), loading. The list keeps its
place in the view tree through all of them — loading, empty, failed lie
over it — so a keyboard given to it finds it; a table with no columns
refuses the keyboard, so when the server's columns come the list takes it
if nothing else has it (`offerListTheKeyboard`). The keys
(`KubernetesKey`, through `ResourceKey`, while the list has the
keyboard): `1` the Overview, `2`–`7` the sections of kinds (Workloads,
Network, Config, Storage, Cluster, Custom Resources), `8` Helm (below), ↩ the detail, `[` `]` back and forward,
Esc closes it, `:`, `n`, `c`, `w`, `0`, `k`, `/`, `?`, `l` a pod's logs (↩ on a pod is them too), `f` and `o` a forward,
`9` the Forwards section. `?` shows them all (`KubeKeySheet` +
`KubeKeySheetView`), grouped — navigation, the list, a resource's verbs,
writes, sections, and the window's Kubernetes commands with the keys
they are bound to now — generated from `KubernetesKey`'s `group` (an
exhaustive switch: a key added without one doesn't build) and
`KeyCommands`, never a list by hand. Esc or `?` closes it; `:` and `/`
close it and go on to the bar and the filter; any other key does nothing
under it. The right-click menu
only copies — names, Copy as kubectl, Copy List as kubectl, Copy Rows as
TSV or CSV — and exports the list, and has the object's writes, each
greyed with why where it can't be done (Writes, below). Several rows
picked (K8S-U4): what they take together — the copies, Delete N and
Restart N (`KubeBulkWrite`) — then one object's verbs, the first row's,
greyed with "One object at a time, N selected", that sentence the menu's
first line (`KubernetesPageModel.oneAtATime`, pure); a key of one
object's (`+`, `s`, `e`, ⌫ on a kind with no bulk delete…) says the same
over the list instead of doing nothing (`oneAtATimeKey`).

**Copy as kubectl** (`k`, the right-click menu, the header's and the
detail's buttons; `KubectlLine`, pure, docs/design/kubernetes/analysis.md
3.14): the command that shows what the page shows, always with
`--context`, offered on every class — a copied command is the user's to
run. `k` copies the selected rows' (a line each, in the list's order),
else the list's: `kubectl --context fake-dev get deploy -n shop -l app=web
--field-selector status.phase=Running` (`-A` across all namespaces,
nothing for a cluster-wide kind, `-o wide` with `w`; the filter's text
words have no kubectl twin and are left out). An object's is `kubectl
--context C -n NS get deploy NAME -o yaml`; on the detail's Events tab,
`kubectl --context C -n NS events --for deploy/NAME` (`events -A` for a
cluster-wide object's: `-A` is the command's own flag, after it, where
`--context` and `-n` are global). The kind is said as kubectl resolves it
(`resource`): a core kind by its short name (`po`, `svc`), a built-in
group's by its short name or plural where no other kind served claims it
(`deploy`), else `plural.group` (`events.events.k8s.io`, every CRD's).
Every word not ours is quoted for zsh: bare only for letters, digits and
`_ . / : @ + , - =` (no `=` or `-` in front), else single-quoted, where zsh
expands nothing — `'app!=web'`. A word with a control or format character
(^U, ^C, a newline, ESC, a bidi override — a chart folder's name, a pod's
env value, someone else's) is said in ANSI-C quotes instead, each such
character an escape (`ShellWord`, shared with `DockerCommands.quote` and
`shellQuoted`): the line goes to the pty as typed, where ^U erases the
opening quote and the rest would run in the open; no raw control byte is
ever on a typed line, and a chart folder holding one is refused. A command never holds a Secret's value: a
Secret's is `kubectl describe secrets NAME`, which prints its keys' sizes
as the masked detail does, never `-o yaml`.

**CSV** (File ▸ Export List as CSV…, `kubernetes.exportCSV`,
no key by default — ⇧⌘E is Tab Peek's; the header's button, the
right-click menu, the palette; `KubeListExport`, pure): the columns the
list shows, the rows its filter lets through in its order, each cell as
drawn (an age as it reads now, a failing pod's reason), to a save panel
named `<context>-<namespace|all>-<plural>.csv`. RFC 4180 through
`ResultExport`, and a cell a spreadsheet would run as a formula (`=`, `+`,
`@`, a tab or a carriage return in front; `-` unless a number) prefixed
with `'`. An isolated run shows no panel: it writes into its own support
folder's `Exports` (`kubernetesExportFolder`). A write that fails is
said — an alert on the window, and the page's `exportProblem`, which the
scenario checks. **Copy Rows as TSV or CSV** (the right-click menu, the
palette; `copyRows`): the same columns and cells on the pasteboard, TSV
for a spreadsheet's paste — the right-clicked rows, else the selected
ones the filter shows, else every row it shows.

**The sections** (`KubeSection`, `KubeKindCatalog`, pure), Section 6's
`1`–`9`: Overview (`1`, below), Workloads, Network, Config, Storage,
Cluster (with RBAC's kinds), Custom Resources — `2`–`7` — then Helm on `8`
and Forwards on `9`; Overview, Helm and Forwards list no kind
(`listsKinds`). Each
names the built-in kinds it shows, in order (`named`, by full name); of
two that are one Kind the first served shows (`events.events.k8s.io`
rather than the core `events`). Cluster also takes Kubernetes' own kinds
no section names, by title; every kind of a group that isn't Kubernetes'
own (`isBuiltIn`: the core, `*.k8s.io`, `apps`, `batch`, `autoscaling`,
`policy`, `extensions`) is a custom resource, by group. Only a kind that
can be listed **and** watched is offered (`isOffered`): a list here is
kept live, so metrics.k8s.io's, `componentstatuses` and `bindings` aren't.
A kind's title is its plural Kind (`NetworkPolicies`, `Ingresses`;
`HPAs`, `PVCs`, `CRDs`). A digit shows the section's kind last shown,
else its first; a section with none to show (discovery not read yet, no
CRDs) says so over the list (`waitingForSection`) and takes its first
kind once it has one — a CRD added while it shows. The section follows
the kind, whoever picked it (another window, the switcher).

**The `:` bar** (k9s's; `KubeCommand`, `KubeKinds`, `KubeCommandBar`, pure,
and `KubeCommandBarView`): `:<kind>[ <namespace>|all|-A][ /<filter>][ <label=value,…>][ @<context>]`
— `:deploy`, `:po shop`, `:svc @fake-dev`, `:widgets /blue`,
`:po globex /api app=web @globex-eu-west-1-dev`; `:ctx` and `:ns` open
their pickers, or switch with a name. The filter runs from its `/` word to
the next `label=value` or `@context` word (its own words, `status:…`,
`label:…`, have a colon). A kind is any of kubectl's names
(`KubeDiscovery.kind`: plural, singular, short names, Kind,
`plural.group`; the core group first) or k9s's aliases discovery lacks
(`dp`, `sec`, `jo`, `np`, `cr`, `crb`, `rb`, `ro`) — and, of two built-in
kinds that are one Kind, the one the catalog offers (`ev` is
events.k8s.io's, as Cluster shows it). The completions follow the word
being typed: a kind (exact names first, then prefixes, then the rest that
contain it; `ctx` and `ns`; a plural two kinds share completes to each
one's `plural.group`), a namespace after it, a context after `@` (after
the filter too). ↑↓ move, Tab completes (`PaletteField.onTab`), ↩
completes a word that isn't whole and runs. All of the command is checked
first — the context named, the kind (as that context is known to serve
it, else as the one shown does), the namespace — and only then is it
done: the context, the kind, the namespace, the filter (`label=value`
words become `label:`). A typo switches no context, so nothing is asked of
one named with it. What can't be done is said in the bar, which stays;
Esc closes it and the list has the keyboard again.

**The pickers** (`n`, `c`; `KubePicker`, pure, and `KubePickerView`): a
field over the page and the namespaces or contexts it lets through,
ranked by `FuzzyMatch` as the palette is (the field is the palette's
`PaletteField`: ↑↓, ↩, Esc). The chip beside the filter field says the
namespaces shown (`All namespaces`, `shop`, `acme-api +2`) and opens the
same picker as `n`. Namespaces: all of them first, the
context's favourites, its own (or `defaultNamespace`) and the ones showing,
then the server's list (or `accessibleNamespaces`), each with its box:
⌥↩ or a click on the box ticks it and shows the ticked ones at once, the
picker left open (`togglePicked`); every one the server listed ticked
is All again — unless listing the kind across the cluster was refused on
the context (`clusterListRefused`), and if that All is refused, the ones
ticked are shown again (`setScope(_:refusedAcross:)`); `a,b` typed (or `:ns a,b`) is those; a name typed in full
(RFC 1123, lowercased) is one more item when nothing listed is it — first
where listing is refused (a context that carries a namespace often
means its user is held to it), with the reason shown. An open
picker follows the namespaces listed after it opened, what is typed kept.
Contexts: each with its class, read-only or not, kubectl's current,
production in red; none is typed. ↩ is `setScope` or `select`, and the
list has the keyboard again.

### An object's detail

**The detail** (`KubeDetailSession`, `KubeDetailView`; Docker's container
detail is its pattern): beside the list, opened by ↩ on the selected row
or a plain click on one (`ResourceTable.pressed`), and once open it
follows the list's one selected row. A `KubeObjectRef` (context, kind,
namespace, name) is what it shows; it reads that object with one GET as
it opens — then, while its Overview or YAML shows, follows it by the
YAML's one watch (K8S-U2, below) — and drops the session, and all it read,
when it moves on. A Secret is never asked for by the detail (`isSecret`,
and an answer that is one is dropped): its object is every value at
once, so only its Show reads it (**Secrets**, below); its events are read
as any object's. Its tabs (and a pod's Logs, below):
- **Overview** (`KubeOverview.of`, pure, from the object's JSON alone):
  facts at the top and sections, tailored for Pods (phase, the reason,
  the node as a link, IPs, QoS, each container — init and ephemeral too —
  with its image, state, restarts and how it last ended: `OOMKilled (exit
  137)`), Deployments, StatefulSets, DaemonSets and ReplicaSets
  (desired/ready/updated/available, strategy, selector, images, and the
  rollout), Services (type, cluster IP, external addresses, ports,
  selector), Nodes (ready, roles, version, instance type and node group,
  system, capacity · allocatable, taints), Jobs and CronJobs (active jobs
  as links), Ingresses (each rule to its Service, as a link; TLS),
  ConfigMaps (keys and values — they are not secret), PVCs, PVs and
  Namespaces; and for every kind the object (namespace, created, deleting,
  finalizers, uid), its owners as links, its status conditions where it
  has them (a node's pressure conditions are bad when True), labels and
  annotations — the last-applied one left out. A selector (a workload's,
  a Service's, a Job's; `KubeSelector`: `matchLabels`, `matchExpressions`
  as `in`/`notin`/`!key`) lists the pods it picks once the Overview
  shows: one list, rows only, each a link.
- **Rollout status** (`KubeRollout`, pure) is `kubectl rollout status`'s
  own reading: the spec observed (`generation` ≤ `observedGeneration`),
  then for a Deployment its Progressing condition —
  `ProgressDeadlineExceeded` is stuck, said in red — and updated, old
  and available replicas against those wanted; a paused one says so; a
  StatefulSet's ready replicas, its partition and revisions; a
  DaemonSet's scheduled and available pods; `OnDelete` isn't tracked.
- **YAML** (`KubeYAML`, `KubeObjectStrip`, pure): written as `kubectl get
  -o yaml` writes it — keys sorted, as kubectl's go through a map,
  sequences under their key unindented, a string quoted only where YAML
  1.1 would read it as something else (`"true"`, `"0123"`, `"1.0"`,
  `": "` inside), several lines as a `|` block. Without
  `metadata.managedFields` and the last-applied annotation by default; a
  toggle shows them. A container's env value whose name looks secret
  (`DB_PASSWORD`), or a URL's password, is masked on any kind, as
  Docker's inspect masks them (`DockerSecrets`); a `secretKeyRef` is only
  a name. A Secret's — after Show — has its `data` and `stringData`
  masked and its last-applied never shown, whatever the toggle; before
  Show its YAML says it comes with the values, with the Show button. Read-only, in
  Docker's text view, keys brighter than values; Copy.
- **Events**, asked for once the tab shows (Refresh again), newest first,
  a warning marked with how often it came.

### Logs

**A pod's logs** (`KubePodLogSession`, `KubePodLogSource`,
`KubePodLog`, `KubePodLogsView`): a pod's detail has a Logs tab, opened
by `l` on a selected pod or ↩ on one (the design's Section 7: a pod's ↩ is
its logs; a click keeps the tab shown; another kind's detail has no Logs
and opens on its Overview). Through the shared pieces (Logs, above): a
`LogFollower` over the pod's `KubePodLogSource` into the session's
`LogFeed`, in the shared `LogsPane`.

- **Which container** (`KubePodContainers`, pure): the one the
  `kubectl.kubernetes.io/default-container` annotation names if the pod
  has it, else its first container, as kubectl picks; the picker lists
  the containers, then the init and the ephemeral ones, marked. Previous
  (the last terminated instance, `previous=true`) is offered once the
  container restarted — read whole, not followed. Since (5m, 1h, 6h, 24h,
  all) is `sinceSeconds`.
- **The request** (`KubeLogQuery`, pure) is a GET of `pods/{p}/log` like
  any other, through the context's proxy: `container`, `follow=true`,
  `tailLines` (500) and always `timestamps=true` — the resume and the
  ordering need them; shown or not is the view's. Its bytes are lines
  (`KubeLogText.Splitter`) parsed on the cooperative pool
  (`KubeClient.logs`; once, `logLines`).
- **Resume**: a follow ends — the server's timeout, a dropped connection,
  the proxy restarting. The source then decides (`followsAgain`): the
  server refused the log (a 400 but "waiting to start", a 403) or a
  credential failure stops it, said; else the pod is read again (300 ms,
  backing off to 5 s, a blip asked again): running, it is followed again
  with `sinceTime` = the last line's second (`metav1.Time` is whole
  seconds there), and the follower drops what it showed (same time and
  text); waiting (a back-off, a restart) it waits, saying so; gone (404),
  or the container ended for good (`KubeLogResume`, pure: the pod
  Succeeded or Failed, `Never`, `OnFailure` after a success, an init or
  ephemeral container), it stops and says why.
- **Older lines on scroll-up**: the API has no offset, so scrolled to
  the top the log is asked for again with twice the tail (up to 5,000,
  the feed's cap) and what that answer has before the first line shown
  (`KubeLogText.older`: where the shown lines start in it, their first
  lines matched) is put in front; fewer lines than asked is the log's
  start, and nothing more is asked.
- **Options kept per window** (`KubernetesPageModel.logOptions`,
  `logSince`): wrap, timestamps, newest first, the search as a regular
  expression or marking matches, how far back. Save As writes the lines
  shown under `<pod>-<container>[-previous]-<yyyyMMdd-HHmmss>.log`
  (`KubeLogText.fileName`) — a save panel; an isolated run writes into
  its own `Exports` folder. Copy as kubectl on the tab is `kubectl
  --context C -n NS logs POD -c CONTAINER [--previous] [--since=1h]
  [--timestamps]` (`KubectlLine.logs`).
- **⌘L** on picked lines (`askAboutLogLines`): whole lines, scrubbed
  (`KubeLogScrub`, pure) of the pod's own env values whose names look
  secret, a URL's password (`Secrets.scrub`), bearer tokens, JWTs,
  PEM blocks' bodies, AWS keys, a kubeconfig's `token:` and
  `client-key-data:`, `password=`-style pairs, base64 blobs
  (`Secrets.scrubCredentials`) — then the Ask Agent sheet
  with the pod they come from and the command that reads them.
- **Reading only while it shows** (`updateLogsReading`): the tab shown,
  the page on screen, its window on screen. Another tab, the page
  hidden, the window off screen close the stream; shown again it is
  resumed from its last line. The detail closing or moving on (the
  arrows), and another context, end it (`KubeDetailSession.cancel`).

**A workload's logs, merged** (stern's way; `KubeMergedLog`,
`KubeMergedLogSession`, `KubeMergedLogSource`, `KubeMergedLogsView`): the
detail of what picks pods by a label selector (`KubeObjectRef.selectsPods`:
Deployments, StatefulSets, DaemonSets, ReplicaSets, Jobs, Services) has a
Logs tab too, opened by `l` (↩ stays its Overview); its session is made
once the object is read and its Overview has the selector
(`KubeOverview.pods`), shown at once if the tab already shows
(`KubeDetailSession.showLogs`/`hideLogs`, which the page's
`updateLogsReading` calls for either kind of Logs).

- **The pods**: one watch of `pods` in the namespace with the selector
  (`KubeClient.follow`, rows only) while the tab shows — the API has no
  log of several pods, and a selector given to `kubectl logs` misses pods
  made later. A pod joining is read once (its GET: the containers, not
  the init or ephemeral ones, and its env for scrubbing), one gone has its
  streams closed, what it said kept — and its env with it, for scrubbing
  those lines, until none of them is left in the feed. Streams start only
  once the watch has listed the pods, shown again too, so a pod deleted
  while the tab was hidden is never asked for. A pod that can't be read
  is said beside the summary (`problems`), never in its place, until it
  is read or gone.
- **The plan** (`KubeMergedLogPlan`, pure): one stream a container, the
  pods by name, their containers in the spec's order, at most
  `kubernetes.logStreams` (10) at once; streams open keep their place, so
  a pod joining takes none from them, and one left out joins when a
  followed one goes, or one ends for good while its pod stays (a Job's
  Completed pod, an Evicted one: `ended`, its lines kept and still in the
  picker, not read again until the filter or since changes). A pod not
  read yet is read only while there is room. The cap is planned again as
  the setting changes. The tab says what is followed and the cap
  (`summary`: "N containers of M pods followed · K more left out · E
  ended · at most C at once").
- **The streams**: each a `KubePodLogSource` (a pod's log's rules: the
  resume from `sinceTime`, the back-off, stopped once the pod is gone)
  under a `KubeMergedLogSource`, which tags each line `pod/container`
  (`LogLine.source`: its prefix and colour, `LogStyle.sourceColor`) and
  drops what the filter leaves out, off the main actor; a `LogFollower`
  each, merging into one `LogFeed` (`merge`: by time, padded fractions,
  each source's last lines kept), so a resume drops what it showed. The
  pane's picker shows one stream's lines (`LogFilter.source`); a stream
  no longer followed nor ended goes back to all of them.
- **Include and exclude** (`KubeMergedLogFilter`, pure): regular
  expressions, case aside, over the pods' names (`--pod-query`,
  `--exclude-pod`), the containers' (`--container`) and the lines
  (`--include`, `--exclude`; a JSON line's fields too), in a popover; one
  that isn't one is said and changes nothing. A pod or container left out
  takes no stream; a change reads every stream again from its start.
- **Reading only while it shows**: hidden (another tab, the page or the
  window off screen) the watch and every stream close and nothing is
  asked; shown again each stream resumes from its last line. ⌘L's lines
  are scrubbed of every pod's env values and what looks like a credential
  (`KubeLogScrub`); Save As is `<kind>-<name>-<time>.log`; Copy as kubectl
  is `kubectl logs -l SELECTOR --all-containers --prefix
  --max-log-requests=C` (`KubectlLine.mergedLogs`).

### Secrets

**Secrets** (rule 9; `KubeSecretSession`, `KubeSecretView`, `KubeSecret`,
`KubeCertificate`). The list is the server's Table — Name, Type, Data (how
many keys), Age — rows only, and across all namespaces the embedded
metadata, of which a row keeps only the namespace and creation time, so
the last-applied annotation (which can hold every value) never stays.
The detail reads nothing until Show: its Overview says what the row said
(type, how many keys) and offers Show, as its YAML does. On a production
context — or one the kubeconfig no longer names — the first Show of
each context asks first, inline, naming it (`KubeSecretConsent`, the
app's, in memory until quit; Cancel asks again next time). Show is
the one GET (`KubeClient.secret`), taken apart at once (`KubeSecret.read`):
the object with every `data`/`stringData` value `***` and the
last-applied annotation gone is what the Overview and the YAML show; the
keys come with their decoded lengths; the decoded values stay in the
session alone; an answer that isn't a Secret is said without what it
said. A TLS Secret's `tls.key` is counted from its base64, never decoded,
revealed or copied ("private key · never shown"). Each value is masked
— `•••••••• · 17 bytes` — and revealed one at a time (another revealed
masks it; binary as base64), not selectable; Copy copies one, on the
pasteboard with nspasteboard.org's concealed and transient markers. Its
values are dropped — released, not zeroed (the response and the strings
made of it are Foundation's copies), the keys, the certificate and
the request in flight with them, the detail back to Show with why — when
the detail moves on or closes (`KubeDetailSession.cancel`), the page hides
or its window goes off screen, the context changes (the detail goes), on
Hide, and `timeout` (2 minutes) after Show, a reveal or a copy. A TLS
Secret's `tls.crt` is read (`KubeCertificate`, pure: PEM's `CERTIFICATE`
blocks only, a DER reader of its own, bounded by its bytes): subject,
issuer (self-signed said), SANs (DNS, IP, email, URI), not before and
after, CA, how many more are in the chain, and valid, expiring within 30
days, expired or not yet valid. Nothing logs a value, nothing printable
holds one (`KubeSecretRead`'s description is its keys), and nothing of it
is written, saved with the session or given to an agent.
`KubeSecretTests` pins it; the fake's TLS Secret uses
`FakeKubeAPI.testCertificatePEM`, a public self-signed certificate (no
key in the repository).

A link (`KubeLink`: `apiVersion`, Kind, namespace, name — as references
are written) is resolved by the context's discovery (`kind(apiVersion:
kind:)`: the reference's version where served, else the group's); a kind
it doesn't serve is said over the detail. **History** (`KubeHistory`,
pure, the page's): back and forward across resources and kinds, as a
browser keeps it — a link followed is a visit of its own, while walking
the list replaces a visit that came from the list, so the arrows don't
pile up history; closing the detail keeps the way back (`[` shows it
again); another context clears it, its objects not being this one's. `[`
`]` while the list has the keyboard, ⌘[ ⌘] while the page shows and no
text is being typed (`WorkspacePage.commandPress`, before the menus,
whose ⌘[ is Previous Pane — theirs again with nothing behind), and the
detail's chevrons.

### Terminals pinned to a context

**Terminal in this context** (`KubeTerminal.swift`,
docs/design/kubernetes/analysis.md 3.11): a terminal tab whose plain
`kubectl` (`helm`, `k9s`) goes to a context, the user's current context —
every other tab's — never changed. It is the user's own kubectl with the
user's rights, so nothing Overterm checks reaches into it; the pin and the
production band are its guard.

- **The pin** (`KubeTerminalPin`: the context, its cluster and user by
  name, the namespace — the one asked for, else `defaultNamespace`, else
  the context's own —, production or not, the files after it) is the
  pane's (`TerminalView.kubePin`, with the `environment` its shell was
  given over the app's own, through libghostty's `env_vars`); a split of
  the pane gets both. A pane moved into another tab keeps its own, so a
  tab's panes may differ: `Tab.kubePin` is the focused pane's, and the
  strip says `KubeTabBadge` (pure) — one context, `⎈ mixed` (red when any
  pane is production or unpinned: that one reaches the current context),
  or `⎈ pin lost`. Each pane is saved with its own (`TabState.kubeContext`
  for a one-pane tab, `paneKubeContexts` in reading order for a split;
  names and paths only; an older file's one pin goes to every pane).
- **Restored** (`KubeTerminalRestore`, pure but for the file it writes):
  each saved pin is looked up again by name in Overterm's kubeconfigs as
  they are at launch (`kubernetesRestoreList`: `AppEnvironment.kubeconfigs`
  with `kubernetes.kubeconfigs` and the current `kubernetes.contexts` —
  guarded, only `OVERTERM_KUBECONFIG`'s; read only when a pane was pinned,
  blocking, since the shell can't start before its `KUBECONFIG` is known)
  and pinned again from that: today's files, cluster, user and class (a
  context made production since comes back with the band), the saved
  namespace. A context gone, no kubeconfig, a file that can't be written:
  the pane comes back **lost** (`KubeTerminalLost`) — `KUBECONFIG=/dev/null`,
  which reaches no cluster, its header `⎈ <context> — pin lost` in red
  (`KubePinLostLabel`), the page's `terminalProblem` saying why — never a
  plain shell to the current context; saved again as it was, tried again
  on the next launch. A production pin restored isn't asked again: it was
  confirmed when opened, and it comes back with its band.
- **Followed** (`KubeTerminalFollow`, pure over the list;
  `followKubernetesPins`, the window's): a `use-context` or `set-context
  --current --namespace` typed in the tab rewrites the pin's file, so the
  pins' folder is watched (`DirectoryWatcher`, from the first pinned pane)
  and each pinned pane's `KUBECONFIG` is read again as kubectl merges it
  (`KubeContextList.load`: the first `current-context`, the first entry
  naming it) when a file changes and when the contexts do (a class set in
  Settings): its label, band and the strip follow, and the session saves
  what it reaches now. An unset `current-context` falls to the user's own
  — production here — and says so.
- **The file** (`KubeTerminalConfig`, pure; `KubeTerminalFiles`): in
  `AppEnvironment.supportDirectory`/Kubernetes/Contexts (0700), one a tab
  — `<the context's SHA-256, 12 hex digits>-<the tab's id>-<Overterm's pid>.yaml`,
  opened 0600 with `O_NOFOLLOW` — holding `current-context` and the
  context's own entry naming the user's cluster and user (empty when the
  user's entry names none — the entry is always written: without it the
  namespace is lost and a `set-context` writes the user's file) with the
  namespace: kubectl
  takes the first `current-context`, and a context entry whole from the
  first file naming it, so the entry repeats the user's names; the server
  and the credentials stay in the user's files. A `use-context` or a
  `set-context --namespace` typed in the tab writes this file, never the
  user's. Names are YAML double-quoted (an ARN's `:` and `/`). None is
  removed while its Overterm runs (a moved pane keeps its `KUBECONFIG`; a
  missing first file would send kubectl to the current context): before a
  run writes its first, only the files whose pid no longer runs go —
  another Overterm on the same folder (a dev build beside the installed
  one) keeps its own. The default folder
  (`KubeTerminalFiles.defaultFolder`) is `supportDirectory`'s
  `Kubernetes/Contexts`; in a unit test's process, as in any isolated
  run, `supportDirectory` is a temporary one, so it is never the user's.
- **The environment** (`KubeTerminalEnvironment`, pure; `KubeTerminalLaunch.prepare`):
  only `KUBECONFIG` — the pin's file, then exactly
  `AppEnvironment.kubeconfigs`' files (the proxies' list), in order, a
  repeat dropped. Guarded (an isolated run, a unit test) a file under
  `~/.kube`, or none at all, is refused before anything is written.
- **Where** (`KubeTerminalDirectory`, pure): the context's
  `terminalDirectory` (`kubernetes.contexts`' field, `~` allowed) when it
  is a folder, else the checkout bound to the context (the panel's
  checkout's binding when it is on that context, else the first bound
  there; `KubeBindingStore`), else home.
- **Opened from** (`openKubernetesTerminal`, the window's; the page's
  `KubernetesActions.openTerminal`): the context card's "Terminal in This
  Context" and a context's right-click (the namespace shown), a row's verb
  menu (`terminalVerb`: the row's namespace; a Namespace row, that one),
  the palette (`Terminal in <context>` for every context, and the page's
  command), View ▸ Terminal in Kubernetes Context… (`kubernetes.terminal`,
  no key: the switcher with its query). On production it is asked first,
  naming the context and namespace. The page steps aside for the tab.
- **What it shows**: the tab is a Kubernetes one (`TabKind.kubernetes`,
  the helm glyph, unless an agent, a container, a pod or ssh), with `⎈ <context>`
  after its title on every tab; the pane header's label is `⎈ <context> ·
  <namespace>` (`KubePinLabel`), and on production "PRODUCTION …" white on
  the page's red with a red band under the header; the tooltip says what a
  plain kubectl there reaches.
- **Checked** (`KubeTerminalTests`): the file's content (no credential, no
  server), quoting, its name, 0600 and 0700, never through a link, the
  sweep, `KUBECONFIG`'s order, the guard, the namespace's precedence,
  the folder, the tab's kind, the session; a restore whose kubeconfig or
  context is gone (lost, `/dev/null`, never a plain shell), one whose
  class or files changed since (today's), the pin following a rewritten
  file, a moved pane (`mixed`) and each pane saved with its own. The
  `kubernetes` scenario checks the band and the strip's label by their
  accessibility identifiers (and no band off production), the label and
  band following a rewritten pin file, View ▸ Terminal in Kubernetes
  Context… (the switcher on `k.t.*` items only), the card's menu, and a
  restored session's lost and reclassified pins. `KubeTerminalMergeTests` runs
  the real kubectl and helm when installed — temporary kubeconfigs, every
  server a closed port on 127.0.0.1, a HOME of its own, kuberc off —
  against a user's file whose current context is production: the pin's
  context, namespace, server and user win, a change typed in the tab
  writes the pin's file, helm reads its namespace and dials its server.

**A pod's commands in a tab** (`KubeCommands.swift`,
`KubeCanI.swift`; analysis Sections 2.6, 2.14 and 5): `e` a shell, `A`
attach, `t` the log followed — kubectl processes with the user's own
credentials, never the proxy's socket (which refuses exec and attach on
every context), typed into a new tab pinned to the pod's context and
namespace as Terminal in this context pins one.

- **The process class check** (`KubeProcessVerb`, `KubeProcessCheck`,
  pure — rule 1's second half): every process Section 5 names, those
  not built yet too (port-forward, debug, drain, rollout undo, Helm's,
  node shells, `auth can-i`/`whoami`/`version`/`kustomize`, `helm
  template`, Terminal in this context), against the context's class,
  writable flag and settings: what writes is refused on a read-only
  context with why; a log followed and a port-forward start after `can-i`;
  a shell and attach after `can-i`, confirmed on production, off where
  the context's `shells` setting (`kubernetes.contexts`) is false (a log
  followed is confirmed on production too: its tab is a pinned shell once
  the follow ends); a
  typed name where rule 4 says. `KubeCommands.command` builds nothing it
  refuses.
- **The lines** (`KubeCommands`, pure): `kubectl exec -it POD -c C
  --context CTX -n NS -- sh -c 'command -v bash >/dev/null && exec bash
  || exec sh'`, `kubectl attach -it POD -c C --context CTX -n NS`,
  `kubectl logs -f --tail=200 POD -c C --context CTX -n NS` — `--context`
  and `-n` always (rule 7), whatever the tab's pin says; every word that
  isn't ours quoted for zsh as `KubectlLine.quoted` quotes it. The word is
  `kubectl`, the tab's shell's own.
- **The container** (`KubeContainerPick`, pure): read with one GET of
  the pod as the verb runs (`KubeClient.object`, through the proxy);
  one container is it; several are a picker (`KubernetesActions.choose`,
  an alert's buttons), the Logs tab's default first — kubectl's
  `default-container` annotation, else the first; a log offers init and
  ephemeral containers too, a shell and attach only the pod's own.
- **`kubectl auth can-i`** (`KubeCanI`, pure: its arguments — `--context`,
  `-n`, guarded the run's `--cache-dir` — and its answer read: `yes`
  exit 0, `no` with the server's reason after ` - `, anything else a
  failure with kubectl's last stderr line): a short-lived process
  (`KubeCanIRunner`, `KubeProcessRun`, on a GCD thread, 20 s — spawned in
  a process group of its own, so an exec plugin it runs ends with it: the
  group is ended after it, timed out or not, and every one still running
  at quit, `KubeProcessRun.stopAll`, by the group's id) with the
  kubectl and environment the context's proxy gets
  (`KubeProxyPlanner.tool`, which `plan` now builds on: Overterm's
  kubeconfig files as `KUBECONFIG`, kuberc off, guarded only
  `OVERTERM_KUBECONFIG`'s and the run's own HOME), and under the proxies'
  credential rules (`KubeProxies.beginShortLived`/`endShortLived`): a
  context the proxies stopped starts no kubectl (its problem is the
  answer), an oidc context's run waits for any other browser sign-in, a
  proxy's included, and a credential failure (`KubeCanI.credentialProblem`,
  read as the proxy's error is) stops the context as a proxy's does. The app's answers are
  `KubernetesModel.access` (`KubeAccessChecks`, over `KubeAccessCache`,
  pure: a minute each per context, namespace and verb, a failure ten
  seconds; one process per question however many ask; a context's
  questions one after another, never three plugins at once; what has run
  out pruned as another is kept; a context's answers forgotten when the
  kubeconfig read again no longer has it or names another cluster, user,
  credential or class, `KubernetesModel.sameAccess`). Asked when a pod
  is picked in the list, so the menu is ready; `check` publishes nothing
  until the answer comes, so a view's update may call it.
- **Greyed with why** (`KubeAccessState.unavailable`; the page's
  `podVerbs`, `unavailable`): the three verbs are `ResourceVerb`s — the
  pod's right-click menu (one pod picked) and its detail's buttons
  (`ResourceActionBar`, `kubernetes.detail.actions`) — disabled with the
  process check's refusal, "Checking kubectl auth can-i …" while it is
  asked, or "Refused: kubectl auth can-i create pods/attach in shop[: the
  reason]" — the verdict first, so a line cut at its end still says it. A key pressed waits for the answer; refused, the page's
  `commandProblem` says it (over the list, or under the detail's buttons)
  until another pod, namespace or context is picked. With the detail
  open the keys mean the pod it shows (a link followed, back and forward
  leave the list's selection where it was); on another kind, nothing.
- **Production** (rule 5): a shell or attach is asked first —
  `KubernetesActions.confirm`, naming the context, namespace, pod and
  container, and that the tab is pinned there — once per pod, context
  and verb a session (`KubeShellConsent`, in memory). A log followed is
  asked once per context a session, in Terminal in this context's words:
  once the follow ends (or Ctrl-C) its tab is a plain shell whose kubectl,
  helm and k9s go to production; it carries the red band.
- **The tab** (`runKubernetesCommand`, the window's): the pin written and
  the environment made as `startKubernetesTerminal` makes them, then
  `newTab(in:environment:kubePin:running:)` through `addTab` — the
  command typed as the shell starts, the pin's `KUBECONFIG` exported on
  its line first (`KubeTerminalLaunch.pinnedLine`): the user's startup
  files run after the tab's environment and may export another, and
  `--context C` means whatever C is in the files it names — a context
  of the same name in another file is another cluster than the one
  reviewed. A shell or attach tab is a pod's
  (`TabKind.pod`, `shippingbox.circle`: `kubectl exec`/`attach`/`debug`
  with stdin, read off the title ahead of the pin). A scenario sets
  `kubernetesCommandRecorder`: the tab opens pinned and the command is
  handed to it, never typed.
- **Checked** (`KubeCommandsTests`, `KubePodCommandsPageTests`): the
  lines and their quoting, every verb against every class (this Mac's
  context names among them), `shells: false`, the container picked,
  can-i's arguments and answers, the cache's minute, one process per
  question, the greyed reasons, the real runner against a stand-in
  kubectl that records its `KUBECONFIG` and HOME, and on the page `e`,
  `t` and `A` against the fake (a refused verb greyed and opening
  nothing, a picker for two containers, production asked once per pod,
  a log on production once per context, the detail's pod, the problem
  gone with another pod or namespace, answers forgotten for a changed
  user); `KubeCanIProcessTests`: on two oidc contexts no two sign-ins and
  no two of a context's questions at once (a stand-in that logs each
  run's start and end), a stopped context starting nothing and a
  plugin's failure stopping one, a timed-out run and `stopAll` ending a
  stand-in and the child it forked.

### Port-forwards

**Port-forwards** (`KubePortForward.swift` (pure),
`KubeForwards.swift`, `KubernetesPageModel+Forwards.swift`,
`KubeForwardsView.swift`; analysis 2.7 and 3.8): `f` on a pod, a Service
or a Deployment — kubectl processes with the user's own credentials,
never the proxy's socket, which refuses port-forward on every context.

- **Allowed on read-only contexts** (a forward changes no object) once
  `kubectl auth can-i create pods/portforward` says yes in the namespace
  (`KubeProcessCheck`, the page's minute-long `KubeAccessChecks`): Port-
  forward… and Quick Forward are greyed with why until then, and a forward
  whose answer is no stops saying so.
- **The target, resolved by Overterm** (`KubeForwardResolve`, pure over
  the API's JSON; `KubeForwards.resolve`, GETs only through the
  context's proxy in the background's slots): a pod is itself while it
  runs; a Service is one of its **ready** endpoints' pods —
  EndpointSlices by `kubernetes.io/service-name` (an endpoint whose
  `ready` isn't false and that isn't terminating, a Pod's `targetRef`),
  else the legacy Endpoints' `addresses` — and the pod's port is the
  Service port's `targetPort` (a number, a name looked up in the pod's
  containers, or the port itself), as kubectl does; a Deployment is one of
  its selector's ready pods (`matchLabels` and `matchExpressions` as the
  server's `labelSelector`), oldest first. The pod pinned before is kept
  while it is still one of them: a forward that works isn't moved.
  kubectl is only ever given `pod/<name>`, so the pill names it.
- **The process** (`KubePortForwardCommand`, pure; `KubeForwards.start`):
  `kubectl port-forward pod/P L:R --context C --namespace NS --address A`
  (guarded, `--cache-dir` the run's), with the kubectl and environment the
  context's proxy gets (`KubeProxyPlanner.tool`: Overterm's kubeconfig
  files as `KUBECONFIG`, kuberc off; guarded only `OVERTERM_KUBECONFIG`'s
  and the run's own HOME), under the proxies' credential rules
  (`beginShortLived`/`endShortLived`: a stopped context starts nothing,
  an oidc sign-in waits for any other, a credential failure stops the
  context) — a `ManagedProcess`, ready on its `Forwarding from` line, its
  stderr kept, closed by its pid.
- **Started again** (`KubeForwards.run`): when kubectl exits, or its pod
  goes — the pod read every `podCheckInterval` (5 s) while it forwards
  and the page shows (`checksPods`, the model's `isShown`: hidden, the
  page reads nothing and kubectl exiting is what says the pod went; shown
  again, the pod is read at once; a check in flight when the page hides
  is cancelled, its request closed — `KubernetesModel.visibility` — and a
  forward started again while hidden waits, `.restarting`, to resolve
  until the page shows; only its first start, asked for, resolves hidden):
  gone, terminating or no longer running, and for a Service or a
  Deployment (`KubeForwardTarget.followsEndpoints`) no longer ready, as
  a pod failing readiness leaves the Service's endpoints — the target is resolved again
  and a new kubectl started on the same local port, after
  `KubeForwardBackoff` (1, 2, 4, 8, 15, 30 s; the count starts over after
  a forward that ran 30 s; stopped after 8 in a row, saying so). It stops,
  saying why, when the target itself is gone (`svc/web is gone`), on a
  credential failure or a missing kubectl (no retry runs the exec plugin
  again), and when its context leaves the kubeconfig or names another
  cluster (`contextsChanged`) — a stopped forward's too: its context is
  forgotten, so Start Again can't take it to a cluster it never went to;
  Start Again and Edit read the context's class (production's red) and
  the process check again. A Service's resolve takes the first ready
  endpoint that has the port, not the first ready one. A run that was
  cancelled (stopped, edited, started again) and whose launch or read
  ends late changes nothing (`finish` checks `Task.isCancelled`): the
  task, kubectl and state are the new run's. `ManagedProcess.start`
  closes its process when the waiting task is cancelled, so a kubectl
  stopped before it says it listens ends then, not at the 30 s timeout.
  Stopped, edited, at quit
  (`KubeForwards.stopAll`, before `ManagedProcess.closeAll`) and with
  Kubernetes off, every kubectl is closed by its pid — never a pattern.
- **The local port** (`KubeForwardPortChoice`, pure): the remote port where
  it is free, else one at random in 30000–39999 (Quick Forward: always at
  random) — never one another forward has, or one something on this Mac
  holds (`ListeningPorts.isBound`), nor under 1024. The sheet
  (`KubeForwardDraft`, pure, and `KubeForwardSheetView`): the target's TCP
  ports (`KubeForwardPortOption`: a pod's containers', a template's, a
  Service's own) or one typed, the local port with Random, the address
  (127.0.0.1 unless changed; anything else is said to be reachable from
  other machines), https (what Open and Copy URL say); Edit changes the
  local end and starts kubectl again.
- **Where it shows**: the page's **Forwards** section (`KubeSection.forwards`,
  `9`: every forward of the app, its pod, state (`KubeForwardState`) and restarts; Open, Edit,
  Stop; Start Again and Remove for one that stopped), the pod's,
  Service's or Deployment's verbs and detail buttons (Port-forward… `f`,
  Quick Forward, Open Forward `o`), a pill in the pane header of the tab
  under the page when it started (`Tab.forwardPorts`, a `ListeningPort`
  with a `forward` origin, `KubeForwardPill` — `:L → <pod>`, its popover's Kubernetes and
  Stop), Tab Info's Listening, the browser column's empty page, and the
  palette (each forward, ↩ as `o`; Kubernetes Forwards). A pod's Overview
  gives each container its TCP ports (`KubeOverview.Item.ports`), each a
  button that opens Port-forward… on the pod with that port picked. Open
  is the browser column, as Docker's links open (`openDockerLink`). One
  for the app: a forward outlives its window and tab, not the app — so
  closing a tab with a running forward asks, whatever Settings ▸ General
  says (`TerminalWindowController.needsCloseConfirmation`,
  `runningForwards`), and says it keeps running on the page; quitting
  (and the last window's close) asks for any running forward and says it
  stops them.
- **Checked** (`KubePortForwardTests`, `KubeForwardsTests`,
  `KubeForwardPageTests`): the targets and their ports, the command line
  and its quoting, ready endpoints only, a named `targetPort`, a
  Deployment's selector and oldest ready pod, the backoff, the port
  choice, the sheet's checks; against the fake, a Service forwarded to
  its ready pod and started again on the new one after the old is
  deleted (the old process closed), kubectl exiting keeping the pod,
  the Service gone stopping it, can-i's no starting nothing, failures
  backing off then stopping, a credential failure not retried, a context
  gone or pointing elsewhere stopping its forwards, `stopAll`; the real
  launch through a stand-in that listens (ready on its line, the test's
  kubeconfig alone, closed by its pid, a port it can't listen on said);
  the page's `f`, the sheet, `o` and `9`.

**What opens through a forward** (`KubeOpen.swift` (pure),
`KubernetesPageModel+Open.swift`; analysis 3.8):

- **`o`** on a forward is the browser column of the tab under the page
  (`openDockerLink`): the page steps aside and the column takes the right
  slot (`RightSlot`) — the changes pane gives way and comes back when it
  closes; never a column of its own. That, and the terminal tabs `t`, `e`
  and `A` open, is Section 2's dock under the list. A forward's URL is the
  address kubectl listens on (`KubeForwardAddress.host`: 127.0.0.1 for
  loopback, `localhost` and 0.0.0.0, `[::1]` for IPv6) — never
  `localhost`, which a browser may try as ::1 first. **`o` on an Ingress**
  (`KubeIngressLinks`, pure; `ingressRef`, Open in Browser) is where it is
  reached: each rule's host — https when a TLS entry names it, a wildcard
  skipped, a regex path the root — else its load balancer's address; the
  first in the default browser, several asked. An isolated run records it
  (`kubernetesOpenedExternally`) instead of opening anything.
- **`d`** on a database pod (`databaseRef`, Open in Database Client on a
  pod whose detail read it): the image says which (`KubeDatabase.detect`, a
  `KubeDatabaseTarget`, by `DockerClient`'s table — postgres, mysql and mariadb, clickhouse, redis and valkey, mongo; an
  exporter beside it is a tool; Cassandra and the rest are said, with their
  client in a shell), the container's port (the image's, or the one it
  declares — unless that is a port the image speaks another protocol on:
  ClickHouse's native 9000/9440/9009, MySQL's X Protocol 33060,
  `KubeDatabase.port`), and where its user, database and password come
  from: each field an ordered list of sources (`KubeEnvValue`: written in
  the spec, a Secret's key by `secretKeyRef`, an `envFrom` `secretRef`'s
  key under its prefix *only if the Secret holds it* — `secretIfHeld` —,
  or elsewhere, never read), resolved against what was read
  (`KubeDatabase.resolve`, `KubeSecretValues`): a key a Secret read
  doesn't hold gives way to the image's next name (Bitnami's
  `POSTGRESQL_PASSWORD`), and MySQL's app user is taken only with its
  password, else root with root's — decided after the read. What the env
  takes from a Secret is asked about first — every time, naming the
  Secret and its keys (`KubeSecretWant`: `envFrom`'s as "whichever of …
  it holds"), production in its band's words — and Cancel starts nothing.
  Then a forward to that port — one running reused, else one started on
  the database's own port where it is free, after `kubectl auth can-i`,
  marked `forDatabase` — and once it forwards, the Secret read if the
  user said so (one GET, only the keys named kept, `KubeDatabase.take`,
  the rest of the answer dropped) and the Database client's form
  (`newDatabaseConnection`) filled in with 127.0.0.1 and its local port
  (`KubeDatabase.connection`); a password written in the spec is left to
  type. Nothing is saved or connected: the form does that, its password
  to the keychain only (`DatabaseStore`). The window's `databaseDraft`,
  which the scenarios read, holds the password only in an isolated run
  and only while the form shows (`presentSheet`'s `ended`).
- **A forward's API**: the first time a forward forwards on its local port,
  its server is asked for an OpenAPI document (`KubeForwards.probe`,
  `APIDiscovery.probe`: every usual path at once, 1.5 s each, 3 s in all) —
  not a production forward's, not `d`'s (`forDatabase`) nor one to a port
  where a server speaks no HTTP (`KubeForwards.nonHTTPPorts`: databases,
  caches, queues — ten requests there are ten bad handshakes, and MySQL
  counts them toward blocking the host), and only while the API client
  and its server discovery are on; turned on while forwards run, those
  are asked then (`probeForwarding`, on Settings' `changes`). One found (`KubeForwards.openAPI`, gone with
  the forward or its port) is offered, never imported unasked: the API
  panel lists it with what the checkout has (`APIWorkspace.forwardSources`,
  `importable`), and the Forwards row and the palette import it on a
  press (`importForwardAPI`: into the checkout's collection, its first
  request opened).
- **The palette** (`forwardPaletteItems`): Kubernetes: New Port-forward…
  (the sheet on the selected object, else the Services list saying what
  to pick), each forward (↩ as `o`), its Stop, and its API's import —
  each named by the address `o` opens (`KubeForwardSpec.hostPort`,
  127.0.0.1:<port>, as the Forwards list, the pill and the close warning
  say it); an open palette is restocked as forwards and their APIs
  change.
- **Checked** (`KubeOpenTests`, `KubeOpenForwardsTests`): an Ingress's
  links; the database detection (images, env names, `secretKeyRef` and
  `envFrom`, ports — a lone other-protocol port not taken —, what isn't
  spoken); an `envFrom` Secret holding only MySQL's root key or
  Bitnami's names resolved to those; the connection filled in, a
  password only from a Secret read on the user's word, never from the
  spec; only the keys named taken; a pod's connection saved keeps its
  password out of connections.json; the probe against a local server and
  bounded against a closed port; a forward probed once, not again on its
  next pod, forgotten with it, never on production or with discovery
  off, probed when discovery is turned on while it runs; a database
  forward never probed (the echo server sees no connection); `d` against
  the fake (one GET of the Secret when asked, none when not, the forward
  reused, Redis said, Cancel at the Secret's question starting no
  forward); the palette's items and what they do. The `kubernetes` scenario opens a forward in the browser column at
  http://127.0.0.1:<port> in the right slot, `d` on a postgres pod to the
  filled-in form (the Secret's one GET, nothing saved), a Redis pod said,
  an Ingress's host recorded, and the palette's Stop.

**A checkout's forward set** (K8S-N2: `KubeForwardSets.swift` —
`KubeForwardSet`, `KubeForwardSetPlan` and `KubeForwardSetOffer` pure,
`KubeForwardSetStore`, `KubeForwards`' `KubeForwardSets` — and
`KubeForwardSetView.swift`): the forwards a bound checkout needs, named
and kept in `Kubernetes/forward-sets.json` under the support folder (0600,
keyed by the checkout's real path; never the repository, no pod, tab or
pid). The rail's Forwards part saves the ones running for the binding
(Save as Set — the page's and the set's own, never another worktree's),
and Start forwards every entry with one press through `KubeForwards` (its
can-i, its resolving, its process check), each marked the checkout's
(`KubeForwardSpec.checkout`, kept across runs with K8S-G2's specs). The
plan decides first: one already up for this checkout or the page is
left; a local port another forward, another worktree's set or anything
on this Mac holds moves to a free one, saying who held it ("8080 is held
by shop-fix — on 31234 instead"); two entries never share a port;
production's entries are left to the page, where a forward is asked, as
Start All leaves them. Stop ends only the set's own; Forget stops them and
drops the set. A running entry offers its address: a database's port (or
one `d` opened) as a New Database Connection… in the Database form (the
password typed there), anything else as `<target>Url` in the checkout's
API environment (`addVariableToAPI`, asked, the rest of the `.bru` kept by
`BruFile`). Checked by `KubeForwardSetTests` and the `kubernetes`
scenario's `kubernetesForwardSet` (another worktree's forward holding a
port, the stand-in kubectl, the form and the environment file).

### Agents

**Ask Why** (`KubeAgentBrief.swift`, `KubeAgentBriefing.swift`,
`KubernetesPageModel+AskWhy.swift`; analysis 3.4): a failing pod or a stuck
rollout handed to an agent with what it needs to say why — Docker's Ask Why
(`DockerAgentBrief`), for Kubernetes. An Argo CD or Flux object that is
Failed, Blocked or Stuck has its own brief (A GitOps object's detail, below).

- **What is wrong** (`KubeTrouble`, pure): off a pod's object, its
  containers (init first) — `CrashLoopBackOff` (`OOMKilled` when its last
  end was the OOM killer), `ImagePullBackOff`/`ErrImagePull`/…,
  `CreateContainerConfigError`/`CreateContainerError`, one that ended with
  an error — then its phase (`Failed`, `Pending`); off a Deployment's, a
  rollout past its progress deadline (`KubeRollout`'s stuck) or fewer
  available replicas than wanted. The question an agent is started with
  is the trouble's ("Why does pod shop/worker-1 keep crashing
  (CrashLoopBackOff)?"). A list row says enough to offer it — a pod's
  Status failing or Pending, a Deployment not Available — and the
  detail's object, once read, says it exactly; else the verb is greyed
  with why ("pod/web-1 isn't failing: Running, 1/1 ready.").
- **The brief** (`KubeAgentText`, pure, every part bounded): always sent,
  the pod — where (the context, production said as such, read-only), its
  phase and reason, QoS, node, owners (`ReplicaSet … ← Deployment …`), its
  conditions that aren't True, each container's state, restarts and last
  terminated state with what its exit code means (`exitMeaning`: 1, 2,
  126, 127, 137 the OOM killer when `OOMKilled` else a kill — a liveness
  probe, a stop past its grace period —, 139, 143, 128 + a signal),
  resources, probes, its command (`maskArguments`) and env: a value whose
  name looks secret masked, a `secretKeyRef` or an `envFrom` Secret named
  — `DB_PASSWORD from Secret web-db, key password (not read)` — never
  valued; and how kubectl reads it. Then a chip each: its events (newest
  first, 15, each message bounded); the last 60 lines of the troubled
  container, and of one more that restarted or ended (`logTargets`) — its
  previous instance's (`previous=true`) when it restarted, 8 KB, the newest
  kept and a crash's one long line cut, not dropped — read with
  `limitBytes` (256 KB, `KubeClient.logTail`), of which the last 64 KB are
  taken apart (`KubeLogText.tail`: no part of a line kept where a cut went
  through it) and each line bounded before it is scrubbed
  (`KubeAgentText.bounded`), the brief saying when the server stopped at
  the limit; its owner's pod template — the last owner read that has
  `spec.template` (a CronJob's Job's) — as `kubectl get -o yaml` writes
  it (`pod-template-hash` out, `KubeAgentText.masked`: env through
  `KubeObjectStrip.maskingEnv`, every container's command and args, its
  probes' and hooks' `exec`, through `Secrets.maskArguments`), and, under
  a Deployment, its diff with the previous ReplicaSet's
  (`currentAndPrevious`: the revision the Deployment names, else the
  highest, and the one before; `lineDiff`, two lines of context; whether
  they differ asked of the templates, not their masked YAML — a masked
  value that changed, a rotated password, is marked "(changed)" and named,
  `markingChanged`); for Pending, the scheduler's `PodScheduled` message,
  what it requests (`requests`: the containers' summed, or the largest init
  container's; `KubeQuantity`), its node selector and tolerations, against
  each node's allocatable, readiness, cordon and taints (20 nodes, and
  what other pods request isn't counted, said). A Deployment's brief is
  its rollout as `kubectl rollout status` says it, its replicas, strategy,
  deadline, conditions and ReplicaSets, then its events, its newest
  ReplicaSet's (a FailedCreate — a quota — is there), that ReplicaSet's
  pods (by its `pod-template-hash`), the first failing one's containers and
  log, the template and the diff. The brief keeps where it is about
  (`context`, `namespace`) and its images; with a checkout bound to that
  namespace, `KubeAgentBriefing.withDeployedCommit` adds the deployed
  commit (3.2) as a part of its own (`deployedCommit`, `checkout`) — the
  images' SHA-shaped tag looked up in the checkout, nothing read from
  the cluster for it.
- **The reads** (`KubeAgentBriefing`): once, when asked — the object, its
  events, the logs, its owners (by discovery's kinds, else Kubernetes'
  own; an ownerReference naming a Secret never followed), a Deployment's ReplicaSets (one page of 50), the nodes (one page of
  50), its pods as rows only — every one a GET through the context's proxy
  (`KubernetesModel.client`), each given `readTimeout` (10 s,
  `KubeBriefRace`); one that fails or times out leaves its part out and
  the brief says what couldn't be read. **No Secret is read**: none is
  asked for, and a Secret asked about is refused before anything is.
- **Scrubbed**: every word through `Secrets` — the pod's and its
  template's env values that look secret and every URL's password
  (`Secrets.scrub`, the names the brief says anyway kept:
  `KubeAgentText.names`), then credentials in text
  (`Secrets.scrubCredentials`: PEM bodies, bearer and basic
  authorization, JWTs, AWS keys, a kubeconfig's `token`,
  `client-key-data`, `client-certificate-data`, `password`, an auth
  provider's `id-token`, `refresh-token`, `client-secret`…, env-style
  names with a prefix (`DB_PASSWORD=`, `GITHUB_TOKEN:`) — only spaces and
  tabs around the `:`, so a YAML block under `secret:` stays —, vendor
  tokens by their prefix (`ghp_`, `xoxb-`, `glpat-`, `sk_live_`…), and
  base64 or base64url blobs — 32 characters or more with upper- and
  lowercase and a digit, so a digest, a SHA, a uid or a path stays).
- **Asked from** `a` (on the list's one selected pod or Deployment, or the
  detail's), ⌘L over the page (`WorkspacePage.askAboutSelection`; lines
  picked in a log answer it themselves), a failing pod's Why in its row
  (Docker's Ask Why, a button), and Ask Why on the menu and the
  detail's buttons (a `ResourceVerb`). Production too: it only reads.
- **The sheet** (`presentKubernetesBrief`): the Ask Agent sheet with the
  question typed, the subject the fixed chip, the parts their chips, and
  the whole prompt shown before it is sent (`AskAgentModel.showsBrief`,
  updated as chips go off; no git diff chip, which the preview wouldn't
  show). The agents offered (`kubernetesBriefTargets`, ordered by
  `KubeBriefTargets`, pure): those in a tab of a checkout bound to the
  brief's namespace first — the brief's own checkout's leading: the
  selected tab's binding when it is bound there
  (`KubeBindingStore.binding(on:namespace:preferring:)`, `KubernetesActions.selectedBinding`;
  `k8s_why` prefers the calling pane's), else the first —, it has the code
  that failed —, then the selected tab's, then the window's others, then
  a new one in the bound checkout (else the selected tab's folder); Send
  types it, as every Ask Agent does, the page stepping aside.
- **Checked** (`KubeAgentBriefTests`): each failure kind off fixture
  objects, the exit codes, a container's env (a Secret named, a secret
  value masked), the template diff, Pending's requests and nodes, the
  bounds, the log targets; every scrubbing pattern and what isn't a blob,
  Docker's scrubbing unchanged; against the fake, a crash loop's brief
  with every section and its planted secrets out (the previous log read
  once, never followed), production said, Pending's nodes, a stuck
  rollout's ReplicaSet events, pods and diff, a pod that is fine and a
  Secret refused with nothing asked, a read that hangs left out in time —
  every test ending with only GETs and no `/secrets`; on the page, `a`,
  the greyed verb, the detail's button, a Deployment's from its object,
  production. The `kubernetes` scenario: on fake-dev's crash-looping pod,
  its row's Why drawn, `a` opening the sheet with the brief shown whole
  (its sections, the exit code's meaning, events, the previous log), the
  planted secrets out and a Secret's env named, the selected tab's agent
  first, read with GETs alone and no Secret — then Cancel, nothing sent; a
  pod that is fine saying why; ⌘L over the page; the detail's button; and
  on fake-prod the same, said production, reads only.

**Agents' tools** (`KubeMCP.swift`; analysis 3.5): the `k8s_`
group of the MCP server Claude Code gets from Overterm (`BrowserMCP`, as
Docker's `docker_` are), offered and answered only while
`kubernetes.agentAccess` is on (`Settings.kubernetesAgentAccess`, which
`kubernetes.enabled` off turns off too; the bridge serves while any group
is on, and follows `kubernetes.*` changes). Eight tools read; four write
where a context is writable for agents (Agents' writes, below):

- `k8s_contexts`: each context's name, class (production said as such),
  whether Overterm may write there and whether agents may, its namespace, kubectl's current one,
  the one the tools use unless told another, and a stopped proxy's
  reason — never a server, a user or a credential; scrubbed and bounded
  like every answer. Read from the
  kubeconfig files (`KubernetesModel.contextsForAgents`: the page's list
  while one shows, else the files read again, locally) — no cluster asked.
- `k8s_get`: a kind (any name `KubeKinds.resolve` takes: `po`, `deploy`,
  a CRD's plural) as the server's Table, one page of `limit` rows (100, at
  most 500) — rows only, `includeObject` as the page's lists ask, but
  Secrets across namespaces one namespace at a time with
  `includeObject=None` (`secretsAcrossNamespaces`, 100 namespaces at
  most): a row's metadata would carry a Secret's last-applied data —, with
  `label_selector` and `field_selector` sent to the server, `name` as
  `metadata.name=`, `filter` on the rows' text once each cell is
  scrubbed (else a row's being there would test a guess), `wide` for the
  `priority > 0` columns; printed as kubectl prints it, a NAMESPACE column
  across namespaces, cells cut at 200 characters, a cut list said
  (`KubeMCPText.table`).
- `k8s_describe`: one object's GET, as the YAML tab strips it
  (`KubeObjectStrip.shown`: managed fields and last-applied out, env that
  looks secret masked), said by its `KubeOverview` — facts, sections,
  rollout — then the pods its selector picks (rows, 30) and its events.
- `k8s_logs`: a pod's container (kubectl's default, else named; checked
  against the pod's), `tail` (200, at most 2000), `since` (`30s`…`1d`, as
  `sinceTime`), `previous`, read once — `limitBytes` 1 MB, the last 512 KB
  taken apart (`KubeClient.logTail`) — every line scrubbed with the pod's
  env, then `grep`: matched after scrubbing, so a secret can't be found a
  character at a time.
- `k8s_events`: a namespace's (or every namespace's) core Events, newest
  first — every page read (500 a page, 4 pages at most) before the newest
  are picked, since the server lists them in key order, and a list cut
  there says so —, `warnings_only` as `type=Warning`, or one object's by `name` (and
  `kind`, a pod's by default), at most 200.
- `k8s_why`: Ask Why's brief (`KubeAgentBriefing`) on a pod, a
  Deployment, or an Argo CD or Flux object (`k8s_gitops`), as one text — the question, the brief, each part; one that
  isn't failing says why.
- `k8s_rollout`: a Deployment's, StatefulSet's or DaemonSet's rollout as
  `KubeRollout` says it, its replicas, and its history — a Deployment's
  ReplicaSets, the others' ControllerRevisions (where served), the ones it
  owns, newest first: revision, images, ready, age, change-cause.
- `k8s_top`: usage as `kubectl top` says it (Usage, below).
- `k8s_metrics`: an object's usage over a range, as text (Agents' usage,
  below).
- `k8s_gitops` (`KubeMCP+GitOps`, gitops.md 6.1): Argo CD's and Flux's
  objects in the namespace or deploying into it, ranked on the section's
  ladder, one line each (`KubeMCPGitOpsText`: state, why, the revision
  applied and Flux's failed attempt, source, where, last error — every
  message the summary's, through 5.3, then `Secrets` again); `kind`,
  `failing_only`, `limit`. Read on demand: `pagedObjects` at 200 objects
  or 16 MB a kind, a kind refused across the cluster read where it lives
  — the bound held across those places (`KubeGitOpsBudget`), the places
  past it said, not read.
  `checkout: true` is what deploys the calling pane's checkout, on its
  binding's context only (refused unbound or naming another): the
  workloads' marks and their owners by GET (`KubePanelGitOps.readOwners`,
  the rail's P2), the rail's listing when `KubeGitOpsMatchCache` holds
  one, else off production `KubePanelGitOps.listing` at the agent's
  bounds, a kind's across all its namespaces (not kept), never on production; each match with the deployed
  sentence and Flux's attempted line (`KubeGitOpsReach`). Where no Argo
  CD Application here deploys them, Argo CD's apps read from their marks
  (`KubeMCP+Marks`, `kind: marks`, `state`; GitOps from marks, For agents,
  below). `k8s_why` takes
  an Application, ApplicationSet, Kustomization or HelmRelease too (G3's
  brief; `application` is Argo CD's even where another `applications`
  kind, app.k8s.io's, is served first). No GitOps write tool. `k8s_apply`
  is a write (Manifests in the editor, below). A name that isn't one of
  these is an unknown tool.
- `k8s_health`, `k8s_tree`, `k8s_helm` (`KubeMCP+PageFacts`, K8S-G10):
  what the page already worked out. Pages keep it in
  `KubernetesModel.pageFacts` (`KubePageFacts`, memory only) as they
  read it — the Overview's report (`KubeHealthSession`), each detail's
  tree (`KubeTreeSession.loaded`), Helm's live list with the charts
  opened revisions said — and the tools answer from it first, with its
  age and nothing read: only under five minutes old and of the same
  cluster and user (`sameCluster`), a report of exactly the scope asked,
  a Helm list of a scope covering it. Else one read of their own through
  the agent's proxy, the page's own code: `KubeHealthSession.read`,
  `KubeTreeSession.build` (Secrets by name from a Table), Helm's records'
  metadata. `k8s_helm` with `release` decodes one revision's record
  (`helmRelease`) and gives its values masked (`KubeHelmMask`, then
  `Secrets`) — never on production unless the person opened a release or
  a Secret there this session (`secretConsent`; an agent never grants it),
  never Tiller's. Text by `KubeMCPFactsText`, pure.

**Where**: the context the call names — one the kubeconfig doesn't have
is an error, never a fallback — else the page's selected one
(`KubernetesModel.agentDefaultContext`), and with none selected the call
names one: never the one the page would open on, which falls back to
kubectl's current context, often production; the namespace
named (`all` for every one) else the page's on that context, else the
context's own (`agentDefaultScope`); a tool that needs one namespace and
gets all says so. Before both comes the calling pane's checkout's
binding (`KubeMCP.binding(for:in:)`: the pane's tag — `BrowserMCP.handle`'s
`pane`, from the bridge's path — to its tab's checkout through
`KubeMCP.paneCheckout`, the windows' answer — its agent's folder read
again at the call's start while its window is off screen, `paneFollow` —,
then `KubeBindingStore`):
its context (`defaultContext`) and, on it, its namespace
(`defaultScope`), when the kubeconfig has that context; `k8s_why` adds
the bound checkout's deployed commit. Kinds are resolved
against the page's discovery only while the page's reading of the name is
the same cluster and user as the tool's (`knownDiscovery(of:)` with
`sameCluster` — the kubeconfig may change while the page is hidden), else
against the tools' own, kept five minutes per cluster and user. Every answer starts
with the context, production in capitals (`KubeBriefContext.said`).

**Reads, no Secret**: every read a GET through
`KubernetesModel.agentClient` — the context's proxy in a background slot
(never the page's), under the proxies' rules: a stopped context answers
its problem and starts nothing, an oidc sign-in waits its turn — each read
given `readTimeout` (30 s). A read-only context's socket refuses writes
anyway. A Secret (`sec`, `secret`, `secrets`) is listed and described from
its Table row alone — type, how many keys, age, with `includeObject=None`
for one — never GET, since that one GET is every value; Ask Why's brief
names a Secret's env, never values it. **Scrubbed and bounded**: every
answer through `Secrets` — the object's env (`KubeLogScrub.env`, its
template's too, the names said kept), every URL's password, credentials
and base64 blobs (`KubeMCPText.scrubbed`) — and cut at 60,000 characters
(a log keeps its end). A failure — a proxy's credential problem, the
server's — is said scrubbed.

**Checked** (`KubeMCPTests`, against `FakeKubeAPI` and a model of two
fictional contexts): each tool's answer; the default context and
namespace, another named, an unknown one refused with nothing asked; a
read on fake-prod; no selection with fake-prod current refused unnamed,
nothing asked; a Secret listed and described with no key and no value,
its alias, none asked for but as a Table, across namespaces each with
`includeObject=None` and its planted last-applied never seen; a token in
a cell not found by `filter`; events past a page read before the newest
are picked, a list cut said; logs scrubbed before `grep`;
the tool list exactly the eight reads with no writable context, a write
tool on a read-only context refused asking nothing, `k8s_secret` unknown; a credential
failure through the real `KubeProxies` answered scrubbed, the context then
stopped — the next call asks nothing and plans no proxy, `k8s_contexts`
says why; Kubernetes off; the setting taking the
group from `tools/list`, the instructions and the calls (a `Settings` of
the test's own) — every test ending with only GETs, no subresource but a
log, no Secret's object. `KubeMCPTextTests`: durations, names, the table,
the bounds and the scrubbing. The `kubernetes` scenario calls them through
the bridge's real HTTP endpoint at a pane's path, with that pane's token: the list
without a write tool, `k8s_get` on fake-prod, the page's context when none
is named, an unknown context refused, a Secret without its value,
`k8s_why`, an agent's write on production `agentWrites` doesn't name refused, only GETs; `kubernetes.agentAccess` off
taking the group from the endpoint's list and refusing a call (or, with no
other group on, the endpoint gone), and on again back in its `tools/list`.

### Writes

**Writes** (`KubeWrites.swift` (pure, and
`KubeClient`'s writes), `KubernetesPageModel+Writes`,
`KubeScaleSheetView`, `KubeNamespaceSheetView`; analysis Sections 2.2,
2.3, 2.4, 2.9, 2.15, 4 and 5):

- **Where** (rule 2): a writable context only — its `writable` flag in
  `kubernetes.contexts`, yes unless it says no, on every class
  (`KubeContext.isWritable`; nothing else decides). Production is
  writable by default: the owner decided (1.6.0) that whoever wants to
  fix something there may, with nothing to turn on first — the session
  switch it once had is gone. What stays is confirmation, not a lock:
  the red band ("each change asked, a destructive one by its name"), the
  access review, the `WriteConfirmation` naming the context and its
  kubectl, the name typed where rule 4 says. `writable: false` makes any
  context read-only — production included — and its socket then refuses
  every write too (`KubeProxyFlags`), so it stays doubly locked.
- **The proxies decide for every class** (`KubeProxies.update`): the
  model tells them the contexts on every read of the kubeconfig and the
  settings (hidden too, once told, and for the agents' reads), and from
  then on each proxy's flags and every write are worked out from that
  list, never the copy a request comes with — a session's stale copy (an
  attention watch's, a detail's) neither reopens a socket without the
  method filter nor flaps it, a write's copy must be `sameAccess` with
  the list's, and a name the list no longer has is read-only. A proxy
  whose context is gone, now reaches another server, cluster or user
  (`Entry.reaches`), or has the other flags is closed as the list comes,
  its metrics proxy too: kubectl read the kubeconfig when it started.
  Attention watches whose context changed start again on it
  (`KubeAttentionWatches.contextsChanged`).
- **Two locks before the socket**: `KubeClient.write` refuses unless the
  connection's context is writable, and `KubeProxies.sendWrite` refuses
  unless the proxies know it so (`KubeWriteRefused`); a read-only
  context's socket refuses writes anyway (`KubeProxyFlags`).
- **The verbs** (`KubeWriteVerb`, each offered where discovery says the
  kind takes it, `KubeWriteCheck.offered`): delete (`DELETE` with
  DeleteOptions, `propagationPolicy: Background`, the pod's own grace
  period), delete to recreate (`r` on a pod; its controller named from
  its metadata), force delete (grace 0, warned), remove finalizers (a JSON
  patch that tests the finalizers confirmed before removing them, warned),
  evict (`POST pods/{p}/eviction`; a PodDisruptionBudget's 429 said with
  its cause, never retried), rollout restart (kubectl's strategic merge
  of the template's `kubectl.kubernetes.io/restartedAt`), scale (a merge
  patch of the `scale` subresource), rollout pause and resume (a
  Deployment's `spec.paused`, as kubectl's strategic merge sets it —
  resume takes the field away), a CronJob triggered (`POST jobs`: the
  Job `kubectl create job --from=cronjob/…` makes — the jobTemplate's
  spec and labels, its annotations over
  `cronjob.kubernetes.io/instantiate: manual`, the CronJob as its
  controller with `blockOwnerDeletion`, as `metav1.NewControllerRef` sets it, named `<cronjob>-manual-<5>` within 63), suspended and
  resumed (a merge patch of `spec.suspend`, said as `kubectl patch
  --type=merge`), a node cordoned and
  uncordoned (`spec.unschedulable`), and a namespace made (`POST
  namespaces`, nothing but its name — a DNS label, `KubeNamespaceName`,
  checked in its sheet as the server would). Pause, suspend and cordon
  are states (`KubeWriteToggle`): what a row says of one — a CronJob's
  Suspend, a node's Status, which follow the watch (a Deployment's rows
  don't say paused; the detail's object is read only as it opens) —
  greys the verb that is so already with why; the key toggles, and the
  object read decides — the row may be behind it (the watch's
  coalescing, a watch stale after sleep). Patches and creates
  carry `fieldManager=overterm`. Keys: ⌫ delete, `r` restart (a pod:
  recreate), `+`/`-` by one, `=` the scale sheet (its field takes the
  keyboard as it appears, Return goes on to the confirmation), `p` pause
  or resume (a CronJob: suspend or resume), `s` trigger, `u` cordon or
  uncordon, `N` the new namespace's sheet; the rest are in the right-click
  menu and the detail's buttons (`ResourceActionBar`, delete as its red
  bin). ⌘K has New Namespace… and the selected object's writes that can
  be done now, each by the same path.
- **The guard path** (`KubernetesPageModel.write`), in this order: the
  class check (`KubeWriteCheck.rule`: refused with why on a read-only
  context; production is asked, never refused); the access review — a
  SelfSubjectAccessReview through the writable socket
  (`KubeAccessReview`, `KubernetesModel.writeAccess`: a minute per
  context, namespace and verb, asked as a row is picked so the menu is
  greyed with the cluster's own reason); a metadata-only read where the
  confirmation needs it (`PartialObjectMetadata` — a Secret's values are
  never read —, the scale subresource's replicas, the object whole for a
  state's field or a CronJob's template — `KubeClient.spec`, never a
  Secret —, or a namespace's contents counted from Tables of rows alone,
  `KubeNamespaceContents`: a row a kind with the server's
  `remainingItemCount`, a page of 500 only without one; its twelve
  kinds said as a lower bound, a 403 said as not allowed apart from a
  kind that couldn't be counted, and nothing said as none while
  discovery isn't known; a
  toggle read as so already is turned round, its review being the
  same; carried on as `KubeWriteFacts` — meanwhile the page says
  Checking…, and no other write starts (`writeChecking`): two triggers
  confirmed would make two Jobs); the confirmation in
  the window (`KubeWriteConfirmation`, `confirmKubernetesWrite`: the
  verb and object, the context and namespace on a line of their own —
  production's red on production —, the kubectl it equals, the
  warning; the sheet is `WriteConfirmation`, the one every write is
  asked with: DockerMCP's `allow` and the page's other asks too) with the object's name typed where rule 4
  asks — on production a delete, recreate or scale to 0; force delete,
  finalizers and a namespace's delete on every class — which the page
  checks (`accepts`), a wrong name sending nothing; the context checked
  once more as the button is pressed; then the request, its outcome said
  over the list or under the detail's buttons (`KubeWriteStatus`), the
  API's 403, 404, 409, 422 and an eviction's 429 in plain words
  (`KubeWriteOutcome`), the answer's body never kept. The list follows
  by its watch.
- **Checked**: `KubeWritesTests` (each verb against each class, the
  typed name, each request exactly, the review's attributes and answer,
  the confirmation's words, the outcomes; production writable by
  default, read-only only by its entry), `KubeWriteClientTests` (each write landing on
  `FakeKubeAPI` — which applies deletes, finalizers, merge and JSON
  patches, scale and evictions to its objects and its watches, answers
  access reviews from `deniedAccess` and a metadata-only GET, and records
  each write's body and content type — a read-only connection sending
  nothing), `KubeWritesPageTests` (no write before the review and the
  confirmation, Cancel, a refused review, a read-only context sending not
  even a review, production writable with no switch and the typed name,
  writes turned off while asked, every verb through the page),
  `KubeProxiesTests` (a `writable` change restarting the proxy without
  the method filter and back; production's proxy unfiltered unless set
  `writable: false`), `KubeWriteVerbsTests`
  (the other verbs' requests exactly, the trigger's Job, the kubectl each
  equals, their reviews and no typed name, states from an object or a
  row, a namespace's name, what its delete warns of) and
  `KubeWriteVerbsPageTests` (each through the page against the fake: the
  review before the CronJob is read, the Job made and owned, suspend and
  resume by the row, pause turned round by the read, cordon's
  SchedulingDisabled, the sheet's name checked, a name taken, a
  namespace's counts and typed name, fake-dev refusing each with nothing
  sent, production's switch checked again at the button). The scenario's
  `kubernetesVerbs` (`E2ERunner+KubernetesVerbs`) triggers, cordons and
  makes then deletes a namespace on `kind-fake` by the window's keys and
  sheets, and sees `fake-dev` refuse each.

**Writes in a tab** (`KubeTabWrites.swift` (pure),
`KubernetesPageModel+TabWrites`; analysis 2.4, 2.9, 2.15 and Section 5's
process table): a drain, a rollback and a debug container are kubectl in
a terminal tab — where evictions and what a PodDisruptionBudget blocks
show as they go, and `rollout undo`'s logic stays kubectl's — not
requests. `KubeTabWrite` is each one's words: `kubectl drain NODE
--ignore-daemonsets` (Drain in a Tab…, a node's), `kubectl rollout undo
deployment/D --to-revision=N` (Roll Back in a Tab…, a Deployment's: the
revision picked from the ReplicaSets it owns, newest first, each with its
images and age — `KubeRevision`, the current one never offered),
`kubectl debug -it POD --image=I --target=C` (`E` on a pod where the
server serves ephemeral containers; C picked when there are several) and
a node shell (`E` on a node; Node shells, below), `--context` and `-n`
always (a drain's `-n` is its tab's, harmless for a node), every word not
ours quoted for zsh. A pod's image is the context's `debugImage`, else
`kubernetes.debugImage`; a node's the context's `nodeShellImage` first
(`KubernetesModel.nodeShellImage`). Those only prefill the confirmation's
image field (`KubeWriteConfirmation.image`, `WriteConfirmation.imageField`):
what it says when the button is pressed comes back with the typed name
(`KubeWriteAnswer`), is checked as the docker CLI reads a name
(`KubeTabWrite.image(from:)`, `DockerImageReference` — no space, no
leading `-`); one that isn't an image runs nothing. Another image than
the one shown is asked again — a new confirmation with that image's exact
line, its name typed again on production — so the line confirmed is
always the line that runs (`KubeTabCommand.with(image:)`, quoted). The
setting stays the default.
One path (`runTabWrite`), as the page's writes: the process class check
(`KubeProcessCheck`: refused on every read-only context — each is
`KubeProcessVerb.writes` —, a node's debug also needs the context's
`nodeShell`; a debug container and a node's debug are shells, refused
where the context's `shells` is off); the access review of what the command does
(`KubeTabWrite.accesses` through `writeAccess`: patch nodes and create
pods/eviction cluster-wide; patch deployments.apps; patch
pods/ephemeralcontainers and create pods/attach; create pods); what it
needs read; the confirmation (`KubeTabWrite.confirmation`, a
`KubeWriteConfirmation` without a request verb: the context and
namespace, what happens, the command the tab runs) with the name typed
where rule 4 says — a drain, rollback or debug container on production,
a node's debug on every class (decision 20) —; the class check once more
against the context as it is at the button, which must still be the
cluster, user and class reviewed (`KubernetesModel.sameAccess`: the tab's
kubectl reaches it by name); then `KubeCommands.command(_:in:)` —
which builds nothing the check refuses — typed into a new tab pinned to
the context (`runKubernetesCommand`), recorded instead in a scenario.
Checked: `KubeTabWritesTests` (each line, quoting, every read-only
context refusing each, typed names, the confirmation's words, the
reviews, which kinds, the revisions) and `KubeTabWritesPageTests`
(reviewed then asked then typed, a read-only context sending not even a
review, a refused review, a revision picked, `E`'s container, a wrong
name, writes turned off and the kubeconfig pointing the name elsewhere
at the button running nothing). ⌘K lists them beside the page's writes
(`Kubernetes: Drain node N in a Tab…`).

**Agents' writes** (`KubeMCP.write`, `KubeAgentWrites`; 3.5,
rule 10): `k8s_restart`, `k8s_scale` and `k8s_delete_pod` work only on
a context `kubernetes.agentWrites` names (empty by default: agents only
read) and writable for agents — a local one not set `writable: false`,
a remote or production one only where its entry sets `writable: true`
(`KubeAgentWrites.refused`: a person may write wherever the context
isn't set read-only, the owner's decision; for agents the explicit flag
stands where production's session switch stood, so their reach didn't
grow); `tools/list` offers them while the setting
names any context — by the setting, not the contexts' state at the
list, which MCP isn't told of again (an agent started before a name was
added needs a restart) — and `k8s_contexts` says where they work. A call goes the page's way: the class check
(`KubeWriteCheck.rule`), the access review through the context's
socket, the replicas read for a scale, the confirmation
(`KubeWriteConfirmation.make`) asked in the calling pane's window — "An
agent asks, in <context · namespace>: …", the sheet `WriteConfirmation`
with Allow and Don't, all of it shown, the name typed where rule 4 says
—, the contexts read again and every check repeated (writes turned off,
`agentWrites` changed or the kubeconfig pointing the name elsewhere
while it asked stop it), then one request (`KubeWrites`) through
`agentClient`. Declined, a wrong name, refused: an error to the agent
and nothing sent. An isolated run with no window answers no.
`KubeMCP.askOverride` answers in tests. Checked: `KubeMCPWritesTests`
(where agents may write, the tool list by `agentWrites`, a writable
context it doesn't name refused, every tool asking first and a refusal sending nothing, a
scale reviewed then landing, production's typed name, a refused review,
a change while asked); the scenario's `kubernetesTabWrites` and
`kubernetesAgentWrites` (`E2ERunner+KubernetesTabWrites`): a drain
refused on fake-dev and recorded on kind-fake after its review and its
sheet, a rollback's revision picked, `E`'s debug container; through the
bridge's endpoint no write tool and `k8s_scale` on kind-fake refused
until `agentWrites` names it, then asked in the window (the runner
answers) and landing on the fake, a declined delete sending nothing, and
fake-prod's writes refused to agents until `agentWrites` names it and
its entry sets `writable: true`, then its name asked.

### Manifests in the editor

**Manifests in the editor** (`KubeApply.swift` (pure),
`KubeManifestSession.swift`, `KubeManifestViews.swift`,
`KubeResourceBuffer.swift`, `KubeResourceYAMLView.swift`,
`KubernetesPageModel+Edit`, `EditorViewController+Kubernetes`,
`KubeMCP+Apply`; analysis 2.8, 3.3, decisions 11 and 30):

- **A resource's YAML is one buffer** (`KubeResourceBuffer`, one per
  object in `KubernetesModel.resourceBuffers`, `KubeResourceBuffers`):
  the detail's YAML tab *is* the editor — an embedded
  `EditorViewController` (`embedded: true`: no tabs, no breadcrumb, the
  page's `yamlEditor`, `KubeEmbeddedEditor`) showing it — and `y` (a row,
  the detail, its Open in Editor) opens the same `EditorBuffer` in the
  window's editor (`adopt`), so both show the same edits. Two editors
  share a buffer's `NSTextStorage`: each moves its own layout manager
  between storages (`attach`, never `replaceTextStorage`, which would
  drag the other editor's along), and the storage's delegate is the
  buffer's `EditorStorageRelay`, which notes an edit once and tells every
  editor showing it. Its text is `forEditing`'s (managedFields, status,
  the last-applied annotation, resourceVersion, uid, timestamps stripped;
  a Secret's values and secret-looking env masked), its resourceVersion
  kept beside it (`KubeManifestEdits.register`, sent with the apply).
  Never a file: `EditorDocument.loadVirtual` (no read, no write, no
  language server, no git gutter, nothing in the session), ⌘S refused
  (`unsaveable`), and its edits count as unsaved — the tab's dirty dot is
  the resource's (`setVirtualEdited`: undone back to the cluster's text,
  no dot in either editor), closing the tab with them asks (Discard
  Edits), and the window's close and the quit name them wherever they
  were typed (`unsavedNames(everyWindow:)`: the editor's, the detail's,
  and — the last window, or quitting — every one `KubeResourceBuffers.edited`
  keeps). Held while the detail shows it or an editor's tab has it, kept
  while it has edits (they are nowhere else; the detail leaving them
  says so, `keptEdits`), dropped otherwise; a closing window lets go of
  its editors' (`releaseResources`). While it shows (the YAML tab on
  screen — `updateYAMLReading` — or the active tab of the window's
  editor while that is on screen: its pane open, no page over it, the
  window visible — `isOnScreen`, `updateEditorOnScreen`) it follows the
  object: one watch by `metadata.name`, each change read whole; a follow
  that ends (the proxy closed, the socket reopened) or couldn't start
  starts again with a backoff while somebody still shows it. Without edits a change
  replaces the text quietly; with edits it is held (`clusterChange`) for
  the bar's banner — Reload, Diff against it — and never written over
  them (`KubeResourceBuffer.rule`, pure). A Secret is never followed: it
  is read on Show (the detail's stripped read) or `y` (asked once a
  session on production), only its masks kept — the buffer goes with
  Show's values unless it has edits, and after an apply the values typed
  in clear (a Secret's, a secret-looking env's) are masked again in the
  buffer and its undo dropped (`KubeResourceBuffer.masked`). On the page the diff
  shows in the tab, in place of the text (`showsDiff`): the right-hand
  pane is under it. The bar (`KubeManifestBar`) adds the banner, Revert
  while it has edits, and why Apply is greyed on a read-only context.
- **What gets the bar** (`attachManifest`, where a `.sql` file's console
  sits; over the text in the YAML tab): a resource's YAML (above). A YAML file of a
  checkout's with `apiVersion:` and `kind:` at the top
  (`KubeManifest.looksLikeManifest`), or `kustomization.yaml` — its folder
  rendered by `kubectl kustomize` (`KubeKustomize`: the planner's kubectl,
  `KUBECONFIG=/dev/null`; files only, Section 5 starts it on every class) —
  the saved files, so refused while one in its folder is unsaved, and
  labelled so.
  A copy's context and namespace are fixed; a file picks a context (the
  page's at first), an object without a namespace going to the page's
  namespace there.
- **Diff with Cluster** (`KubeManifestRun.diff`): each object resolved at
  its own apiVersion (`refs`; discovery holds each group's preferred
  version, so another one the manifest names — `autoscaling/v1`, a CRD's
  older one — is read from its own list, `served`), its live
  object (a GET; 404 is a create), then on a writable context a
  server-side apply with `dryRun=All` (`PATCH`,
  `application/apply-patch+yaml`, `fieldManager=overterm`, the body JSON —
  which is YAML — forced as `kubectl diff --force-conflicts`, since a dry
  run takes nothing). A read-only context sends nothing, and a refused
  dry run (RBAC's 403, `KubeWriteRefused`, a webhook's 400 "does not
  support dry run") falls back too — an admission's denial is shown as
  the error, never as a client-side diff: the file merged over
  the live object here (`clientSide`, a Secret's stringData folded),
  labelled "client-side: defaults and admission not applied" with why.
  Both sides stripped and masked together (`KubeManifestDiff.masked`): a
  Secret's `data`/`stringData` `***`, changed `*** (before)` / `***
  (after)`, a secret-looking env value `••••••` the same way paired by
  name; a value still masked in the file stands for the live one for the
  diff only (`KubeApplyCheck.unmasked`, in memory); what an apply sends
  is each item's own `sent` object — an env value still masked as `y`
  masked it given back the live entry's value of the same name in the
  same container (`restoringEnv`, in memory, never a Secret's). A unified diff
  (`LineDiff.blocks`) per object in the right-hand pane's ⎈ tab
  (`RightPane.manifest`, `KubeManifestPane`), the fields other managers
  own named first (`KubeFieldOwners`: managedFields' paths against what
  the dry run's result changes, for objects whose diff isn't empty — a
  checkout's list without the server's defaults changes nothing —
  "Helm manages this…", "Argo CD manages this;
  your change will be reverted", Flux's two controllers; their labels too).
  A production Secret's values are read for a diff after the once-a-session
  ask Show uses. Another context picked while it works drops its answer
  (the picker is off meanwhile).
- **Apply** (`runApply`, a step of its own): the class check
  (`KubeApplyCheck.refused`: writable contexts only, production too —
  nothing turned on first, the owner's decision —; never forced there), the manifest read once — the diff confirmed and the objects sent
  are that text's —, a Secret's masked values refused before anything is
  read (`maskedBeforeReading`; retyped — a key Overterm's own apply owns,
  `KubeFieldOwners.overterms`, is never offered for taking out, since
  leaving it out removes it), the access review (`patch` the kind;
  `create` for a new object) through the context's socket, a fresh dry
  run of those objects, an env mask the live object couldn't give back
  refused, the confirmation (`KubeApplyConfirmation`: the context and
  namespace, the dry-run diff, the owners, `kubectl apply --server-side
  --field-manager=overterm -f …`, the name typed on production), the
  context checked again at the button (`sameAccess`), then each item's
  `sent` PATCHed to its own ref with the resourceVersion a copy was opened at. A 409's
  `FieldManagerConflict` causes become `KubeApplyConflict.fields` — said
  with each manager and field, Force… (`force=true`, asked again) offered
  off production —, one without them `.changed`: Replace… applies without
  the old version, asked again. The diff is read again after an apply.
- **Agents** (`k8s_apply`): the same path where `kubernetes.agentWrites`
  names a context writable for agents — on production
  `applyOnProduction` too (`KubeApplyCheck.refused(agent:)`) —,
  no Secret (rule 10: refused before anything is read, so its "no change"
  can't say whether a guessed value is right),
  the dry-run diff and owners in the window's confirmation, never forced
  (a conflict is reported). An object without a namespace goes to the
  one named — `a,b` refused — or, with several shown and none named, is
  refused as every one-namespace tool's call is (`oneNamespace`).
- **The fake** serves a kind at a second version (`serve(_:alsoAt:)`,
  listed after the preferred one) and server-side apply: `fieldManager` required, a create
  when absent, a stale resourceVersion's 409, other managers' fields
  (`setManagedFields`) a 409 naming them unless forced, `dryRun=All`
  keeping nothing.
- **Checked**: `KubeApplyTests` (the manifest read, the requests, stripping
  and masking, owners, a 409 read, production's rules, the confirmation)
  and `KubeApplySessionTests` (against the fake: the dry run changing
  nothing, read-only and refused diffs client-side sending nothing, a
  Secret's values never shown, production's Secret asked once, a
  kustomization rendered, review then confirmation then apply, Cancel and
  a refused review sending nothing, a conflict then Force, Replace, masks
  refused, a person's Apply on writable production with no setting, an
  agent's there only with `applyOnProduction`, the typed name, `k8s_apply` and its refused Secret, an edit during the review not
  sent, a non-preferred version, `y`'s env mask applied untouched, a
  context picked mid-diff, a kustomization's unsaved file, a webhook
  without dry run and an admission's denial, the copy never saved;
  `KubeResourceBufferTests`: one buffer for the tab and the editor, the
  banner rule and the follow over the fake, the follow started again
  after its stream ends or once there is a client, the window editor's
  follow only on screen, one dirty state for both editors, read-only
  greying, a Secret masked, never sent masked and masked again after its
  apply); the scenario's `kubernetesApply`
  (`E2ERunner+KubernetesApply`): the YAML tab's editor followed quietly,
  then the banner over its edits, `y` showing the same buffer (followed by
  the window's editor only while uncovered), never saved by ⌘S, closing
  the `y` tab with edits asking (Cancel keeps them, Discard reverts both),
  edits typed only in the detail's tab said kept and asked about by the
  window's close, the dry run and its
  diff drawn, Helm named, the 409 shown, Force landing, a checkout's
  Secret diffed masked, a kustomization through the stand-in kubectl,
  fake-dev client-side sending nothing, and Apply offered on writable
  fake-prod with nothing turned on, its name typed (an agent's only with
  `applyOnProduction`).

### Helm

**Helm releases** (`KubeHelm.swift` (pure), `KubeHelmSession`,
`KubernetesPageModel+Helm`, `KubeHelmView`; analysis 2.12, Section 4's
Helm releases, rule 9): the page's Helm section (`8`, the palette's
Kubernetes Helm Releases) lists the releases of the context and namespace
shown with no `helm`, from Helm's own records — a Secret of type
`helm.sh/release.v1` per revision (`HELM_DRIVER=secret`, the default), a
ConfigMap (`configmap`), Tiller's ConfigMaps (`OWNER=TILLER`, Helm 2:
listed only across all namespaces, cluster-wide, since they sit in
Tiller's namespace and say no other — the row says it is Tiller's) —
by their metadata alone: `KubeClient.helmRecords` asks with
`as=PartialObjectMetadataList` and no fallback (a server that couldn't
would send every record's data), `labelSelector=owner=helm` and, for
Secrets, `fieldSelector=type=helm.sh/release.v1`, paged. A record's labels
(`name`, `status`, `version`, `modifiedAt`; Tiller's uppercase) — else its
name, `sh.helm.release.v1.<name>.v<revision>` — make a `KubeHelmRecord`;
a release (`KubeHelmRelease`) is a name's records, newest first. Listed
when the section shows, on Refresh and with another context or namespace
— not watched. The chart and app version aren't in the labels: the list
says them once the release was opened (`charts`, names and versions only).
Opening one (a click, ↩) is the one GET of its latest record — or of a
revision picked in its History — through the proxy (`helmRelease`), and
reading it is reading a Secret: on production the session's first asks,
naming the context (`KubeSecretConsent`, shared with a Secret's Show).
It is decoded on a queue of its own, one record at a time, never on a
Swift-concurrency thread (`KubeHelm.decodeOffPool` over
`KubeHelm.decoding`; cancelled, it stops between steps) (`KubeHelm.decode`: the API's
base64, Helm's base64, then gzip — inflated with Compression, capped at
32 MB decompressed — or plain JSON for old releases; Tiller's protobuf is
said, not read) and masked at once (`KubeHelmMask`); only the masked
`KubeHelmDetail` stays, whose description names the release alone.
Values — the user's (`config`) and the computed ones (the chart's
defaults with the user's over them, a `null` taking one away, Helm's
coalesce) — have a string under any secret-looking key on its path
(`Secrets.isSecret`: password, token, key, auth…), a number under one,
and a secret-named env entry's value — strings and numbers — as `***`, and credentials in other
text taken out (`Secrets.scrubCredentials`, a URL's password). The
manifest is read document by document (its `# Source:` lines kept) and
each shown as `KubeObjectStrip.shown` shows an object (a `*List`'s
items each so) — every Secret's
`data` and `stringData` `***`, env values by name — with credentials out
of every string; a document that can't be read whole is left out and
said, since it couldn't be masked. Notes and descriptions are scrubbed.
Tabs: Overview (status, revision, chart, app version, description,
deployed), History (each revision, its status and age; its description
once read, kept only while that release stays open), Values (user-supplied or computed), Manifest, Notes — each
copyable as shown, masked. What was read goes when another release or
section opens, the context or namespace changes, or on Esc; the page or
its window hiding leaves it open saying so, with Read Again. A Secret
list the cluster refuses (403) is said in plain words — releases can't
be read here because Secrets can't be listed — with `helm list
--kube-context C -n NS` to copy and Terminal in This Context
(`KubeHelmLine`, pure, always `--kube-context` and `-n`); ConfigMap
records still list. A storage whose list fails otherwise (a 5xx, a
timeout) while another's lists is said over the list (`unlisted`), with
Refresh, so the rest isn't taken for all of them. While the section shows, ↑ ↓ move along the
releases, ↩ opens, Esc closes, `k` copies `helm status`, ⌫ uninstalls (below); the sections,
`n`, `c`, `:` and `0` stay the page's, and a kind's verbs do nothing.
Nothing of a release is logged, written or given to an agent: there is no
Helm tool. `FakeKubeAPI.addHelmRelease` writes records in Helm's own
encoding (`KubeHelm.encode`) and the fake answers
`as=PartialObjectMetadataList` lists; `KubeHelmTests` decodes members
made by the system's gzip, and the `kubernetes` scenario checks a
release's values masked and a forbidden Secret list degrading.

**Two revisions compared** (K8S-G5; `KubeHelmSession.compare`,
`KubernetesPageModel.compareHelm`/`diffHelmWithPrevious`): each History
row has Diff with Previous (±: that revision against the one kept before
it — `KubeHelmRelease.previous(of:)`, a pruned number passed over; the
oldest kept against nothing) and, on a row not shown, Compare with Shown
(⇄: that revision against the one open, the older first). Both records
are read then, one GET each (`KubeClient.helmInputs`, decoded off the main
thread), and diffed as a workload's History diffs two Helm revisions —
`KubeTimeline.helmChange`, shared with it: the user's values masked
together (a secret that changed `*** (before)` / `*** (after)`), then the
manifest object by object (`KubeHelmUpgrade.diff`'s masking) — and only
the masked `KubeChangeDiff` goes to the changes pane; the raw records go
with the task. Another comparison, the release closing or the page hiding
cancels one under way (`drop`). On production the release's own read was
the session's ask (`KubeSecretConsent`); `compareHelm` asks again only if
it wasn't. No "newer chart version" badge: it would rest on a repository
cache whose age the app can't tell. `KubeHelmCompareTests`, and the
`kubernetes` scenario's Helm part.

**Helm writes** (`KubeHelmWrites.swift` (pure),
`KubernetesPageModel+HelmWrites`; analysis 2.12, Section 5, decision 15):
a release rolled back to a revision of its history, or uninstalled, is
`helm` in a terminal tab pinned to the context, as drain and `rollout
undo` are kubectl in one (Writes in a tab, above) — never a request of
Overterm's, and never a chart browser, an install or repositories.
`KubeHelmWrite` is each one's words: `helm rollback NAME REVISION` and
`helm uninstall NAME`, `--kube-context` and `-n` always, every word not
ours quoted for zsh, and before `helm` `KubeHelmWrite.prefix`: `env -u`
helm's kube settings that would send the write to another server or
identity (`HELM_KUBEAPISERVER`, `HELM_KUBETOKEN`, `HELM_KUBEASUSER`…: the
user's rc files run after a pinned tab's environment is set, so only the
line can be sure) and the driver always said (`HELM_DRIVER=secret` or
`configmap`, whatever the shell exports); a Helm 2 (Tiller) release is refused, and so
is a name helm wouldn't give a release (`isReleaseName`: DNS-1123, at
most 53) — the name goes before the flags, and quotes don't keep `-x`
from being a flag to helm. Both
conform to `KubeTabCommand` with `KubeTabWrite`, so they take the same
path (`confirmTabCommand`): the process class check (`helmRollback`,
`helmUninstall` are `KubeProcessVerb.writes`: refused on every read-only
context — any class set `writable: false`); the access review
through `writeAccess` — the release's records (create and update
secrets for a rollback, update and delete for an uninstall; configmaps
for that storage) and, when the release was opened and its masked
manifest read, the kinds it names that the server serves, patch or
delete, at most eight (`KubeHelmWrite.resourceAccesses`; a manifest is
never read only for this); a rollback's revision picked from the history,
newest first, the latest never offered, nine at most — every earlier
one helm keeps by default (`KubeHelmWrite.choices`) —, or the one its
History row's button names, any kept one but the latest
(`canRollBack`); the confirmation naming the context
and namespace and the helm the tab runs, the release's name typed for a
rollback on production and an uninstall on every class (rule 4); then
the command typed into a tab whose `KUBECONFIG` is the pin then exactly
Overterm's files (`runKubernetesCommand`), recorded in a scenario. The
opened release's header has Roll Back and Uninstall (`helmWriteVerbs`,
`ResourceActionBar`), its rows the same in their menu, ⌘K both, each
greyed with why; ⌫ and ⌘K act on the row highlighted, else the one
opened (`helmPicked`) — ↑ ↓ move the highlight off the opened release. Checked: `KubeHelmWritesTests` (lines, quoting, the
driver, every read-only context refusing both, Tiller, typed names, the
confirmation's words, the reviews, the manifest's kinds, the revisions)
and `KubeHelmWritesPageTests` (reviewed, picked, asked, typed; an opened
release's kinds reviewed; ⌫'s uninstall and a wrong name; a read-only
context sending not even a review; a refused review; production's typed
name and writes turned off at the button); the `kubernetes` scenario's
`kubernetesHelmWrites` (`E2ERunner+KubernetesHelmWrites`): refused on
fake-dev, both recorded, not typed, on kind-fake; on fake-prod refused
while its entry sets `writable: false`, then, writable with no switch,
the name asked.

### Usage and the Overview

**Usage** (`KubeMetrics.swift` (pure), `KubeMetricsMonitor`,
`KubernetesPageModel+Metrics`; analysis 2.11, decision 16): the Pods and
Nodes lists have CPU and Memory columns before Age, from metrics.k8s.io
as `kubectl top` says them (millicores, Mi; a pod's containers summed, a
node's with its share of allocatable — the NodeList's
`status.allocatable`, read with the first sample and every
`allocatableEvery`th, since a Table row doesn't carry it). `KubeQuantity`
reads the API's quantities (`n`, `u`, `m`, `Ki`…`Ei`, `k`…`E`, an
exponent; never `nan`, `inf` or hex). The model's `KubeMetricsMonitor`
polls only what a page on screen shows (`want`, per page: the pods list,
the nodes, the Overview's totals) where the model says (`updateMetrics`:
the context, the namespace, the list's label selector), every `interval`
(15 s; metrics-server samples every 15 s and keeps no history) — the last
answer, and Overterm's own ring of the samples taken while shown
(`KubeUsageRing`, metrics.md 4.1; pure, in memory only), keyed
(`KubeUsageKey`: the cluster, a node, a pod, a container, a workload's
or a namespace's pods summed per poll) by metrics-server's own stamp —
one that didn't move is dropped, a stretch past 2.5 intervals kept as a
break — in two populations: a list's rows (the pods', the nodes', the
cluster's) keep the raw tier only — a node's row the whole 15 minutes
(`rawLimit`, for the Nodes list's strip), a pod's row and the cluster's
the last 40 points (the Overview's sparkline its 10 minutes) — and are forgotten when their row isn't sampled or the
list stops (a key both populations hold is read from the one asked
for: a node's row the list's, so a closed tab's old samples never stand
in for the row's fresh ones); a detail's keys keep two tiers (raw, 15
minutes; one-minute min/mean/max buckets, 6 hours), at most 200 by least
recently fed, each forgotten an hour after it was last polled (decision
1: coming back to a pod shows what was sampled before, the time away a
gap). Points are an `Int32` second and `Float32` values, the whole under
6 MB as malloc counts it (`bytes`: the arrays' capacity, kept at their
bound, each key's slot and names, a sum's members; list rows given up
first, the shortest first). A poll's sample is merged off the main
thread over a copy and assigned whole (`record`; merged again if the
ring changed meanwhile). The ring belongs to the last context shown
(`last`): a page hidden, the window occluded, keeps it — it is dropped
only when another context is shown, on a credential failure, and at
quit. It draws the sparklines (`KubeSparkline`) in a
pod's detail and the Overview. A detail polls its own object
(`wantDetail`, `KubeMetricsDetail` → a `KubeMetricsTarget`: a pod's
PodMetrics, a node's NodeMetrics, an HPA's autoscaling/v2 object read as
`KubeHPAStatus` — that one needs no metrics-server — or a workload's or
namespace's pods into their sum), at most `maxDetailTargets` (3) a
context, a fourth replacing the oldest; a pod's detail Overview does
today, whatever the list beside it shows. A 403 (`KubeAPIError.isForbidden`)
is said once in its own words (`KubeMetricsTarget.refusal`: "metrics-server
answered 403: you can't list pods.metrics.k8s.io in shop.") and the
target isn't asked again until the context changes or `retry` — never
every 15 s, nor at each show; Try Again beside the sentence (the page's
note, the detail's usage, the Overview) is the model's `retry`, for an
RBAC grant that changes no credentials. Of a pods target's several
namespaces each read is its own (`KubeMetricsTarget.pods` →
`KubePodsRead`): a namespace refused is left out and named
(`KubeMetricsSample.refusedReads`, "… in locked."), its pods' cells a dash
saying so, the others' usage standing; not asked again either; only when
every read is refused is the target (past the cap, the read across the
cluster: "across the cluster"). Whether there is a metrics-server is discovery's
to say (`KubeMetricsAvailability`): absent (EKS by default) or down
(`Stale`, a 503), the columns stand with a dash and why (`KubeUsageCell`), and nothing is
asked — no error; the context's `metrics` (`auto`, `metricsServer`,
`none`, `prometheus`) at `none` takes the columns away and
asks nothing; Prometheus is opt-in, below. A read that fails leaves the last sample, aging, until it
is older than `staleAfter` (three reads): then a dash, never a stale
number shown as current (each failed read publishes, so the cells look
at its age again); the header says why there is none, or the sample's
age once it is old. A credential failure ends the polling (no retry runs
the plugin again) and drops the sample at once, keeping why — nothing
more would age it; a page asking again doesn't start it, only another
context, namespace, selector or availability, or the model's `retry`
after a sign-in (`KubeMetricsMonitor.retry`). The list shows raw usage:
its Table rows carry no spec, so the percentages of requests and limits
are the pod's detail's, and a node's share is of its allocatable. Sorting by CPU or Memory sorts by the
numbers; CSV has the cells as drawn. A pod's detail says its containers'
usage against their requests and limits (`KubeContainerUsage`, from its
one GET and the pod's own sample, else the list's), red within a
tenth of its memory limit. `k8s_top` (agents', `KubeMCP+Top`) is the
same reads: a namespace's (or every) pod, a pod's containers, the nodes
with their share — sorted by cpu or memory, bounded (20, at most 200),
scrubbed, saying when metrics-server sampled; without one it says so,
asking nothing more. The fake serves PodMetrics and NodeMetrics
(`setPodMetrics`, `setNodeMetrics`, stamped as served unless given a
time, so the stamp advances as metrics-server's does; `forbidden` takes
`pods.metrics.k8s.io` for that group alone, `pods.metrics.k8s.io@locked`
for that group in one namespace) and a cluster without
metrics-server (`metricsServer = false`); `KubeMetricsTests`,
`KubeUsageRingTests`.

**The Overview** (`1`; `KubeClusterOverview.swift` (pure),
`KubeClusterOverviewSession`, `KubeClusterOverviewView`; analysis 2.1,
2.3, 2.10, 3.9's spirit): health at a glance for the context and
namespace shown, read only while the section shows on a page on screen —
every follow ends when another section shows or the page hides, and
what was read goes. It follows, rows only as the lists do: the pods of
each phase (`fieldSelector=status.phase=…`, five lists kept live, so the
counts are the server's phases, not a guess from a Status cell — the
fake, as the server's watch cache, sends DELETED and ADDED as a change
leaves or joins a selector), Deployments, StatefulSets, DaemonSets and
Jobs with their metadata (`KubeListOptions.metadata`: `includeObject=
Metadata` in one namespace too, for their labels; a row keeps only its
`app.kubernetes.io/…` ones), the nodes, and the Warning events
(`type=Warning`). It shows what fails first — pods failing and why (a
Failed or Unknown phase, a failing reason), workloads not ready
(`KubeWorkloadState`: Ready `n/n`, a DaemonSet's Ready against Desired, a
Failed Job), nodes not ready, the last hour's warnings newest first —
each a link to its detail (`openFromOverview`), under the server's
version and node count; then the cluster's CPU and memory against its
nodes' allocatable (the monitor's nodes sample) and over time — X1–X4,
sampled while it shows or from Prometheus (The Overview's usage, under
Prometheus below). The pods' requests and limits against
allocatable come from Prometheus where the context opts in (every pod's
spec is a whole-object list, which the Overview's rows avoid; Prometheus
has them as series — Prometheus, below);
the counts per kind and pods by phase, each a link to its list; and the
Applications (`KubeApplications`): workloads grouped by namespace and
`app.kubernetes.io/instance` (else `name`) into applications, those by
`part-of` into systems, the unlabelled counted. A part the cluster
refuses (RBAC on events) is said; the rest stands. The list's verbs are
no keys there; the page's are. The sidebar counts what fails beside it;
the palette has Kubernetes Overview. `KubeClusterOverviewTests`.

It is drawn as cards (`KubeClusterOverviewView` over `KubeOverviewCards`,
pure, and the resource pages' `ResourceCard`: the theme's card fill, a
hairline border, a 10 pt radius, `ResourcePill` for a status in words, a
`ResourceCardRow` for a row that is a button): a header strip (the
context, its namespace, the version and node count, Live or reading, the
pills — `N need attention`, the health count, `N checks pass`, its own
view observing the health session, which the page doesn't republish —
and a check passes only if it ran over lists read whole,
`KubeHealth.Report.ran`: never one over a list refused, cut at its limit
or not served); a card a kind (pods, each workload kind, nodes: the
number, a thin bar in the status colours with the same counts said under
it — pods by phase: running, completed (neutral), pending, failing, a pod
failing counted once, as failing, whatever its phase, `failingPending` —
a press shows its list); Needs attention worst first
(`KubeOverviewCards.attention`: failing before not ready, nodes before
pods before workloads, the most restarted first; a reason pill each,
`CrashLoopBackOff · 14×`, `NotReady`, a workload's row as it says it,
`2/3 ready` — `KubeWorkloadState.said`, kept in `WorkloadCount.said`)
beside the usage of allocatable (the share in big numbers, its bar at
≥ 70 and ≥ 90, the samples since shown as a line against allocatable);
the charts, the health checks (severities as chips, a check a row that
opens to its findings, the ones with problems open at first), the
applications as small cards, the warning events. Below 720 pt the paired
cards stack and the charts go one under the other. A chart's reference
labels never overlap (`KubePlot.labelled`: lines at one height said once,
`allocatable = capacity`; near ones pushed apart). Each card is an
accessibility container (`.contain`), so its own identifier and its
children's stay. Presentation only:
nothing more is read for it. `KubeOverviewCardsTests`; the
`kubernetesOverview` scenario draws it dark, light and narrow
(OVERTERM_DUMP_PNG captures each), finds the cards by their identifiers
in SwiftUI's accessibility tree (AXEnhancedUserInterface on, in its own
process) — side by side wide, one column narrow, nothing scrolling
sideways — and the pass pill again after a refresh.

### The switcher

**The switcher** (⌃⌘J, `kubernetes.switch`; ⇧⌥⌘J, Docker's pattern, is
Ghostty's `write_screen_file:open`, and its ⌃⌘ defaults are only `[` and
`]`): the palette scoped to `PaletteItem.Group.kubernetes` — every
context, the context's namespaces, the kinds it serves ("Go to
Deployments", with its section and `:` names) and the rows of the kind
showing, each a palette item the page's `paletteItems` gives (so ⌘K
finds them too; rows only while something looks at them, never a list
left from before). ⌘K also has, while the page shows in its window, the
page's commands (`kubernetesPageCommands`, actions: Switch Context…,
Switch Namespace…, Go to Kind…, All Namespaces, Wide Columns, Copy as
kubectl with the line it copies, Copy Rows as TSV and as CSV, Export
List as CSV…, New Namespace…, the selected object's writes). It looks
as the page does: it holds the model while the palette shows it
(`kubernetesSwitcherHeld`), so the kubeconfig is read and the pods
followed with the page hidden, and lets go after the palette closes — once
what was picked has opened the page, so the watch runs on. ↩ on a context
or a namespace switches to it on the page; on a kind, the page on its
list; on a row, the page on its kind's list with it selected and in view
(`revealOnKubernetesPage`).

### A checkout's binding

**A checkout's binding** (`KubeBinding.swift`,
`KubeDeployedCommit.swift` (pure, and its `Git.run` lookup),
`KubernetesPanelModel`, `KubernetesPanelView`,
`TerminalWindowController+KubernetesPanel`; analysis 3.1, 3.2, Section 6):
a checkout tied to the context, namespace and workloads (or Helm
release) it deploys — the scope the rail's panel shows, the deployed
commit is read for, Ask Why's brief goes back to and agents' tools
default to.

- **The binding** (`KubeBinding`: the checkout's real path, context,
  namespace, an optional release, label selector and workloads as
  kubectl's short names — `deploy/web`, `sts/db`, `ds/agent`,
  `KubeWorkloadRef`). Kept in `Kubernetes/bindings.json` under
  `AppEnvironment.supportDirectory` (`KubeBindingStore`; an isolated
  run's own folder, a unit test's temporary one), keyed by the checkout's
  real path, written whole on each change — never anything in the
  repository, and no secret. One without a context or a namespace is
  refused; fields are trimmed, an emptied one is none.
- **The guess** (`KubeBindingGuess`, pure, over `KubeCheckoutScan`'s
  files): `Chart.yaml`, `kustomization.yaml`, plain manifests (a YAML
  whose text has `apiVersion` and `kind`), `skaffold.yaml`, `Tiltfile`,
  `helmfile.yaml` — a chart's name as the release (and Helm's
  `app.kubernetes.io/instance=` as its selector), a kustomization's
  `namespace:` else the namespace most manifests name, their
  Deployments, StatefulSets and DaemonSets, an
  `app.kubernetes.io/part-of` label as the selector. The scan walks down
  breadth first, hidden folders, `node_modules`, `vendor` and the like
  passed over (`Library` too), bounded (`maxDepth` 5, `maxEntries`, `maxFiles` 120, 256 KB
  a file), off the main thread, and only from a repository's root
  (`isRepositoryRoot`: its `.git`; never the home folder or `/` — from
  `~` a walk would reach Desktop and Documents' privacy prompts, other
  apps' containers and iCloud's placeholders); any other folder a tab
  sits in is neither walked nor offered Bind; a YAML inside a chart is a template, not
  a manifest — `chartRoot` walks up to the checkout's root at most, stopping
  at `pathComponents.count <= 1` and after a bounded number of steps.
  The user confirms it and picks the context (the page's when it isn't
  production, else the first that isn't).
- **The rail's panel** (`SidebarPanel.kubernetes`, after Docker's, on
  `kubernetes.enabled`; `KubernetesPanelModel`, one a window): the
  selected tab's checkout (`Tab.checkoutSource`'s root, as the diff and
  `KubeMCP.paneCheckout` have it), unbound its guess and Bind…, bound the context and namespace
  — production red —, the deployed commit, the bound workloads with
  their health (a Deployment's state off its cells, a StatefulSet's and
  DaemonSet's Ready), their pods, and the forwards in that namespace.
  **It reads nothing while it isn't the panel on screen** (the sidebar
  open on it, the window visible: `updateKubernetesPanelVisibility`): no
  file of the checkout, no kubeconfig, no cluster. Shown and bound, it
  follows Deployments, StatefulSets (DaemonSets when one is bound) and
  Pods in the bound namespace — rows only, the binding's selector sent
  to the server — through the context's proxy in a background slot
  (`KubernetesModel.panelClient`, never the page's); events applied in
  batches every 120 ms (`flushInterval`, as the page's), at most
  `podLimit` pods listed — failing ones first — and "and N more on the
  page…". A kind that can't be listed (a 403 for a namespace-scoped
  user, the background proxy closed for the page's slot) is said over
  the rest and followed again after a wait (`retryDelays`); all of them
  failed, Try Again. Hidden, every watch ends and the rows go, the
  look-ups' state with them. Reads only.
- **The right slot** (`RightPane.Mode.kubernetes`, `KubeSlotView`): a
  pod clicked in the panel takes the slot as Docker's container does —
  its log (`KubeDetailSession`'s `KubePodLogSession`) followed only while
  it shows and the window is on screen, its Overview from one GET made
  once the slot shows it. It outlives the panel hiding (the rail on
  Files, another tab) and goes, its session cancelled, when the binding
  moves off its namespace or another pod is picked.
- **The deployed commit** (`KubeDeployedCommit`, 3.2): the sources in
  order of trust — the image's `org.opencontainers.image.revision` label
  or annotation (`buildx imagetools inspect --format '{{json .}}'`
  through the user's docker, only on Look Up Revision; none in an
  isolated run), a tag shaped like a commit (7–40 hex, the whole tag or
  its last `-`/`_`/`.` part; digits alone count only when the checkout
  has them — a build number otherwise), a bound release's chart
  `appVersion` (on Look Up, not on production; kept by the binding's
  context, namespace and release, never offered to another binding) — the images read off the
  workload's Table row (`Images`). The first candidate the checkout has
  is compared with it by `Git.run`, nothing fetched (`rev-parse`,
  `rev-list --count`, `--left-right` against `main`/`master`, else
  `origin/HEAD`): "deployed abc1234, 4 commits behind main; this branch is
  2 commits ahead", "…, up to date with main", "…; it has 2 commits this
  branch doesn't"; else "commit abc1234 is not in this checkout", else
  "no commit found in the image" (`KubeDeployedAnswer.text`). A
  workload's answer is asked again only when its images, or what was
  asked, change. Diff Deployed…Current opens a review tab (⇧⌘R) for
  `deployed...HEAD` (`ReviewSource.range`).
- **Checked**: `KubeBindingTests` (guesses from fixture checkouts, the
  bounded scan and walk up, the store by real path, nothing written into
  the checkout, unit tests off the user's file), `KubeDeployedCommitTests`
  (the shapes, the sources' order, imagetools' label, every wording, a
  real repository's ahead, behind, elsewhere, HEAD, missing, none),
  `KubernetesPanelModelTests` (hidden it reads nothing; unbound it
  guesses and asks no cluster, a folder that isn't a repository's root
  not at all; bound it follows with the selector, says
  the deployed commit, Look Up's label and a release's appVersion for
  its binding only — refused on production —, a look-up outlived by the
  panel or the binding leaving nothing behind, a refused kind said and
  followed again, Try Again, the pods capped, the slot read only once
  shown and kept while the panel hides, hidden every watch ends),
  `KubeBriefTargetsTests`, `KubeMCPTests` (the bound pane's context and
  namespace before the page's, a binding to a gone context passed over,
  `k8s_why`'s deployed commit) and `KubeAgentBriefTests`. The `kubernetes`
  scenario (`E2ERunner+KubernetesCheckout`): a fixture checkout guessed
  without a request, bound to fake-dev/shop in the run's support folder
  with the repository untouched, its workload and pod drawn, the deployed
  commit answered and drawn, Diff Deployed…Current's review tab, a pod
  in the right slot, Ask Why's brief with the commit offered to the
  checkout's agent first, `k8s_get` from its pane in the bound
  namespace, and hidden nothing asked — then shown again, read again.

**What deploys the checkout** (`KubernetesPanelModel+GitOps.swift`:
`KubePanelGitOps`, `KubeGitOpsMatchCache`, `KubeGitOpsCheckouts`,
`KubeGitOpsPanelHost`; `KubeGitOpsMatch.swift` (pure); `KubePanelGitOpsView`;
gitops.md 4, G5). The rail's panel says which Argo CD and Flux objects deploy
the bound checkout, after the deployed commit, only when there is a match,
an owner, a problem or Find What Deploys This. Two shapes of repository,
owners first: **the app repo** — the bound workloads' rows carry their
metadata in the binding's one namespace (`KubeListOptions.owners`;
`KubeRow.owners` from Flux's labels, Argo CD's tracking id — only one
naming the row's own object — and instance label, no other annotation
kept; every other list's rows unchanged), and
each owner is read by one GET (at most 8 objects with a Flux owner's
source and chart, 4 MB each); Helm's own `app.kubernetes.io/instance` counts
only once that Application's `status.resources` names the workload
(`KubeGitOpsWire.Managed`, names only); a tracking id naming an Application
the cluster hasn't (a 404, or its kind not served — Argo CD running in
another cluster) is said as its app read from the workloads' marks, with
its health (below, "In the checkout's rail"), never looked for in another
context, while a GET refused or failed, or a group discovery couldn't
read, is never "not in" (`KubeGitOpsMatch.OwnerRead`: present, absent,
unreadable); with no marks, an Application with the workload's image
"probably deploys" it.
**The config repo** — a source whose URL is one of the checkout's remotes
(`GitRemoteURL`, read once per checkout through `git remote -v` — again on
Refresh —, only the normalised value kept; its git, `KubeGitOpsCheckouts.git`,
runs with `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_CONFIG_NOSYSTEM=1` in isolated
runs and tests, so no developer's `insteadOf` changes a match; never a fetch): an Application's `source(s)[i]`, a Kustomization's
or HelmRelease's GitRepository (a `chartRef`'s HelmChart's), an
OCIRepository whose artifact names the repository; its path checked in the
checkout (`KubeGitOpsPath`: out of it refused, not on this branch said), a
`ref:` values source the repository only — and what it tracks ("tracks
main; this branch is fix/orders", `HEAD` the remote's default branch read
locally). Its reads, every one a GET on the panel's background slot: P0
discovery (the page's, else one read, cached), P1 the workloads' marks, P2
the owners' GETs, P3 GitRepositories' rows (their URL column) and
OCIRepositories' objects (200 or 8 MB), P4 Applications in `argocd`, the
namespaces the page's section saw them in and the binding's, and
Kustomizations and HelmReleases only once a Flux source matched (500 objects
or 64 MB a kind, `pagedObjects`; a cut said "searched 500 of 1,240…"; a 403
across the cluster read in Flux's namespace and the binding's, no
ConfigMap; a `chartRef`'s HelmChart by GET, each once, at most 8, the rest
said), P5 one rows-only follow per kind and namespace holding a match
(at most 4: the rail's follows go to at most 8, all on-screen reads on the
background slot, none an attention watch), P6 a match read again when its
row changes, once every 15 s. **On production P3 and P4 wait for Find What
Deploys This**, which says what it will list. P3–P4's answer is kept five
minutes in memory, app-wide, by context, binding and the remotes' set
(`KubeGitOpsMatchCache`; dropped on Refresh, a binding of the checkout
edited or removed, a credential failure, at quit); hidden, every read ends
and only the cache stays. Only the matches are ranked, against everything
held (merged once a change), not the whole listing at each row flip.
Refresh shows whenever the part was read, failed or found neither tool,
and reads everything again — P0 too after it failed. Its buttons — Open on
Page, Refresh or Reconcile, Sync (or Reconcile with Source) in a Tab…, Ask
Why on a problem — go through the window (`KubeGitOpsPanelHost`, the page's
contexts loaded first) to the page's one guard path; the page's outcome is
said in the rail too. An Argo CD Application's detail, when a tab of the
window has a checkout of its repository, offers each history entry's diff
against the one before it (`KubernetesPageModel+GitOpsHistory`): both
revisions verified as commits there (`KubeGitOpsGitArgs.resolve`), a
review tab of `git --literal-pathspecs diff a..b -- <its paths>`
(`ReviewSource.paths`). `KubeGitOpsMatchTests` (pure: every mark, path,
source and tracking rule), `KubePanelGitOpsTests` (against the fake: the
owner by one GET, the sources matched and listed only then, production
unpressed lists nothing — GitRepositories' rows named —, the cache and the
remotes and P0 read once, a binding change and Refresh reading again, an
owner refused or unserved never "not in", production writable by default
and every rail verb's sheet cancelled sending no non-GET, then one confirmed
write; no `git fetch`, the developer's config left out; unbound and hidden
nothing asked, never a Secret),
`ReviewModelTests` (literal paths) and the `kubernetesCheckoutGitOps`
scenario (`E2EKubeCheckoutFixture`, the checkout every Kubernetes scenario
binds) check it.

**Has this branch reached the cluster** (`KubeGitOpsReach.swift`; gitops.md
4.3, G6). Under each case (a) match — an object that takes its manifests
from the checkout's repository — the rail compares what it applied with
the checkout, beside the image's line and never ranked against it (the
manifests, not the code). `KubeGitOpsReach.question` (pure) reads the
object: Argo CD's live revision (history's last, else the last
operation's; a multi-source Application's matched source), a
Kustomization's `lastAppliedRevision` (an OCI artifact's
`org.opencontainers.image.revision` when the artifact is the one applied),
a HelmRelease's newest history entry (its `+<12 hex>` under the Revision
strategy, else "chart 1.4.2"); a Flux attempt that failed
(`lastAttemptedRevision` ≠ applied, Ready False; a HelmRelease's rollback);
what was fetched but not applied (`KubeGitOpsLadder.unattempted`, Argo CD's
`sync.revision` against its live one); the path, the remote and the branch
it tracks; HEAD. `answer` asks the checkout, every call through
`KubeGitOpsCheckouts.git` (isolated in tests) and `KubeGitOpsGitArgs`
(revisions verified, a 12-character prefix to exactly one commit, refs
checked, `--literal-pathspecs`, `--end-of-options`), nothing fetched: the
commit as a `KubeCommitCandidate` of the fourth source
`KubeCommitSource.gitopsRevision` ("Argo CD's synced revision", "Flux's
applied revision"), compared by `KubeDeployedCommit` with the tracked
branch (the remote's, else the local one, given to git as a whole ref and
said by its name, `KubeDeployedCommit.Base`; not here: compared with none,
and "origin/release isn't in this checkout — fetch to compare") — "manifests at a77b0d1, up to
date with origin/main; this branch is 1 commit ahead", "…, not in this
checkout — fetch to compare", or `KubeDeployedAnswer.notACommit` by source
("Argo CD's synced revision isn't a commit (chart 1.4.2)"); "Flux tried
c03f9aa (this branch's HEAD) and failed: …; a77b0d1 is still applied" (the
summary's scrubbed error); "Flux fetched …, not applied yet (newer than …)"
by `merge-base --is-ancestor`; for an Application with a path, "no change
under apps/web since a77b0d1 on origin/main" (`rev-list --count
<live>..<ref> -- <pathspecs>`); and the files this branch changes
(`diff --name-only -z <merge-base>...HEAD -- <pathspecs>`, names as on disk,
`KubeGitOpsChanges`: "3 files under apps/web on this branch", a review tab
of them, `ReviewSource.paths`). The pathspecs: the path,
`manifest-generate-paths`' entries, and the path's `kustomization.yaml`
`resources:` and `components:` one level deep (256 KB at most, `YAMLReader`;
a remote entry not followed, said), each through `KubeGitOpsPath`, one under
another left out; the line names what it checked. An answer is keyed by its
question's git (`Question.key`: the revisions, the path, what it tracks,
HEAD, the checkout's refs hashed — `KubeGitOpsMatch.Checkout.refs`), never
its words: a reconcile's Ready → Progressing → Ready, a message, Stuck from
the clock run no git, the words said again from the question as it is now
(`KubeGitOpsReach.labeled`). The window hears the diff model's branch, HEAD
(`DiffModel.head`, set only when it moves), comparison and a fetch
(`remoteRefsMoved`, from the watchers' paths), deduplicated — a save moves
none — and `headMayHaveMoved` (debounced) reads the facts again; a new HEAD
or a moved ref asks again. Diff Deployed…Current opens
`deployed...HEAD`. The rail's Ask Why adds the checkout's side
(`KubeGitOpsReach.briefParts`: the lines, `git log --oneline` from applied to
attempted, at most 20, and the changed files — through `Secrets` again in
the page's `askWhy(_:extra:)`). `KubeGitOpsReachTests` (pure and against a
repository of the test's own: each tool's revision, the words, the attempt,
fetched, the pathspecs, the answers, Ask Why's commits scrubbed),
`KubePanelGitOpsTests` (the manifests line and its reviews, the attempt on
HEAD and its commits in Ask Why, an unchanged HEAD running no git and a new
one recomputing, an Application's "no change under") and
`kubernetesCheckoutGitOps` parts 4–6 check it.

**Attention marks** (`KubeAttention.swift` (pure),
`KubeAttentionWatches`, `TerminalWindowController+KubernetesAttention`;
analysis 3.13, Section 10, decision 9): a failure in a bound namespace
marks the bound checkout's tab — the one stated exception to "only what
is on screen", with a budget.

- **The watches** (`KubeAttentionWatches`, one for the app): two a bound
  namespace — Pods as rows only, Deployments with `includeObject=Object`
  (`KubeListOptions.objects`; the reader keeps their `status.conditions`
  as `KubeRow.conditions`, nothing else of the object) —, both with the
  binding's selector sent to the server, through the context's proxy in a
  background slot as a `.watch` (`KubernetesModel.watchClient`: no
  browser sign-in, given up for a request someone made); nothing else is
  read. Open only while a checkout bound there has a tab open — each
  window reports its tabs' checkouts and the selected one
  (`reportKubernetesCheckouts`, nothing while the marks are off) — and
  `kubernetes.notifyOnFailure` is on; at most `kubernetes.backgroundWatches`
  bound namespaces (default 4, so 8 watches), the most recently used
  checkouts first (`KubeAttentionBudget`: one scope a context, namespace
  and selector). Events applied in batches every 120 ms, a list at once.
- **What marks** (`KubeAttention`, news only): a pod's Status going into
  `CrashLoopBackOff`, `OOMKilled` or `ImagePullBackOff` (an init
  container's too), once a pod — its crash loop's restarts mark nothing
  more, a new rollout's pod is news of its own —; a Deployment's
  `Progressing` False with `ProgressDeadlineExceeded`, again each time it
  gets stuck. What failed when the watches began isn't news. **Cleared**
  when what marked goes: the pod deleted, the rollout progressing; the
  tab's mark goes once nothing behind it stands (`TabActivity.clusterFailed`
  / `clusterRecovered`: only a cluster's mark, never one something else
  made since). A watch dropped (the budget, its binding edited, the marks
  off) takes its standing marks down first (`retire`, to the checkouts it
  told): no later watch knows of them to clear them.
- **The mark** goes on the checkout's selected tab, else its agent's, else
  its first (`applyKubernetesAttention`), as a failed command's does —
  the notification, the Dock badge, the Inbox — with `pod/web-1
  CrashLoopBackOff — fake-dev · shop` (`KubeAttentionAlert.note`). A tab
  whose mark is something else's — its agent waiting, a failed command —
  keeps it, but the failure is still told (`clusterNewsUnderOtherMark`, a
  notification of its own beside the tab's), and Ask Why follows the
  tab's alerts, not who holds the mark. Ask Why
  on the mark (the tab's menu, the Inbox's button: `askWhy(onMarkOf:)`)
  reads the newest one's brief (`KubeAgentBriefing`, scrubbed, the
  checkout's deployed commit with it) for the Ask Agent sheet, that tab's
  agent first.
- **Not watched**: past the budget, a context the kubeconfig lacks, a
  list refused, or the proxy closed for the page's slot (or none to be
  had: `noSlot`) — the tab says "⎈ not watched" in the strip
  (`Tab.kubeNotWatched`, the reason its help) and the watch tries again
  after a wait (5, 10, 20, 30 s), watched again once a slot is free.
- **Checked**: `KubeAttentionTests` (the marks' triggers, once each, the
  baseline, clearing and re-arming; the budget; a tab's cluster mark; the
  rows' conditions; the watches against `FakeKubeAPI` — two a namespace,
  the selector the server's, a crash and a stuck rollout raised, a pod
  replaced cleared, the budget's over said and moved by use, a refused
  list not watched then watched again, a gone context said, the tab
  closed ending them, a watch dropped by the budget taking its marks
  down; a crash under a waiting mark told, Ask Why in the Inbox; only
  GETs, no Secret, no log) and `KubeProxiesTests` (the page takes a busy
  background slot first, an idle background one before an idle
  foreground one; an agent's request takes a proxy only watches hold; a
  watch never signs in).

**Follows** (K8S-N1: `KubeFollow` (pure), `KubeFollows`,
`KubernetesPageModel+Follow`, `KubePanelGitOps.toggleFollow`,
`TerminalWindowController.kubernetesFollowEnded`): a rollout, or a GitOps
object, followed until it settles, then the tab it began in marked.

- **What starts one**: a restart, scale, resume or resize of a Deployment,
  StatefulSet or DaemonSet on the page, or an apply of one
  (`kubernetes.followAfterWrite`, on; an isolated run or a unit test only
  when its scenario says so, `afterWrites`); Follow Rollout on a workload;
  the rail's Follow Until Applied under "has this branch reached the
  cluster" — a Flux Kustomization or an Argo CD Application, until it
  applies HEAD's commit or one after it.
- **How**: a GET of its object every 3 s (a commit's every 10 s) through
  the context's proxy in a background slot (`attentionClient`), the
  context looked up once, again after a failure. A rollout is read as
  `kubectl rollout status` reads it (`KubeRollout`); a commit by
  `KubeGitOpsReach.applied`/`attempted` and the checkout's git
  (`gitHolds`: `cat-file -e`, `merge-base --is-ancestor`, both SHAs
  checked by `KubeGitOpsGitArgs` first — one not fetched is unknown, never
  "no"). Reads only.
- **The budget**: each follow takes one of `kubernetes.backgroundWatches`'
  places — `KubeAttentionWatches.budget` is the setting less the follows
  going — and no more than that follow at once.
- **The end**: complete, stuck, paused, deleted, unreadable five times, or
  its deadline (15 min a rollout, 30 a commit). Done marks the tab done
  (`TabActivity.clusterFollowEnded`); a stuck rollout, a Deployment past
  its 15 minutes, a commit tried and failed or not applied in time marks
  it failed with Ask Why on the mark (`KubeAttentionAlert.said`, the
  follow's own words). The tab is the one selected in the key window when
  it began (`originTab`); closed since, the key window's selected one.


**Helm upgrade from the checkout** (`KubeHelmUpgrade.swift`
(pure, with `KubeHelmTemplate` and `KubeHelmLocator`),
`KubeHelmUpgradeSession`, `KubeHelmUpgradeViews`; analysis 2.12, 3.1,
3.3, Section 5, decision 15): a binding with a release gets, in the
rail's panel, Diff Chart and Upgrade….

- **The diff**: the checkout's chart for the release
  (`KubeHelmUpgrade.chart`: the `Chart.yaml` named so, else the only one,
  through the bounded scan), the release's newest record read — on
  production asked first, once a context and session (`secretConsent`)
  — and decoded raw for two things only (`KubeHelm.upgradeInputs`: the
  user's values as JSON, the manifest), `helm template NAME CHART
  --namespace NS --values - --is-upgrade` with the cluster as `helm
  upgrade` will see it (`KubeHelmCapabilities`: `--kube-version` its
  gitVersion, `--api-versions` the group versions and kinds discovery
  says it serves — the page's, else read for the diff — over helm's
  built-in ones; a chart switching on `.Capabilities` renders as it will
  apply) run by Overterm itself
  (`KubeHelmTemplate`, a process that changes nothing: every class) with
  the values on its stdin — a pipe (`KubeProcessRun.run(input:)`), never
  a file — `KUBECONFIG=/dev/null` and no `HELM_KUBE*` (guarded, helm's
  folders the run's own, removed after it), `kubernetes.helmPath` else the installed one; then
  object by object against the release's manifest (`KubeHelmUpgrade.diff`:
  stripped, masked together as `kubectl diff` masks — `***`, `***
  (before)`, `*** (after)`, secret-looking env values, credentials in
  text —, an unreadable document left out and counted), in the right-hand
  pane where a manifest's diff shows (`KubeManifestPane.helm`,
  `KubeHelmDiffContent`). Nothing raw is kept.
- **The upgrade** (`KubeHelmUpgradeWrite`, a `KubeTabCommand`): `helm
  upgrade NAME CHART --reset-then-reuse-values --kube-context C -n NS`
  (the chart's defaults with the release's values over them, as the diff
  rendered; `KubeHelmWrite.prefix` before it; Tiller and a name
  helm wouldn't give refused), by the guard path: the process class check
  (`helmUpgrade` is a write: writable contexts only, production with its
  switch), a fresh diff, the access review through the writable socket
  (`KubeHelmUpgrade.accesses`, from the diff: the records' create and
  update, then `create` for an added kind, `patch` for a changed one,
  `delete` for a removed one — without the server's kinds only the
  records, and the confirmation says so), the confirmation naming the context,
  namespace, what changes and the command — the release's name typed on
  production —, the context checked again, the chart's folder and the
  release checked to be what was diffed (`KubeChartPrint`: every file's
  path and bytes hashed before and after the render and again after the
  button — helm reads the folder again, often one an agent is editing —
  and the release still at the revision diffed; otherwise "diff again"),
  then typed into a tab pinned to the context
  (`KubeHelmUpgradeHost.runHelmUpgrade`), recorded in a scenario.
- **Checked**: `KubeHelmUpgradeTests` (the chart found, the template's
  arguments and environment, a stand-in helm given the values through a
  pipe and nothing written, its failure scrubbed, the diff masked on both
  sides, the record's inputs, the line and its quoting, every read-only
  context refusing it, the confirmation, the reviews) and
  `KubeHelmUpgradeSessionTests` (against the fake's release: the diff,
  refused on fake-dev with nothing sent, reviewed and run on kind-fake, a
  refused review and a Cancel running nothing, production's values asked
  once and its name typed).

### History, structure and health

**A workload's change timeline** (`KubeTimeline.swift` (pure),
`KubeTimelineSession`, `KubeTimelineView`, `KubernetesPageModel+Timeline`;
analysis 3.6, 2.9's revision history, 2.12's revision diffs): a
Deployment's, StatefulSet's or DaemonSet's detail has a History tab (`h` on
its row opens it), Komodor's "what changed at 14:00?" from what the API
already keeps — one timeline, newest first, at most 100 entries (`entries`,
the rest counted and said):

- **Template revisions** (`KubeTemplateRevision`): one list of its
  ReplicaSets (`deployment.kubernetes.io/revision`) or ControllerRevisions
  (`revision`, the template in `data`, `$patch` dropped) by its selector,
  `limit=50` and said when cut, owned by its uid; the controller's
  `pod-template-hash` / `controller-revision-hash` labels left out. Each
  against the one before (`summary`, never a value): its images changed
  (`app: nginx:1.25 → nginx:1.27`), only `restartedAt` changed — a rollout
  restart —, `revision-history` set — a rollback, its time "after" the one
  before, since its object is the old one —, else the template's paths that
  differ, by name (`spec.containers[web].env[LOG_LEVEL].value`).
- **Helm revisions**: when the workload's `meta.helm.sh/release-name` names
  a release, its records' metadata alone (`helmRecords(…, release:)`,
  `owner=helm,name=…`; Secrets, else ConfigMaps — a refused list said);
  no record read for the timeline.
- **Its events**, as the Events tab asks them, and the warnings of what it
  owns — where a real cluster records what broke: the namespace's
  `type=Warning,involvedObject.kind=ReplicaSet` (a Deployment's; FailedCreate,
  quota and admission) and `…kind=Pod` (BackOff, FailedScheduling…), each
  `limit=500` and said when cut, kept for its own (`owns`: its ReplicaSets'
  names, its pods' `<rs>-xxxxx`, `<name>-<ordinal>`, `<name>-xxxxx`), named
  in the entry (`replicaset/web-7d9f8c: …`). Scaling as each controller says
  it: a Deployment's `ScalingReplicaSet`, a rollout's own told apart
  ("Rollout step": an older ReplicaSet scaled, or the newest while another
  is within ten minutes — `isRolloutStep`); a StatefulSet's pods created and
  deleted (`SuccessfulCreate`/`SuccessfulDelete`). The HPA's
  `SuccessfulRescale` is on the HPA, never read here.

Read once the tab shows (Refresh again; asked for once the object is read,
by its uid), dropped with the detail. **Diff** on a change, or two
revisions picked in Compare, opens in the right-hand pane where a
manifest's diff shows (`KubeManifestPane.change`, `KubeChangeDiffContent`;
the page steps aside, `showKubernetesChange`): two templates already read,
stripped and masked together (`templateDiff`, `KubeHelmUpgrade.sides`: a
secret-looking env value `*** (before)` / `*** (after)` where it changed,
credentials in text out), or two Helm revisions, their two records read
then — on production asked first, once a context and session
(`secretConsent`) — and decoded off the main thread (`KubeHelm.upgradeInputs`):
the user's values masked together by key (`helmValues`), then each object of
the manifests (`KubeHelmUpgrade.diff(…, from:, to:)`: a Secret's data
masked). The diff is the session's task (`startDiff`): navigating away
cancels it, so no further record is read nor anything shown. Only the
masked `KubeChangeDiff` is kept; GETs only. Checked:
`KubeTimelineTests` (fixture ReplicaSets and ControllerRevisions, the
summaries, the order and the bound, both diffs masked, the reads against
the fake, `h` and production's ask) and the scenario's `kubernetesTimeline`
(`E2ERunner+KubernetesTimeline`): `h` on fake-dev, the bounded list and the
metadata-only records, the timeline drawn, a revision's diff in the changes
pane masked, a Helm revision's two records read for its diff.

**Every other kind's History** (K8S-G6): an Argo Rollout's detail has
the workload's timeline — its ReplicaSets are its revisions
(`rollout.argoproj.io/revision`, `rollouts-pod-template-hash` left out),
read and diffed as a Deployment's, its `ScalingReplicaSet` events read
too. Any other kind (`KubeTimeline.Source.managedFields`: a ConfigMap, a
Service, an Ingress, a ClusterRole, a custom resource…) has a History of
its managers' last writes, from `metadata.managedFields` of the object the
detail already read (`managedChanges`, pure): "Updated by kubectl-edit",
"Applied by argocd-controller", "Status updated by …", when, and the fields
it owns by name only (`managedPaths`, four levels deep: `data.LOG_LEVEL`,
a list item by its `name`, any other key or set value `[…]`) — never a
value; its creation; and its own events by its uid. Kubernetes keeps one
entry a manager, operation and subresource, so an earlier write by the same
one is gone, and the header says so; nothing to diff. Left out: a Secret
(its detail never reads it), an Event, a namespace (its feed, below), a
CronJob (its Jobs are its Runs, K8S-N12) and a kind whose detail charts it
(a pod, a ReplicaSet, a Job, an HPA, a node: their chart markers are their
events'). One GET of its events when the tab shows; nothing listed.
Checked: `KubeTimelineTests` (which kinds, the writes said by name, a
ConfigMap's and a Rollout's reads against the fake) and
`kubernetesTimeline`'s ConfigMap part.

**A namespace's changes** (K8S-N5: `KubeNamespaceChanges` (pure),
`KubeNamespaceChangesSession`, `KubeNamespaceChangesView`): a namespace's
detail has the History tab too (`h` on a Namespaces row), as one feed,
newest first, over the last hour, six or a day — each workload's own
History (`KubeTimeline.entries` over its ReplicaSets or ControllerRevisions,
grouped by owner: rollouts, restarts, rollbacks, scaling), containers that
ended and started again from their pods' `lastState` (OOMKilled said as
such), its Helm releases' revisions (the records' metadata, never a record
read whole), what its Argo CD and Flux objects said (their events) and
its warnings. Read when the tab shows and on Refresh, never on a timer:
one bounded list each — ReplicaSets 200, ControllerRevisions 200, pods
500, events 500, 16 MB an answer — what was cut said over the feed;
another window is said from what was read, nothing asked again; the feed
made off the main thread, at most 200 rows. A row opens its object, its
Kind looked up in the context's discovery. Gone with the detail.

**My Access** (K8S-G7: `KubeMyAccess` (pure: `KubeAccessRules`,
`KubeAccessCell`, `KubeRoleBinding`, `KubeRoleHolders`),
`KubeMyAccessSession`, `KubeMyAccessView`, `KubernetesPageModel+MyAccess`):
the context card and a context row's menu open a window over the page with
what the user may do there — a row a kind of the page's sections, a column
a namespace shown (≤ 10; with all shown, the context's own), each cell
`all`, `read`, `read, write, delete`, `—`, what is allowed only on named
objects said apart, the cluster's own kinds from the first namespace's
rules — and who holds which role, filterable by a role's, a binding's or a
subject's name. The rules are a SelfSubjectRulesReview a namespace
(`KubeRulesReview`), one after another: a review is a POST that reads and
changes nothing, but `KubeProxyFlags` refuses every method but GET on a
read-only socket, so a writable context sends it through its writable
socket (with a SelfSubjectReview for who the user is, where served) and a
read-only one asks `kubectl auth can-i --list` under the proxies'
credential rules (`KubeCanIRunner.list`, its table read by
`KubeAccessRules.kubectlList`). An incomplete answer (a webhook
authorizer) is said; the grid is a guide — writes still go through their
own SelfSubjectAccessReview. The holders are two lists, one page of 500
each, read only when their tab first shows: ClusterRoleBindings, and
RoleBindings in the namespaces shown (across the cluster with all), what
was cut or refused said. Read when the window opens and on Refresh, never
on a timer; dropped when it closes. Checked: `KubeMyAccessTests` and
`kubernetesMyAccess` in the `kubernetes` scenario (the stand-in kubectl
answers `--list`).

**A CronJob's runs** (K8S-N12: `KubeCronSchedule`, `KubeCronJobRun`,
`KubeCronJobRuns` (pure), `KubeCronJobRunsSession`, `KubeCronJobRunsView`,
`KubernetesPageModel+CronJobRuns`): a CronJob's detail has a Runs tab (`h`
on a CronJobs row) — its Jobs, by owner uid, newest first by their
scheduled time, each with when it started, how long it ran and how it
ended (Complete, Failed with its reason, running, suspended) and its pods'
counts; over them the next run, from the schedule read as the controller's
robfig/cron reads it (five fields, names, ranges, steps, descriptors, a
`CRON_TZ=` prefix; day of month and of week either one when both are
restricted) in `spec.timeZone`, else UTC said as assumed; what it keeps
(its history limits). Read when the tab shows and on Refresh, never on a
timer: one list of the namespace's Jobs, bounded at 500, decoded off the
main thread; a list cut short is said, and gives no finding. A run's
click, or Tab into the runs, ↑ ↓ and ↩, opens its Job on its Logs tab
(its pods' merged); `[` is the CronJob's Runs again. K503 (`KubeHealth`,
error) says its newest finished runs failed — how many in a row, the
latest's reason — on the tab, in its Overview's health (the tree's Jobs
list, whole) and in a namespace's report (`cronjobs.batch` and
`jobs.batch` whole). Gone with the detail; GETs only.

**Reachability** (K8S-N9: `KubeNetworkPolicy.swift` — `KubePolicySelector`,
`KubeNetworkPolicy`, `KubeReachPod`, `KubeReachWorld`, `KubeReachability`,
`KubeCIDR`, all pure — `KubeNetworkSession`, `KubeNetworkView`): a pod's
and a Service's detail has a Network tab — what may reach it and where it
may reach by the namespace's standard NetworkPolicies, each answer naming
the policy that allows it or saying none does. Every answer starts with
`KubeReachability.scope`: only `networking.k8s.io/v1` NetworkPolicy is read
— Cilium's, Calico's and other plugins' policies, a mesh's, and whether the
cluster's network plugin enforces NetworkPolicy at all are not — so it is
never confidently wrong. The rules are the API's: a policy selects pods of
its own namespace by `podSelector` for each of its `policyTypes` (absent:
Ingress, Egress too when it has egress rules); a pod selected for a
direction is isolated there and allowed only the union of the selecting
policies' rules; a rule's absent peers or ports mean all; a `podSelector`
peer is the policy's namespace, a `namespaceSelector` (with its
`podSelector`) by the namespaces' labels — the namespaces unlisted (a 403),
undecided and said, never allowed —; an `ipBlock` by IPv4 CIDR with its
exceptions; ports by number, name (the destination's container port),
`endPort` and protocol; an operator or peer it can't read allows nothing,
said. A connection needs the source's egress and the destination's
ingress (`reach`). Read when the tab shows and on Refresh: the namespace's
policies, its pods (500) and the namespaces (500) — three GETs, no watch —
answered off the main thread; the listed pods that may and may not reach
it are named (20 each). A Service answers for the pods its selector picks,
one answer a distinct set of labels (three). Checked by
`KubeReachabilityTests` and the `kubernetes` scenario's `kubernetesNetwork`.

**Policies' Overviews** (K8S-G8: `KubePolicyOverview.swift`, pure): a
NetworkPolicy's Overview says whom it applies to — its pods listed beside
it by its selector, one list of rows, every pod of its namespace for an
empty one, none for one it can't read — the directions it isolates, and
each rule in the Network tab's own words (`KubeReachability.peers`/`ports`,
under its `scope` sentence); a direction isolated with no rule says nothing
may pass. A ResourceQuota's draws each resource's use against its hard
limit as its own status counts them (`KubeQuotaLine`: a bar, amber at 90%,
red at the limit; "not counted yet" before the quota controller has); a
LimitRange's each limit type's defaults, min and max; a
PodDisruptionBudget's the disruptions it allows, healthy against needed,
and its pods. A quota with a resource at its limit is K403 (error) in the
namespace's health report, from `resourcequotas` listed whole — the quota's
own status, never the pods summed. Checked by `KubePolicyOverviewTests`,
`kubernetesNetwork` and the health scenario.

**An open detail kept current** (K8S-U2: `KubeDetailSession`,
`KubernetesPageModel+DetailFollow`): while the Overview or the YAML shows
(the page and its window on screen), the object is followed by its
resource buffer's one watch by name (`KubeResourceBuffer`); each object
the buffer reads itself is handed to the detail (`onRead`, never a
Secret's) and made into the Overview, its health, its GitOps header and
the YAML again (`reread`) — no second watch. Where nothing follows it
(another tab, a watch not running), the object's row moving in the list
shown, or a write landing (`writeStatus` done), reads it again after 1 s
(`refreshSoon`, a burst one GET). The Events tab is asked again every
30 s while it shows, the list kept meanwhile, and says how old it is
(`KubeReadAge`). A Secret is never followed nor read again. Checked by
`KubeDetailFollowTests` and the `kubernetes` scenario.

**The detail's keys** (K8S-U1: `KubernetesPageModel+DetailKeys`): `i`
shows the YAML tab and `v` the Events tab — the detail's, or the selected
row's detail opened on it —, `{` and `}` step to the tab before and after
(round the end, only the object's own tabs, `KubeDetailTab.step`, pure),
`C` is Compare with…, `F` Quick Forward and `D` Drain (a node's, by
`runTabWrite`'s one guarded path), each on the detail's object or the
list's one selected row. They are `KubernetesKey` cases, so `?` lists them
and the verbs' menu items and the tabs' tooltips name them
(`KubeDetailTab.key`). `i` is the design's YAML key and Docker's raw view
alias; none is a section's digit or `g`. Checked by `KubeDetailKeysTests`
and the `kubernetes` scenario.

**Quick look** (K8S-N10: `KubeQuickLook` (pure), `KubeQuickLookSession`,
`KubeQuickLookView`, `KubernetesPageModel+QuickLook`): Space on a list's
row opens a card over the list without opening the detail — the row's
cells (`kubectl get`'s, not wide's), why it fails from its object
(`KubeTrouble`, each container waiting or ended with its exit code's
meaning, a scheduling or rollout condition held false; at most six), a
pod's last 15 log lines (the troubled container's, its instance before the
last restart when it restarted — Ask Why's choice, `KubeAgentText.logTargets`
— else its first started one; none while every container waits, said), and
its five newest events, a warning marked. Only a pod's or a Deployment's
object is read, never a Secret's; the events are the detail's request and
the log one GET (`tailLines`, `limitBytes` 64 KB, its last 16 KB taken
apart), so production asks nothing new; nothing is followed or kept. ↑ ↓
go on to the list and the card follows the selection, read after 150 ms so
a row passed over is never asked for; ↩ closes it and opens the detail;
any other key, a click outside, a section, kind or detail opened, or the
page hidden closes it and drops what it was reading.

**Fix in Checkout** (K8S-N3: `KubeFixInCheckout` (pure),
`KubernetesPageModel+FixInCheckout`): a health finding a manifest's edit
fixes — no probe, no requests or limits, `:latest`, an Ingress to a
missing Service or port — about an object in a namespace a checkout is
bound to (the selected tab's binding, else another's) has Fix in
Checkout… on its row, in the Overview's health card and a detail's. The
press reads the checkout's committed manifests (`KubeCheckoutManifests`,
which keeps each identity's files, `definedIn`): the files that name the
object's group, kind and name in its namespace — or in none, where the
binding's namespace is its own. None: said, with the templates and
prefixed kustomizations it couldn't compare; nothing handed over. Else the
object is read once (a workload's pod template, a CronJob's job's, a pod's
spec, an Ingress's spec — `KubeAgentText.templateYAML`'s masking), and up
to three files as committed (`git show HEAD:<path>` through the rail's
git, 16 KB each; a file holding a Secret never included), every word
through `KubeAgentBriefing.scrubber`, and the brief goes to the Ask Agent
sheet, shown whole, for the checkout's agent first. It asks the fix in
the checkout and says never to apply it — no kubectl, helm, argocd or
flux — so it is a diff in the changes pane; nothing is written to the
cluster or the checkout.

**Save Snapshot…** (K8S-N8: `KubeBriefSnapshot` (pure),
`KubernetesPageModel+AskWhy`, `TerminalWindowController+KubernetesSnapshot`):
beside Ask Why on whatever it asks about — greyed with the same
why — the same brief is read the same way (GETs, no Secret) and made into
a Markdown note's text: the subject, the context (PRODUCTION said), the
namespace and when, the question, the brief and each part fenced longer
than any backtick run inside, every word through `Secrets` once more. It
is shown whole in a sheet first; nothing is written until Save as Note
(a new note where Obsidian's settings put new notes — `NotesModel.newNote(base:text:)`,
numbered past one of the same name, never over it, through `NoteFiles`)
or Copy (the clipboard, for a pull request's comment) is pressed. Nothing
of Overterm's is kept in the vault but the note itself.

**Older in Loki** (K8S-N7: `KubeLokiLogs` (pure), `KubernetesPageModel+Loki`):
a context's `kubernetes.contexts` entry names a saved Loki connection
(`loki`) and a Tempo one (`tempo`) — Context Settings' two pickers over the
Database client's connections, by name. Where Loki is named, a pod's and a
workload's Logs tab has Older in Loki…: the LogQL — `{namespace, pod,
container}`, a workload's pods one escaped `pod=~` — over the six hours
before the oldest line shown, 500 lines at most, is shown in a sheet first
and run only on its Run (`ObservabilityDriver.logs`, through the Database
client's session for the connection, its secret in the keychain). Loki's
lines before that line go in front of the tab's feed, oldest first, their
source `loki` (a workload's `loki · <pod>`). A line picked — or the one
right-clicked — whose text carries a trace id (`LokiLine.traceID(inLine:)`)
offers Open Trace in Tempo (`LogLineAction`, the log text view's menu): the
named Tempo connection's console, else the only Tempo one, the trace's
waterfall. Nothing is asked of Loki or Tempo without a press.

**The dependency tree** (`KubeTree.swift` (pure: `KubeTree`,
`KubeTreeNode`, `KubeTreeHealth`, `KubeTreeRead`), `KubeGitOpsTree` (pure),
`KubeTreeSession`, `KubeTreeView`, `KubernetesPageModel+Tree`; analysis 3.7,
k9s's xray): a pod's, a workload's (Deployment, StatefulSet, DaemonSet,
ReplicaSet, Job, CronJob), a Service's, an Ingress's and an HTTPRoute's
Overview has its tree (`x` on its row opens the Overview scrolled to it):

- **Down the owner chain**, by `ownerReferences` uid: a Deployment's
  ReplicaSets (older ones scaled to 0 counted, not drawn), their pods (50
  drawn a parent, the rest counted), the pods' containers as their Overview
  says them; a CronJob's newest five Jobs followed to their pods.
- **Across**: what the pod spec names (`KubeTree.references`: volumes,
  projected sources, `env`/`envFrom`, image pull secrets, the
  ServiceAccount — `default` when none —; a StatefulSet's claim
  templates' `<template>-<name>-<ordinal>`), each checked against its
  kind's **Table** with `includeObject=None` — names only, a Secret's Type
  and a PVC's Status from its row, never a Secret's or a ConfigMap's data:
  the Accept is a Table and nothing else (`KubeClient.tableOnlyAccept`, no
  `application/json` to fall back to), and an answer that isn't one is
  dropped unread and said. Not there is red (`.missing`), grey when
  `optional`; a list cut, refused or not a Table checks nothing and is said
  in `notes`.
- **What reaches it**: the Services whose selector matches its pods'
  labels (one selecting none of them red — grey when the workload wants
  none, scaled to 0 or a Job done, "not checked" when its pods weren't
  listed), under each the Ingresses and
  HTTPRoutes that send to it (a port it hasn't red; a route's `Accepted` or
  `ResolvedRefs` False red). A Service's own tree: the pods it selects
  (none red), the routes to it; an Ingress's or a route's: its Services
  (missing, selecting nothing or without the port, red) with their pods, an
  Ingress's TLS Secrets by name, a route's Gateways.
- **Argo CD and Flux** (`KubeGitOpsTree`, read-only, when their CRDs are
  served): an Application's `status.resources` with Argo's own sync and
  health, its sources (another cluster's destination: listed, not
  opened); a Kustomization's `status.inventory` and `sourceRef`,
  `dependsOn`; a HelmRelease's chart source and the Deployments,
  StatefulSets, DaemonSets and Services Helm's controller labelled
  (`helm.toolkit.fluxcd.io/name`/`namespace`). Either applying to another
  cluster (`spec.kubeConfig`, `KubeGitOpsTree.fluxRemote`) is Argo's
  remote case: said, its objects listed without a link — no verb reaches
  this cluster's same-named object — and a HelmRelease's labels not read
  here. An Application and a
  Kustomization read nothing but their own object. A multi-source
  Application's `revisions[]` (and `source`/`sources`, `sourceType(s)`,
  in `sync`, `syncResult` and `history[]` alike) are read by one reader,
  `KubeGitOpsSource` (pure), so neither form comes back empty; Argo CD 3,
  which keeps each resource's health outside the Application
  (`status.resourceHealthSource: appTree`), is said once and its objects
  drawn by sync alone, never as unknown. Who deploys an object, from its
  marks alone, is `KubeGitOpsOwner` (pure): the tracking-id annotation
  (`<appNamespace>_<app>` for apps in any namespace), read by
  `KubeTrackingID` (pure: Argo CD's `<app>:<group>/<Kind>:<ns>/<name>`,
  exactly three parts, capped at 1,024 bytes, every part's characters
  checked — anything else is no tracking id) and counted only on the
  object it names (`isSelf`, Argo CD's `isSelfReferencedObj`; gitops.md
  14.1, D0): the copy the Deployment controller puts on every ReplicaSet,
  or an operator's on what it makes, names nobody, nor does a label beside
  it. The object is the caller's — a row's by the kind listed and the
  row's name and namespace, never the embedded `PartialObjectMetadata`
  (`KubeTableReader` requires `kind` with `owners`), an object's by its own
  `apiVersion` and `kind`, a GitOps object's by its summary;
  `argocd.argoproj.io/instance`, Argo CD 2.x's default
  `app.kubernetes.io/instance` as "probably" (Helm sets it too; not with
  Helm's release annotation or Flux's labels), and Flux's name and
  namespace labels; the apply's warnings take it
  (`KubeFieldOwners.managedBy`, `.argoCDProbably`; an Argo mark that
  names no app — an odd tracking id, an empty label — still says Argo CD
  surely).

Read once when the Overview shows (`KubeDetailSession.showTree`, asked for
once the object is read; Refresh again), each list in the object's
namespace, bounded (`limit`, pods 200, others 500), by a selector where
there is one, only the kinds it uses and the context serves
(`KubeTreeSession.kind(_:in:)`) — the root's lists asked at once, then
those they lead to (`KubeClient.getAll`, four in flight) —, each answer
decoded and the tree built off the main thread (`KubeBlocking`); no
watch, GETs only, dropped with the detail. A node's name opens its detail; its right-click menu is its
object's verbs (`treeVerbs`: Open, the detail's own buttons with their
guards, Copy as kubectl), made only as it opens (`ResourceVerbMenuArea`,
an AppKit menu over the row): a guard asks can-i and access reviews, and
drawing the tree asks nothing — nor observes the page, whose every publish
would draw each row again. Checked: `KubeTreeTests`
(which kinds, what each reads, every reference, the trees and their red
marks, Argo's and Flux's, against the fake: once, names only, no Secret
read, no watch, `x` and a node's verbs) and the scenario's `kubernetesTree`
(`E2ERunner+KubernetesTree`): `x` on fake-dev's Deployment, the chain to
its crashing pod, the missing ConfigMap red, the Secret from its Table,
the Service and its Ingress, read once in its namespace, a node's verbs,
a Service selecting nothing red; then an Application's, a Kustomization's
and a HelmRelease's trees; health checks, the pinned contexts' cards and
Compare with… (`E2ERunner+KubernetesHealth`, Health checks, above).

**Health checks** (`KubeHealth.swift` (pure), `KubeHealthSession`,
`KubeHealthView`, `KubernetesPageModel+Health`; analysis 3.9, Popeye's lint,
Argo's health): rules over objects, each finding a code, a severity and a
plain sentence about one object (`KubeHealth.Finding`, its `Subject` a link):
containers without a readiness or liveness probe (not for what ends — a
Job's, a pod whose restartPolicy isn't Always), without requests, without
limits, on `:latest` or untagged (K101–K105), checked where they are
written — a workload's template, a CronJob's — and left to an owner only
when that owner's checks cover them (`KubeHealth.covers`; in the Overview's
report, only an owner read and checked there: a ReplicaSet to its
Deployment, a Job to its CronJob, a pod to its ReplicaSet, StatefulSet,
DaemonSet or Job), so fifty pods are one finding and a standalone Job's, a
Rollout's ReplicaSet's or an operator's pod is never silent; a Service selecting no pod (K201, not an
ExternalName), an Ingress to a Service that isn't there or a port it hasn't
(K301, K302), each said only from a list read whole; a PodDisruptionBudget
allowing no disruption of the pods it covers (K401), an HPA at its maximum
(K402), a ResourceQuota a resource of which is used up (K403); a container restarted in the last hour (its last termination's
`finishedAt`, else when it ran again; K501), a pod Pending past a minute
with the scheduler's word (K502); a custom resource — any group Kubernetes
doesn't serve itself — whose `Ready` is False (K601: Flux, cert-manager…;
a Flux kind whose `status.observedGeneration` is behind
`metadata.generation` is "not yet looked at", whatever its Ready says,
unless suspended or Flux's `-1` before a first reconcile — `KubeHealth.fluxGenerationLag`, Flux's groups only,
since cert-manager keeps it per condition),
an Argo CD Application Failed (K602), or drifted or stuck (K603), by the
GitOps summaries' own ladder (`KubeGitOpsLadder`, below: an OutOfSync
auto-sync is fixing says nothing; a failed sync of the current revision,
Degraded, or Missing while Synced is K602). Above the findings, the card
says what Argo CD and Flux say of what lives in the scope in a line
(`KubeOverviewCards.gitOps`: K602 and Flux's K601 `fluxFailing` — its own
Ready False, never a generation not yet looked at nor a blocked source or
dependency — failing, K603 drifted or stuck — "GitOps living in shop" with a
pill a count, "press g for what deploys here"), from the findings already
read; it is its own card under the kinds' (`KubeOverviewGitOpsCard`), and a
press shows the GitOps section, which counts what lives in *or deploys
into* the scope. Two places, read-only:

- **The Overview** (`1`): read once while it shows, in the context and
  namespace shown (every namespace too), the lists `KubeHealth.reads` names
  that the context serves and lets be listed — pods (200), the workloads,
  ReplicaSets, Jobs, CronJobs, Services, Ingresses, PDBs, HPAs, Argo's
  Applications, Flux's Kustomizations, HelmReleases and GitRepositories,
  cert-manager's Certificates (500 each) —, one bounded GET each as whole
  objects, four asked at once (`KubeClient.getAll`: with 100 ms a list,
  one after the other took 1.5 s, at once 0.84; answers decoded in their
  order) (the checks read specs: decision 33, a stated addition to 3.9's
  "nothing extra is read"), never a Secret or a ConfigMap, no watch;
  decoded and checked off the main thread (`KubeBlocking`), what may carry
  a secret dropped as each list is decoded (`KubeHealth.kept`: env values,
  Helm values, Argo's parameters, jsonnet's `extVars`/`tlas`, every patch,
  Flux's `postBuild.substitute`, generator `elements`, an operation's raw
  `manifests` — in `spec` and `status` alike, since Argo copies the whole
  source into `status` —, a URL's userinfo in any string
  (`GitRemoteURL.stripUserinfo(inText:)`), a message from
  its first manifest line on, the last-applied copy, managedFields); a list cut or refused said
  (`Report.notes`), and a Service's selection not judged from a cut pod
  list. Refresh reads again; hidden, what was read goes. The count sits by
  the header (`KubeHealthCount`), the findings by check under the usage,
  each row opening its object (`openFinding`).
- **Ignore This Check** (K8S-G11; `KubeHealthIgnore`, `KubeHealthIgnores`
  (pure), `KubeHealthIgnoreStore`): a finding row's menu ignores its check
  for that object, or for its whole namespace, on that context — kept in
  `Kubernetes/health-ignores.json` under the support folder, never the
  cluster nor a setting. `KubeHealthSession` keeps the report as read
  (`whole`) and shows it less what is ignored, so the counts and an agent's
  facts follow; "N ignored" by the card's header and a detail's lists the
  rules that hide them, Stop Ignoring each.
- **A detail**: what its object says of itself (`KubeDetailSession.health`,
  from the one GET it made), and — where its tree read the lists — a
  Service's pods, an Ingress's Services (`KubeTreeSession.findings`,
  `KubeHealth.related`); nothing more is read.

**The pinned contexts** (decision 17; `KubePinnedHealth.swift` — the card,
pure, and `KubePinnedHealthSession`): `kubernetes.pinnedContexts`, a card
each across the Overview's top — its pods failing, its Deployments,
StatefulSets and DaemonSets not ready, its nodes not ready (`summary`, from
Table rows as the lists read them: `KubePodSummary`, `KubeWorkloadState`),
the first five named, a cut list said — in the namespace the page would
show it in (`agentDefaultScope`). One session for the app
(`KubernetesModel.pinnedHealth`, each window's page a viewer), read only
while an Overview shows on a page on screen — and again when the setting
changes there (`pinnedContexts` is published) —, one context after
another, again every 30 s: one page of rows a list (500,
`includeObject=None`, Metadata across namespaces), never a watch, through
each context's proxy in a spare slot (`spareClient`, `KubeProxies.Role.spare`:
never a browser sign-in, and a proxy opened only in a slot free as it
stands — nothing is closed for a card, so no kubectl or credential plugin
is started again every cycle, and the agents', the rail's and the
attention watches' proxies stay; no slot, a credential, Kubernetes off or
a context the kubeconfig lacks is the card's "Not read: …"). A press shows
its context on the page (`showPinned`). Hidden everywhere, nothing is read
and the cards go.

**All Pinned** (K8S-G9; `KubeAllPinned.swift` — the rows, pure, and
`KubeAllPinnedSession` — `KubernetesPageModel+AllPinned`, `KubeAllPinnedView`):
the header's All Pinned box on a kind's list puts that kind in every pinned
context into one list, a Context column first (production's in red), the
Namespace, then the server's columns as the first context read sent them,
the others' lined up by name. Each context is read as the cards are — one
page of Table rows a namespace (500, `includeObject=None`), in the namespace
the page would show it in, through a spare slot, one after another, again
every 30 s, never a watch — and only while the merged list shows on a page
on screen; its kind as that context serves it (`KubeAllPinned.kind`), a
context that serves none, has no slot or isn't in the kubeconfig said in the
line over the list. It is read-only: its table stands in for the list's (the
page's keys reach it), the list's verbs are refused (`allPinnedPress`), its
menu has only Show in <context>; ↩ selects that context, the kind in the
row's namespace, and opens the row's detail there, putting the merged list
away (`openAllPinned`). Every page's own: the page's filter's words narrow
it, the header's sort orders it.

**Which version runs where** (K8S-N11; `KubeVersionMap.swift` — the
cells, pure, and `KubeVersionMapSession` — `KubernetesPageModel+VersionMap`,
`KubeVersionMapView`): a workload's detail (a Deployment, StatefulSet,
DaemonSet or Argo Rollout) has "Across pinned contexts" on its Overview
while a pinned context other than its own exists — a row a context: the
images running (`KubeVersionMap.running`: its template's init containers
and containers' `image`, nothing else of the object kept), a commit where a
tag is shaped like one (`KubeDeployedCommit.candidates`), how long ago the
version changed (a Deployment's `Progressing` once its new ReplicaSet is
available, else its managers' newest write), and same or differs against
the detail's own. The detail's own cell is its object, never read again;
each other context is one GET of the same kind, namespace and name through
a spare slot (`spareClient`), once as the Overview shows and again on
Refresh — never a timer; a 404 says "not there". A production context's
cell is held (`KubeVersionMap.State.held`) until its Read is pressed —
Refresh passes it by. A cell pressed shows the object in its context, its
detail open (`openVersionCell`). Closing the detail or hiding the page
drops it all.

**Compare Namespace with…** (K8S-N6; `KubeNamespaceCompare.swift` — the
reduction and the verdicts, pure, and `KubeNamespaceCompareSession` —
`KubernetesPageModel+NamespaceCompare`, `KubeNamespaceCompareView`): on a
namespace's row or detail, the other side picked as Compare with… picks it
(`KubePicker.compare`: another context in this namespace, or this
context's other namespaces), then seven kinds compared — Deployments,
StatefulSets, DaemonSets, Services, HPAs, ConfigMaps, Secrets — as the
same, differs, only here or only there (a Secret on both, "both, by name
only"). Each kind is one bounded list a side (500), both sides together,
through each context's proxy (a background slot but the page's own),
reduced off the main thread as it is read (`prints`): an object kind to a
hash of what `KubeCompare` compares, without what each cluster assigns (a
Service's cluster IPs, node ports, health check port; a Deployment's
revision annotation; the name); a ConfigMap to its keys — the answer
carries the values, as any read of a ConfigMap does, and they are dropped
there, never compared, shown or kept; a Secret is never read as an object,
only its Table rows' names. A side that couldn't list a kind says so and
nothing of that kind is "only" anywhere; a cut list is said. Where either
side is production the reads are asked first (`actions.confirm`), nothing
listed before the button. The sheet shows the differences first, the rest
on Show the same too; an object kind's row opens its masked diff through
Compare with… (`compare`) — a ConfigMap's or a Secret's has none. Esc or
Close drops it all.

**Compare with…** (`KubeCompare.swift` (pure),
`KubernetesPageModel+Compare`; analysis 3.10, Aptakube's diff): on any
object — the detail's ⋯ and the row's menu (`compareVerb`) — a picker of
the other side (`KubePicker.compare`: every other context in the object's
namespace, then its context's other namespaces; `namespace` or
`namespace@context` typed), then one GET a side through each context's own
connection (the detail's answer reused for its side; the other in a
background slot; a 404 is a side that has none, said), both made
comparable off the main thread — stripped (`KubeManifestDiff.stripped`:
status, managedFields, the last-applied annotation) and without what names
each copy (uid, resourceVersion, creation time, generation, namespace, its
owners' uids) —, masked together (`KubeManifestDiff.masked`: a secret
env value `*** (before)` / `*** (after)` where it differs), as a
`KubeChangeDiff` in the right-hand pane where a timeline's change shows
(`showChange`; production on either side said). A Secret: its keys, each
value an HMAC-SHA256 under a key made for that one comparison and dropped
with it (`hashingSecret`: the same value the same hash, no hash comparable
with any other or looked up), replaced as the answer is read; on production
its GET is asked first, once a context and session (`secretConsent`), as
Show is. How it stands (`KubeCompareStatus`, the object's) shows in that
object's detail, or on the list's bar with none open; it ends — the read
cancelled, the words gone — with the detail, another object, context or
namespace, or the page hidden (`endCompare`). Reads only. Checked: `KubeHealthTests` (every rule, what needs a
whole list, the report's notes; the Overview's reads against the fake —
bounded, once, no Secret or ConfigMap, no watch —; a detail's and its
tree's findings; the pinned cards from rows, read while shown and not
after, a gone context said; Compare's two sides stripped and masked, a
Secret by keyed hashes, the picker, the page across two fakes with
production's ask) and the scenario's `kubernetesHealth`
(`E2ERunner+KubernetesHealth`): fake-dev's findings on `1` (the count
drawn) and one's detail saying its own (drawn); `fake-stage`, a fake of its
own, and fake-prod pinned, their cards read through their proxies as rows
(drawn) and nothing asked once hidden; a Deployment against fake-stage's in
the changes pane, its secret env value masked (drawn), and a Secret against
fake-prod asked first, compared by hashes.

### A tab's context

**A tab's context, and what helps type kubectl** (analysis 3.11,
2.8, 2.11, decision 18):
- *The pane-header warning* (`KubePaneWarning.swift`): `KubeCommandLine`
  (pure) reads the command a pane runs — or ran last
  (`PaneBlocks.latestCommand`, the title shell integration sets) — as zsh
  splits it (`ShellCommandLine`, shared with `TabKind` and Terraform),
  only `kubectl`, `helm`, `k9s` and `stern` (behind `sudo`,
  `env`, `watch`, assignments, in a pipeline), with `--context`
  (`--kube-context` for helm) and `--kubeconfig` or a `KUBECONFIG=` before
  it. `KubePaneWarning.resolve` (pure) settles the context in the design's
  order — the flag, the kubeconfig the flag names, the pane's pin, else
  the current context of the files a plain kubectl reads, which only says
  "probably" (a shell's own `KUBECONFIG` is out of sight) — and classes it
  with the current settings. `KubeAmbientContexts` (the app's) reads those
  files — `AppEnvironment.kubeconfigs` without the setting's extras, so
  guarded only `OVERTERM_KUBECONFIG`'s — the first time a kubectl-family
  title shows (`PaneBlocks.titleChanged`), and then only when one of them
  or its folder changes (`KubeconfigFileWatcher`: a dispatch source on
  each file and each folder, nothing below them — a kubeconfig in the home
  folder must not watch the home tree), or when a folder that wasn't there
  is at the next such title; never runs kubectl, never writes. A
  `--kubeconfig` is placed against the folder the command ran in (`./prod.yaml`,
  `$HOME/…`; `KubePaneWarning.kubeconfigKey`); a pinned pane's `--context`
  is looked up in its own `KUBECONFIG` (the pin's file, then Overterm's,
  extras too). Guarded, a file a command names is read only when it is
  `OVERTERM_KUBECONFIG`'s or a pin's (`KubeAmbientContexts.admitted`). The header's `KubeRunWarningLabel` shows
  `⎈ fake-prod` in the page's red for production, not again where the
  pin's own label says it.
- *New Task pinned* (`KubeTaskPin`, pure, in `KubeTerminal.swift`): the
  sheet offers every context but production, the repository's bound one
  first and picked; the task's tab opens as Terminal in this context
  opens one (`kubernetesTaskPin`: read again — gone or production now,
  refused before the worktree is made —, the binding's namespace on its
  context; the pin's file written only once the worktree is made, so a
  failed one leaves none), its agent started there.
- *Snippets* (`KubeSnippets.swift`, `KubernetesPageModel+Snippets`): a
  snippet of the Snippets store naming `${context}`, `${namespace}`,
  `${pod}`, `${container}`, `${name}` or `${kind}` is a submenu of an
  object's verbs where it fits (a pod's only on pods), filled and quoted
  for zsh (`${container}` the pod's default, one GET, a picker for
  several), its `{{…}}` asked for as Snippets asks, on production asked
  first with the line shown, typed into a tab pinned to the context and
  namespace (`runInTab` — recorded by a scenario).
- *Templates* (`KubeTemplates.swift`, `Resources/kubernetes/templates`,
  copied by `make-app.sh`; the user's in the support folder's
  `Kubernetes/Templates`, one of the same name winning): ⌘K's New
  Kubernetes <Kind> writes Overterm's copy (`KubeManifestEdits.writeTemplate`,
  0600 under `Kubernetes/Edits`, its `${namespace}` the one shown) and
  opens it in the editor, where the manifest bar diffs and applies it by
  2b's path; the buffer is never saved, so a Secret's value typed in it
  stays in memory, and the copy goes with its tab — which closes once it
  is applied (`onApplied`; 2.18: the typed value isn't kept open), what
  was applied said on the page.
- *Saved filters* (`KubeSavedFilters.swift`,
  `KubernetesPageModel+Templates`): the filter with its context, kind and
  namespaces (several in `namespaces`, the first in `namespace` too, so an
  older build reads one it can list), by name per context, in `Kubernetes/filters.json` under the
  support folder (an unreadable file set aside); the bookmark beside the
  filter and ⌘K (`Kubernetes Filter: <name>`) show it again, the context
  switched to, its `label:` and `field:` asked of the server.

Checked: `KubeTabContextTests` (the line's words, flags and wrappers;
flag, kubeconfig flag, pin and files in order, "probably", a lost pin;
New Task's offer; snippets' fit and quoting; every bundled template a
manifest with its namespace; a user's template winning; a copy's
permissions and removal; filters kept, replaced, removed, set aside) and
the scenario's `kubernetesTabContext` (`E2ERunner+KubernetesTabContext`):
titles set as shell integration sets them — never a kubectl run —, the
run's kubeconfig read and a `--context fake-prod` said (drawn), the file
rewritten as a `kubectx` would seen without a command and a plain
kubectl's "probably fake-prod" (drawn), the file put back; a task in a
repository of the run's own pinned to kind-fake and one to fake-prod
refused before its worktree; a snippet recorded on fake-dev and on
fake-prod after its question; the Deployment template's copy in the
editor; a saved filter shown again from another context.

### Node shells and in-place resize

**Node shell and in-place resize** (analysis 2.3, 2.6,
decision 20, Section 5's process table):
- *Node shell* (`KubeTabWrite.nodeShell`, `E` on a node, Node Shell in a
  Tab…): `kubectl debug node/N -it --profile=sysadmin --image=I --context
  C -n NS -- chroot /host sh -c '…'` — a privileged pod on the node, in
  its process, network and IPC namespaces, its shell rooted in the node's
  own filesystem (bash where the node has it). The image is the context's
  `nodeShellImage`, then its `debugImage`, then `kubernetes.debugImage`
  (it needs `chroot`; busybox has it). It goes 2a's tab-write path: the
  process class check (writable only, `shells` on, the context's
  `nodeShell` on), the review (create pods, pods/attach in the tab's
  namespace), the confirmation with the node's name typed on every class,
  the check again at the button, then typed into a tab pinned to the
  context (recorded in a scenario). kubectl leaves its pod
  (`node-debugger-N-…`); the confirmation says so.
- *In-place resize* (`KubeResize.swift` (pure: `KubeContainerResources`,
  `KubeResize` — `Field`, `Change`, `plan`, `qos`, `rebase`, the patch —,
  `KubeResizeDraft`), `KubeResizeSheetView`, `KubeWriteVerb.resize`):
  Resize in Place… on a pod (its menu and detail, ⌘K) opens a sheet of
  its regular containers' cpu and memory requests and limits as the pod
  says them; what is typed is checked (a quantity, cpu not in bytes or
  thousands of cores, memory not in millibytes (`512m`), a request under
  its limit, nothing removed, the pod's QoS class — `qos`, Kubernetes'
  `GetPodQOS` over its regular and init containers, a missing request its
  limit — the same after as before, as the server's `ValidatePodResize`
  insists: a Guaranteed pod's limit raised alone, a BestEffort one's first
  request, a Burstable one's limits made its requests are refused with
  why; something changed); a write still being checked is said in the
  sheet, the values kept; then the page's one guard path: the class
  check — refused with why where discovery lists no `pods/resize`
  (Kubernetes 1.33 and later serve it), as on a read-only context —, the
  review (`patch pods/resize`), the pod read again (`rebase`: the changes
  typed over it and planned again, so a limit lowered meanwhile or a class
  changed is refused before the confirmation; each change's from as it is
  now, one there already dropped, a container gone stops it), the
  confirmation listing each change with the kubectl it
  equals (`kubectl patch po P --subresource resize -p '…'`) and a warning
  that a controller's pod gets its template's values back, then a
  strategic merge patch of only what changed to `…/pods/P/resize`. The
  kubelet applies it; the pod's PodResizePending condition says if not.
  `FakeKubeAPI` serves the subresource (`servesResize`, off for an older
  server), cpu and memory only, a QoS class change 422 as the server
  answers it.

Checked: `KubeTabWritesTests` (the node shell's line, its confirmation,
off until its setting, reviewed then typed with the name, a wrong one
running nothing), `KubeResizeTests` (the values read, planned, refused,
rebased; the request and its kubectl; the server and class checks) and
`KubeResizePageTests` (the sheet, review before the read, the PATCH on
the fake, the pod's image untouched; an older server and read-only
contexts sending nothing), and the scenario's
`kubernetesNodeShellAndResize` (`E2ERunner+KubernetesNodeResize`): `E` on
a node refused until `kubernetes.contexts` turns kind-fake's `nodeShell`
on, then reviewed, asked with the name typed and recorded; a pod's
resize typed into the sheet's field, confirmed, landing on the fake; with
the fake no longer serving `pods/resize`, refused with why, nothing sent.

### Prometheus

**Prometheus** (`KubePrometheus.swift` (pure),
`KubePrometheusMonitor`, `KubernetesPageModel+Prometheus`,
`KubePrometheusViews`; analysis 2.1, 2.11, 2.17, Section 4, decision 16):
opt-in per context (`KubePrometheusUse`) — `metrics: prometheus`, or `auto`
set in its entry, or a `prometheus` field naming the Service as
`namespace/service:port` (`KubePrometheusService`; each part checked as a DNS label, a port a number
or an IANA name); unset, `metricsServer` or `none`, nothing is looked for.
The Service is found once for the context — kept while the page hides, by
the context, its use and its cluster and user; another of either, or
`retry` after a failure, looks again (`KubePrometheusMonitor.find`,
one GET each through the context's own proxy, Freelens's order
(`KubePrometheusProvider`):
`lens-metrics/prometheus`, then Services labelled
`operated-prometheus=true`, then the prometheus chart's
`app.kubernetes.io/{name=prometheus,component=server,managed-by=Helm}`
(v15 on, `.helm`), then its older `app=prometheus,component=server,heritage=Helm`
(`.helm14`) — the first by namespace and name, its first
port, the operator's `web`); a refusal is said with what to set. Its
queries go through the apiserver's service proxy on a **second `kubectl
proxy`** of the context's (`KubeProxies.sendPrometheus`; `KubeProxySpec.
metrics` — the same kubectl, environment and credentials, its socket
`<hash>-metrics.sock`): `KubePrometheusFlags` give it `--accept-paths` of
that one Service's `/api/v1/(query|query_range)$` (namespace, Service and
port escaped, anchored at both ends — kubectl matches the decoded path, so
another Service, another path of this one, `..` or `%2F` never matches),
kubectl's rejected paths and the pods' and nodes' proxies, and every write
method refused; a path that isn't one of the two is refused in Swift
before any socket too (`KubePrometheusRefused`). It is its own entry in
`KubeProxies` (keyed apart, a slot like any within `maxProxies`, never the
page's kept slot; a sign-in is the context's). The page context's is not
counted in the background's slots and never closed for a watch or a spare
read (`pageMetrics`; a request someone made takes it only idle, nothing
else to close). Its answers come from a process in the cluster, so their
bodies never stop the context: only kubectl's own stderr saying a
credential failed does (`KubeProxies.metricsProblem`); anything else is
the chart's problem. It is closed when no chart shows (`closePrometheus`)
— once the readings have stopped: a query checks for cancellation before
and after it goes, a metrics entry isn't opened for a cancelled one, and
the close waits for the cancelled readings — or idle. `connected` names
contexts (what `close` takes); `proxyLabels` every proxy, a metrics one as
`<context> (prometheus)`. The model's
monitor reads only what a page on screen wants (`prometheusWants`): the
Overview's `.cluster` chart — CPU and memory from cAdvisor over the range (Freelens's queries, `KubePromQL`),
raw across the cluster only up to 6 h (`KubeChartRange.rawClusterLimit`:
past it the lines aren't asked — `KubeChartQueries.refused` says why and
the chart offers 6 h — while the totals still are),
and the cluster's requests and limits of active pods against allocatable
(`kube_pod_container_resource_requests`/`_limits` joined
`* on(namespace,pod) group_left()` to `kube_pod_status_phase` Pending or
Running — kube-state-metrics keeps finished pods —,
`kube_node_status_allocatable`, instant `query`s) —, a pod's or a claim's
chart in its detail's Overview, and the PVC list's Used column
(`KubeVolumeUsage`: `kubelet_volume_stats_used_bytes` against `_capacity_bytes` by claim,
every minute; a namespace, the set picked as `namespace=~` through
`KubePromQL.regexLiteral` — RE2's metacharacters escaped before the
string's —, or every one), and the Pods list's shares in its wide view
(`KubePodShares`, pure; metrics.md 2.1, M5b: `%CPU/R %CPU/L %MEM/R
%MEM/L`, the list's metrics-server sample against each pod's containers'
requests and limits from kube-state-metrics — one instant query a
namespace picked, after the probe (its job pin, KSM 1.x's names), read
with the columns and every 5 min, kept by namespace in
`KubeShareReading`; each pod's containers counted in the same union —
a native sidecar too (`kube_pod_init_container_info{restart_policy="Always"}`,
KSM 2.10), since metrics-server's usage counts it — and a pod's sum kept
only where every container sets it, so a pod with an unlimited container
has no limit share, said; a pod sampled with more containers than KSM
lists (a sidecar older KSM can't tell) has none either; a limit's share
orange from 80%, red from 100%. Read only while metrics-server serves
the usage it divides. Across every namespace, or more than ten, none is
asked and that is said; without Prometheus the cells are a dash and one
sentence (decision 10) and no pod object is read. `k8s_top` gives the
same shares: a named pod's from its own GET (a failure said), a
namespace's from the same query asked for the call where the context
opts in (`KubePrometheusMonitor.agentShares`: the metrics proxy in a
background slot, the queue as an agent — the one exception to "only
while a chart shows", analysis.md §4), else what the list last read
whole; with containers listed, a pod's shares on its own `(pod)` line).
`FakePromQL` evaluates the shares' union on raw kube-state-metrics series
(`or`, `and on`, `== on() group_left()`, `label_replace`). Every sum goes over one series a container
first — a gauge `max by (namespace,pod,container)`, a counter's rate
`sum by` — so a restarted container's lingering series isn't counted
twice, and kube-state-metrics' series `max by` what identifies them (two
replicas scrape the same); cAdvisor's `container!="POD"` sandbox is left
out. A chart's range (`KubeChartRange`: 1 h, 6 h, 24 h, 7 d; the
app's, the picker's) is `query_range`'s start and end (rounded down to a
step) and step (120 points, a week's 168), a `rate()` window Grafana's
`$__rate_interval` (`KubeRateWindow`: a step and a scrape, four scrapes
at least, whole minutes; the scrape taken as 60 s), asked again a step
later (a minute at least). Every query carries `timeout=20s`, and its
answer is given up after 25 s (`KubePrometheusMonitor.fetch`, the query
cancelled), said as Prometheus's own timeout. Answers are read
bounded, off the main thread (`KubePrometheusReader.answer`: 8 MB at most
parsed — walked as Foundation's arrays, a pair checked by class rather
than bridged to `[[Any]]`, which doubled an 8 MB answer's 150 ms
(stage M12) —, 2,000 series, 2,000 points, `NaN` and
`Inf` left out; a vector, a matrix or a scalar; native-histogram series
skipped and counted; `warnings` and `infos` kept as the chart's notes,
three at most; Prometheus's errors and the apiserver's Status said). A
line breaks where two points are more than two steps apart
(`KubePrometheusReader.segments`), never bridged.
Without Prometheus no picker shows: the metrics-server sparkline says it
covers the time shown; with it the sparkline gives way to the chart.
**The probe** (`KubePromProfile`, pure but for `probe`; metrics.md 4.3,
4.4) asks, once a context and only when a chart that depends on it shows
(the cluster's, a Metrics tab's — a volume's and the PVC column's don't), four
instant queries one after another: what exists and each metric's series
count (`count by (__name__)` over the metrics the charts read and the
mixin's rules), the duplicates (one `or` union, each arm tagged
`overterm_s`: cAdvisor by job and `metrics_path`, kube-state-metrics'
jobs, whether cAdvisor's series carry `node`), the cAdvisor job's own
scrape (`600 / max(count_over_time(up{job=…}[10m]))`, rounded to 15, 30
or 60 s) and, where Prometheus scrapes itself, its oldest sample. Every
chart waiting meanwhile shares the one probe (`KubePrometheusMonitor.
profile`). From it: `metrics_path="/metrics/cadvisor"` pinned where
kubelet's two paths both carry cAdvisor's counters, the first
kube-state-metrics job where two answer, the node label (`node` or
`instance`), the rate window's scrape, kube-state-metrics 1.x's names or
its absence (said), the retention hatched as a band ("Prometheus keeps
data from Oct 28"), and agent mode — an agent's `unavailable`, or a 404
that isn't the apiserver's — said in the chart's place and never asked
again within the hour. A first query Prometheus refuses leaves the
profile unknown and the charts read as before it. It is kept in memory
with the context, its Service, use and cluster, and asked again after an
hour while charts show, on a 404 or 422, or by `forgetProfile` (the
scenario's). **Tiers** (`KubePromTier`): the cluster's lines from the
mixin's node rules, else node-exporter, else raw cAdvisor where
`KubeQueryCost` allows it (6 h across the cluster; past it the sentence
says about how many samples it would read); a pod's raw over an hour or
less (a 5-minute rule smooths a spike away), its rules past it; requests
from the mixin's active-pod rules where they exist. The caption names the
tier and the scrape. `KubeQueryCost` (pure) also holds the namespace,
subquery, name-regex and ranking caps the later charts use. Every empty
or partial chart says why from one table (`KubeChartEmpty`: the 403s on
`services/proxy` and metrics.k8s.io, the credential failure, the
filter's 403, `bad_data`, a timeout, busy…), and the reader says which
it was (`KubePrometheusReader.Failure.Kind`). **The queue**
(`KubePromQueue`, an actor, one a context, Service, use and cluster —
another of any is another queue — the probe's and the charts' queries
alike): 4 in flight, identical queries joined, one
nobody waits for dropped or cancelled (cancelled on its way, it keeps its
place until it ends but is never joined again), visible charts first, then a
ranking, a peak, sizing, an agent's below every page's and holding at
most 2 places; a 429's `Retry-After`, or a 503's that has one, pauses the context (whole
seconds only, at most `maxPause`, the sentence saying the pause taken; a
503 without one is said in the apiserver's words), a
credential failure or a `services/proxy` 403 stops it (said once; a
sign-in, `retry`, makes every queue again). Requests and limits from the
active-pod rules are `max by` their pod's labels before the sum, as the
raw tier is: the rule keeps kube-state-metrics' `instance`. The fake's Prometheus kinds
(`FakePromProfile`: kube-prometheus-stack, the prometheus chart, without
node-exporter, kube-state-metrics 1.x, containerd, agent mode) answer the
probe as fixtures; `refusePrometheusProxy` answers as the apiserver
would (a 403, a 429 with its `Retry-After`).
**A chart** (`KubePlot` (pure), `KubeChartView`; metrics.md 3, 5 —
since Activity's stage 4 `Charts/`'s `TimePlot` and `TimeChartView`,
which Kubernetes calls by these names, `KubeChartNames`) is
`KubeChartData` — its series, each with a role (usage, or a reference
line: request, limit, allocatable, capacity, quota, guide), the window,
the unit, the step, a `version` its maker changes with the data — drawn
from a `KubePlot`: the y axis rounded to nice values from 0 (bytes in
binary units) reaching every visible reference line, 3–5 ticks, time
ticks on whole local minutes, hours or days 70 pt apart, a `CGPath` per
series run (broken past two steps, never bridged) and per stacked band
(cumulative in legend order), min/max decimation past a point a pixel
column (peaks kept), the references stepped and labelled at their right
ends, and the tracks hover searches. It is built off the main thread
(`KubeChartState`, `Task.detached`) whenever `(version, size, hidden
series, Lines)` changes — its `Key` — and published in one assignment.
`KubeChartView` draws it in one `Canvas` pass (the renderer made
`nonisolated`); the y labels, the reference names, the time axis, the
header and the legend are `Text(verbatim:)`. The crosshair is
`KubeChartCursor`, one per scope (a `KubePrometheusChartView`'s charts
share one, held in its `@State` — held, not observed, so a hover never
runs that body): hovering moves it (`onContinuousHover`, snapped to the nearest
point by binary search), and only `KubeChartOverlay` observes it — the
crosshair, the hovered points and, on the chart under the mouse, the
tooltip (`KubeChartTooltip`: the time local with its zone, `Nov 7,
14:32:15 GMT+3`, the series by value, each line with the usage's share),
laid in an overlay so the series layer is never laid out or drawn again
(`KubeChartDraws` counts, by chart and window, both layers' draws, the
tooltip's and the cursor holder's bodies; `kubernetesPerf` moves the
crosshair 200 times over 13 series of 300 points beside a second chart,
both in a parent holding the cursor as the app does: ≤ 2 ms a move, no
series draw, no parent body, and the plot built in ≤ 5 ms;
`kubernetesPrometheus` hovers the Overview's CPU chart and checks the
memory chart beside it draws the crosshair, no tooltip, no series). The legend (more than three
series wrap under the header, `KubeFlowLayout`) isolates a series with a
click, adds or removes one with ⌘-click, dims the others to 25% while
hovered; "Lines" toggles the reference lines together. Colours:
`ChromeTheme.chartPalette` — `KubeChartPalette`'s ten, each 3:1 at least
against its card in both appearances — and the lines' fixed by meaning
(request green, limit red, allocatable and capacity grey, quota purple),
each with its own dash too. VoiceOver reads `KubeChartSummary` ("CPU, last
1h: 750m now, peak … at 14:10, request …") and the series through an
`AXChartDescriptor` (`KubeChartDescriptor`, made `nonisolated`); a chart's
identifier is `kubernetes.chart.<subject>.<measure>`, the subject naming
its object (`cluster`, `pod.shop.web-8k2`, `volume.shop.data-db-0`). The
charts on screen are in `KubeChartRegistry` from appearing to
disappearing, an entry per view (its token) with its window (its
`ChromeTheme`) — two windows' Overviews, or a detail's new view shown
before the old one goes, never take each other's entry. Only on screen:
a chart view a `LazyVStack` built ahead, or kept after it scrolled off,
still hears its data change and its plot built, and once put back an
entry nobody removed — a chart of 0×0 with no plot (`drawn=0`) that a
lookup by identifier found before the one shown; so it registers only
between its `onAppear` and `onDisappear` (`KubeChartState`'s `appear`,
`disappear` and `register`, which does nothing off screen —
`KubePlotTests` checks it), and its entry goes when its state does. `OVERTERM_DUMP_LAYOUT` prints a
line for each of its window's (series, points, drawn after decimation,
the axis's top, references, source, tier, the size it was laid out
at), and the scenarios read it — a chart below the fold scrolled to
first (`revealChart`), as a person would. A Prometheus reading becomes a chart through `KubeChartData.of`:
the cluster's CPU and memory with active requests, limits and allocatable
as flat lines, a claim's used against its capacity (stepped); a
Metrics tab's are `KubePromTabCharts`' (below).
**A pod's Metrics tab** (`m`; `KubePodCharts` (pure), `KubeMetricsTabView`,
`KubernetesPageModel+Charts`; metrics.md 2.2–2.4, stage M3a) is the
detail's last tab where `KubeObjectRef.hasMetrics` (a pod, for now). It
reads nothing of its own: showing it wants the pod's PodMetrics as its
Overview's usage block does (`metricsDetailsOnScreen`), and draws the
ring — Live its raw tier (15 minutes, the ring's breaks kept as
`KubeChartSeries.breaks` with `breaksMarked`, its step the samples' own
spacing: metrics-server at `--metric-resolution=60s` samples a minute
apart however often it is asked, and the ring's break rule counts its
`window` — `KubeMetricsSample.resolution`), 6h its minute buckets
(CPU the minute's mean, memory its peak, so the spike before an OOM
survives), the window ending at the last poll so it stands still between
polls. `KubeMetricsRange` is the page's (`metricsRange`, in memory);
`,` and `.` step through the ones that can be picked — without
Prometheus Live and 6h, 1h, 24h and 7d greyed, needing it (with it, see
the Metrics tab over Prometheus below). `KubePodCharts.build` makes the pod's
CPU and memory stacked by container — its native sidecars (init
containers with `restartPolicy: Always`) among them, as the pod's total
counts them — then a section a container — kubectl's default
container first, a picker past four — with the spec's request and limit
as reference lines (a pod's only when every container has one: a
partial sum misleads), chips (`KubeChartChip`: `48% of request`, `12% of
limit`, `no limit`, `working set 93% of limit · OOM risk` red past nine
tenths) and the caption ("Sampled from metrics-server while shown since
14:02, every 15 s"). A container's `lastState.terminated` with its
`finishedAt` is a `KubeChartMarker` on its charts and the pod's (an
OOMKill red, another end orange; drawn by `KubePlot.markers` as a faint
line and a tick, `markers=N[kinds]` in the dump): its popover's Previous
Log (`openMarker`) is the Logs tab on that container with Previous on,
saying when only the last of several instances is kept (see Change
markers below). The charts' context menu's Logs from Here
(`logsFromHere`) is the container's log from a minute before the
crosshair (`KubePodLogSession.read(from:)` → `sinceTime`, never with
`sinceSeconds`; read once, not followed, its head kept — no `tailLines`,
which kubelet applies after `sinceTime`, but `limitBytes` and the feed's
5,000 lines, `fromCut` saying more came since; no older lines asked;
Whole Log goes back), saying when its first line kept is well after it.
The charts are built only when what they come from changes
(`KubePodChartsKey`: the reading's time, the object's resourceVersion,
the range): the tab's body runs on every row event and list poll. The charts sit in a `LazyVStack`
(`KubePodChartsList`, page-free, what `kubernetesPerf` hosts: ten charts
first drawn in ≤ 50 ms); they share one cursor in the tab's `@State`, its
body counted (`kubernetes.detail.metrics`). Copy as kubectl there is
`kubectl top pod … --containers`. `kubernetesCharts` (in `kubernetes`)
checks the references, the marker, the caption, the ranges, a held
crosshair's tooltip with no series or tab body drawn again, the marker's
previous log and Logs from Here's `sinceTime`; `KubePodChartsTests`.
**The Metrics tab of a workload, an HPA, a node, a namespace**
(`KubeObjectCharts` with `KubeWorkloadCharts`, `KubeHPACharts`,
`KubeNodeCharts`, `KubeNamespaceCharts`, all pure over `KubeChartBuild`;
`KubernetesPageModel+ObjectCharts`, `KubeObjectChartsList`; metrics.md
2.5–2.8, stage M3b). `KubeObjectRef.metricsSubject` (`KubeMetricsSubject`)
says which; `objectMetricsDetails` is what each tab polls while it
shows, through the monitor's details (at most three a context):
a workload its pods' PodMetrics by its selector (`.workload`, once the
object's read says it), its own object every minute (`.replicas` →
`KubeReplicaStatus`) and its HPA when one targets it — found with one
HPA Table read in its namespace as the tab opens, matched on its
Reference (`KubeChartLookups`, never repeated while it shows); an HPA
itself (`.hpa`, 15 s); a node its NodeMetrics and its pods as objects
every 5 minutes (`.nodePods`: `fieldSelector=spec.nodeName`, `limit=250`,
decoded off the main thread to requests and phase — `KubeNodePods`,
nothing else kept, env values never), and on "Sample Top Pods" its
largest-request pods' namespaces (at most four, `.nodeTopPods` →
`KubeMetricsTarget.podsOn`, every 30 s, stopped after 15 minutes with
Sample Again; nothing more when the page's list already samples every
namespace); a namespace its pods' PodMetrics and its pods as Metadata
rows every minute (`.namespacePods`, paged: `KubeNamespacePods`, each
pod's owner — a ReplicaSet's Deployment by `pod-template-hash` — and
its status as a phase, `KubePodPhase`), its ResourceQuota read once
(`KubeQuota`). `KubeMetricsTarget.every` spaces the slower reads. The
ring keeps a sum's parts beside it (`KubeUsageParts`): a workload's
pods each (`.pod`, at most 50, past that the sum alone), its revisions
(`.part`, from PodMetrics' `pod-template-hash` or
`controller-revision-hash`, `KubePodMetrics.revision`), a namespace's
workloads by owner, else by name (`KubeWorkloadName`), the 30 using
most. The objects' own numbers go to `KubeStatusHistory` (the monitor's
`statuses`, kept and dropped with the ring: a point only on a change,
held to the last reading, a break where unread, 6 hours, 50 keys, an
hour after). The builders: a workload's CPU and memory Per pod (its top
five by their last 15 minutes as lines, against one pod's template
request and limit) or Total (`KubeWorkloadView`; the top five stacked
at the total's times — `KubeChartBuild.align`, pods on different nodes
are stamped apart — and "other", against the template × replicas;
Per pod is the default at five pods or fewer, decision 13), CPU by
revision labelled from the History tab's revisions ("rev 3
(nginx:1.27.2)"; its reads made once as the tab opens), its replicas
stepped (`KubeChartData.stepped`) with its HPA's bounds, and its HPA's
charts beside; an HPA's replicas against min and max with
ScalingLimited as a band (`KubeChartBand`, drawn by `KubePlot.bands`,
`bands=` in the dump) and "flapping" past four scales an hour, each
metric against its target; a node's CPU and memory against what its
active pods request, its allocatable and capacity, its pressure and
cordon as bands (`KubeNodeFacts`, since the condition's transition or
the taint's `timeAdded`), its pods against `allocatable.pods`, its
top pods stacked; a namespace's by workload — the top eight and
"other" — against its quota, and its pods by phase, stacked. Each says
why a part is left out (`notes`). Built only when what they come from
changes (`KubeObjectChartsKey`); `kubernetesPerf` checks a 50-pod
Deployment's tab built and drawn in ≤ 50 ms; `kubernetesCharts`'s M3b
part (`E2ERunner+KubernetesObjectCharts`) checks each tab's charts,
references, bands, its reads and nothing hidden; `KubeObjectChartsTests`.
Without metrics-server (or with the context's metrics off) only an HPA's
tab reads anything: the others' details are empty and their lookups
(the HPA Table, the History tab's revisions, the quota) wait until
metrics-server serves, each marked asked only once started. A
namespace's workloads named from its pods' names before its rows are
read give way to the owners' ids once they are (one series each); a pod
the rows say has no owner is `Pod/<name>`. A node's top pods are those
Sample Top Pods reads (`topPodsPicked`: the first four namespaces'),
never a pod it doesn't. A stepped chart's fill steps with its line.
Hidden, every reading ends, what was read goes, the metrics proxy closes.
**Change markers on every chart** (`KubeChartMarkers`, pure, and
`KubernetesPageModel+ChartChanges`; metrics.md 3.2, stage M4). The join
reads nothing of its own: `KubeChartChanges` is what the detail holds —
a workload's History (`KubeTimeline`'s entries, read once as the tab
opens: revisions, restarts and rollbacks blue as rollouts, Helm
revisions blue, scaling grey, warnings yellow), else the detail's own
events (asked once: its warnings, an HPA's `SuccessfulRescale`), and its
pods' states (`KubePodStates`: each container's restarts and last
termination, decoded off the main thread from one bounded read, env and
all dropped) — a pod's own GET, a workload's pods by its selector with
`limit=250` (past it, said) and its answer read only up to
`KubePodStates.maxBytes` (16 MB, `KubeClient.get(_:maxBytes:)`: past it
the read stops, the connection closes, and it is said), every
`podStatesInterval` (60 s) while the tab shows on a page on screen,
stopped by a 403, a failed sign-in or an answer past the bound and said
(not a `KubeMetricsMonitor` target: a workload's tab already takes the
three a context polls); never without metrics-server (nothing would be drawn) or with the
context's metrics off. `KubeRestartLog` keeps the restarts seen between
two reads (200 at most, dropped with the detail): one whose termination
changed meanwhile is that termination, at its exact `finishedAt` (kept,
since the status keeps only the last); another is "restarted between
14:02 and 14:03". A pod's charts carry its terminations, restarts and
events, a container's its own; a workload's every chart its History and
its CPU and memory (W1, W2) every pod's, named by pod. Each chart keeps
the newest 50 in its window (`KubeChartMarkers.cap`), the older folded
into "+N earlier" at its left edge (`KubeChartData.earlierMarkers`), and
says "events: last hour" (`markerNote`) when its window reaches past the
hour events are kept and its tab joins events (`eventsJoined`: a
History once read, which reads them, or the object's events once loaded
— whether or not any came back, since a quiet 6h chart is when it
matters). A marker's click opens its popover (`KubeChartView`:
kind, time, what changed, the button `KubeChartMarker.Opens` says —
Previous Log, a workload's pod's on that pod's Logs tab (`KubePodLogSession`
keeps a pick made before the pod is read), Show Diff on its History
entry, marked (`markedEntry`), with the diff in the changes pane, Show
in Events — and Show ±30 min); ⌥-click is Show ±30 min:
`KubeChartWindow.around`, the page's `metricsWindow`, every chart of the
tab narrowed to it from 6h's minute buckets (`tier`: a window starts at
least 30 minutes back, past the raw 15, so always that tier; then
`narrow`), nothing asked; the picker says Custom with Reset; a range
picked, `,`/`.`, Esc (before it closes the detail) or another object
ends it, and a window with nothing sampled says so. `KubeChartMarkersTests`;
`kubernetesCharts`'s M4 part checks a Deployment's rollout on every chart,
a pod's OOMKill on W2 from the states' read, the window, Esc and the
History entry with its diff.

**The Metrics tab over Prometheus** (`KubeMetricsSpan`, `KubeChartSource`,
`KubeTabQueries`, `KubePromTabCharts`, `KubeChartCache`, all pure;
`KubeTabReading` and the monitor's `.tab` want;
`KubernetesPageModel+Charts`; metrics.md 3.3–3.5, 4.7, 6.1, stage M6).
Where the context's Prometheus is found (the tab wants `.locate` until
it is — where it is, nothing read), a pod's, a workload's, an HPA's and
a node's tab pick every range (a namespace's too since M7): Live, 1h,
6h, 24h, 7d (`KubeMetricsRange.prometheusStep`: 30 s, 60 s on a
minute's scrape, 2m, 5m, 30m — at most 336 points — the end on a step;
refreshed every step, minute, 2, 5, 15 minutes) and Custom (`.` past
7d, or its button: `KubeCustomRangeView`, two dates checked by
`KubeChartWindow.custom` — the start before the end, the end not in the
future, the start within the probed retention or 30 days). A drag across
any chart (`KubeChartView.zoom`; the band `KubeChartCursor.selection`,
drawn by every overlay of the scope) pushes a `KubeChartWindow` (`.zoom`)
on the page's `metricsZoom` stack — Reset or Esc pops one — asked at its
own step (`max(scrape, nice(span ÷ 250))`) and never refreshed; with
sampled numbers it only narrows the axis, from the tier it was drawn
from (`sampledTier`). Without a pick the tab opens on Live where
metrics-server answers, on 1h where it is absent or down and only
Prometheus answers (decision 7) — Live while discovery hasn't said.
`KubeChartSource.pick` is the ladder: sampled without Prometheus;
`mixed` in Live with both — the sampled charts, plus what has no sampled
form (`KubeTabFamily.prometheusOnly`) over 15 minutes; `prometheus` for
1h on, a marker's window, Custom, and Live without metrics-server — no
metrics.k8s.io read then (`metricsDetailsOnScreen`). The tab's request
(`KubeTabRequest`: whose — `KubeTabSubject`, the object's facts read once
a version: a pod's CPU limits and host network, a workload's HPA, never
what moves with a scale —, the span, the families) is a
`KubePrometheusMonitor.Want.tab`; a new request for the same object over
the same span (`carries(from:)`) takes the last one's answers over until
it is read, so the tab never flashes "Asking Prometheus…"; its
poll resolves the span with the profile's scrape, plans the queries
(`KubeTabQueries.plan`: the tier, raw over an hour or less, the mixin's
rules past it; a pod's containers' CPU `sum by (container)(rate)`,
memory `max by (container)` — `max_over_time` past 5-minute steps —,
throttling (throttled ÷ periods over 5 minutes at least, only where a
container has a CPU limit), network (one union tagged `overterm_s`: rx,
tx, drops — none for a host-network pod), restarts a step (each
container's count against its own `offset` a step back, clamped at 0 —
never a window one step wide, which Prometheus 3's left-open ranges
leave a sample in) and the OOMKills kube-state-metrics saw (such a rise
`and` a last reason of OOMKilled, `or` cAdvisor's OOM events' increase
over the step and a scrape), from 24h C1's peak band
(`max_over_time` of a short rate, one pod's subquery) and C2's RSS; a
workload's pods matched by name (`podPattern`, regex-escaped then
string-escaped) `sum by (pod)`, its replicas in kube-state-metrics' own
names, its restarts and its HPA's; an HPA's replicas and metrics against
their targets (`kube_hpa_*` on 1.x); a node's usage and what its active
pods request in one union, its active pods, its conditions as bands, its
largest pods — those only while their group is on screen
(`KubeObjectCharts.Group.readsWhenShown`, `metricsGroupShown`)) and asks
them through the context's queue, each its own task, four in flight.
Range queries go through `KubeChartCache` (per context: 96 entries, 12
MB, keyed by the query, the range and the step; an answer merged off the
main thread — `KubeChartCache.merged`, which counts where it ran
(`mergeThreads`) — and only `put` there if the query's `version`, from
a count no cache repeats, is what it was before the merge: kept over
meanwhile, merged again; its key gone (another range, the cache
dropped, evicted) or the reading cancelled, never kept): a refresh asks from
`max(2, ⌈(scrape + 30 s) ÷ step⌉)` steps before the last answer's end
and replaces from there, nothing at all within a step; another range of
the query is dropped; nothing failed or cancelled is merged; dropped on
a context, cluster or use change and 10 minutes after the last reading
(`cacheLifetime`). A query that fails keeps its last answer, the failure
said under the charts; agent mode and the stopping failures as the
other charts say them. `KubePromTabCharts` builds the same charts as the
sampled tab from the answers — a pod's stacked by container then each
container's against its spec — C1's peak band a faint area behind its
CPU (`KubeChartRole.peak`: in the legend, never stacked or summed), C2's
RSS a series hidden until its legend item is clicked (`offByDefault`) —,
plus C3 (against the 25% guide; "No CPU limit: never throttled"), P3 and
P4; a workload's top five by the
range's mean or its total and the rest against its template, by revision
from its pods' names (a Deployment's ReplicaSets), W4, W5 and its HPA's;
an HPA's H1 and H2; a node's K1–K5 and K3 — or, `addOnly`, adds the
Prometheus-only ones to the sampled, its earlier OOMKills on the sampled
CPU and memory too. The OOMKills are markers on the
step (`KubeChartChanges.ooms`), one a run of steps, left out where the
container's `lastState` marks it exactly. Live pauses after 15 minutes
without input in the window (`metricsIdleLimit`: a key, a mouse move
over the tab), "Paused · Resume", nothing read meanwhile; any other range
or a hide ends it, and its idle time counts again from when it runs again. The detail's Overview no longer charts a pod over
Prometheus: its Metrics tab does. `KubeMetricsSpanTests`,
`KubeTabQueriesTests`, `KubeMetricsTabPrometheusTests`;
`kubernetesCharts`'s parts 2, 4 and 11 (Live's throttling from a
15-minute query_range, 1h raw and 6h from the rules over only the
Service's two paths, a zoom asked at its step and not refreshed, Reset).

**A workload's pods by owner, its top five and the rest; a namespace's
over Prometheus** (`KubeTabSelection`, `KubeTabRanking`, `KubeTabRankPlan`
in `KubeTabQueries`, `KubePromTabCharts.workload`/`.namespace`, pure;
`KubePrometheusMonitor`'s `rank`; metrics.md 2.5, 2.7, 4.5, 4.6, stage
M7). A workload's pods are chosen by owner, in tier order
(`workloadSelection`): the mixin's `namespace_workload_pod:kube_pod_owner:relabel`
(a Deployment's, StatefulSet's, DaemonSet's; `workload_type` lower case),
else kube-state-metrics' `kube_pod_owner` — a Deployment's through its
ReplicaSets (`kube_replicaset_owner`, each `max by`, so two replicas of
it count once), keeping each pod's `replicaset` —, else the pods' names
(`podPattern`, said "pods matched by name"); every usage, restart and
OOMKill query is `(… by namespace, pod, container) * on(namespace,pod)
group_left() <owner>`, its raw selector keeping a prefix of the pods'
names beside the join (`podPrefixMatcher`, cut at 58 as Kubernetes cuts
a generated name), so it reads the workload's series, not the
namespace's. The top N is two reads: the ranking, one instant
`topk(5, …)` a measure at the span's end (`time`, a window's too) over
the whole span — CPU the counter's rate over it (no subquery; at least
four scrapes), raw only under `KubeQueryCost.rankingSamples` (a
workload's own series, counted first with its pods — `KubeTabCount`,
one `count by (pod)` —, the namespace's, else the cluster's), else over
the last 24h, said; memory the rules' average, or raw de-duplicated in
a subquery over 24h at most and a workload's 50 pods at most
(`KubeQueryCost.subquery`) — its two queries at once, below the visible
charts in the queue (`.ranking`), which are asked meanwhile (the five's
once it answers), and kept in the reading
(`KubeTabReading.ranking`, carried to the next request of the same object
and span) for 10 refreshes of the same span, tier and selection; then the
range queries: the total by owner, the five by name (`podsMatcher`, each
regex-escaped then string-escaped), and a Deployment's ReplicaSets
(`sum by (replicaset)`: kube-state-metrics' own, else read off the pod's
name). The charts: Per pod the five as lines (the default with five
replicas or fewer), Total the five stacked with "other" (the total less
them) against the template × replicas; W3 a line a ReplicaSet labelled
from its History. A namespace's tab (`KubeTabSubject.namespace`) reads
over Prometheus from 1h (Live stays sampled): its total, its top eight
workloads (`ownersIn`: the rule, or kube-state-metrics' owners — a
ReplicaSet's pods its Deployment's — as `workload`/`workload_type`; a pod
of nothing is in "other"), from the rules where they are, else raw only
below 2,000 series (`KubeTabQueries.namespaceCount`, one instant count
kept with the profile, `KubePromProfile.namespaceSeries`; one that fails
refuses raw for that reading, `KubePromProfile.uncounted`, never kept,
counted again at the next refresh — `namespaceRawRefusal`, which the idle
chip obeys too); its pods by
phase, its ResourceQuota's hard and used requests over time (the tightest,
`requests.cpu` before `cpu`; else the quota read as the tab opened), and
N3's chip — what its active pods request less what they use, averaged
over the range (an instant subquery; without rules only to 24h).
`FakePromQL`'s `group_left(l…)` copies those labels, so the owner joins
are shown on data. `KubeTabTopNTests`, `KubeMetricsTabPrometheusTests`;
`kubernetesCharts`'s part 5 (a Deployment's two ReplicaSets labelled with
their revisions, the ranking once a measure, the five by name; its
namespace by workload against its quota).

**The Overview's usage by namespace and node; a claim's fill forecast**
(`KubeClusterCharts.swift` — `KubeClusterCharts`, `KubeNodeStripRow`,
`KubeVolumeForecast` and X3's and X4's queries, pure —,
`KubeClusterChartsView` (`KubeClusterSampledView`, `KubeNodeStripsView`),
`KubernetesPageModel+ClusterCharts`; metrics.md 2.9, 4.6, stage M8). The
Overview's charts replace its sparklines and its requests block. Sampled
(no Prometheus, or not found yet): the cluster's ring key (X1, X2) against
the nodes' allocatable and capacity — the `/nodes` read the monitor
already makes now keeps `status.capacity` too (`KubeMetricsReader.
nodeResources`, `KubeMetricsSample.capacity`) — with no requests line
(the rows carry no spec) and the chip "requests need Prometheus
(kube-state-metrics)"; and X4, each node's last 15 minutes from the
ring's list keys as the Nodes list's strips. From Prometheus, three
`KubeChart`s the page wants on the Overview (`overviewCharts`): `.cluster`
(X1, X2: its totals now with the nodes' capacity, `KubePromQL.capacity`;
the requests' and limits' shares of allocatable as chips, red past 100%
and said overcommitted — `KubeClusterCharts.chips`), `.namespaces(names)`
(X3, the namespaces picked — `KubeScope.names`, every one when none —,
`page.namespacesChart`: one instant `topk(8, …)` at the range's end over
the range — the mixin's per-container rule's average, else the raw
counter's rate where `KubeQueryCost` allows raw across the cluster (6h),
either past the samples cap over 24h, said — kept in the reading
(`KubeChartReading.ranked`) for ten readings or until the range changes,
at `.ranking` below the visible charts, its total asked beside it (an
`async let`: the ranking never holds a visible chart back); then the
eight by name, "other" the rest), and `.nodes` (X4: by the rule's `node`, else raw by the
profile's node label, at a sixtieth of the range — `KubeChartQueries.step`,
`max_over_time` past 5-minute steps so a cell keeps its peak — against
kube-state-metrics' allocatable by node, else the `/nodes` read's; the
50 hottest by name, "the 50 most used of N"). The monitor's chart reading
grew lines and instant answers by a label (`parts`, `partTotals`,
`partLabel`). `.cluster` and `.nodes` are `KubeChartQueries.unioned`
(metrics.md 4.2, 6.5): each measure's line carries its own totals
(`carried(by:)`) as one range union tagged `overterm_s` by measure, read
apart (`arm`), a total off its last point; with the lines refused the
totals are one instant union — 7 queries on open, 6 a refresh. Back
from an object the Overview opened (`KubeHistory.Origin.overview`,
`backToOverview`) returns to the Overview, the object ahead. X3 and X4 are drawn in `KubePrometheusChartView(.cluster)`,
sharing X1's and X2's crosshair; refused (raw past 6h), each says why and
X4 falls back to the sampled strips. A node's row opens its Metrics tab
(`openNodeMetrics`); its strips are `kubernetes.overview.heat.<node>.<measure>`
(`KubeHeatStrip` now takes a cell of any length and says whose it is).
X4 is one Canvas (stage M12): fifty rows as views — a button, two
`KubeHeatStripView`s, their shares — took the Overview's first draw to
70 ms, so `KubeNodeStripsView` draws the names (cut in their middle),
the strips (`KubeHeatStripView.draw`) and the shares in one pass at
`KubeNodeStripsLayout`'s places (pure: rows, columns, what a point is
over); a click on a name opens the node, the hovered strip's summary is
a label only `KubeNodeStripsHover` redraws, every row and strip an
`accessibilityChildren` element, and the strips go to
`KubeHeatStripRegistry` together (`show(_:token:window:)`).
A claim (V1, V2, the EFS rule): its available bytes and `-deriv` of
them over 6h — instant totals; `predict_linear` would extend the same
line, so it isn't asked —, the rate (`KubeVolumeForecast.rate`) giving the chip ("full in ~3 d", red under a
day; "not filling") and a dotted projection (`KubeChartRole.projection`,
drawn straight, never stepped) to a quarter of the range past now,
stopped at the capacity; "Inodes used" toggles V2
(`.volumeInodes`, `page.volumeInodesShown`, read only while on). A
capacity past 2^60 (EFS reports 8 EiB, `KubeVolumeUsage.unboundedCapacity`)
is no size: no capacity line, no %, no forecast asked, said in a sentence,
the PVC column "3.0Gi (no fixed size)". On a pod's tab C4 (`KubeTabFamily.fs`,
in Live too): each container's `container_fs_usage_bytes` (a device each
once) against its `ephemeral_storage` limit, only where the probe found the
metric — else, or where this pod's node reports none, the sentence that
the kubelet doesn't report it (containerd) and kubelet's stats need
`nodes/proxy`. On a node's tab K2's "node total" (MemTotal − MemAvailable
mapped by `node_uname_info`'s nodename, `KubePromQL.nodeTotalMemory`,
both sides `max by (instance)` first, so two jobs scraping one
node-exporter don't double it)
beside its pods' working set, only where node-exporter maps to nodes —
else the tab says so. `KubeClusterChartsTests`, `KubePrometheusTests`
(the ranking once and at the range's end, the nodes at a minute's step,
a claim's fill, an EFS claim's forecast never asked); `kubernetesMetrics`
(X1, X2 and X4 sampled), `kubernetesPrometheus` (X3 and X4 over the hour,
refused over 24h raw and sampled instead, from the rules over 24h at 24
minutes a cell; X1's capacity line and chips) and `kubernetesCharts`
part 6 (`prometheusVolumeForecast`: the chip and the projection, inodes
read only while toggled, an EFS claim with no line, no % and no
forecast asked; C4 on a pod's tab).

**A node's disks and network from node-exporter** (K6, K7;
`KubeTabFamily.disks`/`.nodeNetwork`, `KubePromQL.nodeDisks`/`nodeNetwork`
in `KubeTabQueries.swift`, `KubePromTabCharts.nodeExporterGroup`;
metrics.md 2.8, 4.6, decision 6, stage M8b). Node-exporter's series
are mapped to the node by `node_uname_info`'s nodename
(`KubePromQL.onNode`, K2's total's mapping too), never by host IP, every
series taken once an instance (a mount, a device) before it is summed.
Disks: `/` and `/local` (Bottlerocket's), tmpfs, overlay and squashfs
left out — each mount's size less available against its size, one range
union tagged `overterm_s`, a chart a mount ("25% used", red from 90%).
Network: the node's own interfaces (lo, veth, eni, cali, docker, cni
left out), received and sent a second at the tab's rate window. They
have no sampled form, so they are Prometheus' in Live too
(`prometheusOnly`; `addNodeExporter` adds them to the sampled charts).
They are the tab's last group, read only while on screen like the top
pods: `KubePromTabCharts.readWhenShown` maps each such group's title to
its families, `page.metricsGroupsShown` holds the ones on screen (the
group's header says so as it appears and goes). Where the probe found
node-exporter unmapped there is no group, and one sentence says the
node's memory total, disks and network are left out; a collector off
(no `node_filesystem_avail_bytes`, no `node_network_receive_bytes_total`,
both now in the probe's list) leaves out that chart alone, said; a node
with neither mount says so. Only the Service's `query_range`, GET only;
the kubelet is never reached. `KubeNodeExporterChartsTests`,
`KubeMetricsTabPrometheusTests` (read only while shown, in Live and over
the hour); `kubernetesObjectCharts`' `nodeExporterPart`.

**GPUs** (`KubeGPU.swift`: `KubeGPU`, `KubeGPUAllocation`;
`KubeGPUCharts.swift`; `KubernetesPageModel+GPU`; metrics.md decision 12,
stage M8c). From the objects, with or without Prometheus or
metrics-server: `KubePodCharts.Container.gpus` (an extended resource's
limit: `nvidia.com/gpu`, `nvidia.com/gpu.shared`, `nvidia.com/mig-*`,
`amd.com/gpu`), `KubeNodePods.Pod.gpus` (the node's pods as objects, the
read K1 already makes — read for a GPU node without metrics-server too),
a node's capacity and allocatable. `KubeGPUAllocation` says a node's "1 of
2 allocated · 1 free" and which active pods hold them (a click opens one),
a pod's containers', a workload's template times its pods; it shows above
the Metrics tab's charts whatever their source (`KubeGPUAllocationView`),
every allocation shown — whether a GPU is busy is DCGM's to say. The
probe's list gains DCGM exporter's metrics, and where its framebuffer
gauge is found a fifth query (`KubePromProfile.dcgmQuery`) reads its labels
(`KubePromProfile.DCGM`): the GPU's pod as `exported_pod` where Prometheus
scrapes it with honor_labels off (then `pod` is the exporter's own), else
`pod` where it names some pod not the exporter's; a `pod` that is only
ever the exporter's own (no GPU allocated when probed, honor_labels off)
is never a holder — the `exported_*` labels are read, and
`KubePromProfile.DCGM.isExporter` drops it from a node's holders too; its
node as `Hostname`, else `node`; MIG instances by `GPU_I_PROFILE`. The tab's `gpu` family (`KubePromQL.gpus`: one range union,
each GPU `max by` its index, MIG profile and id, and its container, pod or
holder) is asked only of an object with GPUs (`tabRequest` drops it
otherwise) — a node's by its node label, a pod's by its exported labels, a
workload's pods by their names (DCGM's pod label is never
kube-state-metrics') — and in Live too (`prometheusOnly`). `KubeGPUCharts`
draws G1 utilisation (the graphics engine's activity where profiling
metrics are on, a MIG instance's only one), G2 framebuffer against one
GPU's total (its own arm, used + free at one sample: never a peaked used
beside a plain free), G3 power and temperature: a line a GPU (twelve at most, the
busiest), a group "GPUs (DCGM exporter)" after a node's or workload's own
charts, on a pod's beside its network. A held GPU never above 5% over the
range is said plainly, who holds it and over what ("allocated, and paid
for, but unused") and chipped on G1. No DCGM, no pod or node labels, its
labels unread, nothing answered: each its `KubeChartEmpty` sentence.
A pod's note says how each resource is given (`KubeGPU.given`): a whole
device, a time slice shared with other pods (`gpu.shared`), a MIG
instance. `KubeGPUTests`, `KubePromProfileTests` (the fifth query only with
DCGM; `FakePromProfile.gpuOperatorIdle`, the exporter's own `pod`);
`kubernetesObjectCharts`' `gpuPart` on `FakePromProfile.gpuOperator`: a
node's, a pod's (its holder row clicked) and a StatefulSet's tabs, at 1h
and in Live beside metrics-server.

**A context's saved queries** (`KubeSavedQueries.swift`: `KubeSavedChart`,
`KubeSavedQueries`; `KubeSavedCharts.swift`; metrics.md decision 11, stage
M8d). The user's own application metrics — request rate, latency, queue
depth — written into the context's `kubernetes.contexts` entry as
`charts: [{title, query, unit}]` (`KubeSavedChart.field`; a list of objects
is `SettingValue.records`, checked by `SettingKind.records`, its required
fields and its `unit` choice said item by item) and drawn on a workload's
Metrics tab. Never an agent's: no `k8s_` tool reads or writes them, so
there is still no free-form PromQL for agents. Before anything is sent,
`KubeSavedQueries.fill` reads the query's tokens (comments, the three
string quotings, PromQL 3's quoted names; a keyword — `sum`, `and`,
`offset`, `by`… — only where the grammar puts one, anywhere else a metric's
name like PromQL takes it, so checked) and refuses — the sentence under the
charts, in the chart's title's name — a selector without the scope's
matchers (`namespace="$ns"` on that label itself, never `exported_namespace`;
and a positive matcher whose whole value is `$pod` in `=~` or `$name` —
`pod=~"$pod|.*"` mentions it and reads the namespace), a bare metric name,
a subquery, a range past an
hour, `$pod` in a non-regex matcher, a placeholder anywhere but a
matcher's value (`$w` only in a range), more than 2,000 characters; at
most six a context are asked (`KubeSavedQueries.atMost`). `$ns` and
`$name` are filled in as a literal in `=` and as a regex in `=~`
(`regexLiteral`, then `literal`), `$pod` as the workload's pods' names
(`KubeTabQueries.podPattern`), `$w` as the charts' rate window. Each is a
`saved` query of the tab's want (`KubeTabRequest.saved`: an edit to
settings.json is another request) over the Service's `query_range`, through
the cache and the queue like the rest — read only while their group, last
on the tab, is on screen (`KubePromTabCharts.readWhenShown`). A query
Prometheus refuses (`bad_data`, a 422) is said in its words in that chart's
place (`KubeTabReading.saved`) and not sent again while the reading lasts
(`savedRejected`); it is never the tab's problem and never drops the
profile. `KubeSavedCharts` draws one chart each in the unit given
(`KubeChartUnit.perSecond`, `.seconds` beside the others; a value past
10¹⁵, anyone's number, said as `%.3g` rather than through `Int`), a series a
label set named by the labels that tell them apart, twelve at most — the
rest "other" where the unit adds up, else said. Without Prometheus on for
the context, the tab says the queries need it and asks nothing.
`KubeSavedQueriesTests`; `KubeMetricsTabPrometheusTests` (asked only while
shown, the unscoped one never sent, the refused one not asked again, the
profile kept); `kubernetesObjectCharts`' `savedQueriesPart`.

**A chart expanded, copied** (`KubeExpandedChart.swift`,
`KubernetesPageModel+ChartExpand.swift`, `KubeChartExport.swift`;
metrics.md 2.1, 3.9, stage M9). A Metrics tab chart's ⤢ (or "Expand" in
its context menu) puts it alone, at the pane's full height, in the right
slot as `KubeManifestPane.Shown.chart` — the browser column steps aside by
the `RightSlot` rule, and the page steps aside so the chart sits beside
the terminal (`showKubernetesExpandedChart`: the slot on screen first, the
page hidden after, so its reads don't pause). It is the tab's own chart
(`liveChart(for:)` finds it in `podCharts`/`objectCharts` by id, the same
caches), drawn under its own identifier (`kubernetes.chart.expanded.<id>`,
its own crosshair) so the registry, the dump and the draw counter tell the
two apart; nothing new is asked for it. While the slot shows it in a
window on screen (`expandedChartOnScreen`, set by
`updateRightPaneVisibility`) and its object's Metrics tab is still the
detail's (`expansionFollowed`), `chartsShown` stands in for "the page is
on screen" in the tab's gates alone — its metrics.k8s.io target, its
Prometheus `.tab` want (the only want of a hidden page), its pod states,
Live's pause —, and `KubernetesModel.holdCharts` keeps usage and
Prometheus read (`readsMetrics`) without the list, discovery or any watch
(`isShown` stays false). The slot closed, the detail on another tab, the
window occluded or closed: the hold goes and nothing is read; the slot
keeps the last chart, said with its time, and "Show in Kubernetes" opens
the page on that tab again. A drag on it zooms the tab's window (Reset
there too). Every chart's context menu copies — through the page's
`actions.copy`, the clipboard only — "Copy Values as CSV" (the window
shown, a row a time, a column a series the legend shows with its unit, a
gap empty, a reference held at its last value; every cell through
`KubeListExport.inert`) and, for a Prometheus chart of a tab, "Copy
PromQL": the exact queries it was drawn from (`KubeTabReading.queries`,
the plan the last read sent, matched to the chart by its id's measure,
`KubeChartExport.queryIDs`; several each after a `#` line). The
Overview's and a claim's Prometheus charts copy theirs too
(`KubeChartReading.queries`, what the read sent by the measure each
answers, `KubeChartExport.attach(_:reading:)`). A query Prometheus refused
as sent (`bad_data`, a saved query's 422, still reported while it is held
back) or the metrics proxy's filter did — `KubeChartEmpty.offersCopyPromQL`'s
rows — is kept as `reported` (`KubeTabReading`, `KubeChartReading`), and
`KubeCopyPromQLButton` offers it beside the sentence, where no chart is
drawn to carry it in a menu. The expanded chart's markers and "Logs from
Here" do what the tab's do, on the page shown again first (its pod's
container kept on `KubeExpandedChart`); a key or click anywhere in its
window counts as Live's input while it reads with the page hidden
(`noteKubernetesWindowInput`, from the window's own monitors); the window
closing lets it go (`expandedChartWindowClosing`, `dropChart`), so no
layout pass after can hold the model's metrics again. ⌥↩ waits for chart
focus (metrics.md M9b). `KubeChartExportTests`;
`KubeMetricsTabPrometheusTests` (read on while expanded with the page
hidden, only its tab's; stopped when the tab changes, the slot closes, the
window is occluded or closes; a refused query reported); `kubernetesCharts`'
part 10 (`kubernetesChartExpand`: the copied query is one the fake was
asked, the browser gives up the slot and gets it back, no list, watch or
discovery read).

**Rightsizing** (`KubeSizing.swift`: `KubeSizingSubject`, `KubeSizingRequest`,
`KubeSizingPlan`, `KubeSizingReading`, `KubeSizing`, `KubeSizingCard`;
`KubeSizingView.swift`; `KubernetesPageModel+Sizing.swift`; metrics.md 2.10,
4.6's R1, stage M10). "Sizing" on a pod's or a workload's Metrics tab, where
the context's Prometheus is on, asks seven days of its usage — or what
Prometheus keeps, from the profile's retention, in whole hours; under an
hour, nothing — once, on the press: never refreshed, never with Live. Per
pod, never per workload: each measure is taken over each pod's own series
`by (namespace, pod, container)` and the container's figure is the highest
pod's (`max by (container)`), so a ten-pod workload's suggestion is one
pod's, not ten times it. CPU p50, p95 and max and memory p95 and max, one
instant query each over the Service's `query` (GET, `timeout=20s`): with
the mixin's rules `quantile_over_time`/`max_over_time` over the rule's
series, no subquery; raw, each container's rate (`$w5 = max(5m, 4 ×
scrape)`) or de-duplicated gauge in a subquery at 5 m — memory's max
straight off the raw samples, a max of maxes needing none. A workload's
pods are those its owner had at any time in the window
(`KubeSizing.ownersOver`: the workload rule's or kube-state-metrics'
owner series' `max_over_time`, a Deployment's through its ReplicaSets;
no owners, its pods' names), so last week's ReplicaSets count. A raw
workload's pods over the window are listed first, by name, from a cheap
source (`KubeSizing.podsOver`: the owner series; by name pattern,
kube-state-metrics' `kube_pod_info`; without kube-state-metrics, cAdvisor's
last hour, said — never the week's samples), and its subqueries then read
those pods by name (`pod=~"a|b"`) and no others: the prefix before an owner
join would have read a sibling's week (api beside api-gateway) before the
join filtered it. None found, or past `KubeQueryCost.maxSubqueryPods` (50),
it is refused, said, with nothing more sent. Where kube-state-metrics is, a
sixth query asks which containers last ended OOMKilled — and, where its
restarts are kept, restarted in the window, kube-state-metrics' last reason
having no time. The reading is a `KubePrometheusMonitor`
want (`.sizing`), through the context's queue at `.sizing` priority —
below every chart — standing only while its object's Metrics tab shows on
a page on screen (`sizingWant`); left before it answers, the press is
dropped (`updatePrometheusWanted`) and nothing is asked until the next
one. Read, it is kept in `sizings` — memory only, one a subject, the last
16 presses, dropped on another context — and drawn by `KubeSizingCard`
against the pod's spec or the workload's template: CPU's suggested request
p95 × 1.15 (up to 5 m), memory's request and limit the max × 1.15 (up to a
Mi), and an OOMKill the objects time inside the window (the pod's last
terminations, its workload's pods' as the markers read them) or, where
the objects give that container no time, kube-state-metrics' last reason:
"the max understates the need". Advice:
nothing is applied, nothing typed; Copy PromQL copies what was asked.
`KubeSizingTests` (per pod, never a sum; memory from the max; the OOM note;
the pods listed by name, a sibling's prefix never read, none refused, and
the 50-pod bound; rules without a subquery; the retention);
`KubeSizingPageTests` (nothing before the press, once, never refreshed,
dropped when left); `kubernetesObjectCharts`' `sizingPart`.

What the card hands on (K8S-G11; `KubeSizing.suggestion`, `suggestions`,
`resourcesYAML`, `prefilled`, `KubernetesPageModel+Sizing`). **Copy as
YAML** copies each container's `resources:` — CPU's request, memory's
request and limit, a CPU limit the spec has kept and said when it is under
the suggested request — to merge into the workload's template. **Resize…**
(a pod's card; a workload's greyed with why, `sizingResizeUnavailable`)
opens the same Resize in Place sheet with the suggestion typed over the
pod's own values (`KubeResizeDraft.suggested`; a CPU request equal to its
limit moves with it, so a Guaranteed pod stays so), the sheet saying that
in place changes this pod alone and the template still needs the change;
then the sheet's own checks and the write's guard path, unchanged.
`KubeSizingActionsTests`, `KubeResizePageTests`.

**Write to Checkout** (K8S-N4; `KubeSizing.checkoutBrief`,
`KubernetesPageModel+Sizing`'s `writeSizingToCheckout`): on a workload's
card where a checkout is bound to its namespace, the suggestion handed to
that checkout's agent as Fix in Checkout hands a finding — one path,
`handToCheckout` (`KubernetesPageModel+FixInCheckout`): the committed files
that name the workload (`KubeFixInCheckout.files`), the object masked, the
YAML, the rules that keep it off the cluster — shown whole in the Ask Agent
sheet first; the edit is a diff in the changes pane, never a cluster write.

**A namespace's table** (K8S-N4; `KubeSizingTable` (pure),
`KubeSizingSubject.namespace`, `KubePrometheusMonitor.readSizingTable`,
`KubeSizingTableView`): Sizing on a namespace's Metrics tab ranks its
workloads' containers by what they request over the week's need — CPU's
request less p95 × 1.15, memory's less the max × 1.15, by CPU or memory —
the highest pod's figure a workload and container, as a workload's card
says it. Its pods and their workloads are listed over the window first
(`KubeSizingTable.owners`: the workload rule's or kube-state-metrics'
owners, the highest over the window in steps of an hour — one series a
pod), and that list is what Sizing's bounds read: raw cAdvisor only for at
most 50 pods, a subquery each measure and those pods by name; with the
mixin's rules at most 2,000 (`KubeQueryCost.rawNamespaceSeries`); neither
owners source, nothing ranked. Then CPU's p95, memory's max and the
requests kube-state-metrics says over the window — four instant queries at
sizing's priority, once. Fifty rows drawn, a row opening its workload;
Save as CSV… every row in the order shown (`KubeSizingTable.csv`, through
`ResultExport`). `KubeSizingTableTests`, `KubeSizingPageTests`; the
`kubernetesCharts` scenario's `sizingPart`, `fixInCheckoutChecks`.

**Agents' usage** (`KubeMCP+Metrics.swift`, `KubeMetricsText.swift`;
metrics.md 7, stage M11). `k8s_metrics` gives a pod's, a container's, a
workload's, a namespace's, a node's, a claim's, an HPA's or the cluster's
usage over 15m, 1h (the default), 6h, 24h or 7d, for `measures` (cpu,
memory, throttling, network, restarts, replicas, volume, fs; a default
per kind; a node's top pods, a series per pod on it, only on `top_pods`;
the cluster's and a claim's charts filtered to them too), as text an
agent reads — never a matrix. The numbers are the
Metrics tab's own: its queries (`KubeTabQueries`, the Overview's
`KubeChart` for the cluster and a claim) and its builders
(`KubePromTabCharts`, `KubePodCharts`, `KubeObjectCharts`), so the
references and markers are the tab's — the pod's object (one GET) for its
request and limit and its last terminations, its events, a workload's
ReplicaSets or ControllerRevisions for its rollouts. Where they come from,
in order: Prometheus where the context opts in to it, asked for the call
(`KubePrometheusMonitor.agentPrepare`: where it is and its profile as the
page found them, else found and probed now; then `agentTab`, the tab's
plan without a top N or the cache, `agentChart`, `agentSizing`) — the one
exception to "only while a chart shows" (analysis.md §4, §10): the metrics
proxy in a background slot, through the context's `KubePromQueue` as an
agent — every query of an Overview chart's too, its ranking and its
totals' union —, below the page and at most two of its four places,
nothing kept as the page's (`tabs`, `sizings`, its profile never dropped
by an agent's 404), a failure never stopping the page's reading; an
`agentTab` read ends at its first timeout or `Retry-After`; else what the
page sampled of the object while shown, on that context only — its
name, cluster and user (`KubeMetricsMonitor.ringHolds`; the same name
pointed elsewhere drops the ring) —; else one metrics.k8s.io read now
("now only", saying so when Prometheus was tried and gave nothing); a claim without Prometheus says only Prometheus
has kubelet's volume stats. `KubeMetricsText` (pure) says a chart: each
usage series' min, p50 and p95 by nearest rank, max and last, with the
min's, max's and last's times — a gap left out, never zero; the last
against each reference line ("81% of limit 512Mi"); a stacked chart's
total first; the newest five markers and how many earlier; the window
line (span, step, the range in local time with its zone, source, tier);
a note from Prometheus quoted as data. The answer is bounded to whole
lines within about 4 KB, scrubbed (`KubeMCPText.finished`, `Secrets`),
every name cut to 253 characters. `sizing` (a container's, a workload's)
runs R1 once and says `KubeSizingCard`'s summary. No free-form PromQL.
Ask Why's brief gets a "usage" part (`KubeMCP.usagePart`, the page's and
`k8s_why`'s alike): a failing pod's failing container's last hour (the
pod's where `KubeTrouble` names none), or what was sampled, or now — a
Deployment's only where it is cheap (the mixin's recording rules, or
sampled while shown) — from what the brief read (`KubeBriefReads`, from
`KubeAgentBriefing.read`: the object, its events, a Deployment's
ReplicaSets, none read twice), within `KubeMCP.usageLimit` (8 s; a slow
or paused Prometheus never holds the brief, the read cancelled), left out
where no number can be given. A chart's menu has "Ask an Agent About This Chart…"
(`KubernetesPageModel.askAboutChart`): the chart as `KubeMetricsText.about`
says it, nothing read for it, in the Ask Agent sheet shown whole before
it is sent. `KubeMetricsTextTests`, `KubeMCPMetricsTests` (as an agent
with the page not showing it, only the Service's two paths, nothing kept;
the ring, by cluster; now; sizing; refusals before any read; Ask Why's
part through `k8s_why`, the failing container's, nothing read twice, a
stalled Prometheus left out in time; a node's top pods only on request;
the cluster's totals' union as an agent's);
`kubernetesCharts`' part 9 (`kubernetesChartsAgent`: "81% of limit"
through the MCP's handler, then the chart asked about and cancelled).

**The Nodes list's heat strips** (`KubeHeatStrip`, pure, and
`KubeHeatStripView`; metrics.md 2.1, stage M3c). Beside a node's CPU and
memory numbers, its last 15 minutes as 60 cells of 15 s, each the
largest share of allocatable sampled in it — a sample stands for the
stretch since the one before it in its run, so a 60 s resolution fills
four cells; a break or a time before the first sample is an empty cell,
never zero; the strip ends at the node's newest sample. A cell's level
(`Level`: under 50%, 80%, 100%, past it; `KubeChartPalette.heat`, the
series palette's teal, blue, orange and the limit's red) is its colour,
and its height is its share too, so colour is never the only cue; help
and VoiceOver say `summary` ("22% now, peak 61% at 14:02"). It is the
ring's `.node` list key against the allocatable the nodes' read already
carries (`heatStrip`), only beside a number — a dash has none — and
nothing more is read for it. `KubeHeatStripRegistry` holds the strips on
screen (`kubernetes.heat.<node>.<measure>`), which `OVERTERM_DUMP_LAYOUT`
lists and `kubernetesCharts`'s object-charts part checks: both strips
filled with the fake's shares, the unsampled stretch empty, no per-node
or proxy read; `KubeHeatStripTests`. The Pods list's shares wait for
M5b (no denominator in a list without Prometheus).

`FakeKubeAPI.servePrometheus` answers a Service's two query paths with
`setPrometheusSeries`' values (`FakePromQL`: selectors with `=`, `!=`,
`=~`, `!~`, `rate`, `sum`/`max`/`min`/`count` by, `== n`,
`* on(…) group_left()`; what it can't read answered `bad_data`) and 403s every other proxy path, as the flags
would. Before evaluating, `setPrometheusMatrix`' fixtures (`FakePromFixture`)
are matched by a fragment the query contains, whitespace aside — never
by parsing it: lines that are functions of t (nil a gap), a scripted
failure, or warnings added to the evaluated answer; a later stage's
query is a fixture, `FakePromQL` isn't extended (metrics.md §8). A chart
keeps three notes in all, its queries' together, and none beside a
problem. `KubePrometheusTests` (the regex — other Services, other paths,
encoded traversal —, the Service checked, finding it, queries and range,
answers, the budget, the monitor reading only what shows) runs the real
kubectl, when installed, as the metrics proxy in front of the fake through
a kubeconfig of its own; the scenario's `kubernetesPrometheus`
(`E2ERunner+KubernetesPrometheus`) opts `fake-dev` in and checks the
Overview's chart and its range, requests against allocatable, a pod's and a
claim's chart, the Used column, nothing read while hidden, and `fake-prod`
without a picker.

### Flux and Argo CD

**Flux and Argo CD verbs** (`KubeGitOps.swift` (pure); analysis
2.23, decision 24): what their CLIs set, as writes of the page's one guard
path — `KubeWriteVerb`'s `.reconcile`, `.fluxSuspend`, `.fluxResume` on a
Kustomization, a HelmRelease and every Source kind (`KubeGitOps.fluxKinds`:
group and resource, and what `flux` calls it), `.refresh` on an
Application. Each is one merge patch with `fieldManager=overterm` (a
custom resource takes no strategic one — `FakeKubeAPI` answers 415 as a
server does): suspend `spec.suspend: true`; resume `false` with
`reconcile.fluxcd.io/requestedAt` set to now, as `flux resume` does;
reconcile the annotation alone — refused with why on a suspended object,
read after its review, since Flux would ignore it; refresh
`argocd.argoproj.io/refresh: normal`, which Argo CD takes away once done.
Suspend and resume are a toggle on `KubeWriteToggle.suspended` (`p`, the
object read decides which); `r` reconciles or refreshes. Reviewed as
`patch` on the kind, confirmed naming the context and namespace and what
each equals (`flux suspend kustomization web --context C -n NS`; `kubectl
annotate … refresh=normal` for Argo), never a typed name (each asks its
controller for what it does anyway, or is undone by its opposite).
Argo CD's sync stays argocd's (hooks, waves, pruning): `KubeTabWrite.argoSync`
(`s`, Sync in a Tab…, `KubeProcessVerb.argoSync`) types `env -u
ARGOCD_SERVER -u ARGOCD_AUTH_TOKEN -u ARGOCD_OPTS argocd app sync APP
--app-namespace NS --core --kube-context C` into a tab pinned to the
context in Argo CD's own namespace — core mode, so it reaches the
context's cluster and not an Argo CD server argocd is logged in to, and
it reads Argo CD's settings (argocd-cm, argocd-secret, the repositories'
and clusters' secrets) in the context's namespace, which with apps in any
namespace is not the Application's. That namespace is the one holding
`argocd-cm` (a Table list by field selector, cluster-wide, else in the
Application's namespace; `KubeGitOps.argoNamespace`: the Application's
own install first, else the one found, else `argocd`). Reviewed as
`patch applications.argoproj.io` in the Application's namespace and
`get configmaps`, `list secrets` in Argo CD's; the name typed on
production. `KubeTabWrite.fluxReconcile` (Reconcile with Source in a
Tab…) is `flux reconcile kustomization|helmrelease NAME --with-source
--context C -n NS`; flux annotates the object's source first, so the
object is read after its review and its sources resolved
(`KubeGitOps.sources`/`FluxSource`: a Kustomization's `spec.sourceRef`;
a HelmRelease's `chartRef`, a HelmChart's own `sourceRef` read from it,
or the `<ns>-<name>` HelmChart its chart template makes and that
template's source; `sourceRef.namespace` honoured) and `patch` on each
reviewed where it is before the confirmation, which names them. One
naming no source flux knows is refused. Both are writing processes, refused on a read-only
context by the process class check. The verbs are `ResourceVerb`s like
every write, so the list's menu, the detail's buttons and the GitOps
trees' nodes (a Kustomization's source, its `dependsOn`) all have them.
`KubeGitOpsTests` (pure, and the page against the fake: the order, the
patches applied, read-only contexts refusing — production set so too —, the tab lines) and
`kubernetesGitOpsVerbs` (`E2ERunner+KubernetesGitOps`) check them.

**Argo CD's other verbs, and Flux's Force** (K8S-G3, `KubeGitOps`): Hard
Refresh is the refresh annotation's `hard` (its repo server's cache
skipped, said); Terminate Operation is what Argo CD's own server does — a
JSON patch that tests `status.operationState.phase` is still `Running`
and sets it `Terminating`, refused before the question when nothing runs;
Turn Off / Turn On Auto-Sync takes `spec.syncPolicy.automated` away, as
`argocd app set --sync-policy none` does — the confirmation names its
prune and self-heal, which go with it — or sets it (`automated: {}`, or
`enabled: true` back where Argo CD 3's `enabled: false` turned it off),
the object read after its review (`KubeGitOps.ArgoAutoSync`); the
detail's own read greys the one with nothing to do
(`KubernetesPageModel.argoUnavailable`). Roll Back to History Entry in a
Tab… is argocd's (`KubeTabWrite.argoRollback`, `KubeProcessVerb.argoRollback`):
`argocd app rollback APP ID … --core` in the sync's tab, refused while
auto-sync is on (argocd would refuse it; Argo CD would sync it straight
back), the entry picked from the Application's `status.history` (its
`id`, `KubeGitOps.rollbackChoices`, the newest left out) or from the
detail's History, its revision named in the confirmation. On a HelmRelease,
Force Upgrade… sets `reconcile.fluxcd.io/forceAt` and `requestedAt` to
one token, as `flux reconcile helmrelease --force` does. Terminate, Turn
On, Roll Back and Force have their name typed on production; none is
offered on an app read from marks, which has no Application to write.
`KubeGitOpsTests` and `kubernetesGitOpsArgoVerbs` check them.

**Deleting a GitOps object says what goes with it** (`KubeGitOpsDelete.swift`,
pure; gitops.md 1.1 rows 6–7, G0b). An Application, a Kustomization or a
HelmRelease has its controller delete what it manages, so its delete types
the name on every class (`KubeWriteCheck.rule`, `KubeGitOpsDelete.cascades`;
an ApplicationSet's is asked as any custom resource's, warned that its
generated Applications go). After the access review the guard reads the
object once (`KubeClient.gitOpsDelete`: one GET, 16 MB at most) straight
into `KubeGitOpsDelete.Wire`'s allow-listed fields — the finalizers, the
owner marks, `prune`/`deletionPolicy`/`suspend`, the destination, the counts of
`status.resources` and the inventory with their namespaces — so no value,
parameter, manifest or last-applied annotation is ever decoded; the facts
ride `KubeWriteFacts.gitOps` and the warning says them: Argo CD's
`resources-finalizer.argocd.argoproj.io` matched by prefix (`/background`,
`/foreground`) with the count ("Argo CD deletes the 42 resources it manages
with it, across 3 namespaces"), none without it; Flux's prune (Delete and
WaitForTermination always, Orphan never, MirrorPrune as prune says); a
HelmRelease's uninstall; neither while suspended (its controller skips the
cascade then, "unless it is resumed first"); another cluster said.
A read that fails or is refused gives the worst case ("may delete
everything it manages"), never no sentence, as does a rule made without
the read. A parent — Flux's Kustomization labels, an app-of-apps tracking
id or instance label (KubeGitOpsOwner), an owning ApplicationSet — adds
"Managed by Kustomization flux-system/apps: it will be recreated" (not a
bootstrap Kustomization naming itself). A namespace's delete reads each
GitOps kind it serves in the namespace (`KubeClient.gitOpsHeld`: pages of
100 into the same wire — Applications 20, as they carry their history and
sources — 500 objects a kind, the rest from `remainingItemCount` as "at
least"; a kind merged only once read to its end, so a page that fails
leaves it unread rather than half counted) into `KubeNamespaceGitOps`,
which adds
"And the 31 Applications in it with Argo CD's resources finalizer delete
what they manage: 1,204 objects across 9 namespaces", the HelmReleases'
uninstalls, and the kinds that couldn't be read as the worst case — and,
while the context's discovery isn't known, that its GitOps objects weren't
counted and may delete what they manage. Numbers
are grouped the same in every locale. `KubeWritesTests` (pure),
`KubeGitOpsPageTests` (the order against the fake, the worst case on a 403,
the namespace's reads) and `kubernetesGitOpsVerbs` check it.

**Changing a GitOps object's source, prune or suspension says so**
(`KubeGitOpsChange.swift`, pure; gitops.md 1.1 rows 9–10, G0d). An apply or
a YAML save (`KubeManifestRun.diff`, so the editor's Apply, the YAML tab's
and `k8s_apply` alike) of an Application, ApplicationSet, Kustomization or
HelmRelease compares the dry run's answer with the live object at fixed
paths only (`KubeGitOpsApply.changes`): prune (`spec.prune`,
`deletionPolicy`, Argo CD's `automated.prune`), auto-sync (`automated`,
Argo CD 3's `enabled: false` as off), the source (`repoURL`, `sources`,
`path`, `chart`, `sourceRef`, `chartRef`), the destination
(`destination`, `targetNamespace`, `kubeConfig` by its reference's name),
`suspend` — an ApplicationSet's under `spec.template.spec`. Each change is
a `KubeGitOpsChange` (`.spec.prune: false → true`, a URL without its
userinfo, a map by its scalar leaves), carried on the `KubeManifestItem`
with `KubeGitOpsApply.warning` (what it does: prune deleting what the new
spec doesn't make, auto-sync syncing at once, a resume applying what the
source holds), which leads the result's warnings — the changes pane says it
before Apply — and `KubeApplyConfirmation` types the object's name on
every class when anything changed. An agent's `k8s_apply` of any of the
four kinds is always name-typed by the person, whatever it changes, a new
one too. A new object replaces nothing, so it changes nothing here.
Resume (Flux) on production reads more after the review: the object the
toggle read already fetched gives `KubeFluxResume.facts` (prune, what is
applied — a Kustomization's `lastAppliedRevision`, a HelmRelease's
`history[0].chartVersion` — and what was last attempted), and
`KubeClient.fluxResume` GETs its source (`KubeGitOps.sources`: the
`sourceRef`, a HelmRelease's chart) once, 4 MB at most, decoding
`status.artifact.revision` alone; `KubeWriteFacts.resume` carries it to
`KubeWriteCheck.rule`, whose warning says "Resuming applies what
gitrepository flux-system/fleet holds now: applies main@c03f9aa; a77b0d1 is
applied" (`KubeFluxResume.short`: `sha1:` to 7, `sha256:` to 12) and types
the name when `spec.prune` is on. An unread source is said as the worst
("whatever it holds now"), never nothing; off production nothing more is
read. Refresh, reconcile and suspend are never name-typed.
`KubeWritesTests` (pure), `KubeApplySessionTests` (the editor's and an
agent's apply against the fake), `KubeGitOpsPageTests` (Resume on
`fake-prod`: the source read after the review, a wrong name sending
nothing) and `kubernetesGitOpsChanges` (`E2ERunner+KubernetesGitOpsChanges`,
run from `kubernetesGitOpsVerbs`) check it.

**GitOps objects summarised** (gitops.md 2.3–2.6, G1; pure, the section's
groundwork): an Argo CD or Flux object's bytes go through
`KubeGitOpsWire` — `Decodable` structs declaring only what a summary
needs, so the decode is the allow-list (never values, parameters,
`extVars`/`tlas`, patches, `postBuild`, generator elements, Argo's copies
of the source in `status`, an operation's manifests, last-applied;
`history` only at its two ends; `status.resources` and an inventory as
counts and their namespaces, 64 at most; managedFields as times, managers
and whether they own `spec`/`spec.suspend`; every URL without its
userinfo) — into `KubeGitOpsObject` (Sendable; its messages through
`KubeGitOpsMessage`: cut at the first manifest line, URLs masked and
stripped, credentials scrubbed, 300 characters in a row, 4 KB for a hover).
`KubeGitOpsLadder` gives each its `KubeGitOpsState` (evaluated Paused,
Blocked, Failed, Stuck, Drift, Progressing, Ready, Unknown; shown problems
first), the reason in one line of at most 300 characters (newlines
folded, whatever the 4 KB messages it quotes) and since when; "fetched,
not applied" for a Kustomization by its source's artifact, for a
HelmRelease by its HelmChart's version or its `chartRef` OCIRepository's
digest (`lastAttemptedRevisionDigest`; a tag isn't a chart version) — every time from the
object (`lastTransitionTime`, the operation's `startedAt`/`finishedAt`, an
artifact's `lastUpdateTime`, managedFields'), so
`KubeGitOpsSummary.ranked` run again at a later `now` (the tick) moves the
10-minute, 3-minute and `max(2 × interval, 5 min)` edges with no read; a
Flux object is Blocked by a peer summary (its source or chart not Ready;
a `dependsOn` chain, 5 hops) and never by a GET. Tags sit beside a state
(manual sync, an older failed sync, Paused's last state, "may be stale",
"not reconciled for…"). `KubeGitOpsSummary` also says what is served, reads
a GET or a page of a list, orders and counts, and keeps a scope by where an
object lives or what it deploys into (its managed namespaces; its in-cluster
destination before anything is applied; an ApplicationSet by its
Applications; a source by who uses it; a remote one by its own namespace
only). `KubeGitOpsRevision` reads `main@sha1:…`, legacy `main/<sha>`,
`sha256:` digests and `1.2.3+<sha12>` into what is shown and a candidate
commit; `KubeGitOpsPath` checks a cluster's path against a checkout by
components after resolving symlinks (`..`, absolute, NUL and a symlink out
refused; one `fileExists`, no walk up); `KubeGitOpsGitArgs` refuses unsafe
refs and non-SHA revisions, verifies a commit (`--end-of-options`,
ambiguous said), and runs git with `--literal-pathspecs`. `GitRemoteURL`
normalises a remote (scp, ssh, `git+ssh`, http(s) userinfo and default
ports, `ssh.github.com`, Azure's three forms, case on github/gitlab/
bitbucket) and `Refs.parse(remotes:)` keeps no URL with its userinfo.
`FakeKubeAPI+GitOps` serves Argo CD's and Flux's CRDs with the pinned CRDs'
printer columns (`Scripts/fetch-gitops-crds.sh`, SHA-checked into
`Tests/OvertermTests/Fixtures/gitops-crds`), their controllers, and one
object for each rung (`setArgoState`, `setFluxReady`,
`setControllerReady` change body and cells in one MODIFIED, `modify`).
`KubeGitOpsSummaryTests` (each fixture's rung, each rule in order, the
tick's edges, the last error, scope), `KubeGitOpsWireTests` (the reviewed
keys, the sentinel never read), `KubeGitOpsRevisionTests` (revisions,
paths, git's arguments on a throwaway repository), `KubeGitOpsCRDTests`
(the fake's columns and every field read against the CRDs),
`KubeRealClusterTests` (opt-in: the CRDs applied to kind-fake, the
server's columns) and `kubernetesHealth` (K602/K603 and the card's line)
check it.

**Apps from Argo CD's marks** (gitops.md 14, D1; pure, the groundwork of
a spoke's section — Argo CD in another cluster, its Applications not
here; no list reads them yet). A list that asks `KubeListOptions.marks`
gets its rows' metadata and keeps `KubeRow.marks` (`KubeMarkWire`, the
allow-list: the tracking id read by `KubeTrackingID` and checked against
the kind listed — own, copied or unparsed —, the installation id, the two
instance labels and whether Helm's release annotation is beside them, the
hook as gitops-engine's `IsHook` says (Argo CD's but `Skip` alone, else
Helm's but `crd-install`), ignore-healthcheck, sync-wave, sync-options,
compare-options, five `link.argocd.argoproj.io/*` as text without userinfo
or credentials, generation, deletion, and from managedFields one time
only: the newest of `argocd-controller`'s — "last change applied by Argo
CD", never a person's edit, an Argo CD UI action or an HPA's; capped, no
control, format, separator or private-use character; never
resourceVersion, another manager's time, last-applied, another annotation
or label, or a field set — a status write changes no row's marks).
`KubeMarkedWorkloadWire` is a GET's allow-list decode for Argo CD's rule:
spec's paused, replicas, suspend, strategy and partition, a Rollout's
`workloadRef`, containers' names and images; status' generations, counts,
revisions, a CronJob's times and active jobs counted (a Job's an integer),
a Rollout's phase, conditions with their message scrubbed as a summary's
(manifest cut, URLs' userinfo and passwords, credentials) then cut to 300,
every string capped — never env, args, annotations or the template beyond
its images. `KubeMarkedHealth` is
gitops-engine's built-in rules (Argo CD's order, Healthy to Unknown):
from cells where the rule reads what a cell shows (a Deployment's ready
"from its row", since cells hide a paused or stuck single-replica rollout;
a LoadBalancer `<pending>`; an Ingress without address; a claim's phase;
an HPA with an `<unknown>` target, a CronJob and a Rollout — whose
columns are counts, never its phase — waiting for their object), from the object (Deployments, StatefulSets and DaemonSets never
Degraded but by a deadline, a Rollout's phase, CronJobs as Argo CD's Lua,
HPAs by their conditions, Jobs), and an app's verdict — the worst member,
three causes, hooks and ignore-healthcheck out, a Deployment scaled to 0
beside its Rollout "scaled by its Rollout", Unknown until a workload of
its own has a health (never from a Service, a CronJob not yet read, or the
Deployment its Rollout scales),
Unknown's rank its worst known member's (D-7), "from rows" only while a
workload is said from its cells or a member waits for its object (an HPA
Healthy from its row, a Job's row, never), the members named. A state's
`since` is a condition's time, a CronJob's last run, else when its row was
first read not ready here (a floor) or last changed — what the Age column
counts from as the page's clock moves, never a duration in a sentence. `KubeMarkedApps` groups
`KubeMarkedMember`s into `KubeMarkedApp`s by installation and instance
(copies, unparsed marks and Helm's instance label counted, not placed;
`app.kubernetes.io/instance` alone only when nothing carries Argo CD's
marks; a cluster-scoped mark's destination), and `merge` makes only the
changed apps again. `KubeMarkedAppsMode` says when they show: Applications
not served (`notServed`, "another cluster"), `argoproj.io` failing
discovery (`undiscovered`), refused (`forbidden`), listed whole with none
(`noApplications`, "aren't in this cluster" — whatever the marks found so
far: while they are read, refused, or read whole with none, the section
is theirs), or beside a list — R1's, never R2's cut — with the missing
ones (a whole read only; a same name elsewhere "may be", another
installation can't tell, a namespace not read unknown; apps by
`app.kubernetes.io/instance` alone never). The tracking id's app part is
an Application's name, or its namespace, `_` and its name — never a
leading `-`. `KubeMarkWireTests` (the sentinel never kept, the copy, the
managers), `KubeMarkedHealthTests`, `KubeMarkedAppsTests` (the 10,000
rows' bound counted by `membersMade`, never timed) and `KubeMarkedAppsModeTests` check it.

**Reading them** (gitops.md 14.4, D2). `KubeGitOpsSession` owns `marked`, a
`KubeMarkedAppsSession`, and starts it from discovery and R1's
Applications follow (`applicationsRead`, never R2's cut): Applications not
served, refused, listed whole with none, or missing for most marked apps
(more than 100, or a majority: `followsBeside`) — the marks followed in
the watches the section's own follows and the spare in use leave (ten on a
spoke; with Flux served the marks take a watch a kind before a refused
Flux kind's namespaces, `spareLeft`); beside Applications that are read,
listed on show, Refresh and every 5 min, never watched (D-1), only the
derived apps' objects read (`settling`); before R1's first list, nothing.
`marksMode` is `KubeMarkedAppsMode` over what it found, made again once a
flush re-ranked the apps or R1 saw an Application come or go (once a
flush), never on a marked row's event. No discovery (a sign-in
still waiting) makes no request at all; discovery coming once the section
shows (another context picked before its discovery was read) starts the
marks then, though the kinds the section reads — none, on a spoke — are
the same (`KubeGitOpsSession.show`). Rows only, never a list of whole
objects (14.12's fifth consequence). M1 follows Deployments, StatefulSets,
DaemonSets and, where served, Argo Rollouts (read for their app's health
only) as rows with `KubeListOptions.marks`, a watch a kind in that order
(`allot`: a kind left without one is listed every 5 min, as is any kind
with no follow); one on All Namespaces or one namespace, a watch a
namespace only while that fits, else one across the cluster filtered;
refused across the cluster, paged lists in `accessibleNamespaces` else the
scope's, said. Every object is read by a GET of one, decoded off the main
thread by `KubeMarkedWorkloadWire`, within one budget (`KubeMarkedRefetch`,
pure: 15 s an object, never one being read, 20 a flush, 4 in flight, 60 a
minute in the context's minute — `KubeMarkedMinute`, pure: a GET's place
held from its take until a minute after its answer, never freed while
unanswered, given back if it was never sent, so a server slower than four
in flight builds no backlog to go out at once; `KubeMarkedLedger`, the
app's `KubernetesModel.markedMinutes`, keeps each context's across a hide,
a drop, another context and back, every window's section sharing it): M2
first, a moved generation or a workload new while shown, never readiness
alone; then the tick's, in progress every 60 s, Degraded every 5 min; then
M1b's settle, each marked workload not yet settled, once every first list
it orders across is in (the workloads', the CronJobs', the HPAs':
`firstListsIn`) — what may be a problem first (`doubtful`: not Healthy by
its cells; what no cell says — a Rollout's phase, a CronJob's last run, an
`<unknown>` HPA —; or a workload Argo CD changed, else made, in the last
hour, whose single replica may be stuck behind its old pod or paused under
cells that read ready), then the rest, each the most recently changed by
Argo CD first ("checking rollouts N of M"; "from its row" until then); and
M3b, a
marked CronJob, or an HPA whose Targets read `<unknown>`, once and when
its row moves. `KubeMarkedSettled` stands for its row while the generation
agrees and the row hasn't turned not ready since (an HPA's while a target
still reads `<unknown>`). M3 lists Services, Ingresses, PVCs, Jobs (a hook
Job is under its app, not in its health), CronJobs and HPAs
(`autoscaling/v2`) as rows with metadata — `KubeClient.pagedList`, the
generic under R2's `pagedObjects` —, none watched, again every 5 min.
Each flush hands the changed rows and settled objects to `KubeMarkedBook`
(pure) off the main thread — members made, apps merged, only their
verdicts and section rows (`KubeMarkedSection.base`) made again, all
ranked problems first — and swaps the result.
What is settled and what M3 read stay five minutes while the page shows
(`Store`); `hide` ends every read (the section left, its window covered —
`updateGitOpsReading`: shown again, the settle goes on from where it was),
`drop` forgets what was read (the page hidden, another context, a
credential failure), never the context's minute. `KubeMarkedReading`
says what was read: the count exact only from a whole read, else "At least
N apps, from what could be read: …", and "carries no marks" only then,
naming every kind read. `KubeMarkedHealth.member` says a Deployment its
Rollout scales to 0 "scaled by its Rollout".
`KubernetesModel.marksSeen` is the contexts whose rows have shown a mark
(`KubeRow.argoMarked`, `KubeTableReader.argoMarked`: two keys looked up in
JSONSerialization's own dictionaries on every row with metadata: the
Overview's workload follows, the page's workload lists) — for D3's section
row. A context whose browser sign-in hasn't answered after
`KubeProxies.signInPatience` (8 s) — the first, or a signed-in one with a
request (not a quiet watch) waiting that long and no answer since (a
session expired while the proxy is open) — says `signInNeeded` — "Sign-in needed
— run `kubectl --context X get ns` once in a terminal", with a Run button
— not that it is waiting or unreachable; Run closes the proxy and its
waiting plugin (`signInAtTerminal`) and the context waits for Try Again,
whose fresh plugin finds kubelogin's token. `FakeKubeAPI+Marks` is the
tests' spoke (the survey's shape: `<env>-<ns>-<name>-service` apps, copies
on ReplicaSets, HPAs and PDBs, every state's object).
`KubeMarkedAppsSessionTests`, `KubeMarkedReadsTests`, `KubeProxiesTests`
and `KubeProxyTests` (a real kubectl over a stand-in `kubectl-oidc_login`
that sleeps) check it.

**Showing them** (gitops.md 14.2, D3). `g`, `:gitops` and `:argo` open the
section on every context — only `:flux` is refused, where Flux isn't
served (`gitOpsRefusal(tool:)`) — and its row shows where Argo CD or Flux
is served or the context's rows have shown a mark (`gitOpsListed`,
`marksSeen`). `KubeMarkedSection` (pure) makes each app's row off the main
thread with the marks' flush (`base`) and only tags them for the mode on
it (`derived`, `decorated`) whenever the flush ranks them again, the mode
changes or an Application comes or goes, never on a marked row's event
(`KubeGitOpsSession.derived`, laid among the rest by `publish`, sorted
already): a `KubeGitOpsRow` whose role is
`markedApp` ("Marks") and whose `marked` carries its key, Argo CD's word
(an Unknown with a Degraded member ranked with Failed, D-7), "from rows",
its images and installation; no resource, so `gitOpsRef` is nil and no
write key, ⇧K or verb can pair with it — its menu is Open, Copy as argocd
and Copy Name. Its why is the worst member's sentence and object, its
tags the members counted by kind ("label only", "probably", another
installation's id when several mark objects here), its source the main
image without its registry, its revision empty, its hover Argo CD's own
word, each member as its app counts it (a Deployment its Rollout scales
to 0 "scaled by its Rollout") and what isn't known here, at most 4 KB.
Derived apps Argo CD's whole side (`.only`): among the rows, Flux's too,
Hide Ready above 50, the Ready chip counting those ready by a workload's
cells alone ("42 ready (14 from rows only)"); the header says
`Argo CD: from marks · N apps · read …` ("none found in what could be
read" from a read that wasn't whole; the tools' own words again once a
whole read found no mark) and, in the mode's own words (only
`notServed` "another cluster", `noApplications` "aren't in this
cluster"; apps by `app.kubernetes.io/instance` alone only "probably" in
every word — the lead, the muted line and its hover, the Revision hover,
the detail and its absent verbs), why, then the count — a floor ("At
least N apps, from what could be read: …") unless the read was whole,
none while reading —, a muted line on what is the Application's alone,
shown whenever apps read from marks are among the rows (its hover: what
else leaves the same marks, the kinds read, Rollouts read for health
only, the marks counted and not shown), how many installations mark
objects here, and what wasn't read once — by the lead or the empty
sentence drawn, else a note (`KubeMarkedSection.notes`). A row's images
are capped and stripped where its member is made, its hovers at 4 KB.
Beside Applications read (`.beside`), the apps with none here are among
the Applications, each tagged where it stands ("not in this cluster" only
from R1's whole list, "not where Applications were read", "may be
ns/name", "installation hub-b"), and a chip shows them alone ("3 marked
apps with no Application here"); those whose Application's namespace
wasn't read are counted. No app: "Reading
the marks on …", a read that wasn't whole's "No Argo CD marks found in
what could be read: …", or a whole one's "… no Deployment, StatefulSet or
DaemonSet in <scope> carries Argo CD's marks." with Show All Namespaces;
no discovery yet (a sign-in waiting), the proxy's own words. `is:marks`
and `kind:marks` keep them (`kind:app` doesn't), `tool:argo` keeps them
with Argo CD's own, `repo:` matches none, `image:` any member's image;
`G` groups them as "Argo CD (from marks)", by image repository, by
namespace, under no owner, and by installation — offered only while
several mark objects here. `k` copies `argocd app get <name>
[--app-namespace <ns>]`, against the person's own Argo CD server, never
`--core` or `--kube-context` (D-2), nor a part starting with `-`. ↩ (and
`x`) opens its detail in the detail's slot (`markedDetail`, Esc closes it;
below); gone once the section's rows no longer hold it (`markedDetailApp`:
its Application read here now). `KubeMarkedSectionTests` (pure:
14.2.1's table row by row), `KubeGitOpsMarksPageTests` (on a spoke: `g`,
`:flux` refused, the row by marks, no write or ask from any key on a
writable context or on production, `k`, the menu, ↩ and Esc; R2 cut at 500
beside R1's 1,000 still deriving the missing, never one past the cut; a
detail gone when its Application comes) and `kubernetesGitOpsMarks`
(three fakes: a spoke with Argo Rollouts served, a hub that is also a
destination, Applications refused; the chips the fixture's own counts,
every part's reads checked) check it.

**Its detail** (gitops.md 14.2.3, D4). `KubeMarkedAppDetail` (pure)
makes a marked app's detail from the section's ranked app and what the
detail read (`Read`), its members settled by Argo CD's rule from those
objects (or the section's newer reads): the header — its state, the
mode's line with the limits' hover, Copy as argocd, Copy Name, Copy Names
(each object, a line), and why Sync, Refresh, Rollback and Diff aren't
here, in the mode's words —; its installation, Application and
namespaces; "What Argo CD knows and this cluster doesn't", six fixed rows
(sync status, repository and path, revisions, sync policy, last sync,
project) saying where the Application is in the mode's words, never
filled; the tree (`Node`), each member with Argo CD's word — an
`ignore-healthcheck` one grey, not counted; a Rollout "promote and abort
are Argo Rollouts' — not here", its Deployment "scaled by its Rollout" —
and under it by its owner references (`Child`, `Owner`) a Deployment's or
a Rollout's newest ReplicaSet and any still asking for pods (the rest
folded), each with its pods (50 drawn, the rest counted), a StatefulSet's,
DaemonSet's or Job's pods, a CronJob's 5 newest Jobs; pods with their own
health (`KubeMarkedHealth.pod`, gitops-engine's rule from the Status,
Ready and Restarts cells: `Err*`, `*Error`, `*BackOff` Degraded, an init
container's not) and never counted; a ReplicaSet's from its cells
(`replicaSet`); a copy of a member's mark — the ReplicaSet's, an HPA's
the section keeps on its app (`KubeMarkedApp.copies`) — under what it
names, never a member; its hooks apart; the hints its marks carry
(sync-wave, sync-options, compare-options, links as text, never opened —
D-3); its images and the commit an image's tag names, the manifests'
revision the Application's; what wasn't read. `KubeMarkedDetailSession`
(M4, the page's `markedRead`) reads only while the detail shows: a GET of
each member whose rule reads its object (workloads, CronJobs, HPAs — a
Service's, an Ingress's and a claim's cells say theirs), at most 50, 4 in
flight, 4 MB each, decoded off the main thread by `KubeMarkedWorkloadWire`
(which keeps `spec.selector` now, bounded — 1 KB in all — and never cut,
used only where every key and value is a label's) — one the section
settled in the last 15 s stands, and each read is told back to the
section (`KubeMarkedAppsSession.settled(byDetail:)`), which keeps it as
its own settle's and forgets the GET it had waiting —; then each
workload's ReplicaSets and pods (up to 200) by its own selector in its
own namespace, a CronJob's namespace's Jobs, as Table rows with their
metadata, a Table or nothing (`tableOnlyAccept`), 8 MB each, decoded off
the main thread to the allow-list (name, cells' health, controller, a
copied tracking id), each object once however many overlapping selectors
found it (`KubeMarkedAppDetail.unique`). No watch and no timer: read once
as it shows, again when its members change, shown again past 30 s, or
Read again (↻ or ⌘R: this cluster's objects, never Argo CD's Refresh).
A node opens its object in its own list (`openMarkedNode`) — its name
pressed, or ↩ on it: Tab takes the keyboard from the section's rows into
the tree (the page's `markedNode`, drawn picked), ↑ ↓ walk it as drawn
(`walk`, `step`), Tab, another row or Esc give it back —; its menu only
Open, Copy as kubectl and Copy Name (`markedNodeVerbs`). The object
opened records `markedOrigin`: `[` comes back to the app's detail (on the
node the keyboard opened), and on one of the app's own objects
(`Node.mayBeUndone`: a member, or an `ignore-healthcheck` one — never a
pod, a ReplicaSet, a CronJob's Job, a hook or a copied mark, which Argo
CD doesn't set back) its delete, restart, scale, pause, resume, suspend
or unsuspend confirmation adds "Argo CD may undo this: whether selfHeal
is on is in the Application, in another cluster" in the mode's words
(`KubeWriteConfirmation.make(note:)`, `undone`) — said, never a guard;
the same object from its own list says nothing of it. An apply on a live
object Argo CD tracks (its own tracking id, or its instance label alone)
where its Applications aren't read says that sentence in place of "your
change will be reverted" (`KubeFieldOwners.warnings(argoMarks:)`,
`KubeMarkedAppDetail.applyWarning`), why from `KubeManifestRun.
marksReason`: discovery's (not served, argoproj.io not answering); served,
the section's word of that cluster and user (`KubernetesModel.
marksReason(of:)`, told by `KubeGitOpsSession.marksModeSaid`) when it is
none listed or refused; else one row of Applications asked across the
cluster (`applicationsHere`, a Table, no object, only counted: none,
refused or no answer say "may"). `KubeMarkedAppDetailTests` (pure, the
sentinel, overlapping selectors, and M4 against the fake),
`KubeGitOpsMarksPageTests` (↩'s tree, a node opening its object by the
keyboard, `r` saying "may undo" on a member and nothing on a pod, a
ReplicaSet, a Job, a hook or a copy, `[` back, the section keeping what
the detail read), `KubeApplySessionTests` and the `kubernetesGitOpsMarks`
scenario's parts 2 and 4 (each detail read checked against the fake's
log) check it.

**In the checkout's rail** (gitops.md 14.2.5, D5). Where Argo CD's
Applications aren't read — not served, `argoproj.io` not answering
discovery, none listed (the section's word of the last five minutes —
`KubernetesModel.marksReason(of:now:)` —, else one row of them asked
across the cluster once P4 found none in its places; never once the
rail's own reads hold an Application, `updateMarksReason`), refused, or a
bound workload's own Application not there — the rail's GitOps part
(`KubePanelGitOps`) says the Argo CD apps that deploy the checkout as
read from their marks, in place of "managed by … (not in …)". The panel's
workload follows keep the marks (`KubeListOptions.marks`, its
`Workload.member`). **A**, the bound workloads' own marks: their app
`owns` them — the only answer that may — and each bound workload is
settled by one GET (`KubeMarkedWorkloadWire`, Argo CD's rule) as the part
first shows, within what P2 left of the read's 8, the rest "from its row";
again on a row event when its generation moved or it wasn't Healthy, 15 s
apart (`rowsMoved`); its health "the N objects bound here", its other
members as option B listed them counted beside ("1 more in jobs … not
counted"; "not all read" from a listing cut or refused), or "other
namespaces not read" where B didn't list the app. Where Argo Rollouts are
served and a bound Deployment is scaled to 0, the binding namespace's
Rollouts are listed as rows once (no watch; a Rollout runs a Deployment of
its own namespace only): the app's Rollout joins its bound app ("with its
app's Argo Rollout"), its GET — its phase — is spent instead of the
Deployment's, which is "scaled by its Rollout"; unread or refused, the
Deployment is an Unknown member, ranked with the others by Argo CD's
rules, never overriding a Degraded sibling (`KubeGitOpsMatch.health(_:
rollouts:)`). The settle asks the bound apps' Rollouts first, then the
bound workloads, then the Rollouts of the apps B, C or D found; one past
the 8 or whose GET failed says so (`settle(_:)`, `settledApp`).
**B**, `KubeCheckoutManifests`: the checkout's tracked `*.yaml`/`*.yml`
(`git ls-files` through the rail's isolated git; 2,000 files, 256 KB each,
32 MB in all; opened `O_NOFOLLOW`, inside the checkout once open by
`F_GETPATH`; test, example, fixture and vendored folders skipped; a file
holding `{{` the grammar can't read a Helm template, counted, and in one it
reads only a document whose four keys hold `{{` left out; each document's
`apiVersion`, `kind`, `metadata.name` and `metadata.namespace` read off the
YAML grammar's tree, nothing deeper, an alias left out; a kustomization's
prefix counted) set against the members' tracking ids, the cluster's
marked workloads listed as rows with their marks
(`KubeMarkedAppsSession.readRows`, Rollouts first, 5,000 objects and 30 MB
for every kind together — the M1 bound —, no watch; refused across the
cluster, read in the accessible namespaces) — or the section's apps when
it ranked them whole across the cluster in the last five minutes
(`KubernetesModel.keepMarkedApps`/
`markedApps(of:)`, kept while its page shows, by the page) —: a document
naming its namespace `describes` N of an app's objects, never `owns`; one
naming none only in the binding's namespace, and only "probably". **C**
(the app's name, its `<env>-<ns>-` and `-service` left out —
`KubeGitOpsMatch.stem` —, against the repository's name, a folder under
`apps/`, `deploy/`, `k8s/`, `charts/` or `manifests/`, a manifest's name in
its namespace) and **D** (an image's `org/repo` or last part against the
remote) are "probably", apart and muted, only when A and B found nothing:
the apps in the binding's namespace said alone (past three, "too many to
tell"), the others only counted on a line of their own
(`MarkedAnswer.elsewhere`: "2 more by name or image in other namespaces:
…", five namespaces named at most, never listed and never too many to
tell); with none in the binding's namespace, all said, none past three.
B lists only where something here carries a mark (a bound workload, `KubernetesModel.marksSeen`, the
section's apps); on production only once Find What Deploys This is
pressed; kept five minutes with the cache, whose key now holds what
discovery said of each tool apart (`KubePanelGitOps.mode(of:)`:
`argo=served|unserved|undiscovered;flux=…`). Nothing found says what was
compared and what couldn't be, never "not deployed"
(`KubeGitOpsMatch.MarkedAnswer`). A plain name's 404 in `argocd` is "not
in" only where this context's Applications were seen in `argocd` (the
section's, the rail's own listing) or none is here; else unreadable,
"its Application wasn't found in argocd; Argo CD's namespace here is
unknown" (`KubePanelGitOps.resolved`, `k8s_gitops checkout`'s too). The
part's line says why it reads from marks — "Argo CD isn't in <ctx>" only
where `argoproj.io` answered discovery (`KubeGitOpsMatch.marksLine`,
`MarkedPlace`) —; a row: the app, its state and why, whose health, where
its Application stands, why it matched, and Open — the page on the
binding's context (one the page's list hasn't read is read once more, else
said, the page's scope left alone), its GitOps section, the app's detail,
its namespaces added to the scope (`KubeGitOpsPanelHost.gitOpsOpenMarked`);
no GitOps verb; Ask Why with the rail's own words (below). `KubeGitOpsMatchTests` (B, C,
D, too many, nothing found, a scaled-to-0 Deployment beside a Degraded
sibling and beside its Rollout, the manifests reader's links, templates —
`{{` in a quoted alert beside a Deployment —, prefix and bounds),
`KubePanelGitOpsTests` (the stuck single replica by its GET, a settled row
read again only for a moved generation or an unhealthy state, ten bound
workloads and the 8, a Rollout-run app, the objects bound here, a cut
listing, production's B only pressed, a plain name not found in argocd
unreadable, a section's "none here" beside Applications the rail listed,
argoproj.io not answering, the section's verdict with no read, the
cache's key by what discovery said of each tool, a failed listing said
once and gone when one reads — `KubePanelGitOps.searched` —, the sentinel
kept out) and the `kubernetesGitOpsMarks` scenario's part 5 (the checkout
scenario's part 7 on the spoke: the paused app, team-1's Rollout-run app,
the config repository, nothing the rail keeps or draws holding the
sentinel) check it.

**For agents and Ask Why** (gitops.md 14.2.6, D6). `k8s_gitops`
(`KubeMCP+Marks.swift`) lists Argo CD's apps read from marks where no
Application here deploys them — `KubeMarkedAppsMode.of` over discovery and
the call's own read of Applications (`GitOpsKindRead.presence`; a cut one
derives nothing) —: for `kind: all` only where they are Argo CD's whole side
(not served, argoproj.io not answering, refused, served with none listed),
with `kind: marks` beside Applications too (coexistence's listed apps,
tagged as the section tags them; apps grouped by `app.kubernetes.io/instance`
alone only probably Argo CD's, never compared with the Applications, so
never said to have one or to lack one; a read of Applications that can't
tell said by its cause, `GitOpsKindRead.unlisted` — couldn't be read, or cut
at the agent's bound); `kind: application` never lists one. The page's
section's apps first (`keptMarks`: `MarkedAppsKept` holds the mode, the
reading, the tally — kept as they change, `markedKeepWatch` — and is used,
under five minutes, same cluster and user, its scope covering the call's,
with nothing read); else once (`readMarks`): the workloads' rows with their
marks (Rollouts where served; 2,000 objects or 16 MB a kind, `marksRows`;
refused across the cluster, read where the context says it may be), made
into apps, picked and ranked off the main thread (`marksMade`,
`marksRanked`, nonisolated, through `KubeBlocking`), then a GET of at most
20 that may be problems, the most recently changed first, 4 in flight, 16 MB
in all (`KubeMarkedFetch`: each GET in flight counts the most it may read,
so the bound holds whatever comes), the rest said unsettled; Argo Rollouts
served but not read whole (`marksRollouts`) leave a Deployment scaled to 0
with no Rollout of its app read Unknown (`KubeGitOpsMatch.health`), never
Ready; Services, HPAs, CronJobs and the rest not read for an agent, said.
The answer (`KubeMCPMarksText`, pure): the mode's line ("another cluster"
only for `notServed`), what health is, where they were read, the count (a
floor unless whole), a line an app (`marks  Failed  <app>  ns=…  2 Deploy
1 Svc  <sentence>: <object>  image=…`), at most 100, Ready only counted
unless `kind: marks, state: all`, never "no marked apps" from a read that
wasn't whole; plain numbers, whatever the person's locale writes — what the
section's and the rail's reads keep holds its counts as numbers
(`KubeCountedText`: `\(count: n)`, grouped on the page, plain to an agent,
`plain:`). `checkout: true` adds the rail's A–D (`gitOpsCheckoutMarks`: B
first — the rail's cache, its reason with it (on production only that, a
person's press's), else off production at the agent's bound, one row of
Applications asked first where they are served and none is held, as the
rail asks it —, then each bound workload's GET within the 8), each
with its health, whose and where its Application stands, in place of the
owner's "not in"; C and D's apps outside the binding's namespace counted
as the rail counts them (`CheckoutMarks.elsewhere`), with `failing_only`
only the failing ones — on a line of their own where none is listed
above them, "1 failing app by name or image in another namespace: …",
never "more" after nothing (`KubeMCPMarksText.checkout`);
`kind: application` reads nothing from marks and keeps
the owners' own lines. Ask Why (`KubeAgentBrief+Marks.swift`) is offered on
every app read from marks that isn't Ready — `a` and ⌘L in the section, the
row's menu, the detail's button, the rail's (`gitOpsAskWhyMarked`, its own
words) —: `KubeAgentBriefing.markedApp` hands one failing Deployment to its
own brief with the app named (`withMarkedApp`), else reads its causes and
other unhealthy objects by GET (6 at most, a fresh section's or detail's
read standing), the not-ready workloads' pods by selector as Table rows — an
Argo Rollout's by the selector of the Deployment its `workloadRef` runs,
read within the 6 — and the causes' events; what the context serves is the
page's, else the rail's, else read for the brief, else the built-in
workloads' kinds — never "not served" for want of one;
`KubeAgentBrief.markedApp` (pure) says the question in Argo CD's word, where
Argo CD runs, what only the Application knows and where, its health and
whose, each object, kubectl's and argocd's lines, the conditions, pods and
events as chips — every word scrubbed. No new tool, no write. `KubeMCPGitOpsMarksTests`, `KubeMarkedBriefTests`,
`KubeGitOpsMarksPageTests`, `KubePanelGitOpsTests` and the
`kubernetesGitOpsMarks` scenario's part 5 (and its rail part's Ask Why)
check it.

**At a spoke's size** (gitops.md 14.9.3, 14.12, D7). `kubernetesPerf`'s
last leg, `kubernetesGitOpsMarksPerf`, reads Argo CD's apps from marks on
a fake shaped as the surveyed production spoke (`FakeKubeAPI+MarksSurvey`:
1,161 Deployments, 980 marked and 207 at 0 — 115 run by Argo Rollouts —,
906 apps, 1,006 Services, 893 marked HPAs, a few copied marks, 70
namespaces, rows of about 15 KB with managedFields), reached by
`fake-prod`: the Overview's `marksSeen` (0.3% of reading the rows it looks
in, against the pods leg's Overview at most 5%), what the switch and the
Overview read a closed set; `g`'s first draw (1.5–2.5 s for 906 apps), M1's
first lists (15.3 MB of the 30 kept, D-6), M3 never watched (the Services'
1.8 MB of the 16 MB cut), the six copied marks on HPAs counted and nobody's
member; the settle's first minute (only GETs of one object, 60 at most,
once every first list is in, what may be a problem first — the five
single replicas past their deadline, the two stuck and the paused one,
all just synced under cells that read ready, said by Argo CD's rule in
that minute —, 1,151 to settle — twenty minutes of the section showing);
the sentinel in nothing the section keeps or draws; a burst of 500
Deployment events ranked in ~0.5 s; 2,000 readiness-only events, on what
the first minute settled too, asking nothing; the 906 rows scrolled; the
next minute M2's moves first, the only moves taken; the page closed and
opened again within the minute taking only the places freed since, never
a fresh 60; back to `g` with no M3 list again, and on a server refusing a
streaming list the rows in pages of 500; never more than 60 GETs in any
minute at the server from `g` on (`FakeKubeAPI.timedRequests`, its own
times); an agent's `k8s_gitops` with no section's apps kept, its
Deployments' rows against its 16 MB cut (recorded: 14.6 MB, 91% of it,
whole), at most 20 GETs — every part's reads a closed set, nothing
forgotten from the fake's log, GETs only,
every list of a marks kind rows with their metadata, nothing of Argo CD's
own kinds or Flux's, never a Secret or ConfigMap, the main thread never
held 500 ms (`MainThreadStall`, which says how much of its longest gap was
the main thread's own work). What it found: the settle's newest-first
order left the Rollouts' apps Unknown and the stalled rollouts Progressing
behind ~900 ready-looking workloads for up to twenty minutes (now
`KubeMarkedRefetch.doubtful` first), the minute counted from the take let
66 GETs through at the server (now held until a minute after the answer),
and the look-up bridged each row's annotations whole (now `argoMarked`).
Its fix pass: a place lapsed a minute after its take, answered or not, so
a slow server's queue grew past 60 and went out at once when it sped up
(`FakeKubeAPI.answerObjectsSlowly`: never past 60 now); a drop or another
context gave a fresh 60 — every return to a covered window, a closed page
or another context a minute's GETs more at a production API server (the
ledger); the doubtful-first order left a just-synced single replica stuck
behind its old pod Ready until every doubtful row was read (recently
changed is doubtful); the settle took whichever kinds' lists came first
(it waits for them); and the section shown before a context's discovery
was read never started the marks.

**The GitOps section** (`g`; gitops.md 2–3, G2): Argo CD's and Flux's
objects that live in or deploy into the scope on one screen, between Helm
and Forwards (`KubeSection.gitops`, its key an explicit `g` — the digits
stay — shown in the sidebar where `KubeGitOpsSummary.served` or a mark was
seen; `g` opens it everywhere, Argo CD's apps read from marks where no
Application here deploys them, above). It summarises; it lists no kind (their
lists stay in Custom Resources). `KubeGitOpsSession` (a window's, as its
page) reads only while the section shows on a page on screen: **R1** a
rows-only follow across the cluster of Applications, Kustomizations,
HelmReleases, GitRepositories and OCIRepositories (`includeObject=Metadata`,
as any list across the cluster), **R1c** Argo CD's controllers
(Deployments and StatefulSets in the namespace most Applications live in,
else `argocd`) and Flux's (`flux-system`) in one namespace each
(`includeObject=None`; `KubeGitOpsControllers`: one not ready shows the
banner and tags its tool's rows "may be stale", never a state), **R2** one
paged list of whole objects a served kind (`KubeClient.pagedObjects`: 20 a
page and 16 MB, halved on `KubeBodyTooLarge` with the same `continue`, an
object alone too large stops the kind, a 410 lists again; 500 objects or 64
MB a kind, two kinds at a time, each page decoded off the main thread by
the allow-list and dropped; the cut said), **R3** one GET (4 MB) when a
row's cells move from its summary's (date columns left out — the server
renders them relative), when a row that isn't healthy changes, or every
60 s while it is in progress (`KubeGitOpsRefetch`, pure: each at most once
every 15 s, 20 a flush, Failed, Blocked and Stuck first; 4 in flight; a
403 or an oversized one "couldn't read why"; the answers ranked and drawn
together with the next flush, never one by one). The watches are allotted:
the five kinds, the three controllers, two more for a kind refused across
the cluster, which is read in `accessibleNamespaces`, else `argocd` and
the namespaces Applications were seen in, or `flux-system`, plus the
scope's — never by reading a ConfigMap — said in the header. The
summaries are kept five minutes (`KubeGitOpsSession.Store`, in memory)
while the page shows, fresh only for the kinds whose read finished
(`done`: a section left mid-read reads the rest when shown again; a
fallback's re-read on a scope change keeps the kinds still pending; Refresh
holds every summary until its kind's new ones replace it; a refused kind's
spare watches are given back when its follow ends; a write's ref only for
the context the rows were read on): ↩ to a detail and `[` back reads no list again;
leaving the section ends the follows and GETs (`hide`), the page hiding,
another context or a credential failure drops them (`drop`). A 30 s tick
re-ranks with no read; a scope change only filters again (but in the
fallback). `KubeGitOpsSection` (pure) makes the rows (`KubeGitOpsRow`:
state, kind, `namespace/name`, Into — `→ ns` a destination, the managed
namespaces, `⇢ server` another cluster —, why, revision — Argo's `live →
target` while OutOfSync, Flux's applied —, source host-less, age since the
state began), problems first; live rows without a summary from their cells
alone, "not placed" off All Namespaces; the chips, Hide Ready (on above 50
rows), the header's words, the empty scope's hint ("Show argocd" adds the
namespace) and `k`'s `flux get …`/`argocd app get …` lines.
`KubeGitOpsSectionView` draws it in the Overview's card and pill language
over a `ResourceTable` (`kubernetes.gitops`), which stands in for the list's
table so it has the keyboard. `KubernetesPageModel+GitOps` routes the keys
(`gitOpsPress`: ↩ the object in its kind's list with its detail,
`openFromOverview(…, from: .gitops)` so `[` comes back; `x` its tree; `k`
and ⇧K copy; `s` argocd's sync or flux's reconcile with its source in a
tab; `r`, `p` and ⌫ on to the page's own writes through `writeTarget`,
which is the row picked), the right-click (`gitOpsVerbs`: Open, the
detail's verbs, Copy; several rows Open and Copy only), the palette's rows
(`k.g.…`) and `:gitops`, `:argo`, `:flux` (the last two one tool's rows).
`KubeGitOpsSectionTests` (rows, scope, columns, chips, words, R3's policy,
the banner), `KubeGitOpsSessionTests` (against the fake: GETs only, rows-only
watches, one paged list a kind, paging never past what is left, the store
left mid-read, Refresh, R3 at scale — 20 GETs a flush, four in flight, 15 s
an object —, the fallback across scope changes and a namespace refusing,
kinds not served never asked, the banner, 600 Applications cut at 500,
GETs that come back ranked together at the next flush) and `kubernetesGitOpsSection`
(`E2ERunner+KubernetesGitOpsSection`) check it; `kubernetesPerf`'s GitOps leg
times it with 1,000 Applications (below).

**Grouped, and its filter's tokens** (gitops.md 2.8, G4). `G`
(`KubernetesKey.groupBy`, a no-op outside the section) cycles
`KubeGitOpsGroupBy` — none, tool, source, owner, destination — kept in the
page's `KubeGitOpsViewState` with the groups folded; the chips' menu picks
one too. `KubeGitOpsGrouping` (pure, reads nothing) sets each row's
`KubeGitOpsGroupKeys` as the row is made, the summaries at hand as peers:
by source a Flux object's source object (a HelmChart standing for its
repository), which heads its group with its own state, and Argo CD's
Applications by repository (`GitRemoteURL`, never userinfo); by owner its
ApplicationSet, else the top of its parents by tracking id, instance label
or Flux's labels (five hops, a cycle ended; "probably" Argo CD names nobody
not summarised), else its `dependsOn` root — an object others name heads
its own group; by destination another cluster said, its destination's
namespace, the namespaces it manages, sources apart. `groups` keeps the
visible rows' order inside each group (head first), puts groups with a
problem first, then by title, the catch-all ("No owner", "Not summarised")
last; the table's rows are `KubeGitOpsListRow` — a group's own row across
the columns (↩ or its chevron folds it), or an object's. `KubeGitOpsFilter`
reads the filter's `is:`, `kind:`, `tool:` and `repo:` words (commas for
any of several, `-` to turn one around; an unknown value said beside the
chips, matching anything), then the text over name, why and source; a
word with another list's key (`label:`, `ns:`) is nothing here, and an
`is:` asking for a state keeps Hide Ready from hiding it.
`KubeGitOpsGroupingTests` and `kubernetesGitOpsSection` check it.

**A GitOps object's detail** (`KubeGitOpsDetail.swift`, pure; gitops.md
2.9, 6.2, G3). An Application, ApplicationSet, Kustomization or
HelmRelease's Overview opens with a GitOps header, read from the body the
detail's one GET already brought (`KubeDetailSession.gitOps`) through the
summaries' allow-list plus `KubeGitOpsWire.Detail` — Argo CD's last 10
`history` entries (revisions and times, never their `source(s)`), the
resources out of sync or needing pruning and the operation's failed ones,
50 each, the rest counted, never decoded. It says the ladder's state and
why with its age ("Failed: upgrade to 1.5.0 failed; rolled back to 1.4.2
(4m)"), its sources with their host ("values from this repo" for a `ref:`
one), the revisions applied, attempted, wanted and fetched with when,
where it deploys, its interval, prune, auto-sync or suspension, Argo CD's
last operation, its out-of-sync resources (each opens its object) and
history, its conditions (5.3's, copyable), and its chain — the source, a
HelmRelease's chart, each `dependsOn`, the ApplicationSet or object that
manages it — with each link's state, each opening it. The chain's states
come from the section's summaries (`KubeGitOpsSession.peers`, kept five
minutes while the page shows): nothing is read for it, and a link the
page holds no summary of is said as not summarised. **Ask Why** takes
these four kinds (`asksWhy`; `a` in the section acts on the row picked,
`askWhyRef`): offered while the object is Failed, Blocked or Stuck — the
detail's read, else the section's row, else its own list's cells (which
can't tell Blocked or Stuck: offered unless Ready) — greyed with why
otherwise. `KubeAgentBriefing.gitOps` reads the object by one GET (4 MB),
its chain from the summaries and what they lack by a GET each (at most 6,
never a Secret, a ConfigMap or a Helm release), so a Blocked one names its
root cause; the brief (`KubeGitOpsDetail.brief`) is the header's words, the
conditions, Argo CD's operation, failed and out-of-sync resources and
history, the chain — every word through `Secrets`, shown whole before it is
sent. What needs a matched checkout (§4.2) comes with the rail's match:
each history entry opening a review of `git diff a..b -- <path>` (G5,
What deploys the checkout, above), and the rail's Ask Why's commits
between applied and attempted (G6, Has this branch reached the cluster,
above). The brief's
chain is followed only where it isn't ready — a summarised link that
isn't ready or progressing, else what the summaries lack read in
`readOrder` (the dependency its Ready message names, then its sources),
stopping at the first that isn't — so the six reads reach the branch that
fails, never healthy siblings. The detail's body is decoded once
(`KubeGitOpsWire.detailRead`), off the main thread, and the header
observes the section's session, so a refetch or the tick redraws it. `KubeGitOpsDetailTests` (pure: the
sentence, the lines, the chain and root cause, the bounds, the brief, the
sentinel never in any of it), `KubeGitOpsAskWhyPageTests` (against the
fake: offered on a Failed one, greyed on a Ready one, a Blocked one's chain
read by a GET, GETs only) and `kubernetesGitOpsSection` (the header, `a`'s
brief) check it.

### The cluster's API docs

**The cluster's own API docs** (`KubeOpenAPI.swift` and
`KubeManifestFields.swift` (pure), `KubeAPIDocs`, `KubeExplainView`;
analysis 3.15): `kubectl explain` beside the file, from the cluster's own
`/openapi/v3`, CRDs included. `KubeOpenAPIIndex` reads the index (each group
version's `serverRelativeURL`, its hash in the query; only a path under
`/openapi/v3/` is ever followed — the URL is the server's word and goes
through Overterm's proxy), `KubeOpenAPIDocument` one group version's
document into `KubeSchema`s by component name and kind
(`x-kubernetes-group-version-kind`), bounded as it is read: 32 MB, 20,000
schemas, 500,000 nodes, 64 deep (a deeper schema is taken as saying
nothing of its fields). `lookup(gvk, path)` walks a field path through
`$ref`s and `allOf` (folded, refs followed 32 deep, so JSONSchemaProps
ends), arrays (by `[]` or by the next field's name, kubectl's
`pod.spec.containers.image`) and maps (any key): the field's
`KubeFieldDoc` — kubectl's type names (`[]Container`,
`map[string]string`, `IntOrString`, `Quantity`), required, its words and
its fields —, else where it stops (`.unknown(index, parent)`), `.opaque`
under preserve-unknown or a bare `Object`, `.noKind`. `KubeExplain`
parses `deployment.spec.replicas` and says it as kubectl explain's plain
text does, and the hover's words. `KubeAPIDocs` (`KubernetesModel.apiDocs`)
reads them only when asked — a hover over a field, ⌃Space, Explain —, with
GETs through the context's proxy in a background slot (`agentClient`; a
hover where the mouse merely rests reads as nobody asked, `spareClient`:
never a browser sign-in, never a proxy closed for it):
`/version` (again after five minutes; another version drops what was read),
`/openapi/v3` (again when it lacks the group version asked and is 30 s
old: a CRD applied since), the group version's document (once per URL:
a new hash reads it again), parsed off the main actor, concurrent reads of
one shared. Kept in memory per context and cluster (`sameCluster`: the
kubeconfig pointing the name elsewhere is another cache), never on disk:
4 contexts, 12 documents a context, 96 MB in all, the least recently used
out first (`maxBytes`). Each answer is read as it arrives
(`KubeClient.get(_:maxBytes:)`, over the connection's stream) and cut off,
its connection closed, once it passes its bound — 4 MB for the index,
32 MB for a document: an aggregated server's oversized one is never held
whole (`KubeBodyTooLarge`). A failure of the context's (unreachable, a
sign-in, no OpenAPI v3) is kept a minute, one group version's (its
document forbidden or too big) for that group version — a hover doesn't
ask again at every move, an expired sign-in would run its exec plugin each
time —; a group version the index lacks (`KubeDocsUnserved`) and what an
unasked read was refused aren't kept, and Explain asks anew (`retry`).
⌃Space whose docs can't be read falls back to the regular completion
(`triggerCompletion(skipKube:)`). An explain run's answer shows only if
it is the latest and its query and context are still the ones asked
(`generation`); a failure clears the answer before it. `KubeManifestFields` scans a manifest's lines
— block maps and `- ` items (at their key's indent or deeper), quoted keys,
comments, block scalars and unclosed flow values skipped, documents split
on `---`, 2 MB and 50,000 lines at most — into each key's path and the
document's apiVersion and kind, the key at an offset (its line's, on a
value), and the `Slot` a key typed at the caret goes in (its holder's
path, the word typed, the keys already beside it). The editor
(`EditorViewController+Kubernetes`, a manifest buffer's
`KubeManifestSession`): a hover asks the session (`fieldHover`) before
the language server, and falls through to it when the docs say nothing;
completion offers the holder's fields not yet there (`candidates`:
prefix first, then required, then by name; `name: ` inserted at a line's
end) from what is cached while typing, read first on ⌃Space; the fields
the cached docs don't know are warnings (`fieldMarks`, from the cache
alone, again once typing pauses: `buffer.kubeDiagnostics`, shown with the
server's), and a kind the document lacks is marked on its `kind:`. The
manifest bar's Explain opens `KubeExplainSession` on the field at the caret,
at the document's apiVersion, in the right-hand pane
(`KubeManifestPane.Shown.explain`, `showExplain`); the palette's Kubernetes
Explain… opens it on the page's context, reading nothing until Explain is
pressed. A field's fields open with a press, Up goes back a step, Copy as
kubectl gives `kubectl explain Q --context C [--api-version V]`; a kind not
in the page's discovery is asked of the server once. `FakeKubeAPI` serves
`/openapi/v3` and each group version's document (`FakeKubeAPI+OpenAPI`:
the server's shape — `allOf: [{$ref}]`, the shared types in every
document —; Deployment, Pod, Service, ConfigMap and Secret with their real
fields, trimmed; others a `spec` that takes anything; a CRD the schema
`addCRD(schema:)` gave it; `servesOpenAPI` off, an old server's 404).
`KubeOpenAPITests` (fixture documents in the server's shape — a core
group's and a CRD's —: refs, allOf, arrays, maps, types, unknown fields,
a self-referring schema, the bounds, explain's text),
`KubeManifestFieldsTests` (paths, slots, marks, completion) and
`KubeAPIDocsTests` (against the fake: GETs only, cached, a new version,
another cluster, a CRD applied since, a failure kept — the context's or
one group version's —, an unserved apiVersion not failing other kinds, an
oversized document cut off as read, the cache's bounds (the bytes' too,
across contexts), a mouse hover on an unsigned oidc context starting
nothing;
the session's hover, marks and completion; explain) check it, and the
scenario's `kubernetesAPIDocs` (`E2ERunner+KubernetesAPIDocs`): a checkout's
Deployment reads nothing until hovered, the hover shows `replicas`' docs
from fake-dev's API through its proxy, `replicaz` is marked, completion
offers `revisionHistoryLimit` from the cache, Explain says
`deployment.spec.replicas` in the pane, a CRD's field is explained, and
⌃Space against a server without OpenAPI v3 still offers the buffer's words.

### Pod files

**Pod files** (`KubePodFiles.swift` (pure: `KubePodCopy`),
`KubernetesPageModel+PodFiles`; analysis 2.24, decision 10, Section 5's
process table): no file browser — pod files are rare — but `kubectl cp` in
a tab. A pod's Copy from Container in a Tab… and Copy into Container in a
Tab… (`KubeProcessVerb.copyOut`, `.copyIn`; its menu, its detail's More,
⌘K; no letter, `f` is forwards) build
`kubectl cp POD:PATH LOCAL` or `kubectl cp LOCAL POD:PATH`, `-c`,
`--context` and `-n` always, each word quoted for zsh. kubectl cp is tar
through exec, so both are `KubeProcessVerb`s with `create pods/exec` asked
of `kubectl auth can-i` first, and a context's `shells` off refuses both; a
copy in writes the container's files, so it is a writing process — refused
on a read-only context (any class set `writable: false`). The path: the class check, can-i, the pod read for its
containers (one picked as a shell's, the default first), the paths — out,
the container's path asked (from its `workingDir`, else empty), then a
save panel (the path's last part suggested, a colon made `-`); in, an open panel (a file or a folder), then where in the container
(`/tmp/<name>` offered) —, `KubePodCopy.problem` (a control character would
break the typed line; a local path must be absolute and colon-free, since
kubectl reads `x:` as a pod; a copy out of `/` alone, the container's whole
filesystem, is refused — `outProblem`), then `confirmTabCommand`: every copy is
confirmed in the window on every class, naming the context and namespace
(red on production), the pod, container and both paths and the command,
the class check made again, and the command typed into a tab pinned to the
context (`KubernetesActions.askText`, `pickSave`, `pickOpen` ask the
window). `KubePodFilesTests` checks the lines, odd paths' quoting, the
paths refused, every class for both directions, shells off and the
confirmation; the scenario's `kubernetesPodFiles`
(`E2ERunner+KubernetesPodFiles`): on fake-dev Copy In greyed and refused,
Copy Out asked through the window's text sheet, the runner answering the
save panel, cancelled then recorded quoted in a tab pinned to fake-dev;
fake-dev made writable by its entry, Copy In recorded the same way; on
fake-prod Copy In refused and Copy Out asked with PRODUCTION; only GETs and
access reviews on the fake (the stand-in kubectl answers can-i).

**A pod's Files tab** (K8S-G4, decision 10's deferred browser:
`KubePodFolder` (pure), `KubePodFolderRunner`, `KubePodFilesSession`,
`KubePodFilesView`, `KubernetesPageModel+PodFolders`): a pod's detail has
a Files tab listing its container's folders by running Docker's listing
script (`DockerFiles.script`, plain `sh`) through `kubectl exec` — the
proxy refuses exec — with `--context`, `-n` and `-c` always, the context's
kubectl and environment as can-i's, under the proxies' credential rules,
30 s and 1 MB read. The path: the class check (`KubeProcessVerb.listFiles`:
reads only, so a read-only context lists too; refused where `shells` is
off — `listingOff`), `kubectl auth can-i create pods/exec`, then the
listing. Off production the tab lists its first folder (the container's
`workingDir`, else `/`) when it shows; on production it lists nothing
until asked — the tab waits, and every listing (a folder opened, a crumb,
Refresh, another container) is asked in the window with PRODUCTION on
its scope; nothing is read in the background. Folders and links open, a
missing folder is said, an image without `sh` says it can't be listed
and offers Copy from Container…; a file's Copy Out… goes to `kubectl cp`
with its path and container (the save panel next, then the copy's own
question), and Copy In Here… offers the folder shown. A later listing
always wins over a slower earlier one. `KubePodFolderTests`; the
scenario's `kubernetesPodFolders` (the stand-in kubectl answers `exec`
with a fixed tree and logs its words).

### The Docker page

**The Docker page** (`KubeRunLocally.swift` (pure),
`KubernetesPageModel+RunLocally`; analysis 3.12): a pod's or a workload's
(Deployment, StatefulSet, DaemonSet, ReplicaSet, Job, CronJob — the pod
template, `KubeRunLocally.podLike`) Run Locally on Docker… and Scan Image
on Docker (its menu, its detail's More, ⌘K; no letter). Both are reads —
one GET of the object, never of a Secret or a ConfigMap it names — so they
are offered on every class, greyed while Docker is off; the container is
picked as a shell's. Run Locally hands `KubernetesActions.runLocally` a
`DockerRunSpec` (`KubeRunLocally.plan`) and the window opens the Docker
page's Run window on it: the image; a value given copied, `$(VAR)`
expanded as the kubelet does, unless its name or value looks secret
(`Secrets.isSecret`, `maskURL`, `scrubCredentials` — a `ghp_…`, a JWT, a
`password=` pair under a harmless name); a Secret's key, a secret-looking
value and a ConfigMap's key (named, not read) as `DockerRunSpec.Ask`s — a
name the wrapper shell or docker itself reads (`PATH`, `IFS`, `LD_*`,
`DOCKER_*`: `Ask.reserved`) left out and said; the pod's own fields filled
(name, namespace, node, service account), the rest left out and said;
`envFrom` named; each port on 127.0.0.1; `command` as `--entrypoint` and
its first words, `args` after, `$(VAR)` expanded in them too (an asked one
as `"$VAR"`, `KubeRunLocally.Part`) and a secret flag's value
(`Secrets.maskArguments`: `--requirepass x`, `-px`) an ask of its own,
`OVERTERM_ARG_n`, read but not passed to the container (`Ask.env`) — a
word with two secrets leaves the command out, said; volumes said, not
mounted. An ask is never
a value in Overterm: with asks, `DockerRunSpec.line` is a `sh -c` that
reads each from the tab (`stty -echo` for a secret; ^C or ^D runs nothing)
and passes it by name, `-e KEY` — so it reaches neither the command line,
the shell's history nor a file. Nothing runs until Run in a Tab. Scan hands
`KubernetesActions.scanImage` the spec's image and the digest the kubelet
ran (`status.containerStatuses[].imageID`); `DockerPageModel.scanImage`
opens Images, finds the engine's copy — by that
digest when known, only an image whose `RepoDigests` record it (a local
tag of the same name is another image), else by any name it goes by
(`localImage`, pure) — and scans it as `repository@digest` (`pinnedName`) and scans it on its Vulnerabilities tab through
the existing path (`scanVulnerabilities`); an image the engine hasn't is
asked first, then pulled — by digest when known — for the engine's
platform and scanned when it is listed (`pullThenScan`; a pull that can't
start said). Local contexts (`docker-desktop`, `kind-*`,
`k3d-*`…) are local by name (Section 5); Overterm never turns a local
cluster on. `KubeRunLocallyTests` checks the plan from fixture pods and a
workload's template, the asked command, the image matching, the handoffs
against `FakeKubeAPI` (only GETs, no Secret or ConfigMap read) and
`FakeDockerEngine` (here, scanned; not here, asked, nothing pulled; Pull
and Scan pulling the digest beside a stale tag, then scanning it); the
scenario's `kubernetesDocker` (`E2ERunner+KubernetesDocker`): from a
fake-dev pod, Run Locally lands on the Docker page's Run window with the
image, the plain env, the port, the Secret's key and the secret-looking
value asked (read off the sheet, no value drawn), Run in a Tab recorded as
the asking `sh -c`; Scan lands on the image's Vulnerabilities tab, scanned;
an image not on the engine asked and Cancel pulls nothing.

### The scenarios

**The scenario** (`kubernetes`, `E2ERunner+Kubernetes`; about 260 s,
each part's time said in its output, `kubernetesPart`; the charts —
metrics-server's, the workload, node and namespace tabs, Prometheus —
are `kubernetesCharts`, testKubernetesCharts, about 120 s, on a fake of
its own set up the same way): testKubernetes
names a temporary OVERTERM_KUBECONFIG; the scenario opens the page before
the file exists (no kubeconfig), then starts `FakeKubeAPI` on a socket
and 127.0.0.1 and writes there two contexts on it, `fake-dev` (remote,
set read-only by the run's `kubernetes.contexts` — writable is every
class's default — although its server is loopback) and `fake-prod`
(production by name, writable, each change asked). `kubernetes.kubectlPath` names a stand-in script
of the run's own (`writeStandInKubectl`): it answers `auth can-i` itself
— no for `pods/attach` — recording its KUBECONFIG and arguments, and
`exec`s the real kubectl for the rest. With kubectl installed the real
`kubectl proxy` runs through it in front of the fake (that file as its
only KUBECONFIG, `--context`, a HOME of the run's own); else a stand-in
connection goes to the fake's socket. It checks the pods
listed as rows only in the server's columns, a crashing pod's reason
(and drawn, read off the window), the watch's changes, the keys, all
namespaces (two same-named pods apart, metadata asked for there),
`label:` sent to the server through the proxy (and said); `field:` too —
a finished pod left out by `status.phase=Running`, the fake recording the
fieldSelector on the list and its watch, said, and `k` by the key as the
window takes it copying the list's command with it (the user's pasteboard
put back after); every kind —
what fake-dev serves read and drawn in its sections, `:` by the key as the
window takes it (the field given the keyboard, its completions drawn),
`:deploy`'s deployments in their own columns as rows only, with the Status
read off them (drawn), `k` on one copying its `-o yaml` command, ⌘K finding
a deployment, "Go to Deployments" and the page's Copy as kubectl, the list
exported as CSV by the menu's action into the run's folder in the visible
columns (no write problem), Copy Rows as TSV (the visible rows) and as CSV
(the selected one) on the pasteboard, put back after, Tab completing
and Esc closing by the field's own commands, `:widgets`' custom resources
in the CRD's printer columns (the wide one behind `w`), a kind nobody
serves said, `3` and `6` (Network's services, the cluster-wide nodes), a
secret's row with no value, a CRD applied while the page shows appearing
by the CRD watch and listed, `:po` back; the detail — a pod by ↩ as the
window takes it, read with one GET, its phase, node, image and owner
(drawn), its YAML without managedFields or the last-applied annotation
(drawn; the toggle shows them), its events by uid, the warning first
(drawn); the ReplicaSet and the Deployment followed as links, the
deployment's replicas, strategy, rollout and selected pod; ⌘[ ⌘] by the
key as the window takes them (⌘[ the menus' with nothing behind), `[`
`]`; a stuck deployment opened by a click, its progress deadline said
(drawn), the detail following the list; a pod's logs — `l` by the key
as the window takes it, its default container's last 500 lines followed
with timestamps (in the text view, its end in view, drawn), older lines
by a larger tail when scrolled to the top, a line written coming by the
follow, the fake dropping the stream and the view resuming by
`sinceTime` with what was written meanwhile (one of the very time of the
last line shown) and nothing twice, newest first, Save As into the run's
folder, ⌘L on picked lines scrubbed with the pod as context, the detail
following to the crashing pod and Previous showing its crashed
container's lines (drawn), the stream closed with the detail, only GETs
of `log`; a Secret's detail that reads
nothing (drawn) until Show is pressed where a person presses it, then
one GET, its keys with the values masked (drawn, the length shown), one
revealed and another masking it (drawn, then not), its YAML masked, the
next row dropping every value, a TLS Secret's certificate (drawn) and its
key never revealable, Esc and the page hidden dropping them, and no value
in the app's unified log — testKubernetes checks the app's output and
errors hold none either; Esc; `n` by the key
as the window takes it, a namespace picked by typing, one typed that
nobody listed, Esc; `c` to `fake-prod` and back;
`fake-prod`'s band, drawn; that `fake-dev`'s proxy refuses a POST, a
DELETE, an exec and a port-forward; that the fake recorded no write and
no subresource but a pod's log; that hidden the page's watch ends and nothing is asked;
⌃⌘J from the terminal — the model held, a pod (with its reason), a
context and a namespace found, ↩ showing the pod selected on the page,
the hold let go; Terminal in this context — opened from the context
card on `fake-dev`, its tab pinned to `fake-dev` in `shop` and a
Kubernetes tab, its `KUBECONFIG` the pin's file (in the run's support
folder, 0600, the context and namespace, no credential) then the run's
kubeconfig alone and nothing else given the shell, the shell having it
(a `printf`, never kubectl), its header's label drawn, a split pinned
too, a row's verb recorded with the row's namespace, `fake-prod` from
the palette asked first naming it (Cancel opens nothing), confirmed,
its band drawn, and the kubeconfig never written; a pod's commands —
can-i asked of the stand-in as a pod is picked (the run's kubeconfig
alone, `--context`, `-n`, once a minute), attach greyed with its reason,
`e` and `t` recorded with their tabs (pinned to `fake-dev` in `shop`,
their KUBECONFIG the pin's file and the run's), `A` opening nothing and
saying why (drawn), two containers asking which (the default first),
and on `fake-prod` a shell asked first naming the context and pod
(Cancel opens nothing), its tab's band, and not asked again for the pod;
port-forwards — `f` on `fake-dev`'s Service `web` (read-only, after the
stand-in's `can-i create pods/portforward`), the sheet with the Service's
port and a free local one (drawn), resolved to its ready endpoint's pod
and run through the stand-in kubectl (`port-forward pod/web-7d9 L:8080
--context fake-dev --namespace shop --address 127.0.0.1`, the run's
kubeconfig alone), which listens and answers with its pod's name; the
fake then replaces the pod and the stand-in is ended by its pid, as
kubectl ends when its pod goes, and a second stand-in starts for the new
pod on the same port — answering, the pill and Tab Info naming it, `9`
listing it (drawn), `o` opening it; Edit moving its local port, kubectl
exiting starting it again on the same pod, the Service gone stopping it
and saying so (drawn); a Quick Forward of a pod opened once it forwards;
nothing but GETs reaching the API; writes
(`E2ERunner+KubernetesWrites`) — `kind-fake` (local by name) added to
the run's kubeconfig and read, a pod deleted by ⌫ as the window takes
it once its access review reached the fake, the sheet naming the verb,
object, context and namespace and the kubectl it equals, nothing
written while it asks, ended by the runner's own `endSheet` and landing
as one DELETE, the list following by its watch and the outcome drawn; a
deployment scaled from the `=` sheet (drawn) 1 → 3, the scale
subresource patched and its row 3/3 by the watch; on `fake-prod` Delete…
greyed while its entry sets `writable: false` (⌫ only saying so, drawn,
nothing sent, its proxy refusing a POST), then, the entry gone, writable
with no switch (the owner's decision): ⌫ asking for the name — a wrong
one sending nothing, the right one landing; on `fake-dev` every write greyed with why and nothing reaching the
fake, not even a review; and Kubernetes off stopping every
forward, its kubectl ended;
Flux's and Argo CD's verbs (`E2ERunner+KubernetesGitOps`, Flux and Argo
CD verbs, above): on fake-dev greyed and refused with nothing sent; on
kind-fake a Kustomization suspended, resumed and reconciled by `p`, `p`,
`r` as the window takes them, each asked in the sheet with its flux
command and landing as one merge patch, its tree's GitRepository
reconciled from the node's verbs, an Application refreshed by `r` and its
sync by `s` recorded in a pinned tab, nothing else written;
a manifest in the editor (`E2ERunner+KubernetesApply`, Manifests in the
editor, above);
usage and the Overview (`E2ERunner+KubernetesMetrics`): the Pods list's
CPU and Memory dashes with the fake's metrics-server gone (said, drawn,
nothing asked of metrics.k8s.io, the list fine), values once it serves
them (drawn, asked in the namespace, polled while shown, not once
hidden), `1`'s Overview — pods by phase asked by field selector, the
crashing pod and the stuck Deployment first, the hour's warnings, an
application by its labels, the cluster's usage of its allocatable
(drawn) — and its follows ended by `2`;
attention and the checkout's chart (`E2ERunner+KubernetesAttention`): a
fixture checkout bound to fake-dev/shop with a release and a selector,
its tab open and another selected — its pods and deployments watched in
the background with the page hidden, the selector the server's and
nothing else read; a pod going into CrashLoopBackOff marking that tab
only (its menu's and the Inbox's Ask Why, the brief of that pod for that
checkout), a stuck rollout marking it again, both gone clearing it; with
`maxProxies` 2 the page moving to another context while every slot is
busy closing the background proxy, the tab's "not watched" (drawn), and
watched again once a slot is free; Diff Chart through a stand-in helm
(the values on its stdin, `KUBECONFIG=/dev/null`, no values file), the
Secret masked before and after and the Deployment's replicas in the
changes pane (drawn); Upgrade… refused on fake-dev, reviewed, asked and
recorded on kind-fake in a pinned tab, the values asked for and a wrong
name running nothing on writable fake-prod; its tabs closed, the
watches end;
the page with Kubernetes off; and that every kubectl it started ends —
the scenario's `exit` isn't the app's quit.

**`kubernetesPerf`** (`E2ERunner+KubernetesPerf`, testKubernetesPerf, its
own OVERTERM_KUBECONFIG): 5,000 pods in one namespace on the fake, with
usage, spoken to on its socket directly — the first draw (opened until
the table holds every row, under 5 s; ~0.7 s here), a burst of 500 watch
events applied by the one watch (under 3 s; ~0.25 s), the list scrolled a
third of a screen a step (p95 under 35 ms, as dockerPerf's; ~18 ms), and
the 5,000 rows sorted by CPU (under 250 ms); closed, no watch and no
polling are left. Its charts' budgets (metrics.md 5.3; `E2ERunner+
KubernetesChartPerf`, and the rest at scale in `+KubernetesChartBudget`,
stage M12): a plot of 13 × 300 points (≤ 5 ms; ~0.5), 200 hover moves
(p95 ≤ 2 ms; ~1.4), a pod's and a 50-pod Deployment's Metrics tab first
drawn (≤ 50 ms; ~37, ~29), the Overview from Prometheus with 60 nodes —
X4 the hottest 50 — built and first drawn (≤ 50 ms; ~29, 70 before X4
was one Canvas), an 8 MB answer of a thousand series decoded off the
main thread (≤ 150 ms; ~118, 250 before) and merged into the cache off
it (≤ 50 ms; ~6), the cache within 12 MB, a byte past 8 MB refused
unread, and the usage ring full — 200 detail keys' six hours and 5,000
rows — merging a poll off the main thread (p95 ≤ 50 ms; ~5) under its 6 MB.
The Overview is timed on its own view (`KubePrometheusChartView` over a
monitor of its own, `present`). The steady states and the hidden page are
`kubernetesCharts`' (`kubernetesChartsSteady`): at 24h, refreshed every
500 ms with the tab's clock held, no `query_range` within the step, then
five minutes on one a query, its last steps only; Live at its own
intervals, at most one GET a target and one `query_range` a query in 6 s,
under 3% CPU; hidden, the readings stopped and the metrics proxy closed
(`proxyCloses`) within 60 s, then nothing of metrics read.
Its GitOps leg (`E2ERunner+KubernetesGitOpsPerf`, gitops.md 3.2, 8.4, G8):
1,000 Argo CD Applications (`FakeKubeAPI.addGitOpsPerfApplications`, ~7 KB
each whole, with the managedFields and the client-side apply's annotation
a busy one carries — `tableManagedFields` puts them in the rows' metadata,
as a real server does; `bytesSent` counts what was answered a resource).
`g` across every namespace drawn with every row live and 500 summarised
(under 5 s; ~0.7 s, the main thread held under 500 ms; ~0.3 s), the rows'
first list ~5 MB (~5 KB a row; §3.2's bound 30 MB, so R1 keeps
`includeObject=Metadata`), the summaries ~4 MB in 25 pages of 20, cut at
500 and said; a burst of 500 status writes — 450 `reconciledAt` alone,
nothing read, and 50 turning Degraded, each read once, at most 4 in
flight and 20 a flush — applied in under 3 s (~1.5–2 s); the table of
1,000 rows scrolled (p95 under 35 ms; ~18 ms); another section ends its
follows and `g` again reads no summary. What it found: each GET's answer
ranked the 1,000 summaries and drew the table again on its own — the
burst took 7–8 s with the main thread held 0.5–0.8 s at a time; the
answers now wait for the next flush and are ranked once together
(`KubeGitOpsSession.reranking`; `KubeGitOpsSessionTests`).

**`kubernetesScale`** (`E2ERunner+KubernetesScale`, testKubernetesScale,
its own OVERTERM_KUBECONFIG): a large cluster's shape — 5,000 pods across
50 namespaces, each namespace's ten Deployments with their ReplicaSets and
a Service each, `acme-00` one Deployment of 200 pods — listed in every
namespace: the first list to rows by one streaming list (under 5 s; ~0.5
s here), the list scrolled as dockerPerf scrolls (p95 under 35 ms; ~15),
500 watch events across 49 namespaces applied by the one watch (under 3
s; ~0.2 s), the Overview's health checks read, decoded and checked (under
3 s; ~0.5 s), then with every list answered 100 ms late, one after the
other against four at once (`KubeHealthSession.readWidth`; 1.5 s, 0.84),
the 200-pod Deployment's dependency tree (under 2 s; ~0.3 s; its pods one
bounded read by its selector, 150 counted not drawn), late again (0.71 s,
0.36), and the footprint after (under 900 MB; ~310, the fake's objects in
the same process). Reads only.

## Terraform

The design is docs/design/terraform/analysis.md (its Section 9 the
stages). Built so far: the groundwork of stage 0, stage 1a, HCL in the
editor, stage 1b, which root, which workspace, and is it production,
stage 1c, guarding agents, stage 1d, the plan in the right slot,
stage 2a, the apply, with every guard, stage 2b, a new worktree's roots,
stage 2c, state and outputs, masked, stage 2d, drift and terraform test,
stage 2e, force unlock, and stage 2f, a review's Terraform section.

- **Roots** (stage 1b, analysis 4.12, 6.1, 6.2). The rail's Terraform panel
  (`SidebarPanel.terraform`, ⌥⌘E, `terraform.enabled` on by default) is the
  selected tab's checkout's (`Tab.checkoutSource`, as the other panels).
  `TerminalWindowController+TerraformPanel` follows the selection, says
  when it is on screen (the sidebar open on it, the window visible), and
  hands it the diff's watcher's paths (`DiffModel.changes`) and files —
  no watcher of its own. `TerraformPanelModel` reads only while shown: a
  change while hidden marks it stale (`reads` counts, for the scenario).
  A read is one `git ls-files` of Terraform's patterns, cached and
  untracked-not-ignored, so `.terraform/`, `.terragrunt-cache/` and
  `node_modules` stay out, capped at 20,000 matches and 2,000 folders
  (`TerraformRootScan`; when git can't list it, a repository's top folder
  — `KubeCheckoutScan.isRepositoryRoot`, a `.git` there, never `~` or `/`
  — is walked instead, breadth first, 8 deep, 20,000 entries, hidden
  folders, links, `.terraform`, `.terragrunt-cache` and Kubernetes'
  skipped folders passed over, names only; any other folder isn't);
  each folder's `.tf` files (120 names, 256 KB each) into
  `TerraformConfigFacts` (pure, over `TerraformBlocks`, which now keeps an
  attribute's literal value and scans a block's body for nested ones):
  the backend or `cloud` block through an allow-list of keys
  (`backendKeys` — never `Secrets.isSecret`, whose `KEY` would hide S3's
  `key`; an `address` kept without its userinfo, query and fragment,
  `kept`, from the HCL and the init record alike, so no reason, chip or
  tooltip can show a token), `required_version` and `required_providers`, providers' literal
  `profile`, `role_arn`, `project`, `subscription_id`, the types declared,
  provisioners, `terraform_remote_state`, module sources, the account ID
  of any ARN. `TerraformRootGuess` (pure) calls a folder a root (a
  backend, else nothing calling it), a module (called — a local `source`
  or `modules.json`'s `Dir` — or under `modules/`), an example or test, a
  Terragrunt unit or its configuration; `callers` follows calls through
  modules (`modules/acme-net: 2 roots`), `touched` maps the diff's files
  to the roots they change — a file to the nearest root above it
  (`nearestRoot`: `envs/prod/templates/user_data.sh` is `envs/prod`'s). Each root's `TerraformRootFacts`: the
  workspace `.terraform/environment` selects, the init record
  (`TerraformInitRecord`: `.terraform/terraform.tfstate` through the same
  allow-list — it holds `-backend-config` passwords in clear), installed
  modules, the lock file's providers, a local backend's workspaces and
  whether this one's state file is here, the version pins from the root
  up to the checkout (`.terraform-version`, `.tool-versions`, `mise.toml`;
  bounded, stopping at `/`). The main worktree — the default branch's
  checkout, from the window's `WorktreeModel` list (`TerraformWorktree.comparedWith`:
  `isMain` only, none on main itself or while the list is another
  repository's), never a second `git worktree list` — is read for the same
  root (every other worktree is someone's work in progress: "feat/x has no
  lock file" said nothing about this checkout, and a dozen named on every
  card buried what mattered), its
  backend and workspace only (`TerraformRootFacts.readIdentity`: the init
  record, else the backend block; kept by the files' size and mtime): one with the same
  `TerraformStateIdentity` is "the same state as main: an apply here changes
  what it deploys"; a local root whose state is
  missing here but there says "no state in this worktree: the state is in
  `main`'s checkout" (3.7). Nothing is written but `TerraformRootStore`'s
  production identities, in Overterm's folder. A file event redoes the
  read only when it can change what the panel says
  (`TerraformPanelModel.isRelevant`: a Terraform file anywhere, a version
  file, a listed folder or a file of one, `.terraform/`'s `environment`,
  `terraform.tfstate` and `modules/`; another folder, as the diff's
  watcher says folders, only when a listing of its names finds a
  Terraform file — a new root) — never a `.swift` edit,
  `node_modules` or a build's output; a Terraform file also forgets
  whether the checkout has roots (`TerraformCheckouts.forget`).
  - **The identity** (`TerraformStateIdentity`, pure, 4.11): the backend in
    effect (the init record's, else the HCL's, else `local`), its location
    keys and the workspace as each backend folds it in — a local `path`
    for `default` only, others under `terraform.tfstate.d/<ws>`; S3's
    `env:/<ws>/<key>`; GCS's `<prefix>/<ws>.tfstate`; azurerm's
    `<key>env:<ws>`; an `http` address's host and path (never its
    credentials or query); `cloud`/`remote`'s organisation and workspace.
    `pg` has none (its location is a secret). `summary` is the chip's
    `s3 · acme-tfstate/prod/network.tfstate · eu-west-1`;
    `changedSinceInit` says when the HCL and the record disagree.
  - **The class** (`TerraformClassifier`, pure, 5.1): production when any
    signal matches `terraform.productionPattern` (empty: Kubernetes'
    pattern with a digit run, `prod1`, `prd01`, `production2`) — the
    workspace, the root's path (a Terragrunt tree's top `live` is
    structure), the backend's keys, the auto-loaded var files, the
    var files and backend-config files the run names on its command line
    (`TerraformCommandLine.varFiles`/`backendConfigFiles`; a
    `-backend-config=key=value` is never kept), the process's or shell's
    `AWS_PROFILE` (the name, never `~/.aws`), a provider's literal profile,
    role, project or subscription, a backend's namespace or hostname, a
    Kubernetes backend's or provider's literal `config_context` as
    Kubernetes classes it (`isProductionContext`: `kubernetes.contexts`'
    class, else `KubeClassifier`'s names) — or an account in
    `terraform.productionAccounts`; or when its identity was production
    once (`TerraformRootStore`, sticky across worktrees and folder names).
    What is kept is every production verdict's identity — each workspace
    of a card, the pane header's, Tab Info's — when the root or its state
    says so (`TerraformRootCard.identityToRemember`): production by
    `AWS_PROFILE` alone follows whoever exported it, so it is shown (the
    panel's note) and never kept. Kept identities are never evicted. Then a class set by hand (`terraform.roots`,
    `TerraformRootSettings`), which only raises; then local by the strict
    rule (a local backend inside the checkout, no provisioner,
    `local_command`, `external` or `http`, no other state read, only
    null/random/local/time/tls/builtin providers, pinned by a lock file);
    else remote. The branch is never a signal — the chip shows it,
    `branch @ commit` from the diff's (`branchLabel`). `terraform.roots`,
    `productionPattern`, `productionAccounts`, `terraform.path` and
    `terraform.enabled` (off, the pane header goes) are held when edited
    outside the page (`heldWhenEditedOutside`).
    `TerraformClassSettings.current` is the snapshot the readers get.
  - **The binary and the pill** (4.2): `TerraformCLI.binary(forRoot:)` —
    guarded, `OVERTERM_TERRAFORM`'s; else `terraform.path`, else `mise which
    terraform` in the root where a version file asks, else the search —
    and `version -json` (`TerraformCommands.version`, the stripped
    environment, `CHECKPOINT_DISABLE`), once per binary (per root where a
    version file lets a shim choose); the only terraform 1b runs, and only
    while the panel shows. `TerraformVersion`/`TerraformVersionPins` (pure)
    turn the pill amber: "1.17.1 ≠ required ~> 1.9".
  - **The view** (`TerraformPanelView`): roots by top folder, each a chip
    — the class band and pill, workspace, backend, version, "changed",
    "needs init", "the backend changed since init", the shell's inherited
    `TF_WORKSPACE`/`TF_DATA_DIR` (`TerraformInheritedEnvironment`) —, a
    picked one's reason, its workspaces' classes, the modules it calls,
    Terminal in This Root and Validate; modules with their callers,
    Terragrunt's folders labelled, examples folded. ⌃⌘E is the palette on
    `PaletteItem.Group.terraform`: the roots (↩ in the panel, ⌥↩ a
    terminal), then other checkouts read (`TerraformCheckouts`); opened
    before the read lands, it is restocked when the roots do. The plan in
    the slot adds its addresses (TF-G3, `terraformPlanAddressItems`): a
    row each of the plan's rows whatever the filter shows
    (`switcherRows`, at most 2,000, a data source row only when it names
    one), address and words escaped as the summary escapes them
    (`TerraformPlanText.escaped`); ↩ shows the plan and selects the row
    (`select(row:)` — the filter and chips cleared only when they hide
    it), which scrolls the list to it.
  - **Terminal in this root** (4.9): a shell tab at the root with no
    `TF_WORKSPACE` — the root's `.terraform/environment` selects —, its
    panes' `terraformRoot` making it `TabKind.terraform` and its header say
    `⛰ envs/prod`. Not saved with the session: nothing is pinned.
  - **Terminal in This Unit** (TF-G7): a Terragrunt unit's row (and its
    right-click menu) opens the same shell tab in the unit's folder —
    `TerraformRootFolder.unitFolder(in:)`, nil for Terragrunt's own
    configuration —, its header `⛰ live/acme-dev/net`. Only the first
    step: Overterm runs no terragrunt; a unit's class and plan, units as
    roots, are stage 3 (5.11).
  - **By keyboard** (TF-U1, analysis 7). While the sidebar has the
    keyboard on this panel, `sidebarKey` hands a press to
    `TerraformPanelKey` (pure; shift kept, so ⇧T is Test and `t`
    Terminal) before the other panels' keys: ↑↓ (k j) move
    `TerraformPanelModel.keyPath`, ↩ opens or closes that card, and `p` `v`
    `i` `t` `w` `s` `d` ⇧T run the card's own verbs through
    `TerraformPanelActions` (`TerminalWindowController+TerraformKeys`);
    what runs in the root waits for New Task's init as its buttons do, and
    `i` is refused where the card's Init is. `a` asks about the root's last
    plan or init that failed or met a lock, else beeps; `?` and Help ▸
    Keys Here show the keys. A click on a card puts the keyboard there.
    ⌘K has every root's Plan, Init, State, Check Drift, Test and Validate.
- **The pane header** (3.2). `TerraformPaneMonitor` (one for the app)
  looks every 2 s at the panes where a command runs (the ledger's
  `running`) or an agent works — never one at its prompt, never a tab
  without a checkout, and only a checkout with roots: settled once, when
  something first runs there, by the panel's listing
  (`TerraformCheckouts.settle`, one bounded `ls-files`; not a repository:
  none) — by one
  `proc_listchildpids` walk from the pane's `login` and a name a pid
  (`TerraformProcesses`); argv, folder and the environment's
  `TF_WORKSPACE`, `TF_DATA_DIR` and `AWS_PROFILE` are read only for a
  `terraform`, `tofu` or `terragrunt` (or a script of that name a shell
  runs), and the root's files only then (kept 10 s). Its folder is the cwd —
  terraform changes to `-chdir`'s itself —, else cwd and `-chdir`.
  `TerraformCommandLine` (pure) reads an operation from argv or a title
  (`state rm`, `run --all apply`, `isWrite`), and `make`, `just`, `task`,
  `atlantis`, `./deploy*.sh` in a folder of `.tf` files as "probably".
  `TerraformPaneWarning` (pure) is the label — `⛰ envs/prod · workspace
  default · s3 · … · AWS_PROFILE … · apply` — white on red on production,
  amber when the process's own `TF_WORKSPACE` or `TF_DATA_DIR` decides; a
  notice, not a guard (`TerraformRunWarningLabel`). Tab Info lists each
  terraform (`TerraformInfoRow`): operation, root, workspace, running
  for, provider plugins, the root's `.terraform` size (`DiskUsage`, a
  minute's cache).
- **Guarding agents** (stage 1c, analysis 3.3–3.5, 5.6, 5.10, D-8).
  - **The ask** (`TerraformPrompt`, pure): a pane's last 40 lines read for
    an agent's permission prompt — Claude Code's question with its command
    block above it (under its "Bash command" header), Codex's with the
    command between it and the choices (from its `$ ` line); the choices
    the newest thing on screen, a hint line at most under them, so an
    answered one scrolled up is no ask — whose command block holds a
    write (`TerraformCommandLine.all`, every command of the line:
    `apply`, `destroy`, `import`, `taint`, `untaint`, `force-unlock`,
    `state rm|mv|push`, `workspace delete`, `refresh`, `test`, `init
    -migrate-state|-force-copy`, Terragrunt's `run --all apply`, or
    `-auto-approve`), or Terraform's own `Enter a value:` under one of its
    confirmations ("Do you want to perform these actions in workspace
    "acme-prod"?", "Do you really want to destroy all resources?"…). A
    block's lines are joined — a long command wraps inside the box, more
    so in a narrow split — one line, then two, …, the reading whose
    operation is one Terraform has winning when a word was cut; nothing
    above the block is read (`commandBlocks`), so a `terraform apply` said
    earlier in the chat is no ask for an `ls`. The command is kept masked
    (`masked`: every `-var` value, `Secrets.maskArguments`, the text
    rules): the Inbox's card, the header's tooltip and their accessibility
    text show no value. `TerraformPaneMonitor` reads the screens of the
    panes it already walks (something running, or an agent, in a checkout
    with roots) — **only on a signal** (`readsScreen`: the tab waits on
    the agent, which Claude Code's OSC 777 notification sets; a terraform
    runs in its tree; an ask stands there; or `PaneBlocks.outputMark`
    moved — a scroll, a title, a bell, a notification, a command's end,
    never an agent's progress), so an idle agent's pane costs the walk
    alone — and publishes `asks` by pane: the root from where the agent
    works, a `cd` on the line and `-chdir` (`TerraformPrompt.folder`), or
    the terraform found there, classed as the header classes it
    (`TerraformAsk`, its `TerraformPaneWarning`). A folder with no
    configuration — an agent's Bash keeps its `cd` from earlier calls, so
    a bare `terraform apply` from the checkout's top may run in
    `envs/prod` — in a checkout with production roots is said as
    production: "root unknown — this checkout has production roots
    (envs/prod)" (`unsettled`). The window (`+TerraformAgents`) puts each
    tab's first pane's ask on `Tab.terraformAsk` and marks it waiting with
    what it asks (`TabActivity.terraformAsked`) — looked at or not; an
    agent's ask notifies; the mark goes with the ask (`terraformAnswered`)
    unless something else marked the tab since. The pane header shows the
    ask before its warning (`pane.terraformAsk`). **Nothing answers it**:
    the Inbox's card (`InboxModel.Entry.terraform`) has Open Tab only — no
    choices are read from a screen with a Terraform ask, so Return has
    nothing to press — and `answer` refuses a tab at an ask; Ask Agent and
    Ask Why neither offer such a tab as a target nor type into it
    (`terraformAsking`: the mark, or any pane's screen read again;
    `type(_:intoAgent:)`).
  - **The launch** (`TerraformAgentGuard`, pure, and `TerraformAgentGuards`,
    what is known): every agent Overterm types into a pane — New Task's
    (its worktree's roots read first, `decide`), an agent tab's, a
    resumed or restored one's (`agentCommand`) — gets, with
    `terraform.agentWriteGuard` on (default; held when edited outside the
    page) and its checkout not known to have no production root, Claude
    Code's `--disallowedTools '<rules>'` last on its line (the flag takes
    every word after it), for `terraform`, `tofu`, `terragrunt` × `apply`,
    `destroy`, `import`, `taint`, `untaint`, `force-unlock`, `state`,
    `workspace delete`, `refresh`, `test`, `apply-all`, `destroy-all` in
    three forms — `Bash(terraform apply:*)` (the documented prefix),
    `Bash(*terraform * apply*)` (after flags: `-chdir=…`, `run --all`),
    `Bash(* terraform apply*)` (after an assignment: `TF_WORKSPACE=prod
    terraform apply`) — and `-auto-approve`, `-migrate-state`,
    `-force-copy` anywhere. **It fails closed**: production is kept until
    the checkout's Terraform files change (`forget`); "none" only from an
    uncapped listing (`record(complete:)`), and only while the classes'
    settings and the remembered production identities are the ones it
    was read under — a root raised by hand, a pattern changed or an
    identity the header remembered make it unknown again; unknown — never
    read, capped, not listable (a folder outside a repository) — is
    guarded. Each launch starts a read again off the main thread (one
    `git ls-files`, `decide`, once at a time a checkout), so a production
    root merged into a worktree the panel never shows reaches the next
    launch; no walk or file read on the main thread. opencode and Gemini
    CLI are guarded their own way (Agents, Terraform's guard). Codex and
    pi have no per-command deny: `.notGuarded`, a "terraform writes not guarded"
    chip on its pane's header for as long as it runs
    (`TerminalView.terraformAgentGuard`). Nothing is written to the
    agent's settings, no shim on PATH (D-8). **The rules are unverified
    against Claude Code itself**: running an agent reaches its model
    provider, so the spike 3.4 asks for was not run. What was checked,
    statically, in Claude Code 2.1.322: its `--disallowedTools` splitter
    keeps commas and spaces inside a rule's parentheses (the one quoted
    word arrives as every rule — `testTheFlagSplitsIntoTheRules` models
    it), and its rule linter takes a `*` anywhere in a `Bash` rule. That
    each rule matches at run time, per command of a compound line, and
    holds under `--dangerously-skip-permissions` is its documentation's
    word; `TerraformAgentGuard.denies` is the tests' model of that, not
    Claude Code. The setting's help says so.
  - **The tools** (`TerraformMCP`, `terraform.agentAccess`, on; held): on
    the bridge beside Kubernetes' (`BrowserMCP`, both halves: `offered`
    and the `tf_` prefix's dispatch), the calling pane's checkout only
    (`paneCheckout`, the pane's tab's — its agent's folder read again
    first, and waited for, while its window is off screen:
    `TerminalWindowController.paneCheckout`; no pane, no tool). `tf_roots` (the panel's read: class
    and why, workspace, backend, modules), `tf_fmt_check` (`fmt -check
    -diff`), `tf_validate` (only where the root's lock file is committed
    and unchanged and every module is installed — else "needs init: ask
    the person"; never init), `tf_plan_summary(path, root?)`: a plan the
    agent saved, its path resolved with `realpath` inside the checkout —
    no `..`, absolute path or link out (`TerraformMCPPath`) — opened
    `O_NOFOLLOW`, the descriptor's own path (`F_GETPATH`) inside the
    checkout too — a folder on the way swapped for a link after the check
    shows there —, checked (a regular file, ≤ 64 MB, a zip) and handed to
    `show -json -no-color /dev/fd/3` as fd 3 (`ProcessGroup.spawn`'s
    `descriptors`, `TerraformRun.short`'s `file`), so the path is never
    terraform's to open; the root is resolved again before and after the
    run, its answer dropped if it moved. `show -json` starts the root's
    providers for their schemas, so it runs only where validate would
    (`providersRefusal`: the lock file committed and unchanged from HEAD,
    no provider missing from it, every module installed) — never a binary
    an agent put in `.terraform/providers` with a lock file to match. The
    bridge serves whenever any agent tool is on, Terraform's alone
    included (`BrowserBridge.wanted(in:)`). Every tool runs in `TerraformEnvironment
    .Purpose.agentRead` (no credential, a scratch HOME): they run outside
    the agent's sandbox. No `tf_apply`, `tf_destroy`, `tf_state_*`.
  - **The plan, masked at decode** (`TerraformPlan`, pure): an allow-list
    — per resource change its address, previous address, mode, type,
    name, index, provider, actions, reason, `replace_paths`, the import's
    ID, and `before`/`after` as `TerraformValue`s walked against the
    `*_sensitive` mirrors (`.sensitive`) and `after_unknown` (`.unknown`),
    then `TerraformSecretNames` (narrower than `Secrets.isSecret`:
    `key_name`, `kms_key_id`, `public_key` stay readable) — what an agent
    reads (`tf_plan_summary`) decodes with `TerraformSecretNames.forAgents`,
    which adds `Secrets.isSecret` (`private_key_id`, `session_key`) —, every string
    through `Secrets`' rules; the changed attribute paths compared raw and
    kept as paths only; outputs' values only when neither mirror marks
    them; variables by name; from `configuration` only `references` (the
    cause chain's first links); `prior_state`'s version; actions masked by
    `config_sensitive`; checks by status. Everything else is dropped as
    it is read; a top-level key it doesn't know makes it "partly
    understood", an unknown major refuses. `TerraformPlanText.summary`:
    the bar and the CLI's sentence, destroys, replaces and forgets first
    with their reason and what forces them (`triggers_replace ←
    var.acme_name`), creates and updates folded ×N with their changed
    paths, moves, imports, drift, outputs, variables — strings cut at
    200 characters, non-printables escaped.
  - **Ask Why** on a failed validate: the editor bar's button
    (`TerraformEditorHost`) hands `TerraformAgentBrief` — the root, its
    workspace, backend and class, `terraform version`, the lock file's
    providers and versions (`TerraformLockFile.versions`), each diagnostic's summary, detail,
    range and code, scrubbed and bounded — to the checkout's agents first
    (the Ask Agent sheet).
  - **Scrollback** (5.6 rules 6, 7): a pane whose shell ran `terraform
    output|show|console|state show|state pull` (`PaneBlocks
    .printedTerraformSecrets`), where such a terraform ran under it or
    Terraform asked for a value (`TerminalView.terraformSensitive`) is
    saved at quit without its text (`scrollbackPanes`, what the save
    writes), and ⌘L over it is scrubbed as a pinned tab's is
    (`askSelection`); the `terraformAgents` scenario runs a stand-in
    `terraform output` printing the sentinel and checks both.
- **Init's noise** (4.12 step 6): `DiffModel.isNoise` drops FSEvents'
  folders under `.terraform/` but its own (`environment`,
  `terraform.tfstate`) and `modules/`, and `.terragrunt-cache/`: `init`'s
  ~50 MB of providers never recount the changes pane (`refreshCount`, for
  the scenario).

- **HCL in the editor** (stage 1a, analysis 4.14; Editor above for what
  it builds on). Colours are tree-sitter-hcl at Helix 25.07.1's pin with
  Helix's `hcl/` queries (`EditorLanguage("hcl")`: `.tf`, `.tfvars`,
  `.tofu`, `.hcl`, `.nomad`, `.terraform.lock.hcl`, `terragrunt.hcl`,
  `root.hcl`; `x.tftest.hcl` by its last extension, `*.tf.json` stays
  JSON); its `comment` injection has no grammar here and is skipped.
  terraform-ls is a `LanguageServers.Spec` when found (on the PATH's
  places or Zed's download), rooted at the checkout's top — one server a
  worktree —, its validate on save off (`initializationOptions`), started
  with no credential and none of `TF_CLI_ARGS*`, `TF_LOG*`,
  `TF_REATTACH_PROVIDERS`, `TF_WORKSPACE`, `TF_DATA_DIR` in its
  environment (`TerraformEnvironment.languageServerRemoved`, in the
  patterns `environmentRemoved` takes: `X*`, `*X`, `*X*`, in any case), a
  scratch HOME and CLI config — made before it is spawned
  (`LanguageServers.prepareLaunch`) —, `CHECKPOINT_DISABLE=1`, and
  `terraform.path` the terraform Overterm runs, as far as it is known
  without waiting (`TerraformCLI.knownBinary`; `warm` asks the login
  shell when a Terraform file opens — `launchOptions`).
  - **Runs** (`TerraformRun.short`): a `ProcessGroup` child, cwd the
    folder (never `-chdir`), stdin from a pipe written off the thread
    (`F_SETNOSIGPIPE`), output bounded (1 MB, stderr 64 KB), 30 s then
    SIGTERM and SIGKILL to the group, on a GCD thread. Every live group is
    in `TerraformRun.live`: quitting (`endRun`) sends each SIGINT
    (`stopAll`) — a run that writes or takes a lock (`interruptible`
    false: New Task's init, the lock probe, force-unlock) given up to 3 s
    to end first, and never interrupted by a cancelled task —, and a group
    is swept with SIGKILL once terraform has exited, so no provider plugin
    validate started is left. A read is interrupted when its task is
    cancelled. It starts only
    a line `TerraformCommands` builds — `fmt -no-color -`, `fmt -check
    -list=true [-recursive] -no-color`, `validate -json -no-color` —, which
    refuses anything else before spawning (`refusal`: a writing or
    secret-printing subcommand, `-auto-approve`, `-lock=false`,
    `-refresh=false`, `-upgrade`, `-var`, `-chdir`…), so the editor can
    never run `init` or `apply`. The binary is `TerraformCLI.binary()`:
    guarded, `OVERTERM_TERRAFORM`'s with a scenario's recording wrapper in
    front (`scenarioWrapper`) or none; else the login shell's PATH, then
    Homebrew's places (per root, `terraform.path` and `mise which` first:
    stage 1b). The environment is `TerraformEnvironment.build`
    (pure): `terraformBaseEnvironment()` without credentials or the names
    above, HOME and `TF_CLI_CONFIG_FILE` the scratch folder's (no
    `~/.aws`, no `credentials.tfrc.json` for the providers validate
    starts, nothing downloaded), `CHECKPOINT_DISABLE`, `TF_INPUT=0`,
    `TF_IN_AUTOMATION`, `TF_DATA_DIR` the root's own `.terraform`.
  - **Validate** (`TerraformFolder`, one per module folder, the app's
    `TerraformEditorModel`): on the bar's button or the editor's menu's
    Validate Terraform (`terraform.validate`, bindable, no default key), and after a save
    where terraform-ls isn't running. Its JSON is decoded through an
    allow-list (`TerraformValidation`, pure: severity, summary, detail,
    range, the snippet's code — never its `values`; every string through
    `scrub`; a `format_version` major other than 1 refused). Diagnostics
    land on their lines (`TerraformValidation.range`: line and column in
    characters, as HCL counts them, to UTF-16, clamped) as the buffer's
    `terraformDiagnostics`, beside the server's and Kubernetes'; an edit
    drops them, and a result is laid only over a buffer unedited since
    that validate started and saved (`TerraformFolder.describes`, by the
    buffers' versions then). Validate on a buffer with edits saves it and
    validates once the save has written it (`terraformValidatesOnSave`:
    format on save writes later than `save` returns). "Needs init" is a diagnostic (`Missing required provider`,
    `Module not installed`…, analysis 4.12), said once on the bar; a save
    doesn't validate that folder again until asked. Nothing ever runs
    `init`, and validate writes nothing in the checkout (the scenario
    compares it byte for byte).
  - **Format**: ⇧⌥F or the bar's Format runs `terraform fmt -` over the
    buffer and applies what comes back as one edit (`replaceText`: one
    undo); a file that doesn't parse is left as it was, the bar saying
    the line. On save (`terraform.formatOnSave`, Settings ▸ Terraform, on)
    only where the checkout already passes `fmt -check` — asked once a
    run, when its first Terraform file opens, and again on a manual
    Format or Validate —, so a team that doesn't format isn't
    reformatted; a Terraform file never gets the language server's format
    on save. Where `fmt -check` looks is the folder's `formatScope`, found
    once when the folder is: its git top, recursively, when that passes
    `LSPWatchedFiles.watchable` (not `/`, a volume's top, the home folder
    or above — a dotfiles repository at `~`); else the file's own folder
    alone, never below it.
  - **Without terraform-ls**: F12 on `var.x`, `local.x`, `module.y`,
    `data.t.n`, `t.n` (in a `.tfvars`, an assignment's name) by
    `TerraformConfigIndex` over the folder's `.tf` and `.tofu` files (open
    buffers as they are on screen; `load` reads the rest off the main
    thread, 500 names, 2 MB a file, 8 MB in all), and ⇧⌘O and the breadcrumb
    from the file's own definitions. Both read `TerraformBlocks` (pure): a
    scan of top-level blocks — type, labels, range, a `locals` block's
    names — that steps over strings, `${…}` templates (their own strings
    and braces), heredocs and comments, bounded, never throwing.
  - **The bar** (`TerraformEditorBar`, under the text where a `.sql`
    file's console goes): the folder as the checkout names it, Validate,
    Format, the last validate's state, and whether save formats here.
  - **Docs** (TF-N7; `TerraformSchemaDoc`/`TerraformProviderSchemas`,
    pure, in Core; `TerraformSchemaDocs`, `TerraformDocsPopover`,
    `TerraformSchemaDocView`): the bar's Docs shows the argument reference
    of the `resource` or `data` block the caret is in
    (`TerraformSchemaDocs.target`, by `TerraformBlocks`), from the
    provider's own schema: `providers schema -json` in the file's root (a
    module's first caller), only on the press, only where
    `TerraformMCP.providersRefusal` lets the providers start (a committed,
    unchanged lock file, everything installed — never an init), in
    validate's environment (no credential). Decoded by allow-list — names,
    HCL type spellings, required/optional/computed/sensitive/deprecated,
    descriptions cut at 600 characters, nested blocks five deep — and kept
    in memory only: 3 roots, 48 MB, least recently used first, read again
    when the lock file changes, a failure kept a minute. The registry's page
    (registry.terraform.io only, at the lock file's version) is a link the
    person opens where links open (`openLink`: the system browser by
    default, the browser column when Settings says so); nothing is fetched
    for it. A read is shared only by presses on the same lock file;
    failures are kept 16 at most, and a schema larger than 48 MB answers
    its press without being kept. The plan
    rows have no Docs yet.

- **The editor's part** (stage 0, Editor above): language servers hear of
  files changed outside the editor (`DirectoryWatcher(fileEvents:)`,
  `LSPGlob`), `Spec.initializationOptions`, `environmentAdded`/`Removed`,
  `ServerDiscovery.zedTerraformLS`; and every pane's MCP token its own
  (Browser above).
- **The plan** (stage 1d, analysis 2.2, 3.1, 4.3–4.10, 4.13, 5.5, 5.6,
  6.3). Overterm's own process, never a terminal: `TerraformPlanRun` (one
  run of a root, a plan or an init, in memory) checks first — never an
  HCP root (`cloud {}`, `remote`: `TerraformProcessCheck.refused(_:backendType:)`,
  "HCP runs remotely", D-20), **the root read and classed again**
  (`changedSinceCard`: a workspace selected since the card, a backend
  edited, a class now production where the card's wasn't — refused, and
  an agent's run on production always), the
  backend unchanged since init, and **the workspace it will use exists**
  (`TerraformWorkspaceCheck`, pure: a local backend's
  `terraform.tfstate.d`, else the backend's `workspace list`, cached in
  the registry by identity; a missing one — by `.terraform/environment`
  too — is refused before anything runs, since `plan` would create it) —
  then takes its state's turn in `TerraformRunRegistry` (the app's: one
  run per state identity, a second waiting and saying for whom; the runs
  of the session; `stateWrites`, a terraform write a pane ran — the
  ledger's finished command, or a write the pane monitor saw end
  (`TerraformPaneMonitor.finishedWrites`, `noteWritesEnded`) — which makes
  every plan of that state made before it stale at once, "applied from
  `acme-live` at 14:52: plan again"; production's first plan and an
  agent's first `tf_plan` per root, asked — the agent's again whenever its
  code runs or reaches something the approved one didn't,
  `TerraformPlanGate.agentAsks`; a run stopped while it waits leaves the
  queue at once, `cancelWaiting`). The line is
  `TerraformCommands.plan` (`-input=false -json -detailed-exitcode
  -lock=true -lock-timeout=10s|0s|5m -out=<run folder>/plan
  [-var-file=…]`: var files only inside the root, the out file only in a
  run folder — `isPlan` checks a line against it, `refusal` refuses any
  other; init is `init -input=false -json -lockfile=readonly`, the
  workspace chip's `workspace list` and `workspace select <name>`, never
  `-or-create`), in `TerraformEnvironment.Purpose.run` (the user's
  environment, credentials passed through unread, `TF_CLI_ARGS*`,
  `TF_LOG*`, `TF_REATTACH_PROVIDERS` out, `TF_WORKSPACE` the checked
  name). `TerraformStreamRun` spawns it into a group of its own through
  `/bin/sh -c 'umask 077; exec "$0" "$@"'`, reads its `-json` stream line
  by line on its GCD thread (`TerraformUIMessage`, pure: an unknown `ui`
  major refused, a non-JSON line raw, a diagnostic by the allow-list)
  and hands it to the main queue in 120 ms batches; the exit code decides
  (0, 2, else failed — a file written on exit 1 is dropped; a plan past
  64 MB is `tooLarge`, said with the stream's `change_summary`). The plan
  file is written in `TerraformRunFolder` (`$TMPDIR/ot-tf-<uid>-<pid>/<run>`,
  0700, owner and mode checked, never a link; swept at launch of dead
  processes' folders only, `sweepable`), then opened, hashed and
  unlinked: `TerraformPlanFile` holds it by its descriptor for `show
  -json /dev/fd/3` (and stage 2a's apply), `TerraformPlanZip` (pure: a
  zip's central directory over `pread`, stored or deflated) reads only
  the prior state's lineage and serial and the lock file's SHA-256. The
  JSON is decoded off the main thread through `TerraformPlan`'s
  allow-list, and **a value Terraform marks sensitive anywhere is masked
  everywhere it appears** (`sensitiveValues`: a sensitive variable's
  value copied into an unmarked attribute — `terraform_data`'s `output` —
  is still that value; `TerraformSensitiveValues`, pure: a leaf equal to
  one masked whole, numbers and short strings too, a longer one hunted
  inside strings by a rolling hash per length — one pass whatever their
  number — and redacted before `scrub`); `TerraformPlanRecord` keeps the masked model, the
  descriptor, the binary and the run's whole environment, in memory
  only. The slot: `RightPane.Mode.terraformPlan` (`terraformPlanOpened`),
  `TerraformPlanPaneModel` (the run shown; the filter and chips; the rows
  and their chains kept, built again only when the plan, filter, chips or
  sources change; the selection and the list's keys — ↑↓, ↩, `o`, `a`,
  `/`, `G`, ⌫, ⌘C — through `TerraformPlanKeyView`, which takes the keyboard
  when a row is pressed; the diff's added lines, `addedLines`, joined to
  the run's `changedLines` — `TerraformChangedLines`, `git diff -U0 <merge
  base> -- <root>` read when the plan is asked, committed lines too —; the
  root's files read once a plan lands) + `TerraformPlanPaneView` — rows
  that observe nothing, Equatable — the header (root, branch @ commit,
  age, the profile's and region's names, the counts bar with the CLI's
  sentence on hover; stale, "creates everything: no state found", partly
  understood, the risk list, the var files and `TF_VAR_` names), then
  `TerraformPlanRows` (pure: drift, replace/delete/forget, actions,
  creates and updates folded ×N, moves, imports, data sources; TF-G9:
  the `/` filter reads `type:` `module:` `provider:` words — `Query`, each
  a substring of that field, `module:root` the root module's, the rest
  the address as before —, the chips are the four actions and drift,
  moved, imported, any ticked one showing its rows; `groups` lays the
  rows by section — one headless group, the list as it was — or under a
  header a module or resource type, each group's rows built from its own
  changes so ×N folds inside it; `G` or the bar's Group menu picks, the
  pane keeps `rows` flat in the groups' order for the keys, and the list
  stays a `LazyVStack` of Equatable rows — `ResourceTable` waits on
  `terraformPerf`), each
  risky row's `TerraformCauseChain` (pure: `replace_paths` →
  `references` → the var file line that sets it last, or its default, or
  the local's line — "changed in this branch" from the diff), a row's
  `TerraformAttributeDiff` (pure: ••••••, "known after apply", forcing
  attributes, unchanged counted, a long string — JSON pretty-printed first
  — by `LineDiff`), its outputs (TF-G10, `TerraformPlanText.outputLines`,
  pure: an output's `before` decoded through the same mirrors and masks
  as its `after` — and masked again with it for agents —, the changed
  ones first as `before → after`, a created one from `(none)`, a deleted
  one to `(removed)`, a sensitive one only "sensitive · update"; the
  unchanged ones folded under "N unchanged"); while running its progress and log — every line kept (2,000, the ones let go counted and said, `TerraformRunLog`), in a `LogTextView` with a filter (`TerraformLogView`, the apply's and the test's too; TF-U8); on
  failure the diagnostics, a held lock (`TerraformLockInfo`, pure, from
  Terraform's own words only — never `.lock.info` —, "no Terraform runs
  on this Mac" when the holder is this Mac's) with Wait for It (5 min),
  missing variables with the root's var files offered (read with the
  run, off the main thread, `offeredVarFiles`; remembered in
  `TerraformRootStore` per checkout and root). Before a person's plan
  `TerminalWindowController+TerraformPlan` asks where `TerraformPlanGate`
  says (pure: production's first plan this session, a branch with a
  commit not the person's — every author since the merge base, an
  unknown one counted as not theirs —, `TerraformRunRisks` new against the base branch — command and
  fetch data sources, provisioners, remote states, actions, providers
  added to the lock file, module sources —, read by `git show`); never
  an automatic plan. Init shows `TerraformInitPlan`'s fetch list first
  (pure: providers not in the lock file, modules not at an exact
  registry version, branch refs, plain HTTP) and offers the plugin cache
  once two worktrees of the repository have roots (`TerraformRootStore`
  keeps the answer; `AppEnvironment.terraformCacheDirectory`, inits one at
  a time per cache). `TerraformProcessCheck` (pure) is 5.3's table: what
  starts on which class, the never-built verbs. Copy Summary
  (`TerraformPlanText.copySummary`) and Ask Why
  (`TerraformAgentBrief.run`: diagnostics, the lock's holder, the log's
  last lines) read the masked model only. Agents: `tf_plan` (never
  production; asked once per root and session; `-lock-timeout=0s`, no
  flag; returns a run ID — `TerraformMCP.startPlan` reaches the pane's
  window), `tf_run_status`, `tf_plan_summary` without a path (Overterm's
  last plan), `tf_plan_resource` and `tf_why`, all through
  `TerraformPlan.forAgents()` (`Secrets.isSecret`'s names masked too),
  every risky row with its cause chain (`TerraformCauseChain.texts`); the
  question names the profile the plan uses. Scenarios `terraformPlan`
  and `terraformPerf` (Section 10's 2,000 resources: decoded and masked
  under 0.5 s, rows shown and filtered under 150 ms). Deferred, in the
  analysis' stage notes: a hunk in the changes pane lighting its plan
  rows and back, "Open block" through `modules.json`, the rows as a
  `ResourceTable`.
- **Two plans side by side** (TF-N1: `TerraformPlanDiff` (pure),
  `TerraformRunRegistry.comparable`, `TerraformPlanPaneModel.compare`). A
  finished plan's header has Compare with… while this session holds
  another finished plan of the same root (its path in the checkout) and
  workspace — drift with drift — in any worktree, newest first. Chosen,
  the rows give way to the diff, by address: changes that appeared or
  went (a no-op counts as absent), an action that changed (riskier first:
  replace, delete or forget where the older plan had none), planned
  values that changed leaf by leaf (40 a row; the changing paths when no
  value says it), outputs; made off the main thread from the two masked
  models, memory only. Two sensitive values are never compared nor shown
  — listed as "sensitive in both, not compared" —, a value sensitive on
  one side only is `(sensitive)`, unknown in both says nothing. Copy puts
  its text on the pasteboard; Stop Comparing gives the rows back; showing
  another plan stops it. Agents: `tf_plan_diff` — this checkout's last
  plan of the root against its previous one (what the last edit did), or
  against another worktree's last (`worktree`, its folder's name) —
  through `forAgents()`. A full run menu over the slot (TF-U9) is not this.
- **Runs** (TF-N3 and TF-U9 as one: `TerraformRunRow`/`TerraformRunsLog`,
  `TerraformRunsMenuBar`, `TerraformRunsView`; analysis 6.4 step 4, "a
  runs row in memory"). Atop the slot, whatever it shows, a Runs menu:
  this session's runs newest first, each opening in the slot, and All
  Runs (also ⌘K's Terraform Runs) shows them as a list in the slot — a
  row a run: time, what (plan, destroy plan, drift check, init, test,
  apply, force-unlock, terraform in a pane), root and workspace, the
  worktree, who started it (you, or the agent), counts, how it ended. ↩
  or a double press opens a plan, drift check, init, apply or test the
  session still holds (`TerraformPlanPaneModel.open`). Made each time from
  what is already held — the registry's runs and applies, the test
  results — plus two logs kept for it, memory only: every pane write seen
  (`TerraformRunRegistry.writeLog`, beside `stateWrites`' latest per
  state) and every unlock that ended with a word (`TerraformUnlockModel.log`).
- **Used by** (TF-N4: `TerraformUsedBy` (pure), `TerraformPlanPaneModel.usedBy`).
  A risky row's detail (replace, delete, forget) says what leans on it —
  the cause chain's other direction: the resources whose configuration
  reads it (`TerraformPlan.references`, a module's references read
  relative to its own address, an instance's index left out), the root
  outputs whose expressions do (`outputReferences`, decoded from
  `configuration` beside them); what depends on it by `depends_on` in a
  state read the person made of that root and workspace in the last 15
  minutes (`recentState`) — none is started for this, and without one it
  says depends_on wasn't checked; and the checkout's other roots whose
  `terraform_remote_state` names this root's state by literal settings
  only (`TerraformConfigFacts.RemoteState.settings`, the backend
  allow-list's keys: a local path from the reader's folder; s3's bucket
  and key, gcs's bucket and prefix… every identifying key present and
  equal), the roots listed once a plan lands (`readReaders`, the panel's
  listing; capped said). Nothing found is said as nothing found in what
  the files say, never "nothing uses it". `tf_plan_resource` gives agents
  the same lines.
- **Resources made outside Terraform, imported** (TF-N5:
  `TerraformImportBlocks` (pure), `TerraformQueryRun`/`TerraformQueryRuns`,
  `TerraformQueryView`, `TerminalWindowController+TerraformQuery`). The
  card's Find Resources to Import… runs `terraform query` (Terraform
  1.14+) over the root's `.tfquery.hcl` list blocks — the one line
  `TerraformCommands.query` builds: `-json -no-color`, the root's var
  files, `-generate-config-out` into the run's own folder (with `-json`
  the generated block rides on each result's line; nothing lands in the
  checkout). A read with the person's credentials: asked every time,
  production said, never in an HCP root (`TerraformVerb.query`), one a
  root at a time, never an agent's. Each `list_resource_found` line is
  read through an allow-list — list, type, display name, the identity's
  plain values, the generated block — and `resource_object` dropped as it
  is read; the block masked (`mask`: an attribute whose name is a
  secret's, or any of whose lines `scrub` changes, becomes `null` with a
  comment; an identity value `scrub` would change is never written). The
  slot lists the results, marking those the person's last state read of
  the root already has (`managed`: same type and `id`). Write import
  Blocks, the person's press: an `import { to, identity }` and the
  resource block for each ticked one, under names none of the root's
  definitions (on disk or in an open buffer) has, appended to the root's
  `imports.tf` — made empty first when there is none
  (`writeTerraformBlock(create:)`, `O_EXCL|O_NOFOLLOW`, inside the
  checkout) — as one undoable editor edit, unsaved. Saved, Plan shows
  them as imports. The stream's shape was read off Terraform 1.17's
  binary; no provider here lists offline, so tests run a stand-in
  (`TerraformRecorder.writeStandIn`).
- **A rename, said as a rename** (TF-N6: `TerraformMovedBlocks` (pure),
  `TerraformPlanPaneModel.renames`/`removable`,
  `TerminalWindowController.writeTerraformBlock`). A delete and a create
  of the same type and provider are paired from the masked model only: a
  create's known top-level values against the delete's — a value null,
  sensitive or unknown on either side never compared — one to one, a
  delete two creates match equally left alone; of what is left, the lone
  delete and lone create of a type are paired "probably", with what
  differs. Both rows say it (`↔ renamed to …`) and offer Write a moved
  Block: above the new block in the module both share (addresses local
  to it), else in the root above the new block or its `module` call. A
  root-module delete whose block is gone (`delete_because_no_resource_config`)
  and no pair offers Keep in the Cloud: a `removed` block with
  `destroy = false` at the end of the root's `main.tf`. Only on the
  person's press, never an agent's: the file opened in the editor and the
  block put in as one ordinary edit (`replaceText`), undoable, unsaved —
  saved, Plan Again shows a move or a forget. Only plain addresses are
  written (`isWritable`: names, numbers, quoted keys with no escape or
  template).
- **Lint beside the plan** (TF-N2: `TerraformScanner`, `TerraformFinding`,
  `TerraformScanParse`, `TerraformScanMask`, `TerraformScanJoin` — pure;
  `TerraformScanBinaries`, `TerraformScan`/`TerraformScanResults`,
  `TerminalWindowController.lintTerraformRoot`). Lint — on the root's
  card, its menu, the editor's bar and the plan's filter bar — runs
  tflint, trivy and checkov over the root's folder, each only if it is
  already installed (`terraform.<tool>Path`, else `mise which`, else the
  shell's PATH and Homebrew's places; a guarded run only the stand-ins it
  was given), only on a press, never by itself; Overterm never bundles,
  installs or downloads one. Each runs one fixed line
  (`TerraformScanner.arguments`, anything else refused before spawning —
  `TerraformRun.short`'s `scanner:`) as a `TerraformRun` child: its own
  process group, 120 s, 8 MB, swept and stopped at quit. Its environment
  has no credential, no ssh agent, none of the scanners' own variables, a
  scratch HOME and every proxy at a dead port; tflint keeps its installed
  plugins, trivy is told to update nothing and scan offline, checkov
  `--skip-download`; trivy and checkov read Overterm's own configuration
  (`configFile`, in the scratch folder), never the checkout's. A path set
  in the setting is used or said unusable, never swapped for another copy.
  Their JSON is read by an allow-list — only the tool's report envelope,
  rule ids, files relative to the checkout (nothing walking out, no
  absolute path outside the root), lines, addresses by their shape and
  kept bare (an instance key may hold anything); trivy's code lines
  never — 500 a scanner, the rest counted, every message masked; an exit
  that says the run failed (tflint's 1) is a failure, whatever it printed. A finding belongs to a plan resource by the address it names or
  by its line inside the resource's block (`Sources.blockEnds`); the row
  shows it, the plan's Lint section lists every finding with its place and
  row, the card says the last scan, and the editor marks the lines under
  each scanner's name — never from a scan older than the file. Memory only.
- **A changed line and its rows** (TF-G2, analysis 3.1's "and back").
  The pane keeps every risky change's chain over the whole plan by
  address (`causesByAddress`, `TerraformCauseChain.chains`), and from it
  each line this branch changed that a chain ends at, by file and line
  (`causedByLine`, `causedByChangedLines`, pure). The filter's `line:`
  word (`TerraformCauseChain.LineQuery`, pure: `line:<file>`,
  `:<n>` or `:<n>-<m>`, the file a part of the path) keeps the rows whose
  chain goes through such a line — `TerraformPlanRows.Query` reads it, the
  pane decides, since only it holds the chains. The changes pane knows
  nothing of Terraform: `DiffHunkMarks` (in `Overterm/Diff`) holds a
  file's new-side lines and what each leads to, the window fills it from
  `causedByLine` only while the changes pane shows the plan's own
  checkout (`TerminalWindowController.hunkMarks`), and each hunk whose
  added lines lead somewhere gets a chip under its `@@` line —
  `plan: replace terraform_data.acme`, `plan: 1 replace · 1 delete`
  (`DiffHunkMarks.marks`, pure). Pressed, the plan takes the slot again
  filtered by that hunk's `line:` word, its first row selected
  (`showPlanRows(causedBy:lines:)`). Rows come from the masked plan only.
- **The apply** (stage 2a, analysis 2.3, 4.7, 4.8, 5.3, 5.4, 6.4, D-1,
  D-3, D-18, D-21). The only apply is `TerraformCommands.apply` —
  `apply -input=false -json -lock=true -lock-timeout=60s /dev/fd/3` —
  of the plan Overterm holds by its descriptor; any other `apply` line is
  no builder's and refused before spawning. Plans gain modes
  (`TerraformPlanMode`: destroy, `-target` — "partial", refused at apply on
  production —, `-replace`; addresses only, `isAddress`: one argument
  each, no flag, no control or invisible character), from the root's
  menu (Plan Destroy…, asked) and a row's (Plan Only This, Plan Replacing
  This). Apply… (`⇧A`) is greyed with why by `TerraformApplyCheck.greyed`
  (nothing read: `TerraformProcessCheck` — a root `terraform.roots` sets
  `writable: false` is plan only, whatever its class; every other is
  writable, production too —, errored, partial on production, partly
  understood, `dev_overrides`, stale or older than 30 min, another run on
  the state); the click reads 5.4's facts again off the main thread
  (`readNow`: the descriptor hashed, the binary and its `version -json`,
  the workspace checked to exist, the environment built again and compared
  by name — `changedNames`, never a value —, the data dir, the lock file
  hashed against the plan zip's — none, or one naming no provider, the
  same as a zip's that pins none) and `TerraformApplyCheck.check` refuses
  in 5.4's order or asks. `TerraformApplySheet` (pure) is the
  `WriteConfirmation`: root, worktree, branch, workspace, backend, class
  (red on production), the counts, every destroy, replace, forget and
  action by address (50, escaped), risky updates by name — a heuristic,
  said —, the plan's code risks, the profile and region, the exact
  command; the root's name typed (`@<workspace>` past `default`) on every
  production apply, a destroy, and "creates everything"; a newer minor
  Terraform than the state's asked on its own (`movesState`, D-18).
  There is no production switch: the owner decided (1.6.0) that a
  production root applies like any other, its confirmations kept — the
  plan gate's questions, this sheet with the name typed, every 5.4
  check; `writable: false` makes a root plan-only.
  The apply itself (`TerraformApplyRun`, `TerraformApplyLaunch`) is
  detached (D-1): a `bash -p` launcher in a session of its own
  (`ProcessGroup.spawn(newSession:)`, `POSIX_SPAWN_SETSID` — no terminal,
  no SIGHUP), the plan's binary in the plan's recorded environment
  (`TerraformApplyLaunch.environment` takes out again whatever injects
  flags or logs values), fd 3 the plan, stdout and stderr 0600 files in
  its run folder (never a pipe: no SIGPIPE), its exit code written beside
  them, `apply.json` (`TerraformApplyMarker`: pid, start time,
  executable, root — names only) saying who it is, written before the
  launcher starts terraform (it waits for `go` on fd 4: an app that dies
  between the spawn and the marker, or a marker that can't be written,
  leaves no apply nobody could find). `TerraformApplyTail`
  follows the files on a GCD thread (120 ms batches; `apply_*`,
  `provision_*`, diagnostics by `address` — `TerraformUIMessage.apply`,
  `.provision`; never `id_value`), every string through the plan's
  `TerraformValueMask` first — the values the plan marks sensitive, kept
  in memory with the record, never described or reflected — since a
  provisioner's output and an error's detail print values in clear
  (5.6); rows go waiting → running → done or
  errored, by address (a dictionary beside them: 6,000 hook lines, no
  scans), a replace's two steps counted; the end is the exit code and an
  `apply` `change_summary` (spike 24). It is going while its launcher is,
  or while anything but a provider plugin is in its group
  (`TerraformApplyGroup`, pure over `proc_listpids(PROC_PGRP_ONLY)`'s
  members, counted only when they started no earlier than the launcher, in
  its session, and none when the leader's pid is another process's): a
  launcher killed with SIGKILL leaves terraform followed, never killed;
  plugins are swept by pid once terraform is gone, never `killpg` after
  the group may be empty. Stop (`.`) is one SIGINT to the
  group whenever anything of it is there (D-3); a second asks, then
  another. A failed apply's Ask Why is its own (`TerraformApplyRun.brief`:
  its diagnostics by address, its log, a lock it couldn't take), a
  reattached one's too, and Plan Again finds a reattached apply's root
  on the panel. Applies going that the slot doesn't show are listed above
  it and on their root's card (`TerraformGoingApplyButton`), each showing
  its progress and Stop. The class is decided again when Apply is pressed
  and after the sheet (`TerraformPlanRun.classNow`,
  `TerraformApplyCheck.risen`: a root become production or remote since
  its plan is planned again), and every fact of 5.4 is read again after
  the sheet — the same verdict, or nothing runs. The plan's record and
  descriptor go once its apply starts; its end marks the state written
  (every other plan of it stale) and gives back the state's turn
  (`TerraformRunRegistry.take`: an apply never queues). The slot shows it
  in the plan's place (`TerraformApplyView`, `TerraformPlanPaneModel.apply`).
  It outlives the app: the launch sweep keeps a run folder whose apply is
  alive by its pid, start time and executable (`TerraformApplyMarker.isAlive`)
  and follows it again (`sweepTerraformRunsAtLaunch` →
  `reattachTerraformApplies`, "started before Overterm last quit"; every
  one found listed, the last in the slot; the scenario starts its apply
  in a dead pid's process folder, `TerraformRunFolder.crashedProcess`,
  and runs this same path again); quitting while one runs asks "Quit and
  Let It Finish", never waits. `TerraformCloseGuard` (decision pure) is asked by
  all four close paths — `closePane`, `closeTabs`, `windowShouldClose`,
  `applicationShouldTerminate` — whatever the close setting: a terraform
  apply, destroy, import, `state`, force-unlock or workspace delete in a
  pane's tree (found by pid) asks Interrupt / Close Anyway / Cancel;
  Interrupt sends SIGINT to terraform's own group, or terraform alone when
  it shares an agent's; the pane's header says "shutting down"
  (`TerraformPaneMonitor.shutting`), and once it has stopped a notice
  offers Close Now — the close Interrupt held back, a quit sent again —
  waiting for any sheet already on the window. A plan's "Open block"
  reaches a module's resources through init's `modules.json`
  (`TerraformModulesManifest.entries`, folders inside the checkout only). Scenario
  `terraformApply` (a hostile `TF_CLI_ARGS_apply` through
  `TerraformCLI.scenarioEnvironment`, never reaching the run).
- **New Task's worktrees** (stage 2b, analysis 2.1, 2.8, 3.7). Once
  `git worktree add` made one, `createTask` hands it to
  `prepareTerraformWorktree` (`TerminalWindowController+TerraformWorktree`),
  which gives `TerraformWorktreeSetup` (one for the app, in memory) the
  repository's other worktrees as the window lists them — or, when that
  list is still another repository's, one `git worktree list` in the new
  one. It reads the new
  checkout's roots as the panel does (`TerraformPanelModel.assemble`, the
  same listing and facts): a local root whose state is in another
  worktree is warned ("no state here, it is in main's checkout"), a
  workspace another worktree selects for the root is named and never
  copied — `.terraform/environment` and `TerraformRootStore`'s choices are
  per checkout, so the new one starts at `default`. Then, one root at a
  time, `init -backend=false -input=false -lockfile=readonly`
  (`TerraformCommands.initializeWithoutBackend`) in validate's
  environment (`TerraformEnvironment.Purpose.worktreeInit`: no
  credential, no `TF_WORKSPACE`, a scratch HOME; a CLI config of its own
  in the user's app — `TerraformGuards.worktreeInitCLIConfig`, registry
  installs with no `credentials` block, since the installer asks a source
  before the plugin cache — and a guarded run's mirror-only one; no
  `SSH_AUTH_SOCK`, `GIT_CONFIG_NOSYSTEM`, no prompt; the plugin cache
  when the person took it, its turn taken in `TerraformRunRegistry` as
  the panel's inits take it): providers and modules for validate and the
  editor, never the backend, the state or the lock file. Only where
  `TerraformWorktreeRoot.preparation` (pure) allows: every provider the
  root and the local modules it calls name (`localModules`, bounded,
  inside the checkout), required or implied by a resource or a
  `provider` block, in the root's lock file; every module local or a
  registry module at an exact version — none from git, S3 or HTTP
  whatever its ref —; never an HCP root; anything else is said, and left
  to the panel's Init…, which shows its fetch list first (the one
  automatic init analysis 4.13, 5.3 and 5.9 allow). While it runs in a
  root, that root's Init and Plan are greyed and refused
  (`isInitializing`); a second prepare of a worktree waits for the
  first's init. Reports are keyed by the path with symlinks resolved
  (`TerraformWorktreeSetup.key`), and a root's is forgotten once the
  person's own Init or a plan ran there. `terraform.newWorktreeInit`
  (on) turns the init off; the warnings stay. What it did shows on the
  root's card. Every card also compares its lock file with the same
  root's in the main worktree (`TerraformLockDrift`, pure: "aws 5.80.0
  here, 6.2.0 on main", "no lock file here"; nothing when main has none —
  nothing to compare), read from the files
  themselves — committed or not, what each worktree's init uses — and
  kept by their size and time. Tests: `TerraformWorktreeTests`; the
  "Needs init" is a required provider the lock file doesn't pin, by its
  source (namespace/type, as `TerraformInitPlan` reads it — the local
  name isn't the type: `betteruptime` is `better-uptime`), named, with
  what to do; no lock file and no `.terraform` is a quiet "not
  initialised here yet". What every card shares — the branch @ commit, the
  version they run — is said once above them; a card's version only when
  it differs, a local backend's state "no state yet" when it isn't there.
  `terraform` scenario's `E2ERunner+TerraformA2b` (New Task's root warned,
  initialised through the recording wrapper, validate there — its local
  module installed by that init; a worktree without it needs init).
- **State and outputs** (stage 2c, analysis 2.4, 5.6 rules 1–3 and 9,
  5.10). The card's State (and its menu's State and Outputs) shows a
  root's state in the plan's place in the slot (`TerraformPlanPaneModel
  .state`, `TerraformStateView`; a plan or an apply shown takes the place
  back). Once a row is pressed it takes the plan's keys (TF-U10,
  `TerraformListKeys`, pure, through `TerraformPlanKeyCatcher`): ↑↓ or
  j/k, ↩ opens a resource, / the filter, o its block, ⌘C its address. `TerraformStateRead` (memory only) checks first, as a plan does:
  the backend unchanged since init, and the workspace it reads exists
  (`TerraformWorkspaceCheck`; `state pull` creates a missing one, spike
  13) — then runs two short reads, the only state lines
  `TerraformCommands` builds: `state list -no-color` (no lock, no
  provider: the addresses at once, `TerraformStateList`, grouped by
  module, `TerraformStateRows`) and `show -json -no-color` of the state
  (the values; `TerraformRun.short`, bounded by `maxPlanBytes`, 300 s),
  decoded off the main thread through `TerraformState`'s allow-list and
  dropped once read. A person's read runs in `Purpose.run` (a remote
  backend's state needs the user's credentials, passed through unread),
  an agent's in `agentRead`. The decode keeps per object its address,
  module, mode, type, name, index, provider, `tainted`, `deposed_key`,
  `depends_on` and its `values` walked against `sensitive_values`, then
  `TerraformSecretNames`, then — as a plan's — every value marked
  sensitive anywhere (a sensitive output, an attribute under its mirror)
  masked wherever it appears (`TerraformState.sensitiveValues` →
  `TerraformSensitiveValues`: `terraform_data`'s `output` copies its
  `input` unmarked, and an output can carry that on); every string through
  `scrub`; an output's name, its type in words (`typeName`), and its value
  only when not sensitive — an output that doesn't say is taken as
  sensitive. There is no Show: a sensitive output says "sensitive", and
  `output -json`/`output NAME` are never run. A non-sensitive output
  offers what it opens (`TerraformOutputLinks`, pure, over the masked
  value only): an `http(s)` URL with no userinfo → Open in Browser
  (`openDockerLink`: the browser column) and Add to API Environment… (the
  picked environment's `.bru` of the checkout's collection, asked, written
  through `BruFile` with every other block kept — never over one of its
  secrets); a database's host (a name saying host or endpoint, and
  database words in it or the host — `rds`, `postgres`…; or a
  `postgres://`/`mysql://` URL, its password never carried) → New
  Database Connection… (`newDatabaseConnection`: the password typed in
  the form, into the keychain); an EKS ARN or API server, an AKS server, a
  GKE cluster's ID → Open in Kubernetes (the kubeconfig context with that
  server's host, else whose name or cluster ends with the cluster's name;
  none said with the command that adds one, never run). An isolated run
  records offers (`TerraformStateReads.offerRecorder`). Agents
  (`TerraformMCP+State`): `tf_state_list`, `tf_state_show` (off on
  production) and `tf_outputs` answer from the person's read of the same
  root and workspace in the last 15 minutes, masked again
  (`TerraformState.forAgents`: `Secrets.isSecret`'s names too, an output
  so named sensitive), else from the agent's own read — a local
  backend's only (initialising any other uses what its init record holds,
  `-backend-config` credentials in clear, spike 4: refused, the person
  asked to open State — `agentReadRefusal`), in `agentRead`, and `show
  -json` only where `providersRefusal` lets the root's providers start.
  A read is kept by its task (`begin`): the card's State, its menu's and
  Read Again show a read of the same root still going instead of
  starting another, and one that gives way in the slot, or whose slot is
  closed, stops (`stop`: `TerraformRun.short` interrupts its group when
  its task is cancelled; nothing lands after). The view filters groups
  and objects made once, off the main thread, when the addresses come
  (`arrange`, `TerraformStateRows.filtered`). The `terraform` scenario's
  `terraformStateB2c` presses the card's State, checks the view, the
  accessibility text and the three tools for the sentinel, and the
  agent's own read's argv and environment through the recorder.
- **Drift and tests** (stage 2d, analysis 2.6, 2.9, 5.3, 5.10, D-14,
  D-19). Check Drift (the card's, its menu's) is Overterm's plan with
  `TerraformPlanMode.refreshOnly` (`-refresh-only`, locked, asked as any
  plan is; never on a timer): the slot says "Drift · <root>", its
  `resource_drift` rows and the outputs it changes, and how old the check
  is (`TerraformDrift.line`, pure) — once the state was written or the
  root's files changed since, its finding is said as "then", never as
  now; the card keeps the last one (`TerraformRunRegistry.latest(…,
  drift: true)`; a check is never the root's last plan). Accept into
  State is the apply of that plan, the one apply line, with every check
  of 5.4 (`TerraformPlanMode.verb`: `refreshOnlyApply` — refused on a
  read-only root, the root's name typed on production, never "creates
  everything"; `TerraformDrift.nothingToAccept` greys it when nothing
  drifted) and its own sheet (`TerraformDrift.acceptSheet`: it writes the
  state only; the next plan proposes to change it back unless the code
  changes too). Agents check drift with `tf_drift` (TF-G11): `tf_plan`'s
  path with `.refreshOnly` (`TerraformMCP.plan(…, mode:)`, `agentPlan(…,
  mode:)`; `TerraformPlanMode.agentMayRun` lets an agent's run be a whole
  plan or a drift check, nothing else) — never production, asked under the
  same once-per-root approval as its `tf_plan` (in its own words,
  `TerraformPlanGate.question(…, drift: true)`) and again when its risks
  grow, `-lock-timeout=0s`, no var file; `tf_run_status` says what it
  found through `forAgents()`, and that accepting it is the person's: no
  tool applies it. Test (the card's) runs `terraform test -json -no-color`
  (`TerraformCommands.test(file:)`, `-filter=` a test file inside the
  root; never `-verbose`, `-var`, `-cloud-run` — the only `test` line the
  refusal lets through). `TerraformTestFiles` (pure) reads the root's
  test files (beside it and under `tests/`) — `run` blocks and lines,
  `mock_provider`s (an aliased one mocks no default), `provider` blocks,
  a run's `module` — and the providers its runs start
  (`TerraformTestFiles.reach`: the root's and every local module's,
  followed to `maxDepth` levels and `maxModules` folders; a module from
  outside the checkout, past the bounds, JSON configuration, a file past
  256 KB or a test file not read can't be told — real, never mocked):
  every one mocked or built in, and nothing that runs a command
  (`riskKinds`: a provisioner, `external`, `http`, an action), is a read
  (`TerraformVerb.test`, any class, the validate environment — no
  credential, a scratch HOME); else a write (`testRealProviders`:
  refused on a read-only root, asked every time — the files, what is
  real, that quitting cuts its cleanup off — the root's name typed on
  production, the user's environment). A test file that resolves out of
  the checkout is refused. `TerraformTestRun.begin` is the one way in
  (the card's, an agent's): a going run of the root, whatever its file,
  shown again, one being prepared refusing another (`starting`); `gate`
  decides. Quitting while a real one runs asks (`TerraformCloseGuard.testQuestion`:
  Interrupt, Quit Anyway, Cancel). The drift and test lines are drawn on
  a 30 s clock (`TimelineView`), so their age moves and staleness shows. `TerraformTestRun` (memory only) streams it
  (`TerraformStreamRun`): `TerraformUIMessage.test` decodes the
  `test_*` lines and a diagnostic's `@testfile`/`@testrun`
  (`TerraformTestMessage`, every other `test_*` line — `test_plan`,
  `test_state` — dropped by type), folded by `TerraformTestReport` into
  runs listed before they start, their status, and failures at their
  lines (`TerraformTestView` in the plan's place,
  `TerraformPlanPaneModel.test`; ↑↓ or j/k between runs, the failure
  first, ↩ to where it failed — TF-U10). `TerraformTestResults` keeps each
  root's last failures by file and tells the editors
  (`.terraformTestDiagnostics`, `EditorViewController+TerraformTest`: over
  a saved buffer, beside validate's marks, dropped at the next edit).
  Agents' `tf_test` (`TerraformMCP+Test`): its `file` resolved inside
  the checkout; a mocked test at once — the providers (root, modules,
  the tests' mocks) start for their schemas, so only where
  `providersRefusal` lets them unless the builtin alone is named —, a real one asked in the
  window every call and never on production; the answer waits for the
  run (`testWait`), or says it still runs. Scenario `terraform`'s
  `terraformDriftAndTestB2d`: a test file's runs listed with one failure
  at its line (slot, editor, `tf_test`), the checkout byte for byte the
  same; a drift check finding a changed output, accepted, then none.
- **Force unlock** (stage 2e, analysis 2.5, 4.10, D-10). A plan refused
  by a held lock shows its holder (`TerraformLockInfo`, from Terraform's
  own diagnostic — never a `.lock.info` file) and, beside Wait for It,
  Force Unlock… (`TerraformForceUnlockButton`), except on the local
  backend — its lock is the operating system's and went with its
  process; Terraform refuses to force it — and on HCP's
  (`TerraformProcessCheck.refused(.forceUnlock, backendType:)`).
  `TerminalWindowController+TerraformUnlock` takes only that run's
  parsed ID (`TerraformUnlock.refusalBefore`, pure: a lock, the run the
  one in this window's pane, not planning again, the backend, Overterm's
  own run holding the state's turn); refuses while a terraform of this
  user runs on that state anywhere on the Mac — `TerraformLiveProcesses`
  lists every pid by name (terraform, tofu, terragrunt, a shell running a
  script of that name), reads its folder's facts and its `TF_WORKSPACE`
  or `.terraform/environment` off the main thread, and
  `TerraformUnlock.holder` matches the same identity, the root's folder,
  or the same root in another worktree; the panes' identities from
  `TerraformPaneMonitor` too — before the sheet and again after it; the
  sheet's "none of yours" note says what can't be seen (another user, a
  container). It reads the root again (the same workspace, which must
  exist, and identity; the binary and environment built as the plan's
  were, credentials included — the backend needs them — but read now,
  and compared only between the sheet's two reads); then
  probes: `TerraformCommands.lockProbe`, `state rm -dry-run -lock=true
  -lock-timeout=0s -no-color terraform_data.overterm_lock_probe`, which
  takes the lock without refreshing or starting a provider and removes
  nothing. Never a plan: had the lock gone meanwhile, a plan would run in
  full. `TerraformUnlock.probe` (pure) reads its text (`state rm` has no
  `-json`; `TerraformLockInfo.parse(text:)` takes the box off): the same
  ID goes on; another ID is "changed hands", refused with the new holder;
  exit 0, or "No state file was found" (state rm locks before it reads —
  checked against the real terraform), is free, nothing to unlock. The
  sheet (`TerraformUnlock.sheet`, a `WriteConfirmation`) names the
  holder, its age, that a still-running apply's state write would collide
  with the next run, on the http backend (the root's, or the lock's text —
  `TerraformUnlock.isHTTP`) that its UNLOCK goes with an
  empty body and so removes whatever lock is there, and the command; the
  root's name (`@workspace` when not `default`) is typed on every class.
  After the sheet the place is read and the lock probed again, under the
  state's turn in `TerraformRunRegistry`, then `force-unlock -force
  -no-color <id>` (`TerraformCommands.forceUnlock(id:)`, an ID of
  printable ASCII only). These two, with 2c's `state list`, are the only
  `state` and `force-unlock` lines `TerraformCommands.refusal` lets through. What it said stays under
  the lock (`TerraformUnlockModel`, memory only); agents have no tool for
  it (their briefs say the person decides). Tests: `TerraformUnlockTests`
  (Terraform 1.17.1's probe text; the refusals before anything runs; a
  stand-in terraform in a second worktree's checkout of the same http
  state found and refused), `TerraformRealBackendTests` (opt-in: the
  probe held, changed hands, free on an empty state, the empty UNLOCK);
  the `terraformPlan` scenario's
  `E2ERunner+TerraformA2e` (a lock that changed hands refused at the
  probe; a run no longer shown and one while the state's turn is held
  refused with nothing run; a wrong name and Cancel unlock
  nothing; the name typed probes again, then forces that ID).
- **A review's Terraform section** (stage 2f, analysis 2.2, 2.9, 5.5):
  "what will this change do in the cloud", above the review's diff
  (`TerraformReviewSectionView`, `ReviewModel.terraform`, a
  `TerraformReviewModel`). Read each time its review loads (opened,
  Reload) while it is the review on screen — never while hidden (one
  that loaded hidden is read when it shows, `missed`), never
  for a review whose checkout has no roots and that changes no Terraform
  file, nothing with `terraform.enabled` off: one `ls-files` of the
  checkout with the head, the reviewed Terraform files it lacks added (a
  root the review adds is listed, "new in this review"), the panel's
  `assemble`, then `TerraformReview.touched` (pure): a file's nearest
  root, and every root a changed module reaches through others too
  (`through modules/acme-net`), production first. Which checkout has the
  head (`TerraformReview.head`, pure): the review's own for its branch
  and what isn't committed; else one at the reviewed commit (a range's
  head resolved, a pull request's `headRefOid` — now in `gh pr view`'s
  fields with `isCrossRepository`), on the reviewed branch first; else
  one on the branch at another commit, "pull it, then Reload", Plan and
  Post greyed. A fork's branch name is never matched (its `main` is not
  the person's): by commit only;
  the window's `WorktreeModel` list when it is this repository's, else one
  `git worktree list`. Each root shows its latest plan there (the
  registry's `latest`: counts, age, stale), pressed into the right slot.
  **Plan… always asks** (5.5): code under review, whoever wrote it —
  `TerraformReviewPlan` hands `preparePlan` what is reviewed
  (`TerraformPlanGate.question(reviewing:)`: asked on every class, with
  every risk, the risks of the local modules the root calls too —
  `TerraformReview.moduleRisks`, "data.external in modules/acme-net";
  modules not read — past 200, or not in the checkout — said, never the
  all-clear), the root's facts and modules read again at the press
  (`TerraformReviewModel.reread`), the checkout's HEAD checked against
  the reviewed commit,
  the review's base for the risks and the changed lines, and the head as
  the plan's branch. With no checkout at the head, Check Out in a New
  Worktree… (asked, saying what is made; a local branch as itself, a
  commit, remote branch or tag detached, a pull request by `gh pr
  checkout --detach` in a new detached worktree — no branch made —, the
  worktree removed when gh fails; it plans and inits nothing). Post to
  Pull Request… (a pull request's review, or a branch with an open one):
  only plans made at the pull request's head — every plan records its
  checkout's HEAD and whether tracked files differed
  (`TerraformPlanRun.commit`, `uncommitted`) — whole (no destroy, target,
  replace), nothing uncommitted (`TerraformReview.postable`: the rest left
  out, said in the question), each named "branch @ commit": every touched root's latest plan as its
  masked `TerraformPlanText.copySummary` — never `terraform show`'s text
  —, each in a fence longer than any run of backticks in it, the line
  above it with nothing GitHub acts on (`inline`: no mention, no
  reference), cut to GitHub's size with what was left said — a first plan
  too long alone cut at a line, said (`TerraformReview.comment`); the
  whole comment shown in the `WriteConfirmation` (a scenario's question
  recorder stands in for it, never skips it), then `gh pr comment`. Checks: `terraformC2fChecks`,
  from the `terraform` scenario.
- **An apply's result on its pull request** (TF-N8). An apply ended in
  the slot whose plan was made at the head of an open or draft pull
  request, nothing uncommitted (`TerraformReview.pullRequest(forCommit:)`,
  pure, over the window's own `WorktreeModel.pullRequests` — gh is not
  asked again; by commit, never by branch name), offers "Post the Result
  to Pull Request #N…": `TerraformApplyRun.result(planned:)` — its own
  words, how long it ran, each failed resource with its error, errors no
  resource is named in, every string through the plan's
  `TerraformValueMask`, then `TerraformPlan.scrub`, then escaped —, said
  by `TerraformReview.applyComment` (pure: fenced as the plans are, 50
  failures and 20 errors listed and the rest counted, cut to GitHub's
  size), shown whole in the `WriteConfirmation` and posted by `gh pr
  comment` in the apply's checkout. Each post its own press and question
  (D-9: a person's write, never an agent's). Checks:
  `terraformApplyPostChecks` in the `terraformApply` scenario.
- **The guards** (`Terraform/TerraformGuards.swift`, pure but for
  `prepareScratch`; analysis 4.2, 4.5, 4.13, 5.13 rule 8). Terraform
  changes real infrastructure, so an isolated run or a unit test
  (`AppEnvironment.guardsTerraform`) keeps off the user's own: no
  terraform but `OVERTERM_TERRAFORM`'s (`AppEnvironment.terraformBinary`:
  `.variable` only for an absolute path to an executable — a name would
  be resolved by a PATH search or against a checkout —, else `.none`;
  unguarded always `.search`, the user's, found by `TerraformCLI` in stage
  1b, so a stray variable never redirects their applies), and every run built on
  `AppEnvironment.terraformBaseEnvironment()` — the login shell's in the
  user's app (credential chains reach the providers unchanged), and in a
  guarded run nothing of the shell's: a HOME and a CLI config of the run's
  own (`TerraformGuards.Scratch`; the config's `direct { exclude =
  ["*/*/*"] }` fetches no provider, a `filesystem_mirror` when a test
  gives one), `CHECKPOINT_DISABLE=1`, proxies at 127.0.0.1:9 with
  127.0.0.1 and localhost exempt. Everything Terraform keeps has its
  place in `AppEnvironment`, a guarded run's under its own support
  directory: `terraformDirectory` (the caches' `Terraform`) with the
  plugin cache Overterm offers its own runs (`terraformCacheDirectory`)
  and the scratch HOME validate, agents' reads and terraform-ls get
  (`terraformScratchDirectory`); `terraformRunsBase`, where the 0700
  per-process plan folder goes (`$TMPDIR`); `terraformRootsFile`, the
  root store's names. `terraformUserConfiguresCLI` checks
  `~/.terraformrc` for existence only — it can hold `credentials` — and a
  guarded run never looks. `TerraformGuards.credentials(in:)` names the
  variables that carry or choose a credential (`AWS_*`, `GOOGLE_*`,
  `CLOUDSDK_*`, `ARM_*`, `AZURE_*`, `TF_TOKEN_*`, `TF_CLOUD_*`,
  `TF_VAR_*`, the http backend's `TF_HTTP_*`, `VAULT_*`, `CONSUL_HTTP_*`,
  `TFE_*`, providers' own — `OCI_*`, `ALICLOUD_*`, `CLOUDFLARE_*`… —,
  `KUBECONFIG`, `TF_REATTACH_PROVIDERS`, `TF_ENCRYPTION`, `PG_CONN_STR`,
  `PGPASSWORD`, and any name ending `_TOKEN`, `_PASSWORD`, `_API_KEY`… or
  holding `_SECRET`), never their values: what validate and agents' reads
  will go without, and what a run refuses to start with — the opt-in
  suite, and a scenario (`refusedCredentials(scenario:environment:)`,
  checked first thing in `AppDelegate`, before any pane could inherit one:
  one failed check naming them, exit 1). The E2E harness drops them from
  the environment it launches the app with, by the same rule.
- **The command-line splitter** (`ShellCommandLine.swift`, pure): a line's
  words as zsh splits them, its commands (split at `|`, `&&`, `;`, `&`,
  parentheses, newlines outside quotes), and in each the command behind
  reserved words (`if`, `then`, `do`, `{`, `!`; a `for`/`case` header or
  a closer has none), its assignments and wrappers (`ShellCommandLine.Wrapper`:
  the options that take a value, a subcommand — `aws-vault exec`, `op
  run`, `doppler run`, `mise exec`, `direnv exec` —, its own words before
  the command — `timeout 600` — and `--`; `sudo`, `doas`, `env`, `watch`,
  `time`, `nice`, `xargs`, `nohup`…) with what it assigns (`env
  TF_WORKSPACE=prod terraform -chdir=envs/prod apply`:
  `assigned("TF_WORKSPACE")`); a string a shell runs is read as a line of
  its own, behind what came before (`bash -c '…'`, `zsh -lc`, `env -S`,
  `doppler run --command`, `watch '…'`; four deep at most).
  `KubeCommandLine`, `TabKind` and `TerraformCommandLine` read through it.
- **The recording wrapper** (`TerraformRecorder`, analysis 11): a
  `bin/terraform` script `OVERTERM_TERRAFORM` names, run `bash -p` (no
  `BASH_ENV`, nothing from startup files), that records each call in a
  folder of its own under `records/` — its argv (NUL-separated), its
  folder, its environment's names, and the values of only the variables
  Overterm sets (`recordedValues`: `TF_WORKSPACE`, `TF_DATA_DIR`, `HOME`…;
  never a credential's) — then `exec`s the real terraform or a stand-in
  (`writeStandIn`: canned output and exit code). `calls()` reads them back
  oldest first. What asserts the argv and environment rules against real
  runs.
- **`FakeTerraformBackend`** (SwiftNIO, 127.0.0.1, a port of the
  system's): Terraform's `http` state backend as its client speaks it —
  GET (404: no state yet), POST/PUT/DELETE (refused with 409 while a lock
  is held unless `?ID=` is the lock's), LOCK (423 with the holder's lock
  info, which Terraform turns into "Error acquiring the state lock …
  HTTP remote state already locked"), UNLOCK (by the holder's ID, or with
  an empty body — force-unlock's — whatever lock is there). `holdLock(who:)`
  plays another machine's run (its `Created` as Terraform writes it:
  UTC, `Z`, the fraction's trailing zeros dropped — `goTime`, checked
  against the real lock's shape), `failCredentials` a refused endpoint,
  `backendBlock(_:)` writes a root's backend with its lock addresses, and
  every request is recorded (whether it had credentials, never their
  value). `TerraformRealBackendTests` (`OVERTERM_TF_TESTS=1`) runs the real
  terraform against it through the wrapper: a plan and its apply lock and
  write, a held lock named, the lock probe (`state rm -dry-run
  -lock-timeout=0s`) refused by it and changing nothing, force-unlock's
  empty UNLOCK, two roots on one state.

### The flow's links (P15)

- **Var Files…** (TF-U4): a root's card, its menu and the plan's inputs
  line open one list — the root's own `.tfvars` and `.tfvars.json`
  (`TerraformRootStore.choosable`, the folder listed once, never what
  every run loads), ticked as chosen; several at once, None clearing them,
  only the root's own kept (`setVarFiles`). Before any plan has failed for
  want of one; the missing-variable offer still stands.
- **A run's end** (TF-U6): `TerminalWindowController+TerraformRunEnds`
  follows every plan, drift check, init, apply and test (`$phase`) and,
  once a run across windows, marks the checkout's tab
  (`TabActivity.terraformRunEnded` — `.failed` or `.done`, never over a
  higher mark) and notifies through `notifyUnlessHeld` — unless its window
  is in front with that run in the right slot. Its words are
  `TerraformRunEnd`'s alone — the root, its workspace, the plan's counts —
  never terraform's output, which can carry a value it marks sensitive. A
  run stopped or refused says nothing: the person did that, or was told.
- **The changes pane's roots** (TF-G1): `TerraformChangesLine`, in
  `DiffPanelView`'s accessory slot, names the roots the shown changes touch
  — directly or through a module (`TerraformReview.touched`, the review
  tab's read, `TerraformReviewModel`) — production red, each with Plan
  (`planTerraformRoot`, asked as the panel's is). Read only while the pane
  shows changes with a Terraform file among them, a moment after they
  settle: one `git ls-files`, the touched roots' files; the changes are the
  pane's own, never asked of git again.
- **The editor's bar** (TF-U5): `TerraformFolder.roots` reads the open
  file's one path the same way while the bar shows it; the bar shows its
  root's class, workspace and Plan — in a module, Plan a Caller, the roots
  that call it (`TerraformEditorHost.planFromEditor`).
- **The workspace chip** (TF-U12): a remote backend's `workspace list`
  is kept in the registry (`workspaceLists`, the list a run checks its
  workspace against, by `TerraformWorkspaces.listKey`) and the chip's next
  press shows it at once, with Read Again; a local backend's folders are
  read each time. While a list is read the chip shows a spinner
  (`TerraformPanelModel.workspaceReading`) and a second press waits with
  it; the menu (`TerraformWorkspaces.menu`, pure) opens under the chip
  (`TerraformWorkspaceAnchor`), not wherever the mouse went meanwhile.

### OpenTofu roots (TF-G8)

`tofu` in a pane is read like `terraform` everywhere — `TerraformCommandLine`,
the agent guard, the pane warnings, the process checks — but Overterm's own
plan and init run `terraform`. `TerraformOpenTofu` (pure) tells a root that is
OpenTofu's by a tofu pin from the root up to the checkout (`.opentofu-version`,
`.tool-versions`' `opentofu`, `mise.toml`'s `[tools]`), `registry.opentofu.org`
in its lock file, or a `.tofu`/`.tofu.json` file terraform never reads
(`TerraformRootFacts.openTofu`). Its card says so; Plan, Init, Check Drift and
Plan Destroy are greyed, and every way in refuses with the same sentence —
the panel and ⌘K (`preparePlan`, `initTerraformRoot`), an agent's `tf_plan`,
New Task's init (`TerraformWorktreeRoot.preparation`), and the run itself,
read again at its start (`TerraformPlanRun.start`). Unless `terraform.path`
names a `tofu` (`TerraformRootCard.openTofuRefusal`; never in a guarded run):
then the card says the runs are tofu's, untried. Real support waits for
stage 3, after a look at the real binary.

### Upgrading providers (TF-G5)

Init keeps the lock file (`-lockfile=readonly`); the only runs that write it
are `TerraformCommands.LockFileWrite`'s two lines, built whole —
`init -input=false -json -upgrade` (the card's Upgrade Providers…, its menu
and ⌘K) and `init -input=false -json` (Add Missing Providers…, offered where
the lock file lacks a provider the root requires). `-upgrade` stays a
forbidden flag everywhere else. Each is the person's click, asked every
time through `TerraformProviderUpgrade.question` — what init fetches
(`TerraformInitPlan.items`, the flags too) and what the file locks now —
and refused for an agent's run and in any OpenTofu root, whatever binary
runs (`TerraformProviderUpgrade.refusal`, checked again in
`TerraformPlanRun.start`). The run is an init (`TerraformPlanRun.lockFileWrite`)
that takes its state's turn, and the plugin cache's as well when one is
shared, and never runs beside another run of the root, any workspace's —
nor another beside it (`rootBusy`) — so no plan reads the file it rewrites;
the fetch list is read again at the run and a change since the question
refuses it; the lock file is read before
and after (`lockVersions`, bounded) and each provider's change said in the
slot and the run's notice ("aws 5.80.0 → 6.2.0",
`TerraformProviderUpgrade.changes`). The file itself shows in the changes
pane like any edit — no Keep or Revert of Overterm's — and a held plan of
the root goes stale, as for any edit to it. Checked in the `terraformPlan`
scenario with a stand-in that rewrites the file (`writeStandIn`'s `writes`).

### Every open checkout's roots (TF-N9)

The panel says one checkout; with an agent in every worktree, "which apply
is going where, which plans are stale" needs one place. View ▸ Terraform ▸
Every Checkout's Roots (`terraform.page`, no key by default; ⌘K's row) is a
page over the body, `WorkspaceOverlay.terraform`, declared like Docker's
(`TerminalWindowController+TerraformRootsPage`). Its checkouts are the open
windows' tabs' (`checkoutSource`), the window's own first — never a walk of
the disk — at most `TerraformRootsPage.maxCheckouts`, the rest said. Each is
read as the panel reads one (`TerraformRootScan.list`, then
`TerraformPanelModel.assemble` off the main thread; `TerraformCheckouts`,
`TerraformAgentGuards` and the sticky production identities told what it
found), only while the page is on screen in a visible window
(`TerraformRootsPageModel.visible`): hidden, a tab opened or moved marks it
and nothing is read until it shows. The list is a `ResourceTable`, one row a
root (`TerraformRootsPageRow`, pure `TerraformRootsPage.rows`): checkout,
root, class, workspace, backend, the last plan's counts and age (orange when
stale, `staleReason`), the last drift check, an apply going — all from
`TerraformRunRegistry`, in memory, redrawn on a 15 s clock — and the other
open checkouts whose root has the same state identity
(`TerraformRootsPage.sharedState`; a local state is its folder's, never
shared). A row's verbs are the panel's on its own checkout — Show in Panel
(↩: the checkout's tab selected, the rail on the root), Plan (p), Check
Drift (d), Init… (i), State (s), Terminal (t), Show Last Plan, Show Apply —
those that show in the right slot stepping the page aside. Checked in the
`terraformRoots` scenario (`E2ERunner+TerraformRootsPage`) and
`TerraformRootsPageTests`.

## Simulator

The browser's column shows one of two things, and the title bar has a
button for each: the globe for the tab's browser, the phone beside it for
the iOS simulator (`BrowserColumnController`; a sixth column would have
cost every window the width and `OvertermColumns`' saved positions). Either
button, pressed while the column already shows it, closes the column.

It is the simulator, not a picture of one: the device's screen is live and
clicks, drags, the wheel and the keyboard go to it.

- **Xcode's own frameworks do it** (`SimulatorHost`). There is no public
  API — `simctl` boots a device and takes screenshots, and that is all —
  so, like every tool that puts a simulator in its own window (Radon IDE,
  idb), Overterm loads `CoreSimulator` and this Mac's Xcode's
  `SimulatorKit` at runtime and uses what Simulator.app uses. Nothing is
  bundled, nothing is linked at build time (a missing class is a `nil`
  here, not a launch failure), and every step is failable.
- **The picture** is the device's own `IOSurface`
  (`SimDisplayIOSurfaceRenderable.framebufferSurface`), put in a layer as
  it is: no capture, no copy, no encoding, and no Screen Recording grant,
  because nothing of the Mac's screen is read. CoreSimulator says when it
  has drawn (`registerCallbackWithUUID:damageRectanglesCallback:`) and the
  layer is told to look again (`setContentsChanged`); a rotation or resize
  arrives as a new surface.
- **The input** is SimulatorKit's own event builders —
  `IndigoHIDMessageForMouseNSEvent` and
  `IndigoHIDMessageForKeyboardArbitrary`, the C functions Simulator.app's
  window calls when you click in it — carried to the device by
  `SimDeviceLegacyHIDClient`. So the wire format is never written here,
  only asked for. A click is a touch at a ratio of the screen (0…1 from
  the top left, `SimulatorDisplayView.ratio`), a drag is down/moved/up, the
  wheel is a swipe that ends when it stops, and `NSEvent.keyCode` is
  already the code the keyboard builder wants.
- **It looks like a device**: the screen is drawn with the device's own
  corner rounding inside a body, the way Simulator.app draws one — a
  phone's corners are famously round (iPhone 17 Pro: 55 pt on a 402 pt
  screen), an iPad's barely, and the proportions say which it is without a
  table of models to keep up to date (`SimulatorDisplayView.layout`, pure).
  The toolbar's 🏠 is the device's own Home button
  (`ButtonEventSourceHomeButton` to the hardware service), which works on a
  device whose body hasn't had one since the iPhone X.
- **Device ▸** (the toolbar's phone, BROW-U11): Home, Lock (the side
  button, `SimulatorInput.Button.lock`) and App Switcher (Home pressed
  twice, `doublePress`), live only while the device takes input; Light and
  Dark Appearance through `simctl ui <device> appearance`, for any booted
  device, a refusal said in the note line. Rotate and Shake are left out
  until how to send them is settled. Below them, the apps (BROW-G11), each
  one `simctl` line on the booted device (`SimulatorControl.Verb`, pure):
  Open URL… (`openurl`; a bare `localhost:3000` as http, `openableURL`),
  Install App… (an open panel for a `.app`, `install`), Launch App… (a
  bundle identifier, `launch`) and Terminate (`terminate`) the app last
  launched or installed (`lastBundle`, read from its Info.plist; memory
  only) — they work whether or not the device takes taps here, a refusal
  said in the note line in simctl's words. The `simulator` scenario
  records the lines (`SimulatorControl.verbStandIn`), never runs them.
  Which app is in front isn't read. The screen is one VoiceOver element,
  "simulator screen": the device's name, and whether it is live and takes
  clicks or is a picture (`describeScreen`).
- **From Xcode 27** (CoreSimulator 1155.4) the guest drops this input for
  the whole boot: the bytes arrive, correctly, and nothing happens (idb hit
  it first). `SimulatorHost.suppressesLegacyInput` is that rule, compared
  numerically. Whether the device takes anything at all is one answer,
  `SimulatorViewController.takesInput` — this Xcode builds the events and
  its CoreSimulator still carries them — and the Home button, the cursor
  and the note that offers Simulator.app all follow it, rather than
  leaving you tapping at a picture. A live picture is not the same thing:
  the screen can arrive from a device that refuses the HID client. The
  note says what still works (`ignoresTapsNote`: Device ▸'s simctl verbs),
  and so does the setting's help (BROW-G3). How Simulator.app itself sends
  input to an Xcode 27 guest is not yet known: no path past this one is
  tried.
- **The fallback** is `simctl io <device> screenshot`: no Xcode frameworks
  (or an Xcode that moved them) means a BMP three or four times a second,
  cut down to the pane with ImageIO off the main thread — a picture, not a
  simulator you can use, but never a blank pane. `SimulatorMirror` chooses,
  and the pane says which it got.
- **The devices** are `simctl list devices --json`, parsed by
  `SimulatorList` (booted first, then the newest runtime, a runtime's own
  devices together). Which one shows is `SimulatorList.shown`, pure: the
  one picked when it is up or being booted, else the first booted, else
  the one picked, else the first listed — the pick, by UDID, kept in
  `AppEnvironment.defaults` (`simulator.pickedDevice`, BROW-U9), so the
  3 s re-read never takes it back. The picker boots a device that is shut down — with
  `simctl boot`, not Simulator.app, which this pane does not need. While it
  boots the pane says so — a spinner, "Booting <device>…", no Boot button —
  and a boot `simctl` refuses is said in the note line in its own words
  (`SimulatorControl.boot` answers them, `bootFailure`, BROW-U10). `simctl`
  runs through `Git.run`: a GCD thread, never the main one.
- **Only while it shows**: the surface and its callbacks go when the column
  is collapsed or the browser takes it back — the rule the inbox and the
  usage pane keep. The device list is re-read every 3 s while it is up, so
  a simulator booted elsewhere appears.

## Opening files in another app

A file leaves Overterm — the file tree's double-click, its menu's **Open in
<App>**, the editor header's ↗ — in the app the user picked, not the macOS
default for its type (that was Antigravity for `.md`, Xcode for
`Package.swift`, Ghostty for `.sh`). `ExternalOpener` (`Sources/Overterm/Editor/`):

- The pick is remembered as a bundle id (`openWithApp` in
  `AppEnvironment.defaults`) and opened with
  `NSWorkspace.open(_:withApplicationAt:configuration:)`. Nothing picked yet,
  or that app is gone: a sheet asks — "Open files with which app?", a pop-up
  of candidates with their icons — and remembers the answer. Never a silent
  fall-back to the default.
- **Open With ▸** (the file menu's submenu; right-click on ↗) lists the
  candidates, the one in use ticked, then Other… (an `NSOpenPanel` of
  applications). Picking one opens the file there and makes it the one.
- Candidates (`OpenWith.candidates`, pure): installed code editors first, in
  a fixed order, whether or not they claim the file (`OpenWith.editors`, bundle
  ids from the apps' Info.plist: VS Code, Cursor, Windsurf, Antigravity, Zed,
  Xcode, Sublime Text, Nova, BBEdit, JetBrains IDEs), then the system default
  marked "(default)", then by name whatever `urlsForApplications(toOpen:)`
  returns. One entry per bundle id; Overterm itself (it claims text files for
  Finder) never.
- An isolated run's `AppCatalog` is `IsolatedApps`: its scenario installs
  stand-in apps and it records what it would have opened — an E2E run never
  launches anything, as it never touches the real clipboard.

Web links from the terminal and Tab Info's ports still go to the system
opener (the browser).

## Persistence

| What | Where |
|---|---|
| Tabs (cwd, name, colour, pin, agent) + selection, every window's | `~/Library/Application Support/Overterm/session.json` (1 s debounced + on quit; the first window at the top level, the others in `otherWindows`) |
| Shell panes' text (the last lines, with their colours) | `…/Overterm/scrollback/<uuid>.txt`, named in session.json; the autosave's copy every 30 s, a few changed panes a round, then the final one at quit or window close |
| Snippets | `…/Overterm/snippets.json` |
| Sidebar/changes visible, sidebar panel, changes scope | `UserDefaults` (`sidebarVisible`, `diffVisible`, `sidebarPanel`, `diffScope`) |
| The app files open in | `UserDefaults` (`openWithApp`, a bundle id) |
| Files dropped as promises (Photos, Safari) | `~/Library/Caches/io.github.overcraft-hq.overterm/Drops/<uuid>/` (`AppEnvironment.dropsDirectory`) |
| Divider positions | `UserDefaults` split autosave (`OvertermColumns.v5`; a later window's `OvertermColumns.v5.window<n>`) |

Bundle id `io.github.overcraft-hq.overterm`.

### Scrollback restore

libghostty can't feed output into a surface, so a restored pane runs a
launcher (`Scrollback.launcher`, in the temporary directory — Ghostty runs
the command through `bash -c`, and "Application Support" has a space) named
after the shell: Ghostty picks its shell integration by that name. The
launcher clears login(1)'s fresh "Last login", prints the saved file, deletes
it, and `exec -a -zsh`s the real shell; the integration's environment (ZDOTDIR
for zsh) passes through, so OSC 7 and prompt marks keep working. bash's
integration comes through its arguments: Ghostty starts the launcher named
`bash` with `--posix` and `ENV` naming its script, and the launcher passes
both on (its own bash reads no `ENV`). Apple's /bin/bash, which Ghostty never
integrates, and shells it knows nothing of get a launcher named
`restore-<shell>` (`Scrollback.launcherName`), so nothing is integrated, as
without one; elvish and nushell, integrated by a name the launcher can't
stand in for, get none. Agent tabs aren't saved: their conversation resumes
(`claude --continue`) instead.

The text keeps its colours. libghostty 1.4 reads only plain text, but its
`write_screen_file:open,vt` binding writes the screen and scrollback through
its own formatter (SGR and hyperlinks) to a 0600 file in a folder of its
own, and asks to open it — synchronously, inside the call. `TerminalView.
styledScrollbackText` sets `catchesScreenFile`; `GhosttyRuntime`'s
`OPEN_URL` hands it the path instead of opening it; the file is read and
deleted with its folder. Plain text is the fallback. `Scrollback.trimmed`
treats a row of escape sequences alone as blank and drops unstyled trailing
spaces; the launcher resets the style after the text.

The final save runs once, at whichever comes first of the window closing and
the app quitting: after the window closes its terminals are gone, and a later
save would drop the text. Before it, the autosave keeps copies (TERM-G5,
`ScrollbackSnapshots`, `snapshotScrollback`): every 30 s a round reads up to
four of `scrollbackPanes` — the same rule as the final save, so never an
agent's or a Terraform-sensitive pane — those read longest ago first, and
writes a pane's one file over in place only when its text changed. A pane
no longer kept (closed, an agent's now, Terraform printed a secret in it)
has its copy deleted at the next save (`pruneScrollbackSnapshots`, run by
every autosave). The session then names the copies and `scrollbackSavedAt`,
the oldest copy's read time; the final save writes its own files, deletes
the copies and leaves that out. A session read back with it wasn't ended by
a quit: each pane's line under its text is `Scrollback.crashNote` —
"restored from 14:32: Overterm didn't quit cleanly…". The session also keeps
a tab's text size when ⌘+/⌘− moved it off the configured one (`fontSize`,
for every pane) and its zoomed pane (`zoomedPane`). Isolated runs take no
copies on a timer; the `scrollback` scenario asks for its rounds.

**Reopen Closed Tab** (⇧⌘T, File menu; TERM-G4) uses the same path. As a tab
closes (`removeTab` → `rememberClosed`) the window keeps it as a `ClosedTab`
(`Session/ClosedTabs.swift`, the last 10, memory only): the tab as the
session saves it, its island and neighbour, and each pane's text by the
session's rules — shell panes only, never an agent's, never one that printed
Terraform's secrets. Nothing is written until it is reopened: then each text
goes to a scrollback file for the launcher (`ClosedTab.resolved`), and the
tab is rebuilt by `rebuildTab` — the restore's own, with `resumesAgents`
off, so an agent pane comes back a shell. Its line under the text is
`Scrollback.reopenedNote` (`OVERTERM_RESTORE_NOTE`): only the text came
back, nothing that ran. Its island is joined again while it is open and
showing; pinned Kubernetes panes are looked up again as at launch.
