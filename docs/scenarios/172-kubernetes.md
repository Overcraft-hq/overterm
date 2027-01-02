# Kubernetes' page — what of the Swift app's is here

Issue-tracker #172 (Ali). [171's list](171-kubernetes.md) has every check of the six
Swift scenarios as the scenario words it, 3,016 of them. This one says of each part how the
Rust app stands to it, by reading both: a line for what is asked together, and the test that
holds it. How the lists here are read: [README](README.md).

Lines: there 179 · there otherwise 24 · missing 10 · not yet 8 · left out 3 · dropped 10

| Here | Means |
|---|---|
| **there** | the Rust app does it, and the tests named hold it to it. `glance::x` is a test of the page, `overterm-kubernetes src/tests/glance.rs`; another is named as `crate path::test`, without the `overterm-` |
| **there otherwise** | the same need is met in another way, on purpose; why |
| **missing** | it isn't there. Nothing decided against it |
| **not yet** | it changes a cluster in a way that waits for the owner's decision: Helm's writes, GitOps' verbs, deletes that take others with them |
| **left out** | on the owner's word |
| **dropped** | nothing here could be asked it |

A named test asks the same, not each of the part's checks one by one. None of it has been
tried in the real window by a scenario (`desktop/crates/e2e/src/areas/kubernetes` has none
yet), nor with a real cluster.

**On Windows** the page reaches a cluster by the same socket (`the_apps_own_client_asks_by_the_socket`,
`a_list_is_followed_through_kubectl`). Nobody has looked at the page on that system yet, and what
opens a terminal is tried there only up to the line that it runs.

**What the Swift app changed since 2.0.2**, up to 2.0.7, and how it is here:

| Swift, since | Here |
|---|---|
| A kubeconfig is read as `kubectl` reads it: a program by a relative path, a broken file, a secret of several lines; never another file's cluster of the same name | the same: `kube tests/contexts.rs::a_program_named_by_a_path_is_looked_for_where_kubectl_does`, `::a_part_that_is_from_another_file_makes_it_another`, `::a_file_that_breaks_and_stays_broken_is_said` |
| A custom resource's own Namespace column isn't where it is | the same: `kube-rows tests/reading.rs::a_row_belongs_where_its_metadata_says_then_where_it_was_asked_for` |
| A manifest that an error quotes is left out everywhere, in Go's form too | the same: `kube-rows src/manifest.rs::a_text_ends_where_swift_ends_it` |
| A GitOps object suspended or changed elsewhere is noticed; "same image" only where the app deploys | the same: `kube-gitops tests/objects.rs::a_row_that_came_after_its_object_is_held_against_it`, `kube-gitops tests/checkout.rs::the_same_image_counts_where_it_is_deployed_to` |
| An app of marks isn't Healthy when nothing is known of its only workload | the same: `kube-gitops tests/apps.rs::what_is_unknown_is_said_and_what_failed_comes_first` |
| A file of Overterm's own that can't be read is laid aside, never written over | the same: `kubernetes src/remembered.rs::bindings_that_cant_be_read_are_laid_aside`, `forwards::a_file_that_cant_be_read_is_said_and_laid_aside` |
| An agent gets no leave to write where the entry isn't understood | no agent writes at all |
| The warning on a pane's `kubectl` follows a `kubectx` | the same: `kubernetes src/tests/typed.rs::a_plain_one_follows_the_current_context` |

## `kubernetes` — 2016 checks

