//! Lists and refusals as the server sends them, and as it never should.

mod common;

use common::*;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::row::CellKind;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::table::{Column, Reader, Table};
use serde_json::value::RawValue;
use serde_json::{Value, json};

fn cell(raw: &str) -> (CellKind, String) {
    let answer = format!(
        r#"{{"kind":"Table","columnDefinitions":[{{"name":"Name"}},{{"name":"V"}}],"rows":[{{"cells":["a",{raw}]}}]}}"#
    );
    let table = Reader::new(&Kind::pods(), None).read(answer.as_bytes(), None).expect("a list");
    let cell = table.rows[0].cell(1);
    (cell.kind, cell.text.to_owned())
}

#[test]
fn a_table_keeps_its_columns_and_its_cells() {
    let mut answer = table(
        pod_definitions(),
        &[
            json!(["a", "1/1", "Running", 0, "1m"]),
            json!(["b", "0/1", "CrashLoopBackOff", "7 (2m ago)", "1h", null]),
        ],
    );
    answer["metadata"] =
        json!({"resourceVersion": "42", "continue": "abc", "remainingItemCount": 3});
    let table = read(&Kind::pods(), Some("ns"), &answer);
    assert_eq!(ids(&table), ["ns/a", "ns/b"]);
    assert_eq!(table.columns.iter().map(|c| &*c.name).collect::<Vec<_>>(), POD_COLUMNS);
    assert_eq!(table.columns.iter().filter(|c| c.priority == 0).count(), 5);
    assert_eq!(
        (table.version.as_deref(), table.next.as_deref(), table.remaining),
        (Some("42"), Some("abc"), Some(3))
    );
    assert_eq!(table.columns.find("status"), Some(2));
    let [a, b] = &table.rows[..] else { panic!() };
    assert_eq!(
        (a.cell(3).kind, a.cell(3).text, a.cell(3).number()),
        (CellKind::Integer, "0", Some(0.0))
    );
    assert_eq!((b.cell(3).kind, b.cell(3).text), (CellKind::Text, "7 (2m ago)"));
    assert_eq!(
        (b.cells(), b.cell(5).kind, b.cell(6).kind, b.cell(99).text),
        (6, CellKind::None, CellKind::None, "")
    );
}

