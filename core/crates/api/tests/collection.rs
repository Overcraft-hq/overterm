//! A Bruno collection read from disk, against Swift's `BrunoCollection`
//! (`Tests/Answers/api`, `APICollectionAnswerTests`): each case's files
//! written to a temporary folder of the test's own and read back.

use std::fs;
use std::path::Path;

use overterm_answers::{load, texts};
use overterm_api::collection::{ClientCertificate, Collection, Item, parse_dot_env, sorted};
use serde_json::{Value, json};

fn write(files: &Value, root: &Path) {
    for (path, text) in files.as_object().expect("files") {
        let file = root.join(path);
        fs::create_dir_all(file.parent().expect("a folder")).expect("a folder made");
        fs::write(&file, text.as_str().unwrap_or_default()).expect("a file written");
    }
}

fn relative(path: &Path, root: &Path) -> String {
    let rest = path.strip_prefix(root).expect("inside the root");
    rest.components()
        .map(|it| it.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn item(it: &Item, root: &Path) -> Value {
    json!({
        "path": relative(&it.path, root), "name": it.name, "method": it.method, "seq": it.seq, "hasDocs": it.has_docs,
        "children": it.children.as_ref().map(|children| children.iter().map(|child| item(child, root)).collect::<Vec<_>>()),
    })
}

fn certificate(it: &ClientCertificate) -> Value {
    json!([
        it.domain,
        it.kind,
        it.cert_file_path,
        it.key_file_path,
        it.pfx_file_path,
        it.passphrase,
        it.is_pkcs12()
    ])
}

#[test]
fn collections_read() {
    load("api", "collection").check(|input| {
        let scratch = tempfile::tempdir().expect("a folder");
        let root = scratch.path().join("My Shop");
        write(&input["files"], &root);
        let Some(collection) = Collection::load(&root) else { return Value::Null };
        let queries = ["user", "ZETA", "nothing", "get user.bru", ""];
        let filtered: Vec<Value> =
            queries.iter().map(|query| collection.tree.filtered(query).map_or(Value::Null, |it| item(&it, &root))).collect();
        json!({
            "name": collection.name, "ignore": collection.ignore, "scriptFlow": collection.script_flow,
            "protoFiles": collection.proto_files, "protoImportPaths": collection.proto_import_paths,
            "clientCertificates": collection.client_certificates.iter().map(certificate).collect::<Vec<_>>(),
            "tree": item(&collection.tree, &root),
            "environments": collection.environments.iter().map(|it| json!([it.name, relative(&it.path, &root)])).collect::<Vec<_>>(),
            "requests": collection.requests().iter().map(|it| relative(&it.path, &root)).collect::<Vec<_>>(),
            "folders": collection.requests().iter().map(|request| {
                collection.folders_containing(&request.path).iter().map(|it| relative(it, &root)).collect::<Vec<_>>()
            }).collect::<Vec<_>>(),
            "collectionFile": collection.collection_file().map(|it| it.text()), "dotEnv": collection.dot_env(),
            "filtered": filtered,
        })
    });
}

#[test]
fn collections_found_in_a_checkout() {
    load("api", "collection-find").check(|input| {
        let scratch = tempfile::tempdir().expect("a folder");
        write(&input["files"], scratch.path());
        json!(
            Collection::find(scratch.path(), 6)
                .iter()
                .map(|it| relative(it, scratch.path()))
                .collect::<Vec<_>>()
        )
    });
}

fn named(name: &str, seq: Option<i64>) -> Item {
    Item {
        path: Path::new("/").join(name),
        name: name.into(),
        method: None,
        seq,
        children: None,
        has_docs: false,
    }
}

#[test]
fn the_small_pieces() {
    load("api", "collection-pieces").check(|input| {
        if input.get("sorted").is_some() {
            let items = texts(input, "sorted").iter().map(|it| named(it, None)).collect();
            return json!(sorted(items).iter().map(|it| it.name.clone()).collect::<Vec<_>>());
        }
        if let Some(seqs) = input["sortedBySeq"].as_array() {
            let items = seqs
                .iter()
                .map(|it| named(it[0].as_str().unwrap_or_default(), it[1].as_i64()))
                .collect();
            return json!(sorted(items).iter().map(|it| it.name.clone()).collect::<Vec<_>>());
        }
        if let Some(text) = input["dotEnv"].as_str() {
            return json!(parse_dot_env(text));
        }
        let certificate = ClientCertificate {
            domain: "*.shop.test".into(),
            kind: "cert".into(),
            ..ClientCertificate::default()
        };
        let port = u16::try_from(input["port"].as_u64().unwrap_or_default()).unwrap_or_default();
        json!(certificate.matches(
            input["host"].as_str().unwrap_or_default(),
            port,
            input["domain"].as_str()
        ))
    });
}