| Part (Swift) | Checks | Here | What | Where, or why |
|---|---|---|---|---|
| `kubernetesScenario` | 81 | there | the run reads its own kubeconfig alone; contexts and their class by the entry, never by a name | `kube tests/contexts.rs::no_run_of_a_test_reads_a_file_that_isnt_its_own`, `kube tests/contexts.rs::a_link_to_the_persons_file_is_followed_and_refused`, `kube tests/contexts.rs::nothing_but_a_person_makes_a_context_production`, `kubernetes src/tests.rs::production_is_what_was_marked`, `kube tests/contexts.rs::contexts_are_grouped_and_hidden_ones_counted` |
|  |  | there | the list: the server's columns, rows only, followed by one watch, a filter by words and by labels, all namespaces, wide columns, a context picked and the namespace as it was left | `kubernetes src/tests.rs::only_the_kind_that_is_shown_is_followed`, `kube-rows tests/showing.rs::a_list_shows_kubectls_columns`, `kubernetes src/tests.rs::a_filter_is_held_to_the_rows_and_asks_only_for_labels`, `kube-rows tests/meaning.rs::a_filter_asks_what_its_words_say`, `kubernetes src/tests.rs::namespaces_are_picked_and_remembered`, `kubernetes src/remembered.rs::it_comes_back`, `kube-rows tests/showing.rs::a_row_is_said_in_words` |
|  |  | there | hidden it asks nothing, its watches end; switched off it says so and every proxy and forward ends | `kubernetes src/tests.rs::nothing_is_read_before_it_is_looked_at`, `kubernetes src/tests.rs::a_page_that_goes_closes_what_it_had_open`, `kubernetes src/tests.rs::off_is_off`, `forwards::turned_off_and_on_they_are_as_after_a_restart` |
|  |  | there | CPU and Memory columns in the Pods list, before Age | `used::the_pods_say_what_they_use_and_are_sorted_by_it`, `kube-rows tests/showing.rs::what_is_used_stands_before_the_age_and_sorts_by_what_is_known` |
| `kubernetesAPIDocs` | 33 | there | Kubernetes' own documents in an object's YAML while it is edited: hover, completion, fields marked that the cluster doesn't know, Explain with its fields and the kubectl line; read only as somebody asks | `docs::a_field_is_explained_when_somebody_presses`, `docs::a_field_is_offered_as_it_is_typed`, `docs::a_field_that_the_cluster_doesnt_know_is_marked_once_its_document_is_read`, `docs::what_failed_is_said_and_isnt_asked_again_and_again` |
|  |  | there | The same in a manifest file of a bound checkout, in the editor's own tab | `manifest::its_fields_are_its_bound_clusters` |
| `kubernetesAgentTools` | 22 | there | the tools, off and on, production first, no value of a Secret, GETs alone | `kube-agents src/tests.rs::the_tools_are_the_ones_that_swift_has`, `kube-agents src/tests.rs::no_tool_knows_how_something_is_changed`, `kube-agents src/tests.rs::production_is_said_first`, `kube-agents src/tests.rs::a_context_that_is_not_there_is_said_with_those_that_are`, `kube-agents src/tests/objects.rs::a_secret_and_a_config_map_are_told_by_their_rows`, `kube-agents src/tests/why.rs::no_tool_lets_a_secret_through`, `agents::what_is_switched_off_gives_agents_nothing` |
| `kubernetesAgentWrites` | 39 | left out | `k8s_scale`, `k8s_restart`, `k8s_delete_pod`, `k8s_apply` and their questions | no agent changes anything in a cluster here: `kube-agents src/tests.rs::no_tool_knows_how_something_is_changed`. `kubernetes.agentWrites` says so where it is set |
| `kubernetesApply` | 83 | there | the YAML in memory, followed until somebody types, what changed meanwhile said, the server's trial as the difference, asked, sent once; another manager's fields named and taken only by a question that says so | `editing::a_text_follows_until_somebody_types`, `editing::edits_are_tried_asked_and_applied_once`, `kube src/ways/changes/tests.rs::a_text_is_tried_and_then_applied_once`, `kube src/ways/changes/tests.rs::a_field_of_anothers_is_taken_over_only_as_the_question_says`, `kube-detail src/yaml/edit/tests.rs::what_another_keeps_is_named`, `kube-detail src/yaml/edit/tests.rs::what_would_change_is_shown_without_a_password`, `kube-detail src/yaml/edit/tests.rs::the_text_has_nothing_of_the_servers_and_no_password` |
|  |  | there otherwise | on production the name is typed; another manager's fields are never taken there | `editing::on_production_the_name_is_typed_and_nothing_taken_over` (the owner's word: applying on production is typed) |
|  |  | there otherwise | a Secret's text with masked values | a Secret and a ConfigMap have no text to edit, their values aren't read for it: `editing::a_secret_and_a_config_map_have_no_text_to_edit` |
|  |  | there otherwise | the text beside a terminal, with the page away | Beside the Terminal puts it at the right of the window, where Swift has a tab of the editor's: `editing::the_text_stands_beside_a_terminal` |
|  |  | there | a checkout's manifest: its bar, its difference with the cluster, Apply after one question | `manifest::a_file_is_compared_asked_about_and_applied`, `manifest::a_fault_keeps_all_of_it`, `manifest::what_isnt_a_bound_manifest_is_left_alone`, `manifest::a_context_that_is_read_only_isnt_asked`, `manifest::on_production_it_is_typed`, `kube src/ways/written/tests.rs::a_file_is_tried_as_a_whole_and_applied_after_one_yes`, `kube src/ways/written/tests.rs::what_the_file_makes_first_is_waited_for`, `kube src/ways/written/tests.rs::one_that_somebody_made_meanwhile_ends_it`, `kube src/ways/written/tests.rs::after_one_that_is_refused_none_is_sent` |
|  |  | missing | a checkout's kustomization | `kubectl kustomize` can't be kept from fetching what one names from elsewhere; the bar says so |
| `kubernetesAskWhy` | 30 | there | `a`, the menu, the detail's button: the whole question shown first, masked, GETs alone, production said, what is well not asked about | `detail::an_agent_is_asked_about_the_row_that_is_chosen`, `kube-agents src/tests/why.rs::a_failing_pod_is_told_with_its_log_and_without_its_passwords`, `kube-detail src/detail/tests.rs::an_agent_is_told_once_the_events_are_there`, `kube-detail src/detail/tests.rs::what_nothing_is_wrong_with_isnt_asked_about` |
|  |  | there | ⌘L over the page asks why, and takes the log's lines where some are picked | `detail::picked_lines_go_to_an_agent` |
| `kubernetesAttention` | 24 | there | a bound checkout's pods and Deployments watched while the page is away, by the binding's labels, and nothing else read: its tab alone is marked, once, and the mark goes with what failed; it ends with the tab and with the setting | `watches::a_bound_checkouts_tab_is_marked_when_a_pod_fails`, `watches::it_ends_with_the_tab_and_the_setting`, `watches::there_are_only_so_many_and_a_rollout_takes_a_place`, `kube-gitops src/watching.rs::only_what_is_new_is_told_and_once` |
|  |  | there | Ask Why on the mark and in the Inbox | `watches::an_agent_is_asked_why_from_the_mark`, `inbox src/tests.rs::why_something_of_a_cluster_fails_is_asked` |
| `kubernetesAttentionSlot` | 6 | there otherwise | those watches give their place up for the page, which is said in the checkout's panel | by the rules of the places: `kube-rows src/slots.rs::a_page_always_gets_a_way`; why one isn't watched: `watches::why_one_isnt_watched_is_said` |
| `kubernetesCheckout` | 52 | there | the panel: bound by a press or the form, kept in the support folder, nothing written into the repository, read only while it shows | `rail::a_press_binds_it_and_shows_how_it_is`, `rail::a_person_types_what_it_is_bound_to`, `rail::it_reads_only_while_it_is_on_screen`, `kube-gitops src/binding.rs::it_is_kept_without_what_says_nothing`, `kube-gitops src/binding.rs::only_what_is_plain_is_offered` |
|  |  | there otherwise | what the files name is offered | by the files that git has, not by walking the folder: `kube-gitops src/binding.rs::only_what_is_plain_is_offered` |
|  |  | there otherwise | a pod pressed in the panel | opens on the page, where Swift shows it in the right-hand slot: `rail::what_is_pressed_opens_on_the_page` |
|  |  | there | the namespace's warnings under the panel, once it is bound | `rail::what_warned_in_the_namespace_is_under_what_is_bound` |
|  |  | there otherwise | the warnings of where the page points, before it is bound | no cluster is asked anything for a checkout that nobody bound: `rail::a_press_binds_it_and_shows_how_it_is` |
|  |  | there | which commit runs, by the image's tag, with Diff Deployed…Current | `kube-gitops tests/reach.rs::which_commit_runs_is_told_by_an_images_tag`, `rail::which_commit_runs_is_said_and_can_be_reviewed` |
|  |  | missing | Look Up: the commit by the image's revision label, or by the bound release's appVersion | the label is asked of a registry, the appVersion is in the release's Secret: the owner's to say |
|  |  | there otherwise | agents' tools begin at the checkout's binding | the tools take a binding (`kube-agents src/tests.rs::a_checkouts_binding_comes_before_what_is_selected`); the app doesn't give it to them yet |
| `kubernetesCheckoutGitOps` | 67 | there | who deploys the bound workloads: by their marks, by the repository and path; one GET an owner; production only when pressed; no Secret, no token | `kube-gitops tests/checkout.rs::an_application_is_from_here_by_its_repository_and_path`, `kube-gitops tests/checkout.rs::fluxs_objects_are_from_here_through_their_source`, `kube-gitops tests/checkout.rs::each_owner_is_asked_for_once_the_sure_ones_first`, `kube-gitops tests/apps.rs::a_copied_mark_makes_an_object_nobodys`, `rail::on_production_the_cluster_is_listed_only_when_pressed`, `kube-gitops tests/reading.rs::a_secret_is_never_read` |
|  |  | there | what is applied against this branch, what was only tried, the changed files as a review | `rail::whether_this_branch_has_got_there_is_asked_of_git_alone`, `kube-gitops tests/reach.rs::what_flux_only_tried_isnt_applied`, `kube-gitops tests/reach.rs::what_argo_cd_synced_is_held_against_both_branches`, `kube-gitops tests/reach.rs::the_paths_are_all_that_the_manifests_are_made_of` |
|  |  | not yet | Reconcile from the panel | GitOps verbs wait for a decision |
|  |  | there | `k8s_gitops` with `checkout`: what deploys the agent's own checkout, and how far it got; on production the owners alone | `kube-agents src/tests/why.rs::what_deploys_the_agents_own_checkout_is_told_with_how_far_it_got`, `kube-agents src/tests/why.rs::of_a_checkout_on_production_only_the_owners_are_asked_for`, `agents::an_agents_folder_finds_what_its_checkout_is_bound_to` |
|  |  | there | the commits between, and how far the checkout got, in Ask Why from the panel | `rail::whether_this_branch_has_got_there_is_asked_of_git_alone` |
| `kubernetesCommandPressCheck` | 5 | there | ⌘-press adds a row and opens nothing | `changing::several_are_deleted_after_one_question_that_names_each`, `changing::a_rows_menu_is_for_what_is_selected` |
| `kubernetesContextSettings` | 28 | there | Context Settings…: name, class, writable, metrics, namespaces; production made another by its name; pin and hide from the menu | `setting::a_context_is_named_and_marked_from_the_page`, `setting::production_is_made_another_only_by_its_name`, `setting::a_context_is_pinned_and_hidden`, `kube src/settings/draft.rs::only_what_was_changed_is_written`, `app src/settings/tests.rs::an_entry_is_changed_by_what_the_file_has` |
|  |  | there | the saved Loki and Tempo connections, by their names, on the same card | `kube src/settings/draft.rs::only_what_was_changed_is_written` |
|  |  | missing | the node shell and its image, and what agents may write, on the same card | there is no node shell here and no agent writes: they stay in settings.json as they are (`kube src/settings/draft.rs::only_what_was_changed_is_written`) |
| `kubernetesCronJobRuns` | 27 | there | the runs, newest first, how each ended, the next one in its zone, a run's logs | `runs::a_run_leads_to_its_logs`, `kube-detail src/detail/tests.rs::a_cron_jobs_runs_are_read_anew_when_it_says_that_one_ended`, `kube-detail src/health/tests.rs::a_cron_jobs_runs_that_fail_one_after_the_other`, `kube-detail src/schedule.rs::it_runs_by_the_clock_of_its_zone` |
| `kubernetesDetail` | 60 | there | a row opens beside the list, its tabs, links followed and gone back from, events asked again while shown, the YAML without the server's part, a password masked | `detail::a_row_opens_beside_the_list_and_only_what_shows_is_read`, `detail::a_link_is_followed_and_gone_back_from`, `kube-detail src/detail/tests.rs::events_are_asked_for_again_and_those_there_are_stay`, `detail::what_is_shown_has_no_secret_in_it`, `kube-detail src/overview/tests.rs::a_deployment_and_the_pods_it_picks`, `kube-detail src/rollout.rs::a_deployment_in_kubectls_words`, `kube-detail src/overview/tests.rs::any_kind_as_rows_and_what_looks_secret_is_masked` |
| `kubernetesDocker` | 24 | there | Run Locally and Scan: a container's image, ports and settings as a `docker run` line, without what is secret; its image on Docker's page | `kube-detail src/outside.rs::a_container_is_run_here_without_what_is_secret`, `leading::a_container_goes_to_this_computers_docker`, `docker src/tests/registry.rs::another_page_shows_an_image_and_scans_nothing` |
|  |  | there otherwise | Run Locally in Docker's own Run window | that window isn't there: the line is written in a tab, not run |
| `kubernetesFieldSelector` | 10 | there | `field:`, `node:` and `age:` | `kube-rows src/selectors.rs::fields_are_asked_of_the_server_as_typed`, `kube-rows src/selectors.rs::both_are_read_from_one_filter`, `kube-rows tests/following.rs::a_filter_by_age_lets_rows_go_as_they_grow_old` |
| `kubernetesFollow` | 22 | there | a rollout followed to its end, told on the tab it began in, after a restart, a scale or a resume too | `follows::a_rollout_is_followed_to_its_end`, `follows::one_that_goes_or_cant_be_read_is_said`, `follows::it_is_stopped_and_only_some_are_followed`, `changing::what_a_change_rolls_out_is_followed` |
|  |  | there | a GitOps object followed until it has applied HEAD | `rail::what_is_checked_out_is_followed_until_it_is_applied`, `kube-gitops tests/reach.rs::an_object_is_waited_for_until_it_has_the_commit` |
| `kubernetesForwardSet` | 24 | there | a checkout's set of forwards, on free ports where another worktree or program has them | `forwards::a_checkouts_forwards_are_a_set`, `forwards::what_a_set_cant_start_is_noted` |
|  |  | there | a set renamed | `forwards::a_checkouts_forwards_are_a_set` |
|  |  | missing | an API variable or a database's address made of one | the address is copied from the list (`9`); an API environment is written by the API client's page alone |
| `kubernetesForwards` | 57 | there | the sheet with a target's ports and a free one here, asked first, 127.0.0.1 alone, the pod behind a Service, started again on the new pod, given up, the list, stop, remove, kept for the next run and never started by it | `forwards::a_port_is_chosen_and_forwarded`, `forwards::what_cant_be_the_near_end_says_why`, `kube src/ways/forward/tests.rs::a_service_leads_to_one_of_its_pods`, `forwards::one_that_ends_is_started_again_and_given_up`, `forwards::one_whose_pod_is_gone_stops`, `forwards::the_section_lists_and_stops_them`, `forwards::after_a_restart_they_are_listed_and_not_started`, `forwards::one_that_was_removed_isnt_there_again`, `kube src/ways/forward/tests.rs::it_is_told_one_pod_and_this_computer_alone` |
|  |  | there otherwise | whether one may is asked by `kubectl auth can-i` as the row is picked | by an access review, once it is wanted: `forwards::who_may_not_is_told_so` |
|  |  | there otherwise | listening on another address than 127.0.0.1 | not offered: `kube src/ways/forward/tests.rs::it_is_told_one_pod_and_this_computer_alone` |
|  |  | there | a forward's pill on the terminal it was asked from and its line in Tab Info; in ⌘K; Edit in the list; a port pressed on the pod's Overview | `forwards::a_forward_is_said_where_it_was_begun`, `forwards::one_of_the_list_is_edited`, `forwards::a_port_of_a_pod_is_pressed` |
|  |  | there otherwise | closing the tab that it was asked from ends it or asks | a forward isn't its tab's: it goes on, and the list (`9`) and ⌘K have it |
| `kubernetesForwardInBrowser` | 7 | there | a forward opens in the browser column | `forwards::the_quick_one_is_opened_once_it_listens` |
| `forwardFreeChecks` | 6 | there | Activity names it and Free there asks and stops it | `activity src/tests/errands.rs::a_forward_is_stopped_by_who_started_it`, `activity src/port_free/tests.rs::a_containers_and_a_forwards_stop_say_what_they_do` |
| `kubernetesGitOpsSection` | 75 | there | Argo CD's and Flux's objects in one list, worst first, each with why, where from and where to; chips; Hide Ready; the header in an object's page; lists read once and then what moved; masked; an agent asked | `gitops::what_deploys_here_is_one_section`, `kube-gitops tests/judging.rs::every_made_up_object_is_as_it_should_be`, `kube-gitops tests/section.rs::what_is_in_the_scope_is_shown_and_problems_first`, `kube-gitops tests/section.rs::a_row_says_where_from_where_to_and_what`, `gitops::it_leads_to_what_it_waits_for`, `gitops::it_asks_only_while_it_shows`, `gitops::an_empty_place_says_where_they_are`, `kube-gitops tests/objects.rs::only_what_says_something_new_is_read_again`, `kube-gitops tests/words.rs::an_agent_is_told_why_and_what_from`, `kube-gitops src/controllers.rs::one_that_is_not_ready_is_said_and_so_is_whose_it_is`, `gitops::flux_alone_is_refused_where_it_isnt` |
|  |  | not yet | Reconcile from a row, `argocd app sync` in a tab | GitOps verbs wait for a decision |
| `kubernetesGitOpsVerbs` | 58 | there | a repository's address without its token wherever it shows | `kube-rows tests/reading.rs::a_flux_sources_address_loses_its_credentials`, `kube-rows tests/watching.rs::a_flux_sources_events_lose_their_credentials_too` |
|  |  | not yet | suspend, resume, reconcile, refresh, sync, and a delete that says what goes with it | wait for a decision; the delete is greyed: `changing::what_takes_others_with_it_isnt_deleted_yet` |
| `kubernetesGitOpsArgoVerbs` | 16 | not yet | hard refresh, auto-sync off, terminate, rollback | wait for a decision |
| `kubernetesGitOpsChanges` | 19 | not yet | a change of a Kustomization's path or a resume on production, with what it applies | not editable here: `kube src/change/tests.rs::what_holds_values_or_deploys_others_has_no_text_to_edit` |
| `kubernetesGitOpsGrouping` | 29 | there | by tool, source, owner, destination; folded; the filter's own words | `gitops::it_is_grouped_and_folded`, `kube-gitops tests/groups.rs::one_key_goes_through_them`, `kube-gitops tests/groups.rs::a_source_heads_what_is_deployed_from_it`, `kube-gitops tests/groups.rs::by_who_deploys_it`, `kube-gitops tests/groups.rs::by_where_it_deploys_to`, `kube-gitops tests/groups.rs::a_value_nobody_knows_is_said` |
| `kubernetesGitOpsTrees` | 18 | there otherwise | the tree of an Application, a Kustomization or a HelmRelease | an app of Argo CD's marks has its tree (`gitops::an_app_of_marks_shows_its_objects`, `kube-gitops tests/tree.rs::what_is_under_a_workload_its_owners_say`); an Application's own objects aren't drawn as one yet |
| `kubernetesHealth` | 6 | there | another context, read-only by its entry, is sent no write | `changing::a_context_that_is_read_only_is_asked_nothing`, `kube src/ways/changes/tests.rs::nothing_is_asked_where_nothing_may_be_changed` |
| `kubernetesHealthChecks` | 29 | there | the checks: on the Overview, and on the page of the object they are about; lists bounded, read once | `glance::its_health_is_read_once_while_it_shows`, `detail::it_says_what_is_wrong_with_it`, `kube-detail src/health/tests.rs::a_container_is_told_what_it_lacks`, `kube-detail src/tree/tests.rs::a_route_to_a_service_that_isnt_there_or_selects_nothing`, `kube-detail src/health/tests.rs::budgets_quotas_and_autoscalers`, `kube-detail src/health/tests.rs::an_application_by_the_ladder_of_its_section`, `kube-detail src/health/tests.rs::a_list_that_was_cut_or_refused_passes_nothing` |
|  |  | there | a finding ignored on an object or a namespace, and Stop Ignoring | `glance::a_finding_is_ignored_and_shown_again`, `kube-detail src/health/ignored.rs::a_finding_that_was_accepted_is_apart` |
| `kubernetesHelm` | 32 | there | releases by their records' labels, revisions, values, manifest, notes and two compared, masked; a Secret list that is refused says why, with `helm list` to copy | `helm::releases_are_listed_with_their_revisions`, `kube-detail src/helm.rs::a_release_is_read_from_its_records_labels`, `kube-detail src/helm/opened/tests.rs::a_record_is_shown_without_what_is_secret`, `kube-detail src/helm/opened/tests.rs::two_revisions_say_which_password_is_another_and_not_what_it_is`, `helm::who_may_not_list_secrets_gets_helms_own_line` |
|  |  | there otherwise | a release's record read as it opens | only by a press on what needs it, and on production after a question: `helm::a_record_is_read_by_a_press_and_shown_masked`, `helm::on_production_the_person_is_asked_once` |
| `kubernetesHelmWrites` | 42 | not yet | roll back, uninstall | Helm's writes wait for a decision |
| `kubernetesHelmUpgrade` | 24 | not yet | Upgrade… with the checkout's chart | Helm's writes wait for a decision |
|  |  | missing | Diff Chart with Release, which only reads | needs `helm template` run here; nothing runs `helm` yet |
| `kubernetesKinds` | 46 | there | the sections and their kinds, `:` with its names and completion, a CRD's own columns, a new CRD that shows by itself, a Secret's row without a value | `kubernetes src/catalog.rs::a_kind_is_called_what_people_call_it`, `kubernetes src/command.rs::a_line_is_taken_apart`, `kubernetes src/command.rs::a_word_is_completed`, `kube-rows tests/serving.rs::a_kind_is_found_by_any_of_its_names`, `kube-rows tests/serving.rs::a_new_kind_shows_by_itself`, `detail::a_secret_is_listed_and_never_read`, `kube-rows tests/asking.rs::a_secrets_values_are_never_asked_for` |
|  |  | there | a star to make a kind a favourite, and its menu | `setting::a_kind_is_made_a_favourite` |
| `kubernetesKubectl` | 1 | there otherwise | a stand-in `kubectl` | each test writes its own: `kubernetes src/kubectl.rs::a_line_goes_where_the_page_looks` |
| `kubernetesListLayoutChecks` | 11 | there | columns hidden, moved, made wider, sorted, each kind its own | `kube-rows tests/showing.rs::each_kinds_layout_is_kept_and_the_default_forgotten`, `kube-rows tests/showing.rs::columns_stay_where_they_were_dragged`, `kubernetes src/remembered.rs::the_windows_keep_how_a_list_is_laid_out` |
| `kubernetesMergedLogs` | 26 | there | a workload's log from its pods, merged by time, no more streams than set, a pod that joins or goes, an expression, hidden and shown again | `detail::a_deployments_logs_are_its_pods`, `kube-detail src/log/tests.rs::many_pods_are_merged_and_no_more_than_so_many`, `kube-detail src/log/tests.rs::a_filter_picks_pods_containers_and_lines`, `detail::a_merged_log_leaves_out_what_a_person_says`, `kube-detail src/log/tests.rs::hidden_it_reads_nothing_and_shown_again_goes_on` |
| `kubernetesMyAccess` | 19 | there | My Access: what one may do in the namespaces shown, who one is there, who holds which role | a read-only context is asked the same way, not by `kubectl auth can-i`: `access::what_one_may_do_is_asked_for_the_namespaces_shown`, `access::of_every_namespace_the_contexts_own_is_asked_about`, `kube src/access.rs::a_role_is_told_with_all_who_hold_it` |
| `kubernetesNamespaceChanges` | 11 | there | a namespace's History, over an hour and longer | `changes::a_namespaces_changes_lead_to_what_changed`, `kube-detail src/changes.rs::a_namespaces_changes_are_told_together` |
| `kubernetesNetwork` | 22 | there | who may reach a pod, by which policy, what isn't known, a Service's pods, a policy in words | `reach::who_may_reach_a_pod_is_said_with_what_isnt_known`, `kube-detail src/reach/tests.rs::each_that_allows_is_named`, `kube-detail src/reach/tests.rs::a_service_answers_by_its_pods`, `kube-detail src/overview/tests.rs::a_network_policy_never_says_more_is_allowed_than_is` |
| `kubernetesNodeShellAndResize` | 29 | missing | Node Shell | a privileged pod on a node; off by default in Swift too |
|  |  | there | Resize in Place…: the values typed and checked, then asked about old → new, with who restarts and what undoes it; sent once to `…/resize` | `resizing::a_pods_sizes_are_typed_then_asked_about_and_sent_once`, `kube src/ways/resizing/tests.rs::a_pod_is_resized_once_at_the_version_it_was_read_at_last`, `kube src/change/resize/tests.rs::a_pods_class_stays`, `kube src/change/resize/tests.rs::what_undoes_it_is_said` |
|  |  | there | on production the name is typed; a cluster that doesn't serve it says so | `resizing::a_resize_on_production_wants_the_name`, `resizing::a_cluster_that_resizes_nothing_in_place_says_so` |
| `kubernetesPodCommands` | 43 | there | a shell and an attach in a tab that is pinned, of several containers one picked, on production asked once a pod | `terminal::a_shell_goes_where_the_page_looks`, `terminal::of_several_containers_one_is_picked`, `terminal::production_is_asked_about_once_a_pod`, `terminal::only_a_pod_is_entered`, `kube src/inside.rs::a_line_names_where_it_goes` |
|  |  | there | `t`: a log followed in a tab, on production asked once a context | `terminal::on_production_a_log_is_asked_about_once_a_context`, `terminal::a_shell_goes_where_the_page_looks` |
| `kubernetesPodFiles` | 24 | there | Copy from and into a container: what is there is asked about, a Secret's files stay, a read-only context gets nothing | `files::a_copy_goes_where_the_person_says_and_over_nothing_unasked`, `files::a_file_goes_into_a_container_after_a_yes`, `files::nothing_goes_into_a_container_of_a_read_only_context`, `kube src/ways/within/tests.rs::what_a_secret_put_there_stays_whatever_way_leads_to_it` |
|  |  | there | Copy a folder into a container: whole or not at all, never into one that is there | `files::a_folder_goes_into_a_container_after_a_yes`, `kube src/ways/within/tests.rs::a_folder_goes_in_whole_and_into_none_that_is_there` |
| `kubernetesPodFolders` | 21 | there | the Files tab: a folder at a time, production asked first, hostile names and archives | `files::folders_are_gone_through_one_at_a_time`, `files::a_production_pod_is_looked_into_after_a_yes`, `kube src/ways/within/tests.rs::a_folder_is_listed_with_whatever_names_are_in_it`, `kube src/within/tests.rs::nothing_leaves_the_folder_that_was_chosen` |
| `kubernetesQuickLook` | 20 | there | Space, the card, along with the arrows, any other key closes it | `quick::it_goes_along_with_the_arrows_and_any_other_key_closes_it`, `kube-detail src/quick/tests.rs::a_pod_that_falls_over_says_why_and_the_log_before`, `kube-detail src/quick/tests.rs::who_goes_past_asks_nothing`, `kube-detail src/quick/tests.rs::a_pod_without_a_log_says_so` |
| `kubernetesStreamingLists` | 12 | there | a list that streams, and a server that doesn't | `kube-rows tests/keeping.rs::a_server_that_streams_is_asked_once`, `kube-rows tests/keeping.rs::a_server_that_refuses_to_stream_is_asked_for_lists` |
| `kubernetesSwitcher` | 13 | there | ⌃⌘J over any tab, a row, a context, a namespace, a kind; nothing asked once it is gone | `switcher::it_goes_to_a_row_of_a_page_that_isnt_there`, `switcher::it_goes_to_another_context_namespace_and_kind`, `switcher::it_asks_for_nothing_once_it_is_gone` |
| `kubernetesTabWrites` | 23 | there | Drain… a node in a tab, its name typed on production | `terminal::a_node_is_drained_in_a_terminal` |
|  |  | there | Debug… with its image in a field, which container it looks at, the pod's name typed on production, nothing on a read-only context | the image is typed before the question, not in it: `terminal::a_debug_container_is_asked_about_with_its_image`, `terminal::on_production_a_debug_container_wants_the_pods_name`, `terminal::where_pods_take_no_debug_container_it_is_said`, `kube src/inside.rs::an_image_is_named_as_a_registry_has_it` |
|  |  | there otherwise | a Deployment rolled back in a tab, its name typed on production | each revision in its History has the button, where Swift asks which in a sheet: `detail::a_deployment_is_rolled_back_in_a_terminal` |
| `kubernetesTerminal` | 43 | there | a terminal pinned to a context by a file without a credential, 0600, in the checkout that is bound to it, production asked, the bar's word and red, a use-context there followed | `switcher::a_terminal_goes_to_a_context_by_a_file_with_no_credential`, `kube tests/pin.rs::a_plain_kubectl_goes_to_the_context_and_the_files_stay_as_they_are`, `kube tests/pin.rs::each_terminal_has_its_own_file_and_those_of_apps_that_are_gone_go`, `terminal::it_opens_in_the_checkout_that_is_bound_to_its_context`, `switcher::production_is_asked_about_before_a_terminal_opens`, `terminal::a_terminals_bar_says_where_it_goes`, `switcher::the_page_opens_one_in_the_context_it_looks_at` |
|  |  | there otherwise | a terminal that is split is pinned in both panes | a new pane is a shell of its own, with the person's own `kubectl` |
| `kubernetesTerminalRestored` | 13 | there | after a start: there again, or nowhere, and red where it is production now | `app src/agents/tests/pinned.rs::a_terminal_goes_where_it_went`, `app src/agents/tests/pinned.rs::it_goes_nowhere_where_its_name_leads_elsewhere`, `app src/agents/tests/pinned.rs::nothing_is_started_by_itself_on_production` |
| `kubernetesTimeline` | 16 | there | a workload's History, and a revision's difference | `kube-detail src/detail/tests.rs::a_history_waits_for_the_names_of_what_it_owns`, `kube-detail src/history/tests.rs::a_revision_says_what_is_new_in_it`, `kube-detail src/history/tests.rs::a_rollouts_steps_are_told_from_scaling`, `kube-detail src/history/tests.rs::warnings_are_of_its_own_pods_only`, `kube-detail src/history/tests.rs::a_password_that_changed_says_so_and_not_what_it_is` |
| `kubernetesManagedHistory` | 7 | there | another kind's History by who wrote which fields | `kube-detail src/history/tests.rs::any_other_kind_tells_who_wrote_it`, `kube-detail src/object.rs::whose_fields_by_name_and_never_a_value` |
| `kubernetesTree` | 22 | there | the tree down to containers and out to what reaches them, what is missing in red, no Secret read | `kube-detail src/tree/tests.rs::a_deployment_down_to_its_containers_and_out_to_what_reaches_it`, `kube-detail src/tree/tests.rs::secrets_that_come_whole_are_dropped`, `kube-detail src/detail/tests.rs::a_tree_is_read_by_a_few_lists_at_once` |
| `kubernetesVerbs` | 45 | there | Trigger, Cordon, their questions, one request each, and why not on a read-only context | `changing::a_schedule_is_triggered`, `changing::a_node_and_a_schedule_are_held_as_kubectl_does`, `changing::a_context_that_is_read_only_is_asked_nothing` |
|  |  | there | `N`, a new namespace | `changing::a_namespace_is_made_by_its_name`, `changing::a_namespace_that_is_there_isnt_made_again` |
|  |  | not yet | a namespace deleted, with what it holds counted | deletes that take others with them wait for a decision |
| `kubernetesWrites` | 44 | there | an access review, the question, one request, the list by its watch; a scale; what is refused past the page | `changing::a_restart_is_asked_and_sent_once`, `kube src/ways/changes/tests.rs::a_scale_is_sent_at_the_version_it_was_read_at_last`, `kube src/change/tests.rs::a_review_says_who_may_not_do_what_where`, `kube src/proxy/tests/real.rs::only_reading_goes_through_and_never_into_what_runs_there`, `kube src/proxy/tests/real.rs::of_a_change_only_that_one_request_goes_through`, `changing::production_is_said_in_red_and_so_is_a_mark_that_is_none` |
|  |  | there otherwise | a delete, and a scale to none, on production | the name is typed. Swift stopped asking for it at a delete in 2.0.2; this was decided apart for the Rust page: `changing::a_delete_wants_the_name_on_production`, `changing::to_none_on_production_wants_the_name` |
| `kubernetesBulkWrites` | 25 | there | several deleted after one question that names each | `changing::several_are_deleted_after_one_question_that_names_each`, `kube src/ways/changes/tests.rs::several_are_deleted_one_after_another_each_by_its_uid` |
|  |  | there otherwise | on production | their number is typed: `changing::several_on_production_want_their_number` |
|  |  | there | several restarted after one question that names each, each by its own uid; on production their number is typed | `changing::several_are_restarted_after_one_question_that_names_each`, `kube src/ways/changes/tests.rs::several_are_restarted_each_by_its_own_uid`, `changing::several_restarted_on_production_want_their_number` |
| `kubernetesNamespaceColumn` | 7 | there | a row is where its object is, whatever a column of its own is called | `kube-rows tests/reading.rs::a_row_belongs_where_its_metadata_says_then_where_it_was_asked_for` |
| `namespaceAndContextPickers` | 14 | there | the pickers, a name that is typed | `kubernetes src/tests.rs::namespaces_are_picked_and_remembered`, `kubernetes src/picker.rs::a_name_that_isnt_listed_can_be_typed`, `kubernetes src/tests.rs::a_name_is_typed_where_they_may_not_be_listed` |
| `proxyRefuses` | 5 | there | the reading proxy refuses a write, an exec, a port-forward | `kube src/proxy/tests/real.rs::only_reading_goes_through_and_never_into_what_runs_there` |
| `severalNamespaces` | 17 | there | several namespaces, a watch each | `kubernetes src/tests.rs::namespaces_are_picked_and_remembered`, `kube-rows tests/asking.rs::several_namespaces_are_shown_once_each_was_heard`, `kube-rows src/scope.rs::a_scope_has_one_spelling` |
| `type` | 1 | dropped | the Swift harness's own key-code guard | no such keys here |
| `kubernetesYAMLEditsAsk` | 19 | there | whatever would lose what was typed asks | `editing::whatever_would_lose_them_asks`, `kube-detail src/yaml/edit/tests.rs::edits_are_never_taken_away` |
| `showKubernetesKind` | 1 | there | a kind shows by its name | `switcher::it_goes_to_another_context_namespace_and_kind` |
| `kubernetesLokiChecks` | 14 | there | a log's older lines from the Loki connection that the context names, put in front and marked; the query shown first, nothing asked before the yes; a line's trace in Tempo's console | `detail::older_lines_come_from_loki_once_its_query_was_seen`, `detail::nothing_is_offered_of_a_loki_that_isnt_there`, `kube-detail src/loki.rs::a_log_is_asked_for_by_its_labels`, `kube-detail src/loki.rs::its_lines_are_marked_and_none_comes_twice`, `database-page src/tests/observe.rs::another_page_reads_a_saved_loki_and_opens_a_trace` |
| `kubernetesSnapshotChecks` | 12 | there | a snapshot of an object, as an agent would be told of it, into today's note after a question | `detail::a_snapshot_goes_into_the_note_once_a_person_says_so` |
| `fixInCheckoutChecks` | 19 | there | a finding's Fix in Checkout…, with the files that name the object | `metrics::a_finding_is_handed_to_an_agent_of_the_checkout`, `kube-gitops src/suggested.rs::what_was_found_is_mended_in_the_file` |
| `kubernetesLogs` | 52 | there | a pod's log followed, older lines, the last instance's, nothing twice after a break, newest first, saved, searched, hidden it reads nothing | `detail::a_pod_opens_at_its_log`, `kube-detail src/log/tests.rs::a_log_goes_on_from_its_last_second_and_says_nothing_twice`, `kube-detail src/log/tests.rs::older_lines_are_put_before_the_first`, `kube-detail src/log/tests.rs::the_last_instances_log_is_read_once`, `kubernetes src/detail/logs/lines.rs::the_newest_may_be_on_top`, `kubernetes src/detail/logs/lines.rs::who_reads_above_stays_there`, `kube-detail src/log/tests.rs::hidden_it_reads_nothing_and_shown_again_goes_on`, `detail::a_logs_errors_are_held_above_it` |
|  |  | there | lines picked by a click and ⇧ click, copied, and by ⌘L handed to an agent with whose log it is | `detail::picked_lines_go_to_an_agent` |
| `kubernetesSecrets` | 36 | there | a Secret's page says its type and keys, and reads nothing | `detail::a_secret_is_listed_and_never_read`, `kube-detail src/detail/tests.rs::a_secret_is_never_asked_for` |
|  |  | left out | Show Values, Reveal, a TLS Secret's certificate, its YAML masked | no value of a Secret is read here, the rule of this page; its button is there and says so. The certificate's reader is made and unused: `kube-detail src/certificate/tests.rs::a_tls_certificate_is_read` |
| `resourceDetailPaneCheck` | 5 | there | the detail's edge is dragged and its width kept | `kubernetes src/remembered.rs::it_comes_back` |
| `kubernetesDatabaseAndIngress` | 22 | there | `d`: a database's pod into the Database client's form, by a forward; its Secret is named, never read | `leading::a_database_opens_in_its_page_without_its_password` |
|  |  | missing | a saved connection's forward started again as it connects | the form says that the forward lasts until Overterm quits |
|  |  | there | `o` on an Ingress opens its host | `leading::an_ingress_opens_its_host`, `kube-detail src/outside.rs::an_ingress_is_reached_by_its_hosts` |
| `kubernetesPaletteVerbChecks` | 4 | there | the verbs of what is open or selected in ⌘K, only while the page shows | `switcher::the_selected_rows_verbs_are_at_hand` |
| `kubernetesPressChecks` | 4 | there | a press selects | `detail::a_row_opens_beside_the_list_and_only_what_shows_is_read` |
| `kubernetesAllPinned` | 14 | there | one list of a kind over all pinned contexts (`P`): filter, columns side by side, a row opens in its own context, nothing done from there | `pinned::one_kind_of_all_pinned_contexts`, `kube-rows src/pinned.rs::several_lists_are_one` |
| `kubernetesPinnedHealth` | 13 | there | a card for each other pinned context on the Overview, read only while it shows | `pinned::a_card_for_each_other_pinned_context`, `kube-rows src/pinned.rs::a_card_says_how_a_context_does` |
| `kubernetesVersionMap` | 11 | there | which version of a workload runs in the pinned contexts, on its Overview; production read when pressed; a press goes there | `compare::which_version_runs_in_the_pinned_contexts`, `kube-detail src/versions.rs::what_runs_and_since_when` |
| `kubernetesCompare` | 18 | there | the same object in another context or namespace, without what differs wherever one is, masked | `compare::the_same_object_in_another_namespace_and_context`, `kube-detail src/history/tests.rs::the_same_object_elsewhere_differs_in_what_is_meant_only`, `kubernetes src/picker.rs::an_object_is_compared_with_one_that_isnt_itself` |
|  |  | left out | two Secrets by their keys and hashes | no value of a Secret is read here |
| `kubernetesNamespaceCompare` | 14 | there | all of two namespaces compared: what differs, what only one has, one of them line by line; asked first on production | `compare::all_of_a_namespace_against_another_one`, `kube-detail src/namespaces.rs::what_each_cluster_gave_its_copy_is_no_difference` |
|  |  | there | ConfigMaps and Secrets by name and number of keys, neither read | `kube-detail src/namespaces.rs::a_secret_is_a_name_and_a_number_of_keys` |
| `kubernetesCopyAndExport` | 11 | there | `k`, and the list as a file | `kubernetes src/kubectl.rs::a_line_goes_where_the_page_looks`, `switcher::a_list_is_exported_only_where_one_is`, `kube-rows tests/showing.rs::a_list_is_written_as_it_is_shown` |
|  |  | there | Copy Rows as TSV or CSV, as they are drawn | `switcher::rows_are_copied_as_a_table` |
|  |  | there | the page's rows in ⌘K, with its contexts, namespaces and kinds, while the page shows | `switcher::its_places_are_in_the_list_of_everything_while_it_shows` |
| `kubernetesNewTaskPinned` | 11 | there | New Task with a context: the repository's own first, never production; the setup and the agent wait for it | `app src/tasks/tests/cluster.rs::a_tasks_terminal_goes_to_its_cluster_first`, `app src/tasks/tests/cluster.rs::a_task_that_cant_go_there_waits`, `terminal::a_task_is_offered_the_repositorys_own_context`, `tasks src/tests.rs::a_task_may_go_to_a_cluster` |
| `kubernetesPaneWarning` | 14 | there | a pane whose `kubectl` goes to production by its own words, its files or the current context is said to; a pinned one says its own | `typed::a_line_that_names_a_marked_context_is_said`, `typed::a_plain_one_follows_the_current_context`, `typed::a_pane_of_a_context_says_only_its_own` |
| `kubernetesSavedFilters` | 5 | there | a filter kept by a name with its list and namespaces, in the filter's menu and ⌘K; a file that can't be read is laid aside | `lists::a_filter_is_kept_and_used_again`, `kube-rows src/saved.rs::a_filter_is_kept_by_its_name`, `lists::a_list_that_cant_be_read_is_laid_aside` |
| `kubernetesSnippets` | 9 | there | a saved command with ${pod}, ${name} … on a row's menu, filled in the words of the shell; on production after a yes | `terminal::a_saved_command_runs_on_a_row`, `kube-detail src/snippet.rs::a_command_is_filled_from_an_object`, `app src/host/tests.rs::a_saved_command_is_filled_in_the_words_of_the_shell` |
| `kubernetesTemplate` | 8 | there | a new Deployment from a template: its YAML in the detail's place, typed over, tried by the server, asked about and applied once | `template::a_new_deployment_is_a_text_that_is_tried_asked_and_applied_once` |
|  |  | there | one that is there already is left as it is, also where it came between the question and the yes; a text of another kind is refused | `template::a_new_deployment_never_takes_the_place_of_another`, `kube src/ways/written/tests.rs::a_new_one_is_made_where_none_of_its_name_is` |
|  |  | there | on production its name is typed; on a read-only context none is begun | `template::a_new_deployment_on_production_wants_its_name`, `template::nothing_new_begins_on_a_read_only_context` |
| `kubernetesSecretTemplate` | 9 | missing | a new Secret from a template | not to be made: its values would be typed (the owner's word) |
| `savedLayoutChecks` | 31 | missing | a kept layout's pane pinned to its context | no window opens or keeps a saved layout yet: the crate reads and writes the file (`overterm-saved-layouts src/lib.rs`) |
| `follow` | 17 | there otherwise | the agents' worktree | the agents' own, not this page's (see 170's list) |
| `kubernetesAgentHealth` | 3 | there otherwise | `k8s_health` from what the Overview read | it reads for itself each time: `kube-agents src/tests/facts.rs::the_checks_say_what_they_found_and_what_they_looked_at` |
| `kubernetesAgentTree` | 5 | there otherwise | `k8s_tree` from the open page's tree | it reads for itself each time: `kube-agents src/tests/facts.rs::a_tree_is_read_once_and_followed_by_nobody` |

