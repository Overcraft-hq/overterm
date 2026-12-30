# Overgit, pull requests, conflicts — the Swift scenarios' checks

Issue-tracker #190 (Bahattin). 9 scenarios, 436 checks. How to read and change this file: [README](README.md).

Sorted: kept 331 · kept (window) 0 · unit 100 · unit, to write 0 · dropped 5

## `pullRequest` — 67 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `pullRequestScenario` (E2ERunner) | 4 | unit | the worktree's pull request with CI, merged counted as merged, the verdict and conflict with the list, review requests first then yours: `overterm-github tests/answers.rs::pull_request_list` |
| `pullRequestScenario` (E2ERunner) | 1 | unit | its review thread: `overterm-github tests/answers.rs::review_threads` |
| `pullRequestScenario` (E2ERunner) | 13 | kept | gh's login read once, the pane opening and loading it, a comment and a reply posted and shown, Overgit's pick, outside a repository: `overgit::pull_request` |
| `gitAgentReadChecks` (E2ERunner+GitMCP) | 4 | unit | git_task_status with CI, reviews and the thread, pr_threads quoted as data, ci_failed_log without the token: `overterm-github tests/speech.rs::agent_text` |
| `gitAgentReadChecks` (E2ERunner+GitMCP) | 5 | kept | the tools offered, a pane no window has gets nothing, switched off they go and a call is refused: `overgit::pull_request` |
| `pullRequestLoopChecks` (E2ERunner+PullRequestLoop) | 1 | unit | a failed check is a GitHub Actions job, its run and job read: `overterm-github tests/answers.rs::actions_job` |
| `pullRequestLoopChecks` (E2ERunner+PullRequestLoop) | 2 | unit | its log without timestamps or escapes, never the token: `overterm-github tests/answers.rs::ci_log` |
| `pullRequestLoopChecks` (E2ERunner+PullRequestLoop) | 2 | unit | the description's blocks, never the markup or the template's comment: `overterm-github tests/write.rs::markdown_blocks` |
| `pullRequestLoopChecks` (E2ERunner+PullRequestLoop) | 4 | unit | Approve's body, Request Changes with nothing said refused, Merge only at the head shown, Re-run Failed Jobs: `overterm-github tests/write.rs::pull_request_write` |
| `pullRequestLoopChecks` (E2ERunner+PullRequestLoop) | 3 | unit | green no mark, the same red no news, a new run keeps the card: `overterm-github tests/answers.rs::ci_change` |
| `pullRequestLoopChecks` (E2ERunner+PullRequestLoop) | 24 | kept | the failing check and its log in the pane, links by Settings ▸ Browser, Mark Ready asked, a declined write sends nothing, the tab's mark and the Inbox's card, Ask an Agent to Fix It, Create Pull Request's sheet, a pull request's worktree and New Task from it: `overgit::pull_request` |
| `gitWorktreesChecks` (E2ERunner+AgentCoordination) | 3 | kept | git_worktrees, the pane's marked, files' names only with the setting: `overgit::pull_request` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `pullRequestScenario`: the worktree's pull request, with CI · a merged pull request counts as merged · the review verdict and a conflict come with the list · gh's login is read once · Pull Requests puts the one asking for your review first, then yours · the pane opens on it · and loads it · its conversation · its review thread · a comment is posted with gh pr comment · and shows after · a reply goes to the thread's root · and joins the thread · a branch without one says so · a pull request picked in Overgit opens in the pane · and lets go, back to the branch's own · outside a repository, no pull request error · and the repository's list is back
- `gitAgentReadChecks`: the feature's tab · agents are offered git's and GitHub's three reads · git_task_status: the pane's branch and its pull request, with CI and reviews · and the review thread · pr_threads: the conversation and threads, quoted as data · ci_failed_log: the failed step's tail, never the token it printed · a pane no window has gets nothing · switched off, the tools go · and a call is refused
- `pullRequestLoopChecks`: its failing check · a failed check is a GitHub Actions job, its run and job read · its log loads in the pane · without timestamps or escapes · and never the token it printed · the description's blocks, drawn · never the markup or the template's comment · its page goes where Settings ▸ Browser says, not straight to the system's · and for any other page, by the same rule · the window · Mark Ready is asked, then sent · Approve sends its body · Request Changes with nothing said is refused before asking · Merge only at the head shown · Re-run Failed Jobs · a write declined sends nothing · green: no mark · red on the way in: the tab is marked, with its check named · the Inbox has its card · the same red again is no news · Ask an Agent to Fix It offers the brief: the check, its workflow file, its log, no token · a new run going keeps the card, said · green again: the card and the mark go · and the Inbox has none · Create Pull Request reads its facts · the base picker lists origin's branches, the default first · the sheet shows, its base a picker · the sheet's facts: its commit, the base, published first · the branch is published first · then the pull request opened, draft, from its commit · a pull request whose branch is a worktree's opens there, nothing asked · a branch only on origin: asked, then a worktree on it, tracking origin, its tab · a fork's, declined: nothing made · the list says #7 is this repository's · New Task from This Pull Request goes to its worktree's tab · #7 in the list
- `gitWorktreesChecks`: git_worktrees lists the repository's worktrees, the pane's marked · without the setting, no file's name · with it, the changed files' names
- `type`: typeable character

