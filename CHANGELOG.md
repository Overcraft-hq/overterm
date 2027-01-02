# Changelog

What changed in each version of Overterm, newest first. `VERSION` is the
version ([SemVer](https://semver.org)): a commit that changes the app bumps it
— major, minor or patch, as CLAUDE.md's Commits section sets out — with
`Scripts/bump-version.sh`, which adds the line here. The commit that brings a
version is tagged `v<version>`.

## 2.0.8 — 2027-01-02

- Terraform: providers of the repository that your own Terraform settings name (`dev_overrides`, a `filesystem_mirror`) are asked about too, and again once they change. For that Overterm reads those folder paths in `~/.terraformrc` and its like, and keeps nothing else of them; `credentials.tfrc.json` is never opened

## 2.0.7 — 2026-12-27

- Agents: with a Terraform root marked production, no Claude Code started there: its command was longer than the 1,024 bytes macOS takes before a shell reads keys, and was dropped whole. The same held for a Kubernetes cluster marked production, an isolated Codex and, by its length, opencode with its default settings. A command is typed once the shell waits for it now; what you type into the new tab before that is cleared. Try Again goes by what is marked production by then
- Agents: an isolated Claude Code is started with the setting that makes it stop when its sandbox can't be had, instead of going on without one
- Terraform: providers that come with the repository (a committed `.terraform`) aren't started by the editor until you press Validate
- Terraform: a root's mark counts however its path or account is written (`./envs/prod`, `envs/dev/../prod`, `1234-5678-9012`), and for a backend changed since init
- Terraform: after a state that couldn't be saved, the instructions work for the http backend and for a local state cut short by a full disk; an apply that only couldn't release its lock is said as applied, with the lock still held; one that exited with 0 but left no summary isn't said to have failed
- Terraform: Plan, Init, Test, Query and State name the providers that came with the repository, which they or what follows them would start, and ask once for each content: files git has under `.terraform` or `terraform.d/plugins`, what a link in there leads to, and Terraform's own settings where `TF_CLI_CONFIG_FILE` names a file of the repository. An agent's `tf_plan`, `tf_drift`, `tf_test`, `tf_validate`, a saved plan and a state's values ask you the same
- Terraform: a running terraform-ls is stopped when such a provider comes or changes, until you say yes at Validate
- Terraform: S3-like stores of your own are told apart by their address (`endpoints = { s3 = … }`): two with one bucket name no longer count as one state, and your pattern for production looks at it. A state an earlier version remembered as production holds for both until the marked root is read again
- Kubernetes: a kubeconfig is read as kubectl reads it: a sign-in program by a relative path, a broken file, secrets over several lines. A terminal or a connection isn't opened where the file with the picked cluster can't be read any more, instead of taking another file's cluster of the same name
- Kubernetes: a GitOps object suspended or changed elsewhere is noticed; "probably deploys (same image)" only where the app deploys; a GitHub workflow is no longer counted as a Helm template
- Charts: lines beside each other (per pod, an autoscaler's) are no longer added up in the tooltip and the summary
- Sessions: a conversation is listed under the folder it began in, also when its last answer is long; opencode 2's are listed
- Tasks: a checkout on a stick, a share or a disk image never counts as deleted, also when another disk of the same name is connected
- Tabs: an answered question no longer takes an unseen failure's mark with it
- New Task: the task is no longer typed into an agent's question whether it trusts the folder, whose answer its Return was; it waits until you have answered
- Settings: Revert on a change made to settings.json from outside takes it out wherever it stands: in a file written on one line, behind another setting or written twice it stayed and took effect. Resetting a setting or a section does too, and comments and settings Overterm doesn't know are kept
- Settings: a mark of production that can't be understood (a pattern that isn't one, an account that isn't twelve digits, a misspelt class) no longer counts as nothing marked: agents are held back as on production until it is mended, over a restart too, and Settings and the Terraform panel say which mark it is. Taking such a mark out of settings.json from outside is asked about
- Snippets: a Makefile or justfile with Windows line endings lists every target and recipe; only the first showed
- Menu bar: the menu's status lines are readable — in the label's colours instead of a disabled item's faint grey — with bars for CPU, memory (coloured by pressure), disk and the agents' quotas, the Inbox's count, and a symbol on each action

## 2.0.6 — 2026-12-27

- Agents: Deny, given in the Inbox, Tab Peek, the overview or a notification, could allow what it refused: the choice was typed as a paste, which Codex's list drops, and the Return after it took the marked Yes. An answer is one key press now, a Return never reaches a question you haven't seen, and a reply in words isn't sent into a dialog that takes keys
- Checkpoints: Restore keeps a file that was ignored when the checkpoint was made, such as `.env`; it was taken for a new one and removed. Old checkpoints free their space, those from before this version too
- Tasks, checkpoints and agent containers of a checkout on a disk that isn't connected are kept; they were forgotten, and the containers removed from Docker
- Files of Overterm's own that can't be read (tasks, presets, MCP servers, Kubernetes bindings, Terraform roots, agent containers…) are set aside and said, never taken for empty and written over
- Terraform: an apply that couldn't save its state said "state saved" after a Stop, and deleted the only copy where Terraform could only print it; it says where the state is and how to push it now, and nothing more is applied while `errored.tfstate` lies in the root. Of one that nobody knows the workspace of, it says what the file says of itself and gives no command
- Terraform: opening a planned change crashed the app when two lines of a long value changed with one unchanged line between them, as a policy's `Action` and `Resource` do
- Terraform: a `-target` plan of an older Terraform, which doesn't say that it is partial, could be applied to production as a whole one
- Agents: Codex starts again in the "asks first" and "auto" permission modes, which its newer versions refused; after a restart no two agents in one folder go on with the same conversation, you pick
- Agents: Gemini isn't started when Overterm can't write down what it is denied; the pane says so and offers to try again. Your own `--settings` for Claude Code is used as it is
- Inbox: a card shows all of the command it offers to allow, empty lines too, and says how many lines don't fit; the Agents overview shows it over its answers, and a notification begins with its first line
- Inbox: passwords and tokens in an agent's question are masked on the cards, in Tab Peek, the overview, the strip and notifications; Deny is only a choice that says "no", and a "no, and don't ask again" is never the Always button
- Tabs: a write that waits for your yes keeps its mark while its agent goes on working
- Usage: money is at today's list prices, GPT-5.6 and Sonnet 5.5 among them (GPT-5.6 was shown at a quarter of its price); a long request costs what its model asks for long ones, and a model without a known price says so
- Usage: a Codex turn isn't counted again when only its limits changed, nor its cache writes twice; a forked session isn't charged with its parent's use; a session whose model was changed is priced turn by turn, in Tab Info too
- Usage: Codex's limits are the newest of all its sessions, one model's own limit is no longer shown as everybody's, and a limit that is nearly used is said once a window
- Budgets: a session that ended before today isn't announced again at each start, and only the tab of the session that spent the money is marked
- Tab Info: a cache that Claude keeps for an hour is priced at its own rate
- Docker: a container made while the list was being read no longer stays missing from it
- Kubernetes: a manifest quoted in Go's form is cut from messages and cells too, and a column that only names or refers to an object is readable again
- Masking: tokens and keys are found as the Rust app finds them — Google's `ya29.` tokens, `?code=` and `&sig=` in an address, camel-case names (`idToken`, `X-Amz-Signature`), a value right after `=`, a PGP key block, a password with a space in an address — and a path or a name made of words (`HorizontalPodAutoscaler/acme-web`) is no longer masked as a key
- Settings: a settings.json with a name broken over two lines inside a value written over several lines could take the app down when a setting was changed
- Search: in a file with Windows line endings, each match of a content search is its own row, not every line folded into the first's text

## 2.0.4 — 2026-12-26

- Editor: Join Lines over an empty line or one of blanks, Return over two selections among the same blanks, and ⌥↑/⌥↓ on a line selected with its ending could garble the text or the selection
- Kubernetes: a custom resource with a column of its own called Namespace opened, and could delete, an object of the same name in the namespace that column names
- Kubernetes: a Flux source's URL typed with a space in front, or shown inside an object, kept its password on screen
- Export: a cell with a Windows line break is quoted in CSV and is one line in TSV — its second line became a row of its own, which a spreadsheet could run as a formula
- Shell and SQL: a file's name, a cell or a table's name with a quote followed by a combining accent wasn't quoted whole in what Overterm types or copies — the rest of it could be read as a command of its own
- Security: an agent's statement counted as a read by one database's rules while another ran a write in it (behind a comment, a quote or a backslash) is asked about now, in every kind of database
- Disk: a folder Git tracks under other capitals (`Dist`, now `dist` on disk) was taken for build output and offered for the Trash
- Credentials in what is shown and in what an agent reads: a password inside JSON that a message quotes, or in a text cut before its end, is masked too; so is what a sign-in plugin printed
- API client: a secret with a quote, an & or a | in it is masked in a run's report and in a server's JSON too; a header's name with a quote in it is read as Bruno writes it
- Kubernetes: the warning on a kubectl's context follows a `kubectx` made while the kubeconfig was being read
- Export: Copy as INSERT quotes a table's or a column's name that isn't a plain word, where a CSV file's header went in as it was
- Terraform: a plan with a part Overterm can't read, or with an action it doesn't know, never reads as one without changes; imports by identity are counted, and what forces a replace is found in a module with `count` too
- Terraform: more of what is secret is masked in a plan and a state — what only the state before it marks, a value inside a JSON text, a Kubernetes Secret in a manifest, and names such as `ssh_private_key`
- Kubernetes: an Argo CD app read from its marks isn't Healthy when nothing could be told of its only workload
- Kubernetes: a Secret that Flux or Argo CD couldn't apply, quoted in their error, is left out wherever that error is shown and in every answer to an agent — conditions, events and lists had it whole
- Terraform and Kubernetes: a command is seen, and its pane marked, behind a wrapper's full path (`/usr/bin/env`, `/usr/bin/time -l`), in `eval`, `chamber exec` and `find -exec`, over several lines that end in a backslash, and after a quoted text that begins with a combining accent
- Terraform: more commands count as writes, for a pane's mark, an agent's ask and the question at closing — Terragrunt's behind its own words and flags (`run state rm`, `--working-dir envs/prod apply`, `exec -- terraform apply`), `env delete`, `init -migrate-state=true`, and one the shell works out (`terraform $ACTION`); `make TOKEN=… apply` no longer shows the token
- Terraform: an agent asking to run several lines, `terraform apply` one of them, is marked as asking for a write
- Terraform: an apply's log hides more of what is secret — a line cut off as terraform was stopped, a value at the end of a long text, and a key that a provisioner prints line by line
- Terraform: a root's backend is found in a file with Windows line ends or a byte order mark, and an override file's is the one that counts — the root looked local, or on another backend; every `required_version` counts, not the last alone
- Terraform: a folder that doesn't validate is never said to be valid because a diagnostic couldn't be read, and a lock's ID is the one Terraform names, whatever its Info says
- Terraform: a password, a token or a key in a module's source isn't shown before an init, in a plan's risks or in a pull request's comment; a release candidate (`1.10.0-rc1`) is no mismatch with `>= 1.10`

## 2.0.3 — 2026-12-26

- Editor: a hover opened with a key, or by Go to the Statement's Error, leaves the keyboard in the text — it took it, and what was typed next went nowhere
- Files and Notes by keyboard: Space is Quick Look, as in Finder, and the arrows go on under it; ⌥↩ types the path into the terminal (Space did); Focus the File Tree in ⌘K and View ▸ Columns
- Terminal: copy mode (⇧⌘X, Edit ▸ Copy Mode) — move over a pane's screen and scrollback with vim's keys or the arrows, select by character, word or line, search, copy with y and leave with Esc, while the output goes on and no key reaches the shell
- Agents: an agent can propose a second one on a new worktree — a card shows its words, New Task opens filled in, and only your Create starts it; off by default (Settings ▸ Agents)
- Browser: in a low window, an open Web Inspector comes back smaller when its page is shown again, where it used to close; an agent whose call waits while its page is locked is told so.

## 2.0.2 — 2026-12-24

- App: about 100 MB smaller installed, and a smaller download — the release leaves out the names of its functions, which running never reads; they are kept beside each release for reading crash reports
- Browser: saves and fills passwords — a bar under the address offers to save a submitted login, the key in the address field fills a site's saved one after Touch ID, each in the keychain per profile; Settings ▸ Browser ▸ Passwords lists, shows, edits and imports them from Chrome's, Brave's, Safari's or 1Password's CSV; never on a page an agent is using, and no agent's tool sees them
- Panes: a quieter header — the program first, its folder dimmed after it, the split, zoom and close buttons only on the focused pane or under the pointer; `appearance.paneHeaders` can be "hover", over the terminal while the pointer is at the pane's top, a warning always kept
- Panes: Rename Pane… — a double-click on its header, or its menu — keeps a name of yours on it across launches, and Split Best Fit splits along the longer side (both in ⌘K and Settings ▸ Shortcuts, no key by default)
- Dock: the icon's menu lists the tabs that need you, most urgent first — one press goes there
- Links: `overterm://` opens a tab, a setting, a checkout folder or a pull request's review — the last two ask first, and no link runs or types anything; File ▸ Copy Link to Tab makes one
- Shortcuts app: New Task (opens the sheet), Open Checkout (asks first) and Go to the Tab That Needs You
- ⌘K: a setting with a few values lists them in place, the one in use marked — a security setting still only opens in Settings
- Tab strip: right-click a button at its end to hide it (pull request, branch note, browser, simulator, changes, usage); the same menu, or Settings ▸ Appearance ▸ Toolbar, brings it back
- Shortcuts: keybindings.json takes two keys one after the other (`"cmd+j t"`) — a small panel lists what may follow, Esc gives it up; none by default, and one that begins with a key already in use is off and said
- Kubernetes: a delete no longer asks for the name typed, on production too — it is still asked, and says what goes with it (helm uninstall and a force delete the same)
- Kubernetes: several rows of any kind are deleted together — ⌘-click or ⇧-click them, then ⌫ — but namespaces, custom resource definitions and Argo CD or Flux objects, one at a time
- Kubernetes: what fails is one press away — the count by a list's title, and an Overview card's, show only those (`is:failing` reads workloads, Jobs and nodes too); an empty list offers Clear Filter and All Namespaces, a failed detail Try Again, and `+` makes a new object from a template
- Simulator: why simctl refused a setting or a launch stays in the note line, where the next change of the simulator's state wiped it
- Kubernetes: a column dragged to another place or width stays there, a kind at a time and across launches (the header's menu puts them back), and the filter's icon lists recent filters and the keys it reads
- Kubernetes: a pod's and a workload's detail says each container's resources, probes, command, environment and mounts, the volumes and where it may be scheduled — a Secret, ConfigMap or claim named there opens, a value that looks secret is masked
- Kubernetes: a detail says what more kinds do — an HPA's metrics against their targets, what a role allows and a binding gives to whom, a StorageClass, admission webhooks — and any other kind's spec and status, a custom resource's too, credentials masked
- Kubernetes: a star beside a kind keeps it in Favourites on top of the sidebar (`kubernetes.favoriteKinds`), Find a kind searches every kind by title, full or short name, and a section unfolded by its chevron stays so
- Kubernetes: a workload's detail closed no longer reads the pinned contexts once more for its version map
- Kubernetes: lists read quieter — numbers against the right edge under their titles, no rules between them, a dot for every status and coloured words only for one that fails or waits — and text, corners and gaps are the same size on every page
- Kubernetes: a list of thousands of pods that keep changing no longer slows the app — 10,000 of them, 150 changing a second, take a quarter of the main thread's time they did
- Logs (a pod's, a container's, a project's, a Kafka topic's): one left open on a busy service no longer slows the app or grows in memory — only what comes is drawn, what is kept is bounded in bytes too — and scrolled up, the line being read stays put while older ones go
- Docker, Activity and Disk: the same quieter lists — roomier rows, numbers against the right edge under their titles, a dash where there is none, a container's status in colour only when it failed or waits — under a page title of one size
- Charts (Kubernetes' and Activity's): a larger name and value, thicker lines, only the first line filled
- Disk: right-click a Tools row or several — Clean Selected asks once for them all (the commands typed into one tab, left for Return; the folders to the Trash; Docker's left to its page, said), with Reveal in Finder, Copy Command and Measure Selected Again; `c` and ⌫ do the same on a selection
- Settings: the search keeps up with typing — the page follows after a short pause, and works out its matches once a query instead of on every redraw
- Settings: the rail's panel list (General ▸ Sidebar) no longer takes the page's scrolling under the pointer or cuts off its last row; a row's right-click menu and ⌥⌘↑/↓ move it too
- Terminal: a failed command's red frame is no longer drawn over a program still running — an agent retitling itself opens no new command, and a cleared scrollback leaves no frame on the text printed after it
- Terminal: a new pane no longer takes a closed one's command for its own (a saved layout could keep it), and a closed pane's record is let go
- Notes: diagrams in the reading view are drawn by mermaid 13, in the colours they had — labels as SVG text, and no copy of DOMPurify of its own left behind
- Dependencies: DOMPurify 3.5.2 (the notes' HTML sanitiser), markdown-it 15.2, its footnotes 4.1, highlight.js 11.13, SwiftNIO 2.106.1, NIO SSL 2.39.1, MySQLNIO 1.10 and swift-log 1.18
- Search (⌘F): Open Results in a Tab and the file keys stay on one line beside the scopes — shortened, then the hint dropped, when the overlay is narrow
- Notes: a clicked row no longer keeps a blue ring once you've moved on — the ring is the keyboard's, shown only after ↑↓, and a click below the rows lets go
- Database: a PostgreSQL or MySQL connection marked read-only isn't opened when the server refuses to make it so — it opened able to write, unsaid — and an agent access this version doesn't know is closed, not the default
- Docker: a container's detail is no longer cut off at both edges in a narrow right pane
- Database: one saved connection this version can't read — a kind a newer Overterm added — no longer hides every other, and the next save no longer loses them: it stays in the file as it is, and the panel says so
- Production is only what you mark: no name, host, account or workspace makes a cluster, Docker engine, Terraform root, database or API environment production any more, for you or for agents, and what was guessed before is forgotten. Mark one in Context Settings… (Kubernetes), Root Settings… (Terraform), the connection's form (Production), the environment menu (API) or `docker.engines`; `terraform.productionPattern` marks roots by a pattern of your own
- Database: what couldn't be read says why, in the server's words, with Retry — a schema, its tables or columns, a bucket's folder, Redis's keys — where it said "No tables" or "Empty"; saved queries, the history and checkouts' bindings are never lost to a file that couldn't be read
- Database: every kind of connection can be marked production in its form — S3 and GCS, Prometheus, Loki and Tempo too; a marked bucket store asks for its name before an upload, and a row's label follows the mark at once
- Usage: in a narrow pane, "Where it went" goes above the Worktree / Session / Model picker instead of breaking into a letter-wide column
- Editor: a Word, Excel or PowerPoint file (.docx, .doc, .xlsx, .xls, .pptx, .ppt), a Pages, Numbers or Keynote one and OpenDocument's open as Quick Look draws them — every sheet, scrollable, selectable, read only — with Open in its app and Reveal in Finder beside it, where they said "Binary file."
- Editor: a 3D file opens as the part — STL, 3MF (Bambu Studio's, OrcaSlicer's and PrusaSlicer's projects too), STEP, IGES, BREP, OBJ, PLY, glTF/GLB and USD/USDZ: drag to orbit, two fingers or ⇧-drag to pan, pinch to zoom, F to fit, 0–3 for the standard views, edges, wireframe, orthographic, its parts to hide and show, its size in the file's units; a file written again by a script or an agent is followed under the same camera; a bucket's 3D file shows the same
- Charts: a short chart (Activity's CPU and memory meters) shows fewer y labels instead of drawing them over each other
- Browser: a page tab's ✕ shows the pointing hand under the pointer
- Tabs: a tab whose agent waits shows what it asks in place of its title, in orange, until answered — in the strip, the Tabs panel and Tab Peek; never in Presentation Mode (Settings ▸ Appearance ▸ Tabs turns it off)
- Tabs: a program that says how far along it is (OSC 9;4) fills its tab's bar that far, where the bar only swept
- Tabs: Mute Tab — no notification, sound or Dock count from it, its marks and the chip's count stay, kept across launches — and Mark as Unread, which puts the mark back until the next visit; both in the tab's menu, the File menu and ⌘K
- Tabs: Back (⌃⌘[) returns to the tab and pane you were in before a jump, Forward (⌃⌘]) goes on again — across windows, closed tabs skipped
- Notifications: a sound of its own for a tab that waits, one that finished and one that failed — macOS's alert sounds, or none (Settings ▸ Notifications); the switch for all sounds stays over them
- Tabs: the icon is the program's — an editor, Node, Python, Go, a database, tests and more, each with its own tint —, two tiles for a split running different ones; the same in the strip, the Tabs panel and Tab Peek
- Tabs: resting on a tab shows a card — each pane's program or agent, folder, branch and how long it has worked, waited or run, the question, ports and pull request — in place of the plain tooltip
- Browser: the panel puts the tab's servers first, named by what runs them (`vite :5173`) without the agents' own listeners; empty sections are left out, Recently Closed folds, Pinned addresses are Saved, and a Private Page is marked with a mask
- Browser: the dev bar says its requests in words ("127 requests, 3 failed"), the Storage tab is titled from the start, and Agent shows only on pages agents can reach
- Browser: the toolbar is one row — ← → and the address with ↻ inside it, then ✦ (ask an agent about the page, an element, its errors) and ⋯ (Develop, site data, Open in Your Browser); which tools also show as buttons, and in what order, is Settings ▸ Browser ▸ Toolbar's; the full size has no × of its own
- Browser: while an agent uses a page a band says who and what it did last, with Take Over (its next calls held until Give Back) and Stop (⌘. in the browser); the page's edge is tinted and its tab shows ✦ — the band's place and the tint are settings
- Browser: the pages sit in the toolbar's row beside the address, folded into one `N ▾` menu when the browser is narrow; a new page offers this checkout's servers, saved addresses and recently closed pages; the dev bar is a status line shown only with news, each part opening its drawer tab; `:5173` typed in the address or ⌘K opens that server, and the search engine is a setting
- Browser: a page opens full size, as the strip's Browser tab, wherever nothing says where — the panel, ⌘K, a terminal's link, the new page, the title bar's globe — or beside the terminal with Settings ▸ Browser ▸ "The browser opens"; a page row's menu opens either size and ⌥-click the other, the panel's ⋯ opens the browser in either, and with the full size in the strip a page goes there, never popping the column too
- Browser: profiles, as Chrome's — Settings ▸ Browser ▸ Profiles adds, renames, recolours and deletes them (asked, its data removed); each keeps its own cookies, sign-ins, storage, history, saved and recently closed addresses, Default keeping what was there; with two or more the panel's menu picks where new pages open and whose are listed, each page's tab shows its colour, a row opens in another profile, Clear All offers every profile's, and `browser.agentProfile` can keep agents' pages in one of their own
- Browser: pages say they are this Mac's Safari, built as Safari builds its user agent, so sites that refuse a web view inside an app (Google's sign-in) see the browser they know; WebKit's own or a text of yours is Settings ▸ Browser's
- Browser: Overterm can be the default browser — Settings ▸ Browser ▸ Make Overterm the Default Browser (macOS asks); a link from Mail, Slack or any app then opens full size in the window in front, locked so no agent sees it, in the profile new pages open in
- Browser: with the full size the selected chip, Safari's keys act on it wherever the keyboard is in the window — ⌘T, ⌘W (the last page closes the chip), ⇧⌘T, ⌘L, ⌘R, ⇧⌘R, ⌘[ ⌘], ⌘1–9, ⌘P, ⌘D saves the address, ⌘F, zoom — each rebindable in Keyboard Shortcuts; a terminal tab keeps its own meaning for them
- Browser: Shields block ads and trackers by default — EasyList and EasyPrivacy, bundled as WebKit content rules and compiled once — never on local servers, a tab's servers or the agents' hosts; a site's menu turns them off for it (`browser.shields`, `browser.shieldsOff`). WebKit's blockers aren't uBlock Origin: some ads get through
- Browser: Settings ▸ Browser opens with two set-ups — Use as My Main Browser and Dev Side Browser — each writing ordinary settings at once (size, links, Shields, suspending, the status line, the user agent) and saying which one the settings match, or Custom
- Browser: history — every page visited is kept per profile (never a Private Page or one an agent drove; 90 days, `browser.historyDays`), ranked by how often and how lately; the address field suggests as you type — open pages, this checkout's servers, Saved, history, then a search, each with its icon — completes an address inline (Tab accepts, ⌫ declines, ⇧⌫ forgets a suggestion), ⌘Y shows History in the Browser panel by day, searchable, with Clear History by range, and ⌘K finds visited pages too
- Browser: one browser in two sizes — ⇧⌘B beside the terminal, ⌥⌘L full size (was the Browser Page), ⤢ switches, the same pages and web views; each page's tab says whether this tab's agents can see it (✦) or no agent can (🔒), a click switches it, and what a new page starts as is a setting (held when edited outside); a session's Browser Page pages come back locked; ⌃⌘L focuses the address from anywhere
- Browser: the address field's suggestions are drawn in the theme's own colours, light or dark, whatever macOS's appearance — they were pale text on a light grey box in a dark theme — and the completion's selection in the field reads too
- Browser: ⋯ ▸ Browser Opens — in the panel and in the browser itself — ticks Full Size or Beside the Terminal: where pages open from then on, and the browser showing moves there; Beside used to leave the next page opening full size. ⤢ still switches only the browser in front
- Browser: compact tabs, as Safari's — the pages fill the toolbar's row and the one showing is the address, its site's domain until clicked or ⌘L; the others narrow to their icons, then fold into `N ▾`; the address with the pages beside it stays in Settings ▸ Browser ▸ Layout
- Browser: vertical tabs — with Settings ▸ Browser ▸ "Where full size lists its pages" on Tabs in the sidebar (the main-browser set-up's) or Both, the rail's Browser panel lists the full size's pages first, in the row's order, with favicon, ✦/🔒 and profile colour, pinned first; × on hover, drag to reorder, middle-click closes, the right click is the page-tab menu with the other size and profiles, and ↑↓ ↩ ⌫ work from the keyboard; sidebar-only, the row shows just the address (folded into `N ▾` while the panel is on something else)
- Browser: the icon at the start of the address field — in compact tabs, the mark beside the domain — opens the site's menu — whether the connection is secure and whom the certificate names, Camera, Microphone, Screen Sharing, Notifications and (on macOS 27) Location as Ask, Allow or Block for the site, Shields, the site's zoom, Clear Site Data and Site Settings…; a page's own question is kept per site and profile, Settings ▸ Browser ▸ Site Permissions lists and edits them, and a page an agent is using is refused any of them, the band saying so
- Browser: an extension whose background page never answers no longer holds up the others, or the browser
- Browser: a closed page's memory is given back at once — the page showing when it closed stayed until Overterm quit, and kept extensions turned off and on again from answering
- Browser: web notifications — a site allowed to send them posts macOS notifications while one of its pages is open (no Web Push); asked once per site
- Browser: Settings ▸ Browser ▸ Import brings history and bookmarks from Chrome, Brave, Arc, Edge or Safari into the profile picked — only on the press, after the question names the folder it reads; the browser's database is copied, read and the copy deleted, never cookies or passwords; Safari's needs Full Disk Access (it says how) or Safari's own export file
- Menu bar: the item opens a menu — what needs you, this Mac's CPU, memory and disk, the agents' work and quota with its age, the clipboard history's state — and Settings ▸ General ▸ Menu Bar shows it always or never, and CPU, memory, disk, the quota gauge or agents working beside its icon (all off by default)
- Terminal: `exit` closes a pane that came back with its text, as it does any other, where it said "Press any key to close the terminal"
- Tabs: a closed tab's programs go on for 30 seconds — ⇧⌘T, or the strip's "1 closed · 0:24", brings back the same tab, still running; End Now in the question ends it at once, and Settings ▸ General sets the time (0: as before)
- Quit: while an agent is in the middle of a turn, the question offers Quit When Agents Finish — a chip in the strip says whom it waits for, with Quit Now and Cancel, and quits once they are done; an agent that asks you something holds it
- Updates: a newer Overterm installed while this one runs (`brew upgrade`) is noticed — "2.0.3 is installed · Relaunch" in the strip, now or when the agents finish
- Window: the right card (the changes, the pull request, a Docker container, any of its panes) resizes again by dragging its edge — the press went to a shut column's divider, which moved nothing
- Window: the right pane has a × at the end of its tabs — it gives the slot back to what it took it from, and a Docker container's or project's detail closes with its tab
- Docker: a container's detail tabs keep their whole words in a narrow card and scroll sideways, where they were cut to "Ove… Lo… Fil…"
- Sidebar: pressing the shown panel's icon in the rail hides the panel and leaves the rail, as VS Code's activity bar does — pressed again, or another icon, the panel is back at its width; the panel's own key does the same while the keyboard is in it (Settings ▸ General ▸ Sidebar, on by default)
- Kubernetes: an unbound checkout's rail says where the page points — kubeconfig's current context, production said — and whose warnings it shows, and offers that context and the files' one namespace as a one-press binding beside Choose Another…, saying why when there's no plain answer
- Settings: a search applies without a stutter — its list makes only the rows on screen, the section stays under it, and a letter typed or the field cleared takes a few hundredths of a second where "a" took more than one
- Disk: pnpm's store is two rows — the store your pnpm uses, which `pnpm store prune` cleans, and the older pnpm versions' stores that prune never reaches (`v3, v10`…), offered to the Trash — and a store's size says how much of it cleaning frees, leaving out files a project's node_modules links to
- Database: the panel lists the databases running in Docker by itself — this checkout's first, each with its state — ↩ opens the connection filled in, Connect Without Saving uses it for this run only, its password kept nowhere, until Save…; `database.discover` turns it off
- Database: a saved connection remembers the container or pod it came from — it opens where that database is now, on a new port or a new pod, never another project's on the old port, says why when it can't, and is under This Checkout without Bind; `d` in Kubernetes works on Deployments, StatefulSets and Services too
- Docker: Open in Database… says why it can't — stopped, a port not published or another one listening, the engine not answering — where it was pressed (the rail and the right pane too), with Start, the database's own client or the `ports:` line to copy beside it
- Docker: Open in Database… knows more containers — Prometheus, Loki, Tempo, MinIO, Dragonfly, KeyDB, Citus, ParadeDB, a database your compose file builds, one under a path like `platform-tools/` — reads Bitnami PostgreSQL's names, says when a password is in a secret file, and pressed again goes to the connection already saved
- Database: a table's rows are filtered and sorted on the server from its result — a WHERE bar (`/`), a click on a header, Filter by This Value on a cell, each written into the console's statement — columns hide, and Space shows a row as a record
- Database: JSON copied or exported from a result with two columns of one name — a join's two `id`s — keeps both, the second as `id_2`; it crashed the app
- Editor: a hover shows its message whole — it was cut to a corner of its first line
- Database: a statement that fails is marked in the console where the server says it did, a key or Go to Error away; F12 or ⌘-click on a table's name or alias opens its structure, and ⌘K has Go to Table… and New Console on each connection
- Database: a column with a short name keeps it in a narrow panel — `id` had given all its room to `INTEGER · PK`

## 2.0.1 — 2026-12-24

- A mermaid diagram in a note's reading view goes through the app's own DOMPurify too, not only the one mermaid bundles
- An agent's `db_schema` waits for a schema's columns already being read, where it answered every table without its columns
- A theme change no longer moves the text in the editor, far down a long file on a screen that isn't Retina

## 2.0.0 — 2026-12-09

Overterm 2.0 brings a Disk page, agents that can run in a sandbox or a Linux container, a browser with Safari's developer tools, a pull request inbox and stacked branches, Obsidian bases and canvases, a mock server for API collections, several windows, and a first launch that walks you in. It needs macOS 15.4 or later (it was 13).

### Disk

<img alt="The Disk page: every checkout ranked by what removing it would free" src="https://raw.githubusercontent.com/Overcraft-hq/overterm/main/docs/assets/screenshot-disk.png" width="800">

- A Disk page (⌥⌘V, View ▸ Disk): Checkouts ranks every checkout the windows know by what removing it would free — build output, dependencies, when it was last used, whether a tab is open (`is:idle` for none in 30 days) — with Remove Worktree… beside each; Tools lists the caches (Docker's, npm, pnpm, Yarn, uv, pip, Go, Homebrew, Cargo, Gradle, Xcode, simulators, Hugging Face, Terraform's plugin cache…) with exactly what cleans each; Folders ranks a folder's contents by size, with a treemap of a checkout (`m`); Volume says where the rest of the disk went; it reads nothing while hidden
- What Grew (`6`) says what grew since an earlier checkpoint — "+9.1 GB of build output since yesterday" — by checkout, tool and agent; checkpoints and the last launch's readings are kept as sizes only, for 90 and 30 days
- Build output and dependencies go to the Trash only when a rule recognises the folder, git ignores it and nothing runs in it — one folder or several reviewed together, a name typed for big or risky ones; Delete Permanently… for build output alone, its name typed; a cache's own command is typed into a tab for you to run, never run for you
- A command that fails for want of space marks its tab "disk full — 180 MB available" and offers Show in Disk; one notification when a volume your checkouts are on goes under Settings ▸ Disk's line
- Tab Info shows what a checkout holds by class and what removing it would free; removing a worktree, Clean Up Merged and Finish Task say what they give back
- New Task can clone the repository's dependencies (node_modules, .venv, Pods…) into the new worktree on APFS, taking no space until they change
- Agents can ask how much room is left and what in their own checkout takes it, and ask to move their checkout's build output to the Trash — asked every time

<img alt="A checkout's treemap over Folders, each tile coloured by class" src="https://raw.githubusercontent.com/Overcraft-hq/overterm/main/docs/assets/screenshot-disk-treemap.png" width="800">

### Agents

- Isolation in New Task: Claude Code or Codex in its own sandbox — writing only in its worktree, never reading ~/.ssh, ~/.aws, ~/.kube or other credentials, nor the repository's other worktrees — or in a Linux container (Docker Desktop, Linux projects) with its own sign-in on a volume, the task's ports published, and a network that is open, internet only or allowed hosts only; the pane's header says which
- Policy profiles keep agents from force-pushing, merging pull requests, `docker prune`, mass process kills (`pkill`, `killall`) and kubectl or helm writes on production — an agent that can't be held to one says so on its pane; Settings ▸ Agents picks each agent's permission mode and shows, agent by agent, what each launch gets
- Claude Code started from Overterm reports its turns and the tool it asks to run through its own hooks, added for that launch only: the tab's mark and the Inbox's card name the tool and its command, masked
- A prompt queue for an agent tab: prompts sent when its turn ends and it asks nothing, reordered, paused, or scheduled for a time; Ask Agent's Send waits for the turn too
- Tasks are records of their own: New Task keeps its text, branch, worktree, agent, conversation and pull request, and `t` on the Agents overview shows a board of them; Archive Task keeps the branch and record, Restore brings the worktree back; Finish Task… winds one down step by step
- Try with several agents: one task to two or three agents in sibling worktrees, compared side by side — state, time, changes and cost — with Keep This One
- New Task presets, a repository's run and archive commands, a block of ports per checkout, and saved layouts that open an island's tabs and panes in any checkout
- Changes are checkpointed when an agent's turn ends: the changes pane lists what changed since any checkpoint, and Restore… puts it back after asking
- Agents can set a status line, ask you a question with choices, hand work back as an Inbox card (a Terraform plan, a port to free), open a file or a review beside your terminal, and read their task's branch, pull request, review threads and a failed check's log
- An `overterm` command in every pane gives scripts and agents started by hand the pane's tools, under the same settings and questions
- Answer a waiting agent from its notification, reply in words from its Inbox card, and see how long each tab has waited — on the chip, the Inbox and the Agents overview, longest first; a quiet moon marks an agent that has shown nothing for ten minutes
- The browser's and simulator's acting tools ask first — Allow, Allow for This Session, Always Allow or Deny; agents get the simulator's screen and taps; a running agent is told when a setting changes its tools
- Tokens printed in a terminal (OpenAI, Anthropic, GitHub, AWS, Slack, GitLab, JWTs, private keys) are masked wherever the pane's text leaves it, and every text handed to an agent goes out through one masking gate; Ask Agent's sheet shows what is sent and how much it masked
- Usage says where the spend went — by worktree, session, model and day — with a budget a day and a task, and warnings near a limit (off by default); Sessions lists Codex's conversations with their transcripts; the Mac stays awake while an agent's turn runs
- Ask Another Agent to Review… hands a tab's branch and what its agent was asked to another agent; the commit composer drafts a message from why the changes were made, on this Mac

### Docker

- Containers can have names — `https://web.shop.localhost:8443` for a compose service — served by a proxy of Overterm's on loopback, with a certificate authority of its own you trust only when you press Trust…, or plain HTTP (Settings ▸ Docker ▸ Domains, off by default)
- An engine can be production or read-only: writes there ask for its name typed, or are refused with why, and agents' writes are off unless its entry allows them
- A container's shell in its own detail's Terminal tab; Run in It for one command; Stats drawn over 15 minutes; Inspect searched and folded; health checks, events and restarts listed; Kill for one that won't stop
- A compose project's Graph tab, a stack drawn across every worktree, a service whose image is older than its code said, volume snapshots, a failed build's Ask Why, and a Dockerfile bar to build and check it
- Images, Volumes and Networks are sortable tables like Containers, the page opens where you left it, and the panel works from the keyboard

### Kubernetes

- Follow a rollout, or a branch's commit until Flux or Argo CD applies it, and the tab is marked when it settles; a namespace's History as one feed of rollouts, restarts, OOMKills, syncs and warnings
- Fix in Checkout… hands a health finding on an object the checkout's manifests name to its agent, so the fix is a diff, never a write to the cluster; Sizing's suggestion goes to the checkout, as YAML, or into Resize in Place
- Compare Namespace with…, All Pinned (one kind across the pinned contexts), which version runs in each pinned context, My Access…, and the NetworkPolicies that let a pod be reached
- A CronJob's Runs, a Helm release's revisions compared, History for Argo Rollouts and any kind by its writers, Overviews for NetworkPolicies, quotas, LimitRanges and PDBs, a pod's files through `kubectl exec`
- Argo CD's Hard Refresh, Terminate Operation, auto-sync and Roll Back; Flux's Force Upgrade; several pods or workloads deleted or restarted at once
- Older log lines from Loki and a trace in Tempo; Space's quick look; port-forwards kept for the next launch and a checkout's set started from the rail; contexts pinned, grouped, hidden and named from the page

### Terraform

- Two plans of a root compared; a risky row says what uses the resource; a changed line in the changes pane shows the plan rows it leads to; a rename offers its `moved` block; `terraform query` results written as import blocks
- Lint runs tflint, trivy and checkov beside the plan; Upgrade Providers… writes the lock file, asked; the editor bar's Docs shows a resource's arguments from its provider's schema
- A page of every open checkout's roots; the session's Runs; a run's whole log; an apply's result posted to its pull request; a Terminal in each Terragrunt unit; an OpenTofu root told, with Overterm's plan and init off there
- Agents check drift with `tf_drift` and compare plans with `tf_plan_diff`, behind the same guards as `tf_plan`

### Activity

- Per-process history: what ended in the last 15 minutes and how, memory beside CPU on every strip, and Notify When It Ends or Tell Me When :N Is Free
- Saved filters (Dev Servers, Strays, Under Rosetta…), Ask an Agent About This List…, several rows stopped or suspended at once, the network and disks in the meters, and a list that reads half as much on a crowded Mac
- Closing a window or quitting lists what will keep running, by tab, to stop or keep; agents may ask to stop a process they started (off by default)

### Browser and simulator

- The Browser Page (⌥⌘L): the window's own browser over the body, its pages kept across tabs and relaunches and out of agents' reach; Private Pages in memory only; pages moved between a tab and the page, kept while switching tabs, renamed, pinned and suspended
- Safari's developer tools: the Web Inspector docked in the column, View ▸ Develop with user agents, page source and timeline recording, Device Mode at a phone's, tablet's or laptop's size, light or dark, and Open in Safari
- Network and Storage tabs beside the console, an Agent tab listing what agents did on the page, a console error opening the checkout's file at its line, and Pick an Element to ask an agent about it
- Pages work as in a browser: dialogs, file choosers, passwords, client certificates, downloads, camera and microphone, a store per checkout, and web extensions (Settings ▸ Browser ▸ Extensions)
- A camera in the browser's and the simulator's toolbars takes a screenshot with secrets boxed out; the simulator's Device menu changes its settings, sends push notifications and sets a location

### API client

<img alt="A collection's mock server answering a request with its saved example" src="https://raw.githubusercontent.com/Overcraft-hq/overterm/main/docs/assets/screenshot-mock.png" width="800">

- Start Mock Server serves a collection on 127.0.0.1 from its saved examples (and an OpenAPI document's), with Use Mock pointing `{{baseUrl}}` at it for the session and Save as Example
- WebSocket requests; gRPC streams kept open; server-sent events as they come; AWS Sig v4 signing; the MCP inspector answering sampling, elicitation and roots, and signing in to OAuth-protected servers
- Production environments ask before writes and are closed to agents; a request's last 20 responses compared; baselines; Repeat… with p50 and p95; Update from OpenAPI; environments as tables with secrets in the keychain

### Database

- Kafka: topics created and changed, a topic followed live, consumer groups' offsets reset, Schema Registry values, client certificates, OAUTHBEARER and Kerberos; Kafka Connect and ksqlDB are connection kinds of their own
- A connection can be production, its writes asked with its name typed; an UPDATE or DELETE says how many rows it changes first; Explain as a tree; Stop on the server; open transactions shown
- Foreign keys followed between rows, schemas compared, migrations listed, CSV imported, results charted, the Server page's numbers over time, and the tree following a schema change by itself

### Notes

<img alt="An Obsidian base drawn as a table of the vault's notes" src="https://raw.githubusercontent.com/Overcraft-hq/overterm/main/docs/assets/screenshot-bases.png" width="800">

- Obsidian bases (.base) and canvases (.canvas) open drawn, read only; `dataview` blocks list notes by their properties; PDFs, audio and video show in the reading view
- A branch's note is its task's context — offered to New Task's agent, its open tasks on the worktree's row — and a checkout's `docs/` opens as a second vault
- Quick Note, writing aids (`/` commands, lists carried on, runnable shell blocks), heading folds, link previews on hover, and links to a checkout's `file.swift:42`
- Draw a compose stack, a Terraform plan or a Kubernetes tree as an Excalidraw drawing; save an agent's session or a review as a note; agents may ask to add a new note (off by default)

### Git and GitHub

<img alt="The pull request inbox: review requests and your own pull requests across repositories" src="https://raw.githubusercontent.com/Overcraft-hq/overterm/main/docs/assets/screenshot-pull-requests.png" width="800">

- A pull request inbox across every repository (⌃⌥⌘I): what awaits your review, yours with where they stand, and what mentions you — one gh call, read only while shown
- Stacked branches in Overgit: each stack drawn as a chain with its pull requests, review and CI; Restack, Push Stack and a retarget after a lower one merges, each asked
- Conflicts resolved in three panes or a hunk at a time; single lines staged; the file against HEAD inline; a line's blame
- Overgit edits earlier commits, offers Undo with a Reflog, says each worktree's state and which branches would conflict before a merge; Fetch, Pull, Push and Commit from the menu without opening it; a failed push says what to do next

<img alt="Overgit's Branches: a stack of three branches with their pull requests, one needing a restack" src="https://raw.githubusercontent.com/Overcraft-hq/overterm/main/docs/assets/screenshot-stacks.png" width="800">

### Editor, files and search

- Code folding, sticky block headers, images, PDFs and CSV previewed, every open file's problems in one list, parameter hints, recent files in Go to File, Save All, and files restored with the session
- ⌘F searches every tab's panes, keeps its file results open in a tab across worktrees, and has case, word and regular expression switches
- Run… on a file offers the checkout's make targets, scripts and file snippets; a repository can share its snippets in `.overterm/snippets.json`; a History list of this folder's commands

### Terminal, tabs and windows

- Several windows (⌘N), tabs and islands moved between them still running; Reopen Closed Tab with its text; a pane's text kept across a crash
- Every command a pane ran listed (⇧⌘H), a failed command's Ask Why, a right-click menu, Mirror Keys, a lock against typing by accident, Secure Keyboard Entry, swapped and rotated panes
- A vertical tab list, an optional clipboard history (Settings ▸ Clipboard, off by default), Ghostty's ssh features, and a background tab's clipboard request waiting for you instead of being refused unseen

### Getting started, keys and accessibility

- A new install opens with a welcome sheet, a Getting Started card, four one-time tips and a Setup page that says what Overterm found; panels whose tool isn't installed start hidden
- ⌘K finds every menu command, setting, theme and the selected row's verbs; every menu item can take a shortcut; tooltips and help say the key bound now; Help ▸ Keys Here
- One filter language and one set of structural keys across Docker, Kubernetes and Activity; their detail pane resized by its edge; Copy Rows and Export List as CSV everywhere
- VoiceOver reads terminal panes, the tab strip, list rows and status dots; Settings ▸ Accessibility for motion, contrast and status shapes; Reduce Motion and Reduce Transparency honoured

### Fixes

- Numbers in the app's words are no longer grouped by the system's language (a port 8080, not 8.080)
- A column opened again while it was still closing stays open; Presentation Mode keeps the editor shut when it was opening
- The simulator's picked device no longer jumps back to the first every three seconds
- A link clicked in the terminal no longer replaces the page you are on in the browser
- What you type in Settings' JSON view right after picking a section is kept
- Kubernetes' GitOps section no longer says it has read every app while the last list is still coming, and an agent's log grep no longer matches the timestamp
- An emulated container's box offers its arm64 rebuild again
- Activity gives an ended process only its own command's exit code — never a process the shell ran for its prompt
- DOMPurify is 3.5.1 in the drawings' build (GHSA-hrxw-jjj6-2g2j, GHSA-qm7q-q8h9-jg8q; neither reachable in Overterm)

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
