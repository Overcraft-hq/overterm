# Notes — what of the Swift app's is here

Issue-tracker #180 (Ali). [The scenarios' list](180-notes.md) has every check of the two Swift
scenarios as they word it. This one says of each part how the Rust app stands to it, by
reading both: a line for what is asked together, and the test that holds it. How the lists here
are read: [README](README.md).

Lines: there 55 · there otherwise 6 · missing 1 · not yet 0 · left out 0 · dropped 0

| Here | Means |
|---|---|
| **there** | the Rust app does it, and the tests named hold it to it. A test is named as `crate path::test`, without the `overterm-` |
| **there otherwise** | the same need is met in another way, on purpose; why |
| **missing** | it isn't there. Nothing decided against it |
| **not yet** | it waits for the owner's decision |
| **left out** | on the owner's word |
| **dropped** | nothing here could be asked it |

A named test asks the same, not each of the part's checks one by one. "The core has it" means
that the rule is written and tested in `overterm-notes`, and that nothing in the window uses it.

**What the Swift app changed since 2.0.2**, up to 2.0.7, and how it is here:

| Swift, since | Here |
|---|---|
| Space is Quick Look in the tree, and the arrows go on under it | missing, below |
| ⌥↩ types the note's path into the terminal | the same |
| mermaid 13, its pictures through the app's own DOMPurify; DOMPurify 3.5.2, markdown-it 15.2 | the same files: both apps draw `Resources/notes` |
| A quote or a bracket is found whatever mark follows it | never otherwise here: Rust compares characters, where Swift took a letter with its marks for one |

## The panel

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| The vault | there otherwise | which folder is the vault | none is looked for: it is chosen, or the folder in iCloud Drive is taken at a press. The Swift app has that one by itself: `notes-view src/tests/panel.rs::without_a_vault_it_says_so_and_looks_for_none`, `notes-view src/tests/panel.rs::the_folder_in_icloud_is_taken_on_a_press_alone`, `notes tests/vault.rs::the_folder_in_icloud_is_made_only_when_asked` |
|  | there | Obsidian's own list of vaults to choose from, another folder, a chosen one kept | `notes tests/vault.rs::obsidians_list_of_vaults_is_read`, `notes tests/vault.rs::a_vault_is_one_that_the_settings_name`, `app src/host/tests/notes.rs::a_chosen_vault_is_kept_and_its_daily_note_is_a_tab` |
|  | there | `.obsidian/` read and never written; its settings: new notes, attachments, link form, excluded files | `notes tests/vault.rs::obsidians_settings_are_read`, `notes tests/vault.rs::nothing_is_written_in_obsidians_folder`, `notes tests/vault.rs::excluded_notes_are_not_shown_and_still_found`, `notes-view src/tests/panel.rs::obsidians_own_files_are_no_news` |
|  | there | a checkout's `docs/` beside it, named as such, never an agent's | `notes-view src/tests/panel.rs::a_checkouts_docs_stand_beside_the_vault` |
|  | there | read only while it shows, followed by a watcher then; a note that is only in the cloud named and not fetched | `notes-view src/tests/panel.rs::it_reads_only_while_it_is_shown`, `notes tests/vault.rs::an_index_reads_only_what_changed`, `notes tests/vault.rs::a_note_that_is_away_is_said_to_be` |
| The tree | there | folders first, Obsidian's order, only open ones with what is in them; the note in front shown where it is | `notes-view src/tests/lines.rs::folders_come_first_and_only_open_ones_have_their_notes_under_them`, `notes-view src/tests/panel.rs::a_note_is_found_and_opened_and_the_tree_shows_where_it_is`, `notes tests/vault.rs::the_tree_is_in_obsidians_order_with_placeholders_by_their_names` |
|  | there | the filter by name, a tag's notes | `notes tests/vault.rs::a_tree_is_filtered_by_name`, `notes-view src/tests/lines.rs::a_tags_notes_stand_without_their_folders` |
|  | there | from the filter: ↑↓ walk the tree, Return opens the first note even where a folder stands above it | `notes-view src/tests/panel.rs::the_filter_walks_the_list` |
|  | there | the filter’s “Search Contents for …” | `notes-view src/tests/panel.rs::what_no_note_is_called_is_looked_for_in_them`; as a button under “No note is named …” |
|  | there | a row's menu and keys: new note, drawing and folder, open, copy the link, a terminal there, insert the path, reveal, copy the path, rename, trash | `notes-view src/tests/panel.rs::a_new_note_is_asked_a_name`, `notes-view src/tests/panel.rs::a_new_name_is_written_into_the_links`, `notes-view src/tests/panel.rs::the_trash_is_asked_first`; the menu itself has no test |
|  | there | Space shows the file in Quick Look, and goes on with the arrows | `notes-view src/tests/quick_look.rs::space_shows_the_selected_note`; on a Mac, as no other system has such a thing |
|  | there | a drop into a folder moves it, with the links that would break | `notes-view src/tests/panel.rs::a_drop_moves_it_into_the_folder`, `notes tests/notes.rs::a_drop_goes_into_a_folder_or_nowhere`, `notes tests/notes.rs::a_rename_writes_only_the_links_it_would_break` |
|  | there otherwise | New Folder | asks its name first; the Swift app makes “Untitled” and renames it |
| Under the tree | there | Backlinks, Outline, Tags and Tasks of the note in front; what it links to, and Create for what isn't written | `notes-view src/tests/lines.rs::what_stands_beside_a_note`, `notes tests/notes.rs::the_index_answers`, `notes tests/made.rs::a_link_not_written_yet_is_made_where_it_is_then_found` |
|  | there | open tasks by note, filtered, with their dates; ticked where they are written | `notes tests/made.rs::open_tasks_are_listed_by_note`, `notes tests/made.rs::open_tasks_are_filtered_by_their_words_or_their_note`, `notes tests/made.rs::a_tasks_dates_are_read`, `notes-view src/tests/panel.rs::a_task_is_ticked_where_it_is_written` |
| What is done to a note | there | a rename, a move, a trash and a tick into closed notes and open ones; what couldn't be written said | `notes-view src/tests/panel.rs::an_open_notes_links_follow_in_its_text`, `notes-view src/tests/panel.rs::a_note_closed_meanwhile_is_written`, `notes-view src/tests/panel.rs::what_was_written_and_what_was_not_is_said`, `notes tests/vault.rs::a_file_goes_to_the_trash` |
|  | there | Undo Overterm's Last Note Change, for a week | `notes tests/undo.rs::a_rename_is_put_back_with_its_links`, `notes tests/undo.rs::the_newest_are_kept_for_a_week`, `notes tests/undo.rs::the_question_says_what_and_when` |