</details>

## `pullRequestInbox` — 25 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `pullRequestInboxScenario` (E2ERunner+PullRequestInbox) | 3 | unit | the one GraphQL call, one gh call for every row, asking review requests, yours, mentions and assignments: `overterm-github tests/inbox.rs::scope` |
| `pullRequestInboxScenario` (E2ERunner+PullRequestInbox) | 3 | unit | review first then yours, a request that mentions too is one row with both reasons, yours say where they stand: `overterm-github tests/inbox.rs::answer` |
| `pullRequestInboxScenario` (E2ERunner+PullRequestInbox) | 3 | unit | unread at first, last looked kept by id and updatedAt only, changed since is unread again: `overterm-github tests/inbox.rs::seen` |
| `pullRequestInboxScenario` (E2ERunner+PullRequestInbox) | 16 | kept | never shown it asks nothing, over the body, hidden it reads nothing, a row opens in this window's pane, GitHub for a repository open nowhere, Mark All Read: `overgit::pull_request_inbox` |

<details><summary>The checks</summary>

- `pullRequestInboxScenario`: never shown, the inbox asks nothing · the inbox shows over the body · its rows come from the one GraphQL call · one gh call for every row · the call asks review requests, yours, mentions and assignments · review first, then yours · a review request mentioned too is one row with both reasons · yours say where they stand · every row unread at first · drawn: a row a pull request · hidden, it isn't visible · hidden, it reads nothing · shown again within a minute, the answer stands · the open checkout is acme/shop's · a row of an open repository opens in the pane · opening leaves the page · the pull request opens in this window's Pull Request pane · and its unread mark clears · last looked is kept by id and updatedAt only · changed since you looked, it is unread again · a repository open nowhere offers GitHub · and opens it there · with no checkout, Check Out in a New Worktree is greyed · Mark All Read clears every mark · closed, it isn't visible

</details>

