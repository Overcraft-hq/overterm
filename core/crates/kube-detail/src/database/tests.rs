use serde_json::json;

use super::*;

fn pod(container: Value) -> Value {
    json!({ "kind": "Pod", "spec": { "containers": [container] } })
}

#[test]
fn a_postgres_pod_is_read_and_its_password_left_in_its_secret() {
    let env = json!([
        { "name": "POSTGRES_USER", "value": "shop" },
        { "name": "POSTGRES_PASSWORD", "valueFrom": { "secretKeyRef": { "name": "pg-auth", "key": "password" } } },
    ]);
    let target = detect(&pod(json!({ "name": "db", "image": "postgres:16", "env": env }))).unwrap();
    assert_eq!(
        (target.kind, target.port, &*target.container),
        (DatabaseKind::Postgres, 5432, "db")
    );
    assert!(target.is_password_in_secret());
    let wants = target.wants();
    assert_eq!(wants.iter().map(Want::said).collect::<Vec<_>>(), ["pg-auth (password)"]);
    let unread = connection(&target, "db-0", "kind-fake", "shop", 15_432, &Read::default());
    assert_eq!(unread.connection.user, "shop");
    assert_eq!((unread.connection.host.as_str(), unread.connection.port), (LOOPBACK, Some(15_432)));
    assert_eq!(unread.password, None, "nothing read, nothing taken");
    let read = Read {
        values: [("pg-auth/password".into(), "made-up-pw".into())].into(),
        read: ["pg-auth".into()].into(),
    };
    let guess = connection(&target, "db-0", "kind-fake", "shop", 15_432, &read);
    assert_eq!(guess.password.as_deref(), Some("made-up-pw"));
    assert_eq!(guess.connection.name, "db-0 · kind-fake/shop");
}

#[test]
fn a_password_written_in_the_spec_is_left_to_type() {
    let env = json!([{ "name": "POSTGRES_PASSWORD", "value": "made-up-pw" }]);
    let target = detect(&pod(json!({ "image": "postgres:16", "env": env }))).unwrap();
    let guess = connection(&target, "db-0", "kind-fake", "shop", 1, &Read::default());
    assert_eq!(guess.password, None);
    assert!(target.wants().is_empty());
}

#[test]
fn a_read_never_prints_a_value() {
    let read = Read {
        values: [("pg-auth/password".into(), "made-up-pw".into())].into(),
        read: ["pg-auth".into()].into(),
    };
    let printed = format!("{read:?}");
    assert!(printed.contains("pg-auth/password") && !printed.contains("made-up-pw"), "{printed}");
}

#[test]
fn only_text_is_taken_of_a_secret() {
    let values: BTreeMap<String, Vec<u8>> =
        [("pw".into(), b"made-up-pw".to_vec()), ("bin".into(), vec![0xFF])].into();
    let taken = take(&values, &["pw".into(), "bin".into(), "missing".into()]);
    assert_eq!(taken, [("pw".to_owned(), "made-up-pw".to_owned())].into());
}

#[test]
fn a_statefulsets_origin_keeps_its_pod() {
    let origin = origin("kind-fake", "shop", (PodOwner::Statefulset, "db"), Some("db-1"), 5432);
    let Some(Place::Pod(pod)) = origin.place() else { panic!("a pod's") };
    assert_eq!((pod.pod.as_deref(), pod.port), (Some("db-1"), 5432));
    let origin = origin_of_deployment();
    let Some(Place::Pod(pod)) = origin.place() else { panic!("a pod's") };
    assert_eq!(pod.pod, None, "a Deployment's pods come and go");
}

fn origin_of_deployment() -> Origin {
    origin("kind-fake", "shop", (PodOwner::Deployment, "web"), Some("web-1"), 5432)
}
