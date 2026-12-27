# The editor — the Swift scenarios' checks

Issue-tracker #164 / #178 (Ali). 6 scenarios, 287 checks. How to read and change this file: [README](README.md).

Sorted: kept 246 · kept (window) 0 · unit 37 · unit, to write 0 · dropped 4

## `editor` — 18 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `editorScenario` (E2ERunner) | 16 | kept | `editor::editor` — all but "an outside change reloads it" and "a binary file is refused" |
| `editorScenario` (E2ERunner) | 2 | unit | "an outside change reloads it", "a binary file is refused": `overterm-text tests/file.rs::with_nothing_unsaved_the_file_is_followed`, `overterm-text tests/file.rs::what_is_no_text_is_said_and_never_written` |

<details><summary>The checks</summary>

- `editorScenario`: editor exists · the editor pane opens · it shows the file · the text is in the text view · the text is laid out (not a 0-wide container) · the header names the file · syntax colours apply · an edit marks it unsaved · ⌘S writes the file · and clears the unsaved mark · …unsaved again · closing the last tab keeps the window while the editor has unsaved changes · an outside change reloads it · the file is the pane's again · an edit in one editor is the other's · the pane shows the other file · the second editor stays on its text · a binary file is refused, with a reason

</details>

## `editorZed` — 75 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `editorZedScenario` (E2ERunner) | 3 | unit | checks 7–9, the server's watched files: `overterm-lsp src/watched.rs::gopls`, `overterm-lsp tests/session.rs::files_it_asked_for_are_told`, `overterm-lsp src/watched.rs::what_nobody_needs_is_not_watched` |
| `editorZedScenario` (E2ERunner) | 10 | unit | checks 11–16 and 22–25, the editing commands: `overterm-text tests/commands.rs::comments_toggle`, `overterm-text tests/commands.rs::lines_double_go_and_join`, `overterm-text tests/commands.rs::typing_opens_pairs`, `overterm-text tests/commands.rs::lines_move`, `overterm-text tests/buffer.rs::several_carets_type_and_go_back_together`, `overterm-text tests/buffer.rs::steps_joined_are_undone_together` |
| `editorZedScenario` (E2ERunner) | 1 | unit | check 31, markdown's injected inline grammar: `overterm-syntax tests/highlights.rs::markdown_and_what_is_in_it` |
| `editorZedScenario` (E2ERunner) | 4 | unit | checks 39–42, vim's dd, u and the insert's undo step: `overterm-vim tests/cases.rs::the_swift_engines_cases`, `overterm-vim tests/engine.rs::an_insert_is_one_step_with_its_command` |
| `editorZedScenario` (E2ERunner) | 28 | kept | the other checks (zoom, problems drawn, parameter hints, gutter, pickers, tabs, the markdown preview, vim on and off): `editor::editor_zed` |
| `inlineDiffChecks` (E2ERunner+InlineDiff) | 21 | kept | `editor::editor_zed`; the hunk's put-back alone is `overterm-editor src/change.rs::each_is_put_back`, the rest is the pane's |
| `gutterChangeChecks` (E2ERunner+InlineDiff) | 7 | kept | `editor::editor_zed` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `editorZedScenario`: editor exists · a file opens beside the terminal, not zoomed · ⇧⎋ zooms it · …and gives the terminal back · the language server's problems show · …drawn under the text · the server's watched files are watched · …and a new .go file is told to it (workspace/didChangeWatchedFiles) · …but not a file it didn't ask for · …counted in the status bar · ⌘/ comments the line · …and back · ⇧⌥↓ duplicates it · ⇧⌘K deletes it · ( closes itself · …with the caret between · ( shows the server's parameter hints over the caret · …the parameter being typed emphasized, the signature's documentation under it · …and Esc puts them away · the gutter marks the line changed since the commit · undo takes it back · lines join over a line of blanks and an empty one · Return over two selections among the same blanks breaks twice · a line selected with its ending moves under the last one · …and undo takes all of them back · ⌃G opens Go to Line · ⇧⌘O lists the server's symbols · a click outside the picker closes it · ⌃Space asks the server · another file is another tab · markdown's **bold** is bold (the inline grammar is injected) · markdown wraps long lines · a markdown file offers a preview · ⇧⌘V shows it rendered — headings without their #, the table without its pipes · …and ⇧⌘V again is the text · ⌥⌘← goes to the other tab · ⌘W closes a tab, not the terminal · vim mode starts · dd deletes a line · u undoes it · switching files mid-insert leaves vim no undo group open · …and undo back in it takes the insert away · in vim's normal mode, ⇧⎋ is still the zoom · hiding the sidebar keeps the zoom · vim mode stops · closing the editor closes its tabs
- `inlineDiffChecks`: the inline diff's file opens · the header offers the ± for a file · ± shows it against HEAD: two changes counted · the header's ± is on, the bar shown · the base's lines are laid out above the lines that replaced them, the buffer untouched · the line under a removed one keeps its height, a gap above it · the bar names the change and offers Revert Hunk · Next Change goes to the first · …then the second · Previous Change back · Revert Hunk asks first, naming the lines · …and a Cancel changes nothing · Revert puts the line back · one change left · ⌘Z brings the change back · …and the diff follows · Branch Base without a base branch says so · Done turns it off · a clean file rewritten on disk offers the inline diff · …which shows it · and off again
- `gutterChangeChecks`: the gutter's file is open · the gutter marks the added line · Next Change goes to the gutter's change with the inline diff off · a press where nothing changed shows nothing · a press on the mark shows its change · Show in Changes opens the changes pane on the file · its Revert… puts HEAD's text back, asked
- `type`: typeable character

