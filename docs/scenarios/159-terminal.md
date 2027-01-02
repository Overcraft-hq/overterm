# The terminal pane — the Swift scenarios' checks

Issue-tracker #159 (Ali). 10 scenarios, 291 checks. How to read and change this file: [README](README.md).

Sorted: kept 162 · kept (window) 0 · unit 119 · unit, to write 0 · dropped 10

## `terminal` — 14 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `terminal` (E2ERunner) | 1 | unit | check 1 (microphone, speech recognition): `overterm-bundle tests/bundle.rs::a_bundle_is_whole_and_signed` (both usage lines are written from `src/plist.rs`) |
| `terminal` (E2ERunner) | 2 | unit | checks 2–3: `overterm-terminal src/pane/tests.rs::a_pane_starts_the_shell` |
| `sshIntegrationChecks` (E2ERunner+SSH) | 3 | kept | `terminal.sshEnv`/`sshTerminfo` reaching Ghostty's config with the person's features, and a stand-in host sent the terminfo: `terminal::terminal` |
| `versionChecks` (E2ERunner) | 3 | unit | checks 1–3 (version, build number, commit in the bundle): `overterm-bundle tests/bundle.rs::a_bundle_is_whole_and_signed` |
| `versionChecks` (E2ERunner) | 3 | unit | checks 4–6 (About Overterm, its version, build and commit): `overterm-app src/menu_bar/tests.rs::about_says_the_version` |
| `versionChecks` (E2ERunner) | 1 | kept | check 7 (About without bringing the app forward): `terminal::terminal` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `terminal`: programs in it may ask for the microphone and speech recognition · a surface exists · shell reaches its prompt
- `sshIntegrationChecks`: the ssh settings reach Ghostty's config · and keep the user's other features · the stand-in host was sent xterm-ghostty's terminfo
- `versionChecks`: the app's version is the checkout's VERSION · its build number is a positive integer · it names the commit it was built from · the app menu has About Overterm · About Overterm shows the version and build · …and the commit it was built from · …without bringing the app forward
- `type`: typeable character

</details>

## `suspend` — 50 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `suspendScenario` (E2ERunner+Suspend) | 11 | unit | checks 1–11 (Suspend Tab stops every process, the cover, Resume, the job keeps the terminal): `overterm-app src/host/tests/info.rs::a_tab_is_suspended_and_goes_on`, `overterm-window src/tests/suspending.rs::nobody_hears_what_is_typed_over_it` |
| `suspendScenario` (E2ERunner+Suspend) | 7 | kept | checks 12–18 (the File menu's item, ticked, ⌘K's row): `terminal::suspend` |
| `suspendScenario` (E2ERunner+Suspend) | 6 | unit | checks 19–24 (Suspend Other Tabs asks, stops the others, the strip counts them, Resume All): `overterm-window src/tests/suspending.rs::the_others_are_suspended` |
| `suspendScenario` (E2ERunner+Suspend) | 2 | kept | checks 25–26 (a suspended pane closes with its processes): `terminal::suspend` |
| `paneInputLockChecks` (E2ERunner+PaneInputLock) | 13 | kept | Lock Pane Input: nothing of it in Rust yet; `terminal::suspend` |
| `suspendLeavesADaemon` (E2ERunner+Suspend) | 10 | kept | a setsid'd daemon with the pane's tag is left running by Suspend: `terminal::suspend` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `suspendScenario`: a tab · the shell is up · it runs · the menu offers Suspend Tab · Suspend Tab stops every process in it · the tab says so · a cover over the pane · still stopped a moment later · Resume Tab continues them · the cover goes · the job keeps the terminal · Suspend / Resume Tab is in the File menu, as a command · the menu item suspends the selected tab · its item is ticked while it is suspended · and resumes it · unticked again · Suspend / Resume Tab is in the File menu · ⌘K offers it, from the menu · a second tab · Suspend Other Tabs asks first · Suspend Other Tabs stops the others · and leaves this one · the strip counts them · Resume All carries them on · suspended again · a suspended pane closes with its processes
- `paneInputLockChecks`: a tab to lock · its shell is up · the pane's menu offers Lock Pane Input · Lock Pane Input locks it · its header says so · its header's lock button · a broadcast leaves it out · text typed for it is refused · and said · keys pressed in it are refused · nothing reached the shell · the header's lock unlocks · unlocked
- `suspendLeavesADaemon`: the second tab's shell is up · the daemon's script · a daemon starts in the tab · the daemon is the test's own, setsid'd · it carries the pane's tag · it isn't in the pane's set · left out as detached on purpose, its pty's child under it · Suspend Tab stops the tab's shell · and leaves the daemon and its pty's process running · Resume continues the shell
- `type`: typeable character