## A note in the editor

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| Modes | there | source, Live Preview, reading view, each by its key; what is hidden is seen on the caret's line; a press ticks or follows | `editor src/tests/live.rs::markup_is_seen_where_the_caret_is`, `editor src/tests/live.rs::a_press_ticks_opens_or_places_the_caret`, `editor src/tests/live.rs::edits_undo_and_composing_go_on`, `app src/host/tests/notes.rs::a_notes_text_is_in_live_preview`, `app src/document.rs::a_note_is_read_and_a_task_in_it_is_ticked` |
|  | there | a link followed: another note, a heading, a block, a file, an address | `notes-view src/tests/links.rs::a_link_is_followed_with_the_panel_away`, `notes tests/notes.rs::a_link_means_what_obsidian_says_it_does` |
|  | there | the pointer resting on a link shows the first lines of its note, or the section | `notes-view src/tests/links.rs::a_glance_at_where_a_link_goes`, `editor src/tests/note.rs::a_link_is_told_of_and_followed`, `notes tests/made.rs::a_link_is_found_where_the_pointer_is`, `notes tests/made.rs::a_glance_is_the_first_lines_or_the_section` |
|  | there | code named in a note (`src/a.swift:42`) opens at its line, and is shown when the pointer rests on it; in the reading view a press opens it | `notes-view src/tests/links.rs::a_place_in_the_code_is_found_in_an_open_checkout`, `notes-view src/tests/links.rs::a_glance_at_where_a_link_goes`, `app src/host/tests/notes.rs::code_a_note_names_is_gone_to`, `notes tests/made.rs::a_mention_is_a_path_with_a_folder_or_a_line`, `notes tests/made.rs::a_mention_names_a_file_of_its_checkout_only`, `notes tests/made.rs::a_mentions_code_is_shown_when_it_is_a_small_text` |
| Writing | there | Return goes on with a list, a task or a quote, and ends an empty one | `editor src/tests/note.rs::return_goes_on_with_a_list`, `notes tests/notes.rs::keys_write_markdown` |
|  | there | `[[`, `[[Note#`, `#tag` and a property's name completed; never the text's own words | `editor src/tests/note.rs::a_link_is_offered_and_closed`, `editor src/tests/note.rs::tags_properties_and_commands_are_offered`, `editor src/tests/note.rs::a_notes_words_are_not_offered`, `app src/host/tests/notes.rs::a_note_is_written_with_what_its_vault_has`, `notes tests/graph.rs::candidates_come_from_the_vault` |
|  | there | `/` at a line's start: headings, a list, a task, a table, a callout, the date | `editor src/tests/note.rs::tags_properties_and_commands_are_offered`, `notes tests/notes.rs::a_slash_offers_what_can_be_put_there` |
|  | there | Bold, Italic and Toggle Task (Markdown) | `editor src/tests/note.rs::markdowns_keys`, `notes tests/notes.rs::keys_write_markdown` |
|  | there | an address pasted over words makes them a link | `editor src/tests/note.rs::an_address_over_words_is_a_link`, `notes tests/notes.rs::keys_write_markdown` |
|  | there | a picture pasted, or pictures and PDFs copied as files, are kept as attachments and embedded | `app src/host/tests/notes.rs::a_picture_pasted_into_a_note_is_kept_in_its_vault`, `notes tests/made.rs::a_pasted_picture_is_named_and_shown_as_obsidian_does`, `notes tests/made.rs::what_is_pasted_is_kept_where_attachments_go` |
|  | there otherwise | a template put into the note that is open | by ⌘K’s Insert Template rows; a note’s right-click menu has no list of them, as the Swift app’s has: `app src/host/tests/notes.rs::a_template_is_put_into_the_note`, `notes tests/made.rs::a_template_is_filled_in` |
|  | there | a heading folds what is under it | `editor src/tests/note.rs::a_heading_folds_what_is_under_it`, `editor src/folding.rs::a_heading_has_what_is_under_it`, `notes tests/notes.rs::headings_fold_what_is_under_them` |
| A block of shell | there otherwise | ▶ in the reading view and Run Code Block in Terminal (⌘K, with the caret in the block): asked with all of it and where it goes, then typed and run | a note is a tab of its own here, so there is no selected terminal behind it: at a free prompt beside it, or else in a new terminal in the note's checkout; never where a program could hear it: `app src/host/tests/notes.rs::a_block_is_asked_about_and_run`, `notes-view src/tests/reader.rs::a_press_in_it_is_a_link_or_a_task`, `notes tests/notes.rs::a_shell_block_is_a_command` |
| Code and notes | there | Copy Link for Notes on a line of code or the lines selected | `app src/host/tests/notes.rs::code_is_named_for_a_note_and_the_notes_that_name_it_are_found`, in the menu too: `editor src/tests/menu.rs` |
|  | there | Notes Mentioning This File, which opens the search at the notes with its path | `app src/host/tests/notes.rs::code_is_named_for_a_note_and_the_notes_that_name_it_are_found` |