## `kubernetesCharts` — 464 checks

| Part (Swift) | Checks | Here | What | Where, or why |
|---|---|---|---|---|
| `kubernetesChartsScenario` | 10 | there | the run reads its own kubeconfig alone and writes nothing | `kube tests/contexts.rs::no_run_of_a_test_reads_a_file_that_isnt_its_own`, `metrics::a_pods_charts_are_sampled_only_while_they_show` |
| `kubernetesCharts` | 28 | there | a pod's charts from samples: its request and limit, an OOMKill marked, the ranges, what was logged then | `metrics::a_pods_charts_are_sampled_only_while_they_show`, `kube-charts src/marks/tests.rs::a_container_is_marked_where_it_ended`, `metrics::a_chart_leads_to_what_was_logged_then`, `metrics::a_workloads_first_250_pods_are_marked`, `kubernetes src/detail/metrics/span.rs::the_ranges_are_stepped_through_as_far_as_there_are_any`, `metrics::what_there_is_decides_what_is_offered` |
| `kubernetesKubectl` | 1 | there otherwise | a stand-in `kubectl` | each test writes its own: `kubernetes src/kubectl.rs::a_line_goes_where_the_page_looks` |
| `kubernetesMetrics` | 55 | there | without a metrics-server it says so; refused it is said and not asked again; kept for an hour; the Overview's pods, workloads, nodes, warnings and usage | `metrics::without_a_metrics_server_it_says_so`, `kube-metrics tests/polls.rs::what_may_not_be_read_at_all_is_asked_for_once`, `kube-metrics src/ring/tests.rs::a_page_is_remembered_for_an_hour_and_a_row_for_as_long_as_it_shows`, `metrics::what_a_pod_uses_is_on_its_overview`, `glance::it_says_what_needs_attention`, `glance::it_is_followed_only_while_it_shows` |
|  |  | there | CPU and Memory in the Pods and Nodes lists, read only while they show; a dash and why | `used::what_is_used_is_read_only_while_it_shows`, `used::the_nodes_say_which_part_of_their_room_it_is`, `used::without_a_metrics_server_each_is_a_dash_and_why`, `used::who_wants_no_numbers_has_no_columns_of_them` |
| `kubernetesObjectCharts` | 44 | there | a workload's, a node's and a namespace's charts, by pod, by revision, together; an autoscaler's bounds; Sample Top Pods; a mark's half hour either side | `kube-metrics tests/polls.rs::a_workload_is_its_pods_together_and_by_revision`, `kube-charts src/page/tests.rs::a_node_is_held_against_its_room`, `kube-charts src/page/tests.rs::a_namespace_is_its_workloads_against_its_quota`, `kube-charts src/page/tests.rs::an_autoscaler_stands_between_its_bounds`, `kube-metrics tests/polls.rs::where_the_largest_pods_are_is_asked_for_first`, `kubernetes src/detail/metrics/span.rs::the_time_around_a_mark_is_the_longer_samples_or_prometheus`, `kube-charts src/page/tests.rs::a_nodes_largest_pods_and_its_disks_are_read_by_themselves` |
|  |  | there | each node's strip in the Nodes list | `used::a_nodes_last_quarter_of_an_hour_is_beside_its_number` |
| `kubernetesObjectChartsPrometheus` | 18 | there | the same over Prometheus: ranked once, named, by owner, a namespace against its quota | `kube-charts src/page/tests.rs::a_workload_is_read_of_prometheus_as_it_was_ranked`, `kube-prometheus src/reads/tests.rs::the_largest_are_found_and_then_asked_for`, `kube-prometheus src/page/tests.rs::whose_a_pod_is_is_known_in_three_ways`, `kube-charts src/page/tests.rs::a_namespaces_quota_is_drawn_as_it_was` |
| `kubernetesPrometheus` | 66 | there | only where the person said so; its two paths alone; a proxy of its own; the Overview's charts; what is too much for 24 hours said | `kubernetes src/numbers.rs::prometheus_is_asked_only_where_the_person_said_so`, `kube-prometheus src/service.rs::nothing_but_its_two_paths_is_let_through`, `kube src/ways/tests.rs::a_prometheus_is_asked_its_queries_and_nothing_else`, `glance::its_charts_are_prometheus_where_there_is_one`, `kube-prometheus src/cost.rs::the_whole_cluster_is_read_over_a_few_hours_only`, `kube-prometheus src/find.rs::it_is_looked_for_until_it_is_found` |
|  |  | there | Used in the list of claims, a claim's own chart | `used::the_claims_say_what_their_volumes_hold`, `metrics::a_claims_volume_is_charted_on_its_overview` |
| `kubernetesTearDown` | 3 | there | every proxy ends | `kubernetes src/tests.rs::off_is_off`, `kubernetes src/tests.rs::a_page_that_goes_closes_what_it_had_open` |
| `chartsHover` | 8 | dropped | what SwiftUI draws again | no such layers here |
|  |  | there | one cursor for the page's charts, a tip with the figures against their levels | `kube-charts src/text/tests.rs::a_line_is_its_figures_against_its_levels`, `metrics::prometheus_is_asked_for_what_shows` |
| `kubernetesChartsPrometheus` | 29 | there | a pod's over Prometheus: live beside samples, the ranges, a zoom at its own step, the 24 hours' peak | `kube-charts src/page/tests.rs::what_only_prometheus_has_of_a_pod_stands_beside_its_samples`, `kubernetes src/detail/metrics/span.rs::a_zoom_into_samples_asks_for_nothing`, `kube-prometheus src/span.rs::a_picked_stretch_has_steps_a_person_can_count_in`, `kube-prometheus src/page/tests.rs::a_long_stretch_keeps_its_peaks_and_reads_rules` |
| `prometheusAgentMode` | 3 | there | a server that only passes on is said to be one | `kube-prometheus src/reads/tests.rs::one_that_only_passes_on_is_said_to_be_so` |
| `prometheusOverviewParts` | 13 | there | by namespace and by node, a node's row leads to it | `kube-prometheus src/overview.rs::a_cluster_is_read_from_what_is_cheapest`, `kube-charts src/tests.rs::the_largest_namespaces_and_all_others_are_the_whole`, `glance::what_is_pressed_opens` |
| `prometheusShares` | 19 | there | `%CPU/R` and the like in the wide Pods list, where the context has a Prometheus | `used::the_wide_list_says_which_part_of_what_they_ask_for`, `kube-prometheus src/shares.rs::a_share_is_of_what_every_container_says` |
| `prometheusTiers` | 7 | there | recording rules where there are any, probed again after an hour | `kube-prometheus src/page/tests.rs::a_long_stretch_keeps_its_peaks_and_reads_rules`, `kube-prometheus src/reads/tests.rs::what_it_holds_may_be_other_after_an_hour` |
| `prometheusVolumeForecast` | 10 | there | a claim's volume against its size, when it is full, its inodes, on its Overview | `metrics::a_claims_volume_is_charted_on_its_overview`, `kube-charts src/tests.rs::a_volume_says_when_it_is_full`, `kube-charts tests/answers.rs::a_volume_is_full_at_the_same_time` |
| `sharedCrosshair` | 8 | dropped | what SwiftUI draws again | no such layers here |
|  |  | there | the Overview's charts share one cursor | `glance::its_charts_are_prometheus_where_there_is_one` |
| `showKubernetesKind` | 1 | there | a kind shows by its name | `switcher::it_goes_to_another_context_namespace_and_kind` |
| `kubernetesChartExpand` | 21 | there | Copy PromQL, Copy Values as CSV | `kubernetes src/detail/metrics/span.rs::a_panel_knows_what_was_asked_for_it` |
|  |  | there | a chart alone in the right-hand slot, beside the terminal: read on while its page is away, as of then once the page is on something else | `metrics::a_chart_stands_apart_and_goes_on_without_its_page` |
| `kubernetesChartsAgent` | 11 | there | `k8s_metrics` in words, within its size | `kube-agents src/tests/metrics.rs::an_hour_of_a_pod_is_told_by_prometheus`, `kube-charts tests/answers.rs::an_agent_is_told_the_same_figures`, `kube-charts src/text/tests.rs::a_text_has_an_end` |
|  |  | there | Ask an Agent About This Chart…: its lowest, middle, highest and newest, what is marked, whose it is; nothing is read for it | `metrics::an_agent_is_asked_about_a_chart` |
| `kubernetesChartsSteady` | 13 | there | only the newest is asked for again, no more often than its step, hidden nothing | `kube-prometheus src/reads/tests.rs::only_the_newest_is_asked_for_again`, `kube-metrics tests/polls.rs::only_what_is_shown_is_asked_for`, `metrics::without_anybody_there_it_stops` |
|  |  | missing | its share of the processor while nothing happens | not measured in the running app |
| `gpuPart` | 43 | there | a node's and a pod's GPUs, who holds them, one that is held and idle, a part of one | `kube-charts src/page/tests.rs::a_gpu_that_is_held_and_idle_is_said`, `kube-prometheus src/page/tests.rs::a_gpu_is_whose_dcgm_says_it_is`, `kube-prometheus src/profile/tests.rs::whose_gpu_it_is_is_said_in_two_ways`, `kube-charts src/page/tests.rs::a_part_of_a_gpu_is_named_and_the_busiest_are_drawn` |
| `nodeExporterPart` | 7 | there | a node's disks and network, read once they are on the screen | `kube-charts src/page/tests.rs::a_nodes_largest_pods_and_its_disks_are_read_by_themselves`, `metrics::what_is_further_down_waits_until_it_is_on_the_screen`, `kube-prometheus src/page/tests.rs::a_node_that_nothing_names_has_no_use` |
| `savedQueriesPart` | 10 | there | the entry's own queries, held to the object, refused where they read more | `kube-charts src/page/tests.rs::a_saved_query_is_drawn_or_says_why_not`, `kube-prometheus src/saved/tests.rs::what_reads_more_than_one_workload_is_refused`, `kube-prometheus src/page/tests.rs::a_persons_own_queries_are_asked_beside` |
| `sizingPart` | 35 | there | Sizing: a week of a pod's, a workload's or a namespace's usage, asked once on a press and given up if its tab is left before it came; the suggestion copied as YAML, a namespace's table as CSV | `metrics::sizing_is_asked_once_on_a_press`, `metrics::sizing_that_is_left_before_it_came_is_given_up`, `metrics::a_namespaces_sizing_is_a_table_of_its_workloads`, `kube-charts src/tests.rs::what_to_ask_for_stands_beside_what_is_asked_for` |
|  |  | there | Write to Checkout… hands the suggestion to an agent, with the files that name the workload | `metrics::what_sizing_suggests_is_handed_to_an_agent_of_the_checkout`, `kube-gitops src/suggested.rs::the_files_that_name_it_are_named_and_not_quoted` |
|  |  | there | Resize… with the suggestion typed in | `metrics::sizing_is_asked_once_on_a_press`, `kube src/change/resize/tests.rs::a_suggestion_is_typed_over_what_there_is` |
| `type` | 1 | dropped | the Swift harness's own key-code guard | no such keys here |

