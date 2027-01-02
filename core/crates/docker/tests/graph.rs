//! A compose project's Graph tab (Swift's `ComposeGraph`): columns by what
//! waits for what, each node's state and ports.

use overterm_docker::compose::{self, ComposeConfig, ComposeProject};
use overterm_docker::graph::{Edge, Graph, Kind};
use overterm_docker::models::ContainerSummary;
use serde_json::json;

fn container(
    name: &str,
    service: &str,
    depends: &str,
    state: &str,
    status: &str,
    ports: serde_json::Value,
) -> ContainerSummary {
    serde_json::from_value(json!({
        "Id": format!("{name}-id"),
        "Names": [format!("/{name}")],
        "Image": "img",
        "ImageID": "sha256:1",
        "Command": "run",
        "Created": 1,
        "State": state,
        "Status": status,
        "Ports": ports,
        "Labels": {
            "com.docker.compose.project": "shop",
            "com.docker.compose.service": service,
            "com.docker.compose.depends_on": depends,
            "com.docker.compose.container-number": "1",
        },
    }))
    .expect("a container")
}

fn shop() -> ComposeProject {
    let rows = vec![
        container(
            "shop-web-1",
            "web",
            "api:service_started:false",
            "running",
            "Up 2 minutes",
            json!([
                {"IP": "0.0.0.0", "PrivatePort": 80, "PublicPort": 8080, "Type": "tcp"},
                {"IP": "::", "PrivatePort": 80, "PublicPort": 8080, "Type": "tcp"},
                {"IP": "0.0.0.0", "PrivatePort": 53, "PublicPort": 5353, "Type": "udp"},
            ]),
        ),
        container(
            "shop-api-1",
            "api",
            "db:service_healthy:true,cache:service_started:false,gone:service_started:false",
            "running",
            "Up 2 minutes",
            json!([]),
        ),
        container("shop-db-1", "db", "", "exited", "Exited (1) 3 minutes ago", json!([])),
        container("shop-cache-1", "cache", "", "exited", "Exited (0) 3 minutes ago", json!([])),
    ];
    let (mut projects, _) = compose::group(&rows);
    projects.remove(0)
}

#[test]
fn columns_follow_what_waits_for_what() {
    let graph = Graph::of(&shop(), None);
    let placed: Vec<(&str, usize, usize)> =
        graph.nodes.iter().map(|it| (it.name.as_str(), it.layer, it.row)).collect();
    assert_eq!(placed, [("cache", 0, 0), ("db", 0, 1), ("api", 1, 0), ("web", 2, 0)]);
    assert_eq!((graph.layers(), graph.rows()), (3, 2));
    let edge = |from: &str, to: &str| Edge { from: from.into(), to: to.into() };
    // A service the project hasn't is no edge.
    assert_eq!(graph.edges, [edge("api", "cache"), edge("api", "db"), edge("web", "api")]);
}

#[test]
fn a_node_says_its_state_and_ports() {
    let graph = Graph::of(&shop(), None);
    let web = graph.node("web").unwrap();
    assert_eq!((web.kind, web.word.as_str()), (Kind::Good, "Running"));
    // One port for both families, a udp one said so.
    assert_eq!(web.ports, ["5353→53/udp", "8080→80"]);
    let db = graph.node("db").unwrap();
    assert_eq!((db.kind, db.word.as_str()), (Kind::Failed, "Exited with code 1"));
    let cache = graph.node("cache").unwrap();
    assert_eq!((cache.kind, cache.word.as_str()), (Kind::Idle, "Stopped"));
}

#[test]
fn a_cycle_is_cut_where_it_closes() {
    let rows = vec![
        container("shop-a-1", "a", "b:service_started:false", "running", "Up", json!([])),
        container("shop-b-1", "b", "a:service_started:false", "running", "Up", json!([])),
    ];
    let (projects, _) = compose::group(&rows);
    let graph = Graph::of(&projects[0], None);
    assert_eq!(graph.nodes.len(), 2);
    assert_eq!(graph.edges.len(), 2);
}

#[test]
fn a_planned_project_says_its_files_ports() {
    let output = json!({
        "name": "shop",
        "services": {
            "web": {"image": "nginx", "ports": [{"target": 80, "published": "8080", "protocol": "tcp"}], "depends_on": {"db": {"condition": "service_started"}}},
            "db": {"image": "postgres"},
        },
    })
    .to_string();
    let project = ComposeConfig::parse(&output).expect("a project").project("/w/shop");
    let graph = Graph::of(&project, None);
    let web = graph.node("web").unwrap();
    assert_eq!(
        (web.layer, web.word.as_str(), web.ports.clone()),
        (1, "Not created", vec!["8080→80".to_owned()])
    );
    assert_eq!(graph.edges, [Edge { from: "web".into(), to: "db".into() }]);
}
