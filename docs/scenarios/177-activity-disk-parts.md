# Activity and Disk — what of the Swift app's is here

Issue-tracker #177 (Ali). [The scenarios' list](177-activity-disk.md) has every check of the
nine Swift scenarios as they word it. This one says of each part how the Rust app stands to it,
by reading both: a line for what is asked together, and the test that holds it. How the lists
here are read: [README](README.md).

Lines: there 50 · there otherwise 5 · missing 1 · not yet 1 · left out 0 · dropped 0

| Here | Means |
|---|---|
| **there** | the Rust app does it, and the tests named hold it to it. A test is named as `crate path::test`, without the `overterm-` |
| **there otherwise** | the same need is met in another way, on purpose; why |
| **missing** | it isn't there. Nothing decided against it |
| **not yet** | it waits for the owner's decision |
| **left out** | on the owner's word |
| **dropped** | nothing here could be asked it |

A named test asks the same, not each of the part's checks one by one. "The core has it" means
that the rule is written and tested in `overterm-activity` or `overterm-disk`, and that nothing
in the window uses it.

**What the Swift app changed since 2.0.2**, up to 2.0.7, and how it is here:

| Swift, since | Here |
|---|---|
| Disk's Tools: several cleaned with one question; pnpm's store as two rows, with how much goes | the same: `disk-page src/tests/doing.rs::several_tools_are_asked_about_once`, `disk src/caches/tests.rs::pnpms_newest_store_is_pruned_and_the_older_go_to_the_trash` |
| A folder that Git tracks under other capitals isn't build output | the same: `disk src/git.rs::a_folder_that_git_writes_differently_is_tracked_all_the_same` |
| A line break of Windows' in a cell is quoted in CSV and one line in TSV | the same, in one place for every list: `activity src/export.rs::a_cell_is_text_whatever_it_begins_with` |
| Quieter lists: roomier rows, numbers at the right, dashes | the list is `overterm-resource-list`'s, for every page |
| Charts: a larger name and value, only the first line filled | the charts are `overterm-charts`', for every page |

