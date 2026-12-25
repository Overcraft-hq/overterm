# Disk — analysis

This is a plan for Overterm's disk utility: where the disk went, said by checkout, worktree, agent and tool, and how to get it back without losing anything.

A first part of it is already in the app. Pull request #376 ("activity: a Disk section — caches, big files, the low-disk guard", ported from Signalbox's disk manager) was merged to main while this analysis was being written. So this document is a **delta**: what #376 built, a critical review of it, and what to keep, fix and add. It covers:
- what is merged: Activity's Disk section (`4`) with Caches and Big Files, the low-disk guard, and Tab Info's older Disk section beside it;
- a review of the merged code: sizes on APFS, privacy prompts, bounds, the Trash, what the walk misses, how it fits the app's reader patterns, what its tests cover;
- the owner's direction — a tab's own disk **and** a separate surface as Activity was done — argued against what is merged: should Disk stay Activity's fourth section or be lifted to a page of its own;
- the per-tab level (Tab Info, the pane and the strip, a checkout's and a worktree's cost, build output, by agent), built on the merged scanner, not on a second one;
- reclaiming: always asked, the Trash where it applies, the tool's own command where there is one;
- read-only MCP tools that tell an agent what is big in its own checkout and how much room is left.

It is not macOS's Disk Utility: no partitioning, formatting, First Aid, mounting or erasing. Section 1.3 lays that reading out as a scope option and says why it is rejected.

The goal is ncdu's speed and honesty about sizes, DaisyDisk's care before a delete, and kondo's knowledge of what a build leaves behind, at the place none of them is: the checkout, its worktrees, and the agents working in them.

**Status: partly built.** #376 is on main and in VERSION 1.6.9's CHANGELOG entry; the newest tag is `v1.6.8`, so as far as the tags say it has not been released yet [code]. Two things are decided by the owner (2026-12-08) and designed here as decided:
1. **the surface is two levels, as Activity's is**: a tab's own disk, and a separate surface with the tab's places linking into it, one reader shared by both (Section 5);
2. **the merged Disk section is the starting point**: the stages begin from it (Section 11).