## The reading view

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| The page | there | Markdown, properties, callouts, tasks, embeds, formulas, code, diagrams; the vault's pictures, sound, film and PDFs; nothing the note brings runs | `notes-view tests/page.rs`, `notes-view src/tests/page.rs::a_note_is_handed_with_what_its_links_mean`, `notes-view src/tests/page.rs::notes_in_notes_end`, `notes-view src/tests/page.rs::only_the_apps_files_and_the_vaults_are_served`, `notes-view src/tests/page.rs::the_page_goes_nowhere` |
|  | there | drawn anew as the text changes, a link and a task pressed, tags | `notes-view src/tests/reader.rs::it_draws_what_the_editor_holds`, `notes-view src/tests/reader.rs::a_press_in_it_is_a_link_or_a_task` |
|  | there | words found in it | `notes-view src/tests/reader.rs::words_are_found_in_it` |
|  | there | a picture of elsewhere is fetched by the app, at a press or by the setting, with nothing of the person's sent | `notes-view src/remote.rs::only_an_image_is_taken_and_nothing_of_the_person_is_sent`, `notes-view src/remote.rs::where_a_request_goes` |
|  | there | printed, and as a PDF | `notes-view src/tests/reader.rs::it_is_printed_as_it_is_now`, `app src/host/tests/notes.rs::a_printed_note_is_brought_as_it_is_read` |
|  | there | ⌘Z in the page takes a tick back, and ⇧⌘Z puts it again | `app src/document.rs::a_note_is_read_and_a_task_in_it_is_ticked` |
| Bases and queries | there | Dataview's tables and lists, Obsidian's bases with their views, filters, formulas, groups and sums | `notes tests/tables.rs::a_query_makes_a_table_of_the_notes`, `notes tests/tables.rs::an_expression_gives_what_obsidian_gives`, `notes tests/tables.rs::every_view_and_its_options_are_read`, `notes tests/tables.rs::what_cant_be_run_is_said_and_never_guessed`, `notes-view src/tests/reader.rs::a_base_is_what_it_lists` |
| Canvas | there | a `.canvas` as its cards, never written | `notes-view src/tests/reader.rs::a_canvas_is_its_cards`, `notes tests/drawings.rs::every_kind_of_card_and_edge_is_read` |
| On Windows and Linux | missing | the reading view, bases, canvases and drawings as pages | there is no web view for them there yet: each opens as its text and says so |

