//! The repository's worktrees' stacks side by side (DOCK-N1), as Swift's
//! `DockerWorktreeStacksTests` has them.

use overterm_docker::compose;
use overterm_docker::models::ContainerSummary;
use overterm_docker::worktree_stacks::{Kind, Worktree, rows};
use serde_json::json;

fn container(
    project: &str,
    service: &str,
    dir: &str,
    state: &str,
    port: Option<i64>,
) -> ContainerSummary {
    let ports = port
        .map(|it| json!([{"IP": "0.0.0.0", "PrivatePort": 80, "PublicPort": it, "Type": "tcp"}]));
    serde_json::from_value(json!({
        "Id": format!("{project}-{service}"), "Names": [format!("/{project}-{service}-1")],
        "Image": format!("{project}-{service}"), "Created": 1, "Ports": ports,
        "Labels": {
            "com.docker.compose.project": project, "com.docker.compose.service": service,
            "com.docker.compose.project.working_dir": dir,
        },
        "State": state, "Status": if state == "running" { "Up" } else { "Exited (0)" },
    }))
    .unwrap()
}

fn worktree(path: &str, name: &str) -> Worktree {
    Worktree { path: path.into(), name: name.into() }
}

#[test]
fn each_worktree_its_own_stack_the_checkout_first() {
    let worktrees = [
        worktree("/w/shop", "main"),
        worktree("/w/shop/.claude/worktrees/fix", "fix"),
        worktree("/w/shop-feature", "feature"),
    ];
    let (projects, _) = compose::group(&[
        container("shop", "web", "/w/shop", "running", Some(8080)),
        container("fix", "web", "/w/shop/.claude/worktrees/fix", "exited", None),
    ]);
    let rows = rows(&worktrees, &projects, Some("/w/shop-feature"), None, |it| it.name == "shop");
    let names: Vec<&str> = rows.iter().map(|it| it.worktree.name.as_str()).collect();
    assert_eq!(names, ["feature", "main", "fix"]);
    assert_eq!(rows[0].state, "no stack");
    assert!(rows[0].current);
    assert_eq!(rows[0].kind, Kind::Idle);
    let main = rows[1].project.as_ref().map(|it| it.name.as_str());
    assert_eq!(main, Some("shop"), "the main worktree's own, not the nested one's");
    assert_eq!(rows[1].ports, ["8080→80"]);
    assert!(rows[1].moved);
    assert_eq!(rows[1].images, ["web: shop-web"]);
    assert_eq!(rows[1].kind, Kind::Good);
    assert_eq!(rows[2].project.as_ref().map(|it| it.name.as_str()), Some("fix"));
    assert_eq!(rows[2].state, "stopped");
}

#[test]
fn a_worktree_with_two_projects_counts_the_other() {
    let worktrees = [worktree("/w/shop", "main")];
    let (projects, _) = compose::group(&[
        container("b", "web", "/w/shop", "running", None),
        container("a", "web", "/w/shop/sub", "running", None),
    ]);
    let rows = rows(&worktrees, &projects, None, None, |_| false);
    assert_eq!(rows[0].project.as_ref().map(|it| it.name.as_str()), Some("a"));
    assert_eq!(rows[0].others, 1);
    assert!(!rows[0].current);
}