## Activity: the lists

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| Processes | there | a tree or flat; by checkout, tab, agent, app, user or none; long groups cut and said; the scope from the computer to a tab | `activity-page src/tests.rs::it_is_arranged_by_keys`, `activity-page src/tests.rs::a_scope_is_narrowed_and_widened`, `activity-page src/tests.rs::it_folds_and_stays_folded`, `activity src/page/tests.rs::a_long_group_is_cut_and_says_how_many_are_left`, `activity src/page/tests.rs::the_other_groupings_say_whose_and_how_many` |
|  | there | whose each process is and why, by marks that a pane's programs carry; its part: agent, tool shell, server, build | `activity src/owner/tests.rs::a_panes_tree_has_its_roles_and_its_agent`, `activity src/owner/tests.rs::what_left_the_pane_is_told_apart`, `activity src/role.rs::a_role_is_read_from_the_first_words` |
|  | there | a checkout's containers in its group | `activity-page src/tests/errands.rs::containers_are_listed_with_their_checkout`, `docker src/tests/here.rs::what_runs_here_is_followed_for_another_page` |
|  | there | columns picked, moved, sorted and kept; the last quarter of an hour as a strip; what is new and what ended | `activity-page src/tests/errands.rs::the_next_page_looks_as_this_one_was_left`, `activity src/page/tests.rs::a_new_process_is_marked_and_an_ended_one_shown_once_more`, `activity-page src/tests/ended.rs::one_that_ended_says_how_once_its_shell_did` |
|  | there | words beside a name: a core held, an idle agent that burns, a server that moved to another port | `activity src/page/tests.rs::what_is_said_beside_a_name` |
|  | there | the filter's words, with units and `|`; one saved by a name | `activity src/filter/tests.rs::a_filter_finds_what_its_words_say`, `activity src/filter/tests.rs::numbers_are_read_with_their_units`, `activity-page src/tests/filters.rs::one_is_saved_by_a_name_shown_and_removed` |
|  | there | the order held while one works the list; follow and pause | `activity-page src/tests.rs::the_order_is_held_while_it_is_worked`, `activity src/page/tests.rs::a_page_is_held_in_its_order` |
|  | there | `activity.appServices`: an app's helpers counted under it, by who answers for them | `app src/owners.rs::a_reading_goes_by_what_the_person_set` |
| Listening | there | a row a holder and port, both families as one; connections paired; a port taken twice said; what a typed forward reaches | `activity src/ports/tests.rs::both_families_of_a_holder_are_one_row`, `activity src/ports/tests.rs::a_connection_is_one_line_with_both_its_ends`, `activity src/ports/tests.rs::a_forward_typed_in_a_pane_says_where_it_leads`, `activity src/ports/collisions.rs::a_port_may_be_split_between_the_families` |
|  | there | other users' listeners, launchd's jobs, known programs by name | `activity src/ports/tests.rs::what_others_listen_on_is_shown_once_it_is_checked`, `activity src/ports/tests.rs::a_known_program_and_a_job_are_named` |
|  | there | a port of a container, a forward, a tunnel and the bridge named as such, and freed by its owner | `activity-page src/tests/errands.rs::a_containers_port_is_freed_by_its_engine`, `activity-page src/tests/errands.rs::a_tunnel_is_closed_with_its_connection`, `activity-page src/tests/errands.rs::a_forward_is_stopped_by_who_started_it`, `app src/owners.rs::a_container_publishes_each_port_once` |
|  | there | `activity.unixSockets`: who holds a socket file | `activity-page src/tests/errands.rs::a_socket_that_is_a_file_is_listed_for_who_wants_it` |
|  | there | the blocks of ports that New Task reserved, under the list | `activity-page src/tests/verbs.rs::reserved_ports_are_named_under_what_listens`, `app src/tasks/tests/ports.rs::a_new_worktrees_panes_have_its_ports`, `app src/tasks/tests/ports.rs::a_worktree_that_goes_gives_its_ports_back` |
| Left Behind | there | what outlived its tab, its agent or an earlier Overterm, and why; Keep; Stop All Certain; asked about at the next start | `activity src/left_behind/tests.rs::a_closed_panes_tag_says_who_left_it`, `activity src/left_behind/tests.rs::what_an_agent_left_when_it_ended_is_told_with_its_ports`, `activity src/left_behind/tests.rs::what_goes_on_by_design_is_never_left_behind`, `activity-page src/tests/left_behind.rs::all_that_is_certain_goes_with_one_question`, `activity-page src/tests/left_behind.rs::what_the_person_keeps_isnt_left_behind`, `activity-page src/tests/earlier.rs::what_it_left_is_stopped_after_two_yeses_and_never_asked_again` |
|  | there | said on the agent's tab and in the Inbox | `activity-page src/tests/left.rs::what_an_agent_left_is_said_until_it_ends` |
| The side | there | the sections, the busiest, what the network can reach; cores, memory, pressure, network, disks, energy; a quarter of an hour of the computer | `activity src/page/tests.rs::the_busiest_come_first_once_there_is_a_second_reading`, `activity src/meters.rs::a_figure_is_said_or_left_out` |
|  | there | Disk with the room there is, a way to its page: a line of the figures and `4` | `activity-page src/tests/verbs.rs::the_room_on_the_disk_leads_to_its_page`, `disk-page src/tests/doing.rs::a_disk_that_is_almost_full_leads_here` |