</details>

## `copyMode` — 30 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `copyModeScenario` (E2ERunner+CopyMode) | 29 | unit | `overterm-terminal src/pane/tests/copying.rs`: the line over the pane and where the cursor begins `::copy_mode_begins_at_the_prompt_and_says_what_its_keys_are`, the search `::copy_mode_finds_a_text_above`, the view held and back at the end `::copy_mode_holds_the_view_while_the_program_goes_on`, the copy, which is the pane's selection and so ⌘L's, `::what_copy_mode_selects_is_copied_and_it_is_left`, a wrapped line `::copy_mode_takes_a_wrapped_line_as_one`, a wide character `::copy_mode_takes_a_wide_character_whole`, ⌘A, a paste and the keys that reach no shell `::no_key_in_copy_mode_reaches_the_program`, a sensitive pane `::a_secret_panes_copy_is_marked_from_copy_mode`; the keys `src/copying/tests.rs`; the header's label `overterm-window src/tests/splits.rs::the_bar_says_that_a_pane_is_in_copy_mode` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `copyModeScenario`: a tab · its shell is up · Ghostty has said how far it scrolls · a clipboard · copy mode comes on · its header says so · and a line over the pane · the cursor begins on the prompt's row · the needle is typed on that line · the search finds it in the scrollback · v and e select words · ⌘L has it as the pane's selection · V takes whole lines · a command goes on running under it · the view is held · y copies and leaves · what was selected is on the clipboard · the view is back at the end · the header's label goes · a wrapped line is copied as one · a wide character is two cells · the word after it is where it is drawn · the wide row is found · ⌘A is refused · and copies nothing · Esc leaves · Esc copies nothing · no key and no paste reached the shell · a sensitive pane's copy is marked as a secret
- `type`: typeable character

</details>

## `imagePaste` — 9 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `imagePasteScenario` (E2ERunner+ImagePaste) | 9 | kept | ⌘V as ⌃V for an agent that reads the image: nothing in Rust yet; `terminal::image_paste` |

<details><summary>The checks</summary>

- `imagePasteScenario`: a pane · the shell is up · the agent has the keyboard · ⌘V is taken · the agent gets ⌃V, to read the image · a second pane · its shell is up · no agent there · so ⌘V is not turned into ⌃V

</details>

## `follow` — 19 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `follow` (E2ERunner) | 18 | kept | a tab following its agent into a worktree, attach and detach, agents' calls scoped there: `terminal::follow` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `follow`: a tab · starts on the shell's checkout · follows the agent into its worktree · and says so · the tree follows too · the agent's change is in the diff · the worktree list marks it · a commit in the agent's worktree clears the pane · main worktree listed · attaching pins it · and holds while the agent keeps working elsewhere · detaching follows the agent again · when the agent is gone, back to the shell's checkout · off screen, an agent's tf_ call is scoped to the worktree it moved to, at its first ask · and its k8s_ calls · its tab follows it there · on screen again, back to the shell's checkout · session keeps an attachment
- `type`: typeable character

</details>

## `link` — 7 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `linkScenario` (E2ERunner) | 4 | kept | checks 1–4 (the paths drawn, the window gives the press to the terminal): `terminal::link` |
| `linkScenario` (E2ERunner) | 2 | unit | checks 5–6 (⌘-click opens the file at its line, hovering reports the link): `overterm-terminal src/pane/tests.rs::a_link_is_marked_under_the_pointer_and_opened_with_the_key`, `overterm-app src/host/tests.rs::a_place_in_another_file_has_its_tab` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `linkScenario`: a tab · a surface · the paths are on screen · the window gives a press there to the terminal · ⌘-click opens the file in the editor, at that line · hovering a link reports it
- `type`: typeable character

