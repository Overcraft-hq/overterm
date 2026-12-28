//! What an output leads to.

use overterm_terraform::opens::{Cluster, Opens, Service, opens};
use overterm_terraform::state::Output;
use overterm_terraform::value::Value;

fn text(it: &str) -> Value {
    Value::Text(it.into())
}

fn output(name: &str, value: Value) -> Output {
    Output { name: name.into(), kind: "string".into(), is_sensitive: false, value: Some(value) }
}

fn cluster(service: Service, name: Option<&str>, server: Option<&str>) -> Cluster {
    Cluster { service, name: name.map(Into::into), server: server.map(Into::into) }
}

#[test]
fn an_address_of_the_web_opens_and_nothing_that_only_looks_like_one() {
    let of = |it: &str| opens(&output("site", text(it)));
    for address in
        ["https://acme.example/a?b=c#d", "http://acme.example:8080", "HTTPS://Acme.Example/"]
    {
        assert_eq!(of(address), [Opens::Web(address.into())]);
    }
    for other in [
        "https://acme:pw@acme.example/",
        "https://acme@acme.example",
        "file:///etc/hosts",
        "javascript://acme.example/%0aalert(1)",
        "https://",
        "https:///a",
        "https://acme.example/a b",
        "https://acme.example/\u{202e}a",
        "https://acme.example\\@other.example",
        "https://acme.example/\u{2022}\u{2022}",
        "acme.example",
        "postgres://acme.example/db",
    ] {
        assert_eq!(of(other), [], "{other}");
    }
}

#[test]
fn of_what_is_sensitive_nothing_is_said() {
    let sensitive = Output { is_sensitive: true, ..output("site", text("https://acme.example")) };
    assert_eq!(opens(&sensitive), []);
    assert_eq!(opens(&output("site", Value::Sensitive)), []);
    let masked = "arn:aws:eks:eu-west-1:000000000000:cluster/\u{2022}\u{2022}";
    assert_eq!(opens(&output("cluster", text(masked))), []);
    let part = Value::Object(vec![
        ("token".into(), Value::Sensitive),
        ("url".into(), text("https://acme.example")),
    ]);
    assert_eq!(opens(&output("api", part)), [Opens::Web("https://acme.example".into())]);
}

#[test]
fn a_cluster_is_put_together_from_what_is_said_of_it() {
    let value = Value::Object(vec![
        ("arn".into(), text("arn:aws:eks:eu-west-1:000000000000:cluster/acme-dev")),
        ("endpoint".into(), text("https://ABC.gr7.eu-west-1.eks.amazonaws.com")),
        ("console".into(), text("https://acme.example/console")),
    ]);
    let server = "abc.gr7.eu-west-1.eks.amazonaws.com";
    assert_eq!(
        opens(&output("cluster", value)),
        [
            Opens::Web("https://acme.example/console".into()),
            Opens::Cluster(cluster(Service::Eks, Some("acme-dev"), Some(server))),
        ]
    );
    let of = |name: &str, it: &str| opens(&output(name, text(it)));
    let gke = "projects/acme/locations/europe-west1/clusters/acme-gke";
    assert_eq!(of("id", gke), [Opens::Cluster(cluster(Service::Gke, Some("acme-gke"), None))]);
    assert_eq!(
        of("gke_endpoint", "203.0.113.7"),
        [Opens::Cluster(cluster(Service::Gke, None, Some("203.0.113.7")))]
    );
    assert_eq!(of("endpoint", "203.0.113.7"), []);
    assert_eq!(
        of("host", "acme-1.hcp.westeurope.azmk8s.io"),
        [Opens::Cluster(cluster(Service::Aks, None, Some("acme-1.hcp.westeurope.azmk8s.io")))]
    );
}

#[test]
fn its_context_is_known_by_the_address_and_else_by_the_name() {
    let contexts = [
        ("one", "arn:aws:eks:eu-west-1:000000000000:cluster/acme-dev", Some("https://a.example")),
        ("two", "two", Some("https://b.example:443")),
        ("three", "gke_acme_europe-west1_acme-gke", None),
        ("not-acme-gke", "x", None),
    ];
    let find = |it: Cluster| it.context(contexts.iter().copied()).map(str::to_owned);
    let eks = |name, server| find(cluster(Service::Eks, name, server));
    assert_eq!(eks(None, Some("b.example")).as_deref(), Some("two"));
    assert_eq!(eks(Some("acme-dev"), None).as_deref(), Some("one"));
    // Of the same name, and elsewhere.
    assert_eq!(eks(Some("acme-dev"), Some("c.example")), None);
    assert_eq!(eks(Some("dev"), None), None);
    let gke = find(cluster(Service::Gke, Some("acme-gke"), Some("203.0.113.7")));
    assert_eq!(gke.as_deref(), Some("three"));
}

#[test]
fn a_name_is_written_into_a_command_only_where_it_is_a_plain_word() {
    let says = |name| cluster(Service::Eks, Some(name), None).missing();
    assert!(says("acme-dev").ends_with("--name acme-dev"));
    for odd in ["a; rm -rf /", "$(id)", "--profile", "a\nb"] {
        assert!(says(odd).ends_with("--name <name>"), "{odd}");
    }
}
