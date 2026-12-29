use overterm_kube_fake::docs;
use serde_json::json;

use super::fields::{at, marks, parts, slot};
use super::*;

const TEXT: &str = "\
apiVersion: apps/v1
kind: Deployment # what it is
metadata:
  name: web
  labels:
    app: web
spec:
  replicas: 2
  template:
    spec:
      containers:
      - name: web
        args: [\"--port\",
          name: 80]
        limits:
          cpu: 500m
      - name: beside
        imag: \"a: b\"
  strategy:
    type: RollingUpdate
---
apiVersion: v1
kind: \"ConfigMap\"
data:
  nginx.conf: |
    server:
      listen: 80
  \"quoted.key\": yes
";

fn apps() -> Document {
    Document::read(docs::apps().to_string().as_bytes()).unwrap()
}

fn deployment() -> Named {
    Named::new("apps/v1", "Deployment").unwrap()
}

fn path(text: &str) -> Vec<String> {
    text.split('.').filter(|it| !it.is_empty()).map(ToOwned::to_owned).collect()
}

fn doc(of: &str) -> Doc {
    match apps().look(&deployment(), &path(of)) {
        Looked::Found(doc) => *doc,
        other => panic!("{of}: {other:?}"),
    }
}

#[test]
fn a_document_is_only_where_documents_are() {
    let index = Index::read(docs::index().to_string().as_bytes()).unwrap();
    assert_eq!(index.path(&deployment()), Some("/openapi/v3/apis/apps/v1?hash=A1"));
    assert_eq!(index.path(&Named::new("elsewhere/v1", "Any").unwrap()), None);
    let long = format!("/openapi/v3/{}", "a".repeat(LONGEST));
    for path in [
        "/openapi/v3/../../api/v1/secrets",
        "/openapi/v3/%2e%2e/api/v1/secrets",
        "/openapi/v3/a%2F..%2Fb",
        "/openapi/v3/a//b",
        "/openapi/v3/",
        "/openapi/v3/a b",
        "/openapi/v3/a\\b",
        "http://elsewhere/openapi/v3/a",
        &long,
    ] {
        assert!(!is_safe(path), "{path}");
    }
    assert!(Index::read(b"{}").is_err() && Index::read(b"<html>").is_err());
}

#[test]
fn a_field_is_said_as_kubectl_says_it() {
    let replicas = doc("spec.replicas");
    assert_eq!(
        (&*replicas.field.of, replicas.title()),
        ("integer", "Deployment.spec.replicas".into())
    );
    assert_eq!(replicas.field.short(), "Number of desired pods.");
    assert!(!replicas.field.is_required && replicas.fields.is_empty());
    let types = [
        ("spec", "DeploymentSpec"),
        ("spec.selector", "map[string]string"),
        ("spec.template.spec.containers", "[]Container"),
        ("spec.template.spec.containers.[].port", "IntOrString"),
        ("spec.template.spec.containers.limits", "map[string]Quantity"),
        ("spec.template.spec.containers.limits.cpu", "Quantity"),
    ];
    for (of, called) in types {
        assert_eq!(doc(of).field.of, called, "{of}");
    }
    // A list's fields are those of what is in it.
    let containers = doc("spec.template.spec.containers");
    assert!(containers.field.is_required);
    let name = containers.fields.iter().find(|it| it.name == "name").unwrap();
    assert!(name.is_required && name.about == "Name of the container.");
    let policy = doc("spec.template.spec.restartPolicy");
    assert_eq!(policy.choices, ["Always", "Never", "OnFailure"]);
    let hover = policy.hover("fake-dev's API");
    assert!(hover.contains("One of: Always, Never, OnFailure"), "{hover}");
    assert_eq!(doc("").field.name, "Deployment");
}

#[test]
fn what_isnt_known_is_told_from_what_nobody_says() {
    let look = |of: &str| apps().look(&deployment(), &path(of));
    let unknown = |at, holder: &str| Looked::Unknown { at, holder: holder.into() };
    assert_eq!(look("spec.replica"), unknown(1, "Deployment.spec"));
    assert_eq!(
        look("spec.template.spec.containers.[].imag"),
        unknown(5, "Deployment.spec.template.spec.containers")
    );
    assert_eq!(look("spec.replicas.more"), unknown(2, "Deployment.spec.replicas"));
    assert_eq!(look("status.anything.at.all"), Looked::Open);
    let other = Named::new("apps/v1", "Deploymint").unwrap();
    assert_eq!(apps().look(&other, &[]), Looked::NoKind);
}

#[test]
fn a_schema_that_leads_to_itself_ends() {
    let itself = json!({ "$ref": "#/components/schemas/a" });
    let mut deep = json!({ "type": "string" });
    // Each of them is a level of the schema and one of its fields.
    for _ in 0..100 {
        deep = json!({ "properties": { "a": deep } });
    }
    let of = |more: Value| {
        json!({ "components": { "schemas": {
            "a": { "allOf": [itself, { "$ref": "#/components/schemas/b" }], "properties": { "it": itself },
                "x-kubernetes-group-version-kind": [{ "version": "v1", "kind": "A" }] },
            "b": { "allOf": [itself] },
            "deep": more,
        } } })
    };
    let kind = Named::new("v1", "A").unwrap();
    // As deep as a document may be read at all.
    let read = Document::read(of(json!({})).to_string().as_bytes()).unwrap();
    let all = path(&["it"; 20].join("."));
    assert!(matches!(read.look(&kind, &all), Looked::Found(_)));
    assert_eq!(read.look(&kind, &path(&["it"; 40].join("."))), Looked::Open);
    // Deeper than JSON is read here: it is said, and nothing falls over.
    assert!(Document::read(of(deep).to_string().as_bytes()).is_err());
}

