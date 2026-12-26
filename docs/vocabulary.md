# Vocabulary

The usage language Overterm's pages share: what a key, a word, a
confirmation and a setting mean wherever they appear. A new page or verb
follows it; a place that doesn't is a bug, tracked in the consistency list
(Overcraft-hq/issue-tracker#60). This file is the rules; the code that
brings a page in line is that list's work, not this file's.

Where a rule is checked, `VocabularyTests` (`Tests/OvertermTests`) holds
it as a table: a row says what a key or word means on every page, and
what differs on purpose is an exception listed there and here, with why.
A rule without a test says so.

Source: issue-tracker#59 (CON-N1), from the v1.6.2 product review, 2.2–2.3.

## Keys

> **Decided — D-2 (issue-tracker#44), answer (c).** Only the structural
> keys are aligned on Docker, Kubernetes and Activity (and the Disk page, stage 2): ↩ opens the detail,
> Space shows or hides it, Esc closes it, ⌫ is the page's destructive verb
> (Activity's is `k`'s twin), the raw view is `y` (Docker's `i` still
> works). The names stay (Inspect, YAML), Activity keeps htop's letters,
> and a key that moved keeps its old job for one release, said in
> CHANGELOG. CON-U1 brought the pages there in 1.6.9; the rows below and
> the tests' tables are that answer.

1. **↩, Space, Esc on a list.** ↩ opens the detail, Space shows or hides
   it, Esc closes it — Docker, Kubernetes and Activity alike. On Activity,
   going to a process's tab is `g` (↩ with the detail showing still goes
   there in 1.6.9). The Disk page has no detail: its ↩ opens a folder or
   a group (a checkout opens in Folders), Esc goes up a folder or closes
   the group, and Space is free. *Tested:* `testTheStructuralKeysAreTheSameOnEveryList`.
2. **⌫ is the page's destructive verb**, asked as the verb asks: Docker's
   Remove, Kubernetes' Delete, Activity's Stop (`k`'s), Disk's Move to
   Trash… — on a checkout, Remove Worktree…, the window's own removal.
   Disk has no `k`: it stayed Activity's when Disk became a page. Disk's
   `x` ticks a row for the review (stage 3), and ⌫ with rows ticked
   reviews them on one question; a tick changes nothing by itself.
   Disk's Agents section (`5`, stage 4) has no ⌫ and no `c`: its rows
   say who keeps them and for how long, and only Reveal. What Grew
   (`6`, stage 5) has none either: ↩ shows where a line is read, `<` `>`
   pick the checkpoint, and a change is "+9.1 GB" — two readings of the
   same thing, never a cause. The treemap (stage 6) is `m` — the pair
   letters (`l` `t` `e` `a` `y`) mean other things on the other pages —
   and ← → step between its tiles where the list has no folds.
   *Tested:* same, and `testDisksKeysAreTheSharedOnes`.
3. **`/` the filter, `?` the keys, `:` the command bar, `G` the next
   grouping**, on every list that has them; a list without grouping
   leaves `G` free (Docker); Disk's `G` groups Checkouts (repository,
   class, tab group, flat) and `[` `]` are Activity's ladder (Mac,
   Checkout, Tab). `:` names a section, then a filter
   (`ResourceCommandBar`, CON-G4) — Kubernetes' names a kind, its
   sections' kinds, and a context (k9s's).
   *Tested:* same. Inside the filter, a name means one thing on every
   page: `status:` the lifecycle, `is:` the flags, `name:` the name, `a|b`
   either, `-word` not. *Exceptions kept* when CON-U5 unified the filters
   (no old word was removed): `s:` is Docker's service and Kubernetes'
   status; `is:` is still Docker's status beside the others' flags; and
   on GitOps `status:`, `state:` and `is:` are one word, its states
   (failed, drift, paused…) being both.
   *Tested:* `testNoFilterNameMeansTwoThingsAcrossPages` — a new name
   meaning two things fails, and so does an exception no longer needed.
   The window's keys sheet: DISC-N1 (#57).
4. **Activity's letters are htop's** — `k`, `t`, `l`, `s`, `F`, `Z`, `u`
   and the sort keys `P` `M` `T` `N` `I`. The one documented exception to
   the pages' letters: they are the keys the people on that page already
   know, so Activity is not fitted to Docker's letters; its `?` says so,
   under the keys (`ActivityKey.htopNote`).
   *Tested:* `testActivitysLettersDifferOnlyWhereTheyAreHtops` — Activity
   may differ from Docker and Kubernetes only on htop's letters — and
   `testActivitysKeysSayTheHtopException`, every one of them named in `?`.