</details>

## `keyboard` — 58 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `keyboardScenario` (E2ERunner+Keyboard) | 3 | unit | checks 6–8 (↓ → j in the file tree): `overterm-files src/tests/tree.rs::the_keys_walk_and_fold_it` |
| `keyboardScenario` (E2ERunner+Keyboard) | 3 | unit | checks 32–34 (F6, ⇧F6, a shut column passed over): `overterm-window src/tests/aside.rs::the_keyboard_goes_round_the_columns` |
| `keyboardScenario` (E2ERunner+Keyboard) | 1 | unit | check 37 (a key bound to Pin / Unpin is on its item): `overterm-app src/menu_bar/tests.rs::a_line_shows_the_key_the_person_chose` |
| `keyboardScenario` (E2ERunner+Keyboard) | 33 | kept | the rest (1–5, 9–31, 35–36, 38–40: the secondary text's contrast, the sidebar's key views over Overgit, Changes, Worktrees, Snippets, the Inbox's host, Pin's item): `terminal::keyboard` |
| `fileTreeKeyChecks` (E2ERunner+FileTreeKeys) | 17 | kept | the tree's own keys (Space and Quick Look, ⌥↩, F2, ⌘⌫): `terminal::keyboard` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `keyboardScenario`: the secondary text reads on the window (4.5:1) · a tab in the checkout · the sidebar changing leaves the keyboard in the terminal · Focus the Sidebar gives it the keyboard · the sidebar has a key view · ↓ picks the first row · → opens the folder · j moves down into it · m opens a file's menu — its right click's · ↩ opens the file in the editor · the sidebar's key view is the one asked · Esc gives the keyboard back to the terminal · ↓ from Commits stands on the commit · ↩ opens it in the right-hand pane · ↓ from Changes stands on its first file · an unstaged first row · m opens the row's menu — its right click's · ↩ opens its diff in the right-hand pane · Space stages it, and the keyboard goes on to the next file · c puts the keyboard in the commit message · Changes redrawn leaves the keyboard in the terminal · a clicked row takes the keyboard to the sidebar · ↓ from Worktrees stands on its first worktree · ← goes back to its title, the section closed · j stands on the first snippet · ↓ the next · k back · m opens a snippet's menu — its right click's · ↩ types it into the terminal, not run · Focus the Inbox gives it the keyboard · its own host, which reads J and K · F6: the next open column · ⇧F6: back · a closed column isn't opened for it · Pin / Unpin Tab has no key by default · its item carries the command's id · a key bound to it is on its item · the item pins the tab · reset, the item has no key again · Pin / Unpin Tab is a command
- `fileTreeKeyChecks`: with the terminal focused, the tree's key view hasn't the keyboard · README.md in the tree · a clicked row takes the keyboard to the tree · a row says its name, a folder whether it is open · Focus the File Tree opens Files, on a row, with the keyboard · Space is the tree's · Space shows the file in Quick Look · ↑ in the panel moves the tree · and the panel follows it · Space in the panel puts it away · nothing was typed for it · ⌥↩ is the tree's · and types the row's path into the terminal · F2 asks for a new name · ⌘⌫ asks before the Trash · and Cancel leaves the file where it was · with nothing picked a key does nothing
- `type`: typeable character

</details>