## `kubernetesPerf` — 182 checks

| Part (Swift) | Checks | Here | What | Where, or why |
|---|---|---|---|---|
| `kubernetesPerfScenario` | 21 | there | thousands of rows listed by one stream, sorted, a burst taken by the one watch, nothing after it is put away | measured below: `scale::scale_of_ten_thousand_pods` |
|  |  | there | their usage beside them, and sorted by it, with thousands | measured below: `scale::scale_of_ten_thousand_pods_and_what_they_use` |
| `kubernetesChartPerf` | 14 | dropped | what SwiftUI draws again | no such layers here |
|  |  | there | how long a chart takes to draw and a pointer to move over it | measured below: `scale::scale_of_the_charts` |
| `kubernetesGitOpsMarksPerf` | 15 | there | what the marks of a large cluster cost | not measured at that size; what is read and how often: `kube-gitops tests/reads.rs::a_cluster_is_never_asked_for_too_much_and_all_is_read`, `kube-gitops tests/lists.rs::the_kinds_that_have_a_rule_are_looked_in_and_no_other` |
| `kubernetesGitOpsPerf` | 22 | there | a thousand Applications: read once, cut and said, then only what moved | `scale::scale_of_a_thousand_applications`, `kube-gitops tests/objects.rs::a_long_list_ends_and_what_is_not_well_is_read_all_the_same`, `kube-gitops tests/objects.rs::a_page_that_is_too_long_is_asked_for_in_parts` |
| `tenNamespaces` | 6 | there | ten namespaces, a watch each, more than ten across the cluster | `kube-rows tests/asking.rs::past_ten_the_whole_cluster_is_kept_to_them`, `kube-rows tests/asking.rs::several_namespaces_are_shown_once_each_was_heard` |
| `metricsTabFirstDraw` | 6 | dropped | what SwiftUI draws again | no such layers here |
|  |  | there | the Metrics tab's first picture | measured below: `scale::scale_of_the_charts` |
| `workloadTabFirstDraw` | 2 | there | a workload's Metrics tab's first picture | measured below: `scale::scale_of_the_charts` |
| `checkMarksPerfOpening` | 5 | there | before `g` nothing of GitOps is read | `gitops::it_asks_only_while_it_shows` |
| `marksPerfSection` | 13 | there | rows with their marks, paged where they don't stream, never whole objects, sixty objects a minute | `kube-gitops tests/lists.rs::only_rows_are_asked_for`, `kube-gitops tests/lists.rs::workloads_are_followed_and_the_rest_listed_every_five_minutes`, `kube-gitops tests/reads.rs::a_cluster_is_asked_for_sixty_a_minute_and_four_at_once`, `kube-gitops tests/apps.rs::a_rollout_stands_for_its_deployment` |
| `gitOpsBurst` | 6 | there | many that change at once | `kube-gitops tests/objects.rs::only_what_says_something_new_is_read_again`, `kube-gitops tests/objects.rs::many_that_changed_at_once_are_read_as_their_list` |
| `gitOpsScroll` | 2 | there | a thousand rows drawn | `scale::scale_of_a_thousand_applications` |
| `tenNamespacesOverview` | 6 | there | the Overview of ten namespaces, a watch a part | `kube-rows tests/glance.rs::the_parts_share_the_watches_there_are`, `glance::other_namespaces_are_another_overview` |
| `type` | 1 | dropped | the Swift harness's own key-code guard | no such keys here |
| `answerAtScale` | 8 | there | an answer has an end | `kube-prometheus src/answer/tests.rs::an_answer_has_an_end`, `kube-prometheus tests/answers.rs::as_much_is_read_as_there_is` |
|  |  | there | how long one of 8 MB takes | measured below: `scale::scale_of_an_answer` |
| `overviewAtScale` | 5 | there | the hottest fifty nodes, eight namespaces and the others | `kube-charts src/tests.rs::only_the_hottest_nodes_have_a_row`, `kube-charts src/tests.rs::the_largest_namespaces_and_all_others_are_the_whole` |
|  |  | there | how long it takes to draw with its charts | measured below: `scale::scale_of_the_overviews_charts` |
| `ringAtScale` | 4 | there | the samples have an end, a page's are kept before a row's | `kube-metrics src/ring/tests.rs::all_of_it_has_an_end`, `kube-metrics src/ring/tests.rs::the_pages_that_were_left_first_make_room` |
|  |  | there | how long a poll takes to be merged | measured below, with its reading and the list sorted again: `scale::scale_of_ten_thousand_pods_and_what_they_use` |
| `checkMarksPerfReads` | 3 | there | what is read for the marks | `kube-gitops tests/lists.rs::the_kinds_that_have_a_rule_are_looked_in_and_no_other` |
| `marksPerfAgent` | 10 | there | an agent's answer from the marks, bounded | `kube-agents src/tests/why.rs::apps_are_told_by_their_marks_where_no_application_is` |
| `marksPerfBack` | 3 | there | back within five minutes nothing is listed again | `kube-gitops tests/lists.rs::workloads_are_followed_and_the_rest_listed_every_five_minutes`, `kube-gitops tests/lists.rs::a_list_refused_across_the_cluster_is_read_where_it_may_be` |
| `marksPerfBurst` | 4 | there | fifty rollouts at once | `kube-gitops tests/reads.rs::a_change_comes_before_all_then_what_is_not_well` |
| `marksPerfChurn` | 5 | there | readiness alone is no change | `kube-gitops tests/reads.rs::a_change_is_read_and_readiness_alone_is_not` |
| `marksPerfNextMinute` | 6 | there | the next minute takes the changes first | `kube-gitops tests/reads.rs::a_change_comes_before_all_then_what_is_not_well`, `kube-gitops tests/reads.rs::the_minute_is_the_clusters_whoever_asks` |
| `marksPerfNoSentinel` | 1 | there | nothing kept of a Secret | `kube-gitops tests/marks.rs::a_workload_keeps_what_its_rule_reads_and_nothing_else`, `kube-gitops tests/marks.rs::a_row_keeps_argo_cds_marks_and_nothing_else` |
| `marksPerfReopen` | 4 | there | closed and opened again the minute is still the cluster's | `kube-gitops src/minute.rs::a_minute_is_its_clusters_and_is_let_go_of_when_it_is_over`, `kube-gitops tests/reads.rs::nobody_looks_and_nothing_is_asked` |
| `marksPerfSettle` | 10 | there | what may be a problem is read first, sixty a minute | `kube-gitops tests/reads.rs::what_may_hide_a_problem_is_read_first`, `kube-gitops tests/reads.rs::a_cluster_is_asked_for_sixty_a_minute_and_four_at_once` |

