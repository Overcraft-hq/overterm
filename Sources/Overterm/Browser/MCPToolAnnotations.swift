import Foundation

/// What each of Overterm's tools does to the world, as MCP's tool
/// annotations say it (MCP-U9): `readOnlyHint` — it changes nothing;
/// `destructiveHint` — a change it makes may not be undone; `openWorldHint`
/// — it reaches past this Mac's own domain (a web page, a cloud's API,
/// what people wrote on GitHub). One table for every group, laid on each
/// tool as `tools/list` hands it out; the answers' own shapes are left as
/// they are. A hint, never the guard: every write is still asked
/// (`MCPApprovals`) and refused where a setting says so. A tool missing
/// here gets MCP's defaults — not read only, destructive, open — and
/// `MCPToolAnnotationsTests` fails until it is classed. Pure.
package enum MCPToolAnnotations {
    package struct Hints: Equatable, Sendable {
        package var readOnly: Bool
        package var destructive: Bool
        package var openWorld: Bool

        /// Reads, inside Overterm's and this Mac's own domain.
        package static let reads = Hints(readOnly: true, destructive: false, openWorld: false)
        /// Reads what comes from outside: a page, a cloud, GitHub.
        package static let readsOutside = Hints(readOnly: true, destructive: false, openWorld: true)
        /// Changes something that can be put back (a tab, a note added, a limit).
        package static let changes = Hints(readOnly: false, destructive: false, openWorld: false)
        /// Changes something that may not come back (a container removed, a pod deleted).
        package static let destroys = Hints(readOnly: false, destructive: true, openWorld: false)
        /// Acts outside: a page's own scripts, a request to any server.
        package static let actsOutside = Hints(readOnly: false, destructive: true, openWorld: true)
        /// MCP's defaults, for a tool not classed here.
        package static let unknown = Hints(readOnly: false, destructive: true, openWorld: true)

        /// As `annotations` in a tool's definition.
        package var annotations: [String: Any] {
            ["readOnlyHint": readOnly, "destructiveHint": destructive, "openWorldHint": openWorld]
        }
    }

    /// Every tool's hints, by name.
    package static let table: [String: Hints] = {
        var table: [String: Hints] = [:]
        func set(_ hints: Hints, _ names: [String]) { for name in names { table[name] = hints } }
        // The browser: a page is the open web, and its scripts run on a click.
        set(.readsOutside, ["browser_snapshot", "browser_screenshot", "browser_console", "browser_network", "browser_tabs", "browser_wait"])
        set(.actsOutside, ["browser_navigate", "browser_click", "browser_type", "browser_press", "browser_evaluate", "browser_back", "browser_reload", "browser_tab_new"])
        set(.changes, ["browser_tab_select"])
        set(.destroys, ["browser_tab_close"])
        // Stage 9: waiting and reading change nothing; input runs the page's own handlers; storage writes are asked.
        set(.readsOutside, ["browser_wait", "browser_cookies", "browser_storage", "browser_network_request"])
        set(.actsOutside, ["browser_scroll", "browser_hover", "browser_select", "browser_dialog", "browser_storage_set"])
        // The iOS simulator: a device of the Mac's own; an address or a tap may reach the web from it.
        set(.reads, ["sim_devices", "sim_screenshot"])
        set(.changes, ["sim_launch", "sim_appearance"])
        set(.destroys, ["sim_terminate"])
        set(.actsOutside, ["sim_open_url", "sim_tap", "sim_type"])
        // The API client: a request goes wherever its URL says, any method.
        set(.reads, ["api_collections"])
        set(.readsOutside, ["api_schema"])
        set(.actsOutside, ["api_send", "api_request", "api_run", "api_compare"])
        // Notes: agents only ever add.
        set(.reads, ["notes_search", "notes_read", "notes_branch"])
        set(.changes, ["notes_add", "notes_draw"])
        // Databases: a query reads, or writes where the user allows it — asked.
        set(.reads, ["db_connections", "db_schema", "db_server", "db_activity", "db_slow_queries", "db_locks", "storage_connections", "storage_list", "storage_read"])
        set(.destroys, ["db_query"])
        // Docker.
        set(
            .reads,
            ["docker_containers", "docker_projects", "docker_logs", "docker_inspect", "docker_stats", "docker_models", "docker_image_updates", "docker_vulnerabilities"])
        set(.changes, ["docker_update"])
        set(.destroys, ["docker_action", "docker_compose", "docker_exec"])
        // Kubernetes.
        set(
            .reads,
            [
                "k8s_contexts", "k8s_get", "k8s_describe", "k8s_logs", "k8s_events", "k8s_why", "k8s_rollout", "k8s_top", "k8s_metrics", "k8s_gitops", "k8s_health", "k8s_tree",
                "k8s_helm",
            ])
        set(.destroys, ["k8s_restart", "k8s_scale", "k8s_delete_pod", "k8s_apply"])
        // Terraform: a plan's providers read the cloud with the user's credentials; a test may make real resources.
        set(
            .reads,
            ["tf_roots", "tf_fmt_check", "tf_validate", "tf_plan_summary", "tf_run_status", "tf_plan_resource", "tf_why", "tf_plan_diff", "tf_state_list", "tf_state_show", "tf_outputs"])
        set(.readsOutside, ["tf_plan", "tf_drift"])
        set(.actsOutside, ["tf_test"])
        // Activity: reads, and an agent's own process stopped, asked (ACT-N4).
        set(.reads, ["port_holder", "port_list", "proc_mine", "proc_left_behind", "proc_list"])
        set(.destroys, ["proc_stop"])
        // Git and GitHub: what people wrote on GitHub comes as data.
        set(.reads, ["git_worktrees"])
        set(.readsOutside, ["git_task_status", "pr_threads", "ci_failed_log"])
        // Status and questions, hand-backs, opening things for the person: Overterm's own surface.
        set(.changes, ["set_status", "ask_user", "request_action", "ui_open_file", "ui_open_review"])
        return table
    }()

    package static func hints(for name: String) -> Hints { table[name] ?? .unknown }

    /// The tools classed as destroying whose call is not asked, and what
    /// guards them instead (MCP-N10). Every other destructive tool asks
    /// where it writes — Docker's and Kubernetes' writes, `db_query`'s
    /// writes, `proc_stop`, `tf_test` with real providers, an API request
    /// that isn't a read, `browser_storage_set` — and `MCPToolAnnotationsTests` fails on one that
    /// is in neither. These act on what the person watches beside the
    /// terminal: the page or the device, its own scripts or app.
    package static let unasked: [String: String] = {
        var unasked: [String: String] = [:]
        let page = "acts on the page the person sees, through its own scripts; kept to browser.agentHosts, any other host asked (P11)"
        for name in [
            "browser_navigate", "browser_click", "browser_type", "browser_press", "browser_evaluate", "browser_back", "browser_reload", "browser_tab_new",
            "browser_scroll", "browser_hover", "browser_select", "browser_dialog",
        ] {
            unasked[name] = page
        }
        unasked["browser_evaluate"] = page + "; a script naming cookies or storage asked once per origin"
        unasked["browser_tab_close"] = "closes one of the browser column's tabs, which the person sees"
        let device = "acts on the booted simulator the person sees beside the terminal; nothing boots, erases or installs"
        for name in ["sim_terminate", "sim_open_url", "sim_tap", "sim_type"] { unasked[name] = device }
        return unasked
    }()

    /// `tool` with its annotations; one it already carries kept.
    package static func annotated(_ tool: [String: Any]) -> [String: Any] {
        guard tool["annotations"] == nil, let name = tool["name"] as? String else { return tool }
        var tool = tool
        tool["annotations"] = hints(for: name).annotations
        return tool
    }
}
