# Git changes, review, file tree — the Swift scenarios' checks

Issue-tracker #163 (Bahattin). 8 scenarios, 398 checks. How to read and change this file: [README](README.md).

Sorted: kept 332 · kept (window) 0 · unit 58 · unit, to write 0 · dropped 8

## `review` — 97 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `reviewScenario` (E2ERunner+Review) | 3 | unit | side by side: the changed line faces its old self, a removed line faces nothing, an added line nothing on the left: `overterm-git tests/review.rs::rows` (Swift's `SplitDiff`, its answers) |
| `reviewScenario` (E2ERunner+Review) | 1 | unit | a file's diff is its part of the patch: `overterm-git tests/review.rs::patch` (Swift's `ReviewPatch`, its answers) |
| `reviewScenario` (E2ERunner+Review) | 26 | kept | Review Branch's tab with the keyboard, its files, j and n and v, the sides' divider kept, a commit's and a pull request's review, ⇧⌘R on main, ⌘W: `changes::review` (it opens with the keyboard and goes so far; the rest is `overterm-review`'s tests until the scenario asks it) |
| `agentShowChecks` (E2ERunner+AgentShow) | 3 | unit | not in front it is offered, a newer offer takes the older's place, the newer is the review: `overterm-bridge src/tests/asking.rs::an_offer_waits_for_nobody_and_a_newer_one_takes_its_place` |
| `agentShowChecks` (E2ERunner+AgentShow) | 22 | kept | ui_open_file and ui_open_review: paths out of the checkout refused, in front the file opens beside the terminal and the review joins the strip unshown, the card and its tab's mark, Open, the seventh in a minute refused, switched off: `changes::review` |
| `reviewCommentsChecks` (E2ERunner+ReviewComments) | 1 | unit | the pull request's threads are read with it: `overterm-github tests/answers.rs::review_threads` |
| `reviewCommentsChecks` (E2ERunner+ReviewComments) | 9 | kept | a thread under its line, a comment on the picked line kept and posted as one review with its decision: `changes::review` |
| `reviewFileFilterChecks` (E2ERunner+ReviewFilter) | 9 | kept | /'s filter field, a word either case, is:unviewed, cleared, Esc, the list's divider: `changes::review` |
| `reviewNotesChecks` (E2ERunner+ReviewNotes) | 1 | unit | a thread is read from gh's comments: `overterm-github tests/answers.rs::review_threads` |
| `reviewNotesChecks` (E2ERunner+ReviewNotes) | 18 | kept | lines picked by click and ⇧-click, ⌘C, notes kept and sent as a brief to the checkout's agent, typed in waiting for Return, Address This Thread: `changes::review` |
| `reviewRowAccessibilityChecks` (E2ERunner+GitRowsAccessibility) | 3 | kept | a file row says the file, its lines and whether viewed, Mark as Viewed its action: `changes::review` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `reviewScenario`: the checkout's branch has something to review · Review Branch opens a review tab · Review Branch opens a review tab, showing · the terminal tab stays selected under it · the page has the keyboard · it lists the branch's files, with what isn't committed · it opens on the first file, read · its title is the branch · the page fills the window under the strip · j: the next file · side by side: the changed line faces its old self · a removed line faces nothing · an added line has nothing on the left · the file has three changes · n: the first change · n again: the second · the sides resize: their divider drags · and is kept for the next review · v: viewed, and on to the next not viewed · the same review again is the same tab · a terminal tab uncovers it · Settings and a review don't show at once · a commit is a review of its own · titled by its short SHA · a pull request's changes come from gh pr diff · with its title · a file's diff is its part of the patch · on main, ⇧⌘R reviews what isn't committed · ⌘W closes the review showing · closing them all leaves the terminal
- `agentShowChecks`: a tab in the checkout to show from · agents are offered ui_open_file and ui_open_review · a symlink out of the checkout is refused · a path up out of it is refused · in front, the file opens beside the terminal · in the editor, its column open · the keyboard stays where it was · the selected tab stays · nothing waits in the Inbox · a review joins the strip unshown · and reads its files · the keyboard still the terminal's · a ref that names no commit is refused · not in front, it is offered · the card is Overterm's words, naming its asker · its tab is marked · never a sheet · nothing opened yet · a newer offer takes the older's place · the newer offer is the review · it is the review · Open shows it, its tab selected · answered, the mark goes · the seventh in a minute is refused · switched off, a call is refused
- `reviewCommentsChecks`: the pull request's threads are read with it · server.go's diff has the changed line · the thread is drawn under its line · a comment on the picked line is kept for the review · anchored on the new side, line 2 · cancelled, nothing is posted · asked with the comments it posts · posted as one review · its decision, summary and comment, where it was put · posted, the kept comments are GitHub's now
- `reviewFileFilterChecks`: the review page is there · /: the filter field takes the keyboard · a word keeps the paths holding it, either case · the list draws only those · is:unviewed leaves out what was marked viewed · nothing matching says so · cleared, every file is back · Esc or Return gives the keyboard back to the page · the file list widens: its divider drags
- `reviewNotesChecks`: the file's diff is read for picking · the lines to pick are in the diff · a click and a ⇧-click pick the lines between · they are said by the new file's numbers · ⌘C copies the picked lines · Esc unpicks · three notes are kept · adding one lets go of its lines · the brief has each note with its file and lines · Send hands on the brief · and finds no agent in a checkout with none · an agent tab opens in the checkout · Send names the checkout's agent · the review steps aside for the agent's tab · the agent's tab has every note typed in, waiting for Return · and the notes are done with · Address This Thread says where, and that the comments are data · to the checkout's agent · a thread is read from gh's comments
- `reviewRowAccessibilityChecks`: a review's file row says the file, its lines and whether it was viewed · Mark as Viewed is its action · performed, the file is viewed
- `type`: typeable character

</details>

## `reviewPerf` — 5 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `reviewPerfScenario` (E2ERunner+ReviewPerf) | 4 | kept | a big review loads, its list and a long diff scroll and a pick draws within their times, measured in the app: `changes::review_perf` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `reviewPerfScenario`: a big review loads · the file list scrolls in under 16 ms a step at worst (p95) · picking a file draws in under 50 ms (p95) · a long diff scrolls in under 16 ms a step at worst (p95, \(layout.rawValue))
- `type`: typeable character

</details>

## `sidebarPanels` — 98 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `sidebarPanelsScenario` (E2ERunner+SidebarPanels) | 1 | unit | Snippets off: the sidebar on it shows Files: `overterm-layout src/tests/sidebar.rs::a_panel_that_is_no_more_gives_way_to_the_first` |
| `sidebarPanelsScenario` (E2ERunner+SidebarPanels) | 1 | unit | a new window opens on the last one: `overterm-window src/tests/sidebar.rs::it_opens_as_it_was_left` |
| `sidebarPanelsScenario` (E2ERunner+SidebarPanels) | 17 | kept | panels switched off and on with their icons and ⌘K rows, settings.json's order, Move Up and Down, Activity's button, Compact and Regular, the panel Settings names: `changes::sidebar_panels` |
| `commandHistoryPanelChecks` (E2ERunner+CommandHistoryPanel) | 17 | kept | Command History in the Snippets panel: This Checkout, Failed, the filter, a row's Run Again, Insert, Save as Snippet… and Forget: `changes::sidebar_panels` |
| `onboardingSidebarChecks` (E2ERunner+Onboarding) | 18 | kept | the rail's and pane header's tooltips saying the key bound now, the empty states' Open Folder…, no Start card or welcome sheet: `changes::sidebar_panels` |
| `railTogglePanelChecks` (E2ERunner+SidebarPanels) | 5 | unit | the shown panel's icon pressed puts it away to the rail and pressed again brings it back at its width: `overterm-layout src/tests/sidebar.rs::the_icon_of_the_panel_shown_puts_it_away` |
| `railTogglePanelChecks` (E2ERunner+SidebarPanels) | 2 | unit | Overgit reads nothing put away, and reads again: `overterm-window src/tests/sidebar.rs::a_panel_hears_only_while_it_shows` |
| `railTogglePanelChecks` (E2ERunner+SidebarPanels) | 1 | unit | ⌘B hides the rail too: `overterm-layout src/tests/sidebar.rs::hidden_whole_it_comes_back_as_it_was` |
| `railTogglePanelChecks` (E2ERunner+SidebarPanels) | 1 | unit | View ▸ Overgit opens the column and the panel: `overterm-layout src/tests/sidebar.rs::a_panels_key_shows_it_and_puts_it_away_only_from_inside` |
| `railTogglePanelChecks` (E2ERunner+SidebarPanels) | 8 | kept | the icon says hidden, another icon shows its panel, a panel switched off leaves: `changes::sidebar_panels` |
| `sidebarBrowserPanelChecks` (E2ERunner+BrowserPanel) | 1 | unit | Browser off: the sidebar on it shows Files: `overterm-layout src/tests/sidebar.rs::a_panel_that_is_no_more_gives_way_to_the_first` |
| `sidebarBrowserPanelChecks` (E2ERunner+BrowserPanel) | 5 | kept | the globe in the rail, the Browser panel built only when shown, off and on again: `changes::sidebar_panels` |
| `sidebarOrderListChecks` (E2ERunner+SidebarPanels) | 5 | kept | Settings' list of the rail's panels, every row drawn whole and the list as tall as its rows: `changes::sidebar_panels` |
| `snippetsPanelChecks` (E2ERunner+SnippetsPanel) | 1 | unit | a save from the panel keeps the edit it hadn't read: `overterm-snippets src/store.rs::an_outside_edit_is_read_before_a_write` |
| `snippetsPanelChecks` (E2ERunner+SnippetsPanel) | 5 | unit | Delete… asks naming the snippet, the filter by command and by name case ignored, a row moved onto the first: `overterm-snippets tests/answers.rs::the_filter_and_the_drag` |
| `snippetsPanelChecks` (E2ERunner+SnippetsPanel) | 9 | kept | Open Snippets File in the editor, an edit shown in the panel, Cancel and Delete, the keyboard on what is shown, the filter field: `changes::sidebar_panels` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `sidebarPanelsScenario`: both are in the rail · Snippets off: its icon goes · and the sidebar on it shows Files · and ⌘K lists no snippet · Sessions off: its icon goes · on again, both come back · and ⌘K finds the snippet · the rail takes settings.json's order · Move Down puts it after the next icon · and Move Up back · the default order is today's · Activity's button is at the foot of the rail · and it opens the Activity page · Activity off: its button goes · and comes back with it · Compact narrows the rail and the column's minimum with it · Regular gives it back · a new window opens on the last one · …or the one Settings names
- `commandHistoryPanelChecks`: History has a folder to call this checkout · ⌘K lists Command History · and it opens the Snippets panel on History · This Checkout lists only what ran here, newest first · off, it lists the other folders' too · Failed lists only what failed · the panel has its Snippets/History switch · History has its filter field · and its Failed chip · a filter matching none says so · the keyboard stands only on a listed row · a row's menu has Run Again, Insert, Save as Snippet… and Forget · Insert types it without running it · Run Again runs it in the terminal · and the run is counted · Save as Snippet… opens the snippet editor · Forget takes it out of the history
- `onboardingSidebarChecks`: the window's content · the rail's Overgit tooltip says its key · Files, unbound, says its name alone · the gear says Settings' key · rebound, the tooltip follows · and back · overgit.show is a command · the pane header's Split Right says its key · rebound, the pane header follows · splits.right is a command · a tab outside a repository · Overgit outside a repository offers Open Folder… · Sessions with none says how to start one · Kubernetes outside a repository offers Open Folder… · Terraform outside a repository offers Open Folder… · Files in a folder that isn't home has no home strip · no Start card in any scenario but onboarding · nor the welcome sheet
- `railTogglePanelChecks`: the window's sidebar · Overgit on screen reads · the shown panel's icon is pressed · …the panel goes · …the column narrows to the rail, which stays · …Overgit reads nothing · …and its icon says hidden · pressed again · …the panel is back at its width · …and Overgit reads again · put away once more · another icon pressed · …shows that panel at the width · ⌘B hides the rail too · View ▸ Overgit opens the column and the panel at its width · off, the shown panel's icon · …leaves the panel
- `sidebarBrowserPanelChecks`: the browser's globe is in the rail · on Files, the Browser panel builds nothing as tabs come · shown, it builds · Browser off: its icon goes · …and the sidebar on it shows Files · on again, it comes back
- `sidebarOrderListChecks`: the settings view · the rail's list shows a row for every panel · the list is drawn · …none of them cut off by the list · …and the list as tall as its rows
- `snippetsPanelChecks`: ⌘K lists Open Snippets File · and it opens the file in Overterm's editor · an edit to the file shows in the panel · a save from the panel keeps the edit it hadn't read · Delete… asks first · naming the snippet · and nothing is deleted while it asks · Cancel deletes nothing · Delete deletes it · the filter finds a snippet by its command · and by its name, case ignored · the keyboard stands only on what is shown · …and on a shown one · the panel has its filter field · a row moved onto the first is first, in the list and the file
- `type`: typeable character

</details>

## `fileActions` — 41 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `fileActionsScenario` (E2ERunner) | 6 | unit | New File… and New Folder… asked, made and opened, a taken name refused and asked again: `overterm-files src/tests/panel.rs::something_new_is_made_where_it_is_asked_for`, `overterm-files src/tests/disk.rs::another_name_is_nobody_elses` |
| `fileActionsScenario` (E2ERunner) | 2 | unit | Rename… and its tab follows: `overterm-files src/tests/panel.rs::a_file_with_another_name_keeps_its_tab` |
| `fileActionsScenario` (E2ERunner) | 3 | unit | Move to Trash… asks, moves it, its tab gone: `overterm-files src/tests/panel.rs::the_trash_is_asked_about` |
| `destructiveSheetChecks` (E2ERunner+DestructiveSheets) | 8 | kept | the shared destructive sheet: Remove with no key, Return is Cancel's, Escape, a name typed first: `changes::file_actions` |
| `fileTreeTransferChecks` (E2ERunner+FileTreeTransfer) | 14 | kept | a row dropped on a folder moves (⌥ copies), a name there asked with Keep Both, a folder into itself refused, Duplicate as Finder names one; the Rust tree has no drag or Duplicate yet: `changes::file_actions` |
| `trashSheetKeys` (E2ERunner+DestructiveSheets) | 3 | kept | Move to Trash… takes a click, Return is Cancel's, it says where the file is: `changes::file_actions` |
| `destroyingSheetChecks` (E2ERunner+DestructiveSheets) | 4 | kept | the destructive sheet: no key, Return is Cancel's, Escape cancels: `changes::file_actions` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `fileActionsScenario`: New File… asks for a name · …creates it and opens it in the editor · a name that is taken is refused · …and asked again, saying why · New Folder… makes a folder · …there · Rename… asks for the new name · …renames it, and its tab follows · Move to Trash… asks first · …a click moves it · …then it is gone, and so is its tab
- `destructiveSheetChecks`: a Docker delete asks on the shared sheet · its Remove has no key · Return is Cancel's there too · Escape still cancels · and Cancel removes nothing · a name not typed: Return is Cancel's · the name typed: Return deletes · cancelled, nothing deleted
- `fileTreeTransferChecks`: a tab in the checkout · the tree is the checkout's · a row dropped on a folder moves there, and its editor tab follows · with ⌥ it is copied, the original left · a name already there is asked about first · …saying nothing is replaced · …Keep Both moves it beside · …as “a copy.txt”, the one there untouched · a folder into one under it is refused, said · …in words · …put away with OK · …and nothing moved · a row's menu has Duplicate · Duplicate copies it beside, named as Finder names one
- `trashSheetKeys`: Move to Trash… has no key: it takes a click · Return is Cancel's · it says where the file is
- `destroyingSheetChecks`: \(what) asks · …its \(action) has no key, Return is Cancel's · …Escape still cancels · …cancelled
- `type`: typeable character

</details>

## `diff` — 48 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `diffScenario` (E2ERunner) | 17 | kept | the changes pane and its ± badge, View ▸ Changes (⌥⌘D) ticked, every file's diff, Commit All; the Rust app has no changes pane yet: `changes::diff` |
| `checkpointChecks` (E2ERunner+Checkpoints) | 3 | unit | of turn 1 by Claude, kept in the support folder, nothing in the repository's refs: `overterm-checkpoints tests/checkpoints.rs::a_turn_is_kept_beside_the_repository` |
| `checkpointChecks` (E2ERunner+Checkpoints) | 2 | unit | Since Checkpoint lists both, the untracked too, with the turn's diff: `overterm-checkpoints tests/checkpoints.rs::since_a_turn_and_its_diff` |
| `checkpointChecks` (E2ERunner+Checkpoints) | 3 | unit | Restore puts the file back, removes what came after, the checkout kept as it was first: `overterm-checkpoints tests/checkpoints.rs::a_turn_is_undone_and_done_again` |
| `checkpointChecks` (E2ERunner+Checkpoints) | 4 | kept | an agent's turn ending takes one, the pane says which, nothing since: `changes::diff` |
| `hunkStagingChecks` (E2ERunner+Hunks) | 1 | unit | two edits far apart are two hunks: `overterm-git tests/pieces.rs::diff_patch` |
| `hunkStagingChecks` (E2ERunner+Hunks) | 7 | kept | each hunk's Stage, Unstage and Discard against the index, the card's words, a hunk that no longer applies said: `changes::diff` |
| `lineStagingChecks` (E2ERunner+Hunks) | 3 | unit | Stage Lines, Unstage Lines and Discard Lines make the patch of the picked lines: `overterm-git tests/pieces.rs::diff_patch` |
| `lineStagingChecks` (E2ERunner+Hunks) | 7 | kept | lines picked by click and ⇧-click, the index and the file after each: `changes::diff` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `diffScenario`: the model follows the tab into the repo · badge counts, before the first commit · no diff text while the pane is closed · View ▸ Changes exists · View ▸ Changes is ⌥⌘D · View ▸ Changes opens the pane · and is ticked while it shows · every file gets its diff · the diff has the new lines · b.txt listed · staging · Commit All commits everything · the commit is in git · the badge clears · to a plain ±, still there to open the pane · View ▸ Changes again closes it · and it is no longer ticked
- `checkpointChecks`: a tab in the repository · an agent's turn ending takes a checkpoint · of turn 1, by Claude · kept in the run's support folder · nothing written in the repository's refs · Since Checkpoint lists both, the untracked one too · and says which checkpoint · with the turn's diff · Restore puts the file back · and removes what came after · after keeping the checkout as it was first · nothing since then
- `hunkStagingChecks`: two edits far apart are two hunks, each with its buttons · Stage takes that hunk alone · the index has it, not the other · the card says what is staged and what isn't · Unstage takes it back out · Discard takes only that part of the file back · a hunk that no longer applies fails · and the pane shows why, the composer closed
- `lineStagingChecks`: the edits are one hunk, its lines pickable · the hunk's lines · a click and a ⇧-click pick two lines · Stage Lines puts only those two in the index · the index's file has that change alone · the staged part shows · Unstage Lines takes that one line out of the index · the staged added line · Discard Lines takes only those lines back · line five not staged
- `type`: typeable character

</details>

## `branchDiff` — 27 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `branchDiffScenario` (E2ERunner) | 26 | kept | Uncommitted and Branch in the changes pane, the badge's totals, the scope remembered, from where the branch left main, nothing to compare on main: `changes::branch_diff` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `branchDiffScenario`: the model follows the tab into the worktree · Uncommitted: the edit under way · Branch: the committed file too · the badge shows what is uncommitted · the pane opens on Uncommitted · Uncommitted says nothing about the branch · Branch lists both files · and the commit, with its reason · the header says what it compares with · each file's diff is from where the branch left main · the pick is remembered · nothing is uncommitted then · the branch keeps both files and both commits · the badge shows the branch's totals · the header counts both commits · on main there is nothing to compare with · the pane says so and shows Uncommitted · the branch's tab, View ▸ Changes · back on the branch, the badge shows its totals · View ▸ Changes opens on the scope picked last, whatever the badge counts · the badge showing the branch's totals opens Branch · on the changes, not the pull request · listing the branch's files · the badge again closes it · an edit under way: the badge counts it · the badge showing uncommitted totals opens Uncommitted
- `type`: typeable character

</details>

## `why` — 32 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `whyScenario` (E2ERunner) | 1 | unit | a.txt's card: Claude's words at its last edit: `overterm-usage src/edits/tests.rs::why_claude_code_changed_a_file_is_what_it_said_last` |
| `whyScenario` (E2ERunner) | 1 | unit | opened, what Claude said at the edit before: `overterm-usage src/edits/tests.rs::a_checkouts_files_and_the_newest_first` |
| `whyScenario` (E2ERunner) | 1 | unit | an edit that failed changed nothing: `overterm-usage src/edits/tests.rs::an_edit_that_failed_changed_nothing` |
| `whyScenario` (E2ERunner) | 13 | kept | no transcript read while the pane is closed, the cards' words and when, Branch's commits on a card: `changes::why` |
| `codexWhyChecks` (E2ERunner+CodexWhy) | 2 | unit | what Codex said making its edit, in Codex's name: `overterm-usage src/edits/tests.rs::why_codex_changed_a_file` |
| `codexWhyChecks` (E2ERunner+CodexWhy) | 4 | kept | the pane follows the Codex checkout, pi's session isn't read, drawn: `changes::why` |
| `reasonGroupChecks` (E2ERunner+ReasonGroups) | 2 | unit | By Reason's groups, each with its file and lines: `overterm-usage src/reasons/tests.rs::one_reason_is_one_group_and_two_agents_have_two`, `overterm-usage src/reasons/tests.rs::the_lines_of_a_hunk` |
| `reasonGroupChecks` (E2ERunner+ReasonGroups) | 1 | unit | Draft writes the message from the reason Claude gave: `overterm-usage src/reasons/tests.rs::a_commits_first_line_from_what_an_agent_said` |
| `reasonGroupChecks` (E2ERunner+ReasonGroups) | 6 | kept | the card with Commit Alone, a typed message kept, that reason alone committed: `changes::why` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `whyScenario`: the model follows the tab into the worktree · both files are changed · no transcript is read while the pane is closed · View ▸ Changes exists · View ▸ Changes opens the pane · a.txt's card says why: Claude's words at its last edit · in Claude's words, with when · and that there is more · b.txt, which no session edited, has nothing to say · Uncommitted lists no commits · opened, it shows what Claude said at the edit before · an edit that failed changed nothing: its words never show · Branch lists the commit that touched a.txt on its card · with Claude's words still · b.txt no commit touched · a second click shows the newest again
- `codexWhyChecks`: the changes pane follows the tab into the Codex checkout · a.txt's card says what Codex said making its edit · in Codex's name, never Claude's · the tab's agent is pi · b.txt, no read session's, says pi's session isn't read · the pane draws Codex's words and the unread note
- `reasonGroupChecks`: By Reason: a.txt's change under Claude's words, b.txt's apart · each with its file and lines · the pane draws the reason's card with Commit Alone · Draft writes the message from the reason Claude gave · and never replaces a message typed by hand · Commit Alone stages that reason alone · and opens the composer with its message · committed, b.txt is left as it was · only b.txt's group is left
- `type`: typeable character

</details>

## `diffStyle` — 50 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `diffStyleScenario` (E2ERunner) | 20 | kept | the changes pane's diffs highlighted by line with what changed marked, cards folded and opened, Expand All and Collapse All: `changes::diff_style` |
| `greet` (E2ERunner+Appearance) | 17 | kept | the editor's keywords in the terminal's colours, Presentation Mode, a group's and a folder rule's theme: `changes::diff_style` |
| `accessibilityEffectChecks` (E2ERunner+AccessibilitySettings) | 12 | kept | high contrast, reduced motion, status shapes and agents announced, each following macOS when reset: `changes::diff_style` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `diffStyleScenario`: the model follows the tab into the repo · View ▸ Changes exists · View ▸ Changes opens the pane · both files' diffs load · a block comment over two context lines is a comment on each · a keyword on a context line · an edited line: its keyword and number, and the part replaced · the line that replaced it: the part that replaced it · a string on a removed line, nothing of it replaced · its added line marks what was added · an added comment, with no line to pair with · a closing brace is plain · a file the highlighter doesn't know: no colours, what changed marked · two files: their cards start open · eleven files: the cards that come start folded · the open ones stay open: one may be being read · Expand All opens every card · Collapse All folds every card · a card opened with a click stays open through a refresh · a checkout with 12 changed files opens as a list, every card folded
- `greet`: the editor's keywords in the terminal's magenta · and One Dark's again · an editor · presenting starts with something beside the terminal · presenting: the columns shut, no header, a larger font · the menu says so · and back as it was · View ▸ Presentation Mode · a group's theme reaches its panes · and dresses the window while it is in front · a reload keeps it · the window's own again · a tab in a folder a rule names takes its theme · a split's new pane takes it too · and the folder's theme goes with it · a rule gone, so is the theme · all back to the user's Ghostty config
- `accessibilityEffectChecks`: the window's theme · High contrast: the chrome is drawn again · its labels read at 7:1 · its hairlines heavier · Standard: as before · Reduced motion: the app's animations go · Full: they come back · Status shapes always: the dots take shapes · a tab · agents not announced: nothing said · on again: said · reset, each follows macOS again
- `type`: typeable character

</details>
