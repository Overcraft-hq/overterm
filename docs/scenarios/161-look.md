# Look, themes, settings, keys, palette — the Swift scenarios' checks

Issue-tracker #161 (Bahattin). 5 scenarios, 317 checks. How to read and change this file: [README](README.md).

Sorted: kept 267 · kept (window) 6 · unit 41 · unit, to write 0 · dropped 3

Written so far (in the app's default list, headless and in CI's real window): `look::settings`
— the page shown and searched, a setting turned into settings.json, a key recorded on
Keyboard Shortcuts and written to keybindings.json, a taken key asked about (Keep Both),
Reset All, the JSON view showing each section's file, Reset Section… asked and written, a
colour picked from its row's picker, a font searched for, refused and picked
(`valueFieldChecks` 4–5), Accessibility's four settings each following the system
untouched (`accessibilitySettingsChecks`), a security setting's change in the history
and its file 0600 (`securityHistoryChecks`, the part the page reaches), the agents'
table with Claude Code's arguments in its line, pi and Codex unguarded (`agentTableChecks`), a setting's
`overterm://` link; `look::themes` — the gallery's popular ten, a pick written,
Back; `look::palette` — actions and tabs listed with keys, a setting found and turned in
place without Settings, "font size" found, Esc and the key putting it away, a history row
found and forgotten. The rest of the kept checks wait for what
the Rust page doesn’t have yet (a picture), or that a scenario
can't do headless (the history's kept and reverted events, which ask in the window's
corner: `overterm-settings src/store/tests.rs::every_change_to_a_security_setting_goes_into_the_history`).

## `palette` — 42 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `paletteScenario` (E2ERunner) | 21 | kept | ⌘K's palette: nothing of it in Rust yet; `look::palette` |
| `onboardingPaletteChecks` (E2ERunner+Onboarding) | 12 | kept | rows for Tab Peek and Help's commands, each with its key as bound now: `look::palette` |
| `paletteSettingsInPlaceChecks` (E2ERunner) | 9 | kept | a setting turned or a theme used from ⌘K: `look::palette` |

<details><summary>The checks</summary>

- `paletteScenario`: ⌘K is handed to the menu, not kept by Ghostty · ⌘K shows the palette · it lists actions and tabs · ⇥ steps from All to the next tab · fuzzy search finds New Claude Tab · snippets are searchable · the changes pane is Changes · ⌘K finds \(title) · the Inbox row shows its key · \"font size\" finds a setting · Return opens Settings at its row · history is searchable · a failed one is marked as failed · and the detail says when and how · the History scope shows only history · the Actions scope shows only actions · a snippet's fields are offered · and it is not ready while they are empty · ready once they are filled · a snippet with placeholders is offered · ⌘K again hides it
- `onboardingPaletteChecks`: Tab Peek's command · Tab Peek's row says its command's key · rebound, the row says the new key · and back · ⌘K has \(id) · \(id) names its command and writes no key · Help's Keyboard Shortcuts is a row of its own · Help's What's New is a row of its own · Help's Getting Started is a row of its own · Help's Reset Tips is a row of its own · Help's Check Setup is a row of its own · \(id) is \(command)'s row
- `paletteSettingsInPlaceChecks`: \"vim\" finds Vim mode first · its row says Return turns it · Return turns Vim mode in place · …without opening Settings · a held setting is a row · a held setting says it opens · Return on a held setting only opens its row · ⌘K finds a theme · Return uses the theme

</details>

## `accessibilityAudit` — 5 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `accessibilityAuditScenario` (E2ERunner+AccessibilityAudit) | 5 | kept | every pressable element labelled, read from the accessibility tree: `look::accessibility_audit` |

<details><summary>The checks</summary>

- `accessibilityAuditScenario`: the window · \(place): every pressable element is labelled · \(place): every list row is labelled · \(place): what takes a click is a button · the audit reaches the window's own controls

</details>