</details>

## `runOnFile` — 20 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `runOnFileScenario` (E2ERunner+RunOnFile) | 4 | unit | checks 5–8, what Run… lists and fills: `overterm-runnables src/tests.rs::a_makefiles_targets`, `overterm-snippets tests/answers.rs::snippets_about_a_file`, `overterm-snippets tests/answers.rs::placeholders_and_filling` |
| `runOnFileScenario` (E2ERunner+RunOnFile) | 15 | kept | the menu, the sheet, typing without Return, ⌘K, the Terraform ask: `editor::run_on_file` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `runOnFileScenario`: a file's row menu has Run… · a terminal tab · a terminal tab in the checkout · Run… opens its sheet · Run… lists the Makefile's target · …and the snippet about a file · …but no pattern rule, nor a snippet without a file field · the snippet's line is shown filled, the path relative to the checkout · the sheet names the tab it types into · the sheet goes once a line is chosen · the filled line is typed into the terminal · …and not run: Return is the person's · Run… again · a target's line is typed · …and not run · ⌘K offers Run… on the editor's file · the tab is at a Terraform ask · Run… there says why nothing is typed · …and opens no list
- `type`: typeable character

</details>

## `editorBeside` — 145 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `editorBesideScenario` (E2ERunner+EditorBeside) | 5 | unit | checks 15–17, 19–20, an outside rewrite followed or asked about: `overterm-text tests/file.rs::with_nothing_unsaved_the_file_is_followed`, `overterm-text tests/file.rs::someone_elses_change_is_asked_about` |
| `editorBesideScenario` (E2ERunner+EditorBeside) | 2 | unit | checks 29–30, Go to File's list and name:line: `overterm-editor src/files.rs::what_git_prints`, `overterm-editor src/files.rs::a_name_and_a_line`, `overterm-editor src/files.rs::the_likeliest_first` |
| `editorBesideScenario` (E2ERunner+EditorBeside) | 33 | kept | the other checks (the tree, the Edit menu, the bar's words and Compare, the tree's marks, ⌘P and ⌘K, ⌘L and Ask an Agent): `editor::editor_beside` |
| `editorEncodingChecks` (E2ERunner+EditorBeside) | 2 | kept | checks 1–2, what the bar says of the encoding and read-only: `editor::editor_beside` |
| `editorEncodingChecks` (E2ERunner+EditorBeside) | 1 | unit | "saving it leaves its bytes alone": `overterm-text tests/file.rs::what_is_no_text_is_said_and_never_written`, `overterm-text tests/random.rs::a_file_is_written_as_it_was_read` |
| `editorFoldingChecks` (E2ERunner+EditorFolding) | 2 | unit | "Fold hides the function's body", "Fold All folds the struct": `overterm-editor src/folding.rs::blocks_are_by_indentation`, `overterm-editor src/folding.rs::many_are_the_outer_ones` |
| `editorFoldingChecks` (E2ERunner+EditorFolding) | 14 | kept | the rest (caret, layout, ⋯, saving, unfolding by jump, press and edit): `editor::editor_beside` |
| `editorOpenFilesProblemsChecks` (E2ERunner+EditorProblems) | 13 | kept | `editor::editor_beside` |
| `editorOtherCheckoutChecks` (E2ERunner+EditorBeside) | 2 | kept | `editor::editor_beside` |
| `editorPaletteChecks` (E2ERunner+EditorBeside) | 5 | kept | `editor::editor_beside` |
| `editorProblemsChecks` (E2ERunner+EditorBeside) | 5 | kept | `editor::editor_beside` |
| `editorRecentFilesChecks` (E2ERunner+EditorBeside) | 3 | unit | checks 2–4, the files used last first: `overterm-editor src/files.rs::what_was_shown_is_remembered` |
| `editorRecentFilesChecks` (E2ERunner+EditorBeside) | 5 | kept | the picker, ⌃' and where the list is kept: `editor::editor_beside` |
| `editorSavingChecks` (E2ERunner+EditorBeside) | 4 | kept | `editor::editor_beside`; Save As's file alone is `overterm-text tests/file.rs::save_as_goes_to_the_new_file_and_follows_it` |
| `editorStickyChecks` (E2ERunner+EditorSticky) | 27 | kept | `editor::editor_beside` (the pinned lines drawn, without a screen) |
| `editorTabMenuChecks` (E2ERunner+EditorBeside) | 6 | kept | `editor::editor_beside` |
| `editorUnshownChecks` (E2ERunner+EditorBeside) | 5 | kept | `editor::editor_beside` |
| `choose` (E2ERunner+BrowserUX) | 1 | kept | `editor::editor_beside` |
| `tabs` (E2ERunner) | 9 | kept | `window::tabs`, the shared helper's checks (cd, ⌘T, goto_tab), asked once there |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `editorBesideScenario`: the editor exists · the file opens in the editor · the tree opens the file's folders and picks its row · Reveal in Files opens them again · while Files isn't showing, the tree is left alone · the Edit menu has Undo, Redo and Cut · the editor's text has the keyboard · the edit is undoable · Undo reaches the editor's text and is enabled there · Undo takes the edit back · Redo reaches it too · Redo puts it back · Cut reaches it · Cut takes the selection to the clipboard · a file an agent rewrites reloads from the checkout's watcher · with edits of yours, the bar asks instead · …and your edits stay · the bar names the file · Keep Mine puts the bar away and keeps your text · a later rewrite asks again · the bar offers Compare, Reload and Keep Mine · Compare opens the disk's version against yours as a diff · …leaving your edits and the bar · Reload takes the disk's version · the tree marks a modified and an untracked file, and dots their folder · an unchanged file is left plain · Changed only lists the changed files under their folders, open · ⌘P opens Go to File · its list is the checkout's files · name:line ranks by the name · and opens the file at the line · ⌘K's Go to File opens the same picker · ⌘L in the editor hands on the file's path, its lines and the text · the chip names the place · a problem's hover offers Ask an Agent · …which hands on the problem's line and the problem · the hover is put away · a .tfvars' secret never reaches the sheet · with nothing selected, ⌘L opens no Ask Agent sheet · and says to select something
- `editorEncodingChecks`: a UTF-16 file with its mark opens, and the bar says CRLF and UTF-16 LE · a file that isn't UTF-8 opens as Latin-1, read only, said in the bar · saving it leaves its bytes alone
- `editorFoldingChecks`: the Swift file opens in the editor · nothing is folded at first · Fold hides the function's body: seven lines fewer · the text is unchanged · the caret left the fold for its header · the folded lines take no room: the line after the fold sits under the header · a ⋯ shows after the header · saved folded, the file on disk is the same bytes · a jump into the fold, as a search result opens, unfolds it · Unfold opens it · the gutter's toggle folds the range its line heads · a press on the ⋯ unfolds · a ⋯ to press · Fold All folds the struct · an edit inside a fold unfolds it · the file is as it was written
- `editorOpenFilesProblemsChecks`: ⌘K has Problems in Open Files · and Ask an Agent to Fix Problems… · it opens the problems list · both files' problems, grouped by file, errors first · and counted · the switch is on All Open Files · a row opens its file at the line · This File lists the file showing alone · Ask an Agent to Fix These… opens the Ask Agent sheet, the list put away · the brief lists both files, path:line, message and source · with nothing secret, and no path outside the checkout · the question is typed, the brief shown · the list is put away with the last problem
- `editorOtherCheckoutChecks`: another checkout's file names it on its tab and in the path bar; the tab's own says nothing · the path bar says nothing for the tab's own file
- `editorPaletteChecks`: ⌘K lists the editor's commands while a file is open · each with its key as bound now · choosing one gives the keyboard back to the editor · and runs the command there · Go to File keeps its own row, never a second
- `editorProblemsChecks`: the status bar counts the problems · pressing them opens the file's problems · by line, each its message · typing filters them · the one chosen is gone to
- `editorRecentFilesChecks`: Go to File opens · with nothing typed, it lists the files used last first — the one showing left out · ↩ goes back to the file before · and the list follows · the key is ⌃' · ⌃' goes to the file used before, not a tab beside it · pressed again, back · the list is kept in the run's own support folder
- `editorSavingChecks`: the File menu has Save As… and Save All · both files have edits · Save All writes both, from the terminal's focus · Save As… writes the file under its new name and the tab follows it, coloured as Swift
- `editorStickyChecks`: the YAML file opens in the editor · at the top of the file nothing is pinned · the pane is tall enough for the checks · scrolled into a list item, the keys around it and the item's first line are pinned · each with the line's own text · over the top of the text, as wide as the editor, a row each · the pinned lines clip what they draw · a press there reaches the pinned lines, not the text under them · the gutter's numbers line up: the text starts where the editor's does · in the editor's syntax colours · the next block pushes the last pinned line up · after a jump, the block's own headers are pinned · a header never on screen is coloured too · a press on a pinned line scrolls to it, under the headers still pinned · without taking the keyboard or moving the caret · a pinned line to press · a caret moved under the pinned lines is scrolled clear of them · under the find bar, not over it · the find bar shows · a theme change leaves the text where it was · a theme change reaches the pinned lines where they stand · and it is still there a second later · with the setting off nothing is pinned · on again, the lines are back · after an edit, the pinned lines are the text's now · a Markdown file pins nothing · back in the YAML file, its pinned lines are back with its place
- `editorTabMenuChecks`: a file tab's right-click is its menu · Copy Relative Path is the file's path in the checkout · Reveal in Finder shows the file · README.md has a tab · Close Others asks about the file with edits, as its tab's close does · Cancel keeps it, its edits and the tabs not closed yet
- `editorUnshownChecks`: an isolated run has stand-in apps · a binary file says so, with Open in its app and Reveal in Finder under it · Open in Viewer opens it there · without changing Open With's pick · Reveal in Finder shows it
- `choose`: the tab menu has \(id)
- `tabs`: cd reaches the tab's working directory (OSC 7) · the file tree follows the cd · ⌘T opens a second tab · the new tab is selected · the new tab starts in the same directory · goto_tab 1 · next tab · next tab wraps · the selected tab's terminal has the keyboard
- `type`: typeable character