5. **The raw view is `y`** on Docker and Kubernetes; Docker's `i` still
   works. Each page keeps its name for it (Inspect, YAML). Docker and
   Kubernetes also share logs `l`, follow logs in a tab `t`, shell `e`,
   debug `E`, ask an agent `a`. *Tested:*
   `testDockerAndKubernetesShareTheirVerbsLetters`.
6. **A key that can't act says why** in the page's status line, in the
   words of the verb's "why it can't" (`ResourceVerb`'s disabled reason) —
   never silence, never a beep alone. Activity's is `keySaid` in its header
   (`ActivityPageModel.refuse`); Docker's the same, beside the section's
   title (`DockerPageModel.keyRefusal`): a stopped container's `e`, `E`,
   `q`, `p`, `,`, a container with no port's `o`, `a` where nothing failed,
   a key with no container picked — said until the next key or another
   selection. *Tested:* `testADockerKeyThatCantActSaysWhy`; Activity's by
   its scenarios (`activity`). Kubernetes says a refused key in its
   command bar's line or its write status, not yet checked as this rule.

## Confirmations and production

7. **A destructive verb's confirmation** goes through one component,
   `WriteConfirmation`: the action button marked destructive and given no
   key, Return cancels; where the name must be typed, Return acts once the
   name matches. Docker's, Redis', the SQL console's DROP and TRUNCATE,
   Files' Move to Trash and Overgit's questions are `WriteConfirmation`s
   now (`destroys: true`) — CON-U2, CON-U3 (#60), P04 (#14), decision D-1
   (#43). *Tested:* `DestructiveSheetTests` (Return is Cancel's, a typed
   name arms it, each ask says what it reaches). The Disk page's Move to
   Trash, its review of ticked folders, a cache's Clean and Delete Permanently… (Build output only, its name always typed, "nothing undoes this") are ones too. A removal that gives space back — Move to Trash,
   Remove Worktree…, Clean Up Merged, Finish Task, Archive Task — says how
   much in Disk's words (docs/design/disk/analysis.md, 6.2): "Frees about
   N", "at least" after a partial read, the build output named ("3.2 GB of
   it build output"); never "free" for the volume's room, which is
   "available". *Tested:* the line's words in `DiskStageOneTests`, not
   yet as this rule across pages.
8. **Production**: a write there is asked and the target's name typed;
   nothing is locked. A thing is production only when a person marked it
   so: no name, host or account does (the owner's decision, 2.0.2); a setting edited outside the page is held until confirmed
   (`SettingsHeldBanner`). The typed name's sheet keeps its button
   greyed until the name matches (`DestructiveKeys`, #323). *Today:* all
   five targets have the class — Kubernetes contexts, Terraform roots,
   database connections (#323), Docker engines (#321) and API
   environments (`APIEnvironmentClass`) — each marked where it is kept:
   `kubernetes.contexts`, `terraform.roots` (or the person's own
   `terraform.productionPattern` and `productionAccounts`), the
   connection's form, `docker.engines`, the environment menu;
   P10 (#20), decision D-3 (#45). *Tested:*
   `testProductionIsOnlyEverMarked` (none of the five is production by
   its name), `DestructiveSheetTests` (a typed name
   arms Return and the button), and each area's own —
   `KubeWritesTests`, `TerraformRootsTests`, `DatabaseProductionTests`,
   `DockerEngineClassTests`, `APIProductionTests`.

## Words

9. **An ellipsis (…)** in a title only, and always, when a question or a
    page comes before the action: Kubernetes' writes ("Delete…", "Scale…")
    and every removal are asked, so they carry one; a copy, Start, Stop and
    Restart are done at once, so they don't; a button's short label
    ("Delete", "Remove") never does, nor a confirmation's own button. A
    Redis row's Delete, which asks, said it without one until CON-N1's
    follow-up (CON-U8, #60). *Tested:* `testAnEllipsisMeansAQuestionComesFirst`
    — Kubernetes' write verbs, a container's verbs, and the titles put
    right staying so. "Ask Why" keeps rule 10's words.
10. **Asking an agent**: "Ask Why" for a failure's summary, "Ask an Agent
    About <This X>…" otherwise (This Process, These Lines, This Output,
    This Chart…); one symbol, `sparkles`. A button's short label is "Ask
    Why" or "Ask an Agent". Handing an agent a job rather than a question
    is said as the job: "Ask an Agent to Fix It" (a CI failure), "Ask
    <agent> to Resolve" (conflicts) — CON-U4 (#60). *Tested:*
    `testAskingAnAgentIsSaidTwoWays` — "Ask an Agent Why…", a bare "Ask an
    Agent…", "Ask an Agent About It…", "Ask Agent…" and the ask symbols
    `questionmark.bubble` and `bubble.left.and.text.bubble.right` fail
    anywhere in the sources.
11. **A command that reaches a real system** is typed into a visible tab
    and the person presses Return. Titles: "Follow Logs in a Tab", "Shell
    in a Tab", "Terminal in This Root"; a button's short label is
    "Follow" or "Shell". A help's longer sentence may say more ("Follow its
    logs in a terminal tab"); a title doesn't. Ellipses stay as rule 9
    has them (CON-U8, #60). The Disk page's "Clean in a New Tab…" types a
    tool's own command (a simulator's `xcrun simctl …` too) and leaves it
    for Return. *Tested:* `testATabsCommandIsTitledOneWay` —
    the old ways of saying it ("Log in a Tab", "Open a Shell on It in a
    Tab"…) fail as titles anywhere in the sources.
12. **What needs you** — the strip's chip, the Inbox, the overview and the
    menu bar item — is said by one summary function, in the same words in
    all four. *Not tested yet.*

## Agent settings

13. **Two settings a feature**: `<feature>.agentAccess` for reads,
    `<feature>.agentWrites` for writes that are asked; every one held when
    settings.json is edited outside. The help says which agents it covers:
    "Agents started from Overterm (Claude Code, Codex, opencode, Gemini
    CLI; pi has no MCP)". Stored keys are never renamed: the browser's and
    the API client's are `agentControl`, and a few narrower switches sit
    beside an access (`browser.agentHosts`, `notes.agentDrawings`,
    `notes.agentFolders`, `terraform.agentWriteGuard`,
    `database.agentWritesOnProduction`, `browser.agentProfile`) — only the page's titles line up: an
    access is "Agents can read …", a write "Agents can ask to change …",
    the browser's and the API client's, which act without a question,
    "Agents can use …" (CON-U10, #60; MCP-U3, #76; decision D-5, #47).
    *Tested:* `testAgentSettingsAreNamedAndHeld`, and the titles by
    `SecurityPatchTests.testAgentSettingsReadAlike`. Disk's agents' tools
    (stage 4's reads and stage 6's `disk_trash`, asked every time) are
    behind `disk.agentAccess`.

## A list page's parts

14. **An empty list** says one true sentence; where the next step is
    clear, it is a button. Docker's and Kubernetes' empty, error and
    loading states are one view, `ResourceStateView`, its actions
    `ResourceStateAction`s, and an error line `ResourceBanner` (Copy beside
    Dismiss or Try Again); Activity's empty sections say theirs in the list
    — CON-G1, CON-N3 (#60). *Not tested as a rule.*
15. **The detail beside a list** is one pane, resized by dragging, its
    width remembered per page: `ResourceDetailPane` on all three pages,
    `ResourceDetailWidth` its one rule, `ResourceDetailWidths` each page's
    dragged width — CON-U6, CON-N3 (#60). *Tested:*
    `ResourceDetailWidthTests`, and `resourceDetailPaneCheck` in the
    `docker`, `kubernetes` and `activity` scenarios.
16. **A sidebar panel** takes the keyboard only on a click or a command;
    ↑ ↓ move, Return opens, a key opens the row's menu; its content
    changing never takes the keyboard. The menu's key is `m` (⇧F10 too) in
    every panel that has keyboard rows — Files, Overgit, Sessions, Snippets,
    Notes, Terraform's roots, Docker's rows and the Database tree — and it
    opens the right click's own menu: each row's is one list
    (`RowMenuEntry`, `SidebarRowMenus`, `NotesRowMenu`, `TerraformRootMenu`,
    `DatabaseRowMenus`; Docker's the page's `ResourceVerb`s) drawn by
    SwiftUI for the click and by AppKit for the key. Docker's rows take the
    page's letters for their verbs (`DockerPanelKey`, DOCK-U4). The Database
    tree's → and ← open and close a connection, schema, table or folder
    (DB-U1); Redis's keys and the observability kinds' names under a
    connection stay the mouse's. Files' Space is Quick Look, as
    Finder's, and ⌥↩ types the path into the terminal, as in ⌘F (Space did
    until 2.0.2). The Notes tree takes Files' keys (Space, ⌥↩, F2, ⌘⌫) and its filter ↑↓, ↩ and Esc (NOTE-U3). The API panel's tree
    has keyboard rows but no `m` yet — its row menu is still drawn only by
    SwiftUI; the Kubernetes panel has no keyboard rows yet (Esc alone) —
    A11Y-U2 (#58), P14 (#24). *Tested:* the `keyboard` scenario (`m` in
    each, content changing), the `notes` scenario (`notesKeyboardChecks`),
    `TerraformPanelKeyTests`, `DockerPanelTests` with the `docker` scenario,
    and `DatabaseUXTests` with the `database` scenario.