## `kubernetesOverview` — 58 checks

| Part (Swift) | Checks | Here | What | Where, or why |
|---|---|---|---|---|
| `kubernetesOverviewScenario` | 52 | there | what needs attention, worst first; a card a kind with its counts; the usage; the applications; the warnings; what was checked; followed only while it shows | `glance::it_says_what_needs_attention`, `kube-rows tests/glance.rs::nodes_come_before_pods_and_pods_before_workloads`, `kube-rows tests/glance.rs::an_application_is_what_was_installed_together`, `kube-rows tests/glance.rs::a_warning_is_of_the_last_hour_and_ages`, `glance::its_health_is_read_once_while_it_shows`, `glance::it_is_followed_only_while_it_shows`, `glance::what_may_not_be_read_is_said` |
|  |  | there | wide and narrow, light and dark | drawn without a window on a screen, and looked at: `pictures::the_overview` |
| `kubernetesOverviewFailing` | 5 | there | a card's failing count shows those; an empty list offers Clear Filter | `glance::what_is_pressed_opens` |
| `type` | 1 | dropped | the Swift harness's own key-code guard | no such keys here |

## `kubernetesScale` — 37 checks

| Part (Swift) | Checks | Here | What | Where, or why |
|---|---|---|---|---|
| `kubernetesScaleScenario` | 36 | there | 10,000 pods of every namespace by one stream, a burst by one watch, the checks, a big tree cut and said, nothing written | measured below: `scale::scale_of_ten_thousand_pods`; `kube-detail src/tree/tests.rs::more_pods_than_are_drawn_are_counted`, `kube-detail src/detail/tests.rs::a_tree_is_read_by_a_few_lists_at_once` |
| `type` | 1 | dropped | the Swift harness's own key-code guard | no such keys here |

