//! The tools over what the app itself reads: the computer, its disk and the clusters.

use super::*;

const COMPUTER: [&str; 8] = [
    "port_holder",
    "port_list",
    "proc_mine",
    "proc_left_behind",
    "proc_list",
    "disk_free",
    "disk_checkout",
    "disk_worktrees",
];

const NOTES: [&str; 4] = ["notes_search", "notes_read", "notes_base_query", "notes_branch"];

/// Each group is a switch of its own, and what a pane is given are those that are on.
#[gpui::test]
fn each_group_of_tools_is_the_persons_to_switch_off(cx: &mut TestAppContext) {
    let all = Stage::new(cx).agent.tools();
    for tool in COMPUTER.iter().chain(&["k8s_contexts", "k8s_get", "k8s_why", "k8s_metrics"]) {
        assert!(all.iter().any(|it| it == tool), "no {tool}: {all:?}");
    }
    // A new note only where the person lets agents ask.
    let has = |tools: &[String], tool: &str| tools.iter().any(|it| it == tool);
    assert!(NOTES.iter().all(|it| has(&all, it)) && !has(&all, "notes_add"), "{all:?}");
    assert_eq!(has(&all, "notes_draw"), overterm_notes_view::can_draw());
    let no_drawings = r#"{ "notes.agentDrawings": false }"#;
    assert!(!has(&Stage::with(Some(no_drawings), None, cx).agent.tools(), "notes_draw"));
    let writes = Stage::with(Some(r#"{ "notes.agentWrites": true }"#), None, cx).agent.tools();
    assert!(has(&writes, "notes_add"), "{writes:?}");
    let off = r#"{ "activity.agentAccess": false, "disk.enabled": false, "notes.agentAccess": false,
        "kubernetes.agentAccess": false }"#;
    let some = Stage::with(Some(off), None, cx).agent.tools();
    for tool in &some {
        let is_off =
            ["port_", "proc_", "disk_", "k8s_", "notes_"].iter().any(|it| tool.starts_with(it));
        assert!(!is_off, "{tool} is switched off");
    }
    assert!(some.iter().any(|it| it == "set_status"));
}

/// One that knows the names all the same is told that it is off, and gets nothing.
#[gpui::test]
fn what_is_switched_off_answers_nobody(cx: &mut TestAppContext) {
    let off = r#"{ "activity.agentAccess": false, "disk.agentAccess": false,
        "kubernetes.agentAccess": false, "terraform.agentAccess": false,
        "notes.enabled": false }"#;
    // The pane has tools: the agents' own stay on.
    let stage = Stage::with(Some(off), None, cx);
    // Where nothing goes to the trash there is no tool for it, on or off.
    let has_trash = Stage::new(cx).agent.tools().iter().any(|it| it == "disk_trash");
    for (tool, where_it_is) in [
        ("port_list", "Activity"),
        ("proc_mine", "Activity"),
        ("disk_checkout", "Disk"),
        ("disk_trash", "Disk"),
        ("k8s_contexts", "Kubernetes"),
        ("tf_roots", "Terraform"),
        ("notes_search", "Notes"),
    ] {
        if tool == "disk_trash" && !has_trash {
            continue;
        }
        let said = answer(stage.agent.calls(tool, json!({"paths": ["target"]})), cx);
        assert!(said.contains(where_it_is) && said.contains("Settings"), "{tool}: {said}");
    }
    assert!(!stage.is_asked(cx));
}

/// Any context may be production while a mark can't be told, a cluster's as a root's.
#[gpui::test]
fn no_cluster_is_read_while_nobody_knows_what_is_marked(cx: &mut TestAppContext) {
    let odd = r#"{ "kubernetes.contexts": { "acme": { "class": "productoin" } } }"#;
    let (_editing, _window, folder) = Stage::pane(Some(odd), None, cx);
    let agent = Agent::of(&folder.path().join("made"));
    let tools = agent.tools();
    assert!(!tools.iter().any(|it| it.starts_with("k8s_") || it.starts_with("tf_")), "{tools:?}");
    let said = answer(agent.calls("k8s_contexts", json!({})), cx);
    assert!(said.contains("doesn't know what the person marked as production"), "{said}");
    assert!(!said.contains("acme"), "{said}");
}

/// An agent that has the address of the pane beside it has nothing by its own key.
#[gpui::test]
fn no_pane_has_anothers_tools(cx: &mut TestAppContext) {
    let (one, two) = (Stage::new(cx), Stage::new(cx));
    let stranger =
        |of: &Agent, by: &Agent| Agent { address: of.address.clone(), key: by.key.clone() };
    for tool in ["proc_mine", "disk_checkout", "disk_trash", "k8s_contexts", "tf_roots"] {
        let call = json!({"name": tool, "arguments": {"paths": ["target"]}});
        let both = stranger(&two.agent, &one.agent);
        assert_eq!(both.asks("tools/call", call), (401, Value::Null), "{tool}");
    }
    assert_eq!(one.agent.asks("ping", json!({})).0, 200);
}

/// Whose a pane is the tools know by what the app was last told of its windows.
#[gpui::test]
fn an_agent_is_told_of_its_own_tab(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    let said = answer(stage.agent.calls("proc_mine", json!({})), cx);
    assert!(said.contains("\"processes\""), "{said}");
}

/// The vault that the settings name, and no other is looked for.
#[gpui::test]
fn an_agent_searches_the_persons_vault(cx: &mut TestAppContext) {
    let vault = tempfile::tempdir().unwrap();
    std::fs::write(vault.path().join("Boat.md"), "it floats").unwrap();
    let settings = json!({ "notes.vaultPath": vault.path() }).to_string();
    let stage = Stage::with(Some(&settings), None, cx);
    let said = answer(stage.agent.calls("notes_search", json!({"query": "floats"})), cx);
    assert_eq!(said, "Lines:\n- Boat.md:1: it floats");
    let stage = Stage::new(cx);
    let said = answer(stage.agent.calls("notes_search", json!({"query": "floats"})), cx);
    assert!(said.contains("No vault is chosen"), "{said}");
}

/// No page is on screen: the files are read for the question, and of a cluster there is
/// none to ask. An app of a test never reads the person's own.
#[gpui::test]
fn the_clusters_are_there_for_an_agent_without_a_page(cx: &mut TestAppContext) {
    let launch = crate::isolated();
    let home = launch.platform.folders().make(overterm_platform::Folder::Home).unwrap();
    std::fs::create_dir_all(home.join(".kube")).unwrap();
    let text = "contexts:\n- {name: acme-dev, context: {cluster: acme, user: nobody}}\n";
    std::fs::write(home.join(".kube/config"), text).unwrap();
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(|cx| Editing::isolated_in(launch, cx));
    let stage = Stage::over(Stage::pane_of(editing, None, cx), cx);
    let said = answer(stage.agent.calls("k8s_contexts", json!({})), cx);
    assert!(said.contains("acme-dev"), "{said}");
    assert!(!said.contains("nobody"), "{said}");
}
