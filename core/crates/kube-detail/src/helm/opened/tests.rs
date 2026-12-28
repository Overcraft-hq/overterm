use std::io::Write as _;

use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::json;

use super::*;
use crate::history::compare::Change;

const MANIFEST: &str = "---
# Source: web/templates/secret.yaml
apiVersion: v1
kind: Secret
metadata: {name: web}
stringData:
  anything: hunter22
data:
  pin: aHVudGVyMjI=
---
# Source: web/templates/nothing.yaml
---
# Source: web/templates/deployment.yaml
# The password is hunter22
apiVersion: apps/v1
kind: Deployment
metadata: {name: web}
spec:
  template:
    spec:
      automountServiceAccountToken: false
      containers:
      - name: app
        image: registry.example/web:1.4
        env:
        - {name: DB_PASSWORD, value: hunter22}
        - {name: LOG_LEVEL, value: debug}
        - {name: DB, value: 'postgres://shop:hunter22@db/shop'}
---
kind: Broken
password: [hunter22
";

fn release(revision: u32, config: &Value, manifest: &str) -> Value {
    json!({
        "name": "web", "namespace": "shop", "version": revision,
        "info": { "status": "deployed", "description": "Upgrade complete",
            "last_deployed": "2026-01-01T10:00:00.123456789+02:00",
            "notes": "Open https://admin:hunter22@shop.example" },
        "chart": { "metadata": { "name": "web", "version": "1.2.3", "appVersion": "4.5" },
            "values": { "replicas": 1, "auth": { "user": "shop", "pin": 1234 },
                "gone": { "a": 1 }, "resources": { "cpu": "1", "memory": "1Gi" } } },
        "config": config,
        "manifest": manifest,
    })
}

fn zipped(release: &Value) -> String {
    let mut zip = GzEncoder::new(Vec::new(), Compression::fast());
    zip.write_all(release.to_string().as_bytes()).unwrap();
    STANDARD.encode(zip.finish().unwrap())
}

fn answer(release: &Value) -> Vec<u8> {
    let kept = STANDARD.encode(zipped(release));
    json!({ "kind": "Secret", "data": { "release": kept } }).to_string().into_bytes()
}

fn given() -> Value {
    json!({ "replicas": 3, "gone": null, "resources": { "cpu": "2" },
        "database": { "password": "hunter22", "host": "db" },
        "extraEnv": [{ "name": "API_TOKEN", "value": "hunter22" }, { "name": "A", "value": "b" }],
        "url": "https://shop:hunter22@shop.example/x" })
}

#[test]
fn a_record_is_shown_without_what_is_secret() {
    let opened = read(&answer(&release(7, &given(), MANIFEST)), Storage::Secrets).unwrap();
    assert_eq!((&*opened.release, opened.revision), ("web", 7));
    assert_eq!(opened.chart.to_string(), "web-1.2.3");
    assert_eq!(opened.chart.app_version, "4.5");
    assert_eq!(opened.deployed, Some(1_767_254_400_123));
    for text in [&opened.values, &opened.all_values, &opened.manifest, &opened.notes] {
        assert!(!text.contains("hunter22") && !text.contains("aHVudGVyMjI"), "{text}");
    }
    assert!(opened.values.contains("  host: db\n") && opened.values.contains("value: b\n"));
    assert_eq!(opened.masked, 3, "{}", opened.values);
    // The chart's own under them: a map is laid over, a null takes one away.
    assert!(opened.all_values.contains("  cpu: \"2\"\n  memory: 1Gi\n"), "{}", opened.all_values);
    assert!(opened.all_values.contains("replicas: 3\n") && !opened.all_values.contains("gone"));
    assert!(!opened.all_values.contains("1234"), "a number is one too");
    assert_eq!(opened.secrets, 1);
    assert_eq!(opened.left_out, 1);
    let manifest = &opened.manifest;
    assert!(manifest.contains("# Source: web/templates/deployment.yaml\napiVersion: apps/v1\n"));
    assert!(manifest.contains("automountServiceAccountToken: false"), "{manifest}");
    assert!(manifest.contains("value: debug") && !manifest.contains("nothing.yaml"));
    assert_eq!(format!("{opened:?}"), "Opened(web v7)");
}

#[test]
fn two_revisions_say_which_password_is_another_and_not_what_it_is() {
    let old = answer(&release(6, &given(), MANIFEST));
    let same = compare(Some(&old), &old, Storage::Secrets).unwrap();
    assert!(same.is_empty(), "{same:?}");
    let mut given = given();
    given["database"]["password"] = "ghp_fake".into();
    given["replicas"] = 4.into();
    let manifest =
        MANIFEST.replace("web:1.4", "web:1.5").replace("anything: hunter22", "anything: x");
    let new = answer(&release(7, &given, &manifest));
    let lines = compare(Some(&old), &new, Storage::Secrets).unwrap();
    let has =
        |change, text: &str| lines.iter().any(|it| it.change == change && it.text.contains(text));
    assert!(has(Change::Removed, "replicas: 3") && has(Change::Added, "replicas: 4"));
    assert!(has(Change::Removed, "web:1.4") && has(Change::Added, "web:1.5"));
    assert!(has(Change::Removed, "password: •••••• (before)"), "{lines:?}");
    assert!(has(Change::Added, "password: •••••• (after)"));
    assert!(has(Change::Added, "anything: •••••• (after)"));
    assert!(!has(Change::Added, "pin:"));
    let all =
        |lines: &[Line]| lines.iter().map(|it| it.text.clone()).collect::<Vec<_>>().join("\n");
    assert!(!all(&lines).contains("hunter22") && !all(&lines).contains("ghp_fake"));
    let alone = compare(None, &new, Storage::Secrets).unwrap();
    assert!(alone.iter().all(|it| it.change == Change::Added) && !alone.is_empty());
    assert!(!all(&alone).contains("hunter22") && !all(&alone).contains("before"));
}

#[test]
fn the_record_is_asked_for_by_its_name_alone() {
    let record = Record {
        storage: Storage::Secrets,
        namespace: "shop".into(),
        object: "sh.helm.release.v1.web.v7".into(),
        release: "web".into(),
        revision: 7,
        status: "deployed".into(),
        updated: None,
    };
    let path = "/api/v1/namespaces/shop/secrets/sh.helm.release.v1.web.v7";
    assert_eq!(record.ask().path, path);
    let odd = Record { object: "a/../b?c".into(), ..record };
    assert!(
        !odd.ask().path.contains("..") || !odd.ask().path.contains("/../"),
        "{}",
        odd.ask().path
    );
}

#[test]
fn what_is_no_record_says_so_and_nothing_of_it() {
    let read = |body: &Value| read(body.to_string().as_bytes(), Storage::Secrets);
    let kept = |text: &str| json!({ "kind": "Secret", "data": { "release": text } });
    assert_eq!(read(&json!({ "kind": "Secret", "data": {} })), Err(Unread::NoRecord));
    assert_eq!(read(&json!({ "kind": "Pod", "data": { "release": "x" } })), Err(Unread::NoRecord));
    assert_eq!(read(&kept("hunter22!")), Err(Unread::Broken));
    let broken = STANDARD.encode(&zipped(&json!({}))[..20]);
    assert_eq!(read(&kept(&broken)), Err(Unread::Broken));
    assert_eq!(super::read(b"{", Storage::Secrets), Err(Unread::NoRecord));
    // Older ones aren't zipped, and in a ConfigMap they are in base64 once.
    let plain = STANDARD.encode(release(1, &json!({}), "").to_string());
    let body = json!({ "kind": "ConfigMap", "data": { "release": plain } }).to_string();
    let opened = super::read(body.as_bytes(), Storage::ConfigMaps).unwrap();
    assert_eq!((opened.revision, &*opened.values, &*opened.manifest), (1, "", ""));
}

#[test]
fn a_record_that_unzips_to_more_than_it_should_is_not_read() {
    let mut zip = GzEncoder::new(Vec::new(), Compression::best());
    let nothing = vec![b' '; 1 << 20];
    for _ in 0..33 {
        zip.write_all(&nothing).unwrap();
    }
    let kept = STANDARD.encode(STANDARD.encode(zip.finish().unwrap()));
    let body = json!({ "kind": "Secret", "data": { "release": kept } }).to_string();
    assert!(body.len() < 100_000);
    assert_eq!(read(body.as_bytes(), Storage::Secrets), Err(Unread::TooLarge));
}