</details>

## `bigFiles` — 9 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `bigFilesScenario` (E2ERunner) | 9 | kept | `editor::big_files` |

<details><summary>The checks</summary>

- `bigFilesScenario`: the gutter covers none of the \(size / 1000) KB file's text · the \(size / 1000) KB file is all in the editor · and the typing landed · typing in a \(size / 1000) KB file stays responsive (< 100 ms) · a diff at the line cap loads · and opens without freezing the window (< 500 ms) · and closes without freezing the window (< 250 ms) · closed, the pane renders nothing · dragged open, it has its content again

</details>

## `openWith` — 20 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `openWithScenario` (E2ERunner) | 19 | kept | `editor::open_with` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `openWithScenario`: an isolated run has stand-in apps · with nothing remembered, opening a file asks which app · the sheet asks it · it offers the apps with their icons, the system's default marked, then Other… · Open answers · the file opens in the chosen app · and the choice is remembered · opening again goes straight there, without asking · the editor header has ↗ · ↗ says where it opens · its Open With menu: Reveal in Files, File History, Run…, the apps, the one in use ticked, then Other… · choosing another app from Open With opens it there · and switches to it · ↗ then goes to the new one, without asking · an app that is gone is asked about again · ↗ no longer names it · Cancel answers · and opens nothing · no real app was launched
- `type`: typeable character

</details>
