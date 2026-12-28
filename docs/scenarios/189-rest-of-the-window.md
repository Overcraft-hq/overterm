# The rest of the window — the Swift scenarios' checks

Issue-tracker #189 (Bahattin). 7 scenarios, 429 checks. How to read and change this file: [README](README.md).

Sorted: kept 325 · kept (window) 2 · unit 97 · unit, to write 0 · dropped 5

## `onboarding` — 160 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `onboardingScenario` (E2ERunner+Onboarding) | 1 | unit | T4 is held: one banner tip a launch: `overterm-onboarding tests/answers.rs::the_start_card` |
| `onboardingScenario` (E2ERunner+Onboarding) | 2 | unit | kept as closed, the next launch shows none: `overterm-onboarding tests/answers.rs::the_start_card` |
| `onboardingScenario` (E2ERunner+Onboarding) | 1 | unit | Reset Tips: every tip again, ⌘K counted from nought: `overterm-onboarding tests/answers.rs::the_start_card` |
| `onboardingScenario` (E2ERunner+Onboarding) | 1 | unit | an update gets no card: `overterm-onboarding tests/answers.rs::first_run`, `overterm-onboarding tests/answers.rs::the_start_card` |
| `onboardingScenario` (E2ERunner+Onboarding) | 1 | unit | the card says That's the loop.: `overterm-onboarding tests/answers.rs::the_cards_words_and_the_setup_check` |
| `onboardingScenario` (E2ERunner+Onboarding) | 1 | kept (window) | the strip answers a press as it did, with the tip under the title bar: `window_more::onboarding` |
| `onboardingScenario` (E2ERunner+Onboarding) | 76 | kept | the Start card in the sidebar and its five steps done by Open Folder…, New Task, the Inbox and Show Changes, the tips' banner and its notification ask, Reset Tips, the panels' ticks, Getting Started; the desktop has no Start card yet: `window_more::onboarding` |
| `freshInstallChecks` (E2ERunner+Onboarding) | 8 | unit | the PATH unknown hides nothing, no docker or kubectl hides Docker and Kubernetes, Terraform's own switch kept, the other panels left; a theme a Ghostty config or settings.json names untouched, else the pair following macOS: `overterm-onboarding tests/answers.rs::a_fresh_install` |
| `freshInstallChecks` (E2ERunner+Onboarding) | 1 | unit | “Docker, Kubernetes hidden — not found on this Mac”: `overterm-onboarding tests/answers.rs::the_cards_words_and_the_setup_check` |
| `freshInstallChecks` (E2ERunner+Onboarding) | 14 | kept | an isolated run decides nothing, the switches written in settings.json, decided once, the card's line with Show, Check Setup agreeing: `window_more::onboarding` |
| `newTaskOutsideARepositoryChecks` (E2ERunner+Onboarding) | 5 | kept | New Task outside a repository says so and offers Open Folder…: `window_more::onboarding` |
| `setupPageChecks` (E2ERunner+Onboarding) | 7 | unit | each row's words from the facts: Claude Code, the GitHub CLI, Notifications, the step times, Kubernetes' contexts, kubectl not found: `overterm-onboarding tests/answers.rs::the_cards_words_and_the_setup_check` |
| `setupPageChecks` (E2ERunner+Onboarding) | 24 | kept | the Setup page opened by Check Setup with the keyboard, Put in a New Tab typed without Return, Allow…, the usage switch, the folded tools read only when opened, Esc: `window_more::onboarding` |
| `welcomeChecks` (E2ERunner+Onboarding) | 4 | unit | a tile for every optional panel, three looks with More Themes… and Check Setup…, Light and Match macOS's themes: `overterm-onboarding tests/answers.rs::the_welcome_sheet` |
| `welcomeChecks` (E2ERunner+Onboarding) | 13 | kept | the sheet on the window, a tile flipping its switch, Continue, offered once: `window_more::onboarding` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `onboardingScenario`: the window's content · the onboarding scenario wakes Start in an isolated run · after \(after), the keyboard is still the terminal's · a fresh install's card is open · no sheet, page or overlay in front of the shell · the card shows in the sidebar · with nothing done yet · its first step open, with Open Folder… · its foot: Check Setup · Turn Off Tips · the chevron pressed · collapsed to one row · the collapsed row pressed · open again · Turn Off Tips pressed · tips off, the card gone · tips on again, the card is back · Open Folder… pressed on the card · opens Finder's panel · a repository opened does the first step · the tab in \(folder.lastPathComponent) says its folder · the window's root and the home folder are one folder, however each names it · Files over the home folder shows its strip, with Open Folder… · a home folder that is a repository shows none · a shell that didn't answer is said, with Check Again, A shell only and Check Setup · Check Again asks again · no agent found: the second step says so and offers A shell only · an agent not on the PATH is said before anything is typed · the warning offers Check Setup · Check Setup shows the Setup page, and nothing is typed · nothing opened · A shell only pressed · the second step is done, New Task starts a shell · New Task makes its worktree · a task made does the third step · two tabs to switch between · before the first mark, the notification ask is held for T1 · the task's tab is marked waiting · T1: the first mark brings the tip, under the title bar · its words show · shown in the window that holds the tips — the key or main one, not every window · seen once shown: the notification ask is no longer held for it · the strip answers a press as it did · its host refuses the keyboard · not asked yet: T1 offers Allow Notifications… · Allow Notifications… pressed · it asks then — an isolated run counts it and puts no question · T1 shown: the live decision asks lazily again · Reset Tips asks first · the tip waits under a sheet · and is back after · Cancel resets nothing · while a tab needs you, the card offers Open Inbox · Open Inbox pressed · the Inbox opens, and the fourth step is done · T1 goes with it · the tab is marked again · and no tip comes · an agent's tab · T4 is held: one banner tip a launch · a switcher's palette: no hint row, nothing counted · ⌘K's hint row says where Clear the Screen went · in the palette's own row, not the banner · Reset Tips: every tip again, ⌘K counted from nought · Show Changes pressed · the changes pane shows, the fifth step done · the card says That's the loop. · ten ticks, one for each panel with a switch (the Browser's too) · each ticked as its setting says · the done state says the theme, following macOS · Change… pressed · Change… opens Settings ▸ Themes · and leaves no keyboard on the card · unticked, kubernetes.enabled is off · and the rail loses its icon · Done pressed · the card is put away · kept as closed · the next launch shows none · Getting Started brings the card back, open · and gives the sidebar the keyboard, as asked · general.tips is off, the card gone · later events show nothing · an update gets no card
- `freshInstallChecks`: an isolated run without the scenario's look hides nothing and decides nothing · nor chooses a theme · the PATH unknown: nothing hidden · and decided: it never runs again · \(launch == .same ?  · Terraform's switch is the person's, in settings.json · no docker, kubectl or terraform: Docker and Kubernetes hidden · their switches off in settings.json · Terraform's, the person's, kept on and not claimed · API, Database, Notes, Sessions and Snippets left as they are · decided once: never again · the card says what was hidden, in one line, with Show · “Docker, Kubernetes hidden — not found on this Mac” · and Check Setup agrees · Show pressed · Show turns them on again, and the line goes · a Ghostty config naming a theme: untouched · and decided · settings.json naming a theme: untouched · fresh: the pair chosen · the terminal follows macOS, \(FreshInstall.darkTheme) after dark and \(FreshInstall.lightTheme) in daylight · chosen once · the card knows it
- `newTaskOutsideARepositoryChecks`: the first tab is outside a repository · New Task outside a repository says so · in the words it always had · and offers Open Folder… beside OK · nothing else opened
- `setupPageChecks`: the Setup page isn't open by itself · Check Setup shows the page · and gives it the keyboard: the person asked · its rows are the injected facts' · \(row.title) says “\(row.detail)” · Claude Code: where it is, used here before · the GitHub CLI: what needs it, and its command · Notifications not asked: Allow… is offered · the page says no tool was run · Getting started has the person's own step times · kept on this Mac only · Put in a New Tab pressed · it types the row's command, and nothing presses Return · Allow… pressed · it asks then · the usage switch turns general.usageAsk off · and on again from Settings, the page follows · the panels' tools are folded, and not read · opened · their rows are the injected facts' · Kubernetes says its contexts, and how many are production · kubectl not found, in the feature's own words · folded again · the page's host answers Esc · Esc closes the page · the keyboard is the terminal's again · what it read is dropped · hideOverlay gives the keyboard to the terminal · Put in a New Tab opens a tab · the new tab's shell has the command typed · and nothing pressed Return: it didn't run
- `welcomeChecks`: a fresh install offers the welcome sheet · it is up, as a sheet on the window · the welcome sheet's content · its title · a tile for every optional panel · three looks, More Themes… and Check Setup… · Notes' tile pressed · Notes' switch flipped · pressed again · and back · Light pressed · Light: Catppuccin Latte, macOS not followed · Match macOS pressed · Match macOS: the pair, following macOS · Continue pressed · the sheet is put away · offered once: a launch that looks fresh again shows none
- `type`: typeable character

</details>

## `snippets` — 33 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `snippetsScenario` (E2ERunner) | 2 | unit | a first run has no snippets and writes nothing: `overterm-snippets src/store.rs::a_first_run_writes_nothing_and_changes_persist` |
| `snippetsScenario` (E2ERunner) | 2 | kept | Run types it and presses Return, a placeholder asks first: `window_more::snippets` |
| `repoSnippetsChecks` (E2ERunner+RepoSnippets) | 1 | unit | the repository's in the file's order: `overterm-snippets tests/answers.rs::a_repositorys_file` |
| `repoSnippetsChecks` (E2ERunner+RepoSnippets) | 1 | unit | Run… lists the repository's snippet about a file: `overterm-snippets tests/answers.rs::snippets_about_a_file` |
| `repoSnippetsChecks` (E2ERunner+RepoSnippets) | 4 | unit | Save to This Repository… asks naming the file, the rest of the file kept, a broken file said with its line: `overterm-snippets tests/answers.rs::a_repositorys_file` |
| `repoSnippetsChecks` (E2ERunner+RepoSnippets) | 22 | kept | the panel and ⌘K listing the repository's, Save and Move writing the file, a broken file never written over, a tab in no checkout; the desktop has no Snippets panel yet: `window_more::snippets` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `snippetsScenario`: a first run has no snippets · and nothing is written for them · Run types it and presses Return (bracketed paste) · a placeholder asks first
- `repoSnippetsChecks`: a tab in the checkout follows its snippets file · the Snippets panel lists the repository's, in the file's order · labelled with the repository · the keyboard walks the repository's first · the panel has the repository's section · ⌘K lists the repository's snippet · and Return runs it · Run… lists the repository's snippet about a file · under the repository's name · the Run… sheet goes · your snippet's menu offers the repository · Save to This Repository… asks first · naming the file · Cancel writes nothing · Save writes it into the file · the rest of the file kept as it was · your own snippet stays · the panel follows the file · Move asks too · Move writes it and takes it out of yours · nothing else written in the checkout · a broken file is said, with its line · and your own are still listed · a broken file is never written over · …and says why, without asking · the broken file is as it was · a tab in no checkout has no repository snippets · …nor ⌘K rows
- `type`: typeable character

</details>

## `spotlight` — 57 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `spotlightScenario` (E2ERunner) | 2 | unit | ⇥: Files, and only files; a needle can come in: `overterm-search tests/answers.rs::rows_and_words` |
| `spotlightScenario` (E2ERunner) | 1 | unit | file names match: `overterm-search tests/answers.rs::fuzzy_names_and_go_to_file` |
| `spotlightScenario` (E2ERunner) | 15 | kept | ⌘F's overlay with the keyboard, the terminal and a file found, Return opening the editor at the line, the terminal's bar and Esc: `window_more::spotlight` |
| `cutShortChecks` (E2ERunner) | 3 | unit | All keeps 3 lines a file with a more row, Files reads wider with the refine row: `overterm-search tests/answers.rs::rows_and_words` |
| `searchAllTabsChecks` (E2ERunner) | 3 | unit | All lists the pane that printed it, by its tab and pane with the line, never the searched tab's own: `overterm-search tests/answers.rs::panes_that_printed_it` |
| `searchAllTabsChecks` (E2ERunner) | 1 | unit | Tabs shows them alone: `overterm-search tests/answers.rs::rows_and_words` |
| `searchAllTabsChecks` (E2ERunner) | 7 | kept | another tab split in two, ↩ selects that tab and pane and searches there, the first one's search ended: `window_more::spotlight` |
| `searchFromTheEditorChecks` (E2ERunner) | 8 | kept | Edit ▸ Search Terminal & Files… (⌥⌘F) from the editor, its selection as the query: `window_more::spotlight` |
| `searchSwitchesChecks` (E2ERunner) | 5 | unit | Match Case, a regular expression and one git can't read, Whole Word: `overterm-search tests/answers.rs::git_grep` |
| `spotlightFileKeysChecks` (E2ERunner) | 1 | unit | types the line's path and line into the terminal: `overterm-search tests/answers.rs::rows_and_words` |
| `spotlightFileKeysChecks` (E2ERunner) | 6 | kept | ⌥↩ and ⌘↩ close the overlay, the file opened in the app picked (stand-ins): `window_more::spotlight` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |
| `whyNothingShowsChecks` (E2ERunner) | 4 | kept | Files says it is searching, then nothing, a folder git can't list; All keeps the terminal row: `window_more::spotlight` |

<details><summary>The checks</summary>

- `spotlightScenario`: a tab · ⌘F opens the overlay · with the keyboard in its field · finds it in the terminal and in a file · it opens on All · ⇥: Files, and only files · Return on a line opens it in the editor, at that line · and the overlay closes · ending the terminal search · reopened after the editor had focus, the field takes the keyboard · file names match · Return on a file opens it · a needle can come in · the terminal row keeps the search, with the compact bar · a search starting gives the bar's field the keyboard · Esc in the bar gives the terminal the keyboard, and it stays there · Esc again, in the terminal, closes the bar · Escape closes the overlay
- `cutShortChecks`: All keeps 3 lines a file, and its Files chip says there are more · All's more row says so too · the Files tab reads wider, and ends with the refine row
- `searchAllTabsChecks`: another tab · split in two · the other tab's second pane prints it · All lists the pane that printed it · named by its tab and pane, with the line · the searched tab's own pane isn't one of them · Tabs shows them alone · ↩ selects that tab · focuses that pane · and searches there, with the bar · the first tab's search ended
- `searchFromTheEditorChecks`: an editor · Edit ▸ Search Terminal & Files… · Search Terminal & Files… carries ⌥⌘F · the note says meeting · the editor has the keyboard · from the editor it opens the overlay · with the editor's selection as the query · and the keyboard in its field
- `searchSwitchesChecks`: without Match Case the line is found · with Match Case it isn't · a regular expression finds the line · one git can't read says so · Whole Word leaves out a word that only starts so
- `spotlightFileKeysChecks`: ⌘F finds the line · ⌥↩ closes the overlay · and types the line's path and line into the terminal · an isolated run has stand-in apps · ⌘F finds the file · ⌘↩ opens the file in the app picked · and closes the overlay
- `type`: typeable character
- `whyNothingShowsChecks`: Files says it is searching while it looks · then that nothing matches · a folder git can't list says so · All has no such line: the terminal row is always there

</details>

## `searchResults` — 18 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `searchResultsScenario` (E2ERunner+SearchResults) | 18 | kept | ⌘F's results kept in the right slot's Search tab, every worktree by its branch, a pick opening the editor, Match Case and Refresh, closing gives the slot back: `window_more::search_results` |

<details><summary>The checks</summary>

- `searchResultsScenario`: a tab · the repository's two worktrees are listed · ⌘F can keep its results open · the overlay offers it · the overlay closes · the results take the right slot's Search tab, shown · with the overlay's query · this checkout first: its file, both lines · a line with the lines around it · every worktree, each by its branch, this one first · the feature worktree's own file among its files · the pane heads each worktree's group with its branch · the summary says how many and where · a result to pick · picking one opens it in the editor, at its line · and the list stays, as it was · Match Case and Refresh: the capitalised line drops out · closing it stops reading and gives the slot back

</details>

## `clipboard` — 36 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `clipboardScenario` (E2ERunner) | 8 | unit | a program's read asked first, the sheet showing what it gets, answered, asked again, Deny's empty reply, one meanwhile refused: `overterm-terminal src/pane/tests.rs::a_program_reads_the_clipboard_only_when_allowed` |
| `clipboardScenario` (E2ERunner) | 7 | unit | a paste that could run asks first, the sheet shows it, Cancel pastes nothing, asked again, Paste hands it over: `overterm-terminal src/pane/tests.rs::text_that_could_run_is_pasted_only_when_allowed`, `overterm-terminal src/questions.rs::what_would_be_pasted_is_to_be_seen` |
| `clipboardScenario` (E2ERunner) | 5 | kept | the run's own clipboard, only a click answers (no key), cat reads it, the keyboard back to the terminal: `window_more::clipboard` |
| `clipboardBackgroundChecks` (E2ERunner) | 15 | kept | a background tab's read kept and said in its pane's header, its tab marked, asked when looked at, refused in time: `window_more::clipboard` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `clipboardScenario`: an isolated run has its own clipboard · \(button): a program reading the clipboard asks first · \(button): the sheet shows what it would get · \(button): only a click allows it, no key does · \(button): answered · \(button): the program gets \(encoded.isEmpty ?  · a read asks again · Deny answers it · the program got only the empty reply · the paste meanwhile was refused, not queued · cat reads the terminal · a paste that could run commands asks first · the sheet shows the paste · only a click pastes it, no key does · Cancel answers · Cancel pastes nothing · asked again · Paste answers · the terminal has the keyboard back · Paste hands it over
- `clipboardBackgroundChecks`: a tab to ask from · a reader waits in this tab · a background tab's read is kept, said in its pane's header · with no sheet over the tab in front · and nothing answered yet · its tab is marked as waiting for you · looking at it asks · the header's word goes once asked · Allow answers it · the program gets the clipboard once you allowed it · another reader waits in this tab · unlooked at, it is refused in time · and its pane's header says so · its tab's mark went with it · looking at it shows the word, no sheet
- `type`: typeable character

</details>

## `clipboardHistory` — 34 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `clipboardHistoryScenario` (E2ERunner+ClipboardHistory) | 6 | unit | a copy kept, Overterm's own secret and a token's not, a concealed one kept marked: `overterm-clipboard tests/answers.rs::whether_a_copy_is_kept` |
| `clipboardHistoryScenario` (E2ERunner+ClipboardHistory) | 1 | unit | a key another app holds is said: `overterm-clipboard tests/answers.rs::how_an_item_is_said` |
| `clipboardHistoryScenario` (E2ERunner+ClipboardHistory) | 13 | kept | off by default with no key and no file, on: watched, its key and its 0600 file, turning off and deleting the history, the notice once; the desktop has no history yet: `window_more::clipboard_history` |
| `panelChecks` (E2ERunner+ClipboardHistory) | 1 | kept (window) | floating over other apps, without activating Overterm: `window_more::clipboard_history` |
| `panelChecks` (E2ERunner+ClipboardHistory) | 7 | kept | its key opens the panel, a pick pastes through the pane's paste, another app's paste copied or recorded, never posted: `window_more::clipboard_history` |
| `terminalCopyChecks` (E2ERunner+ClipboardHistory) | 1 | unit | and never kept: `overterm-clipboard tests/answers.rs::whether_a_copy_is_kept` |
| `terminalCopyChecks` (E2ERunner+ClipboardHistory) | 5 | kept | a pane's copy made and marked as Overterm's secret: `window_more::clipboard_history` |

<details><summary>The checks</summary>

- `clipboardHistoryScenario`: an isolated run's history watches its own clipboard · an isolated run's key is a recorder, never the system's · off by default: nothing watched, no key taken · and no file made · on: watched, its key taken · its file is made · 0600: no other user reads it · a copy is kept · Overterm's own secret isn't kept · a token's copy is said not kept · nor kept · a concealed copy is kept, marked · Overterm's own secret still isn't · turning it off offers to delete those kept · and deletes them · a key another app holds is said · once, as a notice · off: nothing watched, the key given back · deleting the history is offered · and deletes the file
- `panelChecks`: the panel's controller · its key opens the panel · floating over other apps, without activating Overterm · a pane to paste into · a pick pastes through the pane's own paste · into another app without Accessibility: copied and said · never posted · with it: the paste recorded, not posted
- `terminalCopyChecks`: a tab to copy from · its shell is up · a pane's copy is kept · the copy is made · marked as Overterm's secret · and never kept

</details>

## `blocks` — 91 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `blocksScenario` (E2ERunner) | 1 | unit | ⇧⌘C with nothing run says so: `overterm-blocks tests/answers.rs::what_is_said` |
| `blocksScenario` (E2ERunner) | 7 | unit | a command becomes a block, not failed, short output no rows, scrolled output its rows and the prompt none, a non-zero exit a failure with its code: `overterm-blocks tests/answers.rs::the_ledger`, `overterm-blocks src/ledger.rs::a_command_spans_the_rows_it_printed` |
| `blocksScenario` (E2ERunner) | 1 | unit | the directory the prompt shows is no block: `overterm-blocks tests/answers.rs::a_title_that_is_the_prompt` |
| `blocksScenario` (E2ERunner) | 1 | unit | its output reads back out of the rows: `overterm-blocks tests/answers.rs::each_commands_output` |
| `blocksScenario` (E2ERunner) | 13 | kept | the header, ⇧⌘C copying, ⌥⌘↓, Ask Why's sheet, the map, ⌘R: `window_more::blocks` |
| `agentRetitleChecks` (E2ERunner+AgentRetitle) | 2 | unit | its own titles open no block, its exit is its command's: `overterm-blocks tests/answers.rs::the_ledger` |
| `agentRetitleChecks` (E2ERunner+AgentRetitle) | 5 | kept | a program that retitles itself run as the pane's command: `window_more::blocks` |
| `nothingRecordedChecks` (E2ERunner+NothingRecorded) | 2 | unit | ⇧⌘C says sh still runs and why nothing is recorded, ⌘R briefly: `overterm-blocks tests/answers.rs::what_is_said` |
| `nothingRecordedChecks` (E2ERunner+NothingRecorded) | 4 | kept | a shell without integration run, shown and not recorded: `window_more::blocks` |
| `paneAccessibilityChecks` (E2ERunner+PaneAccessibility) | 3 | unit | its value the screen's text, its length the value's, no padding at its end: `overterm-terminal src/accessible.rs::a_line_is_its_characters_and_where_they_are`, `overterm-terminal src/accessible.rs::it_goes_as_far_as_the_cursor_and_tells_nothing_hidden` |
| `paneAccessibilityChecks` (E2ERunner+PaneAccessibility) | 5 | kept | a text area named by its tab, a selection read, a pane that printed secrets read scrubbed: `window_more::blocks` |
| `paneCommandsChecks` (E2ERunner+PaneCommands) | 2 | unit | three commands newest first, failures only: `overterm-blocks tests/answers.rs::the_list` |
| `paneCommandsChecks` (E2ERunner+PaneCommands) | 2 | unit | Copy Output: each command's own lines: `overterm-blocks tests/answers.rs::each_commands_output` |
| `paneCommandsChecks` (E2ERunner+PaneCommands) | 5 | kept | Jump, Rerun typed without running, the sheet on the window: `window_more::blocks` |
| `paneOutputChecks` (E2ERunner+PaneOutput) | 2 | unit | what the pane printed, opened and saved: `overterm-blocks tests/answers.rs::the_whole_output` |
| `paneOutputChecks` (E2ERunner+PaneOutput) | 10 | kept | Open Output in Editor read only in memory, Save Output As…, a pane with Terraform's secrets neither opened nor saved: `window_more::blocks` |
| `paneSignalChecks` (E2ERunner+PaneSignals) | 8 | kept | libghostty's selection binding, an unhealthy renderer and a key sequence said in the header: `window_more::blocks` |
| `scrollMapChecks` (E2ERunner+ScrollMap) | 1 | unit | the mark says its command and how it went: `overterm-blocks tests/answers.rs::what_is_said` |
| `scrollMapChecks` (E2ERunner+ScrollMap) | 5 | kept | the map dragged to the top and bottom, a failure's mark clicked: `window_more::blocks` |
| `secureInputChecks` (E2ERunner+SecureInput) | 11 | kept | a password prompt's lock in the header, Secure Keyboard Entry's menu item and switch: `window_more::blocks` |
| `type` (E2ERunner) | 1 | dropped | a helper's own check that a character can be typed by the Swift harness |

<details><summary>The checks</summary>

- `blocksScenario`: a pane · ⇧⌘C with nothing run says so · drawn in the header · the scrollbar is reported at all · the cell has a size · a command becomes a block · and the directory the prompt shows does not · that did not fail · short output has no rows to point at · ⇧⌘C copies that block's output · and the header says so · and nothing from before it · output that scrolls gets rows · and the prompt after it takes none of them · the map can place it · and its output reads back out of them · a non-zero exit is a failure · with its exit code in its detail · and ⌥⌘↓ finds it · the failed header's Ask Why opens the Ask Agent sheet · …asking why it failed, with its exit code · the map says its commands and the failure · ⌘R types the last command back
- `agentRetitleChecks`: a script that retitles itself · a tab for the retitling program · its shell is up · the program runs as the pane's command · and ends · its own titles open no block · its exit is its command's
- `nothingRecordedChecks`: a tab for a shell without integration · sh runs as the pane's command · what sh runs is shown · and not recorded · ⇧⌘C says sh is still running and why nothing in it is recorded · ⌘R then says it briefly
- `paneAccessibilityChecks`: the pane is an accessibility element, a text area · named by its tab · its value is the screen's text · its length is the value's · with no padding at its end · a selection is read · …within the value · a pane that printed secrets is read scrubbed
- `paneCommandsChecks`: the list has the pane's three commands, newest first · failures only: the one that failed · Copy Output of the first command: its own lines · the second's: its own, none of the failure's · Jump scrolls to it · Rerun types an older command back · and doesn't run it · the list's sheet is on the window · and closes
- `paneOutputChecks`: the marker is printed · Open Output in Editor opens a tab · holding what the pane printed · read only, in memory · the editor shows it · Save Output As… writes the file · with what the pane printed · said in the header · a pane that printed Terraform's secrets isn't opened · nor saved · and the header says why · nothing was written
- `paneSignalChecks`: a tab for libghostty's signals · something to select · a selection made by a binding shows the selection bar · an unhealthy renderer is said in the header · and goes once it recovers · a key sequence's first key is said · in words · and goes when the sequence ends
- `scrollMapChecks`: the map's pane has scrollback to drag through · a drag up the map takes the viewport to the top · and down it to the bottom · the failure has a mark · a click on a mark goes to its command · the mark says its command and how it went
- `secureInputChecks`: no lock on a pane typing nothing secret · a password prompt protects its pane (libghostty's SECURE_INPUT) · the header shows the lock · nothing is held with the keyboard outside Overterm's key window · answered, the pane is no longer protected · and the lock goes · Overterm ▸ Secure Keyboard Entry exists · it is off by default · choosing it turns the switch on, ticked · every focused pane shows the lock · choosing it again turns it off
- `type`: typeable character

</details>