## Activity: one process or port

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| The detail | there | command, where it belongs, what it runs under, ports, open files when asked, its charts | `activity-page src/tests/closer.rs::a_process_says_what_is_around_it`, `activity-page src/tests/closer.rs::a_port_says_who_has_it`, `activity-page src/tests/closer.rs::its_files_are_read_when_asked_for`, `activity-page src/tests/closer.rs::what_it_used_is_drawn` |
| What leads away from it | there | `g` to its tab, a port to its process | `activity-page src/tests/verbs.rs::a_process_leads_to_its_tab`, `activity-page src/tests/pills.rs::its_address_opens_at_once` |
|  | there | `r` its program in the file manager and ⌥r its folder; `e` a terminal in its folder; `i` Tab Info; `s` a sample of five seconds in a tab, on a Mac; its open files in a tab, where there is `lsof` | `activity-page src/tests/leading.rs::a_process_leads_to_its_folder_and_its_tab`, `activity-page src/tests/leading.rs::the_systems_own_tools_run_in_a_tab` |
|  | there | Open as https, Copy Port | lines of a port’s menu |
|  | there | `o` beside its tab as `browser.openLinks` says and ⌥o in the default browser, New API Request to a port, a draft as Swift's | `activity-page src/tests/verbs.rs::a_ports_address_is_opened`, `app src/host/tests/activity.rs::an_address_is_opened_as_set`, `api-page src/tests/manage.rs::a_request_to_a_port_is_a_draft` |
|  | there | Show on the Docker Page, in Kubernetes ▸ Forwards, in Database | `app src/owners.rs::an_owner_leads_to_its_page` |
| Asking an agent | there | `a`, or the menu: about the process, masked, told less where the agent is another checkout’s | `activity-page src/tests/asking.rs::a_process_is_told_of_in_whole_to_its_checkouts_agents_alone`, `activity src/brief/tests.rs::a_brief_says_where_a_process_runs_and_why`, `activity src/brief/tests.rs::only_the_agents_of_its_checkout_are_told_everything` |
|  | there | about the list, or the rows chosen in it, as a summary | `activity-page src/tests/asking.rs::a_list_is_told_of_as_a_whole`, `activity src/brief/tests.rs::a_list_is_told_by_what_stands_out` |
| Copying | there | rows as they are drawn, the number, the path, the command masked | `activity-page src/tests.rs::rows_are_text_without_a_secret` |
|  | there | Export List as CSV… | `activity-page src/tests/leading.rs::the_list_is_written_as_it_is_drawn`, `activity src/export.rs::a_list_is_written_as_it_is_drawn` |

