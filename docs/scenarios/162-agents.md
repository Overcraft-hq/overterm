# Agents, tasks, the Inbox — the Swift scenarios' checks

Issue-tracker #162 / #184 (Ali). 10 scenarios, 719 checks. How to read and change this file: [README](README.md).

Sorted: kept 550 · kept (window) 0 · unit 154 · unit, to write 0 · dropped 15

## `task` — 150 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `task` (E2ERunner) | 1 | unit | "its untracked .env is copied in": `overterm-tasks tests/setup.rs::files_that_git_doesnt_have_are_copied` |
| `task` (E2ERunner) | 16 | kept | the rest (From, the sheet's refusals, the worktree and its tab, the setup command): `agents::task` |
| `agentComparisonChecks` (E2ERunner+AgentComparison) | 29 | kept | `agents::task`; under it `overterm-tasks tests/finish.rs::each_agent_has_its_branch` and `overterm-tasks tests/tasks.rs::one_of_those_that_are_compared_is_kept`, but the siblings' tabs, island, cards and review are the window's |
| `taskArchiveChecks` (E2ERunner+TaskArchive) | 7 | unit | checks 8–9, 14–16, 20, 22 (uncommitted work, the commit, the record, the place beside a taken one): `overterm-tasks tests/archive.rs::nothing_that_isnt_committed_is_lost_unasked`, `overterm-tasks tests/archive.rs::it_is_put_where_it_was_or_beside_it`, `overterm-tasks tests/tasks.rs::an_archived_task_stays_and_is_taken_up_again` |
| `taskArchiveChecks` (E2ERunner+TaskArchive) | 17 | kept | the rest (the menu, the question, tabs closed, the board, Restore's tab and conversation): `agents::task` |
| `taskCloneChecks` (E2ERunner+TaskClone) | 12 | kept | `agents::task`; the Rust app has no Clone Dependencies yet |
| `taskPresetChecks` (E2ERunner+TaskPresets) | 2 | unit | checks 1–2, a preset saved for the repository: `overterm-tasks tests/setup.rs::a_preset_is_kept_under_its_name` |
| `taskPresetChecks` (E2ERunner+TaskPresets) | 9 | kept | the rest (where it is kept, ⌘K, the sheet filled, the agent's line): `agents::task` |
| `taskRecordChecks` (E2ERunner+TaskRecords) | 2 | unit | "New Task keeps a record", "a closed tab's task stays on the board": `overterm-tasks tests/tasks.rs::a_task_is_kept_beyond_its_tab` |
| `taskRecordChecks` (E2ERunner+TaskRecords) | 14 | kept | the rest (where it is kept, the board drawn, Open Again, the conversation picked up): `agents::task` |
| `taskScriptChecks` (E2ERunner+TaskScripts) | 5 | unit | checks 1, 3–4, 13–14 (kept with the setup, port blocks apart, the archive step first): `overterm-tasks tests/setup.rs::a_repositorys_setup_is_kept`, `overterm-tasks tests/setup.rs::each_worktree_has_its_block`, `overterm-tasks tests/setup.rs::a_block_is_free_in_every_sense`, `overterm-tasks tests/finish.rs::the_repositorys_command_comes_before_the_worktree_goes` |
| `taskScriptChecks` (E2ERunner+TaskScripts) | 16 | kept | the rest (Listening, Run typed in a tab, Finish Task's steps in tabs): `agents::task` |
| `taskTextChecks` (E2ERunner+TaskText) | 4 | kept | `agents::task` |
| `missingAgentChecks` (E2ERunner+Onboarding) | 10 | kept | `agents::task` |
| `newTaskOutsideARepositoryChecks` (E2ERunner+Onboarding) | 5 | kept | `agents::task` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `task`: the worktree list follows the tab · From: an existing branch resolves · a typo doesn't · and the sheet says so under From · From's menu lists the branches · an existing Branch is said to be checked out as it is · a name git refuses is said as typed · Create refuses a From that names nothing · Create refuses a From that names nothing, making nothing · createTask · its untracked .env is copied in · one that isn't in the repository is said · its setup command runs in the tab · nothing of Overterm's is written into the repository · the worktree exists next to the repo · a tab opened in it, named after the branch · the worktree list shows it
- `agentComparisonChecks`: Try with… refuses one agent · an existing sibling branch is refused · an existing sibling branch is refused, making nothing · Try with… makes the siblings · a sibling a record, each on <branch>-<agent> from the same base with the same task · each a worktree of its own · each its agent's tab · all in one island named after the branch · each launch guarded as New Task's is · its tab offers Compare Agents · the comparison opens in the right slot · one card a sibling · Codex's change counted as Branch counts it · Claude's: none since main · Claude's cost read from its own log · Codex's said not found · Gemini's said not read · the cards draw each sibling, its changes and cost · Compare with… opens the two heads in a review tab · …listing what one has that the other hasn't · Claude's card · Keep This One asks, saying nothing is removed · …the one kept marked · …every worktree still there · the others' first step is their tabs · with no tab left, the removal is offered · Remove Worktree… asks first · …cancelled, nothing is removed · the siblings' records go with their worktrees
- `taskArchiveChecks`: New Task to archive · the task's worktree is listed · the task's tab · the tab menu offers Archive Task… · Archive Task asks first · …with a box to commit its uncommitted file, unticked · Cancel leaves the worktree · uncommitted work is refused unless ticked, said why · …leaving the worktree and its record as they were · ticked, it is archived · its worktree is removed · its tabs are closed · its branch is kept · its uncommitted file is committed to the branch · never stashed · its record is kept as archived, with its task and conversation · the board lists it as archived · …not as a task without a tab · Restore · Restore makes the worktree again from its branch, beside a taken place · …on its branch · its record is live again there, its task kept · its tab opens there, named after its branch · its agent picks its own conversation back up
- `taskCloneChecks`: the setting ticks Clone Dependencies by default · createTask with Clone Dependencies · said once it was done · node_modules cloned into the new worktree · a clone, not a copy: the same content, shared · a volume that can't clone: refused, nothing copied · Build output is not cloned · git sees nothing new in the worktree · createTask without Clone Dependencies · unticked: nothing cloned, nothing said · a folder the worktree has is never overwritten · …and is left as it is
- `taskPresetChecks`: a preset is saved · a preset is saved for the repository · in this run's own support folder · and nothing of it in the repository · ⌘K offers New Task: E2E fix · saying what it starts · New Task: <name> opens the sheet · with the preset's fields filled in · the sheet closes · a preset's arguments go on the agent's line, as one line · a preset is forgotten
- `taskRecordChecks`: New Task for the record · New Task keeps a record: its text, branch and worktree · in Overterm's own folder · never in the repository · the agent's conversation is noted in the record · its card says the task · the board has a row for it, open · t shows the board · the board draws the task in its column · a closed tab's task stays on the board, without a tab · and under the cards · the overview says so under the cards · Open Again closes the overview · a tab in its worktree, named after its branch, its agent Claude · Claude picks its own conversation back up · a worktree gone takes its record
- `taskScriptChecks`: the run and archive commands and the ports are kept with the setup · New Task with ports · each new checkout gets a port block · …and they never overlap · kept in Overterm's own folder · nothing of it in the repository · the second task's tab · Listening names the reserved blocks · a tab in the checkout offers Run “…” · ⌘K offers it too · Run types it in a new tab of the checkout, with its block's ports · the first task's worktree is listed · Finish Task has the archive step, before the tabs · …holding the removal until it runs · it is typed in a tab of the worktree, and its failure heard · its output ran there · its tab stays, named for it · a failure holds the removal · Go On Anyway lets it go on · a command that succeeds ticks the step · …and, its tab closed, the removal is offered
- `taskTextChecks`: with no agent up, the text isn't sent · and the shell got nothing of it · once the agent is up, the text is sent · the agent reads it, then Return on its own
- `missingAgentChecks`: an agent not on the PATH is said first · as Claude Code isn't on your PATH · with Open the Tab Anyway, Cancel and Check Setup · and nothing typed: no tab yet · Cancel opens nothing · a tab in a folder is said first too · its Cancel hands no tab on: nothing typed anywhere · Open the Tab Anyway opens it all the same · found off the PATH: the tab opens with nothing said · not known yet, the tab opens as before
- `newTaskOutsideARepositoryChecks`: the first tab is outside a repository · New Task outside a repository says so · in the words it always had · and offers Open Folder… beside OK · nothing else opened
- `type`: typeable character

</details>

## `claude` — 20 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `claudeInfo` (E2ERunner) | 2 | unit | "replies counted once", "tokens add up": `overterm-usage src/claude.rs::a_reply_that_is_in_two_transcripts_counts_once`, `overterm-usage src/claude.rs::one_session_by_its_log` |
| `claudeInfo` (E2ERunner) | 4 | kept | the popover and what it shows: `agents::claude` |
| `agentSessionInfo` (E2ERunner) | 1 | unit | "its totals, the cached part out of the input": `overterm-usage src/codex.rs::what_a_cache_gave_and_took_is_taken_out_of_the_input` |
| `agentSessionInfo` (E2ERunner) | 7 | kept | the popovers' sections: `agents::claude` |
| `budgetInfo` (E2ERunner) | 1 | unit | "the session past its task budget is said, as an estimate": `overterm-usage src/notices/tests.rs::a_session_beside_its_budget` |
| `budgetInfo` (E2ERunner) | 5 | kept | the tab's mark, the notification, said once, nothing to stop: `agents::claude` |

<details><summary>The checks</summary>

- `claudeInfo`: a tab · popover · the session is read · replies counted once · tokens add up · model and duration
- `agentSessionInfo`: a Codex tab · Codex popover · the Codex session is read · its totals, the cached part out of the input · the section says the estimate and the quota's age · a Gemini tab · a Gemini tab's section is about Gemini · a Gemini tab says its usage isn't read
- `budgetInfo`: a budget tab · the session past its task budget is said, as an estimate · its tab is marked with what it says · a notification says so · said once · no agent running: nothing is offered to stop

</details>

## `mcpApprovals` — 43 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `mcpApprovalsScenario` (E2ERunner+MCPApprovals) | 3 | unit | checks 7, 9, 10 (Allow runs it, Don't declines, a name typed first): `overterm-bridge src/tests/asking.rs::nothing_is_done_before_a_yes`, `overterm-bridge src/tests/asking.rs::a_no_does_nothing_and_says_so`, `overterm-bridge src/tests/asking.rs::a_name_is_typed_where_it_is_asked_for` |
| `mcpApprovalsScenario` (E2ERunner+MCPApprovals) | 13 | kept | the rest (the tab's mark, the Inbox's card, the sheet in front, a timeout): `agents::mcp_approvals` |
| `agentCoordinationChecks` (E2ERunner+AgentCoordination) | 3 | unit | checks 2, 5, 10 (set_status set and cleared, the choice pressed): `overterm-agent-tools src/tests.rs::a_status_is_a_line_until_it_is_cleared`, `overterm-agent-tools src/tests.rs::a_question_comes_back_with_the_button_that_was_pressed` |
| `agentCoordinationChecks` (E2ERunner+AgentCoordination) | 13 | kept | the rest (tooltip, Agents card, the mark, the Inbox, the sheet, switched off): `agents::mcp_approvals` |
| `handBackChecks` (E2ERunner+AgentCoordination) | 10 | kept | `agents::mcp_approvals` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `mcpApprovalsScenario`: a tab to ask from · an agent's write waits as a request · no sheet when its window isn't in front · its tab is marked waiting, saying what is asked · the Inbox has its card, with who asks · the card offers no screen choices · Allow on the card lets it run · answered, its mark and its card go · Don't declines it · a name to type holds Allow until it matches · unanswered in time, the agent gets an error · and nothing waits any more · in front, it is asked as the sheet · the sheet names who asks · allowed on the sheet · answered in the Inbox, its sheet closes
- `agentCoordinationChecks`: agents are offered set_status and ask_user · set_status sets the pane's tab's line · the tab's tooltip says it as the agent's · its Agents card carries it · an empty text clears it · ask_user waits as a request · its tab is marked waiting · one question at a time a pane · the Inbox's card has the agent's question and its choices · the choice pressed goes back to the agent · answered, its mark goes · in front, the question is the pane's sheet · the sheet says the words are the agent's · the sheet's second button is the second choice · switched off, the tools go · and a call is refused
- `handBackChecks`: agents are offered request_action · an agent's own words are refused · a hand-back waits as a card · the card is Overterm's words, naming its asker · nothing opened before the person answers · answered, the agent hears it was opened · and Activity's Listening opens for the port · Left Behind's card waits · Not Now opens nothing and says so · its button opens Left Behind
- `type`: typeable character

</details>

## `agentTask` — 42 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `agentTaskScenario` (E2ERunner+AgentTask) | 31 | unit | off by default, the card, a No and its holds, the sheet filled in, what the caller hears, whose words the new agent reads, no chains, the session's mark: `overterm-app src/tasks/tests/proposed.rs::from_the_proposal_to_the_new_agents_words`, `overterm-app src/tasks/tests/proposed.rs::a_card_asks_first_and_a_no_holds`, `overterm-app src/tasks/tests/proposed.rs::after_three_the_person_allows_it_again`, `overterm-app src/tasks/tests/proposed.rs::a_shell_proposes_nothing` |
| `agentTaskScenario` (E2ERunner+AgentTask) | 5 | unit | a long text is read first, an edit is the person's, a sandbox that is made weaker: `overterm-tasks-view src/tests/proposed.rs::a_long_text_is_read_to_its_end_first`, `overterm-tasks-view src/tests/proposed.rs::it_says_when_its_agent_is_held_less` |
| `agentTaskScenario` (E2ERunner+AgentTask) | 5 | dropped | the stand-in's own steps (a repository, a tab, the agent is up), and the Inbox's card: here it lies over its pane wherever the person looks |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `agentTaskScenario`: a repository and a stand-in agent · a tab to propose from · off by default: the tool isn't listed · and a call is refused · on, it is · a shell with no agent proposes nothing · the caller's agent is up · in front, the proposal is the pane's sheet · it names the agent and the branch · and the tab asking · the text is said to be the agent's, its hidden characters shown · Return is Not Now's, and never its button's · its button takes a click a moment later · Not Now · a No starts nothing and says so · the same proposal isn't asked again · not in front, it waits as a card · one proposal waits a pane · the Inbox has it, its words whole · nothing was made yet · its button opens New Task · with the branch, where it starts and the text · it says who it is from · a long text asks to be read · and Create does nothing before it is · read to its end, it can be created · an edit is the person's · Create · the caller hears the branch, the folder and what changed · the worktree is there · the task's tab · its agent reads the edited text, under whose it is · \(agent.name), proposed from a sandbox: \(weaker ?  · the new pane is given no task_start · and a call from it is refused · the session keeps its mark · the caller still has it · three No's hold the pane's proposals · and the next is refused unasked · the header's Allow Again · lets it ask again
- `type`: typeable character

</details>

## `overview` — 51 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `overviewScenario` (E2ERunner) | 23 | kept | `agents::overview` |
| `overviewKeys` (E2ERunner) | 14 | kept | `agents::overview` |
| `overviewOwnTranscripts` (E2ERunner) | 2 | unit | checks 2–3, each Claude tab its own conversation: `overterm-agents src/conversations.rs::a_tab_has_its_own_conversation_and_no_other` |
| `overviewOwnTranscripts` (E2ERunner) | 1 | kept | "a second Claude tab in the folder": `agents::overview` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |
| `overviewOtherAgents` (E2ERunner) | 3 | unit | checks 4–5 and 7 (what Codex was asked and is doing, Gemini's last lines): `overterm-usage src/doing/tests.rs::what_codex_is_doing`, `overterm-agents src/screen.rs::the_last_lines_are_what_is_said_there` |
| `overviewOtherAgents` (E2ERunner) | 7 | kept | the rest (the tabs, the cards' sentences drawn, reading stopped when put away): `agents::overview` |

<details><summary>The checks</summary>

- `overviewScenario`: a tab · an agent tab · ⇧⌘A opens the overview · the tab waiting for you comes first · with its notification · what the session is about · what you asked, and what it is doing · and where · the plain tab is there too · and how long it has waited · the chip's list puts it first too · the Inbox says it in the same words · the overview's header says it in the Inbox's words · and the strip's chip · the strip is in the toolbar · an Agents card is one element that says its state in words · and nothing of it is said again inside it · the shell's card says what it is · it has the keyboard · Esc closes it · Esc closes it even when it lost the keyboard · a card goes to its tab · with the keyboard
- `overviewKeys`: the agent asks · it waits again · the waiting card has its question's answers · the highlight is on the first card · a card that asks nothing has none · the keys are said · → moves the highlight on · h moves it back · ← on the first stays · a card to answer · its choices are the screen's · and the overview stays open for the rest · 2 goes to the second card's tab · ↩ goes to the highlighted card's tab
- `overviewOwnTranscripts`: a second Claude tab in the folder · two Claude tabs in one folder: the second's card reads its own conversation · and the first's keeps the folder's newest, never the second's
- `type`: typeable character
- `overviewOtherAgents`: a Codex tab · a Gemini tab · the Gemini tab printed its line · a Codex card says what you asked, from its rollout · and what it is doing · a Codex read says no sentence about its session · a Gemini card shows its screen's last lines · and says its session isn't read · its lines and the sentence are drawn on the card · the overview put away stops reading

</details>

## `sessions` — 62 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `sessionsScenario` (E2ERunner) | 1 | unit | "the repo's sessions, newest first": `overterm-usage src/conversations/tests.rs::those_of_a_folder_and_below_it_the_newest_first` |
| `sessionsScenario` (E2ERunner) | 7 | kept | the rest (titles, worktree label, the running one, going to its tab, resuming): `agents::sessions` |
| `opencodeSessionsChecks` (E2ERunner+OpencodeSessions) | 6 | kept | `agents::sessions`; opencode's database itself is `overterm-usage tests/opencode.rs`, its list in the panel is the scenario's |
| `session` (E2ERunner) | 11 | kept | `window::session`, the shared helper's restore checks, asked once there |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |
| `editorSessionChecks` (E2ERunner+EditorSession) | 15 | kept | `agents::sessions` |
| `resumedAgents` (E2ERunner) | 2 | unit | checks 1–2, each Claude tab resumes its own conversation: `overterm-agents src/conversations.rs::a_tab_has_its_own_conversation_and_no_other`, `overterm-agents tests/start.rs::each_goes_on_with_its_own_conversation` |
| `resumedAgents` (E2ERunner) | 6 | kept | the split's panes, an older file, nothing typed into a shell: `agents::sessions` |
| `codexSessionsChecks` (E2ERunner+CodexSessions) | 6 | unit | checks 5–10 (the filter, the empty panel, no older page): `overterm-agents src/conversations.rs::a_few_words_find_it`, `overterm-agents src/conversations.rs::words_that_find_nothing_say_what_they_looked_for`, `overterm-agents src/conversations.rs::where_there_is_nothing_it_says_whose_were_looked_for`, `overterm-usage src/conversations/tests.rs::a_page_says_whether_there_are_older_ones` |
| `codexSessionsChecks` (E2ERunner+CodexSessions) | 7 | kept | the rest (listed, resumed by its id, the transcript in the right slot, Resume in New Tab): `agents::sessions` |

<details><summary>The checks</summary>

- `sessionsScenario`: the repo's sessions, newest first · with their titles and where they ran · labelled with its own worktree · a tab · the running one is known, by its --resume id · sessions · clicking it goes to its tab · another resumes in a new tab, where it ran
- `opencodeSessionsChecks`: an opencode database to read · the fixture's SQL · opencode's session is listed, newest first · …by what was typed, opencode's placeholder title left out · resumed in a new opencode tab where it ran · with its own flag
- `session`: every saved tab restored · pinned first, with its colour and name · the selection is restored · each in its directory · the split tab's two panes come back · each pane in its own directory · the saved pane has the keyboard · at the saved size · a change is autosaved · with the panes · a change is saved while another tab keeps changing
- `type`: typeable character
- `editorSessionChecks`: an editor · the editor's open files are saved with the session · with the one showing · and the editor open · paths only — an unsaved edit is written nowhere · the editor's part of the session · the files come back, a gone one left out · the one that showed shows · its caret where it was · the others are named, not read · the editor's column opens again · a file gone from disk is said, not an error · the bar says it on screen · an unread file is read when shown · its OK puts the bar away
- `resumedAgents`: a Claude tab resumes its own conversation · and the other Claude in the same folder its own, not the newest · the split's panes come back · its first pane resumes Claude's conversation · its second pane resumes its own agent · each pane keeps what it resumes for the next save · an older file's agent tab resumes its last conversation · nothing was typed into a shell
- `codexSessionsChecks`: Codex's session is listed beside the others · by what was typed · resumed by its own id · what isn't read is said · the filter keeps the session it names · every word must match · an empty filter keeps them all · a filter naming Codex that keeps nothing says so · the empty panel names the agents it reads · a short list offers no older page · the transcript takes the right slot · who said what, and the tool it ran · Resume in New Tab opens a Codex tab where it ran

</details>

## `usage` — 38 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `usageScenario` (E2ERunner) | 9 | unit | checks 4–5, 15–21 (the gauge's session, Claude's windows and spend, Codex's plan, windows and turn): `overterm-usage src/quota.rs::the_gauge_shows_the_session_and_else_the_fullest`, `overterm-usage src/claude.rs::a_list_of_limits_is_the_truth_and_all_of_it_is_shown`, `overterm-usage src/prices/tests.rs::every_model_costs_what_its_page_says`, `overterm-usage src/codex.rs::a_window_is_what_its_length_says`, `overterm-usage src/codex.rs::each_turn_is_its_own_models` |
| `usageScenario` (E2ERunner) | 15 | kept | the rest (an isolated run's files, View ▸ Usage, the pane, the gauge's words, the agents without a card): `agents::usage` |
| `usageBreakdownChecks` (E2ERunner+UsageBreakdown) | 10 | unit | checks 1–7 and 11–13 (the cuts, their sum, the limit's notice once a window): `overterm-usage src/totals/tests.rs::a_folder_below_a_checkout_counts_as_the_checkouts`, `overterm-usage src/totals/tests.rs::a_session_has_what_the_agents_that_it_started_used`, `overterm-usage src/totals/tests.rs::every_model_and_all_of_it`, `overterm-usage src/totals/tests.rs::a_week_has_eight_days_and_the_empty_ones_too`, `overterm-usage src/totals/tests.rs::no_cut_loses_or_doubles_anything`, `overterm-usage src/notices/tests.rs::a_limit_is_said_once_in_its_window`, `overterm-usage src/notices/tests.rs::whose_limit_it_is` |
| `usageBreakdownChecks` (E2ERunner+UsageBreakdown) | 3 | kept | the pane's cuts and bars, no notice while off: `agents::usage` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `usageScenario`: an isolated run reads its own files, not yours · an isolated run never runs your own claude for its usage · the gauge reads the limits without the pane · and it shows the session you are in · which is a session window · with nothing counted yet · View ▸ Usage exists · View ▸ Usage is ⌥⌘U · it opens the pane where the changes open · and the model is told it is showing · each gauge says its reading in words · the pane's icon buttons have names · the strip's gauge is named Usage and says 88% near the limit · both agents are found · Claude's windows are read · with its percentage · and a day's spend at list prices · Codex's plan comes off its rollout · its windows too · and the five-hour one is the session · and the turn's own tokens, not the session's running total · opencode, pi and Gemini CLI have no card and say why · …drawn under the cards: \"usage not readable\" · closing the pane stops the walking
- `usageBreakdownChecks`: the spend is cut by worktree, a subfolder under its checkout · …the earlier logs' folders their own rows · by session, its subagent in it · …Codex's rollout a session of its own · by model · by day, a bar for every day of the week · the cards' totals are the cuts' sum · the pane shows where it went · …and the days as bars · no notice while the setting is off · set at 80%, Codex's 88% window notifies · …and Claude's 42% doesn't · …once a window
- `type`: typeable character

</details>

## `inbox` — 78 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `inboxScenario` (E2ERunner) | 4 | unit | checks 7–8, 10, 13 (the question and its choices read off the screen, deny by its words, a numbered answer no question): `overterm-agents tests/answers.rs::a_question`, `overterm-agents tests/asked.rs::the_yes_and_the_no_that_are_certain`, `overterm-agents tests/asked.rs::what_stands_around_a_question_is_no_part_of_it` |
| `inboxScenario` (E2ERunner) | 11 | kept | the rest (⌘I, the card, blocked first, the summary, the glyph): `agents::inbox` |
| `answerKeysChecks` (E2ERunner+AnswerKeys) | 8 | kept | `agents::inbox` |
| `askingPane` (E2ERunner) | 8 | kept | `agents::inbox` |
| `inboxKeysChecks` (E2ERunner+InboxKeys) | 10 | kept | `agents::inbox` |
| `inboxReplyChecks` (E2ERunner+InboxReply) | 2 | unit | checks 2 and 4, who takes a reply: `overterm-agents tests/inbox.rs::words_go_to_an_agent_that_takes_them` |
| `inboxReplyChecks` (E2ERunner+InboxReply) | 6 | kept | the rest (listed, named, the reply typed then Return, empty sends nothing): `agents::inbox` |
| `inboxTruthChecks` (E2ERunner+InboxTruth) | 3 | unit | checks 2, 5–6 (the wait from its start, a failed entry dismissed, a waiting one not): `overterm-agents tests/attention.rs::it_waits_since_the_first_of_them_does`, `overterm-agents tests/inbox.rs::what_failed_is_let_go_of_unless_it_goes_by_itself` |
| `inboxTruthChecks` (E2ERunner+InboxTruth) | 8 | kept | the rest (Deny offered, the wait said, ⌘L, Ask Agent's targets): `agents::inbox` |
| `notificationAnswerChecks` (E2ERunner+NotificationAnswers) | 7 | unit | checks 1–3, 5, 9, 11, 13 (which buttons a notification offers and when): `overterm-notify src/tests/asking.rs::the_agents_own_choices_are_the_buttons`, `overterm-notify src/tests/asking.rs::nothing_is_offered_where_no_agent_waits_for_it`, `overterm-notify src/tests/asking.rs::a_choice_counts_once_and_only_where_it_was_offered`, `overterm-notify src/tests/asking.rs::words_are_taken_where_the_agent_takes_words`, `overterm-notify src/tests/asking.rs::the_settings_take_the_answers_away` |
| `notificationAnswerChecks` (E2ERunner+NotificationAnswers) | 7 | kept | the rest (what is typed into which pane, or nothing): `agents::inbox` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |
| `askingPaneReveal` (E2ERunner) | 2 | kept | `agents::inbox` |
| `printAgain` (E2ERunner+AnswerKeys) | 1 | kept | `agents::inbox` |

<details><summary>The checks</summary>

- `inboxScenario`: ⌘I opens the inbox · empty until something wants you · the agent is asking something · a waiting tab is in the inbox · blocked first · and the summary counts it · its question was read off the screen · with every choice · the diff above it · deny found by its words · and the card names it · the answer is on its screen · an answer's numbered list is no question: the card has no answers · the card's glyph says its state in words · ⌘I closes it again
- `answerKeysChecks`: a list that \(kind) the digit asks · Deny is pressed at a list that \(kind) the digit · and it is the No that arrives · the next approval is still asked · the second approval is read · the marked choice is pressed · and answers once · the list ends
- `askingPane`: the agent tab splits · the second pane's notification marks the tab · it is the pane that asks · the mark is the pane's that raised it · the card reads the asking pane's question · not the one with the keyboard · the question has left the screen · a card whose question has gone types nothing
- `inboxKeysChecks`: the Inbox is open · the header lists every key · and the key that gives the Inbox the keyboard · A is the card's don't-ask-again · Focus the Inbox gives it the keyboard · the Inbox's host takes keys · nothing else waits: the keyboard is the terminal's again · a finished entry offers Clear Finished · Clear Finished lets it go · the waiting one stays
- `inboxReplyChecks`: the agent's entry is listed · a question with no choices takes a reply · the agent named is the tab's · a plain shell waiting takes no reply · and nothing is typed there · the reply is typed · into the pane that asks, then Return · an empty reply sends nothing
- `inboxTruthChecks`: the card offers a Deny · the wait is counted from when it began · and said · the failed command is listed · a failed entry can be dismissed · a waiting one can't · dismissed, it leaves the list and its tab's mark goes · ⌘L with nothing selected says so · the new tab Ask Agent offers is New Task's agent · the agent's tab is a target · a shell whose pane runs an agent is a target
- `notificationAnswerChecks`: the notification offers the agent's choices · the notification offers the agent's choices, then Open · no reply field beside choices · it says the question and what it is about · a plain shell's notification answers nothing · and a press types nothing there · another question is read · a press for another question types nothing · a choice the question doesn't offer types nothing · a button answers the agent · no choices read: a reply field and Open · into the agent's pane, then Return · the setting off: Open alone · and a press types nothing
- `type`: typeable character
- `askingPaneReveal`: the second pane marks the tab again · going to the tab goes to that pane
- `printAgain`: the question is on the screen again

</details>

## `askAgent` — 37 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `askAgentScenario` (E2ERunner) | 2 | unit | checks 24 and 32, a token, a password and a key masked: `overterm-masking src/tests.rs::a_credential_is_known_by_its_shape`, `overterm-masking src/tests.rs::a_credential_is_known_by_the_name_before_it` |
| `askAgentScenario` (E2ERunner) | 34 | kept | the rest (the sheet, its targets, the prompt's order, the diff chip, the counts, the scrollback): `agents::ask_agent` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `askAgentScenario`: a pane · a command failed, with something worth selecting · the command's exit is known · the selection can be read · and libghostty says where it is · ⌘L opens the sheet · with the agent tab offered · and a new tab as the fallback · an existing agent chosen first · the failed command came with it · the prompt leads with what you typed · then the command and its exit · then the selection · the git diff chip is not offered outside a checkout · a tab in a checkout · the sheet opens there too · and the git diff chip is offered · but it is off until it is asked for · so the prompt has no diff in it yet · switching it on puts the diff in the prompt · the real diff, read from the checkout · the selection is still there · the sheet opens over a selection with secrets in it · its token and password are masked in what is typed · the sheet counts them · and says so on the sheet · then that they go unmasked · Send unmasked types it as it was · the next sheet masks again · a key is printed in the pane · ⌘L opens the sheet over it · the key is masked in what the sheet shows · and the sheet counts it · the pane still shows it as printed · the saved scrollback has it masked · so has Save Output
- `type`: typeable character

</details>

## `agents` — 198 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `agentsScenario` (E2ERunner+Agents) | 9 | unit | checks 4–10, 12–13 (each agent's launch: Codex's -c, opencode's environment, Gemini's files and policy, pi's extension, the token never held): `overterm-agents tests/start.rs::codex_reads_its_tools_from_two_settings`, `overterm-agents tests/start.rs::opencode_has_its_tools_and_denials_in_its_environment`, `overterm-agents tests/start.rs::gemini_reads_files_of_overterms`, `overterm-agents tests/start.rs::pi_is_told_to_say_when_it_waits`, `overterm-agents tests/start.rs::no_key_is_in_what_is_run` |
| `agentsScenario` (E2ERunner+Agents) | 3 | unit | checks 23, 25–26 (Gemini's choices read, opencode's dialog takes words, Gemini's digit without Return): `overterm-agents tests/answers.rs::a_dialog_and_whether_it_takes_words`, `overterm-agents tests/answers.rs::a_key_and_what_follows_it` |
| `agentsScenario` (E2ERunner+Agents) | 16 | kept | the rest (menus, the bridge, files for the user alone, panes recognised, marks and the Inbox): `agents::agents` |
| `agentHooksChecks` (E2ERunner+Agents) | 5 | unit | checks 2–3, 5–6, 9 (Claude's hooks, no key in them, the tab marked with the tool masked, working by hooks): `overterm-agents tests/start.rs::claude_code_has_all_of_it_and_the_denials_last`, `overterm-agents tests/hooks.rs::its_settings_hold_no_key_and_never_hold_it_up`, `overterm-agents tests/hooks.rs::its_tab_is_marked_while_it_asks`, `overterm-agents tests/hooks.rs::a_tool_is_said_by_what_it_acts_on_without_its_passwords`, `overterm-agents tests/hooks.rs::a_pane_goes_from_one_to_the_next` |
| `agentHooksChecks` (E2ERunner+Agents) | 5 | kept | the rest (the bridge takes hooks, the Inbox's card, the mark going, forgotten at the run's end): `agents::agents` |
| `agentReviewChecks` (E2ERunner+AgentReview) | 14 | kept | `agents::agents` |
| `askAgentSendChecks` (E2ERunner+Agents) | 19 | kept | `agents::agents`; the queue's rule alone is `overterm-agents tests/queue.rs::it_goes_when_the_hooks_say_that_the_turn_is_over` |
| `bridgeHintChecks` (E2ERunner+Agents) | 9 | kept | `agents::agents` |
| `killGuardChecks` (E2ERunner+Agents) | 4 | unit | checks 1–3, 5 (the kill rules on each launch, one word, last; none on Codex's): `overterm-agents tests/guards.rs::what_each_guard_refuses_and_what_it_lets_be`, `overterm-agents tests/guards.rs::all_of_them_go_into_one_word_or_one_file`, `overterm-agents tests/start.rs::claude_code_has_all_of_it_and_the_denials_last` |
| `killGuardChecks` (E2ERunner+Agents) | 7 | kept | the rest (a resumed agent, the panes' and header's words, the setting off): `agents::agents` |
| `policyProfileChecks` (E2ERunner+Agents) | 8 | unit | checks 1–7 and 16 (the profiles' rules by cluster class, one word, opencode's, no mode skipping permissions): `overterm-agents tests/guards.rs::a_cluster_is_guarded_where_it_is_production`, `overterm-agents tests/guards.rs::what_each_guard_refuses_and_what_it_lets_be`, `overterm-agents tests/guards.rs::all_of_them_go_into_one_word_or_one_file`, `overterm-agents tests/start.rs::no_mode_does_away_with_asking` |
| `policyProfileChecks` (E2ERunner+Agents) | 8 | kept | the rest (Codex not guarded, its chip, force-push off, the modes on the line): `agents::agents` |
| `promptQueueChecks` (E2ERunner+Agents) | 4 | unit | checks 2, 5, 8–9 (held without hooks and during a turn, one sent once it settles): `overterm-agents tests/queue.rs::it_goes_when_the_hooks_say_that_the_turn_is_over`, `overterm-agents tests/queue.rs::the_next_goes_after_the_turn_of_the_last` |
| `promptQueueChecks` (E2ERunner+Agents) | 10 | kept | the rest (what the header says, held at a question, paused and resumed): `agents::agents` |
| `quietAgentChecks` (E2ERunner+Agents) | 3 | unit | checks 2, 5–6 (quiet when nothing new, never idle, new words take it back): `overterm-agents src/watch.rs::an_agent_that_works_and_brings_nothing_is_quiet`, `overterm-agents src/watch.rs::a_clock_that_goes_on_is_nothing_new` |
| `quietAgentChecks` (E2ERunner+Agents) | 3 | kept | the tab, said, no notification by default: `agents::agents` |
| `sandboxChecks` (E2ERunner+Sandbox) | 22 | kept | `agents::agents`; refused, asked, said and restored in a window with made-up agents: `overterm-app src/agents/tests/isolated.rs`; Claude Code's sandbox is given to nobody until it was seen to hold |
| `start` (E2ERunner) | 1 | dropped | the Swift runner's own lookup of a scenario by its name |
| `scheduledPromptChecks` (E2ERunner+Agents) | 4 | unit | checks 3, 6–8 (held until its time, then sent; daily a day on): `overterm-agents tests/queue.rs::a_time_is_waited_for_and_others_go_past_it`, `overterm-agents tests/queue.rs::every_day_is_at_the_same_time_on_the_wall` |
| `scheduledPromptChecks` (E2ERunner+Agents) | 4 | kept | the rest (its item, the header, the session keeping it): `agents::agents` |
| `codexSandboxChecks` (E2ERunner+Sandbox) | 19 | kept | `agents::agents`; the profile and the person's own words: `overterm-agents tests/isolation.rs`, its line in a pane: `overterm-app src/agents/tests/isolated.rs::one_that_can_be_is_held` |
| `deniesChecks` (E2ERunner+Sandbox) | 20 | kept | `agents::agents`; what is denied: `overterm-agents tests/isolation.rs::codex_is_given_its_walls`, `overterm-app src/agents/walls.rs`; a refusal said on the pane isn't there |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character has a US key to press |

<details><summary>The checks</summary>

- `agentsScenario`: File has New \(agent.name) Tab · the arrow by + lists every agent (Agent.allCases) · the bridge listens · Codex gets the pane's server by -c, the token by name · opencode gets it in OPENCODE_CONFIG_CONTENT · with no Terraform root marked production, no Terraform rule · and Terraform's writes denied in OPENCODE_PERMISSION once a root is marked · Gemini gets a defaults file of Overterm's · and its Terraform, kill and profiles' policy at the admin tier · the policy holds them all · written for the user alone · the token named, never held · pi gets its notify extension, and no MCP · a shell tab · its shell is up · a pane's OVERTERM_MCP_URL is its own path · three agent tabs · \(agent.name) is recognised in its pane · Gemini's question marks its tab waiting · opencode's dialog marks its tab waiting · pi asks nothing: no mark · both are in the Inbox · Gemini's choices are read · and its card says what it asks · opencode's has no buttons, only its words · Gemini gets the digit and no Return · its question gone, the mark goes · opencode's too
- `agentHooksChecks`: the bridge takes hooks (agents.hooks) · Claude gets Overterm's hooks for its launch · the hooks file is the user's alone, and names the token without holding it · a hook's tab · a hook marks its tab waiting, the tool in its words · the secret in its command masked · the Inbox's card says the tool as data · allowed and running, the mark goes · the pane is working by its hooks · and forgotten once its run ends
- `agentReviewChecks`: a Codex tab in the checkout · an agent tab's menu offers the review · a shell's doesn't · the Ask Agent sheet opens over the work · named as Codex's work · its whole prompt shown before it goes · the branch, its commit, since it left main · what it was asked, said, and the diff · read from its own session file · never offered to itself · the diff since the base, what isn't committed too · asks for a review, not a change · outside a checkout it says there's nothing to review · and no sheet
- `askAgentSendChecks`: an Ask Agent target · a tab to stay in · its shell is up too · the sheet opens · Send is offered where the hooks speak · Send ↩, and Type It a keystroke away · Cancel puts it away · idle by its hooks: sent · Return pressed: it ran · staying here: the tab you were in is still in front · and it says what was done · its run ended: its hooks forgotten · mid-turn: queued for its end, never typed into it · nothing typed yet · sent once the turn ended · its hooks forgotten again · no hooks: typed only, Return yours · not staying: its tab is in front · and nothing ran
- `bridgeHintChecks`: the bridge serves, for the hint · a plain tab · an agent typed into a plain tab: its header says it has no Overterm tools · drawn in the header, with Copy · Overterm's own opencode tab says nothing · nor pi, which has no MCP · Copy puts the line that starts it with the bridge · and the header says what to do with it · dismissed, it goes for this run
- `killGuardChecks`: Claude Code's launch carries the kill rules · in the one --disallowedTools word, last · opencode's deny pkill · Codex isn't guarded against kills, and says so · nothing of it on Codex's line · a resumed agent carries them · a Codex tab · its pane knows it isn't guarded · its header says \"kills not guarded\" · a Claude tab's pane knows it was guarded · the setting off, no kill rules
- `policyProfileChecks`: a tab pinned to an unmarked acme-prod isn't production's · Claude Code's launch carries force-push, merge and prune rules · not the production cluster's where kubectl reaches none · still one --disallowedTools word · a tab pinned to production denies kubectl's and helm's writes · a tab pinned to a dev context doesn't · opencode's deny force-push · Codex isn't guarded, and says so · its pane knows the profiles weren't applied · its chip says \"not guarded\", a seat belt where it can · the chip is drawn · force-push off, its rules gone · Settings' mode is on the line · New Task's mode wins for its task · by default, no mode added · no offered mode skips permissions
- `promptQueueChecks`: a queue's tab · no hooks: queued, never sent on a guess · it says it waits for the hooks · the header says what is queued · held while the turn runs · held at a question · the turn just ended: settling · the first one is typed and sent once it settles · only the first · the rest paused once the agent's run ends · paused: nothing goes · resumed, the second goes · and the header's label is gone · the second's run ended too
- `quietAgentChecks`: a working agent's tab · a working agent with nothing new goes quiet · and says so · told nobody: the notification is off by default · an idle agent is never quiet · new words on its screen take it back
- `sandboxChecks`: a plain launch has no sandbox · a sandboxed task is created · a sandboxed task's tab · its pane knows it is sandboxed · the main repository's .git/info is denied, from the linked worktree · a Package.swift makes it a macOS project · loopback open by default (Y6) · the launch and the pane agree · one --settings, Overterm's sandbox file · it turns the sandbox on · it denies .git/info · it opens loopback, as the chip says · the hooks come with it · nothing written into the repository · the chip's words · its pane's header says it · loopback closed, said · still sandboxed with loopback closed · another file for another profile · Settings says Claude Code takes it · and Codex too · the pane's isolation is what a restore reads
- `start`: scenario exists
- `scheduledPromptChecks`: a prompt queued to schedule · its item · its time not come: held, and said · the header says when the next one goes · the session keeps it · sent once its time came · nothing sent before its time · daily: kept, a day on
- `codexSandboxChecks`: a sandboxed Codex task is created · a sandboxed Codex task's tab · Codex's pane knows it is sandboxed · Codex's launch and its pane agree · its line carries the permission profile · picked by default_permissions · no -s or --add-dir beside it · the shared .git is granted · and the linked worktree's own gitdir · written: the two git folders; read: config, hooks, info · network on, as local ports are wanted · Codex's chip says the network, not loopback · Codex's pane header says it · the setting closes Codex's network, line and chip alike · --full-auto conflicts, visibly · and Overterm's profile stays off that line · a permission mode with --sandbox conflicts too · a conflict still restores as Sandbox · nothing written into the worktree
- `deniesChecks`: the main checkout's launch is sandboxed · the task's worktree is another worktree from the main checkout · only Y8's credential paths, those there · the other worktree is denied reading · and writing · credentials denied reading · the bridge's token kept out of its commands (Y7) · a refusal hook for Bash, where hooks are on · Codex: the same worktree denied, the token filtered · the chip's help says the token is out of its commands · nothing refused yet · the refusal reaches its pane · its pane's header says what the sandbox refused · counted, the last one named · gone with its agent · the layout's agent pane is saved sandboxed · opened sandboxed, its profile made for where it opens · the layout's pane opens sandboxed · a sandboxed Try with… is made · every sibling is sandboxed
- `type`: typeable character

</details>
