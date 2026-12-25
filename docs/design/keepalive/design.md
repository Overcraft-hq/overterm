# Keeping a pane's programs running across quit, update and crash

Design only: nothing was built or run for it. The code was read at `origin/main` (7126b0be), Ghostty at the pinned
v1.4.0 checkout in `vendor/ghostty`. **[read]** marks what the source says, **[unverified]** what has to be tried;
section 9 is the spike that settles the second kind. Line counts are estimates.

## 1. Summary

| Step | What it gives | What it costs | Ships alone |
|---|---|---|---|
| (a) Quit When Agents Finish | no turn is cut in half by a quit or an update | small; no new process | yes |
| (b) Grace for a closed tab | ⇧⌘T within 30 s returns the running program | medium; the surface is simply not freed yet | yes |
| (c) A holder per pane | programs outlive a quit, an update and a crash | large; five stages behind a setting | stage by stage |

**Recommendation.** Ship (a), then (b). Do the one-day spike before promising (c). Build (c) as Overterm's own small C
executable, `overterm-hold`: one process per pane, which owns the pty and keeps the terminal's state in memory with
**libghostty-vt**, from the same pinned Ghostty. Don't use tmux, dtach, abduco or a raw output ring.

Findings that shape the design:

1. libghostty has no way to take an existing pty, be fed bytes, or be handed a saved terminal state. `ghostty_surface_config_s`
   has only `command`, `env_vars`, `working_directory`, `initial_input` **[read]**. So the surface's child must be an
   attach client, and "replay" means that client printing VT text.
2. Ghostty 1.4 ships `libghostty-vt`: a terminal without a renderer, with a VT formatter, scrollback compression and
   callbacks for query replies. `libghostty-vt.a` (12.6 MB unlinked) already comes out of our build **[read]**.
3. Replaying *raw* output is unsafe. It repeats every terminal query (the surface answers and the answers are typed
   into the program), clipboard write and notification. Replaying *state* repeats none of these.
4. The hardest macOS question isn't survival: `TerraformApplyRun` already outlives the app. It is **which app macOS
   charges for privacy grants** (microphone, Documents, local network) once Overterm has gone. That is unverified and
   can limit the feature.
5. A holder's socket is a new power: whoever connects can read a pane and type into it. "Same uid" is too weak a check,
   because the agents themselves are the same uid.

## 2. How it works today

- `TerminalView.init` calls `ghostty_surface_new`. libghostty opens the pty and forks
  `/usr/bin/login -flp <user> /bin/bash --noprofile --norc -c "exec -l <shell>"` (`Exec.zig`, `execCommand`) **[read]**.