## `kubernetesGitOpsMarks` — 259 checks

| Part (Swift) | Checks | Here | What | Where, or why |
|---|---|---|---|---|
| `kubernetesGitOpsMarksScenario` | 8 | there | nothing written, no Secret and no ConfigMap | `kube-gitops tests/reading.rs::a_secret_is_never_read_wherever_it_is`, `kube-gitops tests/lists.rs::only_rows_are_asked_for` |
| `kubernetesCheckoutGitOpsMarks` | 71 | there | the panel without Applications: the bound workloads' own marks, the manifests' names, a name or an image only "probably", the others counted, production pressed | `rail::argo_cds_marks_say_it_where_it_is_elsewhere`, `kube-gitops tests/checkout.rs::where_only_marks_tell_the_bound_workloads_own_say_it`, `kube-gitops tests/checkout.rs::manifests_describe_an_app_and_never_own_it`, `kube-gitops tests/checkout.rs::a_name_or_an_image_makes_an_app_probable`, `kube-gitops tests/checkout.rs::those_in_the_bound_namespace_are_said_and_the_others_counted`, `kube-gitops tests/checkout.rs::what_a_health_is_of_is_said`, `rail::on_production_the_cluster_is_listed_only_when_pressed` |
|  |  | there | Ask Why from the panel: `a` on a line, or its menu | `rail::an_agent_is_asked_why_from_the_panel`, `rail::argo_cds_marks_say_it_where_it_is_elsewhere` |
| `kubernetesGitOpsMarksAgents` | 36 | there | an agent asked about an app of marks, and `k8s_gitops` there | `kube-gitops tests/words.rs::an_agent_is_told_of_an_app_by_its_marks`, `kube-gitops tests/words.rs::an_agent_is_not_told_more_than_is_known`, `kube-agents src/tests/why.rs::apps_are_told_by_their_marks_where_no_application_is` |
| `kubernetesGitOpsMarksBeside` | 12 | there | beside read Applications, and where they are refused | `kube-gitops tests/above.rs::the_apps_beside_are_counted`, `kube-gitops tests/above.rs::only_where_that_is_seen_argo_cd_is_said_to_be_elsewhere`, `kube-gitops tests/checkout.rs::what_is_not_there_is_said_only_where_that_is_known` |
| `kubernetesGitOpsMarksDetail` | 43 | there | an app's page: its objects, what is under them, the six rows, keys through the tree, an object and back | `gitops::an_app_of_marks_shows_its_objects`, `kube-gitops tests/tree.rs::what_only_an_application_knows_is_said_to_be_there`, `kube-gitops tests/tree.rs::hooks_are_apart_and_a_copy_is_under_what_it_names`, `kube-gitops tests/tree.rs::keys_go_through_all_of_it_as_it_is_drawn`, `kube-gitops tests/tree.rs::a_rollouts_pods_are_its_own`, `kube-gitops tests/tree.rs::what_argo_cd_deploys_it_may_set_back` |
| `kubernetesGitOpsMarksFilters` | 12 | there | `is:marks`, `kind:marks`, `image:`, by installation | `kube-gitops tests/groups.rs::words_pick_rows`, `kube-gitops tests/groups.rs::apps_that_only_marks_tell_of_are_apart`, `kube-gitops tests/groups.rs::an_app_that_only_marks_tell_of_has_no_repository` |
| `kubernetesGitOpsMarksSection` | 33 | there | the header's words, every app's state by Argo CD's own rules, Unknown never hidden | `kube-gitops tests/above.rs::the_header_says_what_there_is_and_when_it_was_read`, `kube-gitops tests/apps.rs::an_app_is_as_its_worst_object`, `kube-gitops tests/apps.rs::an_app_without_a_workload_is_unknown`, `kube-gitops tests/section.rs::where_an_apps_objects_live`, `kube-gitops tests/section.rs::an_unknown_app_is_with_those_that_failed` |
| `kubernetesGitOpsMarksSpoke` | 22 | there | GitOps where no Application is served | `gitops::argo_cds_apps_are_read_from_its_marks` |
|  |  | there otherwise | the GitOps line appears once a row has shown a mark | it is always there, and says what it looked for: `kube-gitops tests/above.rs::that_nothing_is_marked_is_said_in_the_words_of_its_reason` |
| `readsOnly` | 4 | there | GETs alone, no Secret | `kube-gitops tests/reading.rs::a_secret_is_never_read_wherever_it_is` |
| `checkMarksReads` | 5 | there | which kinds, as rows | `kube-gitops tests/lists.rs::the_kinds_that_have_a_rule_are_looked_in_and_no_other`, `kube-gitops tests/lists.rs::only_rows_are_asked_for` |
| `detailRead` | 2 | there | an app's page is read | `kube-gitops tests/opened.rs::its_objects_are_read_and_then_what_is_under_them` |
| `checkDetailReads` | 10 | there | what is read for it, once | `kube-gitops tests/opened.rs::its_objects_are_read_and_then_what_is_under_them`, `kube-gitops tests/opened.rs::each_workload_is_asked_for_its_own`, `kube-gitops tests/opened.rs::what_was_read_just_now_is_not_read_again` |
| `type` | 1 | dropped | the Swift harness's own key-code guard | no such keys here |