## `overgit` — 45 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `overgitScenario` (E2ERunner) | 4 | unit | the whole branch newest first, the merge's two parents, HEAD and the tag on their commits: `overterm-git tests/answers.rs::commit_log` |
| `overgitScenario` (E2ERunner) | 1 | unit | the graph gives the branch a lane of its own: `overterm-git tests/answers.rs::graph_lanes` |
| `overgitScenario` (E2ERunner) | 24 | kept | nothing read off screen, View ▸ Overgit, sections read when opened and remembered, the branch filter, a commit picked into the right-hand pane with its message and diff, outside a repository: `overgit::overgit` |
| `gitRowsAccessibilityChecks` (E2ERunner+GitRowsAccessibility) | 2 | unit | a changed file's row and a stash's say what they are: `overterm-github tests/speech.rs::rows` |
| `gitRowsAccessibilityChecks` (E2ERunner+GitRowsAccessibility) | 1 | unit | a branch folder says what it holds and whether it is open: `overterm-github tests/speech.rs::branch_tree` |
| `gitRowsAccessibilityChecks` (E2ERunner+GitRowsAccessibility) | 4 | kept | the sidebar, the verbs as named actions, Stage by VoiceOver's action and the row then staged: `overgit::overgit` |
| `olderCommitsChecks` (E2ERunner+OvergitOlder) | 8 | kept | Older commits… under the setting's count, ↩ reads the next page, the graph over all of it, kept through a refresh: `overgit::overgit` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `overgitScenario`: a panel that is not on screen reads no git · View ▸ Overgit exists · View ▸ Overgit opens the sidebar on the git panel · and the menu item is ticked while it is · it reads the repository · the history is the whole branch, newest first · the merge keeps both parents · HEAD rides the newest commit · the tag rides the oldest · the graph gives the branch a lane of its own · the branches are listed · the branch filter keeps the names holding its words · the worktrees are the panel's now · a shut section is empty · opening one reads it · the stash says what it is · the tag is there · so is the remote · and the choice is remembered · the browser is open to begin with · picking a commit marks it · and puts the right-hand pane on it · the browser steps aside rather than being squeezed · the commit's own message arrives · with what the merge brought in · and that file's diff, read from the commit · picking another reads that one · outside a repository the panel says so · and the commit goes with the checkout it was in
- `gitRowsAccessibilityChecks`: the sidebar is there · a changed file is one element: its name, what happened, its lines, and the box's state · its verbs are named actions, Stage first · Stage as VoiceOver's action stages it · and the row says it is staged now · a branch folder says what it holds and whether it is open · a stash says what it is, with Pop, Apply and Drop as actions
- `olderCommitsChecks`: the list stops at the setting's count, with Older commits… under it · the row is drawn, a button that says what it reads · ↩ on it reads the next page · the rest of the history follows, the graph over all of it · its oldest commit is the first one · nothing older: the row goes · the keyboard went on to the first commit it brought · a refresh keeps the page read
- `type`: typeable character

</details>

