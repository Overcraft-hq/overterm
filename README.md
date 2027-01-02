<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-on-dark.png">
    <img alt="overterm" src="docs/assets/banner-on-light.png" width="640">
  </picture>
</p>

<p align="center">
  <b>A macOS terminal for working with agents.</b><br>
  Several worktrees at once, an agent in each, and a window that tells you which one needs you.
</p>

<p align="center">
  <img alt="macOS 15.4+" src="https://img.shields.io/badge/macOS-15.4%2B-1d1d1f">
  <img alt="Apple silicon" src="https://img.shields.io/badge/Apple%20silicon-arm64-1d1d1f">
  <img alt="Swift 6.4" src="https://img.shields.io/badge/Swift-6.4-f05138">
  <img alt="libghostty v1.4.0" src="https://img.shields.io/badge/libghostty-v1.4.0-2bb35d">
</p>

> [!IMPORTANT]
> **Overterm isn't notarized.** It is signed ad hoc, not with an Apple Developer
> ID, so macOS blocks the first open — from the DMG and from Homebrew alike.
> Open it once and choose **Done**, then **System Settings → Privacy & Security
> → Open Anyway** (right-click → Open no longer gets past this check on macOS
> 15), or run `xattr -dr com.apple.quarantine /Applications/Overterm.app`.
> Each update is a new app to macOS, so a permission such as the microphone may
> be asked for again. [The first open, step by step](#the-first-open).

<p align="center">
  <img alt="Tabs marked done, working, waiting and failed; the changes pane beside the terminal" src="docs/assets/screenshot-window.png" width="900">
</p>

The terminal is [libghostty](https://github.com/ghostty-org/ghostty) inside a
Swift/AppKit app, so your `~/.config/ghostty/config` — font, theme, keybinds —
applies as it is. Everything around it is built for one thing: keeping five or
ten agent sessions straight. Each tab says what it is and what it wants —
**working**, **done**, **failed**, **needs you** — in the strip, in a
notification and on the Dock. Claude Code, Codex, opencode, pi and Gemini CLI
are built in: started, resumed and recognised, Gemini's and pi's own
notifications turned on for the launch, and a question on screen from one
that says nothing (opencode) still marks its tab.

---

## What's in it

<table>
  <tr>
    <td width="50%"><img alt="A branch reviewed side by side" src="docs/assets/screenshot-review.png"></td>
    <td>
      <h3>Review <kbd>⇧⌘R</kbd></h3>
      A branch, some commits, what isn't committed yet, or a pull request
      (through your <code>gh</code>) in a tab of its own — the files on the left,
      each diff <b>side by side</b> or unified, viewed marks, and
      <code>j</code>/<code>k</code>, <code>n</code>/<code>p</code>, <code>v</code>
      to move through it. Full screen, it is the whole screen.
    </td>
  </tr>
  <tr>
    <td><img alt="A request sent, its response and its tests" src="docs/assets/screenshot-api.png"></td>
    <td>
      <h3>API testing — Bruno's files <kbd>⌥⌘R</kbd></h3>
      The checkout's <a href="https://www.usebruno.com">Bruno</a> collection —
      requests by folder, environments — with Bruno's tabs: params, body, headers,
      auth, vars, scripts, asserts, tests, docs. Scripts and tests run as in Bruno,
      a folder runs top to bottom, and every edit is a minimal edit to the
      <code>.bru</code> you commit. GraphQL with its schema browsed and the query
      completed from it; gRPC — methods by reflection or your <code>.proto</code>
      files, unary and streaming calls. MCP servers — your agents'
      <code>.mcp.json</code>, Claude Code's, Codex's, opencode's and Gemini's — inspected: tools called,
      resources read, every message logged. Imports OpenAPI, Postman,
      <code>.http</code> and cURL; agents send requests over MCP.
    </td>
  </tr>
  <tr>
    <td><img alt="A TypeScript file in the editor" src="docs/assets/screenshot-editor.png"></td>
    <td>
      <h3>Editor</h3>
      A file opens beside the terminal, Zed's way: tree-sitter colours, language
      servers (completion, go to definition, problems), Zed's keys and pickers,
      git marks in the gutter, and Vim mode if you want it. <kbd>⇧⎋</kbd> gives it
      the whole window; a double-click opens a file in the app you chose instead.
    </td>
  </tr>
  <tr>
    <td><img alt="A note in the reading view" src="docs/assets/screenshot-notes.png"></td>
    <td>
      <h3>Notes — your Obsidian vault <kbd>⌥⌘N</kbd></h3>
      Your vault as it is, in iCloud or anywhere: Live Preview, or the reading
      view with callouts, math, mermaid and code drawn offline. Backlinks,
      outline, tags, tasks and a graph; a rename takes its links with it; today's
      note and templates go where Obsidian's settings say.
    </td>
  </tr>
  <tr>
    <td><img alt="A diagram an agent drew, on its Excalidraw canvas" src="docs/assets/screenshot-drawing.png"></td>
    <td>
      <h3>Drawings</h3>
      New Drawing opens an Excalidraw canvas, saved as Obsidian Excalidraw's own
      file — drawn here, opened there, and back. A drawing embedded in a note is
      a picture in the reading view, and agents can draw a diagram for you
      (<code>notes_draw</code>).
    </td>
  </tr>
  <tr>
    <td><img alt="A SQL console and its results" src="docs/assets/screenshot-database.png"></td>
    <td>
      <h3>Database <kbd>⌥⌘B</kbd></h3>
      PostgreSQL, MySQL, SQLite, DuckDB, Redshift, ClickHouse and BigQuery: schemas in the
      sidebar, any <code>.sql</code> file a console with completion, results in a
      grid you export. The databases running in Docker are listed by themselves. Redis as Redis Insight has it — keys as folders, each type's
      value edited, the server's INFO, slow log, Pub/Sub and profiler. Prometheus,
      Loki and Tempo too: PromQL graphed, logs followed live, a log line's trace
      opened as its waterfall. Queries saved under their connection. Passwords stay
      in your keychain; TLS, and SSH tunnels through your own <code>~/.ssh</code>.
      MongoDB and DocumentDB with the mongo shell's statements, MariaDB,
      Elasticsearch and OpenSearch as Kibana's Dev Tools writes them, DynamoDB,
      InfluxDB, Neo4j, RabbitMQ, Kafka and Oracle, each with its own tree and console.
      S3 and Google Cloud Storage in the same panel.
    </td>
  </tr>
  <tr>
    <td><img alt="Docker's containers and a container's logs" src="docs/assets/screenshot-docker.png"></td>
    <td>
      <h3>Docker <kbd>⌥⌘P</kbd></h3>
      The containers your <code>docker</code> reaches, by compose project, kept
      live: logs coloured by level, files, CPU and memory, images, volumes,
      networks, builds and Scout's vulnerabilities. Two worktrees' stacks come up
      on free ports, a container that crashes marks its tab, and an agent can be
      asked why.
    </td>
  </tr>
  <tr>
    <td><img alt="A production context's pods and a pod's CPU and memory over an hour" src="docs/assets/screenshot-kubernetes.png"></td>
    <td>
      <h3>Kubernetes <kbd>⌥⌘J</kbd></h3>
      Your kubeconfig's contexts, the ones you mark production in red everywhere. Every
      kind live in the server's own columns, k9s's keys, an Overview of the
      cluster; logs, a pod's shell and port-forwards in your terminals. Writes
      are confirmed naming the context, several rows deleted together,
      and <code>writable: false</code> in <code>kubernetes.contexts</code>
      makes a context read-only. Metrics from metrics-server or Prometheus,
      Argo CD and Flux on one screen, Ask Why for an agent, and
      <code>k8s_</code> tools over MCP.
    </td>
  </tr>
  <tr>
    <td><img alt="Terraform's roots with production marked, and a plan of it in the right slot" src="docs/assets/screenshot-terraform.png"></td>
    <td>
      <h3>Terraform <kbd>⌥⌘E</kbd></h3>
      The checkout's roots with their workspace, backend and class — production
      only where you mark it. A plan in the right slot, read as
      data: replaces first and why, drift, never a sensitive value. Apply only
      that plan, confirmed, the root's name typed on production; state and
      outputs masked, Check Drift, <code>terraform test</code>. Claude Code
      starts with Terraform's writes denied where a root is marked production, and
      agents get <code>tf_</code> tools over MCP.
    </td>
  </tr>
  <tr>
    <td><img alt="Overgit: the commit graph and a commit" src="docs/assets/screenshot-overgit.png"></td>
    <td>
      <h3>Overgit <kbd>⌥⌘G</kbd></h3>
      One git home in the sidebar: changes to stage and commit, the commit graph,
      branches, pull requests and CI, worktrees, stashes, tags. A commit opens
      beside the terminal; any two compare. Merged worktrees clean up in a click.
    </td>
  </tr>
  <tr>
    <td><img alt="Tab Peek: every tab as a card" src="docs/assets/screenshot-peek.png"></td>
    <td>
      <h3>Tab Peek <kbd>⇧⌘E</kbd></h3>
      Every tab as a live card — three fingers down on the trackpad, too. Tabs of
      one checkout group into <b>islands</b> you can fold, stash, focus on or
      broadcast to; splits give each pane a header with its status and ports.
    </td>
  </tr>
</table>

### And

| | |
|---|---|
| **Inbox** <kbd>⌘I</kbd> | Every tab waiting on you — an agent's question, a failed command, CI or a cluster gone red, most urgent first, with its question and choices — answered from there. |
| **Changes** <kbd>⌥⌘D</kbd> | The worktree's files live, Uncommitted or the whole Branch — and *why* each changed, from what Claude said as it edited it. |
| **Command blocks** | A command's output, time and exit; ⇧⌘C copies it, ⌘R reruns it, ⌥⌘↓ jumps to the next failure; ⇧⌘H lists every command the pane ran. |
| **Palette** <kbd>⌘K</kbd> | Actions, tabs, worktrees, snippets — and what this machine has actually run, this folder's first. |
| **Agent overview** <kbd>⇧⌘A</kbd> | Every agent tab as a card: what it is working on, what it last said, and whether it waits for you. |
| **Agent sessions** | Every Claude Code and opencode conversation ever run in the repository, in the sidebar — one click resumes it where it ran. |
| **Snippets** | Commands you keep, by name: pasted into the terminal or run, and found from ⌘K. |
| **Browser** <kbd>⇧⌘B</kbd> | A column beside the terminal that agents drive over MCP — and the iOS simulator, live and clickable, in the same place. |
| **Usage** <kbd>⌥⌘U</kbd> | What is left of Claude's and Codex's windows, and what the day would cost — read from their own files; Overterm calls no server itself. By default it runs Claude's own `/usage` every ten minutes while it is in front, which asks Claude's service (Settings ▸ General ▸ Usage turns that off). |
| **⌘L** | The selection to an agent, with the command it came from, its exit code and the diff. |
| **New Task** <kbd>⇧⌘N</kbd> | A worktree, a branch and an agent tab in one go — and its compose stack, on free ports if another worktree's has them. |
| **Search** <kbd>⌘F</kbd> | The scrollback, the checkout's file names and their contents; ⌘-click a `path:line` to open it. |
| **Agents over MCP** | Claude Code, Codex, opencode and Gemini CLI started here (each for that launch only, nothing written to their configs; pi has no MCP) reach the browser, the iOS simulator (`sim_screenshot`, `sim_launch`, `sim_tap`…), the notes, the API client, the databases, Docker, Kubernetes (`k8s_get`, `k8s_logs`, `k8s_why`, `k8s_metrics`…) Terraform (`tf_roots`, `tf_validate`, `tf_plan`, `tf_outputs`…) and this Mac's processes and ports (`port_holder`, `proc_mine`, `proc_left_behind`…) — reads freely, asks you before anything writes. |
| **Restored** | Tabs, names, splits and islands come back on relaunch: shells with their last 2000 lines, agent tabs resuming their conversation. |

How each works, in detail: [docs/architecture.md](docs/architecture.md).

---

## Install

**Homebrew.**

```sh
brew install --cask overcraft-hq/tap/overterm
```

**Without Xcode — the release DMG.** Download `Overterm-<version>.dmg` from
[Releases](https://github.com/Overcraft-hq/overterm/releases), open it and drag
**Overterm** to **Applications** (Apple silicon, macOS 15.4+).

**From source** — see [Build](#build).

### The first open

Overterm is signed ad hoc and not notarized: Apple hasn't checked it, so
Gatekeeper stops the first open, whether it came from the DMG or from Homebrew.
Since macOS 15, right-click → **Open** no longer gets past this; it takes
System Settings, once:

1. Open **Overterm** from Applications. macOS says *"Overterm" Not Opened* —
   Apple could not verify it is free of malware. Choose **Done** (not **Move to
   Trash**).
   <p><img alt="&quot;Overterm&quot; Not Opened, with Move to Trash and Done" src="docs/assets/first-open-1-not-opened.png" width="300"></p>
2. Open **System Settings → Privacy & Security** and scroll down to
   **Security**. It says *"Overterm" was blocked to protect your Mac.* Choose
   **Open Anyway**. The line is there for about an hour after step 1; if it is
   gone, do step 1 again.
   <p><img alt="Privacy &amp; Security: &quot;Overterm&quot; was blocked to protect your Mac, with Open Anyway" src="docs/assets/first-open-2-open-anyway.png" width="480"></p>
3. macOS asks for your login password (or Touch ID) and once more whether to
   open it: choose **Open Anyway**. From then on Overterm opens like any other
   app.
   <p><img alt="Open &quot;Overterm&quot;?, with Move to Trash, Open Anyway and Done" src="docs/assets/first-open-3-confirm.png" width="300"></p>

Or skip all of it in a terminal — it removes the quarantine mark the download
put on the app:

```sh
xattr -dr com.apple.quarantine /Applications/Overterm.app
```

**After an update.** Each release is signed ad hoc again, so macOS treats it as
a new app: a permission you granted before — the microphone, notifications,
a folder such as Documents — may be asked for again. Answer it once more.

**Accessibility (only for the clipboard history).** The clipboard history
(Settings ▸ Clipboard, off by default) can paste a pick into the app you
were in by pressing the paste key for you, which macOS allows only an app
you list under **System Settings → Privacy & Security → Accessibility**.
Overterm asks only when you press **Enable…** after a pick was copied
instead — never at launch. Without it, a pick is copied and you paste it;
in Overterm's own terminal it pastes either way. Its key is a system-wide
hot key, which needs no permission. What it keeps is a file in Overterm's
folder, readable only by your user — and so by anything running as you,
an agent's shell included; agents get no tool for it. Copies that look
like passwords are kept only if you turn that on, and then as text in
that file.

## Keys

The defaults; every one is rebindable in Settings ▸ Keyboard Shortcuts (or
`keybindings.json`).

| | |
|---|---|
| ⌘T / ⌘W | New tab / close the pane, else the tab |
| ⇧⌘T | Reopen the last closed tab: its folders, layout and shell text — not what ran in it |
| ⇧⌘] / ⇧⌘[ | Next / previous tab |
| ⌥⌘C / ⌥⌘X / ⌥⌘O | New Claude / Codex / opencode tab here |
| ⇧⌘N | New Task — worktree, branch, agent |
| ⇧⎋ | The editor across the window, and back |
| ⌘K | Command palette |
| ⌘I | Inbox · ⌃⌘I Tab Info · ⇧⌘A agent overview |
| ⌥⌘↓ | The next failure, or tab that needs you · ⌃⌘[ back to the tab and pane you were in · ⌃⌘] forward |
| ⌘D / ⇧⌘D | Split right / down · ⌘[ ⌘] between panes · ⇧⌘↩ zoom · ⌃⌘= equalize |
| ⌃⌥⌘1…5 · F6 / ⇧F6 | The keyboard to the sidebar, terminal, editor, right pane, inbox · the next / previous column |
| ⌃⌘N / ⌃⌘G | Group the selected tabs / the group switcher |
| ⌃⌘1…9 | Go to a group · ⌃⌘F focus · ⌃⌘S stash · ⌃⌘B broadcast · ⌃⌘M mirror keys to the panes or group |
| ⌘R / ⇧⌘C | Run the last command again / copy its output |
| ⇧⌘H | Every command the pane ran: jump to one, rerun, copy its output, ask an agent |
| ⇧⌘X | Copy mode: move, select, search and copy the pane's output from the keyboard |
| ⌘L | Ask an agent about the selection |
| ⌘F · ⌥⌘F | Search the terminal and the files: ⌘F in the terminal, ⌥⌘F from anywhere — the editor's selection is the query |
| ⇧⌘R | Review the branch |
| ⌘B / ⌥⌘D | Sidebar / changes |
| ⌥⌘G · ⌥⌘N · ⌥⌘R · ⌥⌘B | Overgit · notes · API client · database |
| ⌃⌥⌘F · ⌃⌥⌘P · ⌃⌥⇧⌘P · ⌃⌥⌘U | Git: fetch · pull · pull with rebase · push, in the tab's checkout |
| ⌃⌥⌘C · ⌃⌥⌘S · ⌃⌥⌘B | Git: commit… · stash changes… · new branch… |
| ⌃⌥⌘I | Pull requests across every repository: awaiting your review, yours, mentions |
| ⌥⌘P / ⌃⌘P | Docker / find a container |
| ⌥⌘J / ⌃⌘J | Kubernetes / a context, namespace or pod |
| ⌥⌘E / ⌃⌘E | Terraform / a root |
| ⌥⌘A / ⌃⌘A | Activity / a process or port |
| ⌥⌘V | Disk: checkouts by what they would free, the tools' caches, a folder, the volume |
| ⌥⌘T · ⌥⌘K | Today's note · the notes graph |
| ⇧⌘B · ⌥⌘U | Browser · usage |
| ⌥⌘L · ⌃⌘L · ⌥⇧⌘N · ⌘Y | The browser full size, or beside the terminal again · its address from anywhere · a Private Page, kept nowhere · its history |
| ⌥⌘I · ⌥⌘C · ⇧⌘C · ⌥⌘U · ⌥⇧⌘T | In the browser: its Web Inspector · the inspector's Console · pick an element · the page's source · a timeline recording |
| ⇧⌘E | Tab Peek (or three fingers down) |
| ⌃⇧⌘P | Presentation mode |
| ⌘↑ / ⌘↓ · ⇧⌘K | The previous / next command in the terminal · clear the screen |
| ⌘, | Settings |

The editor's own keys (go to definition, multi-cursor, Vim…) are in
Settings ▸ Keyboard Shortcuts, and Help ▸ Keys Here lists the keys of
wherever the keyboard is. Help ▸ Keyboard Shortcuts opens that page, and
the Help menu's search finds any menu command by a word of its title.
File ▸ Open Folder… (no key until you give it one) opens a tab in a folder
you pick.

## Settings

⌘, opens a tab, not a window. Every section switches between controls and the
JSON behind it — `settings.json` and `keybindings.json` in
`~/Library/Application Support/Overterm/`, VS Code's two files, editable by
hand: only what you changed is in them, comments are fine, and an edit applies
at once. **Themes** is a gallery — each theme drawn as a little window in its
own colours: Ghostty's 800-odd, and yours from `~/.config/ghostty/themes`.
**Kubernetes** and **Terraform** have their own sections:
`kubernetes.contexts` and `terraform.roots` hold each context's and root's
class — production only when you say so, never by its name — and `writable` (every one is writable unless it says `false`; on
production each change is still asked, its name typed for a destroy or an
apply), `kubernetes.agentWrites` names the contexts agents
may change — a remote or production one only where its entry also sets
`writable: true` — and `terraform.agentAccess` and
`terraform.agentWriteGuard` say what agents get. A security setting edited in the file outside Settings waits
for a Keep or Revert.

## Build

Requirements: macOS 15.4+, Xcode 27.2 (what CI and releases build with),
[mise](https://mise.jdx.dev). With another Xcode selected, point the shell at
27.2 — the system's choice stays:

```sh
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer   # wherever Xcode 27.2 is installed
```

```sh
mise trust && mise install   # the pinned Zig
make ghosttykit              # GhosttyKit from the pinned Ghostty (once, a few minutes)
make treesitter              # the editor's grammars (once)
make duckdb                  # DuckDB's library for the database client (once)
make hooks                   # the git hooks (once)
make test                    # unit and integration tests
make e2e                     # end-to-end scenarios in the real app (opens windows)
make run                     # build Overterm.app and open it
make install                 # …and copy it to /Applications
```

Builds are signed ad hoc, so each one is a new app to macOS, and a permission
such as the microphone is asked for again. Set `SIGN_IDENTITY` — in the
environment, or an untracked `local.mk` next to the Makefile — and
`make install` re-signs the installed copy with it:

```make
# local.mk (gitignored); list yours with: security find-identity -v -p codesigning
SIGN_IDENTITY ?= Apple Development: Your Name (TEAMID1234)
```

## Versions and releases

`VERSION` is the version, `CHANGELOG.md` what each one changed; **About
Overterm** shows it with the commit it was built from. A version gathers
commits on a branch until it is released: the first change after a release
starts it (`Scripts/bump-version.sh patch "area: what changed"`), the next ones
add their line to its entry. Released, it is merged to `main` and tagged
`v<VERSION>`; then GitHub → Actions → **Release** → Run workflow builds the app
and a DMG on a macOS runner and publishes it with its `CHANGELOG.md` entry as
the notes. `make hooks` keeps an app change from landing on a version already
released. The details: [CLAUDE.md](CLAUDE.md), Commits.

The README's pictures are taken by the app itself, in its isolated test mode,
from made-up data — `OVERTERM_E2E=showcase OVERTERM_DUMP_PNG=… OVERTERM_E2E_CWD=<an empty folder> OVERTERM_KUBECONFIG=<a file that isn't there yet> ./Overterm.app/Contents/MacOS/Overterm`
(Kubernetes against a fake API server, Terraform with no terraform run),
and the api, review, notes, drawing, database, overgit and docker scenarios the
same way. The empty folder matters: the first tab starts there, and the window
follows it — from your home folder it would find your own collections.

## Under the hood

Ghostty v1.4.0 with Zig 0.17.0 (`Scripts/build-ghosttykit.sh`, `mise.toml`);
state in `~/Library/Application Support/Overterm/` — `session.json`,
`snippets.json`, `history.json`, the saved scrollback.

More in `docs/`: [architecture](docs/architecture.md),
[the Ghostty embedding](docs/ghostty.md), [testing](docs/testing.md),
[debugging](docs/debugging.md), [Overterm in Rust](docs/rust.md). The house rules are in [CLAUDE.md](CLAUDE.md).