Stage 0 is merged (#397). **Stage 1 is built** on the branch `disk/stage-1` (2026-12-09): one walker, one census, Tab Info's slice by class, the removals' "Frees about…"; 3.13 has its spikes' results.

Everything else is a recommendation, gathered as D-1… in Section 13.
- Written 2026-12-08 against `origin/main` at `61dbc146` (VERSION 1.6.9), read only, in the worktree `docs/disk-analysis`. Nothing but this file was changed.
- Two research notes went into it (macOS's facts; the prior art), both from the web, and a set of probes run on this Mac.

Markers:
- **[measured]**: a number or a behaviour the probes took on this Mac (macOS 27.2.1, APFS on the internal SSD, Xcode's current SDK), in a scratch folder of their own.
- **[code]**: a file read at `61dbc146`; the path is from the repository's root.
- **[doc]**: read on the page cited in Section 14.
- **[unverified]**: from memory, a search summary, a page that could not be opened, or a behaviour reasoned from the code and not run; the stage that depends on it checks it first.
- **[spike]**: not known; a stage measures it before relying on it.
- **[estimate]**: reasoned from measured parts.

The probes made their own files in the session's scratch folder (a 20 MB file and its clones, a hard link, a sparse file, a two-worktree git repository, a synthetic tree of 200,000 files) and removed them. They read the volume's capacity figures and the names of the fields `simctl` prints. They walked nothing of the user's: no folder of the home was listed, measured or named, and no size of the user's own folders is recorded here. The merged Disk section was read as code and through its tests; it was not opened in the running app, because opening it measures the person's own folders. Paths below are the tools' documented defaults or invented.

## In short

- **What is merged is a good cache list and a general folder scanner, at the Mac's scope only.** Activity ▸ Disk (`4`) has two parts [code]:
  - **Caches**: a fixed catalogue of the tools' folders under the home (Docker's four rows from the engine, pnpm, npm, Yarn, uv, pip, Go, Homebrew, Cargo, Gradle, Playwright, Puppeteer, Hugging Face, old mise versions, DerivedData, `~/Library/Caches`, the Trash, month-old installers in Downloads), each measured while the section shows, each with exactly one way to clean it, each asked on `WriteConfirmation`;
  - **Big Files**: a scan of a folder (the home by default), ranked, opened level by level, compared with a scan a day old to say what grew, with Move to Trash on any row.

  A guard reads the home volume's free space once a minute and puts a dot on the rail's Activity button under `activity.lowDiskGB` (10 GB).
- **What it does not have is the half that only Overterm can say: whose it is, and whether it comes back.** Nothing in it knows a checkout, a worktree, an agent or a build folder. The PR says so itself: Signalbox's Projects (build output in idle projects, worktrees safe to remove) and a read-only MCP tool are "what's left". Tab Info still measures the tab's checkout with its own, older walker and shares nothing with the new section. That missing half is this document's design:
  - "feature-x costs 3.1 GB; removing it frees 2.9 GB — 2.4 GB is `node_modules` and `.next`, which an install and a build bring back";
  - "its `node_modules` is 1.8 GB as `du` counts it, but 1.5 GB of that is shared with pnpm's store: trashing it frees 0.3 GB";
  - "the seven worktrees of `shop` share one 900 MB `.git`; each costs only its own files";
  - "Claude's transcripts for this checkout: 410 MB, kept by Claude Code for 30 days (its own setting)".
- **The review found things to fix before 1.6.9 ships** (Section 2.4, ranked; stage 0):
  1. **Move to Trash is offered on every Big Files row** — a checkout with uncommitted work, a `.git`, an agent's `~/.claude`, anything of 1 MB or more under the scanned folder — with one question and no check of what the folder is, whether something runs in it, or whether it is still the folder that was scanned;
  2. **it walks the home**: opening Caches lists `~/Downloads`, and Big Files' first scan lists Desktop, Documents, iCloud Drive and every other protected place under the home. On macOS 14 and later each is a prompt in Overterm's name, and a listing of an iCloud folder can make macOS fetch it (Section 3.4, 3.5);
  3. **its walks block Swift-concurrency threads** for up to 30 s (four at a time) and 180 s — the thing CLAUDE.md forbids for git, for the same reason;
  4. **a cache's command is run, not typed** (vocabulary rule 11), and three of the commands do something other than what the row measures: `brew cleanup -s` also removes old installed versions; `pnpm store prune` and `go clean -cache` free less than the row's whole size, which is what "could go" adds up; `mise uninstall` removes every version but the newest, including ones a project pins;
  5. **sizes are `du`'s without `du`'s care**: a hard link is counted once per name and a clone in full, so a pnpm store and the `node_modules` linked to it are both counted whole; and "free" is the figure that includes purgeable space, labelled plainly;
  6. three plain bugs: the Change column shows a folder's whole size as growth below five levels; a scan cut at its bound is compared with a whole one; and a cache row can stay "measuring…" for ten minutes after the section was hidden mid-measure;
  7. smaller: no same-volume check, errors below the top level read as zero, folder names of the home kept on disk in the scan history, three walkers in the app where one would do.
- **Sizes lie, and the page should say which size it means** (Section 3) [measured]:
  - `du`, Finder, Tab Info and the merged section count an APFS clone in full each time: three clones of a 20 MB file read as 60 MB and cost 20;
  - a clone's "private size" is 0 while another clone exists, so summing it undercounts a set that would go together;
  - **`git worktree add` does not clone**: a worktree's files are its own bytes, and what worktrees share is the repository's `.git`. The clones and hard links on a developer's disk come from package managers (pnpm, uv) and from `cp -c`;
  - a sparse file (a VM's disk image) reads 1 GB long and 0 on disk;
  - "available" is three different numbers from three keys, and the volume's free figure moved by hundreds of megabytes in idle seconds here.

  So every row carries two figures with fixed meanings: **Size** (allocated, as `du` says it, hard links once) and **Frees** (what removing exactly this would give back), and Frees is always "about" or "at least": snapshots and the Trash hold space after a delete.
- **One walker, not three.** `DiskUsage.measure` (Tab Info), `DiskSizer` (Caches) and `DiskScanner` (Big Files) each walk with `FileManager`, which is about 17 times slower than `fts` for the same tree here: 5.3 s against 0.31 s for 200,000 small files, warm [measured]. Stage 1 puts one `fts` walk under all three, with hard links counted once and the clone facts kept, and one census (`DiskCensus`, shaped like `ActivityMonitor`) that hands the same result to every reader. The merged types keep their names and their callers.
- **The surface (decided: two levels).**
  1. **The tab's**: Tab Info's Disk section becomes the checkout's cost by class (build output, dependencies, source, other), with what it would free and the volume's room, and "Show in Disk". The pane's header and the strip mark a tab only when the disk is the problem.
  2. **The separate surface**: this document recommends **lifting Disk out of Activity into a page of its own** (a `WorkspacePage`, ⌥⌘V proposed), with a scope ladder Mac → checkout → tab and the sections **Checkouts**, **Tools** (the merged Caches), **Folders** (the merged Big Files), **Agents**, **Volume**. Activity keeps its free-space line and the rail's dot as links into it; `4` opens the page. The argument is Section 5.2; staying a section of Activity is the alternative the owner can choose (D-1), and the design says what changes then.
- **Reclaiming is one path with one policy** (Section 6.8): the tool's own command first, typed into a visible tab; the page that already owns it (Docker's Clean Up, Remove Worktree…); for a folder a rule recognises as build output or dependencies inside a checkout, Move to Trash, asked, with what runs inside it named. The merged Move to Trash on unrecognised folders stays only behind a list of what it never takes (D-8).
- **Never:** anything with tracked files in it, a `.git`, a Terraform state, a `.env`, a database's data, a Docker volume; an agent's transcripts, sessions or memory (a cleaner did exactly that to `~/.claude` and lost eight projects' memory, Section 4.3); another app's container; a snapshot; a "junk" or "orphan" heuristic of any kind.
- **Agents read, and do not reclaim** (D-12): `disk_free`, `disk_checkout` and `disk_worktrees`, scoped to the pane's own checkout, sizes and relative paths only.
- **Stages** (Section 11), starting from what is merged:
  - 0: the review's fixes, before 1.6.9 is released. Days;
  - 1: one walker and one census; the tab's slice; the worktree removal's question says what it frees;
  - 2: the page lifted, with Checkouts (Signalbox's Projects, done by rule over the checkouts Overterm knows), Tools and Volume;
  - 3: Move to Trash for recognised build output, and the review sheet;
  - 4: agents' reads, the Agents section, and the low-disk marks on a tab;
  - 5: What Grew, without folder names on disk;
  - 6: only on the owner's yes, item by item.
- **No new package.** `fts`, `getattrlist`, `statfs`, FSEvents and `notify` are in the SDK; `simctl`, `tmutil` and `diskutil` ship with Xcode and macOS.

## 1. Goal and who it's for

### 1.1 The person

The owner, as CLAUDE.md describes the app's use: several worktrees of the same repositories open at once, an agent in each, often a dev server, a compose stack and a simulator beside them.

That way of working multiplies disk in a way no single-checkout developer sees:
- every worktree installs its own dependencies and builds its own output (`node_modules`, `.build`, `target`, `DerivedData`, `.next`, `.venv`, `.terraform`), and New Task's setup command runs that install for each (`Sources/Overterm/Tasks/TaskSetup.swift` [code]);
- the agents make worktrees the person never asked for, and leave them: Claude Code's subagent worktrees under `.claude/worktrees/`, swept by its own retention only when clean; one report counts 27 of them and 80 GB (Section 4.4);
- the agents write transcripts every turn — `UsageTailScanner`'s own comment gives 643 MB of Claude transcripts on the owner's Mac, 471 MB of it written that day, and one transcript past 2 GB (`Sources/OvertermUsage/UsageTailScanner.swift:26`, `:67` [code]);
- compose stacks pull images and fill volumes per checkout; an agent's container has its own layer;
- Overterm itself keeps things: scrollback, checkpoints (a bare repository per checkout under `Checkpoints/`), browser data, downloads, Terraform's plugin cache.

The failure is abrupt. A build stops with "No space left on device" in one tab, an agent in another retries it in a loop, Docker's VM stops answering, and git cannot write its index. The person then opens a disk analyser that shows a sunburst of the home folder and has no idea that eleven of those wedges are one repository's worktrees, eight of them merged.

### 1.2 Stories

1. **"Where did it go?"** ⌥⌘V (or Activity's `4`, as today). The header says the volume has 12 GB left of 994. Checkouts are sorted by what they would free; three worktrees of `shop` lead, each 4 GB, each merged two weeks ago. Remove Worktree… on each is the existing removal, now saying what it frees.
2. **"Get me room now, safely."** `G` groups by class. "Build output — 61 GB in 9 checkouts" opens to `target`, `.next`, `DerivedData`. The person ticks the ones in checkouts with no tab open, reads the review ("moves 14 folders to the Trash, about 38 GB; 2 are shared with a store and free less than they show"), and presses Move to Trash.
3. **"What does this tab cost?"** ⌃⌘I. Tab Info says the checkout is 5.2 GB, 4.4 GB of it build output, and the volume has 40 GB. "Show in Disk" opens the page at that checkout.
4. **"Is it Docker?"** The Tools section says Docker holds 31 GB by the engine's own count, 14 GB of it build cache, 9 GB reclaimable. ↩ opens the Docker page's Clean Up, which lists before it removes.
5. **"The agent's build failed and it doesn't know why."** The tab is marked: "No space left on device — 180 MB free". The agent's `disk_free` says the same, and `disk_checkout` says its own `target/` is 22 GB. The agent asks the person; the person decides.
6. **"What grew since yesterday?"** What Grew: `api` +9 GB build output, Docker +6 GB, transcripts +0.4 GB.
7. **"Can I delete this?"** A row's detail says what it is and what brings it back: "`node_modules` beside `package.json` — dependencies; `pnpm install` downloads them again (needs the network)". Or: "nothing Overterm recognises — not offered here".

### 1.3 Scope, and what "disk utility" does not mean here

Four readings of the name, for the owner to choose between (D-2):

| Scope | What it is | Verdict |
|---|---|---|
| **A. Space**: where it went, how to get it back | this document | **recommended** |
| **B. A + the volume's facts, read only**: the container's free space, the volumes that share it, local snapshots, purgeable | Section 6.5's Volume section | **included in A** — these are the numbers that explain "available", and reading them changes nothing |
| **C. macOS's Disk Utility**: partition, format, erase, First Aid, mount and unmount, restore, RAID | — | **rejected** |
| **D. Disk images and external volumes**: make and mount a `.dmg`, eject a drive | — | **deferred**, no stage |

Why C is rejected, not postponed:
- every one of its verbs needs root or an authorisation Overterm has never asked for, and the app's rule so far is that it does nothing as root;
- each can destroy a volume; nothing else in Overterm is in that class, and the confirmation vocabulary (rule 7, rule 8) was not written for it;
- nothing in it knows a checkout, a worktree or an agent: Overterm would add a second, worse front for `diskutil`, which the person can type in a tab;
- First Aid on the boot volume needs Recovery; an app cannot do the part people need.

What C leaves behind is one link: the Volume section's "Open Disk Utility".

D is small but is not this feature's problem (running out of room); if wanted later it is its own note.

Also not in scope:
- **Remote disks**: a pod's volume, a container's filesystem, an ssh host. Docker's and Kubernetes' pages own theirs; an S3 or GCS bucket's size is the Database client's (`StorageSession`, `S3Client`, `GCSClient` — object storage, a different thing from the Mac's disk, and billed, not full).
- **Disk IO**: bytes read and written a second are Activity's (`ActivityColumns.swift:40-41`, `SystemMeters.swift` [code]). Disk links there for "who is writing right now"; it does not measure it again.
- **Cloning a worktree's dependencies** (`cp -c` of `node_modules` into a new worktree, so it costs nothing until it changes): the best cure for the multiplication, but it is New Task's feature, not a reader's. Section 12 notes it as the follow-up most worth having.

## 2. What exists today

Two readers of disk space are in the app, built a long time apart, sharing nothing: Activity's Disk section (#376) and Tab Info's Disk section.

### 2.1 Activity's Disk section (#376)

Five files in `Sources/OvertermActivity`, one wiring file in the window, one setting, two `AppEnvironment` folders [code]:

| File | Lines | What it is |
|---|---|---|
| `DiskScan.swift` | 442 | `DiskFolder` (the tree), `DiskScanner` (the walk), `DiskSnapshot`/`DiskHistory`/`DiskChange` (what grew) |
| `DiskCaches.swift` | 335 | `DiskCaches.catalog` (the rows), `DiskCacheClean` (how each is cleaned), `DiskSizer` (a folder's size), `DiskBytes` |
| `DiskSpace.swift` | 109 | `DiskSpace` (free and total), `DiskLevel`, `DiskSpaceGuard` (the once-a-minute read) |
| `ActivityDiskModel.swift` | 664 | the section's model: the two parts, visibility, rows, verbs, keys |
| `ActivityDiskView.swift` | 301 | the header, the banner, the two lists |
| `Sources/OvertermShell/Window/TerminalWindowController+ActivityDisk.swift` | 132 | the questions, the Trash, the tab a command runs in, Docker's sizes, the folder panel |

**Where it sits.** `ActivityPageModel.Section` gained `disk` beside `processes`, `listening` and `leftBehind` (`ActivityPageModel.swift:173`, key `4` at `:201`). The page model owns one `ActivityDiskModel` (`:209`) and tells it when it is on screen: `disk.visible = isShown && section == .disk` (`:760-761`). Keys and verbs are forwarded while Disk is the section (`:1144-1154`, `:1373`).

**Caches.** `DiskCaches.catalog(home:docker:now:)` (`DiskCaches.swift:132-214`) builds the rows from fixed paths under `AppEnvironment.diskHome`; a row appears only for a folder that exists.

| Row | Path under the home | Cleaned by |
|---|---|---|
| Docker: images, containers, volumes, build cache | — (the engine's `/system/df`, from `DockerModel`) | the Docker page's Clean Up |
| pnpm store | `Library/pnpm/store/v<N>`, the highest (the layout the installed pnpm uses) | `pnpm store prune` (it prunes that one alone) |
| Old pnpm stores | every other `v<N>` folder beside it, which no prune reaches | the Trash |
| npm | `.npm/_cacache` | `npm cache clean --force` |
| Yarn | `Library/Caches/Yarn` | `yarn cache clean` |
| uv | `.cache/uv` | `uv cache clean` |
| pip | its cache folder | `pip3 cache purge` |
| Go build cache / module cache | its cache folder / `go/pkg/mod` | `go clean -cache` / `go clean -modcache` |
| Homebrew | `Library/Caches/Homebrew` | `brew cleanup -s` |
| Cargo registry | `.cargo/registry` cache and src | the Trash |
| Gradle, Puppeteer, Playwright, Hugging Face | their folders | the Trash |
| Xcode DerivedData | each project folder | the Trash |
| mise: old versions | every installed version but the newest, per tool | `mise uninstall …` |
| `~/Library/Caches` | the whole folder | nothing: shown only |
| The Trash | `.Trash` | nothing: shown only |
| Old installers | `.dmg`, `.pkg`, `.zip`, `.iso`, `.xip` in `Downloads`, older than 30 days | the Trash |

- Sizes are `DiskSizer.measure` (`DiskCaches.swift:300-334`): a `FileManager` enumerator summing each entry's allocated size, bounded by 30 s and 2,000,000 entries, said as "≥" past a bound.
- Four are measured at a time (`ActivityDiskModel.measure`, `ActivityDiskModel.swift:176-204`), only while the section shows; hidden, the walks are cancelled (`updateReading`, `:159-171`). A measurement is kept 10 minutes (`stale`, `:144`).
- The header adds up "N could go": every cleanable row's whole size (`DiskCacheRow.reclaimable`, `DiskCaches.swift:95-98`; `ActivityDiskView.swift:79-82`).
- A command's Clean asks ("Clean "Homebrew cache"?", the command shown, the button "Run in a New Tab") and then **runs** the command in a new tab in the home folder (`TerminalWindowController+ActivityDisk.swift:89-97`, `run: true`).

**Big Files.** `DiskScanner.scan` (`DiskScan.swift`):
- lists folders with `FileManager.contentsOfDirectory(at:includingPropertiesForKeys:)`, eight at a time (`DispatchQueue.concurrentPerform`), depth first;
- never follows a symlink; never descends into `/Volumes`, `/System/Volumes`, `/dev`, `/net`, `/home`, `/private/var/vm` (`:131-132`); passes over `~/Library/Containers` and `~/Library/Group Containers` unless the scan starts inside one (`:135-138`);
- keeps a `DiskFolder` for every folder of 1 MB or more and the 30 largest files in each, the rest folded into one "smaller items" row;
- is bounded by 180 s, 8,000,000 entries and depth 48 (`:124-128`), and says "at least" when it stops at one;
- the first root is the home (`ActivityDiskModel.swift:151`); Choose Folder… picks another in an open panel.

After a whole scan, a snapshot (sizes by relative path, five levels deep) is saved under the support folder's `Disk/`, eight kept, the file named by a hash of the root (`DiskHistory`, `DiskScan.swift:337-441`; `AppEnvironment.diskScansDirectory`, `AppEnvironment.swift:389`). The next scan is compared with one at least 20 hours old: a Change column, and a "what grew" list of differences of 100 MB or more.

Every row has Open, Reveal in Finder, Copy Path and **Move to Trash…** (`itemVerbs`, `ActivityDiskModel.swift:561-572`), on the key Activity uses for stopping a process (`ActivityKey.stop`, `k`).

**The guard.** `DiskSpaceGuard.shared` (`DiskSpace.swift`) reads the home's volume once a minute with `volumeAvailableCapacityForImportantUsage` — no walk — while Activity is on. The figure is beside Disk in Activity's sidebar and in the meters. Under `activity.lowDiskGB` (default 10; "critical" under half of it) the rail's Activity button gains a dot (`Sources/OvertermShell/Sidebar/SidebarRail.swift`), pressing it opens Disk (`TerminalWindowController+ActivityPage.swift:266-268`), and the section's banner names the largest caches that could go. Nothing is cleaned by itself.

**Isolated runs.** `AppEnvironment.diskHome` (`AppEnvironment.swift:382-385`) is a folder in the run's own support directory in a scenario or a unit test, so the catalogue and Big Files' first scan never read the person's home there. The guard reads only an `override` in an isolated run.

**What the PR says is left**: Signalbox's Projects (build output in projects idle a month; worktrees safe to remove, through Overterm's own removal, never `--force`), and a read-only `disk_usage` MCP tool.

### 2.2 Tab Info's Disk section

The older reader, untouched by #376 [code]:
- `DiskUsage.measure` (`Sources/OvertermCore/Info/DiskUsage.swift:36`) walks the tab's checkout with `FileManager.enumerator`, sums `totalFileAllocatedSize` for every regular file, groups by the first path component, and returns the total, the file count and the six largest top-level entries. It stops at 2,000,000 files and then says "≥".
- `TabInfoModel.measureDisk` (`Sources/OvertermShell/Info/TabInfoModel.swift:254`) runs it off the main thread when the popover opens, with a `Cancellation`, and keeps the answer for 60 s per checkout.
- It is never measured outside a checkout ("a home directory is hundreds of GB of walking", `TabInfoModel.swift:72`).
- `TabInfoView.diskSection` (`Sources/OvertermShell/Info/TabInfoView.swift:424`) draws the total, the file count and a bar per entry. Nothing is clickable; nothing links to Activity's Disk.
- Tests: `Tests/OvertermTests/DiskUsageTests.swift`, and the E2E scenario `disk` (`E2ERunner.diskInfo`).

So the app now has three folder walkers (`DiskUsage.measure`, `DiskSizer.measure`, `DiskScanner.scan`), two cancellation classes (`Cancellation`, `DiskCancel`), two byte formatters, and two Disk sections that cannot hand each other a result: Tab Info measures a checkout that Big Files, pointed at the same folder, measures again.

### 2.3 Every other place that knows something about disk

| Place | What it knows | Where [code] |
|---|---|---|
| **Worktree removal** | what removing a worktree leaves behind: its compose stacks, containers mounting its folders, its ports, its Kubernetes binding — as ticked boxes in the question; then `git worktree remove` through `Git.run` | `Sources/Overterm/Tasks/WorktreeLeftovers.swift`, `Sources/OvertermShell/Window/TerminalWindowController+WorktreeLeftovers.swift:67-85` |
| **What runs in a worktree** | the processes whose folder is inside it or that hold a file open inside it, read once at the event, with what a bulk Stop never takes | `Sources/Overterm/Activity/WorktreeProcesses.swift` |
| **Clean Up Merged** | which worktrees are merged; keeps one whose processes run or whose stack has containers, and says why | `Sources/Overterm/Git/MergedWorktrees.swift`, `Sources/Overterm/Tasks/CleanUpKept.swift` |
| **Archive Task / Finish Task** | a worktree removed with its branch kept; uncommitted files counted | `Sources/Overterm/Tasks/TaskArchive.swift`, `FinishTask.swift` |
| **Docker** | the engine's own `GET /system/df` (`DockerDiskUsage`: layers, containers, volumes, build cache), loaded with the volumes list; Clean Up's preview (`DockerPrunePlan`, "bytes it frees, as the engine counts them … at most") before any prune; a volume's snapshots, labelled with their bytes; the helpers Overterm makes and sweeps | `Sources/OvertermDocker/DockerAPI.swift:10`, `:715`, `DockerModels.swift:347`, `DockerPrunePlan.swift`, `DockerVolumeSnapshots.swift`, `DockerHelpers.swift`, `DockerModel.swift:453` |
| **Agent containers** | each one's record; removed with its anonymous volumes | `Sources/OvertermDocker/AgentContainers.swift` |
| **Apple's `container`** | "its disk image is sparse: not what it holds" | `Sources/OvertermDocker/AppleContainers.swift:105-107` |
| **Simulators** | devices from `simctl list -j` (udid, name, runtime, booted); boot. No sizes, no delete | `Sources/OvertermCore/Simulator/SimulatorDevice.swift`, `Sources/OvertermSimulator/SimulatorControl.swift` |
| **Usage** | where both agents keep their logs (`AppEnvironment.claudeProjectsDirectory`, `codexSessionsDirectory`, an isolated run's own); reads them backwards, bounded | `Sources/Overterm/AppEnvironment.swift:111`, `:389`, `Sources/OvertermUsage/UsageTailScanner.swift` |
| **Terraform** | the plugin cache Overterm keeps (`AppEnvironment.terraformCacheDirectory`, `Terraform/plugins` in the support folder); Tab Info's row for a running terraform names "its provider plugins and the root's `.terraform` on disk"; `DiffModel.isNoise` already knows `.terraform/` is ~50 MB of providers whose changes say nothing | `AppEnvironment.swift:298`, `TabInfoView.swift:203`, `Sources/Overterm/Diff/DiffModel.swift:408` |
| **Compose ports** | overrides under the support folder's `Compose/Ports`, forgotten when a worktree goes | `Sources/OvertermDocker/ComposePortStore.swift` |
| **Checkpoints** | a bare repository per checkout under `Checkpoints/`, borrowing the user's objects; 3.5 MB after four checkpoints in its trial | `Sources/Overterm/Diff/Checkpoints.swift` |
| **Overterm's own folders** | everything goes through `AppEnvironment.supportDirectory`: `scrollback`, `Checkpoints`, `Downloads`, `Drops`, `Screenshots`, `Exports`, `Terraform`, `terraform-runs`, `agent-containers`, `BrowserExtensions`, the browser's data stores, and the small JSON files | `AppEnvironment.swift:43` and its users |
| **Files panel** | Move to Trash, asked with `WriteConfirmation` (`destroys: true`), through `FileManager.trashItem`; the editor's unsaved buffers named in the question | `Sources/OvertermShell/Window/TerminalWindowController+Files.swift:127-147` |
| **Changes pane** | Discard of an untracked file moves it to the Trash | `Sources/Overterm/Diff/DiffModel.swift:1064` |
| **Activity** | disk **IO**: bytes read and written a second per process and for the Mac. Not space — until #376 (2.1) | `Sources/OvertermActivity/ActivityColumns.swift:40`, `Sources/Overterm/Activity/SystemMeters.swift:45` |
| **Storage clients** | S3 and GCS objects' sizes: remote, a different subject | `Sources/OvertermDatabase/` |
| **FSEvents** | `DirectoryWatcher`: folders, or files with flags, coalesced over a latency, on the main queue | `Sources/OvertermCore/Sidebar/DirectoryWatcher.swift` |

Nothing notices "No space left on device" (no `ENOSPC` in the sources), nothing uses `clonefile`, and nothing knows a build folder from a source folder except `DiffModel.isNoise`'s two names.

### 2.4 The merged section, reviewed

Read as code at `61dbc146`; not run against a real home (it would measure the person's folders). Ranked by what it costs the person if left. Each has its fix in Section 6 or 7 and its stage in Section 11.

**1. Move to Trash on anything Big Files lists.** `ActivityDiskModel.swift:561-590`, `TerminalWindowController+ActivityDisk.swift:45-67`.
- The verb is on every folder and file row, whatever it is. With the home as the root that includes a checkout with uncommitted work, a repository's `.git`, `~/.claude` and `~/.codex` (transcripts and memory), `~/Library/Application Support/<an app>`, a database's data folder, a VM's disk image.
- One `WriteConfirmation` with the name, the path and the size; no name typed at any size.
- Nothing is checked: not whether git tracks files in it, not whether a process runs in it or holds a file open in it (`WorktreeProcesses` exists for this), not whether a container mounts it.
- The path is a string kept from the scan. `diskTrash` makes a URL from it again and calls `FileManager.default.trashItem`; a scan can be many minutes old, and whatever is at that path now is what moves. No identity (device and inode) is compared.
- There is no isolated-run gate around the call. The tests are safe because the unit test replaces `actions.trash` and the scenario cancels the question; a future scenario that confirms would move a folder of the run's home to the **person's** real Trash.
- The Trash softens all of it — the folder comes back — which is the right choice and should stay. But "comes back" is not "harmless": a trashed `.git` or a database's folder under a running process is a broken checkout or a corrupted database even after Put Back, and Put Back itself is unreliable for items trashed by an app [doc, Section 3.9].

**2. It walks the home, and macOS asks about that.** `DiskCaches.swift:204-212`, `:255-270`; `ActivityDiskModel.swift:151`; `DiskScan.swift:131-138`.
- Opening Caches builds the catalogue, and the catalogue lists `~/Downloads` for old installers — every time the section shows and its figures are older than ten minutes. Downloads is a protected folder: the first listing is a system prompt, "Overterm would like to access files in your Downloads folder", for a person who pressed `4` in a process monitor [doc, Section 3.5].
- Big Files' first Scan lists the home: Desktop, Documents, Downloads, iCloud Drive (`~/Library/Mobile Documents`), `~/Library/CloudStorage`, the Photos and Music libraries, Mail, Messages, Safari, removable and network volumes' aliases. Each protected place is its own prompt, or a silent refusal. Only the two sandbox folders are passed over.
- A terminal has a special problem here: macOS attributes a child process's file access to the app that is "responsible" for it, so the person's answers are also what their shell's `ls ~/Downloads` gets afterwards [doc]. An app-level prompt provoked by a disk page changes what the terminal can do.
- Listing a dataless folder (iCloud Drive with Optimise Storage, a File Provider's folder) asks macOS to materialise the listing, and the process's default policy here is to do so [measured: the policy read back as on]. The scan sets no `iopolicy` to opt out (Section 3.4).
- A refusal shows as "not readable" only for a cache's top folder (`measured`, `ActivityDiskModel.swift:206-217`). Below that, `DiskSizer`'s enumerator swallows every error (`errorHandler: { _, _ in true }`, `DiskCaches.swift:317`) and the size is simply smaller, without "≥".
- `~/.Trash` needs Full Disk Access to list [unverified]; if so its row always says "not readable", which reads as a fault.

**3. The walks block Swift-concurrency threads.** `ActivityDiskModel.swift:184-202`, `:291`, `:313-320`.
- `measure()` starts a detached task and, in a task group, four child tasks that each call the blocking `DiskSizer.measure` for up to 30 s. `scan()` starts a detached task that calls `DiskScanner.scan`, which blocks in `concurrentPerform` for up to 180 s.
- Those are threads of the cooperative pool, which has about as many threads as the Mac has cores and expects none of them to block. With Caches measuring and a scan running, five of them are parked in file-system calls, at `.userInitiated`.
- CLAUDE.md has this rule for git, from an incident: "a GCD thread per call, never a blocked Swift-concurrency thread (the cooperative pool starves; signalbox froze that way)". A walk is the same shape and longer.

**4. Commands are run, and some do not do what the row says.** `TerminalWindowController+ActivityDisk.swift:89-97`; `DiskCaches.swift:146-155`, `:184-192`, `:95-98`.
- Vocabulary rule 11: "A command that reaches a real system is typed into a visible tab and the person presses Return" (`docs/vocabulary.md:119`). Here the confirmation's button is "Run in a New Tab" and the command runs. The question does show the command, which is the rule's purpose; but it is the one place in the app where Overterm, not the person, presses Return on a destructive shell command.
- `brew cleanup -s` removes old **installed** versions of every formula and cask as well as the download cache. The row measures `~/Library/Caches/Homebrew` only.
- `pnpm store prune` removes only packages no project references; `go clean -cache` and `uv cache clean` are whole. The row's "could go" is the whole folder for all of them, and the header sums them.
- `mise uninstall` of every version but the newest: "old" is taken to mean "unused". A project's `.tool-versions` or `mise.toml` pinning node 20 while 22 is installed loses its runtime, and the next `mise install` needs the network. The comparison is numeric on the version string (`DiskCaches.swift:230-251`).
- `npm cache clean --force`: the `--force` is npm's own requirement, but the question should say what npm says — that the cache is self-healing and clearing it only costs downloads.
- Old installers in Downloads are user files chosen by age and extension. It is the mildest heuristic there is, and it is still a heuristic of the kind Section 4.3 is about: a `.zip` in Downloads is as often a deliverable as an installer.
- The paths are the tools' defaults, in code. Yarn's is Yarn 1's; a moved store (`pnpm config set store-dir`, `GOMODCACHE`, `CARGO_HOME`, `UV_CACHE_DIR`, `HOMEBREW_CACHE`, `XDG_CACHE_HOME`) is not found, and the row is silently absent [code; each path unverified against its tool].

**5. Sizes.** `DiskScan.swift:281`, `DiskCaches.swift:329`, `DiskSpace.swift:16-22`.
- Both walkers add each entry's `totalFileAllocatedSize`. A hard link is one more entry: a file with three names is counted three times. pnpm links every package file from its store into every `node_modules`; uv does the same from its cache into every `.venv`. The pnpm store's row and a Big Files scan of a checkout both count the same blocks whole.
- A clone is counted in full each time, as `du` does (Section 3.1). Trashing one of three clones frees nothing, and the row says it frees all of it.
- A sparse file is right (allocated size); a compressed one is right.
- "Free" is `volumeAvailableCapacityForImportantUsage`: free space **plus** what macOS says it could purge. It is the right figure for "can I save a file", and about 3 GB above the plain one here [measured]; but it is labelled "free", it is what the 10 GB line is compared with, and `df` in the person's tab will disagree with it.
- Only the home's volume is read. A checkout on another volume that fills is not seen.

**6. Three bugs in what is shown.**
- **The Change column below five levels.** `items()` computes `child.size - (baseline.sizes[rel] ?? 0)` (`ActivityDiskModel.swift:433`). A snapshot keeps paths five levels deep (`DiskSnapshot`, `DiskScan.swift:337-361`). Open a folder six levels down and every child is missing from the baseline, so each shows its whole size as growth. The same happens one level up for any folder that was under 1 MB at the baseline — that one is at least arguably true.
- **A partial scan is compared with a whole one.** `scan()` computes the changes before it knows whether to keep the scan, and skips only the saving when the scan was cut (`:322-327`). A scan stopped at its bound against a whole baseline reports folders it never reached as having shrunk.
- **"measuring…" that does not end.** `measure()` sets `measuredAt` when it starts (`:180`). Hide the section mid-measure: the walks are cancelled (`:163-167`), their results dropped (`took`, `:229-232`), the rows left as "measuring" (`listed`, `:219-227`). Come back within ten minutes: `updateReading` sees a fresh `measuredAt` and does not measure (`:170`). The rows say "measuring…" and Clean is greyed with "Still measuring" (`:534`) until `r` [unverified: read, not run].

**7. Other volumes.** `DiskScan.swift:109`, `:131-132`.
- The doc comment and `docs/architecture.md` say the scan never enters another volume. The code excludes six fixed paths. A volume mounted anywhere else — a disk image or a network share mounted under the home, a container runtime's view of its machine in the home [unverified] — is descended into and added to the home's total. Nothing compares devices.

**8. The scan history is a map of the home, on disk.** `DiskScan.swift:337-441`, `AppEnvironment.swift:389`.
- Eight snapshots a root, each every folder of 1 MB or more down five levels, by relative path, as plain JSON in the support folder. The file's name is a hash; its contents are the names: clients' folders, projects, what is in Documents. Nothing else Overterm keeps describes the person's files outside a checkout. The `AppEnvironment` comment says "sizes and relative paths only", which is accurate and is the issue.

**9. Fit with the app's patterns.**
- No shared reader. `ActivityMonitor` exists so that two windows and Tab Info cause one read; each window's `ActivityPageModel` has its own `ActivityDiskModel`, so two windows on Disk measure the caches twice, and Tab Info a third way.
- The guard's timer runs whenever Activity is enabled, with or without a visible window (`DiskSpace.swift:70-80`). It is one system call a minute — cheap — but it is the kind of always-on read the sidebar rule exists to prevent, and the system already posts a notification when space is low (Section 3.10).
- The low-disk guard is switched by `activity.enabled` (`SettingsSchema.swift:1221-1225`, `requires`): turning the process monitor off turns the disk warning off.
- `k` — Activity's "stop a process" — moves a folder to the Trash in this section. Every other page's destructive verb is on ⌫.
- `DiskCaches` has its own shell quoting (`quoted()`, `DiskCaches.swift:274-278`) beside `ShellWord`.
- What it does well, and should be kept as the pattern: it reads only while shown; every bound is said; the catalogue and its cleaning are pure and tested; `diskHome` keeps tests out of the home; Docker's numbers come from the engine and its cleaning stays the Docker page's; nothing runs without a question that shows exactly what.

### 2.5 What its tests cover, and do not

`Tests/OvertermTests/ActivityDiskTests.swift` (281 lines, eleven tests) [code]: the catalogue's rows and each one's way of cleaning; mise's newest version kept; the size walk's bound; the scan's ranking and folding; the scan passing over sandboxes and links; its bounds; a change naming the folder that grew; the low-disk levels; the questions' words; `4` and the section's keys; Big Files following a Move to Trash through the model with a stand-in for the Trash. `Sources/OvertermE2E/E2ERunner+ActivityDisk.swift` (in the `activity` scenario): the section drawn, the run's own caches measured, the free line and the banner, Clean and Move to Trash asked and cancelled.

Not covered:
- a hard-linked tree, a clone, a sparse file: nothing pins what "size" means;
- a folder macOS refuses, at the top or below it; a dataless folder;
- a mount under the root;
- **anything Move to Trash refuses** — there is nothing it refuses;
- a folder that changed between the scan and the press;
- the Change column deeper than the snapshot; a partial scan's changes;
- hiding the section mid-measure and coming back;
- two windows on Disk;
- a moved cache (`GOMODCACHE` and its like);
- the real `trashItem`: no test or scenario moves anything, so the one call that changes the disk has never run under test.

### 2.6 What is reusable

- **The page's whole frame**: `WorkspacePage` and `declarePage` (`Sources/OvertermShell/Window/WorkspacePages.swift`), with Activity's wiring as the model (`TerminalWindowController+ActivityPage.swift`): `visibilityChanged` with the emitted value, `press`, `selectedVerbs`, `paletteItems`, `occlusionChanged`.
- **The list**: `ResourceTable<Row>` (`Sources/Overterm/ResourcePage/ResourceTable.swift`), `ResourceVerb` with its disabled reason, `ResourceCommandBar`, `ResourceFilter`, `KeySheet`, `ResourceStateView`, `ResourceDetailPane`, `ResourceListExport`.
- **The confirmation**: `WriteConfirmation` with `destroys: true`, a typed name where asked (`Sources/Overterm/Window/WriteConfirmation.swift`).
- **The shared-reader pattern**: `ActivityMonitor`'s `want`/`unwant` by owner, one tick for every reader, nothing read when nobody wants it (`Sources/Overterm/Activity/ActivityMonitor.swift`); `DockerUsageMonitor` counts readers the same way.
- **The link**: `showInActivity(_ link:)` and `ActivityLink` (`TerminalWindowController+ActivityPage.swift:281`), called from Tab Info, the agents' overview and Docker.
- **The isolated-run gate**: `ActivitySignalGate` over `AppEnvironment.guardsSignals` (`Sources/Overterm/Activity/ProcessSignals.swift:159`) — in a scenario or a unit test, only what the run made can be changed, checked twice.
- **The features' hook**: a feature appends what it offers in its `…Feature.install` (`BrowserMCP.featuresStorage`, `KeySheet.pageKeysStorage`, `Sources/OvertermActivity/ActivityFeature.swift`), so the shell never names a feature above it (docs/architecture.md, Targets).
- **The readers**: `Git.run`, `Worktree.parse(porcelain:)`, `WorktreeModel` (the window's worktrees), `TaskRecord`s, `DockerModel.shared.diskUsage`, `WorktreeProcesses`, `MergedWorktrees`.
- **The charts**: `Sources/Overterm/Charts/` (`TimeChartView`, `TimePlot`, `HeatStrip`) for What Grew's history, if it is drawn.
- **Words**: `UsageFormat`/`UsageBytes` for sizes; `Secrets` for anything said to an agent.

- **From #376**: `DiskFolder` (the tree: it is already "a node a folder, files folded"), `DiskScanner`'s bounds and settling, `DiskCaches`' catalogue and `DiskCacheClean`, `DiskSpaceGuard`'s levels and the rail's dot, `DiskHistory`'s comparison, `AppEnvironment.diskHome`, the model's read-while-shown gate, and the wiring's questions.

## 3. What macOS allows, and why sizes lie

### 3.1 Clones [measured, doc]

- `clonefile(2)` makes a file that shares its data blocks with the original; a write copies only what it changes. It works within one volume only. `cp -c` and a Finder copy within a volume use it [doc].
- Probe: a 20 MB file, two `cp -c` clones and one hard link. `du -sk` on the folder: **61,440 KB**. Every file reports `totalFileAllocatedSize` 20,971,520. The files cost the volume 20 MB once [measured]. `du`'s manual says hard links are counted once and says nothing of clones [doc]; the probe shows it counts each.
- **`ATTR_CMNEXT_PRIVATESIZE`** (`getattrlist` with `FSOPT_ATTR_CMN_EXTENDED`) is "the number of bytes … which would be freed immediately if the file were deleted" [doc]. Probe: **0** for each of the three while all exist; 0 for the two left after one is removed; **20,971,520** for the last one [measured]. So:
  - one file's private size is exactly the right "Frees" for removing that file alone;
  - the sum of private sizes over a folder **undercounts** a set of clones that would all go together (two clones inside the same folder: private 0 + 0, yet removing both frees 20 MB).
- **`ATTR_CMNEXT_CLONE_REFCNT`** gave 3, 2, 1 as the clones were removed, and **`ATTR_CMNEXT_CLONEID`** was the same for a file and its clones [measured]. With those two a scan can tell "every clone of this data is inside what I am about to remove" (the data counts once) from "another clone lives outside" (it counts zero). Section 7.4 builds Frees on that.
- Foundation's `mayShareFileContent` was `true` for the clones and `false` for the sparse file, and `fileContentIdentifier` equal across clones [measured]; both are macOS 11+ [doc]. They are the slow way to the same facts.
- **A git worktree is not cloned.** Probe: a repository with one 5 MB file, `git worktree add`: the file in the worktree has private size 5,242,880, clone count 1; `du` gives 5,124 KB for the worktree and 5,264 KB for `.git` [measured]. Git writes a checkout from its compressed objects; there is nothing to clone from. What worktrees share is the object store, once, in the main checkout's `.git`; each worktree adds its files and a few small files under `.git/worktrees/<name>`.
- Who does clone on a developer's Mac: pnpm (`packageImportMethod: auto` tries clone, then hard link, then copy), uv (`link-mode` defaults to `clone` on macOS) [doc]; git-lfs has a clone path [doc]. Xcode, SwiftPM and cargo: nothing found either way [unverified].
- Still to learn: what `CLONE_REFCNT` says for a file changed after it was cloned (partly shared), and whether clones of many tiny files report as the big ones did [spike, stage 1]. The probe could not tell: the volume's free figure drifted by 300–570 MB in five idle seconds while it ran, more than the thing measured.

### 3.2 Hard links, sparse files, compression, firmlinks

- **Hard links**: `du` counts a file with several links once a run [doc]. The right Frees for a folder counts a linked file only when every one of its links is inside the folder (`st_nlink` equals the links seen there). pnpm's `node_modules`, where clone is not available, is links into the store: its Size is large and its Frees near zero.
- **Sparse files**: a 1 GB file made with a seek reads `fileSize` 1,073,741,824, allocated **0**, `isSparse` true [measured]. A VM's disk image is one: Docker Desktop's `Docker.raw` shows its maximum in `ls` and does not shrink when files inside a container are deleted; OrbStack's `data.img` has an apparent 8 TB [doc]. Allocated size is the only honest number, and logical size is never shown as the size of anything.
- **Compression**: a file compressed by the file system (`UF_COMPRESSED`) takes less than its length [doc]; allocated size already says so.
- **Firmlinks**: the system volume and the Data volume are one tree by firmlinks, so the same folder is reachable by two paths (`/Users` and `/System/Volumes/Data/Users`) [doc]. A walk from `/` can count things twice; the design never walks from `/`, never crosses a volume (`FTS_XDEV`) and compares real paths.
- **Never walk up comparing with "/"** (CLAUDE.md): finding a path's checkout or volume stops on `pathComponents.count <= 1` and is bounded.

### 3.3 Free, available, purgeable [measured, doc]

- `URLResourceValues` gives three figures: `volumeAvailableCapacity`, `…ForImportantUsage` and `…ForOpportunisticUsage`. On this Mac, at one moment, the important figure was about 3 GB above the plain one and the opportunistic one about 11 GB below it [measured]. Apple's abstracts say only "for storing important resources" and "nonessential resources" [doc]; the article that explains them could not be opened [unverified].
- **Purgeable** is space macOS can free on demand: caches its `deleted` service manages, files flagged purgeable, and — inconsistently reported — APFS snapshots [doc]. There is **no public API for "purgeable bytes"** [doc]. The usable estimate is the important figure minus the plain one; one published test had Finder and that figure 84 GB apart [doc]. The page says "about".
- APFS volumes in one container share its free space [doc]: a second volume's files reduce this one's room.
- **Snapshots hold deleted files.** A Time Machine local snapshot keeps the blocks of anything deleted since it was taken; the space returns when the snapshot is thinned, normally within 24 hours [doc]. One 2026 test deleted 94.8 GB that stayed "used" [doc]. So Frees is what the file system would release, and the page says when snapshots exist that the room may not show at once.
- `tmutil listlocalsnapshots /` ran here without root and without a prompt [measured]; `diskutil apfs listSnapshots /` also answered [measured]. Thinning and deleting need more and are never done.
- The volume's free figure is noisy: it moved by hundreds of megabytes in seconds with nothing of the probe's running [measured]. Nothing in the design infers a folder's cost from two readings of it.

### 3.4 iCloud and dataless files [doc, measured]

- A file whose content is in iCloud is a "dataless" placeholder (`SF_DATALESS`). Reading its content downloads it; **listing a dataless folder downloads its listing, and so does a `stat` of a path through one** [doc: TN3150].
- A process can opt out: `setiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD, IOPOL_MATERIALIZE_DATALESS_FILES_OFF)`, after which such an access fails with `EDEADLK` [doc]. This process's default policy read back as "on" (2) [measured], so the opt-out must be set, on the scanner's thread.
- The scanner therefore: sets the policy off on its thread before any walk; treats `EDEADLK` as "in iCloud, not on this disk"; counts a dataless file as 0 allocated. It never causes a download.
- Checkouts in iCloud Drive are rare and a bad idea; the row says "in iCloud Drive — sizes are what is on this Mac".

### 3.5 TCC: what asks, and what must never be the first to ask [doc]

- Protected: Desktop, Documents, Downloads, iCloud Drive, third-party cloud folders, removable and network volumes, Time Machine backups. The check fires on **listing a folder or opening a file**; there is no complete official list [doc].
- macOS 14 ties each app's container (`~/Library/Containers/<id>`) to its signature and asks when another app reads it; macOS 15 extends that to group containers [doc]. A developer reports the question coming back on every scan [unverified]. Docker Desktop's and OrbStack's disk images live in such folders [unverified: the exact paths].
- Access is charged to the **responsible process**: a command run in an Overterm pane is charged to Overterm [doc]. So a person whose checkout is in `~/Documents` has, in practice, already answered that question for Overterm the first time their shell listed it.
- There is no API to ask "do I have Full Disk Access?" without trying [unverified: Apple's forum answers].
- Whether a `stat` of a protected folder (without listing it) asks is not confirmed [unverified]; the design does not rely on it.

What this decides:
- Overterm walks only (a) checkouts it already reads — a tab's folder, a worktree `git worktree list` gave, a task's record — (b) a fixed catalogue of tool folders, none of them under a protected location (the merged catalogue has one that is: Downloads, 2.4), and (c) a folder the person chose in an open panel;
- it never lists the home folder unasked (the merged Big Files does, 2.4; D-3), nor `~/Library/Containers`, `~/Library/Group Containers`, `~/Library/Mail` or anything like them, and never asks for Full Disk Access;
- a permission error is a row's state ("not readable — macOS did not allow it"), never a retry and never a prompt Overterm provoked knowingly;
- Docker's size comes from the engine, never from its disk image's file.

### 3.6 What a walk costs [measured]

A synthetic tree: 200,000 files of 300 bytes in 400 folders shaped like `pkg/node_modules/m/lib`, read twice, cache warm.

| Reader | Time | Note |
|---|---|---|
| `fts(3)`, `FTS_PHYSICAL` | **0.31 s** | `st_blocks`, `st_nlink`, `st_ino`, `st_flags` for free |
| `getattrlistbulk(2)`, name + type + allocated size | **0.31 s** | |
| the same, asking `ATTR_CMNEXT_PRIVATESIZE` of every file | 1.06 s (0.5–0.6 s when the files were clones) | the extended attributes cost; ask them only of files flagged as sharing |
| `du -sk` | 0.52 s | |
| `FileManager.enumerator` + `resourceValues` + `pathComponents` — **today's `DiskUsage.measure`** | **5.3 s** | 17× the first two |

So: about 650,000 files a second on one thread, warm. A monorepo's checkout with dependencies is a few hundred thousand files: under a second warm.

Not measured: a cold cache (it cannot be emptied without root; Tempelmann's notes and Apple's forums report APFS enumerating several times slower than HFS+ did [doc, unverified]) — **[spike, stage 1]: the first walk after a restart, on the owner's own largest checkout, timed in the app with counts only.** The budget in Section 7.5 assumes cold is ten times warm until measured.

Removing the 200,000-file tree took 23 s and cloning it 37 s [measured]: the walk is not the slow part of anything. Moving a folder to the Trash on the same volume is a rename.

### 3.7 Staying fresh: FSEvents [doc]

- A stream watches a tree recursively and reports the folders that changed, coalesced over a latency; with `kFSEventStreamCreateFlagFileEvents` it reports files, "significantly more events" [doc]. `DirectoryWatcher` wraps both [code].
- `kFSEventStreamEventFlagMustScanSubDirs` means events were dropped and the subtree must be read again [doc].
- Event ids persist: a stream opened with a saved id as `sinceWhen` replays what changed since, if the volume's UUID still matches [doc]. That is the cheap way to "what changed while Overterm was closed", and it is not needed before stage 5.
- A build writes tens of thousands of files in seconds. The design treats an event as "this checkout is stale", never as a reason to walk (Section 7.6).

### 3.8 Spotlight is not a shortcut [doc, unverified]

`NSMetadataQuery` and `mdfind` can answer "files over 1 GB" in milliseconds, with `kMDItemFSSize` [unverified: the attributes' exact meanings]. But Spotlight withholds results inside Library folders and skips anything with a leading dot or a `.noindex` name [doc], and whether `node_modules` is indexed is not confirmed. A developer's disk is dot-folders and Library folders. Spotlight is left out entirely; a walk is 0.3 s per 200,000 files.

### 3.9 The Trash [doc]

- `FileManager.trashItem(at:resultingItemURL:)` moves an item to the Trash and may rename it [doc]. It is what Files and the changes pane use [code].
- **Nothing is freed until the Trash is emptied.** [unverified on a page; it is how the Trash works.] The review sheet says so in its last line, every time.
- Finder's Put Back is unreliable for items trashed by an app in quick succession (Apple confirmed a bug, no workaround) [doc]. The sheet never promises Put Back; it says "they can be dragged back out of the Trash until you empty it".
- `trashItem` coordinates the file itself; wrapping it in an `NSFileCoordinator` can deadlock [doc].
- A volume without a Trash makes it fail [unverified]: the failure is said, and nothing falls back to a delete.

### 3.10 Low disk [measured, doc]

- `notify_keys.h` in the SDK declares `kNotifyVFSLowDiskSpace` ("com.apple.system.lowdiskspace") and its two siblings [measured: present in the public header]. Bazel registers for it with `notify_register_dispatch`, and for a "verylowdiskspace" name no header declares [doc].
- `VQ_LOWDISK`, `VQ_VERYLOWDISK`, `VQ_NEARLOWDISK` and `VQ_DESIRED_DISK` are in `sys/mount.h` [measured]; the dispatch source that delivers them is in libdispatch's private header [unverified], so it is not used.
- The threshold macOS uses for "Your disk is almost full" is not documented [unverified].
- So: the public notification as a wake-up, and Overterm's own thresholds on the important-usage figure, read at the volume level (Section 7.1).

### 3.11 The simulators [measured, unverified]

- `xcrun simctl list -j devices` prints, per device, `dataPath`, **`dataPathSize`**, `logPath`, `logPathSize`, `lastUsedAt`, `isAvailable`, `state`, `name`, `udid` on this Mac's Xcode [measured: the field names only]. An older Xcode may not have the sizes; they are optional in the decoder.
- `xcrun simctl runtime list -j` prints per runtime `sizeBytes`, `deletable`, `lastUsedAt`, `state`, `version`, `identifier` [measured: the field names only].
- `xcrun simctl delete unavailable` and `xcrun simctl runtime delete <id>` exist [doc: a third-party guide; Apple's page did not open].
- So the simulators' sizes come from `simctl`, as Docker's come from the engine: no walk of `~/Library/Developer/CoreSimulator` is needed for the rows.

### 3.12 What these facts decide

1. Two figures a row, Size and Frees, with Frees computed from link counts and clone ids over exactly the set in question (7.4). The merged section has one figure and calls it both.
2. One walker, `fts`, with `getattrlist` asked only of files that may share blocks (7.2), under the three walkers the app has.
3. Volume figures labelled by what they are: "available" (the important figure, the one the merged guard reads), "of which about N purgeable", and the snapshots named.
4. No walk of a protected folder that the person did not point at; no prompt provoked by opening a page (3.5). This is the fix to 2.4's second finding.
5. The materialise-off policy on every walking thread (3.4).
6. Tools answer for themselves where they can: Docker's df (as merged), `simctl`'s sizes, git's `count-objects`.
7. Events mark stale; only a shown page walks (as merged).
8. The Trash, said honestly: "frees about N **once the Trash is emptied**".

### 3.13 Still to spike

| What | Stage |
|---|---|
| Which of the home's folders prompt when listed by the release build, and whether `~/.Trash` can be listed without Full Disk Access — on a test account, never the owner's | 0 |
| A cold first walk of a large checkout, in the app | 1 |
| `CLONE_REFCNT` and private size for partly shared and tiny files | 1 |
| `EF_MAY_SHARE_BLOCKS` as the cheap filter: its cost in a bulk read, and that it is set for every clone | 1 |
| `EDEADLK` under the materialise-off policy, in an iCloud folder of the test's own | 1 |
| Each catalogue path and command (2.1's table), checked against the tool's own "where is your cache" command and its documentation on a clean machine | 2 |
| `tmutil listlocalsnapshots` under the release's signing, without Full Disk Access | 2 |
| The low-disk notification: that it arrives in an ad hoc-signed app, and at what free space | 4 |

**Stage 1's results** (2026-12-09, macOS 27.2.1, APFS on the internal SSD, in scratch folders of the probes' own unless said) [measured]:

- **Partly shared clones.** A 20 MB file and two clones of it: all three read private size 0, `CLONE_REFCNT` 3, one clone id, flags `0x41` (`EF_MAY_SHARE_BLOCKS` and `EF_SHARES_ALL_BLOCKS`). 1 MB written into one clone gives it a new id, refcnt 1, private 1,048,576, flags `0x1`; the other two drop to refcnt 2. Rewriting a second clone whole gives it a new id and private 20 MB; the original then reads private 1 MB, refcnt 1, while it still shares 19 MB with the first. So **the ids do not follow partial sharing**, and 7.4's rule is the conservative one: a family's bytes are released once only when every member is whole (`EF_SHARES_ALL_BLOCKS`) and all `refcnt` members are inside; a partly shared member frees its private size and no more. A hard link changes none of it; a plain file reads flags 0; a 0-byte clone reads refcnt 0 (counted as nothing shared).
- **Tiny files.** 1,000 clones of a 300-byte file each read may-share, refcnt 2, private 0: no inline-data exception.
- **`EF_MAY_SHARE_BLOCKS` as the filter** (200,000 files of 300 bytes, warm): `fts` alone 0.32–0.52 s; with a per-file `getattrlist` of the flags 0.61–0.62 s for plain files, about 2.06 s for clones; with one `getattrlistbulk` a folder instead 0.45–0.60 s; every extended fact of every file 1.2–1.8 s. The flag was set on 200,000 of 200,000 clones and on none of 200,000 plain files. Decided: the flags in bulk a folder, then the extended facts only of the files flagged (`DiskWalk`).
- **A large checkout, in the app's walker.** This repository's own main checkout (385,061 files, 31,185 flagged as may-share; counts only, no size recorded): the first walk of the session with per-file flags 11.75 s — not truly cold, the files had been read that day —, then 7.4 and 6.1 s warm; `fts` alone 3.1 and 2.55 s; `fts` with the bulk flags 4.5–4.6 s. A truly cold walk was **not measured**: emptying the cache needs root. 7.5's budget keeps its "cold is ten times warm" until it is.
- **`EDEADLK` under the materialise-off policy**: **not run**. It needs a dataless file, which only iCloud Drive (or another file provider) makes; a folder of the test's own in iCloud Drive is still the user's iCloud account, synced to their other devices. The walker counts `EDEADLK` as "not downloaded" (`dataless`) and never as unreadable, as 3.4 says; that branch is untested on a real dataless file. Left to a test account (with 3.13's first row).
- **`diskPerf`** (the scenario: 200,000 files of 300 bytes in 2,000 folders, half under an ignored `node_modules`, a git checkout, read by the census in the release app, warm): **1,034 ms — the walk 964 ms, classing against git 42 ms — the main thread's longest gap 2 ms**, on a machine under heavy load from other builds (load average about 100). A first run at 7.2 s, with each file's folder path built for every file, led to building it only for linked and cloned files.

## 4. Prior art and what to take

### 4.1 Disk analysers

| Tool | Its idea | Take | Leave |
|---|---|---|---|
| **DaisyDisk** | a sunburst; items are dragged to a Collector and nothing goes until Delete, with a 5-second cancel; refuses `/System`, `/Library`, the home itself; names "hidden space" (used minus scanned) and says freed space may show as purgeable [doc] | **stage, then act**: the review sheet; a row for what was not read; the purgeable caveat | the sunburst; permanent delete as the only way; an admin scan |
| **GrandPerspective** | a treemap, a rectangle a file; rescans to compare [doc] | compare two scans (What Grew) | the treemap (5.3) |
| **OmniDiskSweeper** | columns sorted by size [unverified] | a sorted list is the whole interface | — |
| **ncdu** | a TUI tree; `-x` one file system; hard links once with shared and unique columns; `-r` read-only; honours `CACHEDIR.TAG`; exports a scan as JSON [doc] | shared/unique as two columns; one file system; `CACHEDIR.TAG` as a cache's own mark | deleting with `d` after one key |
| **dust** | picks the biggest entries itself and draws bars; no delete [doc] | the tab's slice is this: a few bars, the biggest first | — |
| **dua-cli** | mark, then act; separate keys for trash and delete; `--deduplicate-apfs-clones`, opt-in [doc] | mark-then-act; clone awareness — on by default here | permanent delete |
| **gdu** | parallel; `--exclusive-size`: bytes not shared with other files, "what deleting would free" [doc] | **exactly the Frees column** | — |
| **diskonaut** | a terminal treemap, browsable while it scans [doc] | rows appear as the scan goes | — |
| **macOS Storage settings** | categories; a Developer row that removes "project build caches and unused SDKs", at once and not undoable, and that people could not get to delete Xcode's caches [doc for the pane; unverified for the Developer row] | a link to it for what Overterm does not read | categories with no path behind them |

### 4.2 Developer cleaners and the tools' own commands

| Tool | What it does [doc unless marked] | Take |
|---|---|---|
| **kondo** | finds a project by its marker file (`Cargo.toml`, `package.json`, `Package.swift`…) and deletes fixed folder names; "essentially `rm -rf` with a prompt"; skips hidden folders, does not follow symlinks, does not descend into a found project; `--older` | **marker + fixed name** as the only recognition; its table (6.4). Left: `remove_dir_all`; "any `*.py`" as Python's marker |
| **npkill** | lists every `node_modules` with size and last use; hides "sensitive" ones (an installed app's) unless asked; "does not decide what is safe for you" | last-used beside size; never outside a checkout (which removes its sensitive class altogether). Left: name-only matching |
| **DevCleaner for Xcode** | DerivedData, archives, device support, documentation, old simulator logs; keeps the newest device support per OS; warns it relies on undocumented layouts | its categories as the catalogue's Xcode rows, read only. Left: deleting inside Xcode's folders by layout |
| **Xcode itself** | Settings ▸ Components removes runtimes; `simctl delete unavailable`, `simctl runtime delete` [unverified page] | the commands, typed into a tab |
| **`docker system df` / `prune`** | TYPE, TOTAL, ACTIVE, SIZE, RECLAIMABLE; prune prints what it will remove and asks | already taken: `DockerPrunePlan` lists first |
| **Docker Desktop / OrbStack** | one sparse image; Docker's returns space only when images go, OrbStack's shrinks by itself | say the engine's number, and that the image file is not what it holds. Left: reading the image file (3.5) |
| **`cargo clean`**, cargo's cache auto-clean (1.88: unused downloads after 1–3 months), **cargo-sweep** (by age, by toolchain; unmaintained) | as named | `cargo clean` typed; an age on every row |
| **`brew cleanup`** | `-n` dry run; runs by itself every 30 days | the dry run first, always |
| **`pnpm store prune`**, **`uv cache prune`** (takes a lock; "never delete inside the cache by hand"), **`hf cache rm`** (a plan, then `[y/N]`) | as named | the tool's command is the only way into a tool's cache |
| `npm cache verify`, `yarn cache clean`, `go clean -cache -modcache`, `pip cache purge`, `swift package purge-cache`, `pod cache clean --all`, `ollama rm`, `npx playwright uninstall`, `git gc`, `git worktree prune`, `git count-objects -vH`, `git maintenance` | [unverified this session: each command's exact form is checked in stage 2 before it is typed anywhere] | the same |
| **Terraform** | a plugin cache (`TF_PLUGIN_CACHE_DIR`) with no clean command [unverified] | Overterm's own cache is Overterm's to list and trim |

### 4.3 Cleaner apps, and what went wrong

- **Mole** (an open-source "CleanMyMac alternative" in shell): `clean` and `purge` delete permanently; a dry run, a whitelist, a log; `purge` leaves what was touched in the last 7 days unticked and protects folders with git-tracked files [doc]. Its reports:
  - `mo clean` removed `~/.claude/projects/*/memory/` in eight projects, permanently; fixed by never touching `~/.claude` [doc];
  - an active proxy's data treated as an orphan; the preferences and licence keys of "uninstalled" apps removed; a custom launchd plist deleted; Homebrew's in-progress downloads deleted [unverified: search summaries of its issues].
- **Steam for Linux, 2015**: `rm -rf "$STEAMROOT/"*` with the variable empty — everything the user owned [doc]. **Bumblebee, 2011**: a stray space, `rm -rf /usr /lib/…` [doc].
- **CleanMyMac, OnyX, AppCleaner**: not researched [unverified].

The pattern in every incident: a path built from a variable or a pattern, and a judgement that something is "leftover". In none of the incidents found did a tool lose data by running another tool's own clean command, or by removing a fixed folder name beside its marker file.

### 4.4 Agents and worktrees

- **Claude Code**: transcripts under `projects/<project>/<session>.jsonl`; `cleanupPeriodDays` defaults to 30 and covers transcripts, subagents' transcripts, tool results, file history and more — **not** auto memory (`projects/<project>/memory/`); `claude purge <path> --dry-run` plans and asks [doc]. Its worktrees are under `.claude/worktrees/<name>`; a clean one is removed on exit, one with work asks, **gitignored files are not "work" and are lost**; subagents' are swept after the retention unless they hold changes; `-p` runs never clean up [doc].
- Complaints: 27 orphaned subagent worktrees, 80 GB [doc]; `~/.claude` growing until a full disk corrupted settings; 7.9 GB across desktop sessions; and the opposite — silent deletion at 30 days [unverified: summaries].
- **Codex**: `~/.codex/sessions` reported at 42 GB and more; deleting rollouts by hand leaves stale database rows [unverified: summaries].
- **Conductor**: worktrees under its own folder, each with its own install; one report of 30 GB in six [doc, unverified]. **vibe-kanban** removes a task's worktree about an hour after it is done [doc]. **Cursor** keeps the newest N worktrees machine-wide [unverified].
- **`morajabi/poo`**: a menu bar app, CLI and MCP server that finds build output per worktree across one's own, Claude Code's, Codex's and Conductor's worktrees, in tiers from junk to protected, and backs up uncommitted work before removing a worktree [doc]. The nearest thing to this design; it is a cleaner first and has no place for the tab, the agent or the tool.

### 4.5 What nobody does

- Say a worktree's cost as **what removing it frees**, with the repository's shared part counted once.
- Put the number where the decision is made: the removal's question, Clean Up Merged, Finish Task.
- Know which tab, agent and task a folder belongs to, and whether something is running in it right now.
- Tell the agent whose build just failed that the disk is full, in words it can act on, without giving it a delete.
- Refuse, by construction, everything it does not recognise.

## 5. The surface

### 5.1 Decided: two levels, as Activity's

The owner's direction (2026-12-08): both a tab's own disk and a separate surface, modelled on Activity — the tab-level places linking into it (`showInActivity`-style links), a scope ladder Mac → checkout → tab, one census shared by the readers, a light slice for the tab and the full level only while the surface shows.

What is merged has the Mac level only, and has it inside Activity. So two questions are left: where the separate surface lives (5.2), and how the tab's level is built on what is merged (5.3, Section 6).

| | Activity (built) | Disk: merged | Disk: this design |
|---|---|---|---|
| The tab's slice | Tab Info's processes and ports; the pane's port pills | Tab Info's old section, unconnected | Tab Info's section by class, from the shared census; the pane's and the strip's low-disk mark |
| The separate surface | ⌥⌘A, `WorkspaceOverlay.activity` | Activity's fourth section | a page of its own (5.2) |
| The link | `showInActivity(_: ActivityLink)` | none | `showInDisk(_: DiskLink)`: `.tab`, `.checkout`, `.folder`, `.tool`, `.volume` |
| The scope ladder | Tab → Checkout → Mac | none: the Mac's caches, or one folder | Tab → Checkout → Mac, the same control |
| One reader for the app | `ActivityMonitor`; `want`/`unwant` | one model a window | `DiskCensus`; the same |
| Light level | the visible tabs' own processes | the guard: one figure a minute | the volume's figures |
| Full level | every process, only while the page shows | the caches, only while the section shows | every known checkout, the tools and a chosen folder, only while shown |
| Verbs | `ActivitySignalCheck`, `ProcessSignals` | a question, then the Trash or a command | `DiskReclaimCheck`, `DiskReclaim` |
| Isolated-run gate | `guardsSignals`, `ActivitySignalGate` | `diskHome` for reads; none for the Trash | `diskHome` and `DiskGate` |
| Agents | `port_`, `proc_` reads | none | `disk_` reads |

### 5.2 Activity's fourth section, or a page of its own

The owner's direction is "a separate page of its own, the way Activity was done". #376 made it a section of Activity. Both are argued here as they would actually be built.

**For staying a section of Activity:**
- it is merged, tested, and one keypress from the process list: `4`;
- "what is my Mac doing" and "what is my Mac full of" are neighbours; the low-disk dot is on a button that already exists;
- no new shortcut, overlay or module.

**Against, concretely:**
1. **A third level of navigation.** Every page is page → section. Disk in Activity is page → section → part (Caches, Big Files), with its own header, its own buttons and its own filter inside a section. This design adds Checkouts, Agents and Volume: five parts under one of four sections. Docker and Kubernetes put that many things at the section level, in the page's own column.
2. **Activity's scope ladder does not apply to it.** Tab → Checkout → Mac is Activity's main control, and the merged section ignores it: Caches is always the Mac, Big Files is whatever folder was chosen. The ladder the owner asked for is exactly this control — and it already means "whose processes" on that page. One control with two meanings on one page, or a second ladder inside the section.
3. **Activity's keys are htop's** (vocabulary rule 4), and Disk borrowed them: `k`, kill, moves a folder to the Trash. Sorting letters, `t` for the tree, `F` to follow, the signal menu — none mean anything on a folder. A page of its own takes the letters Docker and Kubernetes use for the same verbs (⌫ removes, `o` opens, `r` reads again).
4. **Two tempos in one model.** Activity ticks every second or two and keeps seconds of state; Disk reads on demand and keeps minutes. `ActivityPageModel` already forks on the Disk section in half a dozen places (`:601` rebuild, `:760` the read gate, `:1144` press, `:1288`, `:1356` lines, `:1373` verbs). Each new Disk part adds forks to a 1,700-line model that is about processes.
5. **The switch.** The low-disk guard and its setting hang off `activity.enabled`. A person who turns the process monitor off loses the disk warning; a person who wants neither has no way to say so for Disk alone.
6. **The links.** "Show in Disk" from Tab Info, from a worktree's row, from the removal's question, from Docker's Clean Up — each would be "open Activity, switch to section 4, switch to the part, set the folder". That is what an overlay of its own with a `DiskLink` is for.
7. **The module.** Tab Info and the removal's question are `OvertermShell`'s; the walker and the census must sit below the features to serve them (as Activity's census sits in the shell, docs/architecture.md). The page's files are then the only Disk code in `OvertermActivity`, there by history.

**What lifting costs:**
- the five files move to a new `Sources/OvertermDisk` (`git mv`; the types keep their names, `ActivityDiskModel` becomes `DiskPageModel`), with a `DiskFeature.install`; the wiring file becomes `TerminalWindowController+DiskPage.swift` with a `diskWorkspacePage()`; `WorkspaceOverlay` gains `.disk`; `KeyCommands` gains `disk.page`;
- `ActivityPageModel` loses its forks;
- `activity.lowDiskGB` becomes `disk.lowSpaceGB`. 1.6.9 is not tagged, so today the rename is free; after a release it needs the old key read once;
- the `activity` scenario's Disk checks become a `diskPage` scenario; `ActivityDiskTests` is renamed. No test changes its assertions;
- [estimate] about 300 lines moved or rewired, a day, most of it mechanical — because #376 kept its model, view and wiring in files of their own.

**Recommendation: lift it, in stage 2, when Checkouts makes it grow** — not before. Until then the merged section is fine where it is, and stages 0 and 1 change nothing a person would have to relearn.

After the lift, Activity keeps what is Activity's:
- the free-space figure in its meters and its sidebar, now a link ("Disk 40 GB ›");
- `4`, which opens the Disk page at the Mac scope, for one version at least, so the key that shipped keeps working;
- the rail's dot, on the Activity button as merged or on a Disk button if the rail gains one (D-1); pressing it opens the Disk page.

**If the owner prefers it to stay in Activity** (D-1's other answer), the design still holds with three changes: the parts become Checkouts, Tools, Folders, Agents and Volume inside section 4; Activity's own ladder is hidden while Disk shows and Disk's is drawn in the section's header; `showInDisk` is `showInActivity(.disk(…))`. Points 1–3 above stay as costs. The data layer, the tab's level, the verbs and the stages are the same either way; only stage 2's wiring differs.

### 5.3 The other places it could have gone

Kept short: the direction is given.

| Option | For | Against |
|---|---|---|
| **A sidebar panel** (`SidebarPanel.disk`) | beside the files it measures | a rail is ~260 pt wide: two size columns and a class do not fit; the sidebar rule (reads nothing while not shown) would hide the one number wanted at a glance |
| **Only enrich existing places** (Tab Info, the removal's question, Docker's page) | no new surface; stage 1 is exactly this | no place answers "where did it go" across checkouts |
| **A right-slot pane** | one checkout's detail fits it | the slot is one (CLAUDE.md) and belongs to the tab's work; a Mac-wide list does not belong in a tab's slot |

### 5.4 What is deliberately left out, and what #376 put in

- **A treemap or sunburst** (D-15). It is what people picture, and it is the wrong first tool here: the question has few, large answers ("these nine build folders, Docker, the transcripts"), which a sorted list with bars gives in one screen, by keyboard, readable by VoiceOver, exportable and filterable. A treemap of a checkout is mostly `node_modules`, drawn as ten thousand slivers, and needs a canvas with its own hit-testing, keys and accessibility. #376's list-with-shares is the right call.
- **A large-file finder across the home.** The first draft of this analysis left it out, for the prompts of 3.5 and because a film is not a checkout's business. #376 built it as Big Files with the home as the first root. It is useful — the largest thing on a developer's disk is often not in any checkout (a VM image, a model, an old archive) — and it stays, as **Folders**, with three changes (6.5): it scans what the person points it at, not the home by default; it passes over protected folders unless the scan starts inside one; and its Move to Trash goes through the one reclaim path.
- **A duplicate finder.** It means reading and hashing contents, which this feature never does (9.1), and on APFS the cheap duplicates are clones that cost nothing. Not planned.
- **"Junk" cleaning** of any kind: caches by age, "leftovers" of removed apps, logs, language files, "system data". Section 4.3 is the reason. #376 has two rows that lean that way — old installers in Downloads, and mise's "old" versions — and D-9 asks whether they stay.
- **An uninstaller, emptying the Trash, thinning snapshots, purging purgeable.** macOS's own.
- **A menu bar item or a background monitor.** The light level runs only while a window shows.

## 6. The recommended design in detail

### 6.1 Keep, fix, add

**Keep, as merged:**
- the catalogue as a pure table with exactly one way to clean each row, and a row only for a folder that exists;
- Docker's rows from the engine's own numbers, cleaned only by the Docker page's Clean Up;
- the folder scanner's tree (`DiskFolder`), its bounds said as "at least", its level-by-level list with shares;
- reading only while shown, and cancelling when hidden;
- the Trash and never `rm`; a question before everything, showing exactly what runs or goes;
- the low-disk levels, the rail's dot, "nothing is ever cleaned on its own";
- `AppEnvironment.diskHome` for isolated runs;
- what grew, as a comparison of two scans.

**Fix** (stage 0 unless marked; the numbers are 2.4's):

| # | Fix |
|---|---|
| 1 | Move to Trash goes through `DiskReclaimCheck` and `DiskGate` (6.8): a list of what is never taken, identity compared at the press, a scan older than 10 minutes read again first, what runs inside named. In stage 0 the check is the never-list and the identity; the classes come in stage 3 |
| 2 | The old-installers row is not built when Caches opens: it becomes a row "Old installers in Downloads — Look…", which lists Downloads only when pressed (D-9). Big Files' first root is the selected tab's checkout, or nothing ("Choose Folder…"), never the home unasked (D-3). A scan passes over the protected folders of 3.5 unless it starts inside one, as it already does for the sandboxes, and names them in one row: "not read: Desktop, Documents, Downloads, iCloud Drive — choose one to scan it". Every walking thread sets the materialise-off policy |
| 3 | Walks run on a GCD queue of their own (`.utility`), their results hopping to the main actor as values; the blocks spelled `@Sendable () -> Void` |
| 4 | A command is typed into the new tab and left for Return (D-7), or — if the owner keeps "run" — vocabulary rule 11 gains the exception in words. `brew cleanup -s` becomes `brew cleanup -s --prune=all` only if that is what is meant, and the question says it removes old installed versions; the dry run is offered first where the tool has one (`brew cleanup -n`). "Could go" counts a row whole only where its command removes the whole (`go clean -cache`, `uv cache clean`, `npm cache clean`, the Trash rows) and says "up to" for the rest. mise's row lists the versions a `mise.toml` or `.tool-versions` in a known checkout pins and leaves them out |
| 5 | Stage 1: hard links once, clone facts kept, Size and Frees (7.4). Stage 0: the free line says "available" and, when the plain figure is more than 1 GB lower, "about N of it purgeable" |
| 6 | The Change column is blank ("—") for a path deeper than the snapshot or absent from it; changes are not computed for a partial scan; `measuredAt` is set when a measurement finishes, and rows left "measuring" by a cancel are measured again on return |
| 7 | A folder whose device differs from the root's is a row "another volume — not read", not descended |
| 8 | Stage 5: the history keeps bytes per checkout and class, no folder names (6.10, D-14). Stage 0: nothing; the file stays as merged until then, or is switched off (D-14) |
| 9 | Stage 1: one census, so two windows and Tab Info share a result. The guard reads only while a window is visible and on the system's low-disk notification (6.9). `quoted()` becomes `ShellWord` |
| — | An unreadable subfolder is counted and makes the row "≥ … (N folders not readable)". Other volumes holding a known checkout are read by the guard too |

**Add:** the tab's slice (6.3); classes (6.4); Checkouts, Agents and Volume (6.5); the scope ladder and the links; Size and Frees; the review sheet (6.8); the tab's low-disk mark (6.9); the agents' tools (Section 8).

### 6.2 Words

| Word | Means |
|---|---|
| **Size** | bytes allocated on this Mac for what is under the row, as `du` counts: hard links once, a clone in full, a sparse file by what it holds, an iCloud placeholder as 0 |
| **Frees** | what removing exactly this row would release, at least: Size less what is still referenced from outside it (other links, other clones). Never said without "about" or "at least". It replaces the merged "could go" |
| **Shared** | Size − Frees, with what it is shared with when known ("with pnpm's store", "with 2 other worktrees' clones") |
| **Class** | what a row is, by rule (6.4): Source, Build output, Dependencies, Cache, State, Not recognised |
| **Comes back by** | the sentence a class carries: "a build", "`pnpm install` (needs the network)", "never — it is not kept anywhere else" |
| **Checkout** | a main checkout or a worktree, as everywhere in Overterm |
| **Repository's share** | the main checkout's `.git`: counted once, on the repository's row, never spread over its worktrees |
| **Elsewhere** | the volume's used space less everything listed: not read |
| **Available** | the volume's figure for important use, the one the guard reads; "free" is not used for it |

Sizes are said in decimal units as Finder does (1 GB = 10⁹ bytes), with `Text(verbatim:)`. One formatter: `DiskBytes` and `UsageBytes` become one.

### 6.3 The tab's slice

Built on the merged scanner: Tab Info asks the census (7.1) for the tab's checkout, and the census runs the same scan Big Files runs on a chosen folder — one tree, kept once, shown twice.

Tab Info's section, after stage 1:

```
DISK                                            5.2 GB · frees about 4.9 GB
  Build output      ██████████████░░░░   3.6 GB   .next, node_modules/.cache
  Dependencies      ████░░░░░░░░░░░░░░   0.9 GB   node_modules — 0.3 GB its own, the rest pnpm's store
  Source and git    ██░░░░░░░░░░░░░░░░   0.5 GB
  Other             █░░░░░░░░░░░░░░░░░   0.2 GB   data/, tmp/
  Macintosh HD: 40 GB available of 994                         Show in Disk
```

- By class first, the largest folders named in each. The six-largest-entries list stays one click away ("By folder").
- "frees about" appears only when it differs from the size by more than 5%.
- A worktree says the repository's share beside it, not in it: "shares `shop`'s 900 MB .git with 6 other worktrees".
- **By agent**, when the tab's checkout has any: "Claude's transcripts for this checkout: 410 MB" (a folder Claude names after the checkout's path, sized by the census, never opened), and "made by an agent: 3 worktrees, 11 GB" on the main checkout's row (from `git worktree list` and the task records).
- The volume's line is the guard's figure: no walk.
- The walk is cached by checkout, read again only when stale, cancelled when the popover closes — as today, and about 17 times faster.
- "Show in Disk" opens the surface at the Checkout scope: the Folders list rooted at this checkout, with its classes. Before the lift (stage 1) it opens Activity ▸ Disk ▸ Big Files at that folder, which the merged `open(_:)` and `chooseFolder` already support.
- Read only. No verb lives in Tab Info (D-5).

**The questions that already exist** each gain one line, from the same cached scan: Remove Worktree…, Clean Up Merged, Finish Task, Archive Task say "frees about 3.9 GB; 3.2 GB of it build output". When no scan is cached the line says "measuring…" for up to 2 s and is then left out; the question never waits for a walk.

**The marks** (stage 4):
- **the strip**: the attention chip counts a tab whose command ended with "No space left on device" (6.9), in the words rule 12 asks for;
- **the pane header**: a small label, "disk full — 180 MB", on that pane, as `TerraformRunWarningLabel` and Kubernetes' pane warning sit there; it goes when the volume has room again;
- **nothing while the disk is fine.** A checkout's size is not a pill: it would be a number on every pane that changes nothing.

### 6.4 Classes, and how a folder is recognised

One pure table, `DiskRules` (`Sources/OvertermCore/Disk/`), tested row by row. A rule is **a folder's exact name, a marker beside it, and a class**:

| Class | Rule: folder (marker in the parent) | Comes back by |
|---|---|---|
| **Build output** | `.build` (`Package.swift`); `target` (`Cargo.toml` or `pom.xml`); `DerivedData` (an `.xcodeproj`/`.xcworkspace`, or under `ios/`); `.next`, `.nuxt`, `.output`, `.svelte-kit`, `.turbo`, `.parcel-cache`, `.angular`, `.vite`, `storybook-static` (`package.json`); `dist`, `build`, `out` (**only** `package.json` or a build file beside it **and** ignored by git, below); `__pycache__`, `.mypy_cache`, `.pytest_cache`, `.ruff_cache`, `.tox`, `.nox` (a `pyproject.toml`, `setup.py` or `requirements*.txt` up to the checkout); `.gradle`, `build` (`build.gradle(.kts)`); `zig-cache`, `.zig-cache`, `zig-out` (`build.zig`); `_build` (`mix.exs`); `.dart_tool` (`pubspec.yaml`); `cmake-build-*` (`CMakeLists.txt`); `bin`, `obj` (`*.csproj`); `.stack-work`, `dist-newstyle` | a build |
| **Dependencies** | `node_modules` (`package.json`); `Pods` (`Podfile`); `.venv`, `venv` (**`pyvenv.cfg` inside it**); `vendor/bundle` (`Gemfile`); `deps` (`mix.exs`); `.terraform/providers`, `.terraform/modules` (a `.tf` file beside `.terraform`) | the install command, named; **needs the network** |
| **Cache** | a folder with a `CACHEDIR.TAG`; `.swiftpm`; the catalogue's rows (6.5) | the tool, as it needs it |
| **State** — never offered | `.git`; `.terraform` itself (`terraform.tfstate`, `environment`: the backend's record and the selected workspace) and any `*.tfstate`; `.env*`; a folder a container mounts (from Docker's list) or a running process holds open (`WorktreeProcesses`); `.claude`, `.codex`; a `data`/`pgdata`/`*.sqlite*` by name | never: it is kept nowhere else |
| **Source** | everything git tracks | git |
| **Not recognised** | everything else | not said |

The sources are kondo's and npkill's lists [doc], narrowed. Three conditions hold for every rule, and each is a test:
1. **The marker is required**, in the folder's parent (or where the rule says). A `target` with no `Cargo.toml` beside it is Not recognised. kondo's "any `*.py`" is not a marker here.
2. **Git must ignore it and track nothing inside it.** One `git ls-files` for the checkout (through `Git.run`, as `TerraformRootScan` does [code]) gives the tracked paths; a candidate with a tracked file under it is Source. Then `git check-ignore` on the candidates, in one call. A build folder someone committed stays theirs. This is Mole's one sound protection, made a precondition.
3. **It is inside a checkout Overterm knows**, at any depth, and is not a symlink.

Generic names (`build`, `dist`, `out`, `bin`, `obj`, `vendor`, `deps`, `env`) are the dangerous ones: they need their marker **and** the ignore. `env` is not a rule at all.

A class is never raised by the person into something offered (no "treat `data/` as build output" setting): the list of rules is the code's, and a wrong rule is a bug with a test. A setting can only take a rule away (`disk.ignoredRules`, D-17).

The merged catalogue's rows are the Cache class outside a checkout; `DiskCaches` stays the table for those and `DiskRules` is the table for what is inside one. Signalbox's Projects found build output by looking for projects on the disk; here nothing is looked for — the checkouts are the ones Overterm already knows (6.5).

### 6.5 The page

After the lift (stage 2). Before it, the same lists are the merged section's parts.

```
┌ Disk ─────────────────────────────────────────────────── scope: Mac ▾ ── ✕ ┐
│ Macintosh HD   ███████████████████████████░░  40 GB available of 994             │
│                about 3 GB of it purgeable · 1 local snapshot · measured 12 s ago │
├──────────────┬───────────────────────────────────────────────────────────────────┤
│ Checkouts 14 │ NAME              SIZE    FREES   BUILD   DEPS   USED      WHERE   │
│ Tools     19 │ ▾ shop  (7)      31 GB   30 GB   19 GB   8 GB                      │
│ Folders      │     .git          0.9 GB  0.9 GB                           shared  │
│ Agents     3 │     main          4.1 GB  3.2 GB  2.0 GB  1.1 GB today     “web”   │
│ Volume       │     feature-x     5.2 GB  4.9 GB  3.6 GB  0.9 GB today     “api” ● │
│ What Grew    │     fix-login     4.4 GB  4.3 GB  2.9 GB  1.0 GB 16 d ago  merged  │
│              │ ▸ notes (2)       1.2 GB  1.2 GB  0.8 GB                           │
│              │ Elsewhere on this Mac — not read          412 GB                   │
└──────────────┴───────────────────────────────────────────────────────────────────┘
```

**The header** is the volume's, from the guard: available, total, "about N purgeable" when the two figures differ by more than 1 GB, the snapshot count when there are any, and the reading's age. Under the low-space line it carries the merged banner. A second volume appears only if a known checkout is on it.

**The scope** (the ladder, top right, and `:` in the command bar): **Mac** — every checkout Overterm knows, and the tools; **Checkout** — one, opened to its folders; **Tab** — the selected tab's checkout, following the selection. A link from a tab opens at Tab; ⌥⌘V opens at the last scope used (D-6). Tools, Agents and Volume are the Mac's at every scope and say so.

**Sections:**

1. **Checkouts** (new; what Signalbox called Projects). A `ResourceTable` grouped repository → checkout → folder.
   - Which checkouts: every window's tabs' checkouts, every worktree their repositories list (`git worktree list`, which is how an agent's `.claude/worktrees/…` appears without Overterm knowing the agent made it), and the task records' worktrees. Nothing is discovered by walking.
   - Columns: Name, Size, Frees, Build, Deps, Used (the newest modification among its top-level entries), Where (its tab's title, "merged", "no tab", "agent: Claude", a dot when something runs in it). Hidden by default: Files, Shared, Cache, Other, Path, Volume.
   - A checkout opens to its classes' folders, largest first, then "Source and git", then "Other". A folder opens one level at a time from the kept `DiskFolder` tree, not walked again.
   - `G` cycles the grouping: by repository (default), by class ("Build output — 61 GB in 9 checkouts"), by tab group, flat.
   - "Idle" is said, never acted on: `is:idle` filters checkouts with no tab and no change in 30 days, which is Signalbox's rule as a filter.
   - Worktrees safe to remove are the ones Clean Up Merged already finds; the row's verb is Remove Worktree…, the existing removal, never `--force`.
2. **Tools** (the merged Caches, renamed because half its rows are not caches). The catalogue as merged, with 6.1's fixes, plus rows the features give through a small hook (`DiskSource`, 7.9):

   | Added row | Its numbers come from | Its verbs |
   |---|---|---|
   | Simulators | `simctl list -j` (`dataPathSize`, `lastUsedAt`), `simctl runtime list -j` (`sizeBytes`, `deletable`) [measured: the field names] | Clean in a Tab: `xcrun simctl delete unavailable`; a runtime: `xcrun simctl runtime delete <id>` |
   | Xcode: Archives, iOS DeviceSupport | a walk of their folders | Reveal in Finder |
   | Terraform | Overterm's own plugin cache (`AppEnvironment.terraformCacheDirectory`) | Move to Trash |
   | Overterm | the support folder by subfolder: scrollback, checkpoints, browser data, downloads, screenshots, exports | each one's existing way where there is one; else Reveal |
   | Agents' containers | `AgentContainerRecord`s and the engine's sizes | the Docker page's |

   A tool's moved folder is found where the pane's environment or the tool's config file names it only if that costs no process: `GOMODCACHE`, `CARGO_HOME`, `UV_CACHE_DIR`, `HOMEBREW_CACHE`, `XDG_CACHE_HOME` from Overterm's own environment. Overterm does not run the tools to ask them.
3. **Folders** (the merged Big Files). The scanner as merged, with 6.1's fixes: rooted at the scope's checkout by default, or at a folder chosen in the open panel (which macOS approves without a prompt [doc]); "Scan Home…" is a button with a sentence about what macOS will ask (D-3). Inside a known checkout its rows carry their class and Frees; outside one they are Not recognised.
4. **Agents** (new, stage 4), read only.
   - **Transcripts and sessions**, per agent and per project: Claude's `projects/<project>` folders — the folder's name is the checkout's path as Claude encodes it, so each maps to a checkout's row without opening a file — and Codex's `sessions`, by month. The row says the agent's own retention in the agent's words ("Claude Code removes transcripts after 30 days — `cleanupPeriodDays`") and has no cleaning verb. **Memory folders are named State and never offered.** In a Folders scan that reaches `~/.claude` or `~/.codex`, those rows are State too.
   - **Agents' worktrees**: the checkouts whose task record or path says an agent made them, with their task's state; the verbs are the checkout's.
5. **Volume.** The header's figures spelled out and labelled by where each comes from: the three capacity keys; the container's other volumes; local snapshots with their dates (read only, "Time Machine removes these itself, usually within a day"); what is listed and what is Elsewhere; "Open Storage Settings", "Open Disk Utility".
6. **What Grew** (stage 5): 6.10.

**The detail** (↩ on a folder still opens it, as merged; Space shows the detail, a `ResourceDetailPane`): what the row is and why Overterm says so ("`target` beside `Cargo.toml`, ignored by git, nothing tracked inside"), Size and Frees with what the difference is shared with, newest and oldest change, what comes back by, what runs in it, its verbs.

**Empty and error states** are `ResourceStateView`s: "No checkouts are open — Disk lists the checkouts of your tabs and their worktrees." / "macOS did not let Overterm read this folder."

### 6.6 Keys

The structural keys are the vocabulary's (rules 1–6); the letters are Docker's and Kubernetes' where the verb is the same. The merged section's keys that change are marked.

| Key | Does |
|---|---|
| ↩ / Esc | open a folder or a group / go up (as merged) |
| Space | show or hide the detail |
| `/` | filter: `name:`, `is:regenerable`, `is:shared`, `is:stale`, `is:merged`, `is:idle`, `is:running`, `class:build`, `-word`, `a\|b`, and sizes, `>1gb` |
| `:` | the command bar: a section, a scope, a checkout |
| `G` | the next grouping |
| `?` | the keys (`KeySheet`) |
| `x` | tick a row for the review (mark, then act) |
| ⌫ | Move to Trash… — asked; with ticked rows, the review sheet. **Was `k`**, which stays as an alias while Disk is Activity's section and goes with the lift |
| `c` | Clean: the tool's command in a new tab |
| `o` | reveal in the Files panel (⌥`o`: in Finder) |
| `g` | go to its tab |
| `r` | measure again (as merged) |
| `a` | Ask an Agent About This Folder… (the sizes and classes as text, rule 10) |
| `S` `F` `N` `U` | sort by Size, Frees, Name, Used |

A key that cannot act says why in the status line, in the verb's own reason (rule 6): "`node_modules` is not offered: 2 processes run in it".

### 6.7 Verbs

One `ResourceVerb` list a row, as merged; `DiskReclaimCheck` (pure, shaped like `ActivitySignalCheck` and `KubeProcessCheck`) decides each verb for each row and says why not.

| Verb | On | What it does |
|---|---|---|
| **Show in Files** / Reveal in Finder / Go to Tab / Copy Path / Open | any row | navigation |
| **Measure Again** | any row | marks it stale and reads it |
| **Remove Worktree…** | a worktree | the existing removal, unchanged, with Disk's line in its question |
| **Clean Up Merged…** | a repository | the existing one |
| **Clean Up…** | Docker's rows | the Docker page's own (as merged) |
| **Clean in a Tab** | a tool's row with a command; a checkout's Build output where the ecosystem has a clean (`cargo clean`, `swift package clean`) | the command in a new tab, typed and left for Return (D-7); the dry run first where one exists |
| **Move to Trash…** | Build output and Dependencies inside a checkout; a DerivedData project folder; the merged catalogue's Trash rows; Overterm's own caches; and, behind the never-list, a Not recognised row of a Folders scan (D-8) | 6.8 |
| **Ask an Agent About This Folder…** | a checkout's rows | the row's sizes and classes as text into ⌘L's sheet; never a path outside the agent's checkout |

Not a verb anywhere: Delete, Empty Trash, Thin Snapshots, anything on State beyond navigation.

### 6.8 Reclaiming: the one path

Everything Overterm itself removes goes through `DiskReclaim`, and only through it: the merged `diskTrash` becomes its one caller of `trashItem`.

**The never-list** (stage 0; pure, a tested table). Move to Trash is not offered, with the reason said, for:
- the home, a volume's root, a known checkout's own folder (the way is Remove Worktree…), or any ancestor of one;
- a folder with a `.git` inside it at its top (a repository Overterm does not know is still a repository), and `.git` itself;
- the State names: `.ssh`, `.gnupg`, `.kube`, `.aws`, `.config`, `.claude`, `.codex`, `.docker`, `.terraform`, `*.tfstate`, `.env*`, a `Library` folder's direct children, a keychain, a `*.sqlite*`, a `*.photoslibrary` or any package macOS draws as one file;
- the home's direct children (Desktop, Documents, Downloads and the rest): a scan can open them, not take them whole;
- a symlink, a mount point, anything on another volume than its root;
- a row from a partial scan ("at least"), and a row whose folder could not be read whole.

**Before the question** (`DiskReclaimCheck`; each a refusal with its sentence):
1. not on the never-list;
2. inside a known checkout: its class is Build output or Dependencies by a rule (stage 3; until then a checkout's inside is Reveal only), git tracks nothing inside it and ignores it (read at the scan, read again at the press);
3. no process runs in it or holds a file open in it (`WorktreeProcesses`' read, at the press). If one does, the verb is greyed with their names and "Show in Activity";
4. no container mounts it (Docker's list);
5. its checkout has no terraform write running (`TerraformRunRegistry`);
6. the scan that listed it is not older than 10 minutes — else "Measure Again" first.

**The question** — the merged `WriteConfirmation` with `destroys: true` (Return is Cancel's; rule 7), with the class's sentence and the honest figure:

> **Move “target” to the Trash?**
> In ~/src/shop/feature-x
> Build output — `cargo build` makes it again. 22 GB in 81,400 files; frees about 22 GB **once the Trash is emptied**.
> [ Cancel ]  [ Move to Trash ]

For Dependencies: "`pnpm install` downloads them again — it needs the network. 1.8 GB here; 1.5 GB is shared with pnpm's store, so this frees about 0.3 GB." For a Not recognised row: "Overterm does not know what this folder is. Nothing here says it can be made again."

**For several rows**, the review sheet (stage 3) — DaisyDisk's Collector as a sheet: every ticked row with its checkout, class, Size and Frees; the totals ("14 folders in 6 checkouts · 41 GB · frees about 38 GB once the Trash is emptied", Frees over the union, 7.4); the rows refused since they were ticked, with why, already taken out; then one button. Not recognised rows cannot be ticked: they go one at a time.

**A name is typed** (rule 8's shape) for: a Not recognised folder of 1 GB or more; more than 10 folders at once; Dependencies in a checkout with a tab open; anything in the main checkout of a repository with a production Terraform root or a production Kubernetes binding. What is typed is the folder's or the checkout's name, or "N folders".

**At the press** (`DiskReclaim.run`, off the main thread, one row at a time):
1. the checks are read again for that row; one that fails is skipped and said;
2. the folder's identity is compared with the scan's (device and inode, `fileResourceIdentifier`, which `DiskFolder` gains); a different folder at the same path is skipped;
3. `DiskGate` is asked;
4. `FileManager.trashItem(at:resultingItemURL:)` — and nothing else. No `removeItem`, no `rm`, no shell;
5. a failure (no Trash on that volume, permission) is said for that row and nothing falls back;
6. the row is replaced by "in the Trash — N GB until emptied", the tree follows without a scan (as merged), and the checkout is marked stale.

What it never does: delete permanently (D-10), act on a pattern or a name across checkouts without each folder listed, act on anything that was not a row on screen, continue after the sheet is closed.

**`DiskGate`**, the isolated-run gate (`AppEnvironment.guardsDisk`, as `guardsSignals`): in a scenario, a layout dump or a unit test, `DiskReclaim` acts only under `diskHome` and the roots the run registered, and the "Trash" is a folder of the run's own. It is checked in `DiskReclaim` and again in the one function that calls `trashItem`, so neither a gate handed in nor a new caller widens what a test can move. With it, a scenario can finally press the button — the merged ones can only cancel.

### 6.9 Low disk

As merged: the levels, the setting, the rail's dot, the banner. Changed and added:
- **When it reads.** While a window is visible, every 60 s as merged, and at once on `kNotifyVFSLowDiskSpace` (3.10 [spike: that it arrives]). Not while no window shows.
- **Which volumes.** The home's, and any other volume a known checkout is on.
- **The line** (D-11). 10 GB as merged is a fair default on a 1 TB disk and a constant alarm on a 256 GB one that a developer keeps nearly full; the alternative is "10 GB or 2% of the volume, whichever is smaller, never under 2 GB".
- **One notification a crossing**, through `AttentionNotifier`, not again until the figure has been above the line (off by setting).
- **A command that died of it** (stage 4): when a pane's command finishes with a failure (`COMMAND_FINISHED`, which `CommandLedger` already assembles) **and** the volume is under 1 GB **or** the pane's last screen lines carry `No space left on device` / `ENOSPC` / `errno 28`. The screen is read only on that signal, as `TerraformPaneMonitor.asks` reads only on its signals. The tab is marked "disk full — 180 MB available"; its pane header carries the label; the Inbox's card offers Show in Disk.

Not done: stopping, pausing or warning a process because the disk is filling; that is the person's decision and Activity's verbs.

### 6.10 What Grew (stage 5)

The merged comparison stays for a Folders scan. For the Mac's scope it becomes a section, fed by the census:
- a **checkpoint** is the census's aggregate at a moment: per checkout and per class, and per tool, bytes — no folder names below the class. One is taken when the page closes after a whole read, at most one an hour;
- the section lists the difference between now and a chosen checkpoint, largest growth first: "`api` build output +9.1 GB", "Docker build cache +6.0 GB", "Claude transcripts +0.4 GB", "Elsewhere +2.3 GB";
- kept in `AppEnvironment.diskScansDirectory`, 90 days, bytes and checkout identifiers only. The merged per-folder snapshots are kept in memory for the session, or on disk only for a root inside a known checkout (D-14);
- it never claims a cause: "+9.1 GB" is two readings of the same folder, not an attribution of the volume's change.

### 6.11 Settings and shortcuts

`SettingsSchema` entries. Before the lift they stay under Activity ▸ Disk as merged; with it they move to a Disk section.

| Key | Kind | Default | |
|---|---|---|---|
| `disk.enabled` | toggle | on | the page, the guard, the marks and the tools; Tab Info's section stays. Replaces the guard's dependence on `activity.enabled` |
| `disk.lowSpaceGB` (merged as `activity.lowDiskGB`) | integer, GB | 10 (D-11) | the line for the low-disk mark |
| `disk.lowSpaceNotifies` | toggle | on | the notification at a crossing |
| `disk.ignoredRules` | list | [] | rules by name never offered (it only narrows) |
| `disk.history` | toggle | D-14 | what grew kept on disk |
| `disk.agentAccess` | toggle, `heldWhenEditedOutside` | on (D-13) | "Agents can read disk use — their own checkout's and the volume's" |

No `disk.agentWrites` is declared (D-12).

`KeyCommands`: `disk.page` "Disk" ⌥⌘V (D-1). ⌥⌘D is Changes' and ⌃⌘D is macOS's Look Up; ⌥⌘V is in neither `KeyCommands` nor, by the comments in `Keybindings.swift`, Ghostty v1.4.0's macOS defaults [code; checked again when the key is added].

## 7. Data layer

### 7.1 One census for the app, under the merged readers

```
DiskCensus (main actor, one for the app)          want(level, owner) / unwant(owner)
   │   the kept trees by root, the stale flags, the volume's figures
   │   a serial GCD queue, .utility, for the walks
   ├─ DiskSpaceGuard    the volume's figures (merged)                          light
   ├─ DiskWalk          fts over one root → DiskFolder tree (the merged type)  a root
   ├─ DiskRules         pure: a tree + git's lists → classes                   a checkout
   ├─ DiskSizes         pure: Size, Frees, Shared for any set of nodes         a root
   ├─ DiskCaches        the catalogue (merged)                                 full
   └─ DiskSource        what the features registered: simulators, Terraform…   full
```

- **Readers say what they want** (`want(.volume | .root(url) | .tools | .checkouts, owner:)`), keyed by owner and held weakly, as `ActivityMonitor` does. Two windows on the page and an open Tab Info wanting the same checkout cause one walk and share one tree.
- **Levels:**
  - *volume*: wanted by any visible window. The guard's read.
  - *a root*: wanted by an open Tab Info, a removal's question, an agent's call, the Folders list. One walk.
  - *tools* and *checkouts*: wanted only by the page's section while it is on screen in a visible window (the merged `visible` gate, fed by `visibilityChanged`'s emitted value and `occlusionChanged`).
- **Nothing is read when nothing wants it.** No timer exists except the volume's, and it stops with the last visible window.
- The merged `ActivityDiskModel` keeps its shape and loses its own tasks: `measure()` and `scan()` become `want`s, its `caches` and `scanned` are what the census publishes.

### 7.2 The walk: one, where there are three

`DiskWalk.scan(root:limits:isCancelled:progress:) -> DiskScanResult`, blocking, called only on the census's queue. `DiskScanner.scan`, `DiskSizer.measure` and `DiskUsage.measure` stay as names and become thin calls into it, so their callers and tests do not change:
- `fts_open` with `FTS_PHYSICAL | FTS_NOCHDIR | FTS_XDEV`: symlinks are entries, never followed; **one volume**, by device, which replaces the six excluded paths;
- the materialise-off policy set on the thread first (3.4);
- per file: `st_blocks × 512` as allocated, `st_nlink`, `st_ino`, `st_flags` (dataless, compressed), modification time. A file with more than one link is counted at its first name only. For files whose extended flags say they may share blocks, one `getattrlist` for the private size, clone id and clone count — so the extended read is paid only for clones [spike: the flag's own cost];
- the merged skips stay (the two sandbox folders), joined by the protected folders of 3.5; each is passed over unless the root is inside it, and named in the result;
- a nested `.git` (a submodule, another checkout inside) is a boundary: its tree is a child node of class State, summed but not classified;
- the merged tree: a `DiskFolder` for a folder of 1 MB or more, the 30 largest files in each, the rest folded;
- **bounded** as merged — 180 s, 8,000,000 entries, depth 48 for a chosen folder; 60 s and 2,000,000 for a checkout or a cache — checked with the cancellation every 4,096 entries; past a bound the result is partial, everything said from it is "≥", and nothing from it is reclaimable;
- errors are counted by kind (not permitted, gone, dataless) and kept on the node, never swallowed.

Single-threaded `fts` was 17 times faster than the `FileManager` enumerator on a warm tree here (3.6). Whether the merged eight-way listing beats one `fts` thread on a cold disk is not known [spike, stage 1]; if it does, the eight workers each run `fts` on a subtree. The interface does not change either way.

### 7.3 What a scan keeps

The merged `DiskFolder` tree, plus what Frees needs:
- per node, added: the folder's device and inode (for the identity check), newest change, error counts, and its class once ruled;
- two side tables for the whole scan: files with more than one link (inode → links seen, by top node), and clones (clone id → count seen, clone count, bytes, by top node). Only shared files enter them; in the probe's tree that is none, in a pnpm tree it is most;
- [estimate] under 1 MB kept for a 400,000-file checkout without clones; the tables are capped (200,000 entries), past which Frees says "not known — too many shared files" and the row is not offered.

### 7.4 Size, Frees, Shared, without counting anything twice

For a set of nodes R (one row, or the review's ticked rows together):
- **Size(R)** = the sum of allocated bytes of the files under R, each inode once.
- **Frees(R)** =
  - every file with one link and not shared: its allocated bytes;
  - every file with several links: its bytes if all `st_nlink` of them are under R, else 0;
  - every clone family (one clone id): its bytes **once** if the clones seen under R equal the family's clone count, else 0 — plus each member's private size, which covers blocks a member changed since it was cloned.
- **Shared(R)** = Size(R) − Frees(R), with the reason: "links outside" (a store), "clones outside".

Consequences, each a unit test on a tree the test builds:
- three clones in one folder: Size 60, Frees 20; one of them alone: Size 20, Frees 0;
- a pnpm `node_modules` by links: Size large, Frees small; the same ticked together with the store: Frees is the whole;
- the review sheet's total is Frees of the **union**, never the sum of the rows' Frees — two worktrees' clones of the same dependency free nothing apart and everything together, and the sheet says the true figure;
- a repository's rows never count `.git` under a worktree: it is the repository's node.

Across scans (two checkouts scanned at different times) the tables are joined by clone id and by (device, inode); a family whose members sit in a checkout not scanned yet reads as "shared outside" — the conservative answer.

What it cannot know, and says: blocks held by a snapshot (3.3), and partly shared files' exact overlap [spike]. Hence "about" and "at least".

### 7.5 Budget

- Warm, measured: ~650,000 files a second. A full read of ten checkouts of 300,000 files is about 5 s of one `.utility` thread, once, after which only stale ones are read.
- Cold: assumed ten times that until stage 1 measures it. The page shows rows as they finish, largest-known first, and never blocks on the whole.
- One walk at a time on the serial queue (the merged four-at-a-time for caches becomes a second, concurrent queue of width four if the spike says the disk rewards it); a visible Tab Info's checkout jumps the queue.
- The volume level: one call a minute and on the system's notification.
- A scenario, `diskPerf`, holds the line: a synthetic checkout of 200,000 files read in under 2 s, the main thread never blocked over 16 ms during it.

### 7.6 Staying fresh

- A root is **stale** when FSEvents reports a change under it since its scan. The window already watches its checkouts (`DirectoryWatcher`); the census listens to the same events and keeps one bit. The catalogue's rows keep the merged ten minutes.
- Stale never starts a walk by itself. A stale checkout is read again when a reader wants it and it has been quiet for 5 s (a build is still writing otherwise), at most once every 30 s.
- `MustScanSubDirs` and a dropped stream mark the root stale whole.

### 7.7 Memory, and what is on disk

Trees are kept in memory, for the session. On disk: only what grew's checkpoints (6.10). A cache of folder names and sizes is a map of the person's work, on disk, for a saving of one walk a launch; and a stale cache shown as current is the lie this feature is against.

### 7.8 Threading

- Walks run on the census's own `DispatchQueue`s, never in a `Task` (2.4's third finding); their blocks are spelled `@Sendable () -> Void` (CLAUDE.md).
- Trees cross to the main actor as values, one hop. `DiskFolder` is a class today and is mutated in place by a Move to Trash; it stays main-actor-owned once handed over.
- Git goes through `Git.run`.
- `notify_register_dispatch`'s handler is built in a `nonisolated` function (CLAUDE.md: a closure written in a `@MainActor` type traps when the system calls it elsewhere).
- No `lazy.compactMap(…).first` over the file system or the process tree.

### 7.9 Modules

| Where | What | Why there |
|---|---|---|
| `Sources/OvertermCore/Disk/` | `DiskRules`, `DiskSizes`, `DiskFolder` and `DiskScanResult` (moved from `OvertermActivity`), `DiskWalk`, `DiskReclaimCheck`, `DiskText`, `DiskBytes`; `DiskUsage` moves here from `Info/` | pure or system-only; `DiskUsage` already walks from the core; the tests' fastest |
| `Sources/Overterm/Disk/` (the shell) | `DiskCensus`, `DiskSpaceGuard` (moved), `DiskReclaim`, `DiskGate`, `DiskSource` (the hook) | Tab Info and the removal's question are `OvertermShell`'s and the Docker and Simulator features register sources: all must reach the census, and the shell cannot name a feature above it. Activity's census is in the shell for the same reason (docs/architecture.md) |
| `Sources/OvertermActivity/` until the lift, then `Sources/OvertermDisk/` | the surface: the model, the view, `DiskCaches`, the filter and keys, `DiskMCP`, `DiskFeature.install` | a change to the page rebuilds only itself and the window |
| `Sources/OvertermShell/Window/TerminalWindowController+ActivityDisk.swift`, then `+DiskPage.swift` | the wiring, `showInDisk` | as `+ActivityPage.swift` |
| `OvertermDocker`, `OvertermSimulator`, `OvertermTerraform`, `OvertermUsage`, `OvertermAgents` | each appends a `DiskSource` in its `…Feature.install` | the features answer for themselves |

`DiskSource` is small: a name, whether it is available, an async read returning rows (name, size, reclaimable, age, verbs), and what marks it stale. Docker's is what the merged wiring already does by hand (`wireActivityDisk`'s sink on `DockerModel.$diskUsage`), made the general form.

## 8. Agents

### 8.1 What changes for an agent

Today an agent whose build fails with "No space left on device" sees an error among many, retries, and may start deleting what it guesses is safe. With Disk it can ask two questions and get words.

### 8.2 The tools

Registered as a `BrowserMCP.Provider` in the feature's `install` (`ActivityFeature.install` until the lift), offered last, behind `disk.agentAccess`. #376 planned one read-only tool, `disk_usage`, and left it out because a tool needs its routing under `Sources/Overterm/Browser`; the three below are that tool split by question, and the routing is two lines there — the bridge's "is any access on" test (`BrowserBridge.swift:60`) and the instructions' list of groups (`BrowserMCP.swift:504`) — beside the `Provider` that Activity's `port_` and `proc_` tools are registered with (`ActivityFeature.swift:8-14`):

| Tool | Answers |
|---|---|
| `disk_free` | the volume of the pane's checkout: available, total, "about N purgeable", whether it is under the low-space line, and the tab's disk note if it has one |
| `disk_checkout` | the pane's own checkout: Size, Frees, and per class the folders, largest first, with what brings each back; `path:` narrows to a folder inside it; `limit:` (default 20, at most 100) |
| `disk_worktrees` | the repository's worktrees by name: Size, Frees, last used, merged or not, whether a tab is open — no folder contents of another checkout |

All three read the census's kept scan when it is fresh (under 60 s for an agent, as Activity's `forAgents`), else ask for one read of that checkout and wait up to 10 s, else answer with what is known and "still measuring".

### 8.3 Read only (D-12)

No tool removes, trashes or cleans. The argument:
- an agent already has a shell in its checkout and its own permission prompt for `rm -rf target`; that path is the person's to allow or deny in the agent, and Overterm adds nothing by duplicating it;
- a `disk_reclaim` would be a delete with **Overterm's** authority: the question would come from the app, with the app's sheet, and the habit that sheet builds is the dangerous thing — the agent whose build failed asks at the worst moment, in a loop;
- the safe part of a reclaim tool is the knowledge (what is build output, what it frees), and `disk_checkout` already gives it. The agent can then say to the person "`target/` is 22 GB and a build brings it back", and the person presses ⌫.

The alternative, if the owner wants it (stage 6): `disk.agentWrites`, off by default, one tool, `disk_trash`, limited to Build output in the pane's own checkout, every one of 6.8's checks, asked every time through `WriteConfirmation` with the asker named (`MCPAsker`), never while a tab's command is failing in a loop (at most one ask a tab a minute).

### 8.4 What the answers contain, and never contain

- Paths **relative to the pane's checkout**; the checkout by its folder's name. Never an absolute path, never the home's name.
- Outside the checkout: the volume's figures and the repository's worktrees' names and totals. No tool's cache, no agent's transcripts, no other repository.
- Sizes, counts, classes, ages. Never a file's content — none is read.
- Every string through `Secrets` before it leaves (a folder named after a token is rare; the scrub is cheap).
- The text is plain and bounded (a few kilobytes), built by `DiskText` (pure), the same function Ask an Agent About This Folder… uses.

### 8.5 An answer, for example

```
disk_free
Macintosh HD: 180 MB available of 994 GB (about 2 GB purgeable). Under the low-space line (10 GB).
This tab: the last command ended with "No space left on device".

disk_checkout
feature-x: 27.4 GB, removing it all frees about 27.1 GB.
Build output (a build makes it again): target/ 22.0 GB; web/.next/ 1.9 GB
Dependencies (an install downloads them again, needs the network): web/node_modules/ 1.8 GB — frees about 0.3 GB, the rest is shared with a package store
Source and git: 1.1 GB
Other, not recognised: data/ 0.6 GB
Nothing here was removed. Ask the person to free space: Disk (View ▸ Disk) offers it.
```

## 9. Security and privacy

### 9.1 What is read

Metadata only: names, types, allocated sizes, link counts, inode numbers, flags, times, clone ids. **No file is ever opened**: no hashing, no preview. The merged code holds to this too. The marker check for a class is a `stat`, not a read (`pyvenv.cfg` exists; its text is not looked at). The one new content read is a known checkout's `mise.toml` or `.tool-versions`, for the versions mise's row must keep (6.1) — two small files Overterm's checkout already shows in the editor.

### 9.2 Where

- Known checkouts, the catalogue's fixed folders, and a folder the person chose.
- Never the home unasked; never a protected folder unless the scan starts inside it; never another app's container (as merged).
- Symlinks are never followed; a walk never leaves its volume; nothing walks upward. A root is canonicalised once (`realpath`), and every node's containment is by path components from that root.

### 9.3 TCC

- No prompt is provoked by opening a page: that is the rule 2.4's second finding breaks today.
- A prompt can follow only from something the person pressed with the consequence said beside it ("Scan Home… — macOS will ask about Desktop, Documents and Downloads").
- No Full Disk Access is asked for, and nothing suggests granting it. A terminal with Full Disk Access gives it to every command run in it; that is the person's decision about their terminal, not something a disk page should nudge.
- A refusal is a state ("macOS did not let Overterm read this folder"), counted in the row's "≥", and nothing retries.

### 9.4 What is kept, and the network

- The merged scan history is the only thing written, and it holds folder names (2.4's eighth finding). D-14 decides whether it stays as it is until stage 5 replaces it with aggregates.
- Nothing is ever sent anywhere: there is no network code in the feature. The tools' own commands run in the person's tab, where they are the person's.

### 9.5 Reclaiming as a security boundary

- A path reaches `trashItem` only for a row that was on screen, re-validated, with its identity compared (6.8). No string is concatenated into a path, no variable expands, no shell runs.
- The checks are structural and before any call, as `ProcessSignals`' refusals are; the policy is pure and tested as a table (row × state → verb or reason).
- The residual race: between the last check and `trashItem`, another process could swap the folder. The identity check narrows it to microseconds; the Trash, not a delete, is what makes the remainder recoverable — the reason a permanent delete is not built (D-10).
- A checkout's own settings cannot widen anything: rules are code; `disk.ignoredRules` narrows; `disk.agentAccess` is held when settings.json is edited outside the page (`SettingSpec.heldWhenEditedOutside`), since an agent can write that file.

### 9.6 Agents

8.4. An agent learns its checkout's folder sizes, which it could measure itself with `du`; it does not learn other repositories' names, other agents' transcripts' sizes, the home's folders, or what tools are installed.

### 9.7 Commands

A command is from a fixed table in code (`DiskCaches`, pure, as merged), with no interpolation except mise's tool and version names and a simulator runtime's identifier, quoted by `ShellWord` [code: `Sources/OvertermCore/ShellWord.swift`]. mise's names come from folder names on disk: the quoting is what stands between a folder named with a `;` and the person's shell, which is one more reason for one quoting function with its own tests, and for typing over running (D-7).

### 9.8 Isolated runs

As merged: `AppEnvironment.diskHome` for every read, the guard's `override`. Added: `AppEnvironment.guardsDisk` and `DiskGate` for the Trash (6.8); the census refuses any root outside the run's own support or temporary folder. `make test` and `make e2e` never walk the person's home, their checkouts, `~/.claude`, `~/.codex`, `~/.kube`, `~/.ssh` or Docker's data, and never move anything to the real Trash.

## 10. Testing

### 10.1 What stage 0 adds to the merged tests

One test per finding of 2.4, each written to fail on `61dbc146` first:
- **the never-list**: every entry refused with its sentence; a checkout's own folder points to Remove Worktree…; a `.git` at a folder's top refuses the folder;
- **identity**: a folder replaced between the scan and the press is skipped;
- **the gate**: `DiskReclaim` refuses a path outside the run's roots even when handed a permissive gate (as `ActivitySignalGate`'s double check is tested);
- **opening Caches lists nothing in Downloads** (a recording file manager counts the listings);
- **a scan passes over the protected folders** and names them; started inside one, it reads it;
- **another volume** under the root is a row, not descended (a test mounts nothing: the walk takes the device from an injected `stat`);
- **the Change column** is blank below the snapshot's depth; a partial scan computes no changes;
- **hide mid-measure, return**: the rows are measured again;
- **no walk runs on a Swift-concurrency thread**: the walk asserts its queue's label;
- **"could go"** counts whole only the rows whose command removes the whole;
- the commands' table: each has its dry run where the table says one exists; `VocabularyTests` covers the tab's title either way D-7 falls.

### 10.2 Unit tests for what is added (`Tests/OvertermTests`)

- **`DiskTreeBuilder`**, the tests' helper: builds a tree in a temporary folder from a description — files of a size, hard links, **clones** (`clonefile`), sparse files (`ftruncate`), symlinks pointing outside, a nested git repository, marker files. Clone cases skip, saying so, when the temporary volume lacks `VOL_CAP_INT_CLONE`.
- **`DiskWalkTests`**: hard links once; a symlink never followed (a link to `/` inside the tree changes nothing); every bound gives a partial result; an unreadable folder is counted, not fatal; a walk never leaves the root. The merged `DiskScanner`, `DiskSizer` and `DiskUsage` tests run unchanged over the new walker — that they do is the check that the three became one.
- **`DiskSizesTests`**: 7.4's cases as a table.
- **`DiskRulesTests`**: every rule with its marker and without; every generic name without its marker is Not recognised; a tracked file inside turns Build output into Source; kondo's and npkill's names that are not rules here (`env`, `Library`, `Logs`, `coverage`) stay unrecognised.
- **`DiskReclaimCheckTests`**: the policy table; the refusals' sentences; the typed-name thresholds.
- **`DiskCensusTests`**: two owners wanting one root cause one walk; unwanted, nothing reads.
- **`DiskTextTests`**: what agents read — no absolute path, nothing outside the checkout, bounded.

Fakes are `#if E2E`, as every `Fake*.swift`: `FakeDiskVolume`, `FakeDiskTrash`, `FakeDiskSource`.

### 10.3 Real file system: only the test's own trees

Opt-in, like the database and cluster suites (`OVERTERM_DISK_TESTS=1`): the probes of Section 3 as tests — clone counts and private sizes as the clones go; a git worktree is not a clone; a sparse file's two sizes; the materialise-off policy; `simctl`'s field names. Run on each new macOS and on the oldest supported one (15.4, `Package.swift`).

### 10.4 E2E

- **`activity`** (merged `activityDiskChecks`): stays; after stage 0 it confirms a Move to Trash for the first time, into the run's own Trash, and checks that nothing else moved.
- **`disk`** (exists): Tab Info's section, extended — classes shown, a hard-linked tree not double counted, the volume's line, "Show in Disk" opens the surface at the tab's checkout.
- **`diskPage`** (stage 2): a built repository with two worktrees and build folders; Checkouts lists them, Frees differs from Size where the tree has clones, the ladder follows the selected tab, a key that cannot act says why, the page reads nothing once hidden, `4` in Activity opens it.
- **`diskReclaim`** (stage 3): ⌫ on a build folder asks; Return cancels; the click moves it to the run's Trash; a folder with a process running in it is greyed with the process named; a folder with a tracked file is not offered; the review sheet's total is the union's.
- **`diskAgents`**, **`diskLow`** (stage 4), **`diskPerf`** (stage 1).

Every scenario records, never types, a command that would reach a real tool (`brew`, `docker`, `simctl`), as the Docker scenarios do. The harness's leftover check gains: nothing of the run remains in the real Trash.

## 11. Stages

They start from what is merged. Each stage is usable alone, has its checks, and ships something a person notices; each is one or more `activity:` or `disk:` (or `info:`, `tasks:`) commits, one fix a commit, with a CHANGELOG line where it is worth one; a patch version unless the owner names another (D-18). `swift format`, `make test` and `make e2e` before every commit. Sizes are lines of Swift with tests [estimate]; #376 itself is about 2,400 with its tests.

**Nothing in stages 0–2 removes anything that the merged section does not already remove**, and stage 0 narrows what it removes.

| Stage | What ships | What a person notices | Check | Size | Calendar |
|---|---|---|---|---|---|
| **0. Make the merged section right** (before 1.6.9 is tagged, D-4) | 6.1's fixes: the never-list, identity and `DiskGate` on Move to Trash; Downloads listed only when asked; Folders rooted at the tab's checkout, protected folders passed over, the materialise-off policy; walks on a GCD queue; commands typed (D-7) and "could go" honest; the two Change-column bugs and the stuck "measuring"; other volumes not descended; unreadable folders counted; "available" and purgeable in the free line. The first spike of 3.13 | opening Disk asks macOS nothing; Move to Trash refuses a repository and says why; figures stop over-promising | 10.1, each failing on `61dbc146` first; the `activity` scenario confirms a Trash into the run's own | ~900 | 3–4 days |
| **1. One walker, one census, the tab's slice** | `DiskWalk` (fts, hard links once, clone facts) under `DiskScanner`, `DiskSizer` and `DiskUsage`; `DiskSizes`; `DiskRules`; `DiskCensus`. Tab Info's section by class with Frees, the volume's line, by agent, and "Show in Disk" (into Activity ▸ Disk at that folder). The removal's, Clean Up Merged's, Finish Task's and Archive Task's questions say what they free. Folders' rows inside a checkout carry class and Frees. The spikes of 3.13 marked 1 | Tab Info's disk appears at once on a big checkout and says what is build output; removing a worktree says what it gives back; caches stop reading "≥" | the unit tables; the merged tests unchanged over the new walker; `disk` extended; `diskPerf` | ~3,000 | about a week |
| **2. The page, with Checkouts** | the lift (5.2): `OvertermDisk`, `WorkspaceOverlay.disk`, ⌥⌘V, `showInDisk`, the ladder; **Checkouts** (Signalbox's Projects, by rule over known checkouts; `is:idle`; merged worktrees to the existing removal); Tools with the features' sources (simulators, Terraform's cache, Overterm's own) and every path and command checked; Volume. Activity's `4`, meters and dot as links | ⌥⌘V: every checkout by what it would free | `diskPage`; `VocabularyTests`; "reads nothing while hidden"; sources over fakes | ~4,000 | 1–2 weeks |
| **3. Move to Trash by rule** | the classes in `DiskReclaimCheck`; Build output and Dependencies inside a checkout; `x` and the review sheet with Frees over the union; the typed names | ⌫ on a build folder; a reviewed batch | `diskReclaim`; the policy table; a review by a second pair of eyes before release, as Activity's signals had | ~2,000 | about a week |
| **4. Agents, and the tab's low-disk mark** | `DiskMCP` (three tools), `disk.agentAccess`; the Agents section (transcripts, read only); the chip, the pane's label, the failed command's mark, the notification, other volumes | an agent says why its build failed; a tab is marked when the disk is the reason | `diskAgents`, `diskLow` | ~2,500 | about a week |
| **5. What Grew** | checkpoints by checkout and class; the section; the per-folder history narrowed (D-14) | "+9 GB of build output since yesterday" | unit tests over two fake scans; a scenario | ~1,500 | 4–6 days |
| **6. Only on the owner's yes, item by item** | a treemap of one checkout; a permanent delete for Build output; `disk_trash` for agents; a kept scan across launches; cloning dependencies into a new worktree (New Task's) | | each with its own checks | — | — |

About 14,000 lines for stages 0–5 [estimate].

If D-1 keeps Disk in Activity, stage 2 loses the lift (about 300 lines) and gains the in-section ladder; nothing else moves.

### 11.1 Docs each stage touches

`CLAUDE.md` (the Activity row's Disk sentence, then a Layout row for `Disk/`; and the rules that must outlive the work: one reclaim path; the never-list; Frees over the union; no page opens a protected folder unasked; a walk never runs in a `Task`; the gate), `docs/architecture.md` (the Disk paragraph under Activity, then its own section; its sentence "never … another volume" is true only after stage 0), `docs/testing.md`, `docs/vocabulary.md` (Disk in rules 1–3, 7, 11, 13), `CHANGELOG.md`.

## 12. Risks

| Risk | Mitigation |
|---|---|
| **Fixing what is merged reads as taking features away**: the home scan needs a press, a command needs Return, Move to Trash refuses things | Each is one press more, with the reason said where the button was; stage 0 lands before the section has shipped in a release, so nobody has a habit yet; D-3, D-7 and D-8 let the owner keep any of the three as merged |
| **The owner's own use differs from the review's worry**: on one's own Mac, with Full Disk Access already given to the terminal, none of the prompts appear | The review says which findings are about every other person's Mac (2, 4) and which are about anyone's (1, 3, 6); the spike in stage 0 is on a test account |
| Risk | Mitigation |
|---|---|
| **Removing the wrong thing**: a `build` that was someone's source, a `data` folder, a venv with a hand-edited script, a folder swapped at the last moment | Marker + exact name + git ignores it + nothing tracked inside, all required; generic names need all three or are not rules; State and Not recognised have no verb; identity checked at the press; the Trash only, so the wrong thing comes back; the policy a tested table; a second review before stage 3 ships |
| **A path built wrong**: an empty variable, a stray space, a pattern | No path is built: the URL is the scan's, carried as a value; no shell, no `rm`, no `removeItem`; containment by components from a canonical root; never the root itself |
| **A test touches the person's disk** | `guardsDisk` and `DiskGate`, checked twice; the builder refuses paths outside its folder; the Trash is the run's; the harness checks the real Trash |
| **Sizes that lie**: clones, links, sparse images, snapshots, purgeable, a noisy free figure | Two named figures; Frees over the union; "about" and "at least" always; the Trash and snapshots said in the question; no figure inferred from the volume's change; partial scans say "≥" and are never reclaimable |
| **Frees is wrong for partly shared files** | Spiked in stage 1; until known, a clone family with changed members is "at least" its private sizes; the error is always toward promising less |
| **"It said 38 GB and I got nothing"** | The Trash: said in bold in every question and after it ("in the Trash — 38 GB until emptied"); snapshots named when there are any |
| **Dependencies gone with no network**, or a private registry's token expired | The class says "needs the network" in the row and the question; Dependencies in a checkout with a tab open ask for the name; never ticked by default in a batch |
| **A build running while its output goes** | `WorktreeProcesses` at the press: a process in it or holding a file in it greys the verb; a terraform write in the checkout refuses |
| **Slow scans**: a cold cache, a 5-million-file monorepo, a network or external volume | Measured cold in stage 1 before the page is built; bounded by files, time and depth; one walk at a time at `.utility`; rows fill in; one volume only; a checkout on a network volume is "not measured — on a network volume" |
| **Battery and heat from re-reading during a build** | Stale never walks by itself; 5 s of quiet and 30 s between reads of a checkout; nothing while hidden |
| **TCC prompts**, once or in a storm | Only checkouts Overterm already reads and a catalogue outside protected folders; other apps' containers never listed; a refusal is a state; nothing retries; Docker from its engine, not its image file |
| **iCloud**: a walk that downloads a folder | The materialise-off policy on the scanner's thread; `EDEADLK` is "in iCloud"; a test in a folder of its own |
| **A catalogue path is wrong, or a tool moved its cache** | A row exists only for a folder that exists; nothing is removed there by Overterm, only the tool's command typed; every path checked in stage 2 and by an opt-in test |
| **A typed command does more than it says** (`brew cleanup` removing a version someone pinned by hand) | The dry run typed first; Return is the person's; the command is the tool's documented one, from a table |
| **An agent's transcripts or memory removed** | No verb exists; `.claude` and `.codex` are State inside a checkout; the Agents section is read only and names the agent's own retention |
| **Memory**: scans of many large checkouts | A node a directory to depth 4; the shared tables capped; `diskPerf` holds the kept size |
| **The page becomes a cleaner** by small additions ("just add logs", "just add old downloads") | Section 5.4 as the list of what is not built, and why; a new class is a rule with a marker and a test, or it is not added |
| **Measured on one macOS** (27.2.1), one volume, one Xcode | The opt-in suite on each new macOS and on 15.4; `simctl`'s sizes optional in the decoder; every [unverified] is its stage's first task |
| **The real cure is elsewhere**: worktrees should not each carry their dependencies | Noted, not solved here: New Task cloning `node_modules`, `.build` or `target` into a new worktree with `clonefile` costs nothing until they diverge. It is the follow-up most worth having, and Disk's Frees is what would show it working |

| **Replacing three walkers breaks what works** | The merged types and their tests stay; the walker changes underneath; a test builds one tree and asserts the old and new totals differ only by the hard links |
| **Two Disk surfaces for a while** (Activity's section until stage 2, Tab Info's, then the page) | One census from stage 1, so they never disagree; the lift is mechanical and keeps `4` |

## 13. Decisions for the owner

Decided already (2026-12-08): **two levels** — the tab's slice and a separate surface, as Activity's — and **the stages start from #376**.

Decided by the owner (2026-12-08), each the recommended answer below: **D-1** a page of its own, "Disk" on ⌥⌘V, in stage 2; **D-3** Folders starts at the selected tab's checkout, "Scan Home…" a button; **D-4** stage 0 lands before 1.6.9 is released; **D-7** a cache's command is typed into a new tab and left for Return, the dry run first; **D-8** Move to Trash takes what a rule or the catalogue recognises, and a Not recognised folder only behind the never-list, its name typed from 1 GB; **D-9** both guessing rows kept, Downloads listed only when pressed, mise's pinned versions left out; **D-14** the scan history on disk only for a root inside a known checkout. Stage 0 is done by the owner's side, not #376's author. The rest, each with its options, a recommendation and the stage that needs the answer. D-3, D-4, D-7, D-8, D-9 and D-14 are needed for stage 0; D-1 before stage 2.

1. **D-1. Where the separate surface lives, its name and key.** Lifted to a page of its own, "Disk" on ⌥⌘V, in stage 2; Activity keeps `4`, its free-space line and the rail's dot as links (**recommended**, 5.2) / stays Activity's fourth section, with its parts and its own ladder inside (5.2's last paragraph) / lifted now, in stage 0. Also: "Storage" as the name (macOS's word, but S3 and GCS are "storage" in the Database client); ⌥⌘Y as the key; a rail button of its own for the dot.
2. **D-2. Scope.** Space only, with the volume's facts read only (**recommended**: Section 1.3's A with B) / also disk images and external volumes / macOS Disk Utility's verbs (rejected, with reasons).
3. **D-3. The home.** Folders (Big Files) starts at the selected tab's checkout; "Scan Home…" is a button that says what macOS will ask; protected folders are passed over unless the scan starts inside one (**recommended**) / as merged: the home is the first root, everything but the sandboxes is listed / no home scan at all. *Stage 0.*
4. **D-4. Stage 0 before 1.6.9 is released.** Yes: the section has not shipped, so its fixes cost nobody a habit (**recommended**) / release as merged and fix in 1.6.10 / hold the section behind a setting until stage 0 is in.
5. **D-5. Verbs in Tab Info.** None: "Show in Disk" is the way (**recommended**) / Move to Trash on its class rows.
6. **D-6. What opens first.** Checkouts at the last scope used, Mac the first time, grouped by repository, sorted by Frees (**recommended**) / Tools first, as the merged section opens on Caches / always the selected tab's checkout. *Stage 2.*
7. **D-7. A cache's command.** Typed into a new tab and left for Return, the dry run first where there is one (**recommended**: vocabulary rule 11, and the only place Overterm presses Return on a destructive shell command) / as merged: asked, then run, and rule 11 gains the exception in words. *Stage 0.*
8. **D-8. What Move to Trash may take.** By rule inside a checkout (Build output, Dependencies), the catalogue's Trash rows, and a Not recognised folder of a Folders scan only behind the never-list, with its name typed from 1 GB (**recommended**) / only what a rule or the catalogue recognises; everything else is Reveal in Finder / as merged: any row, one question. *Stage 0.*
9. **D-9. The two rows that guess.** Old installers in Downloads: kept, listed only when the row is pressed; mise's old versions: kept, leaving out versions a known checkout pins, the list shown before the command (**recommended**) / both dropped (Section 4.3: no heuristic about what is unused) / as merged. *Stage 0.*
10. **D-10. A permanent delete.** Never; the Trash only, and the question says the space returns when it is emptied (**recommended**, and as merged) / offered for Build output, asked, for when the disk is too full to wait (stage 6).
11. **D-11. The low-space line.** 10 GB as merged, with one notification a crossing (**recommended**: it is merged and it is the owner's number) / "10 GB or 2% of the volume, whichever is smaller, never under 2 GB", kinder to a small disk / the mark only, no notification. *Stage 4.*
12. **D-12. May an agent reclaim.** No: read only (**recommended**, Section 8.3) / `disk_trash`, off by default, Build output in its own checkout, asked every time (stage 6).
13. **D-13. `disk.agentAccess` by default.** On (**recommended**: it reads sizes of the agent's own checkout, which `du` already gives it, and it is what stops the retry loop) / off.
14. **D-14. Folder names on disk.** The scan history is kept only for a root inside a known checkout; a scan of the home or a chosen folder is compared in memory, for the session; stage 5 adds aggregates by checkout and class (**recommended**) / as merged: eight snapshots a root, names five levels deep, in the support folder / a setting, `disk.history`, off by default. *Stage 0.*
15. **D-15. A treemap.** Not built; the merged sorted list with shares (**recommended**) / for one checkout, stage 6.
16. **D-16. Agents' transcripts.** Shown per agent and project with the agent's own retention named; no cleaning verb (**recommended**) / Move to Trash for sessions older than N days (not recommended: Section 4.3's first incident) / not shown.
17. **D-17. Rules.** The list of what counts as build output is code; a setting can only take a rule away (**recommended**) / a setting to add one's own (it makes the list the person's to get wrong).
18. **D-18. The version.** Stage 0 inside 1.6.9; stages 1 and 3–5 patches; the page a minor when stage 2 ships (**recommended**) / every stage a patch. The owner's call (CLAUDE.md).
19. **D-19. Snapshots.** Listed read only with their dates where `tmutil` answers without a prompt (**recommended**) / the count only / not shown. *Stage 2.*
20. **D-20. The follow-up.** After stage 3, a note for New Task cloning dependencies and build output into a new worktree (`clonefile`) (**recommended**: the cure, where Disk is the thermometer) / not now.

## 14. Sources

**The study's notes** (in the session's scratchpad, not in the repository): the macOS facts and the prior art, each fact tagged read-on-the-page or not; the probes (`walk.c`: `getattrlist` with the extended attributes, a `getattrlistbulk` walk, an `fts` walk; a Swift copy of `DiskUsage.measure`'s loop; the clone, hard-link, sparse and worktree cases), counts and timings only.

**Code read** at `61dbc146` — #376: `Sources/OvertermActivity/DiskScan.swift`, `DiskCaches.swift`, `DiskSpace.swift`, `ActivityDiskModel.swift`, `ActivityDiskView.swift`, `ActivityPageModel.swift` (the Disk forks), `ActivityFeature.swift`; `Sources/OvertermShell/Window/TerminalWindowController+ActivityDisk.swift`, `+ActivityPage.swift`, `+ActivityFree.swift`; `Sources/OvertermShell/Sidebar/SidebarRail.swift`; `Sources/Overterm/AppEnvironment.swift` (`diskHome`, `diskScansDirectory`); `Sources/Overterm/Settings/SettingsSchema.swift` (`activity.lowDiskGB`); `Tests/OvertermTests/ActivityDiskTests.swift`; `Sources/OvertermE2E/E2ERunner+ActivityDisk.swift`; the pull request's description (`gh pr view 376`); `docs/vocabulary.md` (rule 11); `docs/architecture.md` (Activity, Disk). And, read first at `70664f9f` and unchanged since: `Sources/OvertermCore/Info/DiskUsage.swift`; `Sources/OvertermShell/Info/TabInfoModel.swift`, `TabInfoView.swift`; `Sources/Overterm/Tasks/` (`WorktreeLeftovers`, `CleanUpKept`, `TaskArchive`, `TaskSetup`, `TaskCreator`); `Sources/OvertermShell/Window/TerminalWindowController+WorktreeLeftovers.swift`, `+ActivityPage.swift`, `+Files.swift`, `WorkspacePages.swift`; `Sources/Overterm/Activity/` (`WorktreeProcesses`, `ActivityMonitor`, `ProcessSignals`, `SystemMeters`); `Sources/OvertermActivity/` (`ActivityFeature`, `ActivityColumns`); `Sources/OvertermDocker/` (`DockerAPI`, `DockerModels`, `DockerPrunePlan`, `DockerVolumeSnapshots`, `DockerModel`, `AgentContainers`, `AppleContainers`, `DockerAttention`); `Sources/OvertermSimulator/`, `Sources/OvertermCore/Simulator/SimulatorDevice.swift`; `Sources/OvertermUsage/UsageTailScanner.swift`; `Sources/Overterm/AppEnvironment.swift`; `Sources/Overterm/Diff/DiffModel.swift`, `Checkpoints.swift`; `Sources/OvertermCore/Sidebar/DirectoryWatcher.swift`; `Sources/Overterm/ResourcePage/`; `Sources/Overterm/Window/WriteConfirmation.swift`; `Sources/Overterm/Sidebar/SidebarParts.swift`; `Sources/OvertermShell/Diff/RightPaneView.swift`; `Sources/Overterm/Browser/BrowserMCP.swift`; `Sources/Overterm/Settings/SettingsSchema.swift`, `Keybindings.swift`; `Package.swift`; `docs/architecture.md` (Targets), `docs/vocabulary.md`, `docs/testing.md`, `docs/design/activity/analysis.md`, `docs/design/docker/analysis.md`, `docs/design/terraform/analysis.md`.

**macOS** (read on the page unless Section 3 marks the claim unverified):
- `clonefile(2)`, `cp(1)`, `du(1)`, `getattrlist(2)`, `getattrlistbulk(2)`, `chflags(2)`, `getiopolicy_np(3)`, `tmutil(8)`: https://keith.github.io/xcode-man-pages/ (a mirror of Xcode's manual pages) — and the SDK's own headers, `sys/attr.h`, `sys/stat.h`, `sys/mount.h`, `sys/resource.h`, `notify_keys.h`, read on this Mac
- `URLResourceValues` and its keys: https://developer.apple.com/documentation/foundation/urlresourcevalues · https://developer.apple.com/documentation/foundation/urlresourcekey/totalfileallocatedsizekey · https://developer.apple.com/documentation/foundation/urlresourcekey/maysharefilecontentkey · https://developer.apple.com/documentation/foundation/urlresourcekey/filecontentidentifierkey · https://developer.apple.com/documentation/foundation/urlresourcekey/volumeavailablecapacityforimportantusagekey
- TN3150, Getting ready for dataless files: https://developer.apple.com/documentation/technotes/tn3150-getting-ready-for-data-less-files
- `FileManager.trashItem`: https://developer.apple.com/documentation/foundation/filemanager/trashitem(at:resultingitemurl:) · Put Back's bug: https://developer.apple.com/forums/thread/773997 · coordination: https://mjtsai.com/blog/2023/05/11/getting-ready-for-dataless-files/
- FSEvents: https://developer.apple.com/documentation/coreservices/1443980-fseventstreamcreate · https://developer.apple.com/documentation/coreservices/1455376-fseventstreamcreateflags/kfseventstreamcreateflagfileevents · https://developer.apple.com/library/archive/documentation/Darwin/Conceptual/FSEvents_ProgGuide/UsingtheFSEventsFramework/UsingtheFSEventsFramework.html
- The Eclectic Light Company (Howard Oakley): clones https://eclecticlight.co/2024/03/20/apfs-files-and-clones/ · Finder's size on disk https://eclecticlight.co/2026/09/05/when-the-finders-size-on-disk-is-misleading/ · available space https://eclecticlight.co/2023/04/17/the-finder-confuses-with-wildly-inaccurate-figures-for-available-space/ · purgeable https://eclecticlight.co/2026/11/25/what-space-is-purgeable-and-how-to-purge-it/ · https://eclecticlight.co/2023/04/15/what-is-purgeable-disk-space/ · snapshots https://eclecticlight.co/2026/08/24/arent-snapshots-purgeable/ · special file types https://eclecticlight.co/2024/04/15/apfs-special-file-types/ · firmlinks https://eclecticlight.co/2023/07/22/how-macos-depends-on-firmlinks/ · the boot volume https://eclecticlight.co/2020/09/16/boot-volume-layout · protected folders https://eclecticlight.co/2026/04/07/privacy-protected-folders/ · containers https://eclecticlight.co/2024/08/05/what-are-all-those-containers/ · Spotlight and Library https://eclecticlight.co/2024/11/26/why-cant-spotlight-find-files-in-library-folders/
- The responsible process: https://www.qt.io/blog/the-curious-case-of-the-responsible-process
- Directory reading performance (Thomas Tempelmann, via Michael Tsai): https://mjtsai.com/blog/2019/04/22/performance-considerations-when-reading-directories-on-macos/
- Low disk: xnu's `sys/mount.h` https://raw.githubusercontent.com/apple-oss-distributions/xnu/main/bsd/sys/mount.h · Bazel's monitor https://bazel.googlesource.com/bazel/+/85e43800dfb7101c953748e08503d7d9b2fdf64c/src/main/native/darwin/system_disk_space_monitor_jni.cc
- Apple's forums, seen as search summaries only: App Data prompts https://developer.apple.com/forums/thread/742147 · Full Disk Access has no test https://developer.apple.com/forums/thread/739236 · enumeration speed https://developer.apple.com/forums/thread/760256
- Simulators (a third-party guide): https://bysiber.github.io/cleardisk/blog/xcode-simulators-device-support-cleanup-mac.html · Apple's page, not opened: https://developer.apple.com/documentation/xcode/installing-additional-simulator-runtimes
- pnpm's import method: https://pnpm.io/settings/node-modules · uv's link mode: https://docs.astral.sh/uv/reference/settings/ · git-lfs's clone path: https://sources.debian.org/src/git-lfs/3.6.1-1/tools/util_darwin.go

**Prior art:**
- DaisyDisk: https://daisydiskapp.com/guide/4/en/DeletingFiles/ · https://daisydiskapp.com/guide/4/en/HiddenSpace/
- GrandPerspective: https://grandperspectiv.sourceforge.net/ · OmniDiskSweeper: https://www.omnigroup.com/more
- ncdu: https://dev.yorhel.nl/ncdu · https://dev.yorhel.nl/ncdu/man · dust: https://github.com/bootandy/dust · dua-cli: https://github.com/Byron/dua-cli · gdu: https://github.com/dundee/gdu · diskonaut: https://github.com/imsnif/diskonaut
- macOS's Storage settings: https://support.apple.com/en-us/102624 · its Developer row: https://developer.apple.com/forums/thread/711279 · https://discussions.apple.com/thread/253810545
- npkill: https://github.com/voidcosmos/npkill · its lists: https://raw.githubusercontent.com/voidcosmos/npkill/main/src/core/constants/profiles.constants.ts · kondo: https://github.com/tbillington/kondo · its lists: https://raw.githubusercontent.com/tbillington/kondo/master/kondo-lib/src/lib.rs · DevCleaner for Xcode: https://github.com/vashpan/xcode-dev-cleaner
- Docker: https://docs.docker.com/reference/cli/docker/system/df/ · https://docs.docker.com/reference/cli/docker/system/prune/ · the Mac's disk image: https://docs.docker.com/desktop/troubleshoot-and-support/faqs/macfaqs/ · OrbStack: https://docs.orbstack.dev/faq
- cargo: https://doc.rust-lang.org/cargo/commands/cargo-clean.html · https://blog.rust-lang.org/2025/06/26/Rust-1.88.0/ · cargo-sweep: https://github.com/holmgr/cargo-sweep · Homebrew: https://docs.brew.sh/Manpage · pnpm: https://pnpm.io/cli/store · uv: https://docs.astral.sh/uv/concepts/cache/ · Hugging Face: https://huggingface.co/docs/huggingface_hub/guides/manage-cache
- Mole: https://github.com/tw93/Mole · its reports: https://github.com/tw93/Mole/issues/823 · https://github.com/tw93/Mole/issues/1590 · https://github.com/tw93/Mole/issues/1670 · https://github.com/tw93/Mole/issues/567 · https://github.com/tw93/Mole/issues/1594 · https://github.com/tw93/Mole/issues/1800
- Steam: https://github.com/ValveSoftware/steam-for-linux/issues/3671 · Bumblebee: https://github.com/MrMEEE/bumblebee-Old-and-abbandoned/issues/123
- Claude Code: https://code.claude.com/docs/en/claude-directory.md · https://code.claude.com/docs/en/worktrees.md · https://github.com/anthropics/claude-code/issues/63087 · https://github.com/anthropics/claude-code/issues/24207 · https://github.com/anthropics/claude-code/issues/90586 · https://github.com/anthropics/claude-code/issues/62476
- Codex: https://github.com/openai/codex/issues/41806 · https://github.com/openai/codex/issues/34061 · https://github.com/openai/codex/issues/6015
- Conductor: https://www.conductor.build/docs/concepts/git-worktrees · vibe-kanban: https://github.com/BloopAI/vibe-kanban/discussions/2335 · Cursor: https://forum.cursor.com/t/windows-request-to-disable-automatic-worktree-creation-critical-disk-space-issue/146189
- Per-worktree tools: https://github.com/morajabi/poo · https://github.com/luchasarie/agent-cleanup · https://github.com/gregkop/worktree-cleanup

**Not verified at all**, and marked so where used: OmniDiskSweeper's behaviour; CleanMyMac, OnyX and AppCleaner; Xcode's storage settings; the exact forms of the package managers' and git's clean commands (4.2's last-but-one row); every path in the tools' catalogue; where Docker Desktop and OrbStack keep their disk images; `kMDItem…Size`'s meanings; whether `stat` of a protected folder prompts; the threshold of macOS's own low-disk warning; a cold walk's cost; clone counts for partly shared files; that the Trash's contents count as used until emptied and that `trashItem` fails on a volume without one (both assumed, neither read on a page).

**Not verified about #376**, and marked so in Section 2.4: the section was read as code and not run against a real home, so the prompts (which folders ask, in which macOS, under the release's signing), `~/.Trash` being unreadable without Full Disk Access, the "measuring…" that does not end, and a container runtime's mount under the home are reasoned from the code and from Section 3's sources, not observed; the cooperative pool's starvation is the rule CLAUDE.md records for git applied to the same shape, not a freeze reproduced here; each catalogue path and what each command removes (`brew cleanup -s`, `pnpm store prune`, `mise uninstall`) is from the tools' documentation as remembered, not run; Signalbox's own code was not read — only what the pull request says of it.