## `overgitGit` — 158 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `overgitGitScenario` (E2ERunner+OvergitGit) | 4 | unit | a reset or rebase of pushed commits asks, naming them; one of the checkout's own commits asks nothing: `overterm-git tests/overgit.rs::rewrite` |
| `overgitGitScenario` (E2ERunner+OvergitGit) | 2 | unit | two remotes: Publish asks which; remote.pushDefault decides: `overterm-git tests/push.rs::push_remote` |
| `overgitGitScenario` (E2ERunner+OvergitGit) | 41 | kept | fetch, pull, commit, push, branches, merge and its abort, tags, stashes, cherry-pick, revert, soft reset, Publish's tracking, run against a real repository: `overgit::overgit_git` |
| `blameAndHistoryChecks` (E2ERunner+OvergitGit) | 1 | unit | the caret line's blame in the status bar: `overterm-editor src/tests/blamed.rs::whose_line_it_is`, `overterm-git tests/overgit.rs::line_blame` |
| `blameAndHistoryChecks` (E2ERunner+OvergitGit) | 1 | unit | an uncommitted line says so: `overterm-git tests/overgit.rs::line_blame` |
| `blameAndHistoryChecks` (E2ERunner+OvergitGit) | 4 | kept | the editor, the blame's commit in the right-hand pane, File History searching Overgit by path and finding it: `overgit::overgit_git` |
| `destroyingSheetChecks` (E2ERunner+DestructiveSheets) | 4 | kept | the destructive sheet: no key on its button, Return is Cancel's, Escape cancels: `overgit::overgit_git` |
| `historyEditChecks` (E2ERunner+OvergitGit) | 4 | unit | a drop of the checkout's own asks counting, its plan, rewording the pushed root says how many a remote has, its plan: `overterm-git tests/history.rs::history_edit` |
| `historyEditChecks` (E2ERunner+OvergitGit) | 14 | kept | the commit's menu, Reword, Squash, Fix Up and Drop run on a real branch, a conflicting drop stops and Abort puts it back: `overgit::overgit_git` |
| `undoChecks` (E2ERunner+OvergitGit) | 2 | unit | an undo after the branch moved again is refused; the Reflog read: `overterm-git tests/history.rs::undo` |
| `undoChecks` (E2ERunner+OvergitGit) | 13 | kept | Undo after a reset, a branch deleted and a stash dropped, Reset Here… from the reflog: `overgit::overgit_git` |
| `worktreeStatusChecks` (E2ERunner+WorktreeStatus) | 3 | unit | its state read: ahead of its base, uncommitted, as many as git counts, ↑N +2 −1 and its age: `overterm-git tests/pieces.rs::worktree_status` |
| `worktreeStatusChecks` (E2ERunner+WorktreeStatus) | 6 | kept | the linked worktree listed and its row drawn, Update from Base asked and cancelled, Push, Review: `overgit::overgit_git` |
| `branchNoteChecks` (E2ERunner+BranchNotes) | 2 | unit | the vault's index knows the branch's note with its open tasks, the checkout named by its repository: `overterm-notes tests/made.rs::a_branch_has_a_note`, `overterm-notes tests/made.rs::a_branchs_open_tasks_are_known` |
| `branchNoteChecks` (E2ERunner+BranchNotes) | 12 | kept | the worktree's row and the strip mark the note, Open Branch Note, New Task's Brief, the agent reads its branch's note, the Pull Request pane's tasks: `overgit::overgit_git` |
| `finishTaskChecks` (E2ERunner+FinishTask) | 3 | unit | the steps in order, review to do, its tab to close: `overterm-tasks tests/finish.rs::a_task_is_wound_down_in_order`, `overterm-tasks tests/answers.rs::steps` |
| `finishTaskChecks` (E2ERunner+FinishTask) | 11 | kept | Finish Task… offered only in a worktree, in the right slot, the removal offered once its tab closes, asked, the branch kept: `overgit::overgit_git` |
| `worktreeConflictChecks` (E2ERunner+WorktreeStatus) | 3 | unit | two worktrees' branches that would conflict name each other, a clean one isn't marked, the base first: `overterm-git tests/conflicts.rs::worktree_conflicts` |
| `worktreeConflictChecks` (E2ERunner+WorktreeStatus) | 2 | kept | no checkout touched, drawn on the worktree's row: `overgit::overgit_git` |
| `agentFolderChecks` (E2ERunner+BranchNotes) | 1 | unit | a note outside the open folders reads as missing: `overterm-notes tests/vault.rs::a_scope_is_kept_to_as_written` |
| `agentFolderChecks` (E2ERunner+BranchNotes) | 6 | kept | an update keeps the whole vault, a fresh install only Branches, the agent's branch note and search through the bridge: `overgit::overgit_git` |
| `branchTemplateChecks` (E2ERunner+BranchNotes) | 2 | unit | a new branch note from the template the setting names, else Overterm's own: `overterm-notes tests/made.rs::a_branch_has_a_note` |
| `quickNoteBranchChecks` (E2ERunner+QuickNote) | 2 | unit | a line under the time, today's line naming the checkout: `overterm-notes tests/made.rs::a_quick_line_goes_under_its_time_and_checkout` |
| `quickNoteBranchChecks` (E2ERunner+QuickNote) | 1 | unit | Quick Note's Branch Note goes to the tab's branch note: `overterm-notes-view src/tests/keeping.rs::a_quick_line_goes_into_the_branchs_note` |
| `sessionNoteChecks` (E2ERunner+BranchNotes) | 13 | kept | Save Session to Note from an agent's tab: the note under Sessions/<repo>, linked from the branch note open or closed, never written over: `overgit::overgit_git` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `overgitGitScenario`: the overview knows the upstream · fetch: one behind · pull brings it · a commit: one ahead · push sends it · New Branch makes and checks it out · it is the checkout's branch · Publish pushes it, tracking · the branch is listed · Rename · Merge brings the branch in · a conflicting merge stops · Abort undoes it · and the file is main's again · clash is listed · an unmerged branch is deleted when confirmed · it is gone · a tag · a tag's row: its commit in the right-hand pane · a branch's row: compared with \(current) · pushed · deleted here · Stash puts changes aside, untracked too · as one stash, named · a stash opens in the right-hand pane · with the files it holds · …and the stash is still there · Pop brings them back · Stash Staged Only stashes · the staged file is put aside · as a stash of its own · and it comes back · the commit to pick · Cherry-pick brings one commit · the picked commit · Revert undoes it, as a commit · one back · a reset taking pushed commits off asks, naming them · so does a rebase that would make them again · a reset of this checkout's own commits asks nothing · nor a rebase onto an ancestor · Soft reset moves the branch back · keeping what it undid staged · two remotes and nothing said: Publish asks which · the one picked gets it, tracked · remote.pushDefault decides without asking · nothing left running
- `blameAndHistoryChecks`: the editor · the caret line's blame in the status bar · pressed: its commit in the right-hand pane · File History: Overgit searched by its path · finding that commit · an uncommitted line says so
- `destroyingSheetChecks`: \(what) asks · …its \(action) has no key, Return is Cancel's · …Escape still cancels · …cancelled
- `historyEditChecks`: the branch's commits · a branch commit's menu edits history · a drop of this checkout's own asks, counting · a drop's plan · rewording the pushed root says how many a remote has · the root's plan · Reword… changes only that message · Gamma · Squash into Parent makes one, both messages · Delta · Fix Up into moves its change into that commit · the newest · Drop takes it off the branch · the change in the files is back · Epsilon · a drop that conflicts stops, with the strip · Abort puts the branch back · as it was
- `undoChecks`: a reset leaves an Undo · with nothing in its way in the overview · Undo puts the branch back · an undo after the branch moved again is refused · the reset's undo · deleting a branch leaves an Undo · which makes it again where it was · the branch to delete · dropping a stash leaves an Undo · and it is gone · Undo stores it again · a stash to drop · the Reflog section reads HEAD's moves · Reset Here… moves the branch there, with an Undo · the first tip in the reflog
- `worktreeStatusChecks`: the linked worktree is listed · its state is read: ahead of its base, its edit uncommitted · as many ahead as git counts · the row says it: ↑N, +2 −1, its age · drawn under the worktree's name · Update from Base asks first, naming the base · …and cancelled, nothing is merged · Push publishes its branch · Review opens a review of its branch
- `branchNoteChecks`: a branch's worktree · the vault's index knows the branch's note, with its open tasks · its checkout is named by its repository · the worktree's row marks the note, with its open tasks · Open Branch Note opens it in the editor · and leaves it as written · New Task offers the note's Brief as the task · a branch without a note offers nothing · a tab in the worktree · the selected tab's branch is the note's · the strip marks the branch's note · the pane's agent reads its branch's note · with its open tasks · the Pull Request pane lists the note's open tasks
- `finishTaskChecks`: a tab in the worktree offers Finish Task… · …a tab in the main checkout doesn't · it opens in the right slot · it reads the worktree: its branch, its commits, its tab · the steps in order · review is to do · its tab is to close · the worktree isn't removable while a tab is in it · closing its tab ticks the step and offers the removal · …saying the branch is kept · removing asks first · …cancelled, the worktree is still there · a worktree gone is said removed · …and its branch is still there
- `worktreeConflictChecks`: two worktrees' branches that would conflict are said so, each naming the other · a branch that would merge cleanly with the base isn't marked against it · …and with the base, first: \"conflicts with main, feat/wt-other\" · no checkout touched: the worktree's uncommitted edit stands · drawn on the worktree's row
- `agentFolderChecks`: an update keeps agents' whole vault · a fresh install opens only Branches to agents · with Branches open, the agent still reads its branch note · a note outside the open folders reads as missing · and search names none outside them · without Branches, the branch note isn't read · the whole vault: what an install from before keeps
- `branchTemplateChecks`: a new branch note starts from the template the setting names · with none, the note is Overterm's own
- `quickNoteBranchChecks`: Quick Note's Branch Note goes to the tab's branch note · …as a line under the time · today's line names the tab's checkout
- `sessionNoteChecks`: the tab's menu offers it only for an agent's tab · Save Session to Note writes a note · it is written under Sessions/<repo> · with the task · the branch's commit · and its changed file · linked to the branch's note · the open branch note gets the link in its buffer, the rest kept · and its file is left alone · the branch note is open from Open Branch Note · saved again · saved again: a note of its own, never written over · a closed branch note gets the link in its file, the rest kept
- `type`: typeable character

