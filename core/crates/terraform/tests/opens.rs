//! What an output leads to.

use overterm_terraform::opens::{Cluster, Database, Engine, Opens, Service, opens};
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
        "ftp://acme.example/db",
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
fn a_database_is_known_by_its_scheme_or_by_what_it_is_called() {
    let of = |name: &str, value| opens(&output(name, value));
    let database = |path: &str, engine, host: &str, port, name: Option<&str>| {
        let (path, host, name) = (path.into(), host.into(), name.map(Into::into));
        Opens::Database(Database { path, engine, host, port, name })
    };
    let host = "shop.abc.eu-west-1.rds.amazonaws.com";
    // Who it is for is left behind.
    let said = of("dsn", text(&format!("postgres://acme:hunter2@{host}:5433/shop?sslmode=on")));
    assert_eq!(said, [database("dsn", Engine::Postgres, host, Some(5433), Some("shop"))]);
    assert!(!format!("{said:?}").contains("hunter2"));
    let said = of("endpoint", text(&format!("{host}:3306")));
    assert_eq!(said, [database("endpoint", Engine::Mysql, host, Some(3306), None)]);
    let said = of("aurora_mysql_writer", text("Shop.Acme.Example"));
    let expected = database("aurora_mysql_writer", Engine::Mysql, "shop.acme.example", None, None);
    assert_eq!(said, [expected]);
    let port = ("port".to_owned(), Value::Number("5439".into()));
    let value = Value::Object(vec![("host".into(), text("shop.acme.example")), port]);
    let expected = database("db.host", Engine::Redshift, "shop.acme.example", Some(5439), None);
    assert_eq!(of("db", value), [expected]);
    for (name, other) in [
        ("db_name", "shop.v1"),
        ("api_endpoint", "shop.acme.example"),
        ("db_host", "shop"),
        ("db_host", "shop.acme.example:0"),
        ("db_host", "shop.acme.example -x"),
        ("db_host", "-shop.acme.example"),
        ("db_url", "postgres://shop.acme.example:x/db"),
        ("db_url", "postgres://a b@shop.acme .example/db"),
        ("db_url", "redis://shop.acme.example"),
        ("db_url", "postgres://acme:\u{2022}\u{2022}@shop.acme.example/db"),
    ] {
        assert_eq!(of(name, text(other)), [], "{name} {other}");
    }
    // Of a name that isn't a plain word nothing is kept.
    let odd = of("url", text("mysql://shop.acme.example/a%20b"));
    assert_eq!(odd, [database("url", Engine::Mysql, "shop.acme.example", None, None)]);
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