## Activity: what changes something

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| Verbs | there | Stop as its kind asks, Force Quit, a signal, its tree, group and parent; several with one question; each read again before and after the yes | `activity-page src/tests/verbs.rs::everything_is_offered_in_one_order`, `activity-page src/tests/verbs.rs::a_foreground_job_is_interrupted_by_its_pane`, `activity-page src/tests/verbs.rs::several_are_stopped_with_one_question`, `activity-page src/tests/verbs.rs::an_app_is_asked_to_quit`, `activity-page src/tests/verbs.rs::who_took_its_number_gets_nothing`, `activity src/policy/tests.rs::what_ends_each_with_the_least_harm` |
|  | there | Suspend and Resume, in the background, a lower priority; what is stopped here asked about at the end | `activity-page src/tests/verbs.rs::what_is_suspended_here_is_resumed_here`, `activity-page src/tests/verbs.rs::a_priority_is_lowered`, `activity-page src/tests/errands.rs::the_last_window_asks_about_what_is_stopped` |
|  | there | Free a port: a process, a launchd job, AirPlay | `activity-page src/tests/verbs.rs::a_port_is_freed_by_its_holder`, `activity-page src/tests/errands.rs::a_launchd_service_is_stopped_by_its_command`, `activity-page src/tests/errands.rs::air_play_is_turned_off_in_the_settings` |
|  | there otherwise | a terraform that writes | only ever interrupted, here too where it is several levels down: `activity-page src/tests/verbs.rs::a_change_of_terraforms_is_interrupted` |
| Around a tab | there | closing a tab, a window or the app lists what would keep running, each to be stopped or left | `activity-page src/tests/leaving.rs::what_goes_on_is_named_before_a_quit`, `activity-page src/tests/leaving.rs::what_is_ticked_is_stopped_with_it`, `activity-page src/tests/leaving.rs::what_isnt_ticked_is_kept` |
|  | there | a worktree's removal names what works in it | `app src/tasks/tests/shown.rs::a_worktree_goes_only_with_what_was_said`, `activity src/inside.rs::what_works_in_a_folder_or_has_a_file_open_there_is_found` |
|  | there | a port in a pane's bar: opened, copied, freed | `activity-page src/tests/pills.rs::a_port_is_freed_from_its_bar`, `activity-page src/tests/pills.rs::the_tab_in_front_is_read_while_it_is_seen` |
|  | there | the switcher over any tab; other views lead here | `activity-page src/tests/switcher.rs::a_port_is_freed_without_the_page`, `activity-page src/tests/switcher.rs::it_goes_to_a_port_and_to_a_process`, `activity-page src/tests/links.rs::a_tab_is_all_that_is_listed`, `activity-page src/tests/links.rs::a_port_is_waited_for_until_a_key` |
|  | there | Tell Me When it ends, listens or is free | `activity-page src/tests/watching.rs::a_process_that_ends_is_said_on_its_tab`, `activity-page src/tests/watching.rs::a_port_that_listens_is_opened` |
| Agents' tools | there | `port_holder`, `port_list`, `proc_mine`, `proc_left_behind`, `proc_list` | `activity src/tools/tests.rs::an_agent_reads_of_its_own_pane`, `activity src/tools/tests.rs::a_port_that_nobody_is_seen_to_hold_isnt_said_to_be_free`, `activity src/tools/tests.rs::other_apps_are_only_added_up` |
|  | missing | `proc_stop`, off at first, asked every time | the core has it, and nothing offers it: `activity src/tools/tests.rs::the_person_is_asked_before_an_agents_process_is_stopped`, `activity src/agent_stop.rs::an_agent_stops_only_what_it_started` |
| On Windows and Linux | there otherwise | energy, wakeups, who keeps the computer awake; signals; others' use | what each system tells is in [rust.md](../rust.md#what-runs-on-the-computer); what it doesn't is a dash or refused with why: `activity src/policy/tests.rs::windows_ends_but_doesnt_signal` |

## Disk: the lists

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| Checkouts | there | every known checkout, with and without a tab, by class; what removing it frees; groups; `is:idle`; one inside another counted once | `disk-page src/tests/lists.rs::a_repositorys_worktrees_are_listed_with_the_tabs_own`, `disk-page src/tests/lists.rs::it_is_filtered_sorted_and_grouped`, `disk src/checkouts/tests.rs::a_repositorys_checkouts_lie_together_and_what_they_free_is_never_a_sum` |
|  | there | `is:merged`, and which agent made a worktree or works in it | `disk-page src/tests/lists.rs::a_merged_worktree_and_its_agent_are_said`, `git tests/program.rs::a_worktree_is_merged_once_its_branch_is_done_with`; one that only its pull request says is merged isn’t known here |
| Tools | there | the caches and what cleans each; several cleaned with one question; pnpm's older stores apart; the simulators | `disk-page src/tests/lists.rs::tools_say_what_their_caches_take`, `disk-page src/tests/doing.rs::several_tools_are_asked_about_once`, `disk-page src/tests/doing.rs::a_tools_command_is_typed_and_its_folder_moved`, `disk src/caches/tests.rs::pnpms_newest_store_is_pruned_and_the_older_go_to_the_trash` |
|  | there otherwise | Docker's four rows, by what its engine says, lead to its page's Clean Up | an engine behind ssh isn't asked from here, and the rows say so: `disk-page src/tests/doing.rs::dockers_rows_lead_to_its_page`, `disk-page src/around.rs::an_engine_says_what_its_containers_mount_and_its_own_takes` |
|  | there otherwise | Terraform's plugin cache | the one that `TF_PLUGIN_CACHE_DIR` names is listed, and never cleaned: roots link to it. The app keeps none of its own: `disk src/caches/tests.rs::terraforms_providers_are_listed_and_never_cleaned` |
|  | there otherwise | cleaning on Linux and Windows | the same checks; on Windows Docker's engine is asked through its pipe, and what it mounts is read as a path of this computer: `disk-page src/around.rs::who_works_in_a_folder_is_found_on_this_computer`, `disk-page src/around.rs::an_engine_behind_a_pipe_is_asked_and_none_is_none`, `disk src/place.rs::what_docker_says_on_windows_is_a_path_of_this_computer` |
| Folders | there | a checkout or a chosen folder from the inside, by class; the treemap; what changed since an earlier scan | `disk-page src/tests/folders.rs::a_checkout_is_opened_and_gone_through`, `disk-page src/tests/more.rs::the_treemap_is_a_picture_of_the_list`, `disk-page src/tests/more.rs::what_changed_is_told_against_the_scan_before`, `disk-page src/tests/more.rs::a_home_is_scanned_when_asked_and_not_again_by_itself` |
|  | there otherwise | `o` | shows it in the system's file manager; in the Swift app it is the Files panel, and ⌥o the Finder |
| Volume, Agents, What Grew | there | each figure with where it comes from; the agents' files, never cleaned; a checkpoint kept as the page closes | `disk-page src/tests/more.rs::volume_says_what_it_does_not_know`, `disk-page src/tests/more.rs::agents_keep_theirs`, `disk-page src/tests/more.rs::what_grew_is_told_since_a_checkpoint` |
| What was read before | there | the last start's readings with their age; nothing kept without the wish | `disk-page src/tests/lists.rs::what_was_read_is_there_the_next_time_with_its_age`, `disk-page src/tests/more.rs::without_the_wish_nothing_is_kept` |

