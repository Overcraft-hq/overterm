# Window, tabs, groups, splits, session — the Swift scenarios' checks

Issue-tracker #160 (Bahattin). 26 scenarios, 763 checks. How to read and change this file: [README](README.md).

Sorted: kept 318 · kept (window) 46 · unit 347 · unit, to write 0 · dropped 52

## `tabs` — 10 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `tabs` (E2ERunner) | 1 | unit | check 1 (OSC 7): `overterm-terminal src/pane/tests/shells.rs::a_shell_says_its_folder_the_title_and_has_a_bar_at_the_prompt` |
| `tabs` (E2ERunner) | 1 | kept | check 2 (the file tree follows the cd): `window::tabs` |
| `tabs` (E2ERunner) | 7 | unit | checks 3–9: `overterm-layout src/tests/tabs.rs::a_new_tab_goes_right_after_the_anchor_and_is_selected`, `overterm-layout src/tests/tabs.rs::next_goes_around_and_a_number_past_the_end_is_the_last`, `overterm-window src/tests/tabs.rs::a_new_tab_is_in_the_folder_of_the_one_in_front`, `overterm-window src/tests/tabs.rs::the_keys_step_over_the_tabs`, `overterm-window src/tests/tabs.rs::only_the_pane_in_front_is_shown_and_has_the_keyboard` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `tabs`: cd reaches the tab's working directory (OSC 7) · the file tree follows the cd · ⌘T opens a second tab · the new tab is selected · the new tab starts in the same directory · goto_tab 1 · next tab · next tab wraps · the selected tab's terminal has the keyboard
- `type`: typeable character

</details>

## `rename` — 6 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `rename` (E2ERunner) | 6 | unit | `overterm-window src/tests/tabs.rs::a_name_is_typed_in_its_place`, `overterm-window src/tests/strip.rs::two_presses_rename` |

<details><summary>The checks</summary>

- `rename`: a tab · Rename Tab… puts the keyboard in the name field · and it stays there · Return commits the name · editing ends · the keyboard goes back to the terminal

</details>