- `TerminalView.close()` calls `ghostty_surface_free`, which sends SIGHUP to `login`'s group and closes the master **[read]**.
- On quit, `AppDelegate.applicationShouldTerminate` asks its questions, then `endRun()` saves the session and closes every
  pane. The next launch starts new shells, prints saved text (never an agent's) and agents *resume their conversation*.
  A turn, build or server that was running is gone. After a crash it is the same, with the autosave's text.
- `ClosedTabs` keeps the last 10 closed tabs' layout and text. The process is gone.
- `Scrollback.launcher` is the useful precedent: a script *named after the shell*, run as the surface's `command`, so
  Ghostty's shell integration still arrives in the environment.
- `TerraformApplyRun` is the precedent for "detached and found again": its own session, a marker (pid + start time +
  executable) written *before* the work starts, a 0700 folder with 0600 files, liveness by all three, reattach at
  launch, "Quit and Let It Finish" on the quit sheet, and a sweep that keeps the live ones. (c) reuses this shape. The
  apply needed no terminal; that is all the extra work here.

## 3. Step (a): Quit When Agents Finish

### What a person sees

**The quit sheet**, when a turn is running:

> **Quit Overterm and close 6 tabs?**
> Claude in "api" and Codex in "web" are in the middle of a turn. Quitting cuts it off; the conversation resumes on the next launch.
> [Quit When Agents Finish] [Quit Now] [Cancel]

- The first button is the default only while a turn runs. With none, today's sheet is unchanged.
- An agent with no progress report is named: "opencode in "docs" doesn't say when it works, so it isn't waited for."
- The first button closes the sheet. A strip chip says **"Quits when 2 agents finish"**; its popover lists them, each
  selecting its tab, with Quit Now and Cancel. The Quit menu item then reads "Quit Now…".
- When the last turn ends, the chip counts down 5 s ("Quitting in 5 s · Cancel") and Overterm quits.
- An agent that *asks something* is in no turn (`AgentTurnAwake.isTurn`), but quitting then loses the question. The wait
  **holds**: "Waiting: Claude in "api" needs you."

**After an update.** Overterm doesn't install itself: `UpdateChecker.download` opens the DMG and the person drags the app
(D-23, issue-tracker#55), or runs `brew upgrade --cask`. Finder won't replace a running app. So the words follow the case:

- DMG downloaded: Settings ▸ About shows "Quit Overterm, then drag the new one to Applications", with **Quit When Agents Finish**.
- The bundle on disk is newer than the one running (after `brew upgrade` or `make install`): a strip chip "2.0.3 is
  installed · Relaunch", with **Relaunch When Agents Finish** and **Relaunch Now**. This case isn't noticed at all today.

### Types and files

- `Sources/OvertermCore/Agents/QuitWhenDone.swift`, pure: `Facts` (turns, asking, silent agents, time since the last
  change) → `.waiting([names])`, `.held(byQuestion:)`, `.settling(until:)`, `.quit`.
- `AgentTurnAwake.swift`: publish `turns` and *which* tabs. It has only counts, and `report` already runs at every event.
- `AppDelegate.swift`: the button. It returns `.terminateCancel` and arms a `QuitWait` (`OvertermShell/QuitWait.swift`),
  which later calls `NSApp.terminate(nil)`. **Not** `.terminateLater`: that keeps AppKit in a modal run loop, fine for
  the 3 s of `stopTickedThenQuit` but not for twenty minutes in which the person works on.
- `Updates.swift`: `installedVersion`, from the Info.plist *on disk* (`Bundle.main` caches), read when the app becomes
  active, never by polling.
- `Relauncher`: a `/bin/sh` in its own session waits for our pid (and start time) to go, then runs `open <bundle path>`.
- Strip chip beside `SuspendedChip`; `SettingsPage.swift`; `MainMenu.swift`; a `KeyCommands` entry without a default key.

### States and failures

| Case | Behaviour |
|---|---|
| A queued prompt would start the next turn | `PromptQueue` is held during the wait, and the sheet says so; it is saved in the session anyway |
| The person starts a new turn while waiting | it is waited for too; the chip's count moves |
| Progress ends for a second between tool calls | 5 s of settling; a new turn cancels the countdown |
| An agent works for ever | no time limit: the chip shows since when, and Quit Now is there |
| Unsaved files, a terraform write, Activity's suspended processes | asked **first**, before arming, and checked again at the end. Anything new cancels the quit and shows its sheet: never lost silently |
| Log out, restart or shut down | never offered: `.terminateCancel` would block the logout. Read from the quit Apple event's reason **[unverified]** |
| The Mac would sleep | `AgentTurnAwake` holds it awake during a turn already |
| Closing the last window | same sheet, since it quits |

"Closing always asks" stands: the armed quit *is* the answer to the question, and the chip keeps it visible and revocable.

### Tests and size

Unit: `QuitWhenDoneTests` (every row), `AgentTurnAwakeTests` (names), `UpdatesTests` (plist newer, older, missing).
E2E `quitWhenDone`: a stand-in agent sends OSC 9;4; the sheet's buttons; arm; the chip; progress ends; the final call is
recorded, not made; Cancel; a question holds it; a new unsaved file stops it. Pictures in light and dark.

- **a1**: the quit sheet, wait and chip, about 450 lines with tests.
- **a2**: "a newer one is installed", Relaunch, and the About page's words, about 250 lines.

## 4. Step (b): a closed tab kept for a short grace

### What a person sees

The close sheet still always asks, and now says what is true:

> **Close "api"?**
> Still running: Claude in "api". It keeps running for 30 seconds: ⇧⌘T brings it back. Then it is ended.
> [Close Tab] [End Now] [Cancel]

- **End Now** is needed: people also close a tab *to stop* an agent. It appears only when something runs. An idle shell
  closes at once, as today.
- After Close Tab, a strip chip reads **"1 closed · 0:24"**. Its popover lists each with **Reopen** and **End Now**.
- ⇧⌘T during the grace returns the same tab: same process, scrollback, splits and island. No "restored" line. After the
  grace it does what it does today: a new shell with the text. The menu title stays Reopen Closed Tab.

### How

Don't free the surface. `removeTab` splits in two:

- `withdraw(tab)`, at once: out of `TabStore` and the hosts, its notification withdrawn, its browser pages put aside,
  panes `setVisible(false)`. libghostty keeps reading the pty of a hidden surface.
- `finish(tab)`, when the grace ends, on End Now, or when the window closes: what `removeTab` does today, *including*
  `retireForLeftBehind`, `pane.close()` (which revokes the bridge token and removes the MCP config),
  `AgentToolGate`/`MCPCallLog.forget` and `rememberClosed`.

Types: `ClosedTabs.swift` gains `ClosingTab` (the live `Tab`, its `ClosedTab` for later, the deadline, the sheet's
survivor answers) and the pure `GraceClock` (monotonic time). `TerminalWindowController+ClosedTabs.swift` pops a closing
tab before a closed one. The setting is `general.closeGrace` (seconds, default 30, 0 off, at most 300).

### What must keep holding

- **Left Behind.** Everything in it asks "is this tag a live pane?". Closing panes stay in `activityContext` as panes,
  marked `closing`, so nothing is retired during the grace. The close sheet's ticked survivors are stopped at `finish`,
  not at the press, or a reopened tab would come back with its server killed.
- **Whole-app questions.** `needsCloseConfirmation`, the terraform guards, `AgentTurnAwake.turns` and the quit sheet read
  `store.tabs`. They need one accessor, `livePanes` (store and closing); searching for `store.tabs` is this step's main risk.
  A quit ends closing tabs at once and names them.
- **Agents.** A closing agent keeps its tools. A write it asks for is *refused* ("its tab was closed"), not shown: there is
  no tab to show it on. Its marks are kept silently and applied on Reopen.
- **No grace** for: a tab whose close went through the terraform guard; the last tab of a window (closing it closes the
  window); the window's or the app's own close; a tab closed because its worktree is being removed; a shell that exited itself.
- **A suspended tab** stays suspended and is resumed at `finish`, as `TerminalView.close()` does now.
- **Memory**: at most 5 closing tabs. A sixth ends the oldest.
- An agent container's `lastClosed` (which stops the container) fires at `finish`.

### Failures

The program exits during the grace: the entry becomes an ordinary closed tab. The island has gone: placed as Reopen does
today. The Mac sleeps: the clock doesn't run. Overterm crashes: as any pane does today.

### Tests and size

Unit: `ClosedTabsTests` (order, limit, expiry, End Now), `LeftBehindTests` (a closing tag is live), close-sheet words.
E2E, extending `reopenClosedTabChecks`: a counter keeps running through close and reopen with the **same pid**; after a
shortened grace the pid is gone; End Now; the last tab; a ticked survivor lives until the end of the grace.

- **b1**: the split of `removeTab`, the grace, ⇧⌘T, the sheet's words; about 500 lines with tests.
- **b2**: the chip and popover, about 200 lines.

When (c) lands, (b) needs no holder. For held panes the same grace could later survive a crash; not proposed now.

## 5. Step (c): approaches compared

| | 1. Existing tool | 2. Own holder, raw ring | 3. Own holder, terminal state | 4. Patch libghostty to adopt a pty |
|---|---|---|---|---|
| How | `tmux new -A`, `dtach -A`, `abduco -A` or zmx as the surface's command | holder keeps the last N MB of output and prints it on attach | holder runs libghostty-vt over the output and prints the *state* on attach | holder keeps a duplicate of the master; the surface reads the pty itself |
| Screen after attach | tmux: its own redraw. dtach, abduco: a forced redraw only, no history | wrong once the ring has cut a sequence or a mode; alternate-screen programs need a forced redraw | whole: both screens, modes, scrollback | whole if the app saved state; **lost in a crash**, since only the app was parsing |
| Side effects of replay | none | queries answered into the program, OSC 52, notifications, titles, bells again | none | none |
| Ghostty features | tmux replaces the terminal: its own `TERM`, scrollback and key handling; progress, prompt marks, kitty keys and images reduced or needing passthrough | all | all while attached; images and prompt marks may be lost by a replay | all |
| Bytes pass twice | yes | yes | yes, and are parsed twice | no |
| Dependency | not on macOS by default; the user's config; another licence to ship (dtach is GPL) | none | `libghostty-vt.a`, already pinned | a patch carried over every Ghostty release |
| Private socket, ownership, census facts | the tool's own; tmux deliberately accepts any client of the user | ours | ours | ours |
| Verdict | good as something users run; not as our base | rejected | **recommended** | rejected now; worth proposing upstream |

[zmx](https://github.com/neurosnap/zmx) is the closest existing tool: a daemon per session, MIT, macOS and Linux, and by
secondary descriptions built on libghostty-vt. It shows that approach 3 works, and its commits point at the same
problems (queries answered again after a detach, the cursor's style on reattach); read it before c1. It doesn't fit as
the base: Overterm needs its own peer check, the census facts, and to choose what is ended.
[shpool](https://github.com/shell-pool/shpool) likewise keeps a rendered copy of the terminal; dtach and abduco don't.

**One holder per pane, not one daemon.** A holder's crash loses one pane. Versions can differ per pane, so an update never
has to migrate anything. It has no list to keep. The cost is a small process per held pane.

## 6. Step (c): the design

### 6.1 Processes

```
Overterm ── login ── attach client (named after the shell)     the surface's pty: raw bytes only
   │                      │ data socket
   │ control socket       ▼
   └────────────► overterm-hold (own session, parent launchd) ── inner pty ── login ── zsh ── claude …
                     libghostty-vt state, memory only
```

- `overterm-hold` is a **C** executable (SwiftPM C target) linked with `libghostty-vt.a`. C, because it must fork,
  `setsid` and `TIOCSCTTY`, which Swift can't do after a fork; because it should load nothing from the bundle (no Swift
  back-deployment library); and because it should stay small.
- The same binary is the attach client. As with `Scrollback.launcher`, the surface's `command` is a link **named after the
  shell**, so Ghostty puts its integration into the environment (`ZDOTDIR`, `XDG_DATA_DIRS`, bash's `ENV` and `--posix`).
  The client hands its arguments, environment and folder to the holder it starts. A shell the launcher can't front
  (`elvish`, `nu`, a path with a space) isn't held, and its header says so.
- The holder runs the inner side through `/usr/bin/login -flp`, as Ghostty does. This keeps `getlogin`, "Last login", and
  above all the census's idea that a pane's root is a `login`. The outer `login` prints its own line first; the client
  clears it, as the launcher does.
- Passing the environment over the inherited descriptor keeps it out of argv and off the disk.

### 6.2 Protocol

One unix socket per holder. Frames are `u8 type, u8 flags, u16 zero, u32 length`, at most 1 MB. Unknown types are skipped.

- **Control** (the app): `HELLO` (protocol min and max, holder version), `FACTS` (inner `login` pid and start, tty device,
  size, exited or not, bytes held), `TICKET`, `SETNOTE`/`GETNOTE`, `STATE` (at a prompt, password, progress, title), `END`, `EXIT`.
- **Data** (the client): a ticket, then `SIZE`, `IN`, `OUT`, `EXIT`.
- **The note** is up to 64 KB that the holder stores without reading: what a relaunched Overterm needs and must not write to
  disk or can't work out again. That is the pane's tag, bridge token, `terraformSensitive`, sandbox and guard facts, the
  Kubernetes pin and its file, and the agent's resume id.

Flow control: attached, the holder stops reading the inner pty when 1 MB waits for the client, so `yes` is slowed as on
any terminal. Detached, it always reads, and only the state grows, up to its cap.

### 6.3 The screen on attach

The holder feeds every byte to one `GhosttyTerminal`. On attach it applies the new size, prints the state, then goes live.

1. **Primary screen and scrollback**, then the **alternate screen** if it is showing. The C formatter prints only the
   *active* screen **[read]**. While vim or an agent's full-screen view is up, the holder encodes a snapshot, decodes it into
   a second terminal, writes `CSI ? 1049 l` to that one and formats it for the primary screen; then it formats the live
   terminal, whose modes include 1049. This uses only public C functions **[unverified]**.
2. Extras: modes, tab stops, scrolling region, folder, keyboard modes, cursor, SGR, kitty keyboard, charsets. **Not the
   palette**: the formatter writes all 256 colours as OSC 4, which would pin the old theme's.
3. Added by us, because the formatter leaves them out: the title, the cursor's style, and the parser's unfinished input
   (`ghostty_terminal_continuation_*`), so attaching in the middle of a sequence or a UTF-8 character isn't broken.
4. Not carried: kitty images, OSC 133 marks, the kitty keyboard *stack* below its top entry, a synchronized-output hold.
   Consequences: the scroll map and `CommandLedger` start empty, and `ghostty_surface_needs_confirm_quit` thinks an idle
   held shell is busy, because it asks for a prompt mark. For held panes the app asks the holder
   (`GHOSTTY_TERMINAL_DATA_CURSOR_AT_PROMPT`).

The **snapshot** format isn't used between versions: `snapshot.h` says version 1 has no compatibility guarantee **[read]**.
VT text has no version problem, and the holder both writes and reads its own snapshot.

**Bounds.** Scrollback cap 10 MB a pane by default (`GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES`; the surface's own default is
50 MB), compressed when idle with `ghostty_terminal_compress`; kitty image storage 0; continuation 1 MB; socket buffers
2 MB. The replay is streamed, never built whole. Worst case is about 15 MB for a full pane; a usual one is perhaps 2–4 MB
**[unverified]**.

**Size.** Two sizes would fight, so there is **one data client at a time**. Detached, the inner pty keeps its last size,
since shrinking to 80×24 would reflow a TUI. On attach the new size goes to the VT state first and then the pty; the kernel
sends SIGWINCH and a full-screen program redraws, which also mends anything the replay got wrong.

**Queries.** Attached, the surface answers and the holder's own reply callback is off. Detached, the holder answers (DA, DSR,
size, colours as last known), or a program that asks would hang. A query sent in the instant of a detach may go unanswered;
the program's own timeout covers that.

### 6.4 Terminal behaviour through two ptys

| Matter | Today | Held |
|---|---|---|
| ⌃C, ⌃Z, job control | the pty's line discipline | the outer pty is raw, so the byte reaches the inner pty, whose discipline makes the signal. Unchanged for the program |
| Resize | `TIOCSWINSZ` by libghostty | the client's SIGWINCH → `SIZE`, with pixels → `TIOCSWINSZ` on the inner one |
| Password prompts | libghostty polls the *outer* termios every 200 ms (canonical, no echo) and says `SECURE_INPUT` **[read]** | the outer one is always raw: **secure keyboard entry would silently stop working**. The holder polls the inner termios and sends `STATE`; the app sets `passwordPrompt` itself. Blocks c2 |
| Foreground group | `ghostty_surface_foreground_pid` | gives the *client's* group. `TerminalView.foregroundGroup`, and the two direct calls there (image paste, drops), go to `ProcessInspector.foregroundGroup(of: login)` |
| Tty | `ghostty_surface_tty_name` | the holder's `FACTS` |
| Exit | the surface sees `login` end; Ghostty notes its exit code detection doesn't work on macOS | `EXIT` carries the inner status. Because `command` is set, Ghostty forces `wait-after-command` and prints "Press any key"; the app must handle `GHOSTTY_ACTION_SHOW_CHILD_EXITED` (it doesn't today) so that `exit` still closes silently |
| Closing | SIGHUP to `login`'s group | the app sends `END`: SIGHUP and SIGCONT to the inner group, then the master closes, SIGKILL after 5 s. The client's end **without** `END` means *detach*: this rule is what survives a crash |

### 6.5 Environment, token and port

An environment can't be changed after the start, and it holds `OVERTERM_MCP_URL`, `OVERTERM_HOOK_URL`, `OVERTERM_MCP_CONFIG` (a file
naming the port), `OVERTERM_MCP_TOKEN`, `OVERTERM_TAB_ID` and `OVERTERM_RUN`. Today the port is random, tokens live in memory and
`BrowserBridge.start()` deletes the config folder **[read]**. So:

- **Tag**: `TerminalView.processTag` becomes an init parameter, so a reattached pane keeps its own.
- **Token**: from the holder's note into `PaneTokens.adopt(tag:token:)`. Never on disk.
- **Port**: written to the support folder (a number, no secret) and asked for again. Config files are rewritten for held tags.
  A call naming an unknown session already gets a 404, on which an MCP client starts again. Whether a running Claude Code
  or Codex does so after minutes of refused connections is **[unverified]**.
- **The port while the app is gone**: another process, even another user's, could listen there and be sent the token by a
  hook. The remedy is for each holder to keep the port *bound but not listening*, so nobody else gets it and calls fail
  fast. `BridgeServer` already sets `allowLocalEndpointReuse`; whether `NWListener` can bind beside such a socket is
  **[unverified]**. If not, the bridge takes a listening descriptor through SwiftNIO, already a dependency. If the old port
  can't be had, held tokens are revoked and the pane says "Overterm's tools need a new tab".
- Hooks exit 0 whatever happens (`AgentHooks.command`), so an agent isn't blocked while the app is away.

### 6.6 Everything that assumes the shell is the app's child

| Assumption | Where | Change |
|---|---|---|
| The n-th unclaimed `login` child is the n-th surface's | `SurfaceProcesses` | an entry gets `transport` (the outer `login`, paired as now and counted as claimed) and `root` (the inner one, by pid and start from the holder). Every accessor answers `root`: an improvement, since it isn't guessed from order |
| Helpers are the app's children that aren't `login` | `ActivitySampler.helpers`, `ProcessSignals` step 3 | the client sits under the outer `login`, so it isn't one. Holders are launchd's children: registered in `ActivityHelperGroups` so Activity refuses to signal them |
| A pane's tree is its `login`'s descendants | `ActivityPaneSet`, Tab Info, pills, usage | works with `root` and the inner tty. The holder is *above* `login`, so never in the set |
| **Suspend Tab** | `TabSuspension` | unchanged: only the inner tree stops. Before a detach the tab is resumed, as `close()` does now; otherwise nothing could say it is stopped |
| **Left Behind** | `LeftBehind.sign` | held trees carry a dead run's `OVERTERM_RUN`, so today they'd be `.earlierRun`, *certain*, and a bulk Stop would end them. Rule: a process under a live holder is never left behind. Same for `RunLeftovers`, `WorktreeProcesses.exclusion` and the check 10 s after launch, which must wait for adoption |
| Removing a worktree | `WorktreeProcesses`, `DiskReclaim` | held panes not attached still count as "runs here" |
| **Terraform guards** | `TerraformCloseGuard`, `TerraformPaneMonitor` | the monitor works by the root pid. A quit that keeps running doesn't cut an apply off, so the write question changes to "it keeps running" for held panes. `terraformSensitive` travels in the note. The guard rules are on the agent's command line and stay |
| **Sandbox launches** | `AgentSandbox` | the limits are the agent's own process's and survive. The header chip's facts come from the note. Holder sockets are added to the denied paths |
| Agent containers | `AgentContainerPanes`, `sweepAtLaunch` | a detach must not fire `lastClosed`. The sweep is by worktree and record, so it leaves them alone **[read]** |
| Pinned Kubernetes tabs | `KubeTerminalFiles.prepare` | files are named by Overterm's pid and removed once it is gone: a held tab's `KUBECONFIG` would vanish and kubectl would use another context. The sweep must skip files a holder's note names |
| **Session restore** | `SessionState`, `rebuildTab` | an optional `heldPanes` (ids) beside `paneAgents`. If the id answers, attach and type nothing. If not, today's restore. Older versions ignore the key |
| **Wake locks** | `AgentTurnAwake` | the assertion dies with the app, so the Mac may sleep while a held agent works (D-5) |
| **Usage** | the agents' logs; Activity | the logs are unaffected. Activity's history starts again; "responsible" may be unread |
| Ports, forwards, proxies | `KubeForwards`, `DockerSSH`, `DockerDomains`, `SSHTunnel` | the app's helpers still end at quit. A held program using one loses it, and the quit sheet names running forwards as it does now |
| Prompt queue, Inbox, notifications | in the app | nothing is sent and nobody is told while the app is away. An agent that asks waits. After the relaunch the screen is read and the Inbox shows it |

### 6.7 What a person sees

**The setting** Settings ▸ Terminal ▸ **Keep running after Overterm quits**: Off, Agents, or Everything that runs. It applies
to panes opened from then on. A pane that isn't held says so in Tab Info.

**The quit sheet**, when held panes run something:

> **Quit Overterm?**
> 2 keep running without it: Claude in "api" (working), the server in "web". They're back in their tabs when you open Overterm.
> 4 idle shells close.
> [Quit and Keep Running] [Quit and End Everything] [Cancel]

- With (a), Quit When Agents Finish stays only for turns in panes that aren't held.
- An **idle shell is never held** (at its prompt, no jobs): today's restore serves it, and nothing invisible collects.
- **Relaunch**: tabs come back with the program still there and the screen as it was. A quiet header line for the first
  minute: "Kept running while Overterm was closed, 14:02–14:31."
- **After a crash**: the same, and nothing had to be chosen beforehand. This is the largest gain. Idle shells also survive a
  crash, for 10 minutes.
- **The program ended while Overterm was away**: the tab shows its last screen with "ended at 14:20, exit 0". The holder
  waits for this up to 24 h, then goes.
- **Finding and ending everything held**: Activity gets a "Kept running" group (pane, agent, folder, since when, memory) with
  Open, End… and End All…. The `overterm` command gets `overterm held` and `overterm held end <id>|--all`, which work without
  the app. Both come *before* the feature is on by default.
- **Time limit**: with no Overterm attached for 3 days, a holder ends its pane as a close does (D-3).

### 6.8 Privacy and security

- **Screen content is only in memory**, never on disk; the marker beside the socket holds pid, start time, executable and
  protocol, no title or folder. macOS may swap memory (encrypted). `RLIMIT_CORE` is 0. The rule that an agent's or a
  Terraform-sensitive pane's text is never *saved* holds; what is new is that it lives in memory after a quit, which the
  setting's help must say.
- **Socket**: a 0700 folder `Held` in the support folder, sockets 0600, names of 8 characters because `sun_path` is 104 bytes. If
  the path is too long, a 0700 folder under `/tmp`, touched daily against cleaners. Not `$TMPDIR`: a holder may live for
  days, and temporary folders are cleaned.
- **Who may connect**: `getpeereid` equal to our uid is needed but **not enough**. An agent in pane A is the same uid, and could
  read pane B or type into it; today it can't type into another pane. So the control connection also requires the peer's
  audit token (`LOCAL_PEERTOKEN`) to be Overterm by its code signature. The data client presents a one-use ticket, valid 5 s,
  that the app fetched.
- **The gap**: releases and local builds are signed ad hoc (`make-app.sh`) unless `SIGN_IDENTITY` is set. An ad-hoc signature
  changes with every build and proves nothing, so the check falls back to the peer's executable path, which stops accidents,
  not a determined program. A real boundary waits for the signing decision (D-23).
- `overterm held` can list and end, never read or type. Ending is a power the user's processes have already.
- A holder accepts one app at a time; a second gets "attached elsewhere".

### 6.9 Versions

- A running holder is **never replaced**. It lives with the version it started with until its pane ends.
- Protocol 1 is frozen: an app speaks every version from 1 up. A change adds a frame type and never alters one.
- An app that can't speak to a holder (after a downgrade) shows "kept by a newer Overterm" with End, by the marker's
  identity. A version from *before* the feature doesn't see holders at all; the 3-day limit is the net.
- **The binary**: replacing the bundle is safe if files are *new*. `make install` (`rm -rf`, `cp -R`), Finder and Homebrew make new
  ones, and a running process keeps the old file. Writing into an executable in place is what invalidates its signature
  ([Apple](https://developer.apple.com/documentation/security/updating-mac-software)). But then the holder's path no longer exists
  and signature lookups on it fail. So the holder runs from a **copy**: `<support>/Holder/<hash>/overterm-hold`, written to a
  temporary name and renamed, removed when nothing runs from it. This is why it must be one self-contained file.
- `GHOSTTY_RESOURCES_DIR`, `TERMINFO` and the `overterm` command on `PATH` still point into the bundle. An update keeps the path;
  moving the app breaks them.

### 6.10 macOS facts

- **Survival**: a process in its own session isn't hung up when the app goes. The detached apply relies on this and a
  scenario covers it with a "crash" **[read]**. The difference here is living for days.
- **Log out, restart, shut down** end everything. That is right; the holder passes SIGTERM on as SIGHUP to its pane and
  exits, and the next launch restores as today. The quit sheet must not promise otherwise when the quit is part of a logout.
- **launchd**: no LaunchAgent. An agent starting holders would survive no better, need installing and removing, and show in
  Login Items. The one reason to revisit it is the next point.
- **Privacy grants**: macOS charges a terminal's programs to the terminal (the comment in `make-app.sh` on Claude Code's
  microphone). Apple [distinguishes](https://developer.apple.com/forums/thread/731504) responsible *code* from a responsible
  *process*, and code can be responsible with its process gone; nothing found says what happens to the children of an app that
  quit. Risks: a held agent loses `~/Documents` or the microphone, or macOS asks in the name of `overterm-hold`. A search result
  describes such a failure for a Claude Code background pty host; its page couldn't be opened. A pane may need a new tab
  to regain a grant even after Overterm is back. **[unverified: the most important check]**
- **Ad-hoc signing** already loses grants at each build, so an ad-hoc *update* may change what a held pane may do half-way.

### 6.11 Failures

| Failure | Behaviour |
|---|---|
| The holder can't start (no copy, no socket, too many processes) | the client `exec`s the shell itself: a normal pane, "not kept running" in Tab Info. Opening a tab never fails because of this |
| The holder crashes | the inner master closes, the kernel hangs the pane up, the client says "its holder ended"; ⇧⌘T gives a new shell. One pane |
| The app dies between starting a holder and saving the session | the marker is written before the inner fork; at launch a holder in no session opens in a tab of its own |
| The app hangs | the client doesn't depend on it; the holder slows the program at 1 MB, as a pty does now |
| Two Overterms on one support folder | the first attached wins |
| A stale socket or marker | pid, start time and executable don't match: removed, never signalled |
| The disk is full | nothing here writes while running |
| An isolated run or test ends | `endRun` sends `END` to its own holders. A holder also ends 5 s after an isolated app disconnects unless the scenario asked it to stay, so none leaks |

### 6.12 Files

New: `Sources/OvertermHold/` (C: `main`, `pty`, `state`, `frames`, `peer`); `Sources/OvertermCore/Hold/` (`HoldFrame`, `HoldMarker`,
`HoldPolicy`, pure); `Sources/Overterm/Hold/` (`HoldClient`, `HeldPanes` — the registry — and `HoldInstall`, the copy);
`Sources/OvertermShell/Session/TerminalWindowController+Held.swift`; `OvertermCLIKit` (`held`).
Changed: `TerminalView`, `GhosttyRuntime` (child exited), `SurfaceProcesses`, `ActivityContext`, `LeftBehind`, `WorktreeProcesses`,
`RunLeftovers`, `BrowserBridge`, `SessionState`, `AppDelegate` (`endRun`), `KubeTerminalFiles`, `AgentSandbox`, `SettingsSchema`,
`AppEnvironment` (two folders), `Package.swift`, `build-ghosttykit.sh` (keep `libghostty-vt.a` and its headers), `make-app.sh`, and
Acknowledgements, checked for whatever libghostty-vt links.

### 6.13 Tests

- **Unit**: frames (truncated, oversized, unknown); marker liveness, as `TerraformApplyMarker`'s; `HoldPolicy` (what is held, when it
  ends); `SurfaceProcesses` with a transport and a root; Left Behind under a holder; session files with and without `heldPanes`;
  the Kubernetes sweep; `PaneTokens.adopt`.
- **Holder integration**, the real binary without the app: a script's state printed into a second libghostty-vt terminal must be
  **equal** to the first (cells, cursor, modes). Cases: scrollback, alternate screen, wide characters, a cut sequence, origin
  mode, a scrolling region. Also resize, exit code, `END`, a wrong peer, a used ticket, and a replay containing no query.
- **E2E `keepRunning`**: same pid across a simulated crash (the app side dropped without `END`, as `terraformApply` does) and
  reattach; vim's screen; ⌃C and ⌃Z; password prompt; Suspend; the quit sheet; ended while away; a held terraform stand-in; the
  bridge answering with the old token; Left Behind silent. Pictures in light and dark.
- **The existing scenarios run once with every pane held**, for c2. This is the best test of transparency.
- **Performance** (the lead's): bulk output, key-to-echo time, memory at 10 and 40 panes, against unheld ones.

### 6.14 Stages

| Stage | Ships | Size |
|---|---|---|
| **c0** | the spike (section 9); no product code | one day |
| **c1** | `overterm-hold`, its protocol and tests; in the bundle, used by nothing | about 1,500 lines of C, 900 of tests |
| **c2** | panes through a holder behind an experimental setting; the holder **ends with the app**. Transparency: census, foreground, password, exit, Suspend | about 1,200 with tests |
| **c3** | surviving a crash and relaunch: markers, adoption, session, token and port, Left Behind, Kubernetes files. Activity's group and `overterm held` | about 1,500 with tests |
| **c4** | the quit sheet, the setting, ended-while-away, the time limit, version checks and the binary's copy | about 900 with tests |
| **c5** | on for agents by default, after a release or two in use | small |

Each stage can be released, and stopping after any leaves a working app. c2 alone gives a person nothing, but it carries the
risk, so it should live in real use before c3.

## 7. If (c) is not built

(a), (b) and the existing resume cover most of the pain: an agent's *conversation* already survives; what is lost is a running turn
and child processes. A cheap addition is a "Start in tmux" option for shell tabs whose user has tmux. It is honest about being
tmux, but the tmux server's shells are "detached on purpose" to the census, so Tab Info and Suspend would not see them.

## 8. Decisions only the owner can make

| | Question | Recommendation |
|---|---|---|
| **D-1** | Build (c) at all, given its size and the macOS risk? | Ship (a) and (b), run the spike, then decide |
| **D-2** | What may be kept: agents, or everything that runs? | Agents first; "Everything" as a choice; never idle shells |
| **D-3** | How long may something run with no Overterm? | 3 days, then ended as a close does; a setting |
| **D-4** | After a crash, keep without having asked? | Yes, where the setting is on: that is the point |
| **D-5** | May a held agent keep the Mac awake after a quit? | No. Quitting Overterm should let the Mac sleep |
| **D-6** | Ship (c) while releases are ad-hoc signed, so another program of the user could impersonate the app to a holder? | Experimental: yes, said in the setting's help. On by default: only after signing (D-23) |
| **D-7** | Screen content in memory after a quit, Terraform-sensitive panes included? | Yes, memory only; add "End, don't keep" for sensitive panes if you want it stricter |
| **D-8** | The quit sheet's default button in (a) and in (c)? | (a): Quit When Agents Finish while a turn runs. (c): Quit and Keep Running |
| **D-9** | The grace in (b): how long, and does the program *run* or stand *stopped*? | 30 s, running. Stopping breaks network calls, and End Now covers "stop it" |
| **D-10** | A permanent sign outside the app (a menu bar item) while something is held? | Not at first: `overterm held`, the quit sheet's words and the time limit. Reconsider if anyone is surprised |

## 9. Unverified, and a one-day spike

A throwaway C program of about 300 lines and a hand-made signed test app; no change in the repository.

| # | Question | How | If it fails |
|---|---|---|---|
| 1 | **Privacy grants after the app quits** | a test app with a microphone and Documents grant starts a detached child. Read `responsibility_get_pid_responsible_for_pid` (`ProcessResponsibility` uses it) and try both accesses: app alive, quit, relaunched, replaced; ad hoc and signed | hold only panes that need no grant, or have the holder disclaim responsibility and be granted by itself. This can stop (c) |
| 2 | Does the formatter's output rebuild the screen? | Claude Code, Codex, vim, htop and a long scrollback; print the state into a second terminal and compare; time it at 10 MB | patch or propose upstream; or rely on SIGWINCH for the alternate screen |
| 3 | The primary screen while the alternate shows | the snapshot, decode, `1049 l`, format route in 6.3 | keep the primary screen's text at the moment of the switch |
| 4 | Speed through two ptys and a second parser | `cat` of 200 MB, `yes`, key-to-echo, held and not | larger buffers; parse in the holder lazily |
| 5 | Shell integration and `login` through the client | zsh, fish, Homebrew bash: folder reports, prompt marks, `getlogin`, exit status | the holder starts the shell without the inner `login`; the census learns a new root |
| 6 | Agents finding the bridge again | stop the bridge for 10 minutes, start it on the same port and token, then ask Claude Code and Codex for a tool | say "restart the agent for Overterm's tools" |
| 7 | `NWListener` beside a bound, silent socket | 20 lines | hand over a listening descriptor through SwiftNIO |
| 8 | Survival for hours | quit from the Dock, Force Quit, crash, `brew upgrade`, Finder's replace, sleep, memory pressure | a LaunchAgent as the holders' parent |
| 9 | Memory per holder | a fresh pane, a full one, forty | a lower cap |
| 10 | The quit reason at log out (for step (a)) | print the Apple event's attributes | don't offer the wait when the reason is unknown |

Order: 1, 2, 5, 4, then the rest. **Go** if 1 keeps Documents access after a relaunch at least, 2 is right for the agents'
screens, and 4 stays within twice the time and 2 ms a key. Otherwise stop at (a) and (b).

## 10. Sources

Ghostty v1.4.0: `include/ghostty.h`, `include/ghostty/vt/{terminal,formatter,snapshot}.h`, `src/termio/Exec.zig`,
`src/termio/shell_integration.zig`, `src/apprt/embedded.zig`, `src/Surface.zig`, `src/terminal/formatter.zig`.
Public pages: [zmx](https://github.com/neurosnap/zmx), [shpool](https://github.com/shell-pool/shpool),
[Updating Mac Software](https://developer.apple.com/documentation/security/updating-mac-software),
[What is a responsible process?](https://developer.apple.com/forums/thread/731504),
[The curious case of the responsible process](https://www.qt.io/blog/the-curious-case-of-the-responsible-process).
The zmx, shpool, Apple update and Qt pages were known mainly from search summaries, not read in full.