## `settings` — 142 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `settingsScenario` (E2ERunner) | 1 | unit | check 15 (a hand edit applies at once): `overterm-app src/settings/tests.rs::a_change_of_the_file_is_heard_of`, `overterm-app src/settings/tests.rs::an_open_file_and_the_terminals_follow` |
| `settingsScenario` (E2ERunner) | 1 | unit | check 16 (edited in place, comments kept): `overterm-settings src/edit/tests.rs::a_value_is_changed_on_its_line_and_its_comment_stays` |
| `settingsScenario` (E2ERunner) | 3 | unit | checks 19–21 (a broken file said, the last good settings stay, not written over): `overterm-app src/settings/tests.rs::what_holds_stays_while_the_file_is_wrong`, `overterm-settings src/store/tests.rs::a_file_that_doesnt_parse_is_not_overwritten` |
| `settingsScenario` (E2ERunner) | 3 | unit | checks 24–26 (an idle tab closes unasked, Always asks again): `overterm-window src/tests/closing.rs::asked_only_when_something_runs`, `overterm-window src/tests/closing.rs::closing_a_tab_asks` |
| `settingsScenario` (E2ERunner) | 5 | unit | checks 34–38 (Ghostty lets go of a chosen key, a terminal command's key is Ghostty's, a removed one goes): `overterm-app src/settings/keys.rs::a_terminal_lets_go_of_what_the_window_does_and_of_nothing_else`, `overterm-app src/settings/keys.rs::what_ghostty_does_too_is_among_a_terminals_keys`, `overterm-app src/settings/tests.rs::the_keys_one_chose_are_the_ones_to_press`, `overterm-app src/menu_bar/tests.rs::a_line_shows_the_key_the_person_chose` |
| `settingsScenario` (E2ERunner) | 29 | kept | the rest (1–14, 17–18, 22–23, 27–33, 39–42: the Settings tab and its search, kubeconfig isolation, a font size set from the page and reset, New Task, keys recorded on the page, the JSON views, Reset All, ⌘W): Rust has no settings page yet; `look::settings` |
| `accessibilitySettingsChecks` (E2ERunner+AccessibilitySettings) | 6 | kept | Settings ▸ Accessibility: `look::settings` |
| `agentTableChecks` (E2ERunner+AgentTable) | 8 | kept | Settings ▸ Agents' table: `look::settings` |
| `heldSettingsChecks` (E2ERunner+SettingsHeld) | 11 | unit | checks 3, 6, 7, 12, 17–23 (an outside edit of a security setting held, the rest applied, Take Back writes the value before, Keep applies, a long change offers a review): `overterm-settings src/store/tests.rs::an_agents_change_to_a_security_setting_waits`, `overterm-settings src/store/tests.rs::any_other_setting_applies_at_once`, `overterm-settings src/store/tests.rs::the_apps_own_edit_is_written_in_place`, `overterm-app src/settings/tests.rs::a_mark_that_somebody_else_changed_waits_for_the_person`, `overterm-app src/settings/tests.rs::a_long_change_is_kept_only_when_all_of_it_was_shown` |
| `heldSettingsChecks` (E2ERunner+SettingsHeld) | 12 | kept | the rest (the banner shown under the title bar, what it says, its buttons pressed, the watcher not holding Take Back's own write): `look::settings` |
| `securityPatchSettingsChecks` (E2ERunner+SecurityPatch) | 2 | unit | checks 1–2 (an agent turning the browser back on is held): `overterm-app src/agents/tests.rs::a_switch_holds_until_the_person_has_seen_that_it_is_another` |
| `securityPatchSettingsChecks` (E2ERunner+SecurityPatch) | 3 | kept | checks 3–5 (the JSON view's draft against the file): `look::settings` |
| `securityHistoryChecks` (E2ERunner+SettingsHeld) | 6 | kept | the history of kept and taken back changes, its file 0600: `look::settings` |
| `ghosttyConfigChecks` (E2ERunner+SettingsPage) | 1 | unit | check 1 (a missing Ghostty config is not made): `ghostty-config tests/files.rs::no_file_sets_nothing_and_makes_none` |
| `ghosttyConfigChecks` (E2ERunner+SettingsPage) | 4 | kept | checks 2–5 (Create offered and opening it in the editor): `look::settings` |
| `helpKeyChecks` (E2ERunner+SettingsPage) | 4 | kept | `look::settings` |
| `jsonEditorChecks` (E2ERunner+SettingsPage) | 7 | kept | `look::settings` |
| `pageKeysChecks` (E2ERunner+SettingsPage) | 3 | kept | `look::settings` |
| `searchResultsChecks` (E2ERunner+SettingsPage) | 4 | kept | `look::settings` |
| `sectionResetChecks` (E2ERunner+SettingsPage) | 6 | kept | `look::settings` |
| `shortcutClashChecks` (E2ERunner+SettingsPage) | 6 | kept | `look::settings` |
| `unsavedDraftChecks` (E2ERunner+SettingsPage) | 11 | kept | `look::settings` |
| `valueFieldChecks` (E2ERunner+SettingsPage) | 3 | unit | checks 1–3 (an integer within its range, outside it refused): `overterm-settings tests/answers.rs::schema::what_each_setting_says_of_a_value` |
| `valueFieldChecks` (E2ERunner+SettingsPage) | 2 | kept | checks 4–5 (an installed font found in any case, a missing one said): `look::settings` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `settingsScenario`: a tab · ⌘, opens the Settings tab · the terminal tab under it isn't drawn selected, but still is · its search finds Themes by a setting in it · and Keyboard Shortcuts by a command · and Kubernetes by its kubeconfigs · and by which kubectl its proxies run · Kubernetes' page shows · an isolated run reads no kubeconfig of the user's · and starts no kubectl proxy without OVERTERM_KUBECONFIG · a font size reaches the terminal already open · settings.json holds it · written as a Ghostty override · Reset hands it back to the Ghostty config · a hand edit applies at once (the pane dim) · the page edits the file in place, comments kept · a new tab comes out from under Settings · New tabs open in: Home · a broken file is reported · and the last good settings stay · the page doesn't write over it · saved from the JSON view: what is good applies, the rest is listed · a tab to close · an idle tab closes without asking · Ghostty's close_tab closes an idle tab, and the app lives · Always asks again · New Task creates it · New Task's worktree goes inside the repository · and the main checkout stays clean · the commands · a menu item starts with its command's key · a new key goes on the menu item · keybindings.json holds it · Ghostty lets go of the old key and the new one · a terminal command's new key is Ghostty's · a removed shortcut leaves the menu item without one · and Ghostty's binding goes too · Ghostty takes the lines without complaint · JSON shows settings.json itself · and Keyboard Shortcuts' JSON is keybindings.json · Reset All puts the defaults back · ⌘W closes the Settings tab, not a terminal one
- `accessibilitySettingsChecks`: search finds Accessibility by what it holds · and by VoiceOver · Accessibility is listed after Themes · and its page shows its four settings · untouched, each follows macOS · and nothing is overridden
- `agentTableChecks`: Agents' page shows · a row for every agent · Claude Code's line is the one a launch types, your arguments in it · pi gets no bridge, and its guard isn't possible · Codex's guard isn't possible either · the settings view · each agent's row is drawn · …with its launch line and the guard in words
- `heldSettingsChecks`: the window has the settings banner · no banner while nothing is held · an outside edit of a security setting is held · the banner shows · it says what changed · the value before stays in effect · the rest of the edit applies at once · under the title bar, not over the strip · the whole change fits: Keep is in the banner · its Revert pressed · Revert hides the banner · and writes the value before back, the rest of the file kept · the watcher doesn't hold Revert's own write · held again · its Keep pressed · Keep hides the banner · and the new values take effect · the page's edits apply without asking · a long change is held · its last name is in the lines · the banner offers a review, not Keep · reverted · back as it was
- `securityPatchSettingsChecks`: an agent turning the browser back on from the file is held · and the browser stays closed to agents meanwhile · an untouched draft follows the file · an edited one asks: Save waits · Reload takes the file
- `securityHistoryChecks`: the history is the isolated run's own · Settings ▸ General lists the Keep, the Revert and the app's own edits, newest first · a kept change says what it changed, by name · the list and its rows are on the page · its file is 0600 · another section: the list reads nothing and keeps nothing
- `ghosttyConfigChecks`: a missing Ghostty config is said, not made · the Settings page · with Create offered · its Create presses · Create makes it and opens it in Overterm's editor
- `helpKeyChecks`: Zoom Editor's command · Open files zoomed's help says Zoom Editor's key · rebound, the help follows · unbound, it names the command alone
- `jsonEditorChecks`: the JSON view is the app's editor, showing the page's buffer · coloured as JSON · what the editor holds is the draft · a key completes from the schema · a reload reaches the editor · ⌘W in the JSON editor passes on to the tab's Close · ⌘S in the editor is the page's Save
- `pageKeysChecks`: the pages' keys are listed, said to be read only · Docker's selection keys under its heading · a search finds Kubernetes' cordon key
- `searchResultsChecks`: searching leaves the section where it was · every matching section's rows show under its header, together · the list counts each section's matches · a section picked while searching is scrolled to, not opened
- `sectionResetChecks`: General's header offers Reset Section… · it would take back General's two, not the editor's · Reset Section… asks first · naming each setting by its key · Cancel writes nothing · Reset takes them back, the editor's kept
- `shortcutClashChecks`: a taken key asks in its row · the row says whose it is, with Reassign, Keep Both and Cancel · Keep Both binds it beside the other · and the row says the conflict in words · recording the key it has asks nothing · Reassign moves it: the menu item loses its key
- `unsavedDraftChecks`: an untouched JSON view isn't marked · the JSON view shows its editor · an edit marks it · a dot beside JSON says so · another section asks first · Save / Discard / Cancel, about settings.json · Cancel stays, the edits kept · Discard goes on · and the file is as it was · closing the Settings tab asks · Save writes them, then it closes
- `valueFieldChecks`: editor.fontSize is an integer · a font size typed inside the range is taken · one outside it is refused, said · an installed font typed in any case is found · a missing one is said
- `type`: typeable character

</details>

## `themes` — 37 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `themesScenario` (E2ERunner) | 5 | unit | checks 2–6 (the catalogue: Ghostty's own and ours, each with its colours): `ghostty-config src/theme.rs::every_bundled_theme_has_all_its_colours`, `ghostty-config src/theme.rs::they_are_the_pinned_ghosttys` |
| `themesScenario` (E2ERunner) | 3 | unit | checks 13–14, 33 (open terminals take a theme, also set while the page is shut): `overterm-app src/settings/tests.rs::an_open_file_and_the_terminals_follow`, `overterm-terminal src/pane/tests.rs::settings_change_and_the_screen_stays` |
| `themesScenario` (E2ERunner) | 3 | unit | checks 34–36 (a light and a dark theme in one line, unset leaves Ghostty's config): `ghostty-config tests/files.rs::a_theme_may_follow_the_systems_appearance`, `ghostty-config tests/files.rs::a_theme_goes_under_what_the_person_sets` |
| `themesScenario` (E2ERunner) | 25 | kept | the rest (the Themes page, its cards and Back, the chrome and the editor following a theme): `look::themes` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `themesScenario`: Themes is a page of its own · the catalogue reads them off disk · Ghostty's own are there · and the ones we fetched beside them · all of them · each with its colours · it opens on the popular ten · which are ten, and all there · in the order the list names them · dark and light split the lot · and the search is by name · picking one writes the Ghostty override · and the open terminals take it · the surfaces already open are handed the new config · a card says its name, its kind and that it is the one picked · and offers its menu's verbs to VoiceOver · another, bundled and not picked, says so, with no Edit or Delete · a pick from the page remembers the theme before it · and the current card offers Back to it · Back puts it back · and a second Back would go forward again · the window itself takes the theme's colours · and the chrome is dressed as dark · the title bar is told which it is · the cards are repainted with it · a light theme turns the chrome light · and the window with it · the title bar too · a file opens in the editor · painted light with everything else · and it follows the theme where it stands · and back · a theme set while the page is closed still arrives · a light theme beside it is one line · and the half for this appearance is the one the chrome takes · and unset leaves your own Ghostty config in charge
- `type`: typeable character

</details>

## `appearance` — 91 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `appearanceScenario` (E2ERunner+Appearance) | 6 | kept (window) | checks 2–7 (translucent: the desktop through the window, blurred, one ground behind everything): only a real window shows it; `look::appearance` |
| `appearanceScenario` (E2ERunner+Appearance) | 47 | kept | the rest (Reduce Transparency, a background image, density, pane headers, tab widths, an iTerm2 theme imported, presenting, a group's and a folder's theme): `look::appearance` |
| `accessibilityEffectChecks` (E2ERunner+AccessibilitySettings) | 12 | kept | high contrast, reduced motion, status shapes, announcements: `look::appearance` |
| `greet` (E2ERunner) | 20 | kept | the changes pane's colouring of a diff, folded cards: `look::appearance` (the changes area, #163, asks the pane itself) |
| `paneHeadersOnHover` (E2ERunner+Appearance) | 5 | kept | `look::appearance` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `appearanceScenario`: the look is written for Ghostty · translucent: the window lets the desktop through · the surfaces paint at the opacity, blurred · the window's own background is clear · one ground, at the opacity, behind everything · cut away under the terminal · a panel is only a veil over it · Reduce Transparency: the window opaque, the setting kept · and the surfaces too: no opacity written · translucent again once it is off · opaque again · and nothing of it is written · a background image is written with its opacity and fit · an accent colour · a pane · compact: the pane header is shorter · larger text: taller rows again · the interface's text at 120% · cards edge to edge, square · comfortable: taller · one pane: no header, the terminal takes its room · split: both panes have their header · one again: gone again · always: back · two panes · the unfocused pane's controls stay for VoiceOver · the header names the program · one pane again · narrow tabs · every tab's ×, no icons · regular tabs again · a tab is as wide as its name, within the setting's bounds · back to the default sizes · an iTerm2 theme imports · into the user's themes, where Ghostty reads them · and the gallery lists it as yours · the editor's keywords in the terminal's magenta · and One Dark's again · an editor · presenting starts with something beside the terminal · presenting: the columns shut, no header, a larger font · the menu says so · and back as it was · View ▸ Presentation Mode · a group's theme reaches its panes · and dresses the window while it is in front · a reload keeps it · the window's own again · a tab in a folder a rule names takes its theme · a split's new pane takes it too · and the folder's theme goes with it · a rule gone, so is the theme · all back to the user's Ghostty config
- `accessibilityEffectChecks`: the window's theme · High contrast: the chrome is drawn again · its labels read at 7:1 · its hairlines heavier · Standard: as before · Reduced motion: the app's animations go · Full: they come back · Status shapes always: the dots take shapes · a tab · agents not announced: nothing said · on again: said · reset, each follows macOS again
- `greet`: the model follows the tab into the repo · View ▸ Changes exists · View ▸ Changes opens the pane · both files' diffs load · a block comment over two context lines is a comment on each · a keyword on a context line · an edited line: its keyword and number, and the part replaced · the line that replaced it: the part that replaced it · a string on a removed line, nothing of it replaced · its added line marks what was added · an added comment, with no line to pair with · a closing brace is plain · a file the highlighter doesn't know: no colours, what changed marked · two files: their cards start open · eleven files: the cards that come start folded · the open ones stay open: one may be being read · Expand All opens every card · Collapse All folds every card · a card opened with a click stays open through a refresh · a checkout with 12 changed files opens as a list, every card folded
- `paneHeadersOnHover`: on hover: the terminal has the whole pane, no header seen · the pointer at its top: the header comes, nothing moves · the pointer away: gone · a chip that must be read keeps the header, in its own room · read: gone again
- `type`: typeable character

</details>