</details>

## `overgitWork` — 30 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `overgitWorkScenario` (E2ERunner+Overgit) | 4 | unit | a filter git answers: another branch's history, by author, by file, a hash on any branch: `overterm-git tests/overgit.rs::commit_search` |
| `overgitWorkScenario` (E2ERunner+Overgit) | 19 | kept | Changes as a section, stage and commit, Amend, Push, the word filter, Compare in the right-hand pane both ways: `overgit::overgit_work` |
| `commitDraftChecks` (E2ERunner+Overgit) | 7 | kept | each checkout's own draft kept, Amend keeps a typed one, either composer commits it: `overgit::overgit_work` |

<details><summary>The checks</summary>

- `overgitWorkScenario`: Overgit reads the repository · Changes is a section of its own, open · the changes are listed · a file is staged · Commit commits what is staged · and leaves the rest · Amend rewrites the last commit · its message is what Amend starts from · Push sends it to the upstream · a word filters the commits at once · a filter git answers — another branch's history · by author · by file · a hash finds its commit, on any branch · an empty search gives the history back · Compare takes the right-hand pane · the current branch is named · it loads · the feature's own commit · and main's since they parted · the files it changed since they parted — not main's · with their diffs · swapped, the other side
- `commitDraftChecks`: the changes pane has the checkout · a new file to commit · another checkout has its own, empty draft · and the first one's comes back · Amend keeps a typed draft · either composer's Commit commits the draft · and empties it