## Disk: what takes something away

| Part (Swift) | Here | What | Where, or why |
|---|---|---|---|
| To the Trash | there | only what a rule names, nothing running in it, read again at the press, compared once it is there; several reviewed together; the name typed where it matters | `disk-page src/tests/doing.rs::a_folder_goes_once_it_was_said_yes_to`, `disk-page src/tests/doing.rs::what_begins_to_run_before_the_yes_keeps_it`, `disk-page src/tests/doing.rs::what_is_ticked_goes_with_one_question`, `disk-page src/tests/doing.rs::sources_are_refused_unasked`, `disk-page src/tests/doing.rs::a_checkout_with_a_production_root_is_typed`, `disk src/cleaner/tests.rs::what_moved_instead_is_put_back_and_the_rest_stays` |
|  | there | Delete Permanently…, of build output alone | `disk-page src/tests/doing.rs::build_output_alone_is_deleted_for_good` |
|  | there | a worktree by the window's own removal | `disk-page src/tests/doing.rs::a_worktree_goes_by_the_apps_own_removal` |
| A disk that is almost full | there | said once, with the way to Tools | `disk-page src/tests/doing.rs::a_disk_that_is_almost_full_leads_here`, `disk src/guard.rs::a_disk_under_the_line_is_told_of_once` |
|  | there | a command that failed for want of room marks its tab and its pane, until there is room | `disk-page src/tests/doing.rs::a_command_that_the_full_disk_failed_is_marked`, `disk src/space.rs::a_failure_is_the_disks_only_when_the_figure_or_the_screen_says_so` |
| Agents' tools | there | `disk_free`, `disk_checkout`, `disk_worktrees`, and `disk_trash`, asked every time | `disk src/tools/tests.rs::an_agent_reads_its_own_checkout_and_its_worktrees`, `disk src/tools/tests.rs::one_tool_asks_to_move_and_none_deletes`, `disk src/tools/tests.rs::the_person_is_asked_once_and_only_what_passes_moves` |
|  | there | `disk_free` says whether a command here failed for want of room | `disk-page src/tests/doing.rs::a_command_that_the_full_disk_failed_is_marked` |
| New Task | there | Clone Dependencies | New Task's tick and `agents.cloneDependencies`: `core-tasks tests/new.rs::the_dependencies_are_cloned_or_it_is_said`, `disk src/clone.rs::dependencies_are_cloned_or_not_there` |