## Drawings

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| A drawing | there | opened on Excalidraw's canvas, saved as the plugin's file with every other byte kept; one that another wrote meanwhile isn't written over | `notes tests/drawings.rs::a_change_keeps_everything_else`, `notes tests/drawings.rs::any_drawing_keeps_its_bytes`, `app src/document.rs::what_is_drawn_is_saved`, `app src/document.rs::nothing_is_drawn_over_anothers`, `notes-view src/tests/reader.rs::a_drawing_is_drawn_on` |
|  | there | New Drawing where the plugin has them | `notes-view src/tests/panel.rs::a_new_drawing_is_where_the_plugin_has_them`, `notes tests/drawings.rs::the_plugins_settings_are_read_and_its_defaults_without_it` |
|  | there | in a note and on a canvas as its picture | `notes-view src/tests/page.rs::a_drawing_in_a_note_is_handed_as_its_scene` |
|  | there | Copy Drawing as PNG and SVG, Export Drawing… | `notes-view src/tests/about.rs::the_drawing_in_front_is_made_into_a_picture` |
| Drawn of something | there | Draw This Compose Stack, Terraform Plan, Kubernetes Tree: what the page shows at that moment, masked, as a new drawing where the plugin has them; with nothing shown, no vault or no Mac it says why. A tree has kinds, names and the app's own words for how each is, where the Swift app adds the cluster's | `app src/drawings/tests.rs::a_plan_is_what_it_changes_and_what_that_reads`, `app src/drawings/tests.rs::a_tree_is_drawn_by_kinds_and_names_alone`, `app src/drawings/tests.rs::a_stack_is_its_services_and_what_they_wait_for`, `app src/host/tests/notes.rs::what_cannot_be_drawn_is_said`, `notes-view src/tests/diagrams.rs::what_a_page_shows_is_a_new_drawing_without_its_secrets`, `notes-view src/tests/diagrams.rs::without_a_vault_the_panel_offers_one`, `notes tests/drawings.rs::what_depends_on_something_is_drawn_above_it`, `notes tests/drawings.rs::every_word_of_a_diagram_is_masked` |

## The graph

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| Graph View | there | around the note in front or of the whole vault; orphans, what isn't written; dragged, zoomed, opened; found by a name; the folders' colours | `notes-view src/tests/graph.rs::it_is_around_the_note_in_front_or_of_the_whole_vault`, `notes-view src/tests/graph.rs::the_pointer_opens_drags_and_zooms`, `notes-view src/tests/graph.rs::a_note_is_found_by_its_name`, `notes-view src/tests/graph.rs::it_is_laid_out_only_for_other_links` |

