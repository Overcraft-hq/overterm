# Changelog

What changed in each version of Overterm, newest first. `VERSION` is the
version ([SemVer](https://semver.org)): a commit that changes the app bumps it
— major, minor or patch, as CLAUDE.md's Commits section sets out — with
`Scripts/bump-version.sh`, which adds the line here. The commit that brings a
version is tagged `v<version>`.

## 1.6.9 — 2026-11-28

- Requires macOS 15.4 or later.
- Agents: an `overterm` command in every Overterm pane — `overterm tools`, `overterm call <tool> key=value`, `overterm help <tool>`, `overterm note search …`, `overterm browser open …` — gives a script or an agent started by hand the pane's own tools, through the same settings, asks and refusals as an agent Overterm starts; on the pane's PATH only, nothing installed elsewhere
- Agents: the browser's and the simulator's tools that act — navigate, click, type, evaluate, open or close a tab, a simulator's tap, typing, address or app termination — ask first: Allow, Allow for This Session, Always Allow (kept in Settings ▸ Agents, each removable) or Deny; a second call of the same tool waits on the open question
- Agents: an agent already running is told when a setting changes the tools Overterm gives its pane (MCP's tools/list_changed, over a stream it opens), so a client that acts on it — Claude Code says it does — picks up the new list without reconnecting
- Browser: an Agent tab beside the console lists what agents did on each page — navigate, click with the element's name, type into a field (a password field's text masked), evaluate and every other browser tool — who asked and whether it was done, refused or failed; a brief ring shows where an agent clicks or types (Settings ▸ Browser ▸ Agents)
- API client: gRPC server, client and bidi streams stay open in the editor — replies listed as they arrive, each message sent with its own Send, then Finish Sending or Cancel; and a grpcs:// call presents the client certificate bruno.json's clientCertificates names for its host (PEM or PKCS#12, its passphrase an environment secret by {{name}})
- Browser: View ▸ Develop ▸ Appearance shows a page light or dark (its prefers-color-scheme) or as Overterm is, per page; Capture All Sizes for an Agent (Develop, Device Mode's bar, ⌘K) pictures the page off screen at a phone's, a tablet's, a laptop's and a desktop's size, light and dark, masked, and offers the pictures to an agent; Device Mode gains Laptop and Desktop
- Browser: a Storage tab beside the console and Network — the page's cookies (HttpOnly ones too), localStorage and sessionStorage, each value masked until its Show; a row's Delete and the site's Clear ask first; read only while the tab shows
- Browser: a page's tab menu has Keep While Switching Tabs — the page stays first in the browser of whichever tab is selected, the same page with its history, and no agent of any tab can see or drive it — and Move to Tab ▸, which sends the page as it is to another tab's browser, where that tab's agents see it
- Changes: single lines of a hunk can be staged, unstaged or discarded — click a changed line's numbers to pick it, ⇧-click for a range, then Stage Lines, Unstage Lines or Discard Lines…; an untracked file's lines can be staged too
- Changes: Since Checkpoint — the checkout is checkpointed when an agent's turn ends and before Overterm types into its tab (untracked files too, in Overterm's own folder, never your repository), the pane lists what changed since any checkpoint, and Restore… puts it back after asking, keeping how it was first
- Accessibility: the Inbox, the Agents overview, Usage and Ask an Agent name their icon buttons and say a state mark or a usage gauge in words; each Agents card is read as one summary, its buttons as actions
- Kubernetes: the context list shows pinned contexts first, then the rest grouped as production, remote and local; a context can be hidden from its menu, and Show Hidden brings them back
- Agents: New Task's Isolation can start Claude Code in its own sandbox for that task — its shell commands write only in the worktree, temp and the repository's shared .git (never its config, hooks or info), Docker's socket and SSH's agent out of reach; the pane's chip says so, with local ports open or closed (Settings ▸ Agents) and, in a Swift or Xcode project, that builds and tests run outside, asked; a restored pane resumes sandboxed
- Agents: New Task's Isolation can start Codex in its own sandbox too — a permission profile for that launch: commits work in a linked worktree, its shared .git's config, hooks and info stay read-only; Codex can't open local ports alone, so its chip says the network open or closed (Settings ▸ Agents); arguments that pick Codex's own sandbox (--full-auto, --sandbox, --yolo) get none and say so
- Agents: the groundwork for an agent in a Linux container (Linux projects only, not offered in New Task yet) — Overterm's image as a Dockerfile built on your Mac, with no sudo, and the container it makes for a worktree: the worktree and its repository's .git at their own paths, config, hooks and info read-only, nothing of your home, keys or Docker's socket; Overterm's own git in that worktree runs with the settings both sides need
- Agents: New Task's Isolation can start Claude Code in a Linux container (Linux projects on Docker Desktop; Build Image… builds Overterm's image in a tab first) — the tab is a `docker exec` into the worktree's container, its header says "container · network: open, this Mac's local services too", a split opens a shell in the same container, a restore attaches again with `--continue`, and removing the worktree removes the container; the agent gets Overterm's browser and API client tools only. Open in Container on a worktree's row does the same for an existing worktree. Not yet: Claude Code's sign-in inside the container (/login there), attention signals, forwarded ports, the network policy.
- Agents: a Claude Code container keeps its sign-in in a Docker volume of the repository's (/login once, never your ~/.claude or keychain), publishes the task's port block at the same numbers with a pill for what listens there, marks its tab when the agent needs you, shows its processes in Tab Info, pauses with Suspend Tab, and what a crash left of Overterm's own containers is removed at the next launch
- Agents: a container's network is chosen in New Task — open, internet only (never this Mac's local services) or allowed hosts only (Settings ▸ Agents' list) — through an egress container of Overterm's, its header saying which; Overterm's browser and API client tools reach it in all three. Codex can run in a container too, its sign-in on a volume of the repository's (codex login --device-auth, never your ~/.codex), the container as its sandbox
- Agents: a sandboxed Claude Code or Codex can't read ~/.ssh, ~/.aws, ~/.kube, gh's and gcloud's credentials, Docker's config, .netrc or the Keychains' files, nor read or write the repository's other worktrees; Overterm's bridge token is kept out of its commands while its MCP tools still work; a command the sandbox refused is said in Claude Code's pane header; Try with several agents and saved layouts keep the sandbox
- Agents: Settings ▸ Agents has a row per agent made from its launch — the line Overterm types with your arguments, whether it gets Overterm's tools, how it says it's waiting, whether the Inbox can answer it, and Terraform's guard
- Database: a connection can be production — suggested by its name, host or database (prod, prd, production, live), raised by hand in its form; labelled on its panel row, its console and its result tabs; a statement that destroys, a row save, a session's end or a Users page change there is asked with its name typed, and agents' writes there are off unless Settings ▸ Database allows them, then asked every time
- Terminal: ssh in a pane no longer fails when your Ghostty config turns on its ssh features; Settings ▸ Terminal ▸ SSH turns them on — TERM falling back to xterm-256color, and Ghostty's terminfo installed on hosts you connect to (written there with tic, once a host)
- Terminal: ⌥⌘I no longer does nothing silently — the pane's header says Ghostty's inspector isn't part of Overterm; ⌘⏎ toggles full screen and ⇧⌘, reloads the terminal's configuration
- Terminal: Copy Last Output, Rerun and Last Output to Note say why they have nothing to act on — shell integration isn't loaded, or a command such as ssh is still running and what runs inside it isn't recorded — once a pane in full
- Terminal: ⌘A and other selections made without the mouse show the selection bar; a key sequence's first key and a renderer that failed to draw are said in the pane's header
- Agents: an agent can set a one-line status shown as its words on its Agents card and tab tooltip, ask you a question with two to four choices as an Inbox card (or its tab's sheet) and get the one you press, and see the repository's other worktrees — their files' names only when Settings ▸ Agents allows it
- Agents: policy profiles deny agents git force-push, merging pull requests, docker prune and — where their kubectl reaches a production context — kubectl and helm writes, at launch with the other guards (a seat belt, said as one; Codex and pi say "not guarded" on their pane); Settings ▸ Agents and New Task pick each agent's permission mode, never one that skips permissions
- Agents: an agent can hand work back to you — a Terraform root's Init or Plan, freeing a port, stopping what agents left running — as an Inbox card in Overterm's own words; its button opens that page's own flow, where you press the real button
- Agents: an agent can open a file of its checkout at a line, or a review of its branch, a range or a pull request, beside your terminal — never taking the keyboard or your tab; when you are looking elsewhere it waits as an Inbox card with Open (Settings ▸ Agents, six a minute)
- Browser: a Network tab beside the console lists the page's requests (memory only, 1,000 a page) — failed ones counted on the strip, a filter, each request's headers and body, Copy as cURL with credentials masked unless you ask for them — and agents read the same list, masked, with browser_network; where macOS's WebKit lacks the hook it reads, a script in the page records fetch and XMLHttpRequest whole and other loads by address, said in the tab
- Browser: agents' browser tools match Safari's — waiting for a selector, text or a quiet network, scroll, hover, key presses and select through the page's own events, alerts, confirms and prompts read and answered, a snapshot that goes into shadow roots and same-origin frames with each control's state, cookie names and flags (never values), and stored values asked once a site; an evaluate that reads cookies or storage is asked, and their values come back masked otherwise
- Browser: agents read one request's detail with browser_network_request — its headers masked, and its request body asked once per host (every time on a tab pinned to production), masked where it looks secret
- Browser: a link opened just after another, to a different site, gets a page of its own instead of taking the first one's place
- Browser: the Browser Page (⌥⌘L, View ▸ Browser Page, ⌘K) — the window's own browser over the body, like Docker's page, with the toolbar, console, network list and Web Inspector given the whole window; its pages belong to the window, not a tab, so no agent sees them, and they are kept across tab switches and relaunches; New Private Page (⇧⌥⌘N, File ▸ New Private Page) opens a page whose cookies and storage live only in memory, marked in its tab, never saved, gone when it closes
- Browser: a console error's file:line opens the checkout's file at that line, through an inline or same-origin source map on a page of this Mac (else the Web Inspector); a request opens in the API client as an unsaved request with its credentials left out (or kept in the keychain, asked first); a page's errors mark its tab and Ask Why hands them to the agent masked; Ask an Agent About This Element… on a right-click
- Window: a column opened again while it is still closing (⇧⌘B twice, quickly) stays open instead of shutting a moment later with its button still lit
- Kubernetes: a follow stopped while its context's connection was still opening (the rail moving to a binding's namespace) no longer starts its watch anyway
- Settings: what you type in the JSON view right after picking a section is kept, and Discard leaves no draft behind
- Settings ▸ General: a Security settings history — every change to a setting held when settings.json is edited outside Overterm, kept or reverted from the banner or changed in Overterm (the page, its JSON view, Kubernetes' Context Settings, Terraform's Root Settings), with when, from and to; what a list or a set of entries added, removed or changed by name, masked
- Notes: Export as PDF no longer quits the app
- Window: Presentation Mode keeps the editor shut when it was still opening — a column shut at once mid-animation stays shut
- Docker: an emulated container's box offers its arm64 rebuild or pull again, not Kill, and VoiceOver reaches the box's button
- Notes: a checkout's docs/ folder opens as a second vault beside yours (the Notes panel's vault menu, This Checkout): its links, backlinks, reading view and graph as in a vault, labelled as the checkout's docs; nothing of Overterm's is written into it, and agents' notes tools don't reach it
- Notes: an agent can ask to add a new note (Settings ▸ Notes ▸ Agents can ask to change the vault — new notes only, off by default) — you see its title, folder and first lines each time; it goes only into folders open to agents, never over a note that is there, headed with the agent, checkout and branch that wrote it, secrets masked
- Notes: Settings ▸ Notes ▸ Folders agents can read says which of the vault's folders agents' notes tools reach (a note's own `agents: false` keeps it out too); a new install starts with Branches alone, an existing one keeps the whole vault
- API client: an environment named like production (prod, production, live…) — or one you mark so in its menu, kept in Overterm's folder, never the collection — says PRODUCTION in the address bar, and a request other than GET, HEAD or OPTIONS or a folder run there asks you to type its name; agents' requests other than GET, HEAD and OPTIONS and every api_run are now asked, and production is closed to agents unless Settings ▸ API Client lets them ask
- Docker: an engine can be production — suggested by its context's name or host, set by hand only higher in Settings ▸ Docker ▸ Engines, where an engine can also be made read-only; its card says Production, and there remove, down, Clean Up and a shell in a container ask for the engine's name typed, stop and restart ask first; agents' Docker writes are off on a remote or production engine unless its entry allows them, and their questions name the engine; Run, pulls, tags and rebuilds ask first on production, and a read-only engine takes no write from Overterm at all — every verb that writes greyed with why, logs, inspect and files out still there
- Database: a Kafka topic can be followed live — TAIL in the console or Follow New Messages on a topic streams its new records into a log tab, from now, the beginning, an offset or a time, one partition or all merged by time, filtered like a log; it never joins a consumer group or commits, so nobody's position moves
- Tasks: New Task's Try with several agents gives one task to two or three agents — sibling worktrees and branches (`<branch>-claude`, `<branch>-codex`) from the same base, one group — and compares them in the right slot: state, time, changes since the base and cost where the agent's log is read; Compare with… opens two heads in a review, and Keep This One leaves the others to Remove Worktree…, each asked
- Tasks: a repository's setup in New Task also keeps a run command (Run “…” in a checkout's tab and worktree menus and ⌘K), an archive command Finish Task types in the worktree before removing it (a failure holds the removal until you run it again or go on), and, when turned on, a block of ports for each new checkout — its tabs get PORT and the variables you name, shown in Activity's Listening and to agents
- Tasks: Archive Task… removes a task's worktree and keeps its branch — what isn't committed refused, or committed to the branch when you tick it, never stashed — and the board lists it as archived; Restore makes the worktree again from the branch, runs the setup and opens its tab, its agent resumed if you say so
- Release notes: the first open spelled out — Done, then Privacy & Security's Open Anyway, or `xattr` — and that a permission such as the microphone may be asked again after an update
- Inbox: the strip's chip, the Inbox, the Agents overview and the menu bar's tooltip count what waits in the same words — "2 waiting · 1 failed · 1 finished"
- Agents: the Usage pane says for each agent what it reads and what it can't (opencode and pi plainly "usage not readable"), and the Sessions panel names whose sessions it has none of and can show older ones
- Notes: Quick Note… (View ▸ Notes and ⌘K, no key until you bind one) adds one line to today's note or the tab's branch note under the time and its checkout, as a task if you tick it, and gives the keyboard back to the terminal
- Browser and simulator: a camera in each toolbar takes a screenshot of the page or the device's screen — copied to the clipboard, and shown small in the corner to drag out as a file (kept until Overterm quits)
- Browser: screenshots hide what looks secret — password and secret fields, token-shaped text and the tab's secret env values are covered by opaque boxes and the picture says how many; agents' screenshots are always masked (Settings ▸ Browser can turn that off) and asked first on a tab pinned to production; ⌥-click the camera for the page unmasked
- Simulator: the camera's screenshot boxes out token-shaped text and the tab's secret env values it reads by OCR on this Mac, and says how many and that OCR may miss some; no picture leaves when the text can't be read; ⌥-click for it unmasked
- Simulator: agents see and drive it — sim_devices, sim_screenshot (masked as the browser's, asked first on a production-pinned tab), sim_open_url, sim_launch, sim_terminate and sim_appearance on a booted device, and sim_tap and sim_type while it shows live and takes taps; never a boot (Settings ▸ Browser ▸ Simulator). The toolbar's ✦ hands the device, its OS and its masked screen to an agent
- Browser: the Web Inspector is first-class — ⌥⌘I, ⌥⌘C (its Console) and ⇧⌘C (element selection) while the browser has the keyboard, and View ▸ Develop; it docks inside the column (wide when the column has no room for it), closes when its page is parked or the column narrows and opens again when the page shows — at that page's own size, each page keeping its own —, and leaving a wide column (the browser's or the editor's) no longer widens the window
- Browser: pages work as in a browser — alert, confirm and prompt as sheets on the window, the file chooser (opening at the tab's checkout), a site's name and password (kept only for the run unless you tick Remember, then in your keychain), a client certificate from your keychain, a local server's untrusted certificate with Show Certificate and Proceed for the run, downloads to your Downloads folder (marked quarantined, never opened, progress and Show in Finder; one an agent's click starts is asked first), and the camera and microphone asked per site; an agent's tool meeting a question is told only you can answer it
- Browser: the toolbar's eraser clears this site's data, or all of it (asked first), and Settings ▸ Browser can give each checkout its own cookies and site data, so two checkouts of one app on the same address stay signed in apart
- Browser: web extensions (macOS 15.4 and later) — add an unpacked folder or a .zip in Settings ▸ Browser ▸ Extensions (nothing downloaded), turn each on or off, remove it; its button in the browser's toolbar shows its badge and popup, and it asks before it reads a site (for a day, always, or no), runs on a tab's pages and the Browser Page's alike, never in a Private Page unless allowed; content scripts, background, storage across launches, tabs, scripting, declarativeNetRequest, commands, options pages and the inspector's devtools panel work as in Safari, and agents can't add, turn on or grant one
- Accessibility: the Open Folder… button in the Kubernetes and Terraform panels is named for assistive apps again
- ⌘K over the Docker, Kubernetes and Activity pages lists the selected row's actions first, as its right-click menu has them: the ones that can't be done now dimmed with why, a write asked first as from the menu
- ⌘K: a plain on/off setting turns on or off from its row (Return; ⌥Return opens it in Settings) — a security setting only opens its row; themes are rows too, Return uses one; settings are found by their key as well ("vim", "font-size"), and the app's Settings buttons open at the setting they mean
- Agents: Claude Code started from Overterm tells it through its own hooks — added for that launch beside yours, nothing written into ~/.claude — when its turn starts and ends and which tool it asks to run; the tab's mark and the Inbox's card say the tool and its command, secrets masked (Settings ▸ Agents ▸ Hear Claude Code's own hooks)
- Ask Agent sends to a Claude Code tab started from Overterm: Send ↩ presses Return when its turn is over and it asks nothing, else queues it for then; Type It ⌥↩ only types; Stay here sends without switching tabs
- Agents: prompts can be queued for a Claude Code tab (Edit ▸ Queue a Prompt for This Agent…, or the pane header's "N queued"): each is sent when its own hooks say the turn ended and nothing is asked — reordered, paused or cleared from the sheet, never sent to a pane pinned to production
- Agents: the Mac stays awake while an agent's turn runs and sleeps again when it ends, waits for you or its tab closes — shown in Activity's Preventing Sleep column, switched off in Settings ▸ Agents
- Editor: code folding — a chevron in the gutter on hover, Fold (⌥⌘[) and Unfold (⌥⌘]), Fold All, Unfold All and Fold Level 1–3 in ⌘K and the right-click menu, vim's za/zc/zo/zM/zR; ranges from tree-sitter, then a language server's, then the indentation; a fold opens when the caret, a find or a jump goes into it, or an edit touches it
- Editor: the header's ± shows the file against HEAD or the branch's base inline — removed lines above the lines that replaced them, new ones shaded — with Next/Previous Change and Revert Hunk (asked, undoable); a clean file another program rewrote offers it
- Editor: a conflicted file can be resolved in three panes — ours, the result and theirs side by side, each conflict shaded and followed, Accept on either side; the conflict bar keeps its buttons and Mark Resolved
- Editor: images and PDFs open as what they show instead of "Binary file.", and a CSV, TSV or JSON Lines file as rows in the results' grid — the header's eye switches to its text (an SVG's too); big files show their first part and say so, and a file rewritten on disk is shown again
- Tabs: a vertical tab list (Settings ▸ General ▸ Vertical tab list, off by default) puts a Tabs panel in the sidebar — every tab by island with its agent's state, branch, pull request, ports and what it last asked; a press goes to the tab
- Tabs: Suspend / Resume Tab is in the File menu and ⌘K, and a key can be bound to it in Settings ▸ Keyboard Shortcuts
- Kubernetes: switching to or from the GitOps section gives its table the keyboard even on a slow Mac, where it could be left with nobody
- Tabs: ⌘W on a pinned tab says "Pinned: unpin to close" under it, with Unpin, instead of beeping, and a pinned tab can be renamed in a small popover
- A pane can be locked against typing into it by accident — from its header, its menu or Panes ▸ Lock Pane Input: keys, pastes, drops, snippets and broadcasts are refused and said in its header while its output keeps coming
- Terminal: Mirror Keys (⌃⌘M) sends every key typed in one pane live to the others of a split tab or a group, framed; production, suspended, locked panes and those whose agent asks are left out and named
- A tab you can't see that starts waiting while Overterm is in front says so in a notice in the window, with Open; the notification sound can be switched off
- build: SwiftNIO 2.105.3, swift-nio-ssl 2.37.8
- notes: mermaid 12.4.1 in the reading view
- The agent overview (⇧⌘A) works from the keyboard — arrows or h j k l, ↩, 1–9 — and a waiting agent's card answers its question with the agent's own choices
- Inbox: A answers "don't ask again", the header lists every key and the one that gives the Inbox the keyboard, the keyboard goes back to the terminal after the last answer, and Clear Finished lets every finished entry go at once
- How long a tab has waited for you shows on the attention chip's rows and every Agents card as on the Inbox's, and all three put the longest waiting first
- Inbox: an agent that asks in words, with no choices to press, takes a one-line reply from its card, typed into the pane that asked with Return
- A waiting agent's notification answers it without bringing Overterm forward: its own choices as buttons where Overterm read them, a Reply field where the Inbox takes one, and Open — typed only while its screen still asks the same question, never at a Terraform write; Settings ▸ Notifications can turn it off
- A pane's text comes back after a crash too: the autosave keeps a copy of each changed shell pane every 30 seconds, and the restored pane says when it was taken; the text keeps its colours, bash panes come back as zsh and fish ones do, and a tab's text size and zoomed pane are remembered
- A push or fetch that failed because git wanted a passphrase, a password or a host key confirmed says so plainly and offers Run in a Terminal Tab: the same command typed in the checkout's new tab, Return left to you, where git and ssh ask
- Notes: Save Session to Note — in an agent tab's menu, its Agents card and ⌘K — writes the task, branch, commits, changed files and estimated cost as a new note linked from the branch's note, read on this Mac only
- Usage: a budget a day and a task in Settings ▸ General ▸ Usage — past one, the tabs are marked and a notification says so, an estimate at list prices; optionally Overterm offers to stop the task's agent, asking again before anything is sent
- Tab Info's session section follows the tab's agent: a Codex session's tokens and estimated cost from the end of its own log, with its quota window's age; opencode, pi and Gemini CLI say plainly their usage isn't read
- Agents overview (⇧⌘A) and Tab Info: two Claude tabs in one folder each show their own conversation, never both the folder's newest
- An agent started by hand in a pane says in the pane's header that it has no Overterm tools, with Copy for the line that starts it with them
- Ask Agent offers every agent seen running in a pane — one started by hand in a plain shell too — and types into the pane it runs in, not the shell beside it
- The changes pane says why a file changed for Codex's edits too, read from its own session files and named as Codex's; a tab whose agent's sessions aren't read (opencode, pi, Gemini CLI) says so on the card instead of leaving it blank
- Notes: the drawing editor's bundled Excalidraw dependencies raised past their published advisories (nanoid, lodash-es, cross-spawn)
- Agents overview (⇧⌘A): a Codex card says what you asked and what it is doing from its session file, as Claude's does; opencode, pi and Gemini CLI cards show the last lines on their screen and say their session isn't read
- Settings: every feature's agent switches read alike — "Agents can read …", "Agents can ask to change …" — and all are held when settings.json is edited outside the page
- Terraform: the editor bar's Docs shows the arguments of the resource or data block under the caret from the installed provider's own schema, with a link to its registry page — read on the press, only where the lock file lets the providers start
- A tab whose agent seems to be working but has shown nothing new for 10 minutes, or has waited for you that long, gets a quiet moon; Settings ▸ Notifications sets how long, and can notify (off by default)
- An apply of a plan made at a pull request's head offers Post the Result to Pull Request…: how it ended, how long it ran and what failed, masked, shown before it is posted
- Kubernetes: a pod's Files tab lists its container's folders through kubectl exec — exec access checked first, every listing asked on production and none in the background, an image without a shell said; a file copies out from its row
- An agent tab's menu has Ask Another Agent to Review…: its branch's commits and diff since it left its base, and what Claude Code or Codex was asked and said last, handed to another agent tab through the Ask Agent sheet, the whole prompt shown first
- Changes: the commit composer's Draft writes a message from why Claude made the changes and how the repository's recent commits are worded — on this Mac, nothing sent
- Finish Task… (a worktree's menu, its tab's menu) winds a task down in the right slot, step by step — review, pull request, its compose stack, its tabs, the worktree — each saying what's left and asking as it always has; the branch is kept
- Usage (⌥⌘U) says where the spend went — by worktree, session, model, and a bar a day over 7 or 30 days — from the agents' own logs on this Mac; Settings can notify when a limit is nearly used (off by default), once a window, saying how old the figures are
- A Terraform plan's outputs say what changes: the changed ones first as before → after, masked as the after value is; the unchanged ones folded
- Kubernetes: NetworkPolicies, ResourceQuotas, LimitRanges and PodDisruptionBudgets have an Overview of their own — a policy's pods and rules in words, a quota's use against its limits as bars — and a used-up quota is a health finding (K403)
- Terraform's ⌃⌘E switcher lists the shown plan's addresses; ↩ selects that row in the plan and scrolls to it
- Sessions lists Codex's conversations too, filters them by title and prompt, and shows a session's transcript in the right-hand pane with Resume and Resume in New Tab
- Docker: a build's log and a project's logs in a tab are titled "Follow Logs in a Tab", as everywhere else
- Kubernetes' GitOps section, read from Argo CD's marks, no longer says it has read them all while the last list's apps are still being added
- Kubernetes: the page's follows take their longest wait between retries from the model (`maxBackoff`), as tests set it
- An agent's `k8s_logs` grep looks at what the container wrote, not the timestamp in front of it: "500" no longer finds lines whose time happens to contain it
- A pod's or a Service's Network tab says what may reach it and where it may reach by the namespace's NetworkPolicies, naming the policy that allows each or saying none does — and that only standard NetworkPolicy is read, not Cilium's, Calico's or whether the plugin enforces it
- VoiceOver: the image-only menus in the sidebar's panels, Docker's engine menu and the strip's + say what they are, and Settings' switches and pickers say their setting's name
- Kubernetes' Compare Namespace with… lists a namespace against another context's or namespace's — workloads, Services and HPAs the same, differing, only here or only there, ConfigMaps by their keys, Secrets by name only — asked first on production; a row opens its masked diff
- A Kubernetes workload's detail says which version runs in each pinned context — image tag or commit, how long ago, same or differs — production read only when you press its Read; a row opens the workload there
- Kubernetes: Context Settings can name a Loki and a Tempo connection; a pod's or workload's Logs then offer Older in Loki — the LogQL shown before it runs, the older lines put in front — and a trace id in a line opens its waterfall in Tempo
- Kubernetes' All Pinned shows a kind in every pinned context in one read-only list with a Context column; ↩ opens a row in its own context
- A checkout bound in Kubernetes keeps a named set of port-forwards and starts them from the rail with one press: a port another worktree holds opens on a free one, said; each address goes to the checkout's API environment or the Database form
- Every menu item can be given a shortcut in Settings ▸ Keyboard Shortcuts, Pin / Unpin Tab, Pull Request, Clean Up Merged Worktrees… and the Docker and Kubernetes panels among them (none has a key by default)
- Kubernetes: an Argo CD Application takes Hard Refresh, Terminate Operation, Turn Off/On Auto-Sync (saying what goes with it) and Roll Back to a history entry (argocd in a tab, auto-sync off first); a Flux HelmRelease takes Force Upgrade — each through the page's guard, the name typed on production where it applies from git
- Kubernetes: Save Snapshot… beside Ask Why keeps a failing object's brief — scrubbed, shown first, then written as a new note in the notes vault or copied for a pull request comment, only on your press
- A Terragrunt unit in the Terraform panel has Terminal in This Unit: a shell tab in the unit's folder
- Filters read alike on every page: `a|b` means either on Docker, Kubernetes (GitOps too), Activity and the Terraform plan; `status:` is the lifecycle and `is:` the flags everywhere, with `name:` beside them (Kubernetes also takes `is:failing` and `restarts:>3`); no old word was removed. Each page's `?` lists its filter words, and the field's tooltip names them
- Terraform's Lint runs tflint, trivy and checkov — whichever are installed, only on a press, with no credential and nothing fetched — and shows their findings on the plan's rows, in a Lint section beside the plan, on the root's card and in the editor
- Settings ▸ Accessibility: motion, interface contrast, status shapes and VoiceOver announcements of agents, each following macOS until set — so motion can be off in Overterm alone, or the labels around a faint terminal drawn at high contrast
- Kubernetes: agents read what the page already worked out — k8s_health (the Overview's health findings), k8s_tree (an object's dependency tree, Secrets by name only) and k8s_helm (Helm's releases, a revision's values masked) — from the page when it has them, else in one bounded read
- Docker's, Kubernetes' and Activity's lists share their structural keys: ↩ opens the detail, Space shows or hides it, Esc closes it, ⌫ is the page's destructive verb (asked as before), `y` the raw view (Docker's Inspect; `i` still works). On Activity, going to a process's tab moved from ↩ to `g` — ↩ with the detail already showing still goes there in this version — and ⌫ is `k`'s Stop
- Kubernetes: My Access… on a context shows what you may do there, kind by kind in the namespaces shown, and who holds which role — read from the cluster's RBAC while it shows
- VoiceOver finds every tab and island chip in the strip: each says its name, island and state, whether it is selected or folded, and can be pressed or closed from VoiceOver; the strip's chips say their counts
- View ▸ Terraform ▸ Every Checkout's Roots lists the Terraform roots of every open checkout on one page — class, workspace, backend, the last plan's and drift check's age, applies going, and which worktrees share a state — with the panel's Plan, Check Drift, Init, State and Terminal on each row; it reads only while it shows
- VoiceOver is told when a tab needs you or fails, and how a Kubernetes write ended — short, masked, repeats and bursts held back
- A Terraform root's Find Resources to Import… runs `terraform query` over its list blocks (asked first) and lists what it finds, what the state already has marked; tick some and Write import Blocks puts their import and resource blocks into the root's imports.tf in the editor — masked, undoable, on your press only — so the next plan shows them as imports
- VoiceOver reads the rows of Docker's and Kubernetes' lists: name, kind, namespace, state, age and why one fails, secrets masked
- The changes pane's By Reason lists what isn't staged under what Claude said making each change; one reason is staged, or committed alone with its message filled in, hunk by hunk — the files never touched
- A Terraform plan that deletes one resource and creates another of the same type says when it is a rename — paired only when the known values match, "probably" otherwise — and offers to write the moved block (or, for a deleted block, a removed block that keeps it in the cloud) into the file in the editor, undoable, on your press only
- A merge's conflicts resolve in the editor: a bar over the markers steps through them and accepts ours, theirs or both (each undoable), and Mark Resolved saves and stages the file
- Terraform roots have Upgrade Providers… (and Add Missing Providers… where the lock file lacks one): asked every time with what will be fetched, then each provider's version change is said and the lock file's diff shows in the changes pane; never offered to agents or in OpenTofu roots
- Agents can ask Overterm where their task stands — branch, base, ahead/behind, the pull request with its CI and review threads — and read its conversation and a failed check's log (git_task_status, pr_threads, ci_failed_log): their own checkout only, read only, masked; Settings ▸ Agents turns them off
- Status dots say their state beyond colour: VoiceOver reads it, and with Differentiate Without Colour on they take a shape — a check, a cross, a ring
- A Helm release's History compares two revisions: Diff with Previous, or a revision against the one shown — the values and the manifest, masked, in the changes pane
- Kubernetes: History beyond Deployments, StatefulSets and DaemonSets — an Argo Rollout's revisions from its ReplicaSets, and a ConfigMap's, a Service's or any other object's changes as who last wrote which fields and when (names only, never a value)
- Overgit's Worktrees says which task branches would conflict before anyone merges — with main, or with another worktree's branch, and in which file — from a trial merge that touches no checkout (git 2.38+; committed work only)
- The changes pane marks a hunk whose changed line makes the Terraform plan replace or delete something, with a chip naming those rows; pressing it shows the plan filtered to them, and the plan's filter takes `line:<file>:<n>` to find the rows a line leads to
- Reduce Motion is honoured everywhere: the columns open and close, Tab Peek opens and closes in one step, and the Settings and changes pane's transitions stay still while it is on
- Agents can check a Terraform root's drift (`tf_drift`): a refresh-only plan behind `tf_plan`'s rules — never production, asked once per root, no lock wait, its answer masked; accepting the drift stays the person's
- Space on a Kubernetes list's row opens a quick look over the list: its status and why it fails, a pod's last log lines and its newest events; ↑ ↓ follow the selection, any other key closes it
- Terraform's panel tells an OpenTofu root (a tofu pin, its lock file's registry, `.tofu` files) and says Overterm's runs are terraform's: Plan and Init are off there
- New Task presets: a repository's From, agent and arguments, copied files, setup command, stack, context, task text and layout saved under a name — kept by Overterm, never in the repository; ⌘K offers New Task: <name>
- A Kubernetes CronJob's detail has a Runs tab: its Jobs with start, duration and outcome, its next run, ↩ a run's merged logs, and a health finding (K503) when its latest runs failed
- Terraform's plan list groups its rows by module or resource type (`G`), filters by `type:` `module:` `provider:`, and has drift, moved and imported chips
- Agents: a queued prompt can be scheduled — not before a time, or every day at it; it is still sent only when the agent's turn is over and nothing is asked (never to a production-pinned pane, a paused queue stays paused), the pane header says "2 queued, next 09:00", the session keeps it, and one due while the Mac slept goes after it wakes, said in the queue
- Overgit's overview offers Undo after a reset, pull, merge, rebase, cherry-pick, revert or history edit, a deleted branch or a dropped stash; a Reflog section lists where HEAD has been, with Reset Here… and Branch Here…
- Overgit edits an earlier commit of the branch: Reword…, Squash into Parent…, Fix Up into and Drop… on its row — always asked, saying how many commits a remote already has
- The editor's status bar shows who last changed the caret's line, when and in which commit — a press opens the commit; File History (Files and the editor's menu) searches Overgit for the file's commits
- New Task from This Pull Request (Overgit's pull request row), and New Task says when From is behind its upstream, with Fetch and Use origin/… — nothing fetched unasked
- The Pull Request pane draws a description's headings, lists, task boxes, code and quotes (its images as links), and its links and checks open in the browser column when Settings ▸ Browser says so
- Database: Kafka connections can present a client certificate (PEM or PKCS#12, its key and passphrase in the keychain), sign in with OAUTHBEARER (a token from a token URL, refreshed before it ends) or with Kerberos (the ticket kinit got)
- Database: a Kafka consumer group's offsets can be reset to the earliest, the latest, a time or an offset, for one topic or all — RESET OFFSETS in the console and the group's menu in the tree, only while the group is empty, its old → new shown and asked first; refused on a read-only connection
- Database: Kafka topics can be created, deleted and their configs seen and changed — CREATE TOPIC, DELETE TOPIC, CONFIGS and ALTER TOPIC in the console, Create Topic…, Show Configs and Delete Topic… in the tree; refused on a read-only connection, asked of an agent, and a delete runs only once the topic's name is typed
- Windows: File ▸ New Window (⌘N) opens another window with its own tabs, sidebar and pages; the session brings every window back, the Inbox, the Agents overview, the Dock badge and the menu bar count every window's tabs, and a notification opens its tab in the window that holds it; Move Tab to New Window, Move Group to New Window and Move Tab to Window take a tab or an island to another window with everything in it still running
- Database: Kafka connections speak the protocol's flexible versions (tagged fields, compact types) with a broker that has them — Kafka 4's newest Fetch, Produce, Metadata and the groups' APIs — and the classic ones with an older broker
- Database: Kafka Connect and ksqlDB are connection kinds of their own, over their REST APIs — connectors with their state, tasks and errors' traces, configs with secrets masked, plugins; create, update, pause, resume, restart and delete from the console or the tree; ksqlDB's streams, tables, queries and topics, pull queries, push queries read for 30 s or until stopped, and TERMINATE — every write refused on a read-only connection and asked of an agent, a connector's delete only once its name is typed; a Connect or ksqlDB container opens as one from the Docker page
- Database: a Kafka Connect UPDATE changes only the keys it is given (a null removes one), the rest of the connector's config kept, and REPLACE replaces the whole config — both asked with each key's old → new, secrets masked
- Database: a Kafka connection can name a Schema Registry (its password in the keychain): PEEK shows Avro, Protobuf and JSON Schema values as JSON, with a column saying which schema read each — anything it can't read is shown as before, and said
- Terraform's state and test views answer the plan's keys: ↑↓ or j/k, ↩ to open a resource or go to where a test failed, / to filter, o to open the block, ⌘C to copy the address
- Agents: Claude Code, opencode and Gemini CLI started from Overterm are refused pkill, killall, kill of a process group and kill of what a command or xargs found, so one worktree's agent can't kill every worktree's servers; Codex's and pi's panes say "kills not guarded" (Settings ▸ Agents)
- Overgit: a branch's row compares it with the checked-out branch, a tag's opens its commit
- Files, Sessions, Snippets and Terraform's roots open a row's menu with `m` (⇧F10 too), as Overgit does; Docker's keys that can't act say why beside the section's title; Activity's `?` says its letters are htop's on purpose; a Redis row's Delete… shows it asks
- ⌘F searches every tab: its Tabs list the panes that printed the text — tab, pane, how many lines and the newest — and ↩ goes to that pane and searches there
- Agents: a key printed in a terminal — an OpenAI, Anthropic, GitHub, AWS, Slack or GitLab token, a JWT, a private key — is masked by its shape wherever the pane's text leaves it: Ask an Agent (the sheet counts them), Ask Why briefs, agents' tools, the saved scrollback, Save Output, a note and a notification; the pane itself shows what was printed
- Tasks: New Task keeps a record of each task apart from its tab — its text, branch, worktree, agent, conversation and pull request; the Agents overview says a tab's task, keeps a task whose tab was closed and opens it again in its own conversation, and `t` shows a board with a row a worktree, by Needs You, Working, In Review, Open, No Tab and Done.
- Notes: a branch's note is the task's context — marked with its open tasks on the worktree's row and in the strip, opened from either; New Task offers its Brief as the agent's first prompt, the Pull Request pane lists its open tasks, and the pane's agent reads it with `notes_branch`.
- Overgit: Older commits… under the last commit reads the next page of the history into the list and its graph, as many as the setting lists, without changing the setting
- Editor: the files open in the editor come back with the session — the one showing, where the caret and scroll were; the others are read when first shown, unsaved edits are never kept, and a file gone from disk is said over the editor
- Clean Up Merged lists the processes that keep a merged worktree and offers to stop them and remove it, asked again with each process named
- Accessibility: rows in Overgit, the changes pane, the Pull Request pane and a review are each read as one button — the file and what happened to it, whether it is staged or viewed, a branch's ahead and behind, a pull request's review and CI — with their menu's verbs as actions; icon buttons are named for what they do
- Removing a worktree (Remove Worktree…, Finish Task) lists its compose stack, its ports of its own and its Kubernetes binding and offers each: the stack is brought down before the files go, then the ports and binding are forgotten; Clean Up Merged keeps a worktree whose stack is up and says why
- Terminal: the scroll map on a pane's right edge can be dragged to scroll, and each command's mark says the command and how it went when the pointer is on it; a click near a mark goes to its command
- Review: the file list has a filter — words of a path, and is:unviewed — that `/` reaches, and the line beside it drags the list wider, remembered for the next review
- Terminal: a program in a tab you aren't looking at that asks to read or set the clipboard waits for you instead of being refused unseen — its tab is marked, its pane's header says so, and the question is asked when you look; after a minute it is refused and the header says that. A write the Ghostty config asks about (`clipboard-write = ask`) is asked too, instead of dropped
- Terraform: a root's workspace chip shows a spinner while it reads the backend's workspaces, opens its menu under the chip, and shows a list read before at once, with Read Again
- Kubernetes: the detail's YAML (`i`) and Events (`v`) tabs, the tab before and after (`{` `}`), Compare with… (`C`), Quick Forward (`F`) and Drain (`D`) have keys, listed in `?` and named in their menu items
- Terraform: a plan's, an apply's and a test's log shows every line it kept in a log view you can filter, select across and copy — the lines the cap let go are counted, never cut without a word
- Reopen Closed Tab (⇧⌘T): the last ten tabs closed come back in their folders and island, split as they were, with each shell pane's text printed again — the processes don't come back, and the pane says so
- Panes: Swap with Next Pane, Rotate Split and Move Pane to New Tab (View ▸ Panes; keys can be bound) — a split's layout changed after it is made, the panes' shells going with them
- Settings: how long a command must run for its end to mark its tab (Notifications, 10 s by default), and what a bell does — marks the tab, sounds, both or nothing (Terminal)
- A pane's whole output opens in the editor, read only and searchable, or saves to a file — Edit ▸ Open Output in Editor and Save Output As…, and the pane's menu
- Browser: View ▸ Develop for the tab's page — Safari's User Agent list and Other… per page, Disable JavaScript, Disable Images, Empty Caches (asked, cookies kept — a page that had just begun loading was taken for loaded, and cached again after the caches were emptied), Save Page as Web Archive or PDF, Print; Open in Safari (and Safari Technology Preview when installed) with the address only, signed out there, and Open in Simulator
- Browser: View ▸ Develop opens with Safari's inspector rows — Show Web Inspector, Show JavaScript Console, Show Page Source (⌥⌘U in the browser), Start Element Selection and Start Timeline Recording (⇧⌥⌘T in the browser) — in place of View ▸ Web Inspector; every Develop row is a ⌘K row too
- In a split tab, "waiting for you" and "finished" show on the pane that raised them, and going to the tab goes to that pane
- Secure Keyboard Entry: on by itself at a password prompt, or for every pane from Overterm ▸ Secure Keyboard Entry; held only while Overterm is in front, a lock in the pane's header says when
- Terraform's Runs: the slot's Runs menu and list show this session's plans, drift checks, inits, tests, applies, force-unlocks and terraform seen in panes — who started each, counts, result — and open any still held
- ⇧⌘C and ⌘R say what they did in the pane's header — "Copied 12 lines of make test", or "No command recorded here" — instead of nothing
- Create Pull Request's base is picked from origin's branches, the default first, instead of typed
- Kubernetes' Sizing hands a workload's suggestion to the bound checkout's agent (Write to Checkout…, a diff for review, never the cluster), and on a namespace ranks its workloads by requests over the week's need, saved as CSV
- Kubernetes: an open detail's Overview follows the object while it shows (the YAML's own watch), is read again when its row moves or a write lands, and its Events tab is asked again while it shows and says how old it is
- Every command a pane ran, not just the last: ⇧⌘H (or the pane's menu) lists them newest first, failures filterable — jump to one, type it again, copy its output, ask an agent why it failed, put it in today's note; ⌥⌘↓ and the scroll map's press scroll to a command again
- A Terraform plan's replace or delete says what uses the resource: the resources and outputs reading it, what depends on it in a state read of the last 15 minutes, and the other roots reading this root's state — agents' `tf_plan_resource` too
- A Terraform plan can be compared with another plan of the same root and workspace — the last one here or another worktree's: what appeared, went, changed action (riskier first) or values, masked — and agents get `tf_plan_diff` for what their last edit changed in the plan
- A Kubernetes health finding — a missing probe, requests or limits, `:latest`, an Ingress to a missing Service — on an object the bound checkout's committed manifests name has Fix in Checkout…: the finding, the object masked and the file as committed go to the checkout's agent, so the fix is a diff in Changes, never a write to the cluster
- A namespace's History on the Kubernetes page: what changed there in the last hour, six or a day as one feed — rollouts, restarts, rollbacks, scaling, OOMKills and crashed containers, Helm revisions, Argo CD and Flux syncs, warnings — each row opening its object
- Kubernetes follows a rollout after a restart, scale or apply (and Follow Rollout on a workload), and the rail's Follow Until Applied follows a Flux Kustomization or Argo CD Application until it applies this branch's commit: the tab you were in is marked when it ends — done, or failed with Ask Why — each follow taking one of the background watches' places
- Saved layouts: File ▸ Save Tabs as Layout… keeps an island's tabs and panes by name — folders relative to the checkout, agents, startup commands, colours, Kubernetes pins — and Open Layout…, ⌘K or New Task's Layout opens them again in any checkout as a new group; a pane pinned to production gets its command typed, its Return left to you
- Overgit's Worktrees says each worktree's state — ahead and behind its base, uncommitted changes, its last commit's age, its pull request's review, its compose stack — what needs you first; a row's menu has Update from Base…, Push, its Pull Request and Review Its Changes
- VoiceOver reads a terminal pane: a text area named by its tab, the screen's text and the selection — a pinned tab's, a pod's or a pane that printed Terraform's secrets read scrubbed, as Ask Agent sends it
- Sessions, Snippets and Overgit's worktrees by keyboard: ↑↓ (j k) walk them, ↩ resumes a session (⇧↩ in a new tab), types a snippet in or opens a worktree; `r` runs a snippet, `e` edits it
- Terraform's roots by keyboard: ↑↓ (j k) walk them, ↩ opens a card, `p` Plan, `v` Validate, `i` Init, `t` Terminal in This Root, `w` workspace, `s` State, `d` Check Drift, ⇧T Test, `a` Ask Why, `?` the keys; ⌘K has each root's State, Check Drift, Test and Validate
- A terminal pane has a right-click menu (⌃-click too): Copy, Paste, Ask an Agent, the last command's output and Rerun, Search, splits and Zoom, Clear, Suspend, Tab Info, Close — a program that reads the mouse keeps its right click
- Deleting a database connection or storage files, dropping a stash, removing merged worktrees and deleting a theme leave Return on Cancel: the button that deletes takes a click
- Overgit's Changes by keyboard: ↑↓ walk its files, Space stages, unstages or marks resolved, ↩ opens the diff, `c` goes to the commit message, `m` opens a row's menu; a click on a row puts the keyboard there
- An agent's browser tab whose redirect was stopped no longer shows the address it never loaded
- Every text handed to an agent — a tool's answer, an Ask Agent prompt, a brief — has its tokens and passwords masked on the way out, and a query's password or token columns are masked
- Ask Agent's sheet shows what is sent for a selection too, says how many values it masked, and can send them unmasked when asked
- Browser: a client certificate's chooser no longer stays on the window when its question is answered or its page closes; every page basic is now checked on a local test page — a client certificate from a stand-in identity (never the keychain in a test run), the camera and microphone through WebKit's mock devices
- ⌘Z and ⇧⌘Z work in a note's reading view: a task ticked there is undone, the page drawn again
- Browser: a page moves between a tab's browser and the Browser Page — Move to the Browser Page and Move to This Tab on its tab menu, the toolbar, the Browser panel's row and ⌘K (View ▸ Move Page, no key by default) — the same page with its history, console, inspector and private store, never loaded again; a page moved out of a tab leaves its agents' tools (a call in flight on it ends saying so), one moved in joins them, and the verb says which
- Browser: a Browser panel in the left rail lists the Browser Page's pages, this tab's and the checkout's other tabs', the tab's servers (containers' ports and Kubernetes forwards too) and the simulator, pinned addresses and recently closed pages; an address opens beside the terminal (or on the Browser Page, Settings ▸ Browser), each row also in Safari, and its address field suggests pinned and recently visited addresses — never a Private Page's
- The group switcher (⌃⌘G) filters its groups as you type, and → walks the highlighted group's tabs
- Writing in a note: Return carries a list, task or quote on (an empty item ends it), a URL pasted over a selection makes a link, and `/` at a line's start offers headings, lists, callouts, code and runnable blocks, tables and the date
- Runnable notes: a shell block has ▶ Run in terminal — shown and asked first, then typed into the selected tab
- Fold Heading folds a note's section in Live Preview, and Unfold All opens them
- Notes tables: a ```dataview block lists notes by their properties — FROM a folder or tag, WHERE, SORT, LIMIT — as Obsidian's Dataview does
- ⌘K finds every menu command — Inbox, Tab Info, Usage, Presentation… — and every setting, which Return opens in Settings at its row; every row shows the key bound now
- View ▸ Files, Sessions, Snippets and Simulator, and Help ▸ Keys Here: the keys of wherever the keyboard is; `?` on a review lists its keys
- Docker's and Activity's `?` group their keys and list the page's window commands; the filter fields say their syntax
- Tooltips, the Inbox and empty panels say the key bound now, not the default
- File ▸ Open Folder… (and its ⌘K row) opens a tab in a folder you pick; New Task outside a repository offers it
- An agent's tab whose CLI Overterm can't find — not on your PATH nor where its installer puts it — says so before typing its command, with Open the Tab Anyway; New Task marks such an agent "(not found)" and starts on Shell only (one reached by an alias, as Claude Code's local install, opens as before)
- Help ▸ Keyboard Shortcuts can be given a key
- Outside a repository, Overgit, Kubernetes and Terraform offer Open Folder…, and Files over your home folder says what to open instead
- The empty Inbox and Sessions say what lands there and how to start; ⌘K's own rows, the group switcher and the plan pane say the key bound now, and ⌘K has a Keyboard Shortcuts row
- After an update, the strip's "What's new in …" chip — there, launch after launch, until you open it or put it away — opens Settings ▸ About, which lists every version since the one you ran before; Help ▸ What's New (and ⌘K) opens it any time, and Settings ▸ About ▸ Updates can turn the chip off
- A new install's sidebar has a Getting Started card: what Overterm is, and five steps — open a repository, pick what New Task starts, start a task, answer a tab that needs you, see what it changed — that tick themselves as you do them, in any order
- Once they are done, the card offers the optional panels to keep; × puts it away, Turn Off Tips (Settings ▸ General) ends it and the tips, and Help ▸ Getting Started (and ⌘K) brings it back
- Kubernetes' Sizing card copies its suggestion as `resources:` YAML, and on a pod opens Resize in Place with it typed in (asked before it is sent); a health finding can be ignored for its object or namespace on a context, counted as "N ignored" and brought back with Stop Ignoring
- Four one-time tips: the first tab that needs you says what the Inbox is, the first production pane what its header means, ⌘K's first showings where Clear the Screen went, the first agent tab what its tools are; Help ▸ Reset Tips shows them again
- On a new install, macOS asks about notifications when you press Allow Notifications… on the first "needs you" tip, not by itself in the background
- Help ▸ Check Setup… (and ⌘K, the Getting Started card, the "isn't on your PATH" warning) opens a Setup page: git, the GitHub CLI, each agent, notifications and the agents' tools — found or not, where Overterm looked, a command to copy or put in a new tab; no tool is run
- Its "Tools the panels use", opened, says what Docker, Kubernetes, Terraform, the language servers and the simulator would use — found by each feature's own finder, never started or pinged
- The Setup page says what runs by itself — the agents' usage command every ten minutes — with its switch, and your own Getting Started times, kept on this Mac only
- Tab Peek shows only the tabs the strip shows, filters its cards as you type, picks one with 1–9, and answers a waiting agent from its card
- A new install opens with a welcome sheet: tick the panels you use (Docker, Kubernetes, Terraform, Database, API…; tools not found on this Mac come unticked) and pick a look — Match macOS, Dark or Light — before anything else
- On a new install, Docker, Kubernetes and Terraform start hidden when their tool isn't on this Mac — said on the Getting Started card with Show, and on the Setup page — and the terminal follows macOS between Catppuccin Mocha and Latte unless your Ghostty config or settings already name a theme; the done card says the theme, with Change…
- The Setup page's "Tools the panels use" lists gcloud (GKE and BigQuery) and protoc (gRPC), and says to open Kubernetes once to check its contexts' credential plugins
- Every tooltip and hint that names a key — the strip's buttons and chips, the panes' close buttons, the pane header, Tab Info, the editor's header — says the key bound now
- Kubernetes port-forwards are kept for the next launch: listed stopped, started again with Start Again or Start All — never by themselves, production's each asked
- Kubernetes: several pods or Jobs picked are deleted together, several workloads restarted together — one question naming each, the count typed on production
- A git push or pull that fails is said plainly with its next step — Pull then Push, Pull with Rebase, Force Push with Lease… (asked, never on the default branch), Publish, Stash
- View ▸ Git: Fetch, Pull, Push, Commit…, Stash and New Branch from the menu, ⌘K and ⌃⌥⌘ keys without opening Overgit, and ⌘K's Check Out rows for the checkout's branches, remote ones too, with Overgit never opened; Push asks git for the branch's upstream rather than the panel's last read
- A merge, rebase or cherry-pick stopped on conflicts: Overgit's Changes lists them as Conflicts, "N of M resolved", each saying what both sides did and how many conflicts are left — a click opens it at the first, Keep or Take a side's version, Mark Resolved, or Ask the checkout's agent to resolve them
- Docker's, Kubernetes' and Activity's pages share one detail pane with the same width limits everywhere (Activity's is no longer a fixed 300 pt), and one empty and error view: an error line offers Copy beside Dismiss or Try Again, and Docker says what it is connecting to
- The detail beside Docker's, Kubernetes' and Activity's lists can be resized by dragging its edge (or with VoiceOver); each page remembers its width, and a double-click on the edge gives back the usual one
- Docker's and Activity's lists have Kubernetes' Copy Rows as TSV/CSV and Export List as CSV… at the end of the rows' menu, built from the columns shown (Activity's commands masked as on screen); File ▸ Export List as CSV… exports whichever of the three pages is showing
- Numbers in the app's words are no longer grouped by the system's language: Redis's MONITOR note says 2000 commands, a port 8080 and a pull request #1234 in Turkish too
- Asking an agent is said two ways: "Ask Why" on a failure (Docker, Kubernetes, the tab's mark) and "Ask an Agent About This Process…", "…These Lines…", "…This Output…" elsewhere; the CI card's is "Ask an Agent to Fix It"
- Docker and Activity have `:` as Kubernetes does: a section by name, then a filter — `:images`, `:containers status:running`, `:listening port:3000`, `:/web`
- With macOS's Reduce Transparency on, the window and its terminals are drawn opaque whatever Settings ▸ Appearance ▸ Opacity says, and translucent again when it is off
- VoiceOver: an Overgit commit row says its branches, tags and whether it is a merge, the scroll map says how many commands ran and how many failed, and the notes graph, which said nothing, is skipped
- Kubernetes: with several rows picked, a verb that acts on one object stays in the menu greyed with "One object at a time, N selected", and its key says so over the list instead of doing nothing
- Kubernetes: the list's filter takes `node:worker-1` (asked of the server as the pod's node) and `age:<10m`, beside `restarts:>3`
- Kubernetes: each kind's list keeps its sort, wide view and hidden columns — after a look at another kind and across launches — and the list's header has a right-click menu to show or hide columns
- Kubernetes: Context Settings… sets the name a context is shown by and its favourite namespaces, and a context is pinned from its menu or the sheet — no editing settings.json by hand
- build: macOS 15 is now the oldest macOS Overterm runs on (it was 13)
- Editor: the bar over a file rewritten on disk under your edits has Compare — the disk's version against yours, a diff in a tab of its own; a problem's hover has Ask an Agent, which hands its line and the problem to the Ask Agent sheet
- Snippets: ⌘K's Open Snippets File opens it in Overterm's editor, and an edit to the file shows in the panel at once — a save from the panel no longer writes over it
- Snippets: Delete… (and ⌫ in the panel) asks first, naming the snippet, instead of deleting it at once
- Snippets: the panel has a filter over names and commands, and a snippet dragged onto another takes its place — the order is saved
- Files: a click gives the tree the keyboard, and it goes on by keys — Space types the path into the terminal, F2 renames, ⌘⌫ moves to the Trash after asking — and VoiceOver says each row's name, whether a folder is open and what git says of it
- Editor: a file's tab has a right-click menu — Close, Close Others, Close to the Right, Close Saved (each asking about unsaved edits as the tab's ✕ does), Copy Path, Copy Relative Path, Reveal in Finder and Open With
- Editor: while a file is open, ⌘K lists the editor's commands that apply to it — Go to Line, Toggle Line Comment, Format Document… — with their keys; chosen, the keyboard goes back to the editor and the command runs there
- Editor: a click on the status bar's error and warning counts lists the file's problems — severity, line and message, filtered as you type — and goes to the one you pick; F8 still steps to the next
- Editor: a file it can't show (binary, too large, not UTF-8) has Open in <its app> and Reveal in Finder under the message, the app being the one Finder would open it in
- Search: Edit ▸ Search Terminal & Files… has a key of its own, ⌥⌘F, that works from the editor and any other focus — the editor's selection becomes the query (⌘F in the terminal is unchanged; ⇧⌘F stays Ghostty's)
- Search: a list cut short says so — the scope's chip shows "50+", All's row "N+ in Files", and Files and Notes end with "More matches — refine the search"; the Files scope reads the checkout wider (100 names, 10 lines a file, 300 lines), as Notes does its vault
- Search: the Files and Notes scopes say why they show nothing — "Searching…", "No files or lines match" (Notes: "No notes or lines match"), or "Not a git checkout" — instead of an empty space under the chips
- Docker: each section of the page keeps its own filter — words typed on Containers no longer empty Images — and every list says "Nothing matches …" when its filter leaves nothing; Builds and Models are filtered too
- Docker: Images, Volumes and Networks are tables like Containers — Used By, Size, Created (a network's Subnet) columns, sorted by a click on a title, biggest first a click away; their filter knows is:unused, is:used, is:dangling, is:anonymous, is:builtin and project:, and an empty list says what would fill it (Volumes offers Import Into a New Volume…)
- Docker: the page opens where it was left — its section, Running only, the order, folded projects, each detail's tab, each list's selection and order — kept across launches (never the filter)
- Docker: VoiceOver names the page's icon buttons — Keys, the menus, fold, Scan Again, a project's and a service's verbs, a copy's stop — the filter says whose section it filters, and the Images, Volumes and Networks rows say what they hold
- Docker: the engine menu's contexts are a real choice, the one in use ticked by the menu, and a remote engine's card is outlined and marked Remote, its host named
- Docker: an empty Containers list offers Run an Image… (the Run window, as n) and Pull an Image… (Images) instead of only a sentence
- Docker: a container's Stats keep the last 15 minutes while its detail is open and draw CPU, memory against its limit, network and disk as rates with the app's time charts — one cursor, values on hover, Copy Values as CSV — still read only while the tab shows
- Docker: a container's Inspect can be searched — matching lines marked, ↩ to the next, AppKit's find bar on ⌘F in the text — and folded by the JSON's structure: Fold to the top-level keys or two levels, or double-click an object's first line; a fold opens around a match
- Docker: a container's or a project's log, on the page and in the right slot, keeps its options for the window, saves with Save As…, reads older lines from the engine when scrolled to the top, and ⌘F goes to its filter — as Kubernetes' logs do
- Docker: a compose project's row in the panel opens the project on the right, where a container opens — its merged logs and its services — instead of only folding
- Docker: the panel works by keyboard once clicked or focused — ↑↓ walk its rows, ←→ fold a project, ↩ opens a row on the right, m its menu, and the page's letters (s, r, e, u, D…) do the row's verbs; a row shows it is busy while its verb runs, and the panel's error line has a × to dismiss it
- Docker: a container outside the checkout that exits with an error or turns unhealthy stays in the panel for a few minutes — red, with its exit code, Ask Why in its menu and a × to dismiss it — even when the panel lists nothing else running elsewhere
- API client: Copy as cURL and Prettify say why they did nothing — the request's problem under the address bar, the JSON's error beside Prettify — instead of a beep
- API client: the request's address bar has an environment chip that opens the panel's environment menu, and the response's summary names the environment it was sent with
- API client: a line under the address bar names the {{variables}} nothing defines — in the environment picked, or with none picked — before the request is sent
- API client: a request's Token and API key fields are masked with a show/hide button, and a credential typed there as it is can be moved to a secret of the environment — {{name}} in the file, the value in the keychain
- API client: a request's Settings tab sets its own timeout and redirects (Bruno's `timeout` and `followRedirects` keys) over the app's, and lets one HTTPS host of a collection through with its certificate unchecked — kept on this Mac, shown beside the URL
- API client: the response's body has a find bar (Edit ▸ Find…) and Save Body As…, which writes its bytes as they came; an image or a PDF is shown as one, and any other binary body says its size and type instead of showing garbage
- API client: an environment opens as a table of its variables — marking one secret moves its value to the keychain and leaves only its name in the file — and Folder Settings and collection.bru open with the request's Headers, Auth, Vars, Script, Tests and Docs tabs; the eye still shows the text
- API client: an MCP tool with a flat input schema takes its arguments in a form — a picker for choices, a switch for booleans, fields for text and numbers, required ones marked — with the JSON a click away; Call checks required arguments and types first and says what is wrong under them
- API client: a request whose tests or assertions pass counts as passed whatever its status — a 404 they expect is passed in the panel, the Runner and an agent's run; the panel shows the status's colour and the tests' tick apart
- API client: ⌘K lists the collection's requests — method, name and folders — and opens the one you pick, and offers Switch Environment to each other environment; both only from what the panel has already read
- API client: an import's notes stay in a strip under the panel's pickers until dismissed, instead of an alert that stopped the work
- API client: the request tree works by keyboard once the sidebar has it (a click on a row gives it) — ↑↓ move, ←→ fold and unfold, ↩ opens, ⌘↩ sends, ⌫ moves to the Trash after asking — and each row tells VoiceOver its method, name and last status
- API client: requests reorder with Move Up / Move Down in the row's menu or a drag onto another request, and move between folders with Move to Folder or a drag onto a folder — only the affected requests' seq is rewritten, unsaved edits saved first
- Settings: the JSON button shows a dot while edits aren't saved, and switching section or closing the Settings tab asks Save, Discard or Cancel instead of dropping them
- Settings: a shortcut's conflict is written in its row, and recording a key another command has asks Reassign, Keep Both or Cancel before anything is saved
- Settings: a search lists every matching setting under its section in one scrolling list, and the section list shows how many each has
- Settings: a number can be typed beside its stepper, checked against its range; a slider saves when let go; a font can be typed by name, and one not installed is said
- Settings: Open Your Ghostty Config opens it in Overterm's editor, and a config that doesn't exist yet is said, with Create, instead of being made
- Settings: the JSON view is Overterm's editor — JSON's colours, line numbers, and settings' keys, their choices and command ids completed as you type
- Settings ▸ Themes: the gallery works from the keyboard — Tab onto a card, the arrows move between them, Return picks — each card has a "…" menu with Duplicate, Edit and Delete, and VoiceOver says it as "Dracula, dark, selected"
- Settings ▸ Themes: "Back to <theme>" under the current card goes to the theme you had before your last pick, and a second press comes forward again
- Terraform: a root's card has Root Settings… — its shown name, a class set by hand and plan only or writable, written to settings.json in place; making a production root less strict asks for its name
- Settings ▸ About: when updates can't be checked because gh isn't installed or signed in, it says so once beside the switch; an Overterm installed with Homebrew offers Upgrade in a Tab, which types brew upgrade --cask overterm without running it
- Activity: with several rows selected, the menu and k, K and p offer Stop, Force Quit and Suspend over all of them (and Keep for Left Behind rows) — one question lists each, each is read again when you confirm, and any left alone is named with why
- Activity: the page opens on the section you left it on, as it already kept the grouping, tree and sorts
- Activity: the header keeps only its controls; what the page says of itself — Reading…, order held, a stop's or a free's outcome, what is stopped with Resume All, the process limit, why a key did nothing, following — is a line under the list, and the header fits a narrow window
- Activity: Group in the header is a menu of the six groupings with the current one ticked, instead of stepping to the next on each press (G still steps)
- Activity: the parents and children in a process's detail are buttons — reachable with Tab, named by VoiceOver, lit under the pointer, their tooltip saying where they go
- A pane's header shows at most three port pills; past that two and a +N whose list has each server's Open, Free… and Show in Activity, so a busy pane's header stays on one line
- ⌘-click on a pane's port pill opens the server at once; View ▸ Panes ▸ Open This Pane's Server (no key by default, bind one in Settings) opens the focused pane's server, or offers a menu when it has several
- Activity: the meters show the Mac's network in and out and its disks' reads and writes a second
- Activity: the list is quicker on a crowded Mac — with 5,000 processes its first read takes half the time, each tick's rows a quarter less, and a quiet tick with many short-lived processes about half the CPU
- Notes: the panel works from the keyboard — the arrows walk the tree, Return opens, `m` opens a row's menu, Space, F2 and ⌘⌫ as in Files; in the filter ↑↓ move, Return opens the first match and Esc clears; VoiceOver says each row and pane entry as a button
- Notes: Graph View finds a note by name — what it finds lit and centred, ↑↓ step through it, Return opens it — shows or hides orphans and notes not written yet, colours notes by their top-level folder with a legend, and VoiceOver reads each note in it
- Notes: Find… works in a note's reading view — a bar over the page with Previous, Next and Done, "Not found" when the note doesn't say it; the keyboard goes to the page when the reading view opens, no longer left in the hidden text
- Notes: New Note…, Note for This Branch, Last Command’s Output to Today’s Note, Ask an Agent About This Note… and Live Preview are in View ▸ Notes and can be given a key in Settings ▸ Keyboard Shortcuts (none by default)
- Notes: the editor's header shows a note's mode — Source, Live or Reading — and switches it; the eye's tip says what it shows for a note, a drawing or a request, no longer "Preview Markdown" for all of them
- Notes: Move to Trash… on a note says which notes link to it and that those links will break; on a folder, how many notes it holds and which notes outside it link in
- Notes: the vault's Tasks list says how many more notes with open tasks it holds back past the first 60, with Show All; a tag's notes show the folder each is in
- Notes: what can't be done is said instead of a beep — a task that moved since the list was read, a branch's note asked off a branch or outside a checkout, a pasted image that couldn't be saved, a linked note that couldn't be made, a link a note may not open — and a drop's names already there are said in one sheet, not one each
- Agents: a write you decline, a setting that refuses a tool, or something not found comes back to the agent as the tool's answer, not as a broken call
- Settings: an agent tool switch changed while agents are running says beside itself that they see it only after a restart
- Agents: Overterm's tools take each other's argument names — contains, grep or filter; limit or tail; max_chars, max_body_chars or max_bytes; statement for db_query's sql
- Agents: Overterm's MCP server is titled Overterm and tells the agent which of its tool groups it carries; its name, overterm-browser, stays
- Agents: each of Overterm's tools says whether it only reads, may destroy something, or reaches outside this Mac, so an agent's client can tell
- Database: the panel's tree works from the keyboard — ↑↓ move, → ← open and close, Return does the row's click, m opens its menu — and in a result's grid Return or F2 edits the cell, Delete marks rows deleted and ⌘S saves; Run All, Next and Previous Result Tab and Focus Results can be bound in Settings
- Database: Stop stops the statement on the server — PostgreSQL, MySQL, MariaDB, ClickHouse, SQLite and ksqlDB — and the tab says "Stopped on the server", or that it may still be running there where the kind can't stop it
- Database: a connection the server or its SSH tunnel closed is shown as lost instead of open, with Reconnect on its row and in the result's tab; a read is run once more on a new connection by itself, a write never is
- Database: Duplicate is in a bucket store's menu too, and a copy the keychain refuses is said instead of silently missing
- Database: a saved query's click puts it in its console at the caret instead of running it (Run stays in its menu), ⌘K lists saved queries, Delete… asks first, and saving under a name already taken says "Replaces the one saved as …"
- Database: a result's "Read only" is a button that says why its rows can't be edited, and a failed Save shows its whole error with the statements it ran
- Database: PostgreSQL, Redshift, MySQL, MariaDB and ClickHouse connections take a pasted URL — postgres://, mysql://, mariadb://, clickhouse:// or a JDBC one — spread over the fields with its SSL mode; its password goes only to the password field, kept in the keychain
- Database: New Connection's menu groups its kinds — SQL, documents and key-value, search, time series, streams and queues, storage — and the empty panel names a few with More… for the rest
- Database: VoiceOver names the console's icon buttons (History, Save Query, Save Rows, Close Result) and the panel's Refresh, and says a result cell's change — edited, deleted on Save, a new row — beyond its tint
- Database: saving a result says when the file couldn't be written; a result cut at the row limit offers "Save the First N Rows" and Save All Rows, which runs the read again for every row; INSERT statements quote names and values as the connection's database does and write numbers by the column's type
- Database: the panel's filter matches connection and saved query names too, and opens the tree to tables, columns and listed files already read that match — never reading anything for it, and saying so
- Storage: a download from S3 or GCS shows its progress in the panel's transfers beside the uploads, every transfer has Cancel while it runs, and a finished download has Show in Finder
- Database: the console's History is searchable and shows when each statement ran, its rows or error and who ran it — you or which agent — with Insert into Console and Save as Query…; each connection keeps its own last 500
- Browser: Focus the Browser's Address (View ▸ Columns, ⌘K, bindable) opens the column if needed and puts the keyboard in the address field from anywhere; ⌘K adds Open in Browser… and a row for each port the tab serves
- Browser: the empty column's list of the tab's servers updates while it shows — a server started with the column open is offered at once, not after a tab switch
- Browser: a link clicked in the terminal no longer replaces the page you are on — it loads there only on the same host and port, else in that site's open page, else in a new one
- Simulator: the device you pick stays picked — with two booted, the picker no longer jumps back to the first every three seconds — and is remembered across launches
- Browser: ⌘F finds in the page (⌘G and ⇧⌘G go on, Esc hides), and ⌘+, ⌘− and ⌘0 zoom it — remembered per site, shown in the address field while it isn't 100%
- Browser: the console has level chips, a text filter, a time on every line and a height you drag; Preserve Log keeps the log across page loads with a line between pages, and new lines are added rather than the whole log redrawn
- Simulator: the screen tells VoiceOver which device it is and whether it is live or a picture, and the toolbar's Device menu has Lock, App Switcher and Light or Dark Appearance
- Presentation Mode shuts the right-hand column when it shows the simulator too — even with the browser switched off — and brings back whichever it showed when you stop
- Simulator: Open Simulator's tooltip no longer says taps only work there while the pane is sending them itself
- Simulator: booting a device shows a spinner in place of the Boot button, and a boot that fails says what simctl said in the pane's note line
- Browser: a page's tab has a right-click menu — Reload, Duplicate, Copy Address, Open in Your Browser, Close Other Tabs — and ⇧⌘T in the browser reopens the pages you closed
- Editor: the status bar says LF, CRLF or Mixed; a UTF-16 file with its byte-order mark opens and is saved back as UTF-16, and a file that isn't UTF-8 opens as Latin-1, read only, said in the bar, instead of not opening
- Editor: File ▸ Save All (⌥⌘S) writes every edited file, from the terminal too, and Save As… writes the file showing under a new name, its tab following it; a cluster object's YAML or a pane's output is never written by either
- Files: drop a row on a folder to move it there (⌥ copies), open editor tabs following it as after Rename, and Duplicate is in a row's menu; a name already in the folder is asked about with Keep Both, nothing replaced
- Search (⌘F): on a file or a line, ⌥↩ types its path (with :line) into the terminal and ⌘↩ opens it in the app picked for files
- Search (⌘F): Match Case, Whole Word and Regular Expression switches for file contents; a regular expression git can't read says so
- Editor: typing a call's arguments shows the language server's parameter hints over the caret, the parameter being typed in bold; Esc or leaving the call puts them away (Show Parameter Hints asks by hand, no key until you bind one)
- Editor: a file of another checkout than the selected tab's names that checkout on its tab and at the head of the path bar, so two worktrees' copies of one file aren't taken for each other
- Editor: a press on the gutter's change mark shows the lines HEAD had there, with Revert… (asked, undoable, nothing written to git) and Show in Changes; Next/Previous Change and Revert Hunk follow the gutter's marks with the inline diff off too
- API client: an agent's run no longer cancels the one you have going in the Runner — it is refused until yours has finished
- API client: a gRPC Send on a production environment asks you to type its name, whatever its method
- API client: a request keeps its last 20 responses this session, in memory only; the response bar's clock lists them and compares any with the latest — status, headers and body as a diff
- API client: a server-sent events response shows its events as they come, with the time to the first, and Stop ends the stream keeping them; the response then has an Events tab
- API client: a request's … menu lists the cookies its collection was given, by name and domain, to delete one or Clear Cookies; the Timeline shows the Cookie header they added
- API client: a script calling a Bruno function Overterm doesn't have — bru.sendRequest, runRequest, the global environment, the cookie jar — says so in the console and to run the collection with bru, instead of a bare TypeError; bru.sleep says it didn't wait
- API client: the response's Headers tab says its headers are sorted by name as Foundation reports them, without the server's order, case or repeats
- API client: a gRPC server's gzip-compressed messages are read instead of failing the call
- API client: Prettify lays out a GraphQL query — a field a line, arguments on the field's line — and indents its variables
- API client: the Runner can stop at the first failure, pause between requests and go round several times, and Copy Report gives a run as Markdown or JUnit XML, secrets masked
- MCP inspector: a server that says its tools, resources or prompts changed is read again, and one asking for its roots is told the checkout
- API client: a request with AWS Sig v4 auth is signed and sent — access key, secret, session token, service and region — instead of saying to run it with bru; Copy as cURL carries the same signature
- API client: Update from OpenAPI reads a document again against its collection — its new operations added, no request written over, the ones that differ or are gone listed
- Database: each connection's form says what agents may do there — off, schema only, read, or ask every time (production asks unless set) — and whether they see columns named like secrets, masked otherwise
- Database: Explain in the console shows the statement's plan as a tree on PostgreSQL, MySQL, MariaDB, SQLite and ClickHouse; Explain Analyze asks first, since it runs the statement, and a Slow Queries row has Explain in Console
- Database: a result cut at the row limit has Load More, which runs it again for more rows; the status bar searches the fetched rows and counts the selected ones with their sum and mean, and an inspector shows the selected row whole, JSON laid out
- Database: on PostgreSQL, MySQL, MariaDB and SQLite an opened table shows its primary, unique and foreign keys and defaults on its columns and an Indexes group, its menu has Copy DDL, and agents' db_schema says them too
- Database: a SQL statement's `:name` placeholders are asked for when it runs, written in as values, and remembered by the console
- Database: connections can be put in groups that fold — production ones under Production unless grouped — and moved up and down; Import Connection URLs… adds connections from pasted postgres://, mysql://, mariadb://, redshift:// and clickhouse:// URLs
- Database: Prometheus, Loki and Tempo consoles take a Custom window from one time to another, a span dragged across a graph sets it, and a PromQL graph can refresh itself while its console shows
- Database: an AWS profile that signs in with SSO or a credential process works for S3, DynamoDB and OpenSearch — resolved by your AWS CLI, kept in memory only — and PostgreSQL, Redshift, MySQL and MariaDB take a CA bundle for Verify Full
- Storage: a file can be renamed, moved and copied on the server, and an S3 link copied valid for an hour, a day or a week
- Database: a transaction left open in the console is shown with Commit and Roll Back; row saves wait for it, and closing the console or disconnecting asks first
- Database: Import CSV… on a PostgreSQL, MySQL, MariaDB or SQLite table adds a file's rows in one transaction, its columns matched by name, asked first with what goes where
- Notes: what an agent reads of a note has keys, tokens and passwords in it masked
- Notes: searching the notes says how many weren't searched because iCloud hasn't downloaded them to this Mac
- Notes: Bold, Italic and Toggle Task for Markdown, in ⌘K and bindable in Settings ▸ Shortcuts
- Notes: New Note from Template in the panel's + menu, and a branch note can start from a template of yours (Settings ▸ Notes ▸ Branch note template)
- Notes: Print Note… and Export Note as PDF… in View ▸ Notes, from the reading view
- Notes: audio and video from the vault embedded in a note play in the reading view
- Notes: Previous Daily Note and Next Daily Note step to the nearest daily note the vault has
- Notes: a drawing can be copied as PNG or SVG, or exported to a file, from View ▸ Notes
- Notes: the backlinks pane lists what the note links to too, with Create on a note not written yet
- Notes: the vault's tasks can be filtered, and a task shows its due, scheduled or done date as the Tasks plugin and Dataview write it
- Notes: in a note's properties block, keys the vault uses and tags are completed as you type
- Docker: an agent's container list says which containers are its checkout's and which another's, and the question for an agent's stop, change, exec or compose on another checkout's says so in its title
- Docker: Kill ends a container that won't stop at once (agents can ask to as well); a project's Down names its volumes and their sizes, and Down and Remove Volumes… takes them too, asked first
- Docker: a container's Overview lists the health checks the engine keeps — time, exit code and output, secrets masked — how many failed in a row, and how many times it was restarted
- Docker: a container's mounts can be copied; a bind mount's folder opens in Finder or Files when the engine is on this Mac, and a named volume's row shows it on Volumes
- Docker: a secret-looking env value in a container's Overview has Show — unmasked for 30 seconds, here only — and Copy Value, neither on a remote or production engine
- Docker: Volumes and Networks have New Volume… and New Network…, and a tagged image has Push in a Tab — the registry's sign-in stays the CLI's
- Docker: a container's and a project's Events tab lists what the engine said happened — started, stopped, died, killed, health changed — newest first, kept in memory while Overterm is connected
- Browser: an agent's snapshot reads web components and same-origin frames, says what is checked, disabled or expanded and a select's choices, and says what it left out; browser_wait waits for text or a selector and browser_press presses a key
- Simulator: the Device menu opens a URL on the device, installs a .app, launches an app by its bundle identifier and terminates it — through simctl, so they work even where the device ignores taps from other apps
- Simulator: where the device ignores taps from other apps (Xcode 27), the pane's note and Settings ▸ Browser say what still works
- Browser: reload on save can be turned on or off for one page from its tab's menu, and Settings ▸ Browser can name the files whose save reloads it (*.html, templates/*)
- Browser: Device Mode (View ▸ Develop, the toolbar's phone, ⌘K) shows the page at an iPhone's or iPad's size or one you type, rotated, at 1x/2x/3x, with the device's user agent, a colour scheme and print media if you ask — in Overterm, signed in; scaled to fit the column, its size kept with the Web Inspector docked, and off gives everything back
- Settings: Reset Section… in a section's header puts every setting changed there back to its default, after a question naming each one; settings.json's other lines and comments stay
- Settings: Keyboard Shortcuts lists the Docker, Kubernetes and Activity pages' own keys, read only, and Settings' search finds them
- Updates: a downloaded DMG is checked against the SHA-256 its release publishes before it opens — one that doesn't match is removed, never opened — and About says whether it was checked
- Activity: closing a window or quitting lists what will keep running by tab with a checkbox each, as closing a tab does; what you tick is stopped first, read again, and what you leave is kept
- Activity: Tab Info's Total row and each Agents card show the last 15 minutes of CPU as a small strip beside the number, a gap where nothing was read
- Activity: an empty Left Behind says it finds a process with no terminal whose group's leader ended only once its folder was read
- Activity: Listening says "published by ngrok" (or cloudflared, ssh -R…) for a port a tunnel client reaches, and its tooltip says who can reach it from outside
- API client: a gRPC request is called as gRPC by an agent's api_send and the Runner, and agents read a GraphQL or gRPC request's schema with api_schema
- API client: a response can be kept as a request's baseline and later ones compared with it, ids and timestamps ignored — in the response's history menu, the Runner's Baselines menu, and agents' api_compare
- Notes: ⌘K finds notes by name or alias once you type, and offers Create Note “…” when no note has that name
- Notes: resting the mouse on a link shows the first lines of the note it names (its section for #heading); a note's `path/file.swift:42` opens the checkout's file at that line — a click in Live Preview or the reading view, Go to Definition in the text — the editor's Copy Link for Notes writes one, and Notes Mentioning This File searches the vault for it
- Notes: Undo Overterm’s Last Note Change… (View ▸ Notes) puts back what Overterm wrote into a note no tab had open — a task ticked from the Tasks list, a line added to today's note, the links a move wrote again, and the move — while the note still says what Overterm wrote; only with Settings ▸ Notes ▸ Keep a copy before Overterm changes a closed note, on by default (the copies are kept outside the vault, the last 20 for a week)
- Notes: Review Note for This Pull Request (View ▸ Notes, ⌘K, the Pull Request pane's note button) opens the pull request's note in the vault — written the first time with its title, link and changed files as a checklist — and Post Review Note as a Comment… shows the whole text, checks the pull request is the one the note was written for, and posts it with gh only when you press Post
- Notes: Draw This Compose Stack (View ▸ Notes, ⌘K) makes a new Excalidraw drawing of the checkout's compose stack Overterm already read — each service with its image and ports, an arrow for each depends_on, each box linked to its line in the compose file (a click opens it) — its words masked as agents' briefs are
- Notes: Draw This Terraform Plan (View ▸ Notes, ⌘K) makes a new drawing of the plan the right slot shows — each resource it changes with what happens to it, an arrow to each changed resource its configuration reads — from the plan's masked model, masked again
- Notes: Draw This Kubernetes Tree (View ▸ Notes, ⌘K) draws the tree the Kubernetes page's detail read for an object — its owner chain down to containers and what it uses, selects or routes to, each with its health — nothing asked of the cluster for it
- Notes: This Note’s Git History (View ▸ Notes, ⌘K) shows, in a vault kept in git, what the note's last five commits changed in it as a review tab
- Database: Format Statement lays a console's statement out a clause a line in one undoable edit (only whitespace moves), and a table's Copy Statement writes SELECT with every column named and INSERT, UPDATE and DELETE with its real columns as :name placeholders, its primary key in the WHERE
- Database: an UPDATE or DELETE counts the rows it changes before it is sent (Settings ▸ Database, on by default) — the question says "This changes N rows of <table> on <connection>", or that it couldn't count a statement over several tables or one picked by ORDER BY or LIMIT
- Database: a connection's history keeps what an agent asked to run and was refused or declined, says it "Not run", filters by You or Agents, and counts what agents ran and were refused there
- Database: Ask Why on a failed statement, Ask an Agent About This Statement in the result bar, and Ask an Agent About This Query… or This Wait… on a Slow Queries or Locks row — the engine and version, the statement with its secrets masked, the error, and its tables' columns, keys and indexes go to Ask an Agent's sheet; selected rows only if you tick them
- Database: a result with a date, number or text column and numbers beside it can be drawn — the result bar's chart button shows lines or bars over the rows fetched, the column along the bottom, the values and a column to split them into series picked above it
- Database: the Server page's Overview draws its numbers over time while it shows — connections against their limit, transactions or queries a second, cache hit, sessions waiting on a lock, replica lag (PostgreSQL, MySQL, MariaDB, Redis) — the last half hour, in memory only
- Database: a result of one table's rows follows its foreign keys — Go to Referenced Row on a key's cell opens the row it points at, and Rows Referencing This lists each table pointing at the row and opens its rows, each in a result tab of its own (PostgreSQL, MySQL, MariaDB, SQLite)
- Database: a connection can be bound to a checkout (its menu's Bind to This Checkout, kept in Overterm's folder, never the repository) — the panel lists the window's checkout's connections first, and a local connection whose port that checkout's compose stack moved is listed there on the stack's own port, with the same settings and password; agents' db_connections lists their pane's checkout's first
- Database: Compare Schema With… on a connection puts two connections' schemas side by side — tables only on one side, and for a table on both its columns (type, NULL), indexes and foreign keys that differ — read from each catalog, Copy for the whole comparison
- Database: Migrations… on a connection of the window's checkout knows Prisma, Rails, Alembic, Flyway, golang-migrate and Django by their files, reads what the database applied from the tool's own table, and lists what is pending; Run in a Tab types the tool's command into a new tab in the checkout, never runs it
- API client: a request saved from the browser's network log takes the environment's {{baseUrl}} (or the variable holding its address) where its siblings do
- API client: an agent can be asked to write the checkout's requests from the API's descriptions found here, or a request's tests from its last response (masked)
- API client: New API Request to :N on a pane's port, a forward, a container's published port or a Listening row opens a draft to that address
- API client: an environment's plain variable can take another value in one checkout only — kept in Overterm's folder, shown "overridden here", never written into the .bru
- API client: Repeat… sends a request up to 500 times and gives p50, p95, max and the count of each status — asked first on production, and for a write even to this Mac
- API client: a response's trace or request id shows as a chip — copied, its trace opened in Tempo, or a Loki search for it put in the console for the last hour, not run
- API client: a review touching requests has an API section — the requests it changes, run in the Runner, and the run posted to the pull request, masked, only when it ran the pull request's head commit
- API client: the MCP inspector's tool calls can be saved by name — secret arguments in the keychain — loaded back, called again, or all run as a smoke check
- Docker: a failed build has Ask Why — its failed step, the step's last output lines, the Dockerfile's lines around it and its platform go to the checkout's agent, secrets out, once its build args are read
- Docker: a running container's overview has Run in It — a command run inside it through sh, its output (bounded) shown below, ↑ for the lines run before (memory only); an editor, a pager or a shell alone goes to Open in a Tab, and on a production engine its name is typed first
- Docker: a compose project's Graph tab draws its services as a graph — what each waits for (depends_on) as arrows, each service's state and published ports; pressing one opens its container
- Logs: a log tab's Errors strip lists the newest error-level lines by service and time — pressing one pins it above the log with the lines around it, held while the stream scrolls on; Pin Above the Log on a right-click holds any lines (Docker's and Kubernetes' logs alike)
- Docker: a volume's Snapshot… keeps a named, dated copy of it with its size, and Restore from Snapshot puts one back — asked first with what is overwritten, the containers using it stopped and started again after
- Tasks: removing a worktree also lists the containers outside its compose stack that mount its folders (docker run -v), and offers to remove them first; Clean Up Merged keeps such a worktree and says why
- Docker: a compose service built from the checkout says when its running image is probably older than the code — "web's image is probably older than 3 changes here", commits and edits under its build folder since the image was made — with its Rebuild beside it; skipped where Watch or a bind mount keeps the code in, read only while the row shows
- Editor: a Dockerfile has a bar under it — Build in a Tab, Check (BuildKit's Dockerfile checks, on the button only, its warnings marked on their lines) and each FROM's image as this engine has it
- Docker: the panel's Worktrees section shows each of the repository's worktrees' compose stacks side by side — running or not, its ports (its own ones marked), each service's image — with Up, Down and Open on each row, from what Docker already knows
- Terminal: a failed command's pane header has Ask Why — the command, its exit code and its output's last 200 lines to an agent, scrubbed as ⌘L scrubs, shown before it is sent
- Terraform: an apply that went through offers Show State beside Plan Again, and a Verify row that reads the state there on a press — what it holds, and the outputs that open an address, a database or a cluster (Open in Kubernetes for one with a kubeconfig context)
- Activity: a Listening row held by a container, a Kubernetes forward or a database tunnel offers Show on the Docker Page, Show in Kubernetes ▸ Forwards or Show in Database — it only goes there
- Logs: a `file:line` in a container's, a compose project's or a pod's log opens in the editor on ⌘-click or from the line's menu — a container's path mapped through its bound folders, else looked for in the project's or the pod's bound checkout, bounded, never outside it
- Tasks: File ▸ Remember This Checkout's Working Set keeps its browser pages (addresses without their query), API environment, database connection and compose project in Overterm's folder; Restore… (⌘K too) shows them first, then opens and picks them — an environment's local addresses following the stack's moved ports as this checkout's own values, the .bru untouched; nothing is started or connected
- Activity: a filter can be saved by name and applied again from the bookmark beside the filter field or ⌘K — Dev Servers, Strays, Under Rosetta, Preventing Sleep and Reachable from the Network come with it — and the sidebar counts the listeners another machine can reach, Listening filtered to them on a press
- Activity: ⌃⌘A offers Free :N… under each port and Stop… under each process — the page's own question, asked without opening the page
- Activity: Ask an Agent About This List… (the header's sparkles, or ⌘L with no one row selected) hands an agent the rows shown or selected as a masked summary — the busiest by CPU and memory, what listens, Left Behind, Overterm's notes — names, pids and usage only
- Activity: Processes' Ended button lists your tabs' processes that ended in the last 15 minutes while the page read — how long each lived, its most CPU and memory — in memory only
- Activity: Notify When It Ends on a process, Tell Me When :N Is Free on a listener, and ⌘K's Tell Me When a Port Listens… (or Open a Port When It Listens…) mark the tab, the Inbox and a notification once it comes true — checked every 5 s, page shown or not
- Tab groups: a group chip's tooltip says what its tabs' processes come to — processes, servers, memory, listening ports and the most CPU in 15 minutes — from Activity's last read
- Activity: with Settings ▸ Activity ▸ Agents can ask to change their own processes (off by default), an agent may ask through proc_stop to stop a process it started — asked in its window every time, Cancel the default; KILL only after a TERM, the pid typed
- Editor: Go to File (⌘P) with nothing typed lists the checkout's files used last first, kept across relaunches (a typed name still ranks by its match, recency only breaking ties), and ⌃` goes through the open files in the order last used — held, further back; let go, the file it stopped on is the latest
- Browser: a page's tab can be renamed — Rename Tab… in its menu or a double-click; Use the Page's Title goes back — kept in the session (never a Private Page's) and carried when the page moves
- Browser: Pin Tab keeps a page first in the strip, drawn as its initial with the title in its tooltip; a pinned tab isn't closed — Close says to unpin it, Close Other Tabs leaves it — and stays pinned in the session
- Browser: Suspend Tab and Suspend Other Tabs let a page go to free memory, keeping its address, title and name — dimmed with a moon, it loads again when it shows; never a Private Page, the page showing, one an agent acts on, or one with something typed in it; Settings ▸ Browser can suspend the Browser Page's background pages after a while (off by default)
- Browser: right-clicking the Browser Page's tab in the strip offers New Page, New Private Page, Reopen Closed Tab, Suspend Background Pages and Close Browser Page; every other page's tab (Settings, Docker…) offers Close
- Activity: a Disk section (4) lists the caches on this Mac — Docker's, pnpm, npm, Yarn, uv, pip, Go, Homebrew, Cargo, Gradle, Playwright and Puppeteer browsers, Hugging Face models, old mise versions, Xcode DerivedData, the Trash, month-old installers in Downloads — each with its size and exactly what cleans it: the tool's own command typed into a new tab for you to run (its dry run first where it has one), its folders to the Trash, Docker's through the Docker page's Clean Up; each asked first, nothing on its own
- Activity: Disk's Big Files ranks a folder's folders and files by size on disk — into a folder with ↩, Reveal in Finder, Move to Trash asked — and Changes names the folder that grew or shrank since an earlier scan
- Activity: the free space beside Disk and in the meters; under Settings ▸ Activity ▸ Low disk under (10 GB) the rail's Activity button says so and opens Disk with what could go
- Activity: opening Disk asks macOS nothing — Downloads is read only when its row is pressed, Big Files starts at the tab's checkout (Scan Home… a button saying what it passes over), and Desktop, Documents, Downloads and iCloud Drive are passed over and named unless a scan starts inside one; other volumes and iCloud placeholders are never read into, unreadable folders are counted, and "available" says what is purgeable
- Activity: Disk's Move to Trash never takes a repository, a checkout, your home's own folders, credentials or app state, and says why; it checks at the button that the folder is still the one listed, asks for the name of an unrecognised one of 1 GB or more, and "could go" says "up to" where a tool keeps part; mise's row keeps the versions your checkouts pin, and a scan's history is kept on disk only for a folder inside a checkout
- Docker: Shell (e) opens a container's shell in its detail's Terminal tab, so you stay on the page — kept while you look at other containers or leave the page, closed by its × (asked as a tab is), counted when the window or the app closes; Move to a Tab hands it, still running, to the strip, and Shell in a Tab is still in the container's menu
- Snippets: a History list beside the snippets — this folder's commands with exit status, duration and run count, filtered to failed ones or this checkout, each with Run Again, Insert, Save as Snippet… and Forget; ⌘K's Command History opens it
- Clipboard: a clipboard history, off by default (Settings ▸ Clipboard) — Signalbox's list and detail over any app on its key (alt+space, changeable; a key another app holds is said), text and images with the app and time, pins, search and your snippets; Return pastes into the app you were in with Accessibility, else copies and says so, and into Overterm's own terminal through its paste; password managers' copies, credential-looking text and Overterm's own secrets aren't kept (the first two only if you ask, then masked); kept as text in a file in Overterm's folder (0600: anything running as you can read it, an agent's shell included); agents get no tool for it
- API client: WebSocket requests, as Bruno writes them — Connect with the request's headers, auth and environment, a composer for JSON, text or XML messages, and a timed transcript of what was sent and received (the last 1,000 lines, said when earlier ones go); production asks before connecting, and closing the tab closes the socket
- Files and the editor: Run… on a file lists the checkout's Makefile targets, package.json scripts (npm, pnpm or yarn by its lockfile) and justfile recipes, and the snippets that use {{file}}, {{line}} or {{selection}} filled from the file, the cursor and the selection; the line chosen is typed into the selected terminal, named in the sheet, and left for you to run
- Search: ⌘F's Open Results in a Tab (⇧⌘↩) keeps the file results open in the right-hand pane — grouped by file, each line with the lines around it, opened at a click while the list stays; searched again with Refresh, Match Case, Whole Word and Regular Expression, in this checkout or every worktree of the repository, each under its branch
- Editor: ⇧⌘M (Problems in Open Files, in ⌘K too) lists every open file's errors and warnings in one list, grouped by file with the worst first — a row opens its file at the line, Tab switches to this file's alone — and Ask an Agent to Fix These… hands the ones listed to the Ask Agent sheet, secrets masked, nothing sent until you send it
- Browser: Pick an Element — the toolbar's scope (View ▸ Develop, ⌘K; bindable) outlines the element under the pointer, and a click, which the page never gets, opens Ask an Agent with its selector, role and name, box, visible text, HTML (cut when long, nothing typed into a field), the source file a dev build's attributes suggest (a guess, said so) and a picture cut to it, masked as an agent's screenshots are; Esc cancels; an element inside a same-origin frame is picked, another origin's frame as the frame itself
- Browser: a page in a tab you aren't looking at marks its tab only for an error nobody caught, an unhandled rejection, a failed request or a load that fails outright — no longer for every console.error — once a page load for each, the tab's note and the page's row in the rail's Browser panel saying how many; Ask Why names the uncaught ones first; Settings ▸ Browser turns it off
- Editor: while a file scrolls, the first line of each block the top of the editor is inside stays pinned over the text — a YAML key, an HCL block, a Swift type or function — up to five, numbered as in the gutter; a click on one goes to it (Settings ▸ Editor ▸ Keep block headers in view)
- Simulator: the toolbar's Device menu changes the device's settings — content size and Increase Contrast with the current value ticked, a tidy 9:41 status bar and Clear, Push Notification… from a .apns file in the tab's checkout, Set Location… and Clear, Privacy… (grant, revoke or reset a service for an app), Shut Down… and Erase All Content and Settings…, both asked, Erase with the device's name typed; what each did, or simctl's refusal, is said in the pane's note line
- Keys: a setting's help that names a key says the one bound now, as ⌘K's rows and the tooltips do — rebound in keybindings.json, it follows; unbound, the command's name alone
- Snippets: a repository's own snippets, kept in its committed `.overterm/snippets.json` and shared by the team, are listed above yours in the Snippets panel, in ⌘K and in Run… on a file, labelled with the repository; Save to This Repository…, Move to This Repository… and Add Snippet… write that file, asked first, keeping the rest of it; a broken file is said with its line and column
- Database: after a statement that changes the schema — yours or an agent's, a CREATE, ALTER, DROP, RENAME or a migration's hundreds — the panel's tables and columns and the console's completion follow without a refresh: only what it touched is read again, once the statements stop, and only what the panel shows; a row written no longer drops the catalog

## 1.6.8 — 2026-11-26

- The database client connects to Apache Kafka: topics and their partitions in the tree, consumer groups with their lag, the newest messages of a topic read without joining a group (nobody's offset moves), a message published; SASL and TLS; a Kafka container on the Docker page opens as one
- The usage gauge in the tab strip (and ⌥⌘U) closes the usage pane when pressed again, as the ± badge does the changes
- Files lists a symbolic link as what it points to — a linked folder opens, a linked file opens in the editor — with its target beside its name, a missing one in orange
- PHP in the editor: coloured — the HTML around it too — and, with Intelephense or Phpactor installed, completion, hover, go to definition and diagnostics
- An API import's notes say each thing once, with how many requests it was said of, and a long list scrolls instead of making the sheet taller than the window
- The database client opens DuckDB files — or a database in memory — with DuckDB's own library in the app: tables in the tree, a LIST or STRUCT in the grid as `duckdb` prints it, CSV and Parquet read by a query, rows edited by their key; an agent's query that reads a file is asked first
- The Docker page lists Apple's container tool's containers, images and volumes — a section of its own, when the tool is installed
- Next and previous tab, ⌘1–9 and Close or Suspend Other Tabs go by the tabs the strip shows; a stashed, collapsed or unfocused island's are left alone, or named and asked about
- No secret reaches an agent or a file of Overterm's: a password field in the browser's snapshot, the API report Ask an Agent sends, a command with a secret in ⌘K's history (Forget, Clear Command History…), a password in the database console's history
- A note's remote image loads only when you press Load (Settings ▸ Notes can load them all)
- Every feature's agent switch is held when settings.json changes outside Settings, as Kubernetes' already were
- The Inbox offers answers only to a real question; Broadcast leaves out production, an agent that asks and a suspended pane, by name; Suspend Tab doesn't stop a terraform write; the console's destroying question names its connection; the JSON settings view never saves a stale draft over the file
- The changes pane stages, unstages and discards one hunk at a time; a card's diff is read when it opens, however many files changed
- An agent's browser keeps to this Mac's own hosts: any other — where it navigates, or where its click, form or script sends the page — is asked once until Overterm quits, naming the tab and the agent, the page stopped before it leaves; Settings ▸ Browser ▸ Agents lists the hosts it uses without asking
- Claude's `/usage` refresh no longer leaves a session in your home folder every ten minutes (`--no-session-persistence`: 818 a month, all in `claude --resume`); Ask Agent's button says what it does — Type It ↩, Return left to you —; the agents' settings say every agent but pi gets their tools, not Claude Code alone
- The Sessions panel lists opencode's sessions beside Claude Code's — read from its own database, never written — and picks one back up with `opencode --session`
- The Inbox reads and answers the pane that asked, not the one with the keyboard, and types nothing once its question has left the screen
- Every pane of a restored tab comes back with its own agent, and each Claude with its own conversation — two in one folder were both the newest
- Sheets that delete leave Return on Cancel: the button that deletes takes a click, and where a name is typed, Return deletes once it matches
- Docker's, Redis', the SQL console's, Files' and Overgit's questions that delete use the same sheet and say what they reach: the engine, the connection, the folder, the repository and branch. Docker's Clean Up leaves Return on Cancel too
- New Task asks what the agent is to do and types it in once the agent is up; a repository's setup copies its untracked files (.env) into the new worktree and types a command before the agent
- Create Pull Request… from the pane, Overgit and ⌘K; Mark Ready, Approve, Request Changes and Merge on a pull request, each asked first
- A failed CI check's log opens in the Pull Request pane, with Re-run Failed Jobs; CI going red on a branch with a tab open marks the tab and puts a "CI failed" card in the Inbox, with Ask an Agent to Fix
- A pull request can be checked out in a new worktree from its pane: on its own branch (fetched from origin if need be), a fork's detached
- A review's lines are picked by their numbers (⇧-click for a run) and copied with ⌘C; notes on them go to the checkout's agent as one message with Send, and a pull request's thread with Address This Thread — typed in, Return left to you
- A pull request's review threads show at their lines in its review; comments on picked lines are kept and posted to GitHub as one review with Comment, Approve or Request Changes, asked first
- An agent's write (Docker, a database, Kubernetes, Terraform's plan) is asked as a card in the Inbox when you're not looking at its window — the tab marked, a notification, Allow and Don't, the name typed on production — and as the sheet only when its window is in front; Overterm no longer jumps to the front, and a question nobody answers fails after ten minutes
- Tab Info lists the tab's agent's last calls on Overterm's tools, secrets masked, kept in memory only; Settings ▸ Agents shows every feature's agent switch in one place
- The editor beside an agent: a file it rewrites reloads at once (with edits of yours, a bar offers Reload or Keep Mine); the file tree tints what git says changed, dots their folders, has Changed Only and follows the file showing (Reveal in Files); Go to File on ⌘P, `name:line` too; ⌘L hands the agent the file, its lines and the problem marked there; Undo, Redo and Cut in the Edit menu
- The keyboard moves between columns with Focus the Sidebar, Terminal, Editor, Right Pane and Inbox (⌃⌥⌘1–5) and Next/Previous Column (F6, ⇧F6); in the sidebar, Files and Overgit are walked with the arrows (or j/k/h/l), ↩ opens and Esc goes back to the terminal
- The chrome's secondary text stays readable on any terminal theme: at least 4.5:1 against the window (3:1 for the faintest)
- The Inbox says how long a question has waited since it was asked, takes ⌫ as the Deny its card shows, and lets a finished or failed entry go with Dismiss (X); ⌘L with nothing selected says so, and Ask Agent's new tab is New Task's agent, not always Claude
- One wording for one thing: Shell in a Tab and Follow Logs in a Tab on every page, Ask an Agent About This Chart…, and asking an agent has one icon; the Agent Inbox is the Inbox — it lists any tab that needs you —, and the overview counts "N waiting" as it does
- Terraform's "in a terminal" sentences come with a button that opens a terminal in the root and types the line — `terraform init`, `-migrate-state`, `workspace new` — Return left to you; Init… is greyed with why where its init would refuse a provider; a card's Validate shows its result on the card and opens no file; a test file's bar runs that file alone, and an HCP Terraform root's card and refusal open its workspace there
- Shortcuts moved: Docker Switcher is ⌃⌘P, as Kubernetes', Activity's and Terraform's are ⌃⌘J, ⌃⌘A and ⌃⌘E; Presentation Mode is ⇧⌃⌘P; ⌥⌘O opens a new opencode tab, and View Latest Changelog has no key
- Terraform: Var Files… on a root's card (and the plan's inputs line) ticks its .tfvars for every plan, several at once, None clearing them
- Overgit: Publish, Push and a tag's push go to the branch's remote (pushRemote, remote.pushDefault, the one there is), asked when there are several; a rebase or soft/mixed reset of commits already on a remote asks first; a stash opens to show its changes, and Stash Staged Changes Only puts aside just the index; Pull Requests shows who is asked to review (yours first), the review verdict and a conflict
- The commit message is one draft a checkout, the same in Overgit and the changes pane (with Amend in both); New Task says under Branch and From what is wrong as you type — a name git refuses, a From that names nothing, a branch that exists — with From's branches in a menu
- Terraform: a plan, apply, drift check or test that ends while you're elsewhere marks the checkout's tab and notifies, in Overterm's words only
- Terraform: the changes pane names the roots the changed files touch, directly or through a module, with Plan; the editor's bar shows the file's root, workspace and class, with Plan
- Notes: a link clicked in Live Preview opens its note in Live Preview; New Note asks the name first; the backlinks, outline and tasks stay on the last note while the editor shows another file; a filter naming no note offers ⌘F's search of what notes say
- A Help menu, with macOS's menu search, Keyboard Shortcuts, the changelog and Overterm on GitHub; View's commands grouped into submenus (Groups, Panes, Columns, Docker, Kubernetes, Activity, Terraform, Notes); after an update, a quiet "What's new in <version>" chip in the strip opens its changelog entry
- Activity: every key does what its menu says in Listening and Left Behind too, and one that can't says why; grouping, tree and sorts are kept across launches; Tab Info frees a port (Free…); Listening's empty sentence follows what was read of other users'

## 1.6.7 — 2026-11-23

- Kubernetes lists sort a little faster: 5,000 rows by CPU in 25 ms, from 28–30
- The Kubernetes rail is drawn again after the page was opened over it; it stayed blank
- The rail's GitOps buttons go one under another when they don't fit, instead of breaking every title

## 1.6.6 — 2026-11-22

- build: the API client, the git panel, the notes, the simulator, the agents' usage, the settings page, the agents' overview, the Activity page and the end-to-end scenarios are modules of their own

## 1.6.5 — 2026-11-22

- activity: an agent's folder already read since its call is not read again
- build: the shipped app no longer carries the end-to-end scenarios and the tests' fake servers (`#if E2E`; `make e2e` builds them in with the E2E trait) — a smaller binary and a shorter release build
- build: the app is built as seven modules — the core, the shell, the database client, Docker, Kubernetes, Terraform and the window — so a release build optimises them side by side and a change rebuilds only what sits above it

## 1.6.4 — 2026-11-22

- make test-changed runs under macOS's bash 3.2 and picks every test a change can reach
- A read from Docker (a file copied out, a list) no longer fails with "ChannelError" on a busy Mac: the request goes out in one write
- make app CONFIG=debug bundles the debug build, for the nightly end-to-end run in CI

## 1.6.3 — 2026-11-22

- build: Overterm opens again on macOS 13–15 — 1.6.2 was killed at launch there, built by Xcode 27 without the Swift library (libswiftCompatibilitySpan) macOS before 26 lacks; the app now carries it, and a bundle without it fails to build

## 1.6.2 — 2026-11-19

- Activity (⌥⌘A, its switcher ⌃⌘A — the listening ports and the busiest processes, `:5000` found with no page showing): every process and every open port on this Mac, by checkout, tab and agent — filtered (`name:node|bun cpu:>50 mem:>1g`), sorted with htop's keys, followed and paused, its columns picked, moved and kept, its order held while you point at it, the selected process's detail beside
- Activity has a button at the foot of the sidebar's rail, beside Settings: it opens the page
- Activity's Listening: who holds each port — a container (by its published address), a port-forward, a database tunnel, a tab, a brew service or AirPlay Receiver — with its URL by the addresses it is bound to; two holders on one port said on both rows (split across IPv4 and IPv6, beside a wildcard, `SO_REUSEPORT`); your connections paired end to end (`c`)
- Activity's Listening: every user's listening ports too — root's, macOS's and other users', read by nettop every 10 s while it shows and believed only when its answer holds your own (else "unknown", never "nothing listens") — launchd's socket jobs named from their plists ("launchd — com.apple.ftp-proxy"), macOS's daemons and tools like ngrok's inspector named, never a kill; agents' `port_holder` answers with them too (Settings ▸ Activity ▸ Every user's listening ports); your unix-socket listeners — who holds a socket file — behind Settings ▸ Activity ▸ Unix-socket listeners
- Activity's Listening: a `kubectl port-forward` or an `ssh -L` typed in a tab says where it goes ("port-forward → svc/web:80", "ssh -L → db:5432 via bastion"), and a server an `ssh -R` reaches says where it is published
- Show in Activity: from Tab Info (its header, a process's or a port's menu), a pane's port pill, the tab's menu, an Agents card and Docker's port-conflict box — the page opens at that tab, process or port; ⌘K's Activity: This Tab; an Agents card also says its agent's CPU and memory, its servers as pills that open
- Activity's row verbs: Terminal in Its Folder (`e`) and Reveal Its Folder (⌥r), Open Files (`lsof`) and Sample in a new tab, the detail's Files (`l`) — what it holds open, files and sockets, read when asked, Copy PID and Copy Command — the command masked as everywhere
- Activity's Free (`f` on a port, or View ▸ Free a Port… — ⌘K's, the port typed): through what holds it — Stop Container, Stop Forward, Disconnect a database's tunnel, a brew or launchd service's own stop typed in a new tab, AirPlay Receiver's switch opened in System Settings, for your own process what its kind asks (⌃C typed into its pane, Stop, Stop Agent, an app's Quit), every other holder of the port named and the supervisor that may start it again, and for another user's port `sudo lsof` typed for you to run — each asked first, then the port watched until it is free, came back or is still held
- Activity's Stop (`k`), Force Quit (`K`) and Send a Signal (`x`), with Stop Its Tree, Group and Parent: each asked, by the process listed and never another that took its pid — a pane's foreground job interrupted with ⌃C typed (a full-screen program reads it as a key), an agent's turn interrupted or the agent stopped in a critical sheet, a terraform write only interrupted, an app asked to quit as its menu does (Force Quit as the Force Quit window does), Force Quit asking "Stop it first?" unless a Stop didn't end it; after a Stop the header says stopped, still running, or came back as pid N
- Activity's Suspend and Resume (`p`): a pane's job with its pane, anything else with its tree — the processes Activity stopped listed in the header with Resume All, and quitting asks to resume them first — after a crash, the next launch offers to; the header also counts every other stopped process of your tabs (`state:stopped`) and your zombies, and near the per-user process limit says "9,100 of 10,666 processes" with Sample and Terminal in Its Folder waiting; Run in Background (`b`) and back; Lower Priority (`n`), asked, since only an administrator raises it again
- Activity's Ask an Agent (`a`, ⌘L on a process): an agent of its tab, or a new one, handed where it runs and why, its usage now, its ports and its children by name, and its command masked as data from that program — never its environment
- Activity's Left Behind: what outlived its tab, its agent or an earlier Overterm, each with its reason — "left by Claude in “web”, which exited at 13:10", a closed tab's, an earlier run's, a test run's — in a section of its own (3) by checkout, a group in Processes and an owner in Listening, with Keep and Stop All Certain in This Checkout… (asked, listing each); when an agent finishes and leaves something running, its tab says so ("Claude finished — left node :3001 running"), in the Inbox too with Show, and its Agents card says "left 2 behind"; at launch, what an earlier Overterm left is listed once, with a Stop All that asks first; nothing there is ever stopped on its own
- Activity's history: a strip of the last 15 minutes' CPU on every row, the selected process's CPU, memory, energy, wake-ups and disk as charts and the Mac's CPU and memory under the meters; Energy, Idle Wake-ups, Disk Read and Write and Preventing Sleep columns; a new process tinted, an ended one shown once more; chips for a process that held a core for 5 minutes, an agent burning one while its tab waits for you, and a server that asked for a port and got the next
- agents: an agent started here (Claude Code, Codex, opencode, Gemini CLI) can ask who holds a port before assuming 3000 (`port_holder`), list their pane's processes and servers (`proc_mine`), the ports and what was left running in their checkout (`port_list`, `proc_left_behind`) and the busiest processes (`proc_list`) — read only, masked, outside their own checkout only names, pids, owners and ports; Settings ▸ Activity ▸ Agents can read processes and ports
- tabs: closing a tab or a pane names what will keep running after it (a nohup'd or disowned job, a daemon it started) and what its shell decides (background jobs), each with a checkbox to stop it too — unticked ones are kept — and under "only when something is running" those count
- sidebar: removing a worktree lists what still runs in it outside every tab — by its folder or a file it holds open — with Stop Them and Remove, Remove Anyway or Cancel; Clean Up Merged keeps such a worktree and says why
- docker: a container that couldn't start names the tab whose server holds its port — any tab, not only one you had looked at since it started; Up on Free Ports also counts a port held on one of this Mac's own addresses (a LAN or VPN one) as taken
- tabs: every visible tab's port pills stay current — a server started in a tab you aren't looking at shows on its pill — and a pill opens where its server listens: 127.0.0.1, [::1] or the one address it is bound to, localhost only where both IPv4 and IPv6 do
- info: Tab Info shows a split tab as a group a pane, what left a pane's terminal under it, and its memory as Activity Monitor's, real memory in the tooltip; its ports say their protocol, IPv4 or IPv6 and This Mac or Network, with Copy URL under ⋯
- tabs: a port pill's Stop… is Free…, decided by what holds the port — a pane's foreground job interrupted with ⌃C, an agent stopped only in a critical sheet, a terraform write only interrupted — containers' and forwards' Stop included, and says when the port is free; its Open follows Settings ▸ Browser, as a link in the terminal does
- database: a tunnel's ssh opens its own connection and no longer rides a ControlMaster from your ssh config — a bastion behind a second factor needs a key or agent the tunnel can use on its own
- tabs: Suspend Tab stops only the tab's own processes — never a tmux server and its sessions, an ssh-agent, an app started with `code .`, a nohup'd job or anything on another terminal that carries its tag — and Resume continues only what it stopped, never a pid another process holds since

## 1.6.1 — 2026-11-16

- api: GraphQL — New GraphQL Request; the server's schema read by introspection (with the request's URL, headers and auth) into a Schema tab to browse and filter; the query completed from it as it is typed — fields, arguments, types
- api: MCP servers — the checkout's .mcp.json, Claude Code's and Codex's servers listed in the API panel (read, never written), and your own added there (secrets in the keychain); one inspected beside the editor: its tools called with JSON arguments started from their schema, its resources read, its prompts got, every message logged — over stdio, Streamable HTTP or SSE
- api: gRPC — Bruno's gRPC requests: New gRPC Request, its methods from the server's reflection or the collection's .proto files (with protoc), messages typed as JSON, metadata and auth; unary, server, client and bidi streams called over HTTP/2 (TLS or plain), every reply and the status shown
- terraform: a root is compared with main alone — not every worktree's branch ("feat/x has no lock file", a dozen branches "sharing its state" are gone); Needs init said only when a required provider really isn't locked (by its source, so better-uptime is better-uptime), naming it and what to do; the branch and version said once above the cards, "no state yet" where a local state isn't there; a monorepo past 2,000 Terraform folders read in a moment, not seconds
- kubernetes: the rail's warnings — the last hour's Warning events of the bound namespace, or unbound of the page's context in the namespace the checkout's files name — with the nodes' readiness; the forwards running shown unbound too; a workload's image tag when no commit is known
- database: new kinds — MongoDB and Amazon DocumentDB (the mongo shell's statements, a connection string pasted, replica sets and mongodb+srv), MariaDB, Elasticsearch and OpenSearch (Kibana Dev Tools' console, indices and their mappings, SQL and ES|QL), DynamoDB (PartiQL; an AWS profile or a key; DynamoDB Local), InfluxDB (1.x InfluxQL, 2.x Flux, 3.x SQL), Neo4j (Cypher), RabbitMQ (its management API: peek, publish, purge), Oracle (SQL and PL/SQL as SQL*Plus splits them) — each with its tree, read-only and what to ask before, agents' tools and Docker containers opened as connections
- database: a connection's Server page — sessions (stopped the engine's way, asked), slow queries, locks and who waits, sizes, the server's numbers — rows edited in the grid (cells, added, deleted, duplicated; held until Save, never lost unasked, the statements shown, one transaction where the engine has them), and its users and roles (grants, create, password, grant/revoke, drop — a password never stored, sent hashed where the engine takes it) — on PostgreSQL, MySQL, MariaDB, SQLite, Oracle, ClickHouse, BigQuery, MongoDB, DocumentDB, Elasticsearch, OpenSearch, DynamoDB, Neo4j, InfluxDB, RabbitMQ and Redis, as far as each has them; agents read it (db_server, db_activity, db_slow_queries, db_locks)
- agents: opencode, pi and Gemini CLI join Claude Code and Codex — New Tab menus, ⌘K, New Task, their own arguments in Settings, resumed at launch, recognised by their processes; Overterm's MCP tools (browser, API, notes, databases, Docker, Kubernetes, Terraform) for Codex, opencode and Gemini too, each for that launch only, nothing written to their configs; Terraform's write guard for opencode and Gemini; a background agent that says nothing when it waits (opencode) still marks its tab and reaches the Inbox, its question read off the screen — Gemini's and Codex's choices answered from there

## 1.6.0 — 2026-11-13

- kubernetes: Kubernetes beside the terminal (⌥⌘J) — your kubeconfig's contexts, production marked in red everywhere and writable like any other context, each change asked — a context's `writable: false` makes it read-only; every kind and custom resource as a live list in the server's own columns, several namespaces at once, k9s's keys and `:` bar, ⌃⌘J for a context, namespace or pod, and an Overview of the cluster as cards
- kubernetes: any object's detail — its overview, dependency tree and health checks, its YAML edited in the editor and diffed with the cluster before Apply, its events, a workload's history with each change diffed, Compare with…; a Secret's values only on Show, masked; Helm releases read from the cluster's records
- kubernetes: in your terminals — a pod's or a workload's logs followed and merged, Terminal in This Context (a tab whose plain `kubectl`, `helm` and `k9s` reach that context, red on production), a pod's shell and attach, files copied in and out, port-forwards opened in the browser column, the Database or the API client
- kubernetes: writes on any context not set read-only, production included — delete, restart, scale, drain, roll back, debug, resize, Helm, Argo CD's and Flux's verbs — each checked with the cluster's access review and confirmed naming the context and the kubectl it equals, the name typed where it destroys; deleting or changing a GitOps object says what goes with it
- kubernetes: metrics — CPU and memory from metrics-server, and per context from Prometheus, on the lists and in a Metrics tab on pods, workloads, HPAs, nodes and namespaces from Live to 7 days: change markers, nodes' heat strips, request and limit shares, GPUs, your own saved queries, rightsizing from a week of usage, a chart expanded beside your terminal
- kubernetes: GitOps (`g`) — Argo CD and Flux on one screen, problems first, grouped by source, owner or destination; each object's detail says why, where from and what is applied
- kubernetes: GitOps where Argo CD runs in another cluster, or none of its Applications is here — its apps read from the marks it leaves on their objects, their health by Argo CD's built-in rules (what may be a problem checked by them first), problems first, saying what can't be known here; never a sync or a write on them
- kubernetes: a marked app's detail (↩) — its objects as Argo CD would draw them, each with its health by Argo CD's rules, its ReplicaSets and pods (a copied mark shown as a child), its hooks apart, its hints, what only the Application knows; each object opens in its own list (↩ on it, Tab into the tree), where a write on one of the app's own says Argo CD may undo it
- kubernetes: on such a cluster the checkout's rail says the marked app its bound workloads belong to and its health (each workload read once by Argo CD's rule — the Argo Rollout's phase for a Deployment it runs), the apps its committed manifests describe (on production after Find What Deploys This), and apart those only probably named after it (the bound namespace's, those elsewhere counted); Open shows the app's detail
- kubernetes: agents read those marked apps too — `k8s_gitops` lists them problems first where no Application here deploys them (`kind: marks`), from the section's last read when there is one — and Ask Why (`a`) on one that isn't Ready, Progressing included, hands an agent its objects' states, conditions and pods (an Argo Rollout's too, and from the checkout's rail on any context), scrubbed
- kubernetes: a copy of Argo CD's mark — on a Deployment's ReplicaSets, on what an operator makes — no longer names an Application as what deploys it, and a malformed one names nobody
- kubernetes: a context whose browser sign-in hasn't answered in a few seconds — the first, or one expired while connected — says to run `kubectl --context … get ns` once in a terminal, instead of waiting for minutes; Try Again then picks the sign-in up
- kubernetes: beside your work — a checkout bound to what it deploys: its workloads and pods, the deployed commit against yours, the Argo CD and Flux objects that deploy it and whether this branch has reached the cluster; its tab marked when a pod crashes or a rollout stalls, and Ask Why hands an agent a scrubbed brief
- kubernetes: agents read the clusters through MCP (`k8s_get`, `k8s_logs`, `k8s_why`, `k8s_metrics`, `k8s_gitops`…), never a Secret's values, every answer scrubbed; they write only on the contexts `kubernetes.agentWrites` names — a remote or production one only where its entry also sets `writable: true` —, each call asked in the window
- docker: the containers list scrolls in half the time; env names with PASS, PWD, PASSPHRASE or PIN as a word (`RABBITMQ_DEFAULT_PASS`, `MYSQL_PWD`) look secret — their values were shown, handed to agents and copied onto a command line
- security: a word with a control character (a container's or chart folder's name, an env value, a dropped path) is written as an escape, never typed raw into a tab
- security: passwords on a command line are masked in more forms — `docker login -p` (podman's, nerdctl's, `helm registry login`'s too), the registry clients' `--creds user:pass`, `sshpass -p`, the LDAP tools' `-w`, `smbclient -U user%pass`, `htpasswd -b`, `//user:pass@server` (`mount -t smbfs`, `mount_smbfs`), `openssl -passin pass:` and `enc -k`; a password with a space in it whole, and one starting with `/` no longer kept as a path
- git: started from a git hook or `git bisect run`, Overterm's git works in the folder it names, never in the GIT_DIR it inherited
- sidebar: the Files tree no longer asks git again and redraws when a folder is rescanned unchanged — behind other windows, a tab in ~ could keep the app busy
- build: Xcode 27 builds the app, and an app built with it takes clicks on macOS 27; double-clicking the strip's empty space zooms the window there again
- window: built with macOS 26's SDK or later, the tab strip no longer sits on a grey glass band across the title bar
- window: a port pill's Kill is now Stop… and asks first; it stops only the process still holding the port, never another that took an ended server's pid
- terminal: in a folder four or more deep, the prompt is no longer taken for a command — a command's rows went to it, so ⇧⌘C copied the wrong output and ⌥⌘↓ missed failures
- tabs: Tab Info's CPU is measured in a split tab, where every pane's processes read 0%, and in a tab that isn't selected, where they kept dropping to 0%
- tabs: Tab Info's tooltip masks the passwords and tokens in a command line
- usage: an isolated run never runs your own claude for its usage
- terraform: Terraform beside the terminal (⌥⌘E) — the checkout's roots in the sidebar with their workspace, backend, version and class, production in red by its names and once seen always; HCL in the editor (colours, terraform-ls, Validate with no credential, Format, F12); a header over any pane where terraform runs
- terraform: a plan in the right slot, read as data — Overterm's own plan, asked first on production and when the code isn't yours; destroys and replaces first and why, drift, moves and imports, never a sensitive value; a held lock named, a stale plan said; Init with what it fetches shown first
- terraform: apply with every guard — only the plan on screen, in the environment and with the terraform that made it, after checking nothing changed; a root's `writable: false` making it plan only; the root's name typed for production, a destroy or a plan that creates everything; it outlives a quit or a crash, and Stop interrupts it gracefully; destroy, targeted and replace plans; Force Unlock… for a stale lock, re-checked and named
- terraform: state and outputs, a sensitive one never shown; outputs into the browser, the API client, a database connection or the Kubernetes page; Check Drift and Accept into State; terraform test in the right slot, its failures at their lines
- terraform: in your worktrees and reviews — a New Task worktree's roots warned (state in another checkout, the workspace not copied) and initialised without a backend so validate works; lock files compared across worktrees; a review tab lists the roots its diff touches with their plans, and Post to Pull Request comments the masked plans
- terraform: agents — apply, destroy and state commands marked on their tab and denied where a root is production; `tf_roots`, `tf_validate`, `tf_plan` (asked, not on production), `tf_state_list`, `tf_outputs`, `tf_test`, never a sensitive value
- security: an agent pane's MCP token opens only that pane's tools; security settings (a context's class or writes, what agents may change) edited in settings.json outside Settings wait for a banner's Keep or Revert
- editor: language servers hear of files changed outside the editor, so gopls and sourcekit-lsp no longer go stale

## 1.5.6 — 2026-11-13

- database: Prometheus, Loki and Tempo — PromQL graphed (and as a table), Targets, Alerts and Rules; LogQL's lines with their levels, filtered and followed Live; TraceQL's traces and a trace's waterfall, opened from a log line's trace id; metrics, labels and tags in the panel, a value a click from its query; a time window per connection; Basic or token auth, a tenant, a path behind a proxy, TLS and SSH tunnels
- database: queries saved by name under their connection (the console's bookmark), a click runs one

## 1.5.5 — 2026-11-13

- database: Redis, as Redis Insight has it — keys as folders (SCAN by pattern and type), each type's value read and edited in the right-hand pane with its TTL, new keys; the server's page (INFO, slow log, clients, Pub/Sub, Profiler); a console with command and key completion; TLS (rediss://), a redis:// URL pasted fills the form, a Redis or Valkey container opens as a connection, agents query it too
- database: a key's or a file's page opens beside a zoomed editor instead of behind it

## 1.5.4 — 2026-11-09

- database: a connection whose password can't be had says why — none saved, or the keychain refused — and saving one no longer fails silently
- notes: notes, files and folders drag in the panel — onto a folder, or beside a note — their links following
- notes: a character typed in Live Preview no longer shows as another for a moment ("." as "e")
- overgit: the branches have a filter, as the commits have a search
- search: ⌘F has tabs — All, Files, Notes, Terminal (⇥ steps through) — so the notes aren't under every file's lines
- palette: ⌘K redone — one size whatever is selected, its tabs under the field with their counts (⇥ steps through), the list in its groups, every item explained beside it
- tabs: a tab is as wide as its name, within the Tab width setting's bounds — a short name no longer sits in a half-empty tab
- api: a request's Bruno docs read rendered (Edit for the Markdown), what has docs is marked in the panel, and a folder's or the collection's open from it

## 1.5.3 — 2026-11-04

- appearance: the terminal's look tuned in Settings — translucency, ligatures, line height, contrast, cursor and selection colours, a background image
- appearance: the interface too — an accent colour, compact or comfortable density, a larger or smaller interface text, the space between the cards and their corners, pane headers only on a split tab, narrow or wide tabs, every tab's close button, tabs without icons
- themes: make your own — duplicate any theme and change its colours, or import one from iTerm2 (.itermcolors) or VS Code (Import…, or drop it on the themes)
- editor: the code can take the terminal theme's colours (Settings ▸ Editor ▸ Colours)
- themes: a theme of a group's own (its menu ▸ Terminal Theme), or by folder (`~/Projects/prod-* = Red Alert`) — a checkout told apart at a glance
- window: Presentation Mode (⌃⌘P) — the terminal alone and larger for a screen share, and back as it was

## 1.5.2 — 2026-11-02

- build: one weekly check for every pinned dependency — the Swift packages too, which Dependabot can't resolve here
- notes: typing at the end of a long note no longer jumps the page, and prose isn't offered the file's words as you type
- tabs: "N need you" goes when the tabs are seen, instead of staying with an empty list behind it
- terminal: a pane's header shows only the ports its own processes listen on — not a neighbouring pane's, nor the checkout's Docker stack
- settings: View the Full Changelog opens over a full-screen window, on the desktop you are on
- settings: About ▸ Acknowledgements lists the software Overterm is built on — Ghostty and what it links, tree-sitter, the Swift packages, the notes' libraries, Excalidraw and its fonts — each with its licence
- build: swift-nio-ssl 2.37.6
- review: side by side, the line between the old and the new drags to resize them (double-click for half and half)
- overgit: Pull and Push at the top; branches merged, rebased, renamed, deleted and pushed, commits cherry-picked, reverted and reset to, tags and stashes made — and a merge or rebase stopped on a conflict continued or aborted
- e2e: a test run's first tab starts in an empty folder of its own, never the home folder of whoever runs it

## 1.5.1 — 2026-11-02

- terminal: Ghostty 1.4.0 underneath (Zig 0.17.0, still Xcode 16.4) — its clipboard API, and a ⌘-clicked path that froze the app
- notes: the reading view's libraries up to date — DOMPurify 3.4 (every note's HTML goes through it), markdown-it 15, KaTeX 0.19, mermaid 12, highlight.js 11.12; Excalidraw's bundle built with esbuild 0.28
- build: weekly checks for what is pinned — an issue when a bundled web library has a newer release, Dependabot PRs for the Swift packages

## 1.5.0 — 2026-11-01

- docker: Docker beside the terminal (⌥⌘P) — the containers your `docker` reaches, grouped by compose project and kept live; logs followed and coloured by level, inspect with secrets masked, CPU, memory, network, processes and changed files; ⇧⌥⌘P finds any container or project
- docker: images, volumes, networks and builds — pulls with progress and Docker Hub search, layers, Check for Updates, Scout's vulnerabilities, buildx history and builds followed step by step; volumes exported, imported and cloned; Clean Up lists what nothing uses before anything goes
- docker: compose — a checkout's project shown before it runs, Up with profiles, Watch, one service rebuilt, restarted or pulled, logs merged by service; a worktree's stack on free ports when another holds them, and a port clash says who holds it; New Task can start the stack
- docker: inside a container — its files browsed, edited and dragged in and out (a volume's too), a database container in the Database panel or its own client in a tab, a debug shell for images without tools, its memory, CPUs and restart policy changed, renamed or saved as an image; `n` runs an image as its `docker run` is written
- docker: beside your work — the rail's shippingbox shows the selected checkout's stack; published ports in pane headers, Tab Info and the API client; a container that crashes, runs out of memory or turns unhealthy marks its tab, and an agent can be asked why
- docker: agents read Docker through MCP with secrets kept out, and every write is asked about first; Docker's MCP Toolkit and Model Runner (models, a chat, the base URL) from the page
- docker: any engine — every `docker` context, `ssh://` through your own ssh; Docker Desktop, OrbStack, Colima and Rancher Desktop started and stopped from the page; Testcontainers' runs kept apart

## 1.4.8 — 2026-11-01

- review: a big review scrolls smoothly — the file list is an AppKit table, the diff draws only what changed
- review: uncommitted changes in a review tab — on main too, where ⇧⌘R said there was nothing to review
- terminal: an oh-my-zsh prompt (user@host:path) is no longer taken for a command — blocks, ⇧⌘C and ⌘L's exit code follow the right command again

## 1.4.7 — 2026-10-31

- notes: drawings — New Drawing opens an Excalidraw canvas, saved as Obsidian Excalidraw's own file; embedded drawings show as pictures, and agents can draw diagrams (notes_draw)
- review: a branch, commits or a pull request in a tab of their own — the files on the left, each diff side by side or unified, viewed marks, j/k n/p v keys (⇧⌘R, Overgit, the changes and pull request panes)

## 1.4.6 — 2026-10-29

- sidebar: the rail's panels in your order, a compact rail, and the panel a new window opens on

## 1.4.5 — 2026-10-27

- tabs: dragging tabs and islands to reorder works by hand — the strip is the title bar now, the dragged tab follows the pointer into and out of islands; in full screen the strip comes down with the traffic lights
- api: an import goes into the collection you picked, My Requests too; the collection menu makes more collections — in the checkout, or your own on this Mac
- api: New Request opens at once and sends before it is saved, as in Postman — ⌘S names it and puts it in the collection; closed unsaved, it is gone
- api: a request in a narrow pane keeps its left edge — Params, the status and Body were cut off

## 1.4.2 — 2026-10-26

- groups: tabs inside an island and the island's chip can be dragged — a press there no longer moves the window
- window: full screen shows the tab strip — no black band over it; the toolbar is put away while full screen lasts
- usage: Opus 4.5–4.8 priced at their own list price — they were counted at Opus 4's, three times over
- usage: 30 days counts all of a big transcript — anything past its last 64 MB was left out; a transcript being written is read only where it grew
- usage: every Claude Code config folder on this Mac counts — sessions run under CLAUDE_CONFIG_DIR (`~/.claude-work`…) were missing, and the limits come from the newest of them

## 1.4.1 — 2026-10-26

- session: both islands come back — restoring one no longer drops the other's tabs
- window: full screen keeps the tab strip — the toolbar it lives in no longer hides
- groups: an island dragged by its chip moves right as well as left, its tabs in their order
- terminal: ⌘V pastes a screenshot into Claude Code and Codex — with only an image on the clipboard, the agent gets the ⌃V it reads images on
- sidebar: Sessions and Snippets can be switched off in Settings ▸ General — the panel, its icon and the palette's snippets with it
- notes: a task being edited shows its `- [ ]` without a box drawn over it, as a list item shows its `-`

## 1.4.0 — 2026-10-25

- database: a database client in the sidebar — PostgreSQL, MySQL, SQLite, Redshift, ClickHouse and BigQuery; any .sql file a console with ⌘↩, completion from your schema, results in a grid to sort, copy and export, history; passwords and keys in your keychain (⌥⌘B)
- database: S3 and Google Cloud Storage in the Database panel — AWS, DigitalOcean Spaces, MinIO, R2 and any S3 endpoint; browse buckets, preview files (CSV as rows, JSON, logs, images, PDFs), upload from Finder, download, delete, share a link
- database: connections through an SSH tunnel — a database behind a bastion, with your ~/.ssh config, keys and agent; the password or passphrase in your keychain
- database: agents can use your databases and buckets — Claude Code reads a schema, runs a query that reads, lists and reads files in S3/GCS over MCP; a write is shown to you first, off unless you allow it
- tabs: Suspend Tab and Suspend Other Tabs in a tab's menu — everything running in it stopped where it is, no CPU, until Resume carries on; the strip counts what is suspended

## 1.3.0 — 2026-10-25

- notes: a notes vault in the sidebar that is your Obsidian vault — Live Preview and a reading view with mermaid and math, backlinks, tags, tasks and a graph, [[ completion, renames that keep links, daily notes and templates, terminal output to a note, and MCP tools for agents to read it (⌥⌘N)
- overgit: Pull Requests shows the repository's list — an error from a tab outside a repository, or a worktree git can't follow, no longer hides it
- overgit: a pull request clicked in Overgit opens in the right-hand pane, any branch's — ↗ still opens GitHub
- groups: Rename Group… and a double-click on an island's chip rename it — the field took no keys before
- overgit: stage and commit from Overgit — a Changes section with each file's box, Stage All, the message, Amend, and Push or Publish Branch
- overgit: search the history — words in the message, a hash, and author:, path:, code:, since:, branch: filters
- overgit: compare two branches, tags or commits in the right-hand pane — the commits on each side and every file's diff since they parted
- browser: the browser and the simulator each have their own switch in Settings ▸ Browser — off, its button leaves the title bar

## 1.2.0 — 2026-10-21

- api: an API client in the sidebar that is Bruno's files — requests, environments, scripts and tests, a runner, imports from OpenAPI, Postman, .http and cURL, My Requests, and MCP tools for agents (⌥⌘R)

## 1.1.0 — 2026-10-21

- sidebar: the panels move to a rail down the left edge, with Settings and Hide Sidebar at its foot
- tabs: a group's island is the height of the tab beside it, and the strip keeps its distance from the traffic lights

## 1.0.0 — 2026-10-21

The first public release: a macOS terminal for working with agents —
libghostty inside a Swift/AppKit app, built for several worktrees at once,
each with an agent in it.

- Tabs that say what is happening in them: working, done, failed, needs you — with notifications, a Dock badge and ⌥⌘↓ to the next one
- Tab groups as islands in the strip: collapse, stash, focus, broadcast
- Agent Inbox (⌘I): every agent waiting on you, answered from one list
- Changes pane with stage, discard and commit, and why each file changed
- Splits with a header per pane (status, ports, island), and Tab Peek
- Command blocks, the ⌘K palette over what this machine has run, live ports, ⌘L to hand a selection to an agent, ⌘F search over scrollback and files
- Usage: what is left of Claude's and Codex's windows, read from their own files
- New Task (worktree + branch + agent), merged-worktree cleanup, pull requests and CI through `gh`, Claude sessions
- Overgit: the git panel in the sidebar, and a commit's detail
- An editor beside the terminal: tree-sitter highlighting, language servers, Markdown preview, file actions
- A browser column per tab, with its own pages and an MCP server agents can drive, and the iOS simulator beside it
- Themes, settings.json and keybindings.json, and session restore