#[test]
fn each_field_of_a_manifest_has_its_path() {
    let parts = parts(TEXT);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].named(), Some(deployment()));
    assert_eq!(parts[1].named(), Named::new("v1", "ConfigMap"));
    let all: Vec<_> = parts.iter().flat_map(|it| &it.keys).map(|it| it.path.join(".")).collect();
    let of_deployment = [
        "apiVersion",
        "kind",
        "metadata",
        "metadata.name",
        "metadata.labels",
        "metadata.labels.app",
        "spec",
        "spec.replicas",
        "spec.template",
        "spec.template.spec",
        "spec.template.spec.containers",
        "spec.template.spec.containers.[].name",
        "spec.template.spec.containers.[].args",
        "spec.template.spec.containers.[].limits",
        "spec.template.spec.containers.[].limits.cpu",
        "spec.template.spec.containers.[].name",
        "spec.template.spec.containers.[].imag",
        "spec.strategy",
        "spec.strategy.type",
    ];
    let of_map = ["apiVersion", "kind", "data", "data.nginx.conf", "data.quoted.key"];
    assert_eq!(all, [&of_deployment[..], &of_map].concat());
    for key in parts.iter().flat_map(|it| &it.keys) {
        assert_eq!(&TEXT[key.place.clone()], key.path.last().unwrap());
    }
}

#[test]
fn a_place_is_the_field_whose_line_it_is_on() {
    let of = |what: &str| at(TEXT, TEXT.find(what).unwrap() + 2).unwrap();
    assert_eq!(of("replicas").1, ["spec", "replicas"]);
    assert_eq!(of("500m").1.last().unwrap(), "cpu");
    assert_eq!(of("quoted").0.kind, "ConfigMap");
    assert_eq!(at("", 0), None);
    assert_eq!(at("é: é", 1), None);
}

#[test]
fn a_field_is_offered_where_it_goes() {
    let offers = |text: &str| -> Vec<String> {
        let caret = text.find('^').unwrap();
        let text = text.replacen('^', "", 1);
        let Some(slot) = slot(&text, caret) else { return vec!["none".into()] };
        slot.offers(&apps()).into_iter().map(|it| it.name).collect()
    };
    let head = "apiVersion: apps/v1\nkind: Deployment\nspec:\n";
    // Not those that are there; what begins so first, and of those what has to be there.
    assert_eq!(offers(&format!("{head}  replicas: 1\n  s^")), ["selector", "revisionHistoryLimit"]);
    assert_eq!(
        offers(&format!("{head}  ^\n  template: {{}}")),
        ["selector", "replicas", "revisionHistoryLimit"]
    );
    let items = format!("{head}  template:\n    spec:\n      containers:\n      - name: a\n");
    assert_eq!(offers(&format!("{items}        ima^\n")), ["image"]);
    assert_eq!(offers(&format!("{items}      - na^\n")), ["name"]);
    assert_eq!(offers(&format!("{items}        args: |\n          na^")), ["none"]);
    assert_eq!(offers(&format!("{head}  replicas: re^")), ["none"]);
    assert_eq!(offers("spec:\n  re^"), ["none"]);
    let text = format!("{head}  re");
    let slot = slot(&text, text.len()).unwrap();
    assert_eq!((&text[slot.typed.clone()], slot.is_last), ("re", true));
}

#[test]
fn only_what_a_read_document_doesnt_know_is_marked() {
    let document = apps();
    let kind = deployment();
    let of = |named: &Named| (named.group == kind.group).then_some(&document);
    let marks = marks(TEXT, "fake-dev's API", of);
    let said: Vec<_> = marks.iter().map(|it| (&TEXT[it.place.clone()], &*it.words)).collect();
    let unknown = [
        (
            "imag",
            "Unknown field “imag”: Deployment.spec.template.spec.containers has none in \
             fake-dev's API.",
        ),
        ("strategy", "Unknown field “strategy”: Deployment.spec has none in fake-dev's API."),
    ];
    assert_eq!(said, unknown);
    let other = TEXT.replacen("kind: Deployment", "kind: Deploymint", 1);
    let marks = super::fields::marks(&other, "It", of);
    assert_eq!(marks[0].words, "It serves no Deploymint at apps/v1.");
}

#[test]
fn a_large_text_isnt_gone_through() {
    let long = "a: b\n".repeat(500_000);
    assert!(parts(&long).is_empty() && slot(&long, 1).is_none());
}

proptest::proptest! {
    #[test]
    fn whatever_is_typed_is_gone_through(text in "[-a:'\"|{}\\[\\] \\n#é]{0,80}", place in 0usize..90) {
        for part in parts(&text) {
            for key in part.keys {
                proptest::prop_assert!(!text[key.place].is_empty());
            }
        }
        let _ = (at(&text, place), slot(&text, place));
    }
}