#[test]
fn every_kind_of_cell_is_said_as_kubectl_says_it() {
    use CellKind::{Bool, Integer, Json, None, Number, Text};
    for (raw, kind, text) in [
        ("1", Integer, "1"),
        ("-7", Integer, "-7"),
        ("-0", Integer, "0"),
        ("9223372036854775807", Integer, "9223372036854775807"),
        ("18446744073709551615", Integer, "18446744073709551615"),
        ("1.5", Number, "1.5"),
        ("5.0", Number, "5"),
        ("1e3", Number, "1000"),
        ("1E-3", Number, "0.001"),
        ("-0.0", Number, "0"),
        ("0.1", Number, "0.1"),
        ("123456789.125", Number, "123456789.125"),
        ("9007199254740993.0", Number, "9007199254740992"),
        ("1e300", Number, "1e300"),
        ("true", Bool, "true"),
        ("false", Bool, "false"),
        ("null", None, ""),
        (r#""""#, Text, ""),
        (r#""a\n\"\\\u00e7\ud83d\ude80""#, Text, "a\n\"\\ç🚀"),
        (r#""日本語 👩‍💻""#, Text, "日本語 👩‍💻"),
        // Half of a pair is no character: the text as it was written.
        (r#""x\ud800""#, Text, r"x\ud800"),
        (r#"{"b":1,"a":[true,null,"x/y",{}]}"#, Json, r#"{"a":[true,null,"x/y",{}],"b":1}"#),
        (r#"[ 1 , 2.50, "\u0001" ]"#, Json, r#"[1,2.50,"\u0001"]"#),
        ("[]", Json, "[]"),
    ] {
        assert_eq!(cell(raw), (kind, text.to_owned()), "{raw}");
    }
}

/// `serde_json` reads a number roughly unless told otherwise, and another crate
/// of the program may have it keep numbers as texts: neither changes a cell.
#[test]
fn a_number_is_read_to_its_last_digit() {
    let mut chance = Chance(1);
    for _ in 0..20_000 {
        let whole = chance.below(1_000_000);
        let digits = 1 + chance.below(20);
        let fraction: String =
            (0..digits).map(|_| char::from(b'0' + chance.below(10) as u8)).collect();
        let raw = format!("{whole}.{fraction}");
        let (_, text) = cell(&raw);
        assert_eq!(text.parse::<f64>(), raw.parse::<f64>(), "{raw}");
    }
}

#[test]
fn a_row_belongs_where_its_metadata_says_then_where_it_was_asked_for() {
    let columns = definitions(&["Namespace", "Name"]);
    let rows =
        [json!(["a", "x"]), json!(["b", "x"]), json!(["", "y"]), json!(["c", ""]), json!(["d"])];
    let read_in = |namespace| ids(&read(&Kind::pods(), namespace, &table(columns.clone(), &rows)));
    assert_eq!(
        read_in(None),
        ["a/x", "b/x", "y"],
        "one name in two namespaces is two rows; a row with no name is none"
    );
    // A custom resource may have a column of that name which is not its own.
    assert_eq!(read_in(Some("shop")), ["shop/x", "shop/x", "shop/y"]);

    let mut answer = table(columns, &[json!(["a", "x"])]);
    answer["rows"][0]["object"] =
        json!({"kind": "PartialObjectMetadata", "metadata": {"name": "x", "namespace": "real"}});
    assert_eq!(ids(&read(&Kind::pods(), Some("shop"), &answer)), ["real/x"]);
    let nodes = Kind::new("", "v1", "nodes", false);
    assert_eq!(
        ids(&read(&nodes, Some("shop"), &answer)),
        ["x"],
        "a kind that lives in no namespace"
    );
}

#[test]
fn of_an_object_little_is_kept() {
    let mut answer = table(definitions(&["Name"]), &[json!(["api"])]);
    answer["rows"][0]["object"] = json!({
        "metadata": {
            "name": "api", "namespace": "shop", "uid": "u-1", "creationTimestamp": "2026-11-03T10:00:00Z",
            "labels": {"app.kubernetes.io/part-of": "shop", "app.kubernetes.io/name": "api", "team": "blue", "app.kubernetes.io/odd": 5},
            "annotations": {"kubectl.kubernetes.io/last-applied-configuration": "{\"data\":{\"k\":\"hunter22\"}}", "note": "hunter22"},
            "managedFields": [{"manager": "hunter22", "fieldsV1": {"f:metadata": {}}}]
        },
        "spec": {"password": "hunter22"},
        "status": {"conditions": [
            {"type": "Progressing", "status": "False", "reason": "ProgressDeadlineExceeded", "message": "hunter22"},
            {"type": "Available", "status": "True"}, {"type": "NoStatus"}, 7
        ]}
    });
    let table = read(&deployments(), None, &answer);
    let row = &table.rows[0];
    assert_eq!(row.created(), Some(1_793_700_000_000));
    assert_eq!(
        row.labels().collect::<Vec<_>>(),
        [("app.kubernetes.io/name", "api"), ("app.kubernetes.io/part-of", "shop")]
    );
    assert_eq!((row.label("app.kubernetes.io/name"), row.label("team")), (Some("api"), None));
    let conditions: Vec<_> = row.conditions().map(|c| (c.kind, c.status, c.reason)).collect();
    assert_eq!(
        conditions,
        [("Progressing", "False", Some("ProgressDeadlineExceeded")), ("Available", "True", None)]
    );
    assert!(!row.argo_marked());
    // What there is of a row is its bytes: 16, a u32 for each piece, the texts.
    let texts = "api shop app.kubernetes.io/name api app.kubernetes.io/part-of shop Progressing False ProgressDeadlineExceeded Available True";
    let pieces = 1 + 1 + 4 + 6;
    assert_eq!(row.size(), 16 + 4 * pieces + texts.replace(' ', "").len());
}

#[test]
fn argo_cds_mark_is_seen_and_not_kept() {
    let marked = |metadata: Value| {
        let mut answer = table(definitions(&["Name"]), &[json!(["api"])]);
        answer["rows"][0]["object"] = json!({"metadata": metadata});
        read(&deployments(), Some("shop"), &answer).rows[0].clone()
    };
    let tracked = marked(
        json!({"annotations": {"argocd.argoproj.io/tracking-id": "shop:apps/Deployment:shop/api"}}),
    );
    assert!(tracked.argo_marked());
    assert_eq!(tracked.size(), marked(json!({})).size());
    assert!(marked(json!({"labels": {"argocd.argoproj.io/instance": "shop"}})).argo_marked());
    assert!(
        !marked(json!({"labels": {"app.kubernetes.io/instance": "shop"}})).argo_marked(),
        "Helm's is another's"
    );
}

/// The team an object is of, and how many annotations it has.
fn team(metadata: &RawValue) -> Vec<Option<String>> {
    let metadata: Value = serde_json::from_str(metadata.get()).unwrap();
    let notes = metadata["annotations"].as_object().map(|notes| notes.len().to_string());
    vec![metadata["labels"]["team"].as_str().map(Into::into), notes]
}

#[test]
fn a_row_keeps_what_another_makes_of_its_metadata() {
    let said = |reader: &Reader, metadata: Value| {
        let mut answer = table(definitions(&["Name", "Ready"]), &[json!(["api", "1/1"])]);
        answer["rows"][0]["object"] = json!({"metadata": metadata, "status": {"conditions": [
            {"type": "Available", "status": "True"},
        ]}});
        let bytes = answer.to_string();
        reader.read(bytes.as_bytes(), None).unwrap().rows.remove(0)
    };
    let of = |team: &str| {
        json!({
            "namespace": "shop", "labels": {"team": team, "app.kubernetes.io/name": "api"},
            "annotations": {"note": "hunter22"}, "creationTimestamp": "2026-11-03T10:00:00Z",
        })
    };
    let reader = Reader::new(&deployments(), None).keeping(Some(team));
    let blue = said(&reader, of("blue"));
    assert_eq!(blue.kept().collect::<Vec<_>>(), [Some("blue"), Some("1")]);
    // All else is there as it was.
    let plain = said(&Reader::new(&deployments(), None), of("blue"));
    assert_eq!(plain.kept().len(), 0);
    assert_eq!((blue.id(), blue.created()), (plain.id(), plain.created()));
    assert!(blue.labels().eq(plain.labels()) && blue.conditions().eq(plain.conditions()));
    assert_eq!((blue.cell(1), blue.cells()), (plain.cell(1), 2));
    // What changed there changed the row, and none of its cells.
    let red = said(&reader, of("red"));
    assert!(blue != red);
    let changed = red.changed_from(&blue);
    assert!(!changed.is_nothing() && !changed.has(0) && !changed.has(1));
    assert_eq!(said(&reader, json!({})).kept().collect::<Vec<_>>(), [None, None]);
    // `kubectl`'s copy of a Secret is among its annotations.
    let secrets = Kind::new("", "v1", "secrets", true);
    let secret = said(&Reader::new(&secrets, None).keeping(Some(team)), of("blue"));
    assert_eq!(secret.kept().len(), 0);
}

#[test]
fn what_is_kept_for_another_has_an_end() {
    let keep = |_: &RawValue| vec![Some("ż".repeat(100_000)); 1_000];
    let mut answer = table(definitions(&["Name"]), &[json!(["api"])]);
    answer["rows"][0]["object"] = json!({"metadata": {}});
    let reader = Reader::new(&deployments(), Some("shop")).keeping(Some(keep));
    let row = &reader.read(answer.to_string().as_bytes(), None).unwrap().rows[0];
    assert_eq!(row.kept().len(), 32);
    assert!(row.kept().all(|text| text == Some(&"ż".repeat(2_048))));
}

#[test]
fn a_server_without_tables_gives_names_and_times() {
    let widgets = Kind::new("example.com", "v1", "widgets", true);
    let answer = json!({"kind": "WidgetList", "metadata": {"resourceVersion": "9", "continue": ""}, "items": [
        {"metadata": {"name": "w", "namespace": "ns", "creationTimestamp": "2026-11-01T00:00:00Z"}, "data": {"k": "hunter22"}},
        {"metadata": {"namespace": "ns"}}, 5,
    ]});
    let list = read(&widgets, Some("ns"), &answer);
    let names = |table: &Table| table.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&list), ["Namespace", "Name", "Created At"]);
    assert_eq!(ids(&list), ["ns/w"]);
    assert_eq!(list.rows[0].cell(2).text, "2026-11-01T00:00:00Z");
    assert_eq!((list.version.as_deref(), list.next), (Some("9"), None), "an empty place is none");
    assert!(!format!("{:?}", list.rows).contains("hunter22"));

    let one = read(&widgets, None, &json!({"kind": "Widget", "metadata": {"name": "w"}}));
    assert_eq!(
        (names(&one), ids(&one)),
        (vec!["Name".into(), "Created At".into()], vec!["w".to_owned()])
    );
}

#[test]
fn what_is_no_list_is_refused_without_its_words() {
    let reader = Reader::new(&Kind::new("", "v1", "secrets", true), Some("shop"));
    for answer in [
        r#"password=hunter22"#,
        r#"{"kind":"Secret","data":{"k":"hunter22"}}"#,
        r#"{"data":"hunter22""#,
        r#"["hunter22"]"#,
        "",
        "{}",
        "{} hunter22",
    ] {
        let refused = reader.read(answer.as_bytes(), None).expect_err(answer);
        assert!(!format!("{refused} {refused:?}").contains("hunter22"), "{refused}");
    }
    assert!(reader.read(b"{\"kind\":\"Table\xff\"}", None).is_err());
}

#[test]
fn an_odd_part_is_left_out_and_the_rest_stays() {
    let table = read(
        &Kind::pods(),
        Some("shop"),
        &json!({
            "kind": "Table", "metadata": {"resourceVersion": 5, "continue": ["x"], "remainingItemCount": "many"},
            "columnDefinitions": [{"name": "Name", "priority": "x"}, "odd", {"name": 7}, {"name": "Status"}],
            "rows": [5, {"cells": "x"}, {}, {"cells": ["a", 1, 2, "Running"], "object": [1], "conditions": 5}, {"cells": [["n"]], "object": {
                "metadata": {"namespace": 5, "labels": [1], "annotations": 1.5, "creationTimestamp": true}, "status": "x"}}],
        }),
    );
    assert_eq!((table.version, table.next, table.remaining), (None, None, None));
    assert_eq!(
        table.columns.iter().map(|c| &*c.name).collect::<Vec<_>>(),
        ["Name", "", "", "Status"],
        "each keeps its place"
    );
    let ids: Vec<_> = table.rows.iter().map(|row| row.id().to_string()).collect();
    assert_eq!(ids, ["shop/a", r#"shop/["n"]"#]);
}

/// Keys come in any order, and may come twice.
#[test]
fn rows_wait_for_their_columns() {
    let reader = Reader::new(&git_repositories(), Some("flux-system"));
    let columns = r#""columnDefinitions":[{"name":"URL"},{"name":"Name"}]"#;
    let rows = r#""rows":[{"object":{"metadata":{"namespace":"n"}},"cells":["https://u:ghp_fake@h.example/x","a"]}]"#;
    for answer in [
        format!(r#"{{"kind":"Table",{columns},{rows}}}"#),
        format!(r#"{{{rows},{columns},"kind":"Table"}}"#),
        format!(r#"{{{rows},{rows},"kind":"List",{columns},"kind":"Table"}}"#),
        format!(r#"{{{columns},"kind":"Table",{rows},{rows}}}"#),
    ] {
        let table = reader.read(answer.as_bytes(), None).expect("a list");
        assert_eq!(ids(&table), ["n/a"], "{answer}");
        assert_eq!(table.rows[0].cell(0).text, "https://h.example/x");
    }
    // A later page, and a later event, come without them.
    let kept = reader
        .read(format!(r#"{{"kind":"Table",{columns}}}"#).as_bytes(), None)
        .expect("columns")
        .columns;
    for answer in [
        format!(r#"{{"kind":"Table",{rows}}}"#),
        format!(r#"{{"kind":"Table","columnDefinitions":null,{rows}}}"#),
    ] {
        assert_eq!(ids(&reader.read(answer.as_bytes(), Some(&kept)).expect("a list")), ["n/a"]);
    }
}

#[test]
fn a_flux_sources_address_loses_its_credentials() {
    let columns = definitions(&["Name", "URL", "Age", "Ready", "Status"]);
    let failed = "unable to clone 'https://user:ghp_fake@git.acme.example/acme/shop.git': authentication required";
    let rows = [
        json!([
            "acme-fleet",
            "https://user:ghp_fake@git.acme.example/acme/shop.git",
            "5m",
            "False",
            failed
        ]),
        json!([
            "acme-token",
            "https://ghp_fake@git.acme.example/acme/api.git",
            "1h",
            "True",
            "stored artifact for revision 'main@sha1:c1'"
        ]),
        json!(["acme-ssh", " ssh://git:ghp_fake@git.acme.example/acme/infra.git", "1h", {"at": "oci://x:ghp_fake@h.example/y", "oci://x:ghp_fake@h/": 1}]),
        // Cut where the longest cell ends, before the address does.
        json!([
            "acme-long",
            "x",
            "1h",
            "True",
            format!("{}https://user:ghp_fake@h.example/", "x".repeat(64 * 1024 - 20))
        ]),
    ];
    let answer = table(columns, &rows);
    let table = read(&git_repositories(), Some("flux-system"), &answer);
    let address: Vec<_> = table.rows.iter().map(|row| row.cell(1).text).collect();
    assert_eq!(
        address[..2],
        ["https://git.acme.example/acme/shop.git", "https://git.acme.example/acme/api.git"]
    );
    assert_eq!(
        table.rows[0].cell(4).text,
        "unable to clone 'https://git.acme.example/acme/shop.git': authentication required"
    );
    assert_eq!(
        (table.rows[1].cell(2).text, table.rows[1].cell(4).text),
        ("1h", "stored artifact for revision 'main@sha1:c1'")
    );
    assert_eq!(table.rows[2].cell(3).text, r#"{"at":"oci://h.example/y","oci://h/":1}"#);
    for row in &table.rows {
        assert!(!format!("{row:?}").contains("ghp_"), "{row:?}");
        assert!((0..row.cells()).all(|at| row.cell(at).text.len() <= 64 * 1024));
    }
    // Another kind's cells are the server's.
    let other = read(&Kind::new("example.acme.io", "v1", "gitrepositories", true), None, &answer);
    assert!(other.rows[0].cell(1).text.contains("user:ghp_fake@"));
}

/// What failed is quoted in a condition, and a printer column shows that.
#[test]
fn a_cell_ends_where_a_manifest_begins() {
    let secret = json!({ "apiVersion": "v1", "kind": "Secret", "data": { "pin": "hunter22" } });
    let of = json!({ "apiVersion": "apps/v1", "kind": "Deployment", "name": "web" });
    let named = r#"{"data":{"pin":1}}"#;
    let quoted = "it failed:\napiVersion: v1\nkind: Secret\nstringData:\n  pin: hunter22";
    // It would be cut between the field and what is under it.
    let long = format!("{}\ndata:\n  pin: hunter22", "x".repeat(64 * 1024 - 20));
    let rows =
        [json!([named, quoted, secret, of]), json!(["kind:x", long, "data: 3 keys", [quoted]])];
    let answer = table(definitions(&["Name", "Status", "Template", "For"]), &rows);
    for kind in [Kind::new("example.acme.io", "v1", "shops", true), git_repositories()] {
        let table = read(&kind, Some("shop"), &answer);
        let cells = |row: usize| [0, 1, 2, 3].map(|at| table.rows[row].cell(at).text);
        assert_eq!(
            cells(0),
            [named, "it failed: … manifest omitted", "… manifest omitted", &of.to_string()],
            "a name is what it is asked for by"
        );
        let [name, status, keys, list] = cells(1);
        assert_eq!((name, keys), ("kind:x", "data: 3 keys"));
        assert_eq!(list, "[\"it failed: … manifest omitted");
        assert!(status.len() <= 64 * 1024 && status.contains("x … manifest"));
        assert!(!format!("{table:?}").contains("hunter22"));
    }
}

/// All that is known of it, so that nobody has to guess: each address in the
/// `URL` column, and in a sentence in another.
#[test]
fn what_an_address_loses_and_what_it_does_not() {
    let shown = |address: &str| {
        let said = format!("unable to clone \"{address}\": ask jane@acme.example");
        let rows = [json!(["shop", address, said])];
        let answer = table(definitions(&["Name", "URL", "Status"]), &rows);
        let table = read(&git_repositories(), Some("flux-system"), &answer);
        let said = table.rows[0].cell(2).text;
        let said = said.strip_prefix("unable to clone \"").expect("the words before it stay");
        let said = said.strip_suffix("\": ask jane@acme.example").expect("the words after it stay");
        [table.rows[0].cell(1).text.to_owned(), said.to_owned()]
    };
    // Gone from both.
    for (address, without) in [
        ("https://jane:hunter22@h.example/shop", "https://h.example/shop"),
        ("https://ghp_fake@h.example/shop", "https://h.example/shop"),
        ("https://jane:hunter@22@h.example/shop", "https://h.example/shop"),
        // Something stands before it.
        (" https://jane:hunter22@h.example/shop", " https://h.example/shop"),
        ("\u{feff}https://jane:hunter22@h.example/shop", "\u{feff}https://h.example/shop"),
        ("\t\nhttps://jane:hunter22@h.example/shop", "\t\nhttps://h.example/shop"),
        ("the shop's https://jane:hunter22@h.example/shop", "the shop's https://h.example/shop"),
        ("url=https://jane:hunter22@h.example/shop", "url=https://h.example/shop"),
        // A space in it.
        ("https://jane:hunter 22@h.example/shop", "https://h.example/shop"),
        ("\u{feff} https://jane:hunter 22@h.example/shop", "\u{feff} https://h.example/shop"),
    ] {
        assert_eq!(shown(address), [without, without], "{address:?}");
    }
    // Gone from the address alone: in a sentence nothing tells them from a host
    // and the words after it.
    for (address, said) in [
        ("https://ghp fake@h.example/shop", "https://ghp fake@h.example/shop"),
        ("https://jane:22 hunter@h.example/shop", "https://jane:22 hunter@h.example/shop"),
        ("https://jane:hunter@2 2@h.example/shop", "https://2 2@h.example/shop"),
    ] {
        assert_eq!(shown(address), ["https://h.example/shop", said]);
    }
    // Still there in both: a host ends at a `/`, `?` or `#`, a token may be
    // anywhere after it, and without `://` it is no address.
    for address in [
        "https://jane:hunter/22@h.example/shop",
        "https://jane:hunter?22@h.example/shop",
        "https://jane:hunter#22@h.example/shop",
        "https://h.example/shop?token=hunter22",
        "https:/jane:hunter22@h.example/shop",
        "jane:hunter22@h.example:shop",
    ] {
        assert_eq!(shown(address), [address, address]);
    }
}

#[test]
fn no_answer_takes_more_than_it_should() {
    let many: Vec<String> = (0..5_000).map(|at| format!("c{at}")).collect();
    let names: Vec<&str> = many.iter().map(|name| &**name).collect();
    let labels: serde_json::Map<String, Value> = many
        .iter()
        .map(|name| (format!("app.kubernetes.io/{name}"), json!("x".repeat(5_000))))
        .collect();
    let conditions: Value =
        many.iter().map(|name| json!({"type": name, "status": "True"})).collect();
    let mut answer = table(definitions(&names), &[json!(many)]);
    answer["rows"][0]["object"] =
        json!({"metadata": {"labels": labels}, "status": {"conditions": conditions}});
    let table = read(&deployments(), Some("shop"), &answer);
    let row = &table.rows[0];
    assert_eq!(
        (table.columns.len(), row.cells(), row.labels().count(), row.conditions().count()),
        (1_000, 1_000, 100, 100)
    );
    assert!(row.labels().all(|(_, value)| value.len() == 1_024));

    let deep =
        |open: &str, close: &str| format!("{}{}", open.repeat(100_000), close.repeat(100_000));
    let long = format!(r#""{}""#, "ç".repeat(50_000));
    assert_eq!(cell(&long).1.len(), 64 * 1024);
    assert_eq!(cell(&deep("[", "]")), (CellKind::Json, "…".into()));
    assert_eq!(cell(&format!("[{}]", vec!["1"; 200_000].join(","))).1, "…");
    // Deep where nothing is asked for: passed over, without a stack.
    let answer = format!(
        r#"{{"kind":"Table","extra":{},"rows":[{{"cells":["a"],"object":{{"spec":{}}}}}]}}"#,
        deep("[", "]"),
        deep(r#"{"a":"#, "}").replace(":}", ":1}")
    );
    assert_eq!(
        ids(&Reader::new(&Kind::pods(), None).read(answer.as_bytes(), None).expect("a list")),
        ["a"]
    );
}

/// Cut anywhere, with any bytes changed, an answer is read or refused; and what
/// is read can be asked for all it has.
#[test]
fn hostile_bytes_are_read_or_refused() {
    let good = json!({
        "kind": "Table", "metadata": {"resourceVersion": "9", "continue": "c"}, "columnDefinitions": definitions(&["Name", "URL", "Status"]),
        "rows": [
            {"cells": ["pod-a", "https://u:ghp_fake@h.example/x", {"a": [1, 2.5e3, null]}], "object": {"metadata": {"namespace": "shop",
                "creationTimestamp": "2026-11-03T10:00:00Z", "labels": {"app.kubernetes.io/name": "é"}, "annotations": {"a": "b"}},
                "status": {"conditions": [{"type": "Ready", "status": "True", "reason": "R"}]}}},
            {"cells": ["b\u{e7}", null, true]},
        ],
    });
    let good = good.to_string().into_bytes();
    let keep = |metadata: &RawValue| vec![None, Some(metadata.get().to_owned())];
    let reader = Reader::new(&git_repositories(), Some("shop")).keeping(Some(keep));
    let mut chance = Chance(7);
    let mut read = 0;
    for round in 0..100_000 {
        let mut bytes = good.clone();
        for _ in 0..chance.below(4) {
            let at = chance.below(bytes.len());
            bytes[at] = if chance.below(2) == 0 {
                *chance.one(b"{}[]\",:\\0e-.x \xff")
            } else {
                chance.next() as u8
            };
        }
        if round % 5 == 0 {
            bytes.truncate(chance.below(good.len()));
        }
        let Ok(table) = reader.read(&bytes, None) else { continue };
        read += 1;
        for row in &table.rows {
            assert!(!row.name().is_empty());
            let _ = (
                row.id().to_string(),
                row.created(),
                row.labels().count(),
                row.conditions().count(),
                row.argo_marked(),
                row.kept().count(),
            );
            assert!((0..=row.cells()).all(|at| row.cell(at).text.len() < 200));
        }
    }
    assert!(read > 10_000, "{read}");
}

#[test]
fn a_refusal_is_the_servers_status() {
    let body = json!({"kind": "Status", "message": "pods is forbidden: User \"u\" cannot list", "reason": "Forbidden", "code": 403}).to_string();
    let forbidden = Status::of_answer(403, None, body.as_bytes());
    assert!(forbidden.is_forbidden() && !forbidden.is_gone() && !forbidden.is_passing());
    assert_eq!(
        (forbidden.reason.as_deref(), &*forbidden.message),
        (Some("Forbidden"), "pods is forbidden: User \"u\" cannot list")
    );

    let throttled = Status::of_answer(429, Some(" 3 "), b"slow down, https://u:p@h.example/");
    assert_eq!(
        (throttled.retry_after, &*throttled.message, &throttled.reason),
        (Some(3), "slow down, https://h.example/", &None)
    );
    assert!(throttled.is_passing());
    assert_eq!(Status::of_answer(502, Some("soon"), b"").to_string(), "HTTP 502");
    assert_eq!(Status::of_answer(500, None, b"\"x\"").to_string(), "\"x\"");
    let absent = Status::of_answer(404, None, br#"{"reason":"NotFound","code":1}"#);
    assert_eq!(
        (absent.code, absent.reason.as_deref(), &*absent.message),
        (404, Some("NotFound"), "NotFound")
    );

    let budget = json!({"message": "Cannot evict pod.", "details": {"causes": [
        {"reason": "DisruptionBudget", "message": "The budget web needs 2 healthy pods"}, {"message": "Cannot evict"}, {"field": "x"}, 4]}});
    let refused = Status::of_answer(429, None, budget.to_string().as_bytes());
    assert_eq!(refused.message, "Cannot evict pod. The budget web needs 2 healthy pods");
    assert_eq!(refused.causes.len(), 4);
}

#[test]
fn a_column_is_text_unless_it_says_otherwise() {
    assert_eq!(Column::new("Name").kind, "string");
    let table = read(
        &Kind::pods(),
        None,
        &json!({"kind": "Table", "columnDefinitions": [{"name": "A"}, {"name": "B", "type": "integer", "priority": 2}]}),
    );
    assert_eq!(table.columns[0], Column::new("A"));
    assert_eq!((&*table.columns[1].kind, table.columns[1].priority), ("integer", 2));
}