</details>

## `gitFailures` — 27 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `gitFailuresScenario` (E2ERunner+GitFailures) | 4 | unit | a refused push in plain words, git's own under it, the next steps; a fetch that wanted a passphrase said why: `overterm-git tests/pieces.rs::failure` |
| `gitFailuresScenario` (E2ERunner+GitFailures) | 22 | kept | said in the window, Pull with Rebase then Push, the force push asked with its lease, main without a force push, Run in a Terminal Tab typed for Return: `overgit::git_failures` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `gitFailuresScenario`: on feature · Overgit reads it · a refused push is said in the window · in plain words · git's own words under it · with the next steps · Pull with Rebase then Push lands both · refused again · the force push is asked first · with what it runs · the lease refuses it: their commit was never fetched here · theirs kept · refused once more · asked · confirmed and fetched, the remote's commit is replaced by ours · on main · main's refusal said · without a force push · cancelled, nothing pushed · a fetch that wanted a passphrase is said in the window · why, in plain words · Run in a Terminal Tab offered · a tab opened · in the checkout · the same command typed there · and left for the person to run: Return is theirs
- `type`: typeable character

</details>

## `gitCommands` — 19 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `gitCommandsScenario` (E2ERunner+GitCommands) | 18 | kept | View ▸ Git's commands and keys, Fetch, Pull, Commit…, Push without Overgit on screen, ⌘K's branches, Check Out Branch…: `overgit::git_commands` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `gitCommandsScenario`: Overgit isn't on screen · View ▸ Git has every command · each with its key, Check Out none · they are enabled in a checkout · Fetch brings the remote's commit · Pull lands it · the change is listed · Commit… opens the changes pane's composer · its Commit commits · Push sends it · Overgit has read no branches · ⌘K offers the other branch and the remote one · as rows of the open palette · a remote one is checked out as a branch tracking it · and tracks it — Push asks git, not the panel · Check Out Branch… opens Overgit on its branches · its rows are ⌘K's too · and checks it out
- `type`: typeable character

</details>