## Notes from elsewhere in the app

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| Daily notes | there | today's, the one before and after, by the plugin's folder, format and template | `notes-view src/tests/panel.rs::todays_note_and_the_days_beside_it`, `notes tests/made.rs::todays_note_is_made_from_the_template_once`, `notes tests/made.rs::daily_notes_are_found_by_their_day` |
| Quick Note | there | a line or a task into today's note or the branch's | `notes-view src/tests/keeping.rs::a_quick_line_goes_under_its_time_in_todays_note`, `notes-view src/tests/keeping.rs::a_quick_line_goes_into_the_branchs_note`, `notes-view src/tests/keeping.rs::it_goes_into_the_open_text` |
| A terminal's output | there | the last command's, or what is selected, into today's note, masked; none where Terraform printed a secret | `notes-view src/tests/keeping.rs::what_a_terminal_printed_goes_to_todays_note`, `notes tests/made.rs::terminal_text_is_fenced_under_its_command` |
| ⌘K | there | the vault's notes among the rows, and Create Note “…” | `app src/host/tests/notes.rs::the_palette_opens_a_note_and_makes_one`, `palette src/tests.rs::what_is_typed_makes_rows`, `notes tests/made.rs::a_palette_offers_notes_once_something_is_typed` |
| ⌘F | there | the notes’ names and contents beside the terminal and the files, in a scope of their own and among All | `search src/tests.rs::the_notes_have_a_scope_where_there_is_a_vault`, `notes tests/tables.rs::a_search_finds_the_lines_that_have_every_word` |
| A branch's note | there | Note for This Branch, by its template | `notes-view src/tests/keeping.rs::a_branchs_note_is_made_once_and_opened` |
|  | there | its mark with the open tasks on a worktree’s row, on the strip and in the pull request’s pane | `notes-view src/tests/branches.rs::the_strip_says_that_the_branch_has_a_note`, `notes-view src/tests/branches.rs::the_first_note_of_a_branch_is_known_as_it_is_made`, `overgit src/tests.rs::a_worktree_says_that_its_branch_has_a_note`, `pullrequests src/tests.rs::the_branchs_note_stands_over_its_pull_request`; a right click on the strip’s button doesn’t offer to hide it yet, as on none there |
|  | there | New Task offers it as the brief | `notes-view src/tests/branches.rs::a_branchs_note_has_a_brief`, `tasks src/tests.rs::the_branchs_note_is_offered_as_what_to_do`, `app src/tasks/tests.rs::the_sheet_offers_what_the_branchs_note_says` |
| A pull request's note | there | Review Note for This Pull Request, and Post Review Note as a Comment…, asked with its text | `notes-view src/tests/reviewed.rs::a_pull_requests_note_is_made_once`, `notes-view src/tests/reviewed.rs::a_note_is_posted_as_it_was_shown_or_not_at_all`, `notes-view src/reviewed.rs::a_note_is_sent_only_where_it_says` |
| A session's note | there otherwise | Save Session to Note: the task, commits, files and cost, linked from the branch's note | `notes tests/made.rs::a_session_is_a_note_of_what_was_asked_and_done`, `notes tests/made.rs::a_branchs_note_lists_its_sessions`, `notes-view src/tests/branches.rs::a_session_is_saved_beside_its_branchs_note`, `app src/tasks/tests/saved.rs::a_tasks_session_is_saved_as_a_note`; how long the session took isn't said, and the pull request only where the task has it |
| A note's history | there | its last commits as a review, where the vault is in git | `notes-view src/tests/about.rs::a_notes_history_is_its_last_commits` |

## Agents

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| Asked by the person | there | Ask an Agent About This Note…, all shown first, masked | `notes-view src/tests/about.rs::an_agent_is_handed_the_note_as_it_is_open`, `notes-view src/tests/about.rs::a_long_note_is_cut_at_its_end` |
| Their tools | there | `notes_search`, `notes_read`, `notes_base_query`, `notes_branch` over the folders open to them; `agents: false` keeps a note out | `notes-view src/tests/agents.rs::the_tools_are_swifts`, `notes-view src/tests/agents.rs::a_note_is_read_with_what_is_linked_and_open`, `notes-view src/tests/agents.rs::a_search_finds_what_is_open_to_agents`, `notes tests/vault.rs::a_scope_follows_links_before_it_allows`, `notes tests/vault.rs::a_note_keeps_itself_from_agents` |
|  | there | `notes_add`, off at first, asked every time | `notes-view src/tests/agents.rs::a_note_is_added_only_at_a_yes`, `notes-view src/tests/agents.rs::the_folder_is_looked_at_again_after_the_yes` |
|  | there otherwise | `notes_draw` | asks every time, with the words in it, until the owner says otherwise; the Swift app asks nobody: `notes-view src/tests/agents.rs::an_agents_drawing_is_a_new_file_the_person_said_yes_to`, `notes-view src/tests/agents.rs::no_drawing_is_added_without_a_yes` |