## Measured

By `desktop/crates/kubernetes/src/tests/scale.rs`, in release, on an Apple silicon Mac, against
the made-up server in the same process:
`cargo test --release -p overterm-kubernetes scale -- --ignored --nocapture --test-threads=1`.
It takes less than a minute; `OVERTERM_SCALE_SECONDS` watches a cluster that changes for longer
than five seconds at a time.

The two apps aren't measured in the same way. The Swift app's numbers are of the whole app: what
its main thread computed, drawing with it. Those here are of the page without a window on a
screen: how long a turn of the only thread took, with the layout and the work that the app does
beside the main thread, and without the picture's way to the screen. So a small difference says
nothing.

| | Swift app, as written down | here |
|---|---|---|
| 10,000 pods, until the list is there | ~0.5 s | 0.1–0.2 s |
| 150 changes a second, the list open: how busy | 14 % (53 % before it was mended) | 8 % |
| — the longest that nothing else could be done | 90 ms (204 ms before that) | 12 ms |
| — the same with a pod open beside it | | 7 %, 10 ms |
| — the same with a filter | | 7 %, 13 ms |
| nothing changes, the list open | | 1 % |
| a page further in the list, one of twenty is slower than | ~15 ms | 3 ms |
| sorted by another column | under 250 ms (5,000 pods) | 3 ms |
| 10,000 pods' usage read again, merged, the list sorted by it again | | 45 ms at the longest |
| — 150 changes a second then | | 8 % busy, 13 ms at the longest |
| a pod's or a Deployment's Metrics tab, until its charts are there | | 0.1 s |
| — a picture of it; the pointer moved over a chart | | 0.8 ms; 0.7 ms |
| an answer of Prometheus' of 8 MB, 1,653 series | | 56 ms, not on the main thread |
| the Overview of 200 nodes with a quarter of an hour of samples: a picture | | 2.4 ms |
| the Overview's health checks | ~0.5 s | 0.3 s, with the Overview |
| 1,000 Applications, until GitOps is there | ~0.7 s | 0.3 s |
| ten pods' logs in one, 50 lines a second each | | 9 % busy, 11 ms at the longest |

Memory, the made-up server's objects with it:

| | Swift app, as written down | here |
|---|---|---|
| 10,000 pods listed | ~310 MB | 80 MB, of which the list is about 15 |
| — the Overview left open over 12,000 changes, all read anew 12 times | | 143 → 148 MB |
| a log left open: 844,000 lines came, the last 5,000 are kept | | 31 → 32 MB |
| 1,000 Applications, all read anew 40 times | | 72 MB from the first time to the last |

The last one is with `MallocLargeCache=0`. Without it macOS keeps the pages of every answer that
was let go, 6 MB each time, up to a few hundred megabytes: `vmmap` has them as `Malloc Large
(empty)`, and it takes them back by itself.

Nothing of it was slow enough to be changed. What isn't measured: a real cluster's delays, a
picture on a screen, Windows and Linux.