## `closeGrace` — 53 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `closeGraceScenario` (E2ERunner+CloseGrace) | 6 | unit | checks 2–7 (asks with End Now, says it runs on, leaves the strip, kept running): `overterm-window src/tests/closing.rs::what_runs_goes_on_for_half_a_minute`, `overterm-layout src/tests/closing.rs::the_question_says_what_is_true` |
| `closeGraceScenario` (E2ERunner+CloseGrace) | 6 | unit | checks 12–17 (Reopen Closed Tab: the same tab, in its island, the same process): `overterm-window src/tests/closing.rs::a_closed_tab_is_opened_again`, `overterm-layout src/tests/closing.rs::a_closed_tab_is_out_of_the_strip_and_comes_back_where_it_was`, `overterm-layout src/tests/closing.rs::its_island_goes_and_comes_back_with_it` |
| `closeGraceScenario` (E2ERunner+CloseGrace) | 2 | unit | checks 24–25 (End Now, the list's too): `overterm-window src/tests/closing.rs::a_tab_can_end_at_once` |
| `closeGraceScenario` (E2ERunner+CloseGrace) | 4 | unit | checks 28–31 (five kept, the oldest ended, the newest back first): `overterm-layout src/tests/closing.rs::only_so_many_run_on`, `overterm-layout src/tests/closing.rs::the_last_ten_ended_are_remembered` |
| `closeGraceScenario` (E2ERunner+CloseGrace) | 2 | unit | checks 32–33 (0 seconds closes as before): `overterm-window src/tests/closing.rs::a_closed_tab_runs_on_for_as_long_as_one_wants` |
| `closeGraceScenario` (E2ERunner+CloseGrace) | 2 | unit | checks 34–35 (the last tab's close names what ends with the window): `overterm-layout src/tests/closing.rs::a_windows_close_names_what_still_runs`, `overterm-window src/tests/closing.rs::the_last_shells_end_asks_for_what_runs_elsewhere` |
| `closeGraceScenario` (E2ERunner+CloseGrace) | 13 | kept | the rest (1, 8–11, 18–23, 26–27: the census and agents' calls while kept, the session leaving it out, its text drawn, the time running out, its shell's exit): `terminal::close_grace` |
| `busyTab` (E2ERunner+CloseGrace) | 2 | kept | `terminal::close_grace` |
| `closingTabsOfAnotherWindow` (E2ERunner+CloseGrace) | 3 | unit | checks 2–4 (a closed tab goes on in the window it moved to, and comes back there): `overterm-window src/tests/moving.rs::a_closed_tab_ends_in_the_window_it_went_to`, `overterm-layout src/tests/moving.rs::tabs_closed_a_moment_ago_go_with_the_last` |
| `closingTabsOfAnotherWindow` (E2ERunner+CloseGrace) | 4 | unit | checks 6–9 (the window's close and the quit name it): `overterm-window src/tests/closing.rs::closing_the_window_asks`, `overterm-window src/tests/closing.rs::the_window_may_go_with_what_runs_elsewhere`, `overterm-window src/tests/closing.rs::quitting_asks_once_for_every_window` |
| `closingTabsOfAnotherWindow` (E2ERunner+CloseGrace) | 2 | kept | checks 1, 5 (the windows opened): `terminal::close_grace` |
| `survivorOfAClosingTab` (E2ERunner+CloseGrace) | 1 | unit | check 3 (the sheet lists what outlives it): `overterm-activity src/survivors/tests.rs::what_keeps_running_is_told_from_what_the_shell_decides` |
| `survivorOfAClosingTab` (E2ERunner+CloseGrace) | 5 | kept | the rest (a real server placed with the tab, kept, stopped when the tab ends): `terminal::close_grace` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `closeGraceScenario`: a first tab · closing it asks · with End Now beside Close Tab · saying it runs on, and what brings it back · it leaves the strip at once · and is kept, running · nothing of it is closed yet · the census still has its pane · its agents' calls still find it · but what they ask is refused, not shown · a session saved now doesn't have it · its counter goes on · Reopen Closed Tab is offered · it brings back the same tab · in its island · the same process, still counting · …and typed into again · with its text on screen, no restored line · drawn · nobody's pane is selected but the first's · its time out, the process is gone · the chip with it · its pane is retired, its text kept to reopen · End Now ends it at once · and so does the list's · its program ended, the shell is at its prompt · its shell exiting ends it · six busy tabs · five are kept, the oldest ended · …its process too · the newest comes back first · 0 seconds: closing kills it, as before · at once · one tab is left · the last tab's close names what ends with the window
- `busyTab`: a tab for “\(name)” · “\(name)” runs
- `closingTabsOfAnotherWindow`: a second window · moving a window's last tab away closes it · the tab closed in it goes on in the other window · which brings it back · a third window · the window's close asks · naming the tab still running · the window closed, it is ended · the quit question names it
- `survivorOfAClosingTab`: a server that outlives its tab · the census places it with the tab · the sheet lists what outlives it · closed, it is still there to come back to · a ticked one isn't stopped at the press · but when the tab ends
- `type`: typeable character

</details>

## `scrollback` — 49 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `scrollbackScenario` (E2ERunner) | 5 | unit | checks 2–6 (the final save keeps the text, a restored pane shows it, printed once): `overterm-app src/session/tests.rs::what_was_printed_comes_back`, `overterm-app src/session/tests.rs::a_text_goes_with_the_last_that_names_it` |
| `scrollbackScenario` (E2ERunner) | 3 | kept | checks 1, 7–8 (the shell keeps its integration and says its folder): `terminal::scrollback` |
| `reopenClosedTabChecks` (E2ERunner+ReopenClosedTab) | 11 | unit | checks 4–14 (kept in memory, reopened selected, split as it was, its text said as such): `overterm-window src/tests/session.rs::a_closed_tab_opens_again_with_its_panes` |
| `reopenClosedTabChecks` (E2ERunner+ReopenClosedTab) | 5 | unit | checks 17–21 (Terraform's secrets not kept, a plain shell without the text): `overterm-window src/tests/session.rs::a_pane_with_terraforms_secrets_has_no_text`, `overterm-app src/session/tests.rs::what_terraform_keeps_secret_is_kept_nowhere` |
| `reopenClosedTabChecks` (E2ERunner+ReopenClosedTab) | 5 | kept | checks 1–3, 15–16 (the tabs and markers printed): `terminal::scrollback` |
| `scrollbackCrashCopyChecks` (E2ERunner) | 4 | unit | checks 1, 13, 14, 16 (the text with its colours, its time said, a closed pane's copy gone): `overterm-window src/tests/session.rs::a_text_keeps_its_colours_to_itself`, `overterm-app src/session/tests.rs::how_old_a_text_is`, `overterm-app src/session/tests.rs::a_text_goes_with_the_last_that_names_it` |
| `scrollbackCrashCopyChecks` (E2ERunner) | 1 | dropped | check 2 (Ghostty's dump deleted): the Swift app reads the screen through a dump file; Rust reads it from the terminal core |
| `scrollbackCrashCopyChecks` (E2ERunner) | 12 | kept | the rest (rounds write only changed panes, the crashed session's pane back zoomed at its size, a restored pane copied in its turn): `terminal::scrollback` |
| `exitClosesAReopenedPane` (E2ERunner+ReopenClosedTab) | 2 | kept | `terminal::scrollback` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `scrollbackScenario`: a tab · the final save keeps the pane's text · in a file · a restored tab · the new pane shows it · printed once: the file is gone · the shell still has its integration · and reports its directory
- `reopenClosedTabChecks`: a tab to close · the marker is printed · split in two · the closed tab is kept to reopen · Reopen Closed Tab is offered · with its shell pane's text, in memory · and no file yet · it reopens · it reopens, selected · split as it was · the stack is spent · its text printed again, said as such · in its folder · a live shell again · a second tab · its marker is printed · Terraform's secrets aren't kept · it reopens too · as a plain shell · without the text · nothing left of those two to reopen
- `scrollbackCrashCopyChecks`: the pane's text is read with its colours · and Ghostty's dump is deleted after · a split · a round writes the changed panes' copies · a round over unchanged panes writes nothing · the autosave's session · the session says its text is the autosave's copy · pointing at the copies · with the text size and the zoomed pane · the crashed session's tab · its pane comes back zoomed · at its text size · the text comes back, its time said · with its colours · a restored pane is copied in its turn · a closed pane's copy is deleted at the next save · the split closed again
- `exitClosesAReopenedPane`: exit closes a pane that came back with its text · and the last one's exit its tab
- `type`: typeable character

</details>

## `throughput` — 2 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `measureThroughput` (E2ERunner) | 1 | kept | `terminal::throughput` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `measureThroughput`: the window answers while \(name) floods it (< 400 ms)
- `type`: typeable character

</details>
