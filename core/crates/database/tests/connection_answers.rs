//! `overterm_database::connection` and `store` against what Swift's
//! `DatabaseConnection` and `DatabaseStore` answered (`Tests/Answers/database`,
//! `DatabaseConnectionAnswerTests`): each entry read and written again, and the
//! whole file — with no secret in it.

use std::fs;
use std::sync::Arc;

use overterm_answers::text;
use overterm_database::connection::{Connection, Kind};
use overterm_database::store::{SecretKind, Store};
use overterm_platform::secrets::{MemorySecrets, Secret, SecretStore};
use serde_json::{Value, json};

const APP: &str = "io.github.overcraft-hq.overterm";

#[test]
fn an_entry_read_and_written_again() {
    let answers = overterm_answers::load("database", "connection-entry");
    answers.check(|input| {
        let entry: Value = serde_json::from_str(text(input, "entry")).expect("JSON");
        match Connection::read(&entry) {
            Ok(connection) => json!(Store::entry_text(&connection)),
            Err(_) => Value::Null,
        }
    });
}

#[test]
fn the_file_written_again() {
    let folder = tempfile::tempdir().expect("a folder");
    let answers = overterm_answers::load("database", "connections-file");
    let count = std::cell::Cell::new(0);
    answers.check(|input| {
        count.set(count.get() + 1);
        let file = folder.path().join(format!("connections-{}.json", count.get()));
        fs::write(&file, text(input, "file")).expect("written");
        let secrets = Arc::new(MemorySecrets::new());
        let mut store = Store::open(&file, secrets.clone(), APP);
        let names: Vec<&str> = store.connections().iter().map(|it| it.name.as_str()).collect();
        let mut answer = json!({
            "names": names,
            "unread": store.unread_count(),
            "note": if store.note().is_some_and(|it| it.contains("couldn't be read:")) { json!("set aside") } else { Value::Null },
            "written": Value::Null,
        });
        if let Some(first) = store.connections().first().cloned() {
            let password = Secret::from("made-up-pw".to_owned());
            store.save(first.clone(), &[(SecretKind::Password, Some(&password))]).expect("saved");
            let written = fs::read_to_string(&file).expect("read");
            assert!(!written.contains("made-up-pw"), "a secret in the file");
            let name = overterm_platform::secrets::SecretName::new(format!("{APP}.database"), format!("{}|password", first.id));
            assert_eq!(secrets.read(&name).expect("read").expect("saved").expose_text(), Some("made-up-pw"));
            answer["written"] = json!(written);
        }
        answer
    });
}

#[test]
fn no_secret_is_ever_in_the_file() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("Database").join("connections.json");
    let secrets = Arc::new(MemorySecrets::new());
    let mut store = Store::open(&file, secrets.clone(), APP);
    let mut connection =
        Connection::new("0F8B1E3A-6C2D-4B5E-9A7F-1D2C3B4A5E6F", "Shop", Kind::Kafka);
    connection.user = "app".into();
    connection.ssh_enabled = true;
    connection.ssh_host = "bastion".into();
    let given = [
        (SecretKind::Password, "made-up-pw-1"),
        (SecretKind::ServiceAccount, "made-up-key-2"),
        (SecretKind::Ssh, "made-up-ssh-3"),
        (SecretKind::Registry, "made-up-registry-4"),
        (SecretKind::ClientKey, "made-up-client-5"),
        (SecretKind::ClientPassphrase, "made-up-phrase-6"),
    ];
    let kept: Vec<(SecretKind, Secret)> =
        given.iter().map(|(kind, text)| (*kind, Secret::from((*text).to_owned()))).collect();
    let pairs: Vec<(SecretKind, Option<&Secret>)> =
        kept.iter().map(|(kind, secret)| (*kind, Some(secret))).collect();
    store.save(connection.clone(), &pairs).expect("saved");
    let written = fs::read_to_string(&file).expect("read");
    for (kind, text) in given {
        assert!(!written.contains(text), "{} in the file", kind.raw());
        assert_eq!(
            store.secret(kind, &connection.id).expect("read").expect("kept").expose_text(),
            Some(text)
        );
    }
    // Opened again: the list from the file, the secrets from the store.
    let again = Store::open(&file, secrets.clone(), APP);
    assert_eq!(again.connections(), store.connections());
    assert!(again.secret(SecretKind::Password, &connection.id).expect("read").is_some());
    // Deleted: the secrets go with it.
    let mut again = again;
    again.delete(&connection.id).expect("deleted");
    assert!(secrets.names().is_empty(), "every secret removed");
    assert!(again.connections().is_empty());
}

#[test]
fn a_file_nothing_of_which_can_be_read_is_set_aside() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("connections.json");
    fs::write(&file, "not json").expect("written");
    let mut store = Store::open(&file, Arc::new(MemorySecrets::new()), APP);
    assert!(store.note().is_some_and(|it| it.contains("is kept as connections.unreadable-")));
    let aside: Vec<_> =
        fs::read_dir(folder.path()).expect("listed").flatten().map(|it| it.file_name()).collect();
    assert_eq!(aside.len(), 1);
    assert_eq!(fs::read_to_string(folder.path().join(&aside[0])).expect("read"), "not json");
    store
        .save(Connection::new("5A6B7C8D-1E2F-4A3B-8C9D-0E1F2A3B4C5D", "New", Kind::Sqlite), &[])
        .expect("a new one begun");
}

#[test]
fn garbled_files_are_read_or_set_aside() {
    overterm_answers::load("database", "connections-file").survives("file", 64, |text| {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("connections.json");
        fs::write(&file, text).expect("written");
        Store::open(&file, Arc::new(MemorySecrets::new()), APP).connections().len()
    });
}