## `gitConflicts` — 33 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `gitConflictsScenario` (E2ERunner+GitConflicts) | 1 | unit | Changes counts them: 0 of 3 resolved: `overterm-git tests/conflicts.rs::progress` |
| `gitConflictsScenario` (E2ERunner+GitConflicts) | 1 | unit | each says what the sides did, and how many conflicts: `overterm-git tests/conflicts.rs::merge_conflict` |
| `gitConflictsScenario` (E2ERunner+GitConflicts) | 1 | unit | the editor reads the file's one conflict: `overterm-git tests/conflicts.rs::markers` |
| `gitConflictsScenario` (E2ERunner+GitConflicts) | 3 | unit | the bar says which and offers Accept, each side's lines shaded, ⌘Z brings the conflict back: `overterm-editor src/tests/merging.rs::one_side_after_the_other` |
| `gitConflictsScenario` (E2ERunner+GitConflicts) | 1 | unit | Accept Both keeps ours, then theirs: `overterm-editor src/tests/merging.rs::by_the_keys_and_round_the_end` |
| `gitConflictsScenario` (E2ERunner+GitConflicts) | 2 | unit | ours is the file with our side taken, theirs likewise: `overterm-git tests/sides.rs::sides` |
| `gitConflictsScenario` (E2ERunner+GitConflicts) | 24 | kept | the merge stopping, Conflicts alone, Ask to Resolve, Take Theirs, Three Panes, Mark Resolved saving and staging, Keep main's Deletion, Continue: `overgit::conflicts` asks Open from Changes, Three Panes, Accept Theirs and Mark Resolved saving and staging; the rest is to come |

<details><summary>The checks</summary>

- `gitConflictsScenario`: nothing in conflict at first · the merge stops on its conflicts · Changes counts them: 0 of 3 resolved · each says what the sides did, and how many conflicts · a conflicted file is under Conflicts alone, not Staged too · app.swift opens at line 2, its first marker · Ask to Resolve's brief names the files and the merge · Take Theirs: their version, resolved · the file is theirs · the editor reads the file's one conflict · the bar says which and offers Accept Ours / Theirs / Both · Mark Resolved waits while markers are left · each side's lines shaded · Three Panes lays ours and theirs beside the result · each side a third of the editor · ours is the file with our side taken, its conflict shaded · theirs likewise · the result keeps its markers between them · Accept on theirs takes it in the result · no conflict left: the file alone again · ⌘Z brings the conflict back · Accept Both keeps ours, then theirs · no markers left: Mark Resolved offered · Mark Resolved saves the file · and stages it · the bar goes once git has it · the window has an editor · the resolved are listed as resolved · Keep main's Deletion removes it · and the file is gone · Continue commits the merge · and the group is gone · HEAD is the merge commit

</details>

## `stack` — 32 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `stackScenario` (E2ERunner+Stacks) | 2 | unit | one stack bottom first, placed by the pull requests' bases: `overterm-github tests/stack.rs::parents_and_stacks` |
| `stackScenario` (E2ERunner+Stacks) | 2 | unit | Restack lists every branch it rewrites and says what moved: `overterm-github tests/stack.rs::restack` |
| `stackScenario` (E2ERunner+Stacks) | 10 | unit | needs a restack once the bottom moves, rewrote the two above, each on its parent, no scratch checkout left, a conflict stops at its branch naming the file and moves nothing: `overterm-github tests/restack.rs::a_stack_is_read_and_restacked_all_or_nothing` |
| `stackScenario` (E2ERunner+Stacks) | 18 | kept | gh's bases, nothing read off screen, the rows drawn in Branches, asked and cancelled, no rebase half done, a dirty checkout refused, the retarget after a merge: `overgit::stack` |

<details><summary>The checks</summary>

- `stackScenario`: gh's list says each pull request's base · a panel not on screen reads no stack · the three branches are one stack, bottom first · indented: each a level deeper than the one below · each row has its pull request · placed by the pull requests' bases · nothing needs a restack yet · the rows are drawn in Branches · a row says its pull request · moving the bottom says the next one needs a restack · and the row says so · Restack asks first · listing every branch it rewrites · cancelled, nothing moved · Restack rewrote the two above the bottom · Restack is done · each branch is on its parent (merge-base --is-ancestor) · it says what moved · no stack needs a restack now · no scratch checkout is left · a conflicting restack stops at the branch · a conflicting restack stops · and says which branch · naming the file and that nothing moved · every branch is where it was · no rebase is left half done · a dirty checkout is refused before asking · saying why · nothing stashed · after a merge, the next pull request's retarget is offered · asked first · then gh pr edit --base

</details>