## `pin` — 10 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `pin` (E2ERunner) | 9 | unit | all but check 9: `overterm-layout src/tests/tabs.rs::pinned_tabs_stay_first`, `overterm-window src/tests/closing.rs::a_pinned_tab_says_how_it_closes`, `overterm-window src/tests/tabs.rs::a_pinned_tabs_name_is_asked_under_it`, `overterm-window src/tests/tabs.rs::a_tabs_menu_does_what_it_says` |
| `pin` (E2ERunner) | 1 | kept | check 9 (the Color submenu's swatches): `window::pin` |

<details><summary>The checks</summary>

- `pin`: two tabs · Pin Tab moves it first · ⌘W on a pinned tab does nothing · ⌘W on a pinned tab says why under it · a pinned tab's menu offers Rename Tab… · it opens a popover under the tab, not the in-place field · its name is taken · its menu offers Unpin, and Close is disabled · Color submenu has the swatches · Unpin restores it

</details>

## `close` — 9 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `close` (E2ERunner) | 8 | unit | `overterm-window src/tests/closing.rs::closing_a_tab_asks`, `overterm-window src/tests/closing.rs::a_shells_own_end_asks_nothing`, `overterm-window src/tests/closing.rs::closing_the_window_asks`, `overterm-layout src/tests/closing.rs::the_question_says_what_is_true` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `close`: Close Tab asks · and says the shell is idle · Cancel keeps the tab · Close Tab closes it · a running command is seen · the warning names the running tab · exit closes the tab without asking · closing the window asks
- `type`: typeable character

</details>

## `sessionGroups` — 7 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `sessionGroupsScenario` (E2ERunner+SessionGroups) | 7 | unit | `overterm-layout src/tests/groups.rs::restoring_two_islands_brings_both_back`, `overterm-layout src/tests/session.rs::any_window_comes_back`, `overterm-window src/tests/session.rs::a_stashed_island_comes_back_stashed` |

<details><summary>The checks</summary>

- `sessionGroupsScenario`: a tab · tab \(name) · two islands to save · the session reads back · both islands are saved · every tab comes back, each in its island · nothing vanished

</details>

## `fullScreen` — 13 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `fullScreenScenario` (E2ERunner+FullScreen) | 13 | kept (window) | full screen, the strip under the menu bar's band and the traffic lights: `window::full_screen` |

<details><summary>The checks</summary>

- `fullScreenScenario`: a strip · an isolated run's window keeps no frame · and opens at its own, whatever the user's says · the window goes full screen · nothing covers the strip · the strip is on screen, under the menu bar's band · and the tabs in it · the strip is the toolbar's one item · nothing is drawn behind it in full screen either · the strip takes the traffic lights' room · and comes back · and the strip is after the traffic lights again · the user's window frame untouched

</details>

## `closeKeys` — 11 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `closeKeysScenario` (E2ERunner+CloseKeys) | 4 | kept | ⌘W on a tab, an island's chip: `window::close_keys` |
| `ghosttyDefaultKeyChecks` (E2ERunner+CloseKeys) | 6 | kept | Ghostty's default keys in a pane (⌘N, the inspector, reload): `window::close_keys` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `closeKeysScenario`: a tab · tab \(name) · an island · ⌘W on \(label) asks to close it
- `ghosttyDefaultKeyChecks`: a tab for ⌘N · ⌘N in a pane opens a second window, with a tab of its own · and no tab here · closed, it leaves the list · Ghostty's inspector says it isn't part of Overterm · ⇧⌘,'s reload says it was done
- `type`: typeable character

</details>

## `layout` — 27 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `layout` (E2ERunner) | 4 | unit | checks 2–4, 12 (the sidebar's edge dragged, the terminal's and sidebar's minimums, the strip as high as the title bar): `overterm-window src/tests/sidebar.rs::the_edge_is_dragged`, `overterm-window src/tests/aside.rs::the_terminal_keeps_eighty_columns`, `overterm-layout src/tests/sidebar.rs::a_width_that_can_be_read_beside_what_is_there`, `overterm-window src/tests/strip.rs::the_strip_is_as_high_as_the_title_bar` |
| `layout` (E2ERunner) | 4 | kept (window) | checks 16, 18–20 (nothing behind the strip, its empty space moves and zooms the window): the title bar's own hit-testing; `window::layout` |
| `layout` (E2ERunner) | 12 | kept | the rest (the rail's panels, the columns as cards and their gaps and insets, tab and island heights, the What's New chip): `window::layout` |
| `realKeysAreKeptOut` (E2ERealKeys) | 4 | dropped | the Swift harness's guard that the person's keyboard never reaches a run |
| `rightSlotDrags` (E2ERunner+RightSlot) | 2 | unit | `overterm-window src/tests/aside.rs::its_edge_is_dragged` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `layout`: sidebar · the sidebar divider drags from 3 pt off the line · the terminal keeps its minimum · the sidebar's minimum holds the rail and a readable panel · every panel in the rail can be the one showing · every column is a card · and they are \(Int(CardColumn.gap)) pt apart · the cards are inset from the window on every side · the changes pane's column is laid out · a column opening beyond a shut one keeps the gap · and the window's inset is unchanged · the strip is as tall as the traffic lights' row · a loose tab is a card's height · a group's island is the same height as a tab · the What's New chip is in the strip for these · nothing is drawn behind the strip · the strip has empty space between its tabs and its chips · the strip's empty space \(Int(fraction * 100))% along moves the window and zooms it · and a double-click on it zooms the window · the strip's empty space is the drag area at all
- `realKeysAreKeptOut`: a key to press · the keyboard's key · a key of the keyboard's never reaches the run · the run's own does
- `rightSlotDrags`: \(what): the right slot is open · \(what): the right card widens by its divider
- `type`: typeable character

</details>

## `session` — 34 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `session` (E2ERunner) | 8 | unit | checks 1–8 (tabs, pins, selection, folders, splits and sizes come back): `overterm-window src/tests/session.rs::a_window_comes_back`, `overterm-app src/session/tests.rs::the_app_starts_with_what_was_open`, `overterm-layout src/tests/session.rs::any_window_comes_back` |
| `session` (E2ERunner) | 3 | kept | checks 9–11 (autosaved as it changes, also while another tab keeps changing): `window::session` |
| `editorSessionChecks` (E2ERunner+EditorSession) | 8 | unit | checks 2–4, 6–9, 11 (the editor's files saved and back, the one showing, its caret, the column): `overterm-app src/session/tests.rs::files_come_back_where_they_were`, `overterm-app src/session/tests.rs::windows_and_their_files_come_back` |
| `editorSessionChecks` (E2ERunner+EditorSession) | 7 | kept | checks 1, 5, 10, 12–15 (paths only, the others not read, a gone file said in the bar): `window::session` |
| `resumedAgents` (E2ERunner) | 8 | kept | each agent tab resuming its own conversation: `window::session` |

<details><summary>The checks</summary>

- `session`: every saved tab restored · pinned first, with its colour and name · the selection is restored · each in its directory · the split tab's two panes come back · each pane in its own directory · the saved pane has the keyboard · at the saved size · a change is autosaved · with the panes · a change is saved while another tab keeps changing
- `editorSessionChecks`: an editor · the editor's open files are saved with the session · with the one showing · and the editor open · paths only — an unsaved edit is written nowhere · the editor's part of the session · the files come back, a gone one left out · the one that showed shows · its caret where it was · the others are named, not read · the editor's column opens again · a file gone from disk is said, not an error · the bar says it on screen · an unread file is read when shown · its OK puts the bar away
- `resumedAgents`: a Claude tab resumes its own conversation · and the other Claude in the same folder its own, not the newest · the split's panes come back · its first pane resumes Claude's conversation · its second pane resumes its own agent · each pane keeps what it resumes for the next save · an older file's agent tab resumes its last conversation · nothing was typed into a shell

</details>

## `windows` — 38 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `windowsScenario` (E2ERunner+Windows) | 6 | unit | checks 1–4, 8–9 (the session's windows back, each its tabs and folders, saved in its part): `overterm-layout src/tests/session.rs::windows_are_one_file`, `overterm-layout src/tests/session.rs::any_window_comes_back`, `overterm-app src/session/tests.rs::windows_come_back_where_they_were` |
| `windowsScenario` (E2ERunner+Windows) | 1 | unit | check 13 (not on top of another window): `overterm-layout src/screens.rs::windows_opened_from_each_other_never_hide_one_another` |
| `windowsScenario` (E2ERunner+Windows) | 2 | unit | checks 16–17 (the Inbox lists another window's tab): `overterm-inbox src/tests.rs::a_tab_of_another_window` |
| `windowsScenario` (E2ERunner+Windows) | 4 | unit | checks 19–22 (a closed window leaves the list and the session): `overterm-window src/tests/session.rs::the_app_hears_of_a_window_that_goes`, `overterm-app src/host/tests/closing.rs::each_window_knows_of_the_others` |
| `windowsScenario` (E2ERunner+Windows) | 9 | kept | the rest (each window's slot and theme, New Window's tab and place, the app's count, a notification opening its window): `window::windows` |
| `moveChecks` (E2ERunner+Windows) | 15 | unit | all but check 6: `overterm-window src/tests/moving.rs::a_tab_gets_a_window_of_its_own`, `overterm-window src/tests/moving.rs::an_island_goes_with_all_its_tabs`, `overterm-window src/tests/moving.rs::the_last_tab_takes_its_window_with_it`, `overterm-window src/tests/moving.rs::the_menu_says_why_it_cant_go`, `overterm-app src/host/tests/moving.rs::a_shell_goes_on_where_it_goes`, `overterm-layout src/tests/moving.rs::a_tab_goes_to_another_window` |
| `moveChecks` (E2ERunner+Windows) | 1 | kept | check 6 (the session says where it went): `window::windows` |

<details><summary>The checks</summary>

- `windowsScenario`: the session's second window is back · the first window is the file's first · the second has its own tabs, its selection kept · each in its directory · each window its own slot · each window its own theme · and its own window · the second window's change is saved in its part · the first window stays at the top level · New Window opens a third window · with one tab, in no island · in the lowest free slot · not on top of another window · and saved too · the app's count is every window's · the first window's Inbox lists the second window's tab · which belongs to the second window · its notification opens it in its own window · a closed window leaves the list · and the session file · closing the last other window leaves one · and a session file of one window
- `moveChecks`: a window's only tab can't move to a new one · the tab menu offers the moves · the tab left its window · and is the other's, selected · its pane the same, running, in the other window · the session says where it went · Move Tab to New Window opens one · Move Tab to New Window opens one, the tab in it · its pane still running there · and the window it left keeps the rest · an island made · Move Group to New Window opens one · Move Group to New Window takes the island · and leaves it nowhere else · a window left empty closes · its tab now loose in the other

</details>

## `attention` — 29 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `attention` (E2ERunner) | 8 | unit | checks 2–6, 10–12 (progress, done out of sight, waiting with the agent's text, failed): `overterm-layout src/tests/activity.rs::work_is_followed_while_you_look_too`, `overterm-layout src/tests/activity.rs::finishing_out_of_sight_marks_done`, `overterm-layout src/tests/activity.rs::a_notification_carries_its_text`, `overterm-layout src/tests/activity.rs::marks_only_go_up_until_seen`, `overterm-layout src/tests/activity.rs::failures` |
| `attention` (E2ERunner) | 1 | unit | check 14 (no real notification from an isolated run): `overterm-notify src/macos/tests.rs::outside_a_bundle_the_center_is_left_alone` |
| `attention` (E2ERunner) | 5 | kept | checks 1, 7–9, 13 (what VoiceOver is told, the Dock badge): `window::attention` |
| `bellAndLongCommandSettings` (E2ERunner) | 4 | unit | `overterm-layout src/tests/activity.rs::what_is_long_and_what_a_bell_does_are_the_settings`, `overterm-layout src/tests/activity.rs::a_bell_in_the_background_marks_once` |
| `keepAwakeChecks` (E2ERunner) | 9 | kept | an agent's turn keeping the Mac awake: nothing of it in Rust yet; `window::attention` |
| `stripSaysMark` (E2ERunner+StripAccessibility) | 1 | kept | the strip's accessibility words: `window::attention` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `attention`: a tab · working: progress starts · starting work is not a mark · done: work finished out of sight · waiting: the agent's notification raises the mark · with the agent's text · VoiceOver is told the tab needs you · finishing is not said · never the agent's own words · a lesser signal doesn't hide that it wants you · failed: error progress · and that it failed · the Dock badge counts marked tabs · no real notification from an isolated run
- `bellAndLongCommandSettings`: a tab for the bell · terminal.bell sound: a bell out of sight doesn't mark the tab · by default a bell out of sight marks it waiting · a 2 s command is news once the threshold is 1 s
- `keepAwakeChecks`: a plain shell's progress keeps nothing awake · an agent's turn keeps the Mac awake · Activity's Preventing Sleep reads it on Overterm's row · waiting on you gives it back · the next turn takes it again · the setting off gives it back · and on takes it again · closing the tab gives it back · and the system has it no more
- `stripSaysMark`: the strip says the tab \(words)
- `type`: typeable character

</details>

## `tabSigns` — 61 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `tabSignsScenario` (E2ERunner+TabSigns) | 2 | kept | `window::tab_signs` |
| `historyChecks` (E2ERunner+TabSigns) | 8 | unit | checks 1–8 (Back and Forward over tabs and panes, a closed tab skipped): `overterm-layout src/tests/closing.rs::back_and_forward`, `overterm-layout src/tests/closing.rs::closed_places_are_passed_over`, `overterm-layout src/tests/closing.rs::a_closed_pane_is_its_tab`, `overterm-window src/tests/tabs.rs::back_and_forward_over_the_tabs` |
| `historyChecks` (E2ERunner+TabSigns) | 1 | kept | check 9 (from a page, Back is the tab it covers): `window::tab_signs` |
| `muteChecks` (E2ERunner+TabSigns) | 3 | unit | checks 2, 10–11 (muted says nothing; Mark as Unread): `overterm-app src/notices/tests.rs::a_muted_tab_and_a_closed_one_say_nothing`, `overterm-layout src/tests/activity.rs::mark_as_unread_puts_back_what_you_looked_at`, `overterm-layout src/tests/activity.rs::mark_as_unread_is_a_plain_mark_once_the_tab_moved_on` |
| `muteChecks` (E2ERunner+TabSigns) | 9 | kept | the rest (the menus, the Dock count, VoiceOver, the session, the chip's count): `window::tab_signs` |
| `progressChecks` (E2ERunner+TabSigns) | 4 | unit | `overterm-layout src/tests/activity.rs::a_percentage_comes_and_goes_with_the_work` |
| `questionChecks` (E2ERunner+TabSigns) | 7 | unit | checks 1–3, 5–7, 12 (a waiting tab shows its question, a rename stands, answered the title is back): `overterm-layout src/tests/activity.rs::a_waiting_tab_shows_its_question`, `overterm-layout src/tests/names.rs::a_name_given_by_hand_stays_and_is_not_said_twice` |
| `questionChecks` (E2ERunner+TabSigns) | 5 | kept | checks 4, 8–11 (Tab Peek's card, presenting, the setting off and on): `window::tab_signs` |
| `soundChecks` (E2ERunner+TabSigns) | 3 | kept | a notification's sound by kind: `window::tab_signs` |
| `tileChecks` (E2ERunner+TabSigns) | 5 | unit | `overterm-layout src/tests/tiles.rs::programs_by_their_command`, `overterm-layout src/tests/tiles.rs::two_tiles_at_most_and_a_shell_only_alone`, `overterm-window src/tests/tabs.rs::what_a_tab_runs_is_its_icon` |
| `hoverChecks` (E2ERunner+TabSigns) | 13 | unit | `overterm-window src/tests/hover.rs::it_comes_when_the_pointer_rests`, `overterm-window src/tests/hover.rs::it_is_in_nobodys_way`, `overterm-window src/tests/hover.rs::each_pane_with_what_runs_and_where`, `overterm-window src/tests/hover.rs::what_it_asks_is_said_whole` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `tabSignsScenario`: a tab · a second tab
- `historyChecks`: two panes · the jump goes to the tab that needs you · Back returns to the tab and pane you were in · then to the other pane · Forward goes on again · a third tab · the third tab closes · a closed tab is skipped · from a page, Back is the tab it covers
- `muteChecks`: the tab's menu mutes it · muted: no notification, no announcement · nor a Dock count · its mark stays · VoiceOver says it is muted · the session keeps it · the chip still counts it, by its mark now · and unmutes it · counted again · Mark as Unread brings the mark back · the tab you are in can be marked for later · the File menu carries both
- `progressChecks`: a program's percentage reaches its tab · without a number the bar sweeps · and fills again with one · gone when it ends
- `questionChecks`: before it asks, its title · a waiting tab shows its question · the title stays in the tooltip · Tab Peek's card says it too · a waiting tab can be renamed · a new question leaves the rename alone · renamed, it asks again · presenting, no question is shown · and it is back after · switched off, the title stays · on again, the question is back · answered, the title is back
- `soundChecks`: a waiting tab's notification has its own sound · a finished one's is silent, as picked · with sounds off, none
- `tileChecks`: at the prompt, a shell's · a pager's glyph while it runs · two tiles for two programs · one again when one ends · and the shell's again
- `hoverChecks`: the tab's view · no card at once · a pointer passing over shows none · resting on a tab shows its card · each pane's program is on it · running, and since when · it says each pane's folder · the keyboard stays where it was · the pointer goes through it · no plain tooltip beside it · it is under the tab · a question coming in is on it · gone as the pointer leaves
- `type`: typeable character

</details>

## `marks` — 4 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `marks` (E2ERunner) | 4 | kept (window) | a picture of the strip with the four marks: `window::marks` |

<details><summary>The checks</summary>

- `marks`: working · waiting · failed · done

</details>

## `reorder` — 29 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `reorder` (E2ERunner) | 16 | unit | checks 5–6, 9, 11, 13–18, 22–24, 26–28 (where a drag puts a tab or an island, a wobble is a click): `overterm-window src/tests/strip.rs::a_drag_moves_a_tab`, `overterm-window src/tests/strip.rs::a_press_and_its_release_select`, `overterm-layout src/tests/tabs.rs::a_dragged_tab_goes_after_the_middles_it_passed`, `overterm-layout src/tests/tabs.rs::a_dragged_tab_stays_in_its_part`, `overterm-layout src/tests/groups.rs::an_island_dragged_right_goes_past_its_neighbours`, `overterm-layout src/tests/groups.rs::a_tab_dragged_inside_its_island_changes_places_there`, `overterm-window src/tests/islands.rs::a_tab_is_dragged_into_an_island_and_out` |
| `reorder` (E2ERunner) | 9 | kept (window) | checks 1, 3–4, 8, 10, 12, 19, 25, 29 (a press on a tab never moves the window, in full screen too): the title bar's own hit-testing; `window::reorder` |
| `reorder` (E2ERunner) | 1 | dropped | check 7 (a tab's × its own button over the press view): AppKit's workaround |
| `reorder` (E2ERunner) | 3 | kept | checks 2, 20–21 (the tabs and islands made): `window::reorder` |

<details><summary>The checks</summary>

- `reorder`: full screen first · a tab · tab frames are reported · a press on tab \(tab.title) (dx \(Int(dx))) doesn't hit the window-drag area · the dragged tab follows the pointer · and is let go with the press · a tab's × is its own button, over the press view · points · a hand's drag reorders too · and doesn't move the window · dragging A past C's middle moves it after C · the window didn't move · the dragged tab is selected · dragging to the front puts it first · without flip-flopping on the way · an unpinned tab can't be dragged into the pinned group · a click with a wobble is not a drag · a click selects the tab · a press on a loose tab doesn't move the window · two islands · two islands and a loose tab · an island dragged right goes past the next one · and left, back to the front · a tab dragged inside its island changes places there · a press on a tab in an island doesn't move the window · a tab dragged out of its island passes through the next · its copy follows the pointer the whole way · and it lands at the end, in no island · nor a press on its chip

</details>

## `info` — 52 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `info` (E2ERunner) | 3 | unit | checks 4–6 (the background job under its shell, not the other tab's): `overterm-app src/host/tests/info.rs::what_runs_in_a_tab_is_found` |
| `info` (E2ERunner) | 5 | unit | checks 8, 13–16 (a password on a command line masked): `overterm-masking src/tests.rs::a_credential_is_known_by_the_name_before_it` |
| `info` (E2ERunner) | 2 | unit | checks 12, 21 (listening makes it a server): `overterm-layout src/tests/tiles.rs::listening_makes_a_server` |
| `info` (E2ERunner) | 2 | unit | checks 18–19 (closing it stops its reads): `overterm-info src/tests.rs::its_tab_is_read_while_it_is_there` |
| `info` (E2ERunner) | 20 | kept | the rest (Tab Info over a real server: memory, ports, the pill, a minimized window not read, each pane's CPU): `window::info` |
| `backgroundTabCPU` (E2ERunner) | 6 | kept | `window::info` |
| `pillFreeChecks` (E2ERunner+PortPill) | 11 | kept | Free… on a pill over real processes: `window::info` |
| `pillOpenChecks` (E2ERunner+PortPill) | 2 | kept | `window::info` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `info`: a dev server starts in the tab · the popover opens · a model · its background job is listed · under its shell · the other tab's job is not · memory is shown, as Activity Monitor counts it · the server's tooltip masks the password on its command line · the location is the tab's directory · its listening port is shown · and so is the tab's, for the pane header · which makes it a server · a command with a password in it is listed masked · its row's tooltip shows it masked · and no tooltip holds the password · nor a part of the one with a space in it · the perl's pid · closing it stops the refresh · and its reads, the census back to the window's light tick · a server started in a tab that isn't selected shows on its pill · which makes that tab a server, never selected · opened where it listens · a minimized window wants no light tick · its tabs aren't read while it is minimized · and are read again as it comes back · a second tab · a busy loop in the first pane · and one in its neighbour · Split Right makes a second pane · Tab Info on the split tab · a group a pane, each with its own busy loop · both panes' busy loops read their CPU
- `backgroundTabCPU`: the other tab · a tab that isn't selected has its CPU measured at every refresh · Tab Info's Total has the tab's CPU strip, its newest cell busy · and its memory strip beside it, the tab's footprint from the same ring · Tab Info opens on the other tab, with its busy loop · the busy loop stops when told
- `pillFreeChecks`: Free… on a background job's pill asks first, naming it · with the command it equals · Cancel leaves it running, its pill still there · the button stops it · and its pill goes · saying the port is free · a foreground server shows on its pill · Free… on the pane's foreground job asks to interrupt it · Cancel leaves it running · ⌃C typed into the pane ends it · saying that port is free too
- `pillOpenChecks`: a pill's Open goes through openLink: the default browser, as Settings ▸ Browser says · and the browser column when it says local links open here
- `type`: typeable character

</details>

## `cleanup` — 15 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `cleanupScenario` (E2ERunner) | 2 | unit | checks 1–2 (which are merged, and why): `overterm-tasks tests/finish.rs::what_keeps_a_merged_worktree_is_said` |
| `cleanupScenario` (E2ERunner) | 3 | unit | checks 11–13 (the merged worktrees and their branches removed, the rest kept): `overterm-tasks tests/finish.rs::what_a_worktree_leaves_behind_goes_in_order` |
| `cleanupScenario` (E2ERunner) | 9 | kept | the rest (Clean Up's questions, a process stopped by its identity, the list updating): `window::cleanup` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `cleanupScenario`: the merged ones are marked — not the open one, nor one with unpushed commits · and say why · Clean Up asks first · listing the two it will remove · and why the others stay · not the unmerged one · one kept for what runs in it lists its processes · and offers to stop them and remove it, unticked · stopping is asked again, each process listed · the process is stopped by its identity and the worktree removed · removes the merged worktrees · and their branches · keeps the rest · the list updates
- `type`: typeable character

</details>

## `splits` — 103 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `splitsScenario` (E2ERunner) | 17 | unit | checks 2–4, 12–14, 19–29 (new splits, moving between them, resize, equalize, the divider, zoom, exit and ⌘W): `overterm-layout src/tests/splits.rs::inserting_keeps_the_reading_order`, `overterm-layout src/tests/splits.rs::the_layout_shares_the_space`, `overterm-layout src/tests/splits.rs::neighbours_by_side`, `overterm-layout src/tests/splits.rs::equal_counts_the_panes_along_the_axis`, `overterm-layout src/tests/splits.rs::resizing_moves_the_nearest_divider_on_that_axis`, `overterm-window src/tests/splits.rs::a_line_is_dragged_from_where_it_is_held`, `overterm-window src/tests/splits.rs::zoomed_a_pane_is_alone`, `overterm-window src/tests/splits.rs::a_shell_that_ends_takes_only_its_pane`, `overterm-window src/tests/splits.rs::an_idle_pane_closes_unasked` |
| `splitsScenario` (E2ERunner) | 12 | kept | checks 1, 5–11, 15–18 (Tab Info per pane, dimmed panes, each pane's header): `window::splits` |
| `bridgeInSocketWalkCheck` (E2ERunner+PaneTTY) | 2 | dropped | the Swift bridge's NWListener, which a socket walk missed; the Rust bridge is a plain socket |
| `paneLayoutChecks` (E2ERunner+PaneLayout) | 17 | unit | `overterm-layout src/tests/splits.rs::two_panes_trade_places_and_the_shape_stays`, `overterm-layout src/tests/splits.rs::rotating_turns_the_split_right_around_the_pane`, `overterm-window src/tests/splits.rs::a_pane_moves_to_a_tab_of_its_own`, `overterm-window src/tests/splits.rs::the_menu_of_a_pane` |
| `paneMenuChecks` (E2ERunner+PaneMenu) | 6 | unit | all but check 5: `overterm-window src/tests/splits.rs::the_menu_of_a_pane`, `overterm-window src/tests/splits.rs::a_keys_own_pane_is_the_one_it_is_pressed_in` |
| `paneMenuChecks` (E2ERunner+PaneMenu) | 1 | kept | check 5 (a ⌃-click opens it too): `window::splits` |
| `paneNameChecks` (E2ERunner+PaneName) | 9 | unit | all but check 9: `overterm-window src/tests/splits.rs::a_pane_is_given_a_name`, `overterm-window src/tests/splits.rs::the_best_fit_goes_along_the_longer_side` |
| `paneNameChecks` (E2ERunner+PaneName) | 1 | kept | check 9 (the session keeps it): `window::splits` |
| `paneTTYChecks` (E2ERunner+PaneTTY) | 7 | kept | each pane's pty paired with its login in the census: `window::splits` |
| `follow` (E2ERunner) | 17 | dropped | the same checks as the terminal file's; asked once there (`terminal::follow`) |
| `terminal` (E2ERunner) | 3 | dropped | the same checks as the terminal file's; asked once there (`terminal::terminal`) |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |
| `sshIntegrationChecks` (E2ERunner+SSH) | 3 | dropped | the same checks as the terminal file's; asked once there (`terminal::terminal`) |
| `versionChecks` (E2ERunner) | 7 | dropped | the same checks as the terminal file's; asked once there (`terminal::terminal`) |

<details><summary>The checks</summary>

- `splitsScenario`: a tab · Split Right makes a second pane · the new pane has the keyboard · side by side, half each · Tab Info lists every pane's processes · a group a pane, each pane's job in its own · and measures every pane's CPU · Tab Info opens · the busy loops stop when told · its port is the right pane's · not the left one's · Ghostty's new_split makes a third · below the second · goto_split moves the keyboard · unfocused panes are dimmed · every pane has a header · directly above its terminal, full width · a zoomed pane leaves one header · resize_split moves the divider · equalize_splits evens it out · the divider drags · zoom shows the pane alone, under its header · and back · exit closes only its pane · and the tab stays · ⌘W closes the focused pane · the last pane fills the tab again · and has the keyboard · a late close of a gone pane leaves the tab
- `bridgeInSocketWalkCheck`: the bridge listens · the socket walk lists the MCP bridge's NWListener (3.5, 3.11)
- `paneLayoutChecks`: a tab for the layout · not offered on a single pane · a second pane · offered on a split · the right pane prints · Swap with Next Pane: they trade places · the keyboard stays with the pane · Rotate Split: stacked now · each the host's full width · and back side by side · Move Pane to New Tab gives it a tab · Move Pane to New Tab: a tab of its own · selected, with the keyboard · the old tab keeps the other pane, whole · its shell and text came with it · and it still runs · not offered once nothing is split
- `paneMenuChecks`: a plain click opens no menu · a right press opens the pane's menu · the pane under the pointer takes the keyboard · Copy is greyed with nothing selected, Zoom is offered in a split · a ⌃-click opens it too · its Zoom Pane zooms the pane it was opened on · and unzooms
- `paneNameChecks`: a tab to name a pane in · Split Best Fit: a second pane · Split Best Fit: along the longer side · Rename Pane opens · Rename Pane: under its header · its header says the name · the other's doesn't · the popover is gone, the keyboard back in the pane · the session keeps it · an empty name: what runs again
- `paneTTYChecks`: two panes for the tty spike · each pane's pty is named, once its login is paired (7.10, 1) · two panes, two ptys · and the census's context carries them · each pane's members are the same through its tty as through its paired login (7.10, 3) · the login and its shell carry the pane's terminal (7.10, 2) · a process that called setsid drops off the tty and is found by the tree (7.10, 4)
- `follow`: starts on the shell's checkout · follows the agent into its worktree · and says so · the tree follows too · the agent's change is in the diff · the worktree list marks it · a commit in the agent's worktree clears the pane · main worktree listed · attaching pins it · and holds while the agent keeps working elsewhere · detaching follows the agent again · when the agent is gone, back to the shell's checkout · off screen, an agent's tf_ call is scoped to the worktree it moved to, at its first ask · and its k8s_ calls · its tab follows it there · on screen again, back to the shell's checkout · session keeps an attachment
- `terminal`: programs in it may ask for the microphone and speech recognition · a surface exists · shell reaches its prompt
- `type`: typeable character
- `sshIntegrationChecks`: the ssh settings reach Ghostty's config · and keep the user's other features · the stand-in host was sent xterm-ghostty's terminfo
- `versionChecks`: the app's version is the checkout's VERSION · its build number is a positive integer · it names the commit it was built from · the app menu has About Overterm · About Overterm shows the version and build · …and the commit it was built from · …without bringing the app forward

</details>

## `peek` — 29 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `peekScenario` (E2ERunner) | 11 | unit | checks 5–8, 10–11, 13, 15–18 (cards for every tab, nothing resized, keys and Return): `overterm-window src/tests/peek.rs::a_tab_is_gone_to_by_the_keys`, `overterm-window src/tests/peek.rs::nothing_is_resized`, `overterm-layout src/peek.rs::every_tab_has_a_card_and_none_lies_on_another`, `overterm-layout src/peek.rs::a_key_goes_to_the_next_card` |
| `peekScenario` (E2ERunner) | 1 | dropped | check 14 (the column clips what hangs out): AppKit's views stopped clipping in macOS 14 |
| `peekScenario` (E2ERunner) | 10 | kept | checks 1–4, 9, 12, 19–22 (every host shown and back, opened again, Esc without the keyboard): `window::peek` |
| `reduceMotionChecks` (E2ERunner+ReduceMotion) | 7 | kept | Reduce Motion: nothing of it in Rust yet; `window::peek` |

<details><summary>The checks</summary>

- `peekScenario`: a tab · a second tab · a split tab to preview · a third tab · ⇧⌘E opens the peek · it has the keyboard · every tab gets a card · the selected tab is highlighted · every host is scaled into its card · no terminal is resized by the peek · and no pane's frame moved · every tab is showing, not just the selected one · the cards stay inside the terminal column · so the column clips what hangs out of it · there is a card to the left · an arrow key moves the highlight · Return goes to that tab · with the keyboard · and the other tabs go back to sleep · every host back where it was · it opens again · Esc closes it even when it lost the keyboard
- `reduceMotionChecks`: the override stands in for the system · Tab Peek opens · in one step: no host is animating to its card · every host already in its card · and closes in one step: nothing left settling · every host back where it was at once · with no animation left on them

</details>

## `peekFilter` — 24 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `peekFilterScenario` (E2ERunner+PeekFilter) | 13 | unit | checks 10–22 (the filter, an agent answered from its card): `overterm-window src/tests/peek.rs::what_is_typed_finds`, `overterm-window src/tests/peek.rs::an_agent_is_answered_there` |
| `peekFilterScenario` (E2ERunner+PeekFilter) | 10 | kept | checks 1–9, 23 (stashed and collapsed islands' tabs left out, focus, Esc closes): `window::peek_filter` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `peekFilterScenario`: a tab · tab \(name) · two islands · every tab of the strip gets a card · a stashed island's tabs get no card · nor are their terminals shown · nor a collapsed island's: the strip shows its chip alone · while focusing, only the focused island's tabs · open on all four · what is typed is the filter · the cards it doesn't find stay in place · only the one it finds is reached · and it is highlighted · ⌫ takes a character off · Esc clears the filter first · it finds by the agent too · 1 picks the first card found · the agent asks · the waiting card has its question's answers · a card that asks nothing has none · the card offers it no more · and the peek stays open for the rest · Esc with nothing typed closes it
- `type`: typeable character

</details>

## `quitWhenDone` — 28 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `quitWhenDoneScenario` (E2ERunner+QuitWhenDone) | 25 | kept | Quit When Agents Finish: nothing of it in Rust yet; `window::quit_when_done` |
| `installedChecks` (E2ERunner+QuitWhenDone) | 3 | unit | `overterm-update tests/answers.rs::a_newer_bundle_under_the_running_app` |

<details><summary>The checks</summary>

- `quitWhenDoneScenario`: the app's delegate · with no agent at work the quit asks as ever · and Cancel keeps the app · an agent's tab · a silent agent's tab · its turn runs · the quit now offers to wait first · saying whose turn it cuts off · and who can't be waited for · Cancel arms nothing · Quit When Agents Finish waits · the menu's Quit says Now · a queued prompt is held · ⌘Q meanwhile asks Quit Now or go on waiting · an agent that asks holds it · for as long as it asks · answered, it counts down · a new turn is waited for · a file has edits · a file edited since is asked about, and Cancel puts the wait away · the menu's Quit is itself again · a relaunch waits the same way · the last turn over, the app goes · asking nothing it had asked · and starts again after
- `installedChecks`: the same build on disk says nothing · a newer one is said · and put away with it

</details>

## `openFromFinder` — 4 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `openFromFinderScenario` (E2ERunner) | 4 | kept | `window::open_from_finder` |

<details><summary>The checks</summary>

- `openFromFinderScenario`: a folder opens as a tab there · a file in an open checkout: that tab, in the editor · a file elsewhere: a new tab in its folder · New Overterm Tab Here opens one there

</details>

## `dropFiles` — 35 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `dropFilesScenario` (E2ERunner) | 1 | unit | check 11 (exactly the quoted paths and a space): `overterm-terminal src/pane/tests.rs::dropped_files_are_typed_quoted`, `overterm-terminal src/drops.rs::paths_are_words_of_a_command_line` |
| `dropFilesScenario` (E2ERunner) | 16 | kept (window) | checks 3–10, 12–17, 28–29 (the system's drag: the highlight, a file promise, a link, a sidebar row's file URL): `window::drop_files` |
| `dropFilesScenario` (E2ERunner) | 17 | kept | the rest (Claude Code's pane gets @ references, ⌥ gives paths, the sidebar's clicks still work): `window::drop_files` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `dropFilesScenario`: a tab · cat reads the shell pane · a drag of files is taken · the pane is highlighted · saying what a drop does · drawn over the pane only · it doesn't take the keyboard · it goes when the drag leaves · the files are dropped · the highlight goes with the drop · the shell pane got exactly the quoted paths and a trailing space · a promise is taken, and counted · the promise is dropped · the promised file is written into a folder of its own under the drops directory · a link is taken as text · the link is dropped · then the promised file's path and the link, in the order dropped · a second pane · the stand-in Claude Code runs there · its pane finds Claude Code · the shell's pane doesn't · over Claude Code, the label says @ references · dropped on Claude Code · the drop gives that pane the keyboard · with ⌥ the label says paths · dropped with ⌥ · Claude Code got the @-mentions, relative to where it works, the image's path, then ⌥'s plain paths · a sidebar row drags a file URL · of that file · the sidebar shows · the sidebar lists the folder · a click on a row still opens it in the editor · a double-click still opens it outside (asking which app first) · and its menu is still there
- `type`: typeable character

</details>

## `groups` — 114 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `groupsScenario` (E2ERunner) | 36 | unit | checks 2–11, 13–16, 20–22, 24–26, 34–39, 41–50 (marking, naming, one run, drops, ⌃⌘1, focus, stash, ungroup, which island a new tab joins): `overterm-window src/tests/islands.rs::marked_tabs_become_an_island_together`, `overterm-window src/tests/islands.rs::a_new_island_asks_what_it_is_called`, `overterm-window src/tests/islands.rs::a_chip_folds_and_is_renamed`, `overterm-layout src/tests/groups.rs::every_island_is_one_run`, `overterm-layout src/tests/groups.rs::a_tab_joins_the_island_it_is_dropped_on_and_leaves_it_beside`, `overterm-window src/tests/islands.rs::a_tab_is_dragged_into_an_island_and_out`, `overterm-window src/tests/islands.rs::islands_by_their_number`, `overterm-layout src/tests/groups.rs::focus_narrows_the_strip_to_one_island`, `overterm-layout src/tests/groups.rs::focus_ends_with_its_island`, `overterm-layout src/tests/groups.rs::news_from_outside_the_focused_island_is_held`, `overterm-layout src/tests/groups.rs::revealing_a_tab_brings_it_into_the_strip`, `overterm-layout src/tests/groups.rs::stashing_takes_an_island_out_of_the_strip_and_keeps_its_tabs`, `overterm-layout src/tests/groups.rs::how_long_ago_is_said_coarsely`, `overterm-window src/tests/islands.rs::an_island_goes_on_the_shelf_and_back`, `overterm-layout src/tests/groups.rs::ungrouping_leaves_the_tabs_where_they_are`, `overterm-layout src/tests/groups.rs::a_new_island_is_named_by_its_folder_and_not_bound_to_it`, `overterm-layout src/tests/groups.rs::a_new_tab_does_not_join_its_anchors_island`, `overterm-layout src/tests/groups.rs::which_island_a_new_tab_joins`, `overterm-layout src/tests/groups.rs::a_bound_folder_takes_a_tab_opened_under_it`, `overterm-window src/tests/islands.rs::a_tab_is_asked_where_it_belongs` |
| `groupsScenario` (E2ERunner) | 14 | kept | checks 1, 12, 17–19, 23, 27–33, 40 (drawing, peeking a collapsed island, a blocked agent breaking through focus, broadcast): `window::groups` |
| `inAppNoticeChecks` (E2ERunner+InAppNotice) | 8 | unit | `overterm-notify src/tests/telling.rs::a_tab_that_nobody_looks_at_is_told_of`, `overterm-notify src/tests/telling.rs::who_sees_it_or_wants_quiet_is_told_nothing`, `overterm-app src/notices/tests.rs::a_press_leads_to_the_tab`, `overterm-app src/notices/tests.rs::in_front_the_window_says_it_itself` |
| `keyMirrorChecks` (E2ERunner+KeyMirror) | 10 | kept | Mirror Keys: `window::groups` |
| `stripAccessibilityChecks` (E2ERunner+StripAccessibility) | 16 | kept | the strip's tabs and chips in the accessibility tree: `window::groups` |
| `stripHiddenTabsChecks` (E2ERunner+StripHiddenTabs) | 14 | unit | checks 1, 3–10, 14–18 (hidden tabs never walked to, Close Other Tabs leaving a stashed island's, a notification's tab off the shelf): `overterm-layout src/tests/groups.rs::only_drawn_tabs_are_walked`, `overterm-layout src/tests/groups.rs::a_question_says_why_tabs_are_hidden`, `overterm-layout src/tests/groups.rs::closing_never_selects_a_tab_nobody_sees`, `overterm-layout src/tests/groups.rs::revealing_a_tab_brings_it_into_the_strip`, `overterm-window src/tests/closing.rs::closing_the_others_leaves_what_nobody_sees` |
| `stripHiddenTabsChecks` (E2ERunner+StripHiddenTabs) | 4 | kept | checks 2, 11–13 (Suspend Other Tabs naming them, Cancel): `window::groups` |
| `tabListChecks` (E2ERunner+TabList) | 4 | unit | checks 6–9 (a row a tab under its island, what it says, a press selects): `overterm-layout src/tests/list.rs::sections_follow_the_strip`, `overterm-layout src/tests/list.rs::a_rows_state_and_what_was_last_said`, `overterm-window src/tests/list.rs::a_row_goes_to_its_tab` |
| `tabListChecks` (E2ERunner+TabList) | 7 | kept | the rest (off by default, View ▸ Tab List, the rail's icon): `window::groups` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `groupsScenario`: three tabs · ⌘-click marks a tab · an island · the island takes both · and the marks are spent · its name is editable at once · with its settings under it · Rename Group gives its field the keyboard · typing and ↩ rename the island · and the terminal has the keyboard again · a group's tabs are one run · the island is drawn · a tab dropped inside an island joins it · still one run · and dropped outside it leaves · past the island's end · peeking a collapsed island shows its tabs · and nothing else is left drawing · leaving the chip brings the tab back · ⌃⌘1 goes to the first island · expanding it on the way · focus narrows the strip to one island · a blocked agent still breaks through · and leaving focus brings them back · another island's notice waits while focused · revealing a tab outside the focus leaves it · and its bar goes · focusing again starts clean · broadcast names its targets · it sends · into every tab · a tab whose agent asks is left out, said by name · answered, it is a target again · a stashed island leaves the strip · its tabs are still there · and it says how long ago · restoring brings it back · ungrouping keeps the order · and the island is gone · an island again · a new island binds no folder by itself · ⌘T stays out of the selected tab's island · and lands after the island's run · the island's own + is the way in · a folder-bound island still doesn't catch ⌘T · but it does catch a tab opened for that folder · with the island holding the whole strip, the tab still opens outside it · and the window asks where it belongs · an island told to take new tabs takes them · without asking twice
- `inAppNoticeChecks`: the window has the notice's place · on by default · a tab out of sight that starts waiting gets a notice · the tab on screen gets none · nor does a finished one · Open goes to its tab · and the notice goes with it · in the background it is the system's to say
- `keyMirrorChecks`: Mirror Keys is on · it names where keys go · its bar shows · both panes are framed · each key went to the other pane · both shells ran what was typed in one · a pane whose agent asks gets no key, said by name · Stop turns it off · and the frames go · nothing is mirrored after
- `stripAccessibilityChecks`: every tab and the chip are elements in the strip · a tab is a tab button · its label says its name, its agent and its island · a loose tab names no island · it has Close as a named action · the selected tab, and only it, says so · VoiceOver's press selects the tab · and its element follows · the chip's element · the chip is a button · its label names the island and its tabs · its value says it is open · its actions go to it and rename it · VoiceOver's press folds the island · and the chip says so · pressed again it opens
- `stripHiddenTabsChecks`: next never lands in a stashed island · a second loose tab · Close Other Tabs takes the strip's tabs, the stashed island's apart · its question names the hidden island · with its box unticked · what a hidden tab leaves running is listed too · usable only once its tabs are ticked to close · ticked: its box can be ticked · unticked again: and back off, unticked · closing leaves the stashed island's tabs · another loose tab · Suspend Other Tabs asks, naming them · and Cancel suspends nothing · a notification's tab comes off the shelf · a hidden tab selected, one drawn · ⌘1 goes to the one drawn tab · so does next · and from it, nowhere else
- `tabListChecks`: the tab list is off by default · and View ▸ Tab List shows nothing while it is off · on: its icon is in the rail · View ▸ Tab List shows it · the sidebar is there · every tab is a row, its island's name over the island · the asking tab says it waits, what it asked and its port · the loose tab says its checkout's branch · a press on a row selects its tab · off: the sidebar on it shows Files · and its icon goes
- `type`: typeable character

</details>

## `groupSwitcher` — 18 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `groupSwitcherScenario` (E2ERunner+GroupSwitcher) | 17 | unit | `overterm-layout src/tests/switcher.rs::islands_are_found_by_their_name_or_a_tabs`, `overterm-layout src/tests/switcher.rs::letters_are_found_in_their_order`, `overterm-window src/tests/islands.rs::the_switcher_finds_an_island_and_a_tab` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `groupSwitcherScenario`: a tab · tab \(name) · two islands · ⌃⌘G opens the switcher · every island listed · typing filters the islands, by a tab's title too · what was typed is shown · the one left is highlighted · its tab column has the tab that matched · ⌫ takes characters off · Esc clears the filter first · → goes into the island's tabs · ↓ walks them · ← goes back to the islands · ↩ on a tab picks that tab · a new switcher starts unfiltered · Esc with nothing typed closes it
- `type`: typeable character

</details>

## `dropSplit` — 12 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `dropSplitScenario` (E2ERunner) | 11 | unit | `overterm-window src/tests/dropping.rs::a_running_tab_becomes_a_pane`, `overterm-window src/tests/dropping.rs::onto_a_pane_that_is_alone`, `overterm-layout src/tests/dropping.rs::an_edge_is_its_side_and_the_middle_is_easy`, `overterm-layout src/tests/dropping.rs::a_tab_joins_the_one_it_is_dropped_on` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `dropSplitScenario`: two tabs, one pane each · the dragged tab is gone · its pane joined the other tab · the very same pane, not a new one · beside the one that was there · and it has the keyboard · what it had run came with it · and it is still alive · the middle adds it to the tab · the top splits up · the left splits left
- `type`: typeable character

</details>

## `chrome` — 41 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `dockMenuChecks` (E2ERunner+Chrome) | 3 | unit | checks 2–4 (the Dock's menu lists who needs you, chosen goes there): `overterm-layout src/tests/glance.rs::the_docks_menu_says_who_and_what`, `overterm-app src/glance/tests.rs::a_line_goes_to_its_tab` |
| `dockMenuChecks` (E2ERunner+Chrome) | 3 | kept | checks 1, 5–6 (a shortcut goes to the tab that needs you): `window::chrome` |
| `keySequenceChecks` (E2ERunner+Chrome) | 3 | unit | checks 2, 4–5 (the first key held, Esc gives it up, the second does it): `overterm-settings tests/answers.rs::keybindings::two_step_keys` |
| `keySequenceChecks` (E2ERunner+Chrome) | 2 | kept | checks 1, 3 (⌘K stays the palette's, held through a theme's change): `window::chrome` |
| `linkChecks` (E2ERunner+Chrome) | 17 | kept | Overterm's own links (a tab, a setting, a folder, a review): nothing of it in Rust yet; `window::chrome` |
| `paletteChoiceChecks` (E2ERunner+Chrome) | 4 | kept | a setting's values in ⌘K: `window::chrome` |
| `stripButtonChecks` (E2ERunner+Chrome) | 8 | kept | the strip's buttons hidden, shown, Customize: `window::chrome` |
| `choose` (E2ERunner+BrowserUX) | 1 | kept | `window::chrome` |

<details><summary>The checks</summary>

- `dockMenuChecks`: a tab · nothing waits: the Dock's menu adds nothing · the Dock's menu lists the tab that needs you · chosen: its tab · another tab · a shortcut goes to the tab that needs you
- `keySequenceChecks`: ⌘K stays the palette's, and it is said · the first key is held · still held through a theme's change · Esc gives it up · the second does the command
- `linkChecks`: two tabs for the links · a tab's link selects it · by its name too · a setting's link opens Settings there · ignored, and said: \(bad) · a folder's link asks first · naming it, nothing opened yet · another link waits for no one: refused while asked · cancelled: no tab · Open Folder: a tab there · a shortcut's folder is asked too · a second one waits for no one: refused while asked · a shortcut opens a checkout · a path that isn't one is refused · no checkout of it open: said · a review's link asks first · cancelled: no review
- `paletteChoiceChecks`: ⌘K opens · the setting's row · its values, the palette still open · one picked: set, the palette gone
- `stripButtonChecks`: the browser's button is found where it is drawn · Hide Browser, by right-click · gone from the strip · the + offers it back, and Customize · Show Browser · back · Customize opens Settings · at the toolbar's rows
- `choose`: the tab menu has \(id)

</details>
