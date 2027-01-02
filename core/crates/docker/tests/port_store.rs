//! The stacks on ports of their own, kept in Overterm's folder: the index and
//! one override a checkout, which files a compose command is given, and
//! what is forgotten — never a file of the checkout's. After Swift's
//! `ComposePortStoreTests`. Unix only: the commands quote a Windows path.
#![cfg(unix)]

use std::collections::BTreeMap;

use overterm_docker::compose::ComposeProject;
use overterm_docker::port_store::{self, KeptMove, Override, PortStore};

fn kept(folder: &str, project: &str) -> Override {
    Override {
        folder: folder.into(),
        project: project.into(),
        file_name: "shop".into(),
        base_files: vec![format!("{folder}/compose.yaml")],
        moves: vec![KeptMove {
            service: "web".into(),
            target: 80,
            proto: "tcp".into(),
            from: 8080,
            to: 18080,
        }],
        made: "2026-12-28T10:00:00Z".into(),
        stamp: None,
    }
}

fn project(name: &str, folder: &str, files: &[String]) -> ComposeProject {
    ComposeProject {
        name: name.into(),
        working_dir: Some(folder.into()),
        config_files: files.to_vec(),
        services: Vec::new(),
        planned: false,
    }
}

#[test]
fn an_override_is_kept_found_and_forgotten() {
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().join("Compose/Ports");
    let mut store = PortStore::open(&folder);
    assert!(store.overrides.is_empty());
    assert!(!folder.exists(), "nothing written by reading");
    let shop = kept("/w/shop-2", "shop-2");
    store.save(shop.clone(), "name: shop-2\n").unwrap();
    let file = store.file_of(&shop);
    assert!(file.file_name().unwrap().to_string_lossy().starts_with("shop-2-"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "name: shop-2\n");
    assert_eq!(shop.summary(), "web 8080 → 18080");

    // Read again: the same.
    let mut store = PortStore::open(&folder);
    assert_eq!(store.overrides.get("/w/shop-2"), Some(&shop));
    let running = project("shop-2", "/w/shop-2", &["/w/shop-2/compose.yaml".into()]);
    assert_eq!(store.override_of(&running, None), Some(&shop));
    let files = store.files_for(&running, Some(&shop), &[]);
    assert_eq!(files, ["/w/shop-2/compose.yaml".to_owned(), file.to_string_lossy().into_owned()]);
    let line = store.command(&running, Some(&shop), &[], "pull", &[], &[], None);
    assert_eq!(
        line,
        format!("docker compose -p shop-2 -f /w/shop-2/compose.yaml -f {} pull", file.display())
    );
    // By its file, under another name; a forgotten one's path left out.
    let ours = file.to_string_lossy().into_owned();
    let renamed = project("other", "/elsewhere", &["/w/shop-2/compose.yaml".into(), ours.clone()]);
    assert!(store.is_ours(&ours));
    assert_eq!(store.override_of(&renamed, None), Some(&shop));
    assert_eq!(store.reserved_ports("/w/other"), [18080].into_iter().collect());
    assert!(store.reserved_ports("/w/shop-2").is_empty());
    assert_eq!(
        store.reserved_names("/w/other"),
        BTreeMap::from([("shop-2".into(), "/w/shop-2".into())])
    );

    store.forget("/w/shop-2");
    assert!(store.overrides.is_empty() && !file.exists());
    let none = store.files_for(&renamed, None, &[]);
    assert_eq!(none, ["/w/shop-2/compose.yaml"], "a forgotten override's path left out");
}

#[test]
fn a_gone_checkouts_override_is_pruned_and_a_stale_one_seen() {
    let place = tempfile::tempdir().unwrap();
    let checkout = place.path().join("shop").canonicalize().unwrap_or_else(|_| {
        std::fs::create_dir_all(place.path().join("shop")).unwrap();
        place.path().join("shop").canonicalize().unwrap()
    });
    let compose = checkout.join("compose.yaml");
    std::fs::write(&compose, "services: {}\n").unwrap();
    let folder = checkout.to_string_lossy().into_owned();
    let base = vec![compose.to_string_lossy().into_owned()];
    let mut here = kept(&folder, "shop-2");
    here.base_files = base.clone();
    here.stamp = Some(port_store::stamp(&base, &folder));
    assert!(!PortStore::is_stale(&here, &base));
    std::fs::write(&compose, "services:\n  web: {}\n").unwrap();
    assert!(PortStore::is_stale(&here, &base), "a file edited");
    assert!(PortStore::is_stale(&here, &[]), "another list");

    let mut store = PortStore::open(&place.path().join("Ports"));
    store.save(here.clone(), "a").unwrap();
    store.save(kept("/nowhere/at/all", "gone"), "b").unwrap();
    let gone = store.gone();
    assert_eq!(gone.iter().map(|it| it.project.as_str()).collect::<Vec<_>>(), ["gone"]);
    let file = store.file_of(&gone[0]);
    // Made anew since it was looked at: it stays.
    store.save(kept("/nowhere/at/all", "anew"), "c").unwrap();
    store.prune(&gone);
    assert_eq!(store.overrides.len(), 2);
    store.save(kept("/nowhere/at/all", "gone"), "b").unwrap();
    assert!(file.is_file());
    store.prune(&gone);
    assert!(!file.exists());
    assert_eq!(store.overrides.keys().collect::<Vec<_>>(), [&folder]);
    assert_eq!(PortStore::open(&place.path().join("Ports")).overrides.len(), 1);

    // An index that can't be read is set aside, not taken for none.
    std::fs::write(place.path().join("Ports/index.json"), "{nope").unwrap();
    assert!(PortStore::open(&place.path().join("Ports")).overrides.is_empty());
    let set_aside = std::fs::read_dir(place.path().join("Ports"))
        .unwrap()
        .any(|it| it.unwrap().file_name().to_string_lossy().contains("unreadable"));
    assert!(set_aside);
}

#[test]
fn a_checkouts_files_are_found_as_compose_finds_them() {
    let place = tempfile::tempdir().unwrap();
    let top = place.path().canonicalize().unwrap();
    assert!(port_store::compose_files(&top, &BTreeMap::new()).is_empty());
    std::fs::write(top.join("docker-compose.yml"), "").unwrap();
    std::fs::write(top.join("compose.override.yaml"), "").unwrap();
    let files = port_store::compose_files(&top, &BTreeMap::new());
    assert_eq!(files, [top.join("docker-compose.yml"), top.join("compose.override.yaml")]);
    let named = BTreeMap::from([
        ("COMPOSE_FILE".to_owned(), "a.yaml;deploy/b.yaml".to_owned()),
        ("COMPOSE_PATH_SEPARATOR".to_owned(), ";".to_owned()),
    ]);
    assert_eq!(
        port_store::compose_files(&top, &named),
        [top.join("a.yaml"), top.join("deploy/b.yaml")]
    );
    assert_eq!(
        port_store::project_folder(&top, &BTreeMap::new()).as_deref(),
        Some(&*top.to_string_lossy())
    );
    assert_eq!(
        port_store::compose_path(&top.join("docker-compose.yml")),
        top.join("docker-compose.yml").to_string_lossy()
    );
}

/// One that is there and can't be opened isn't written over.
#[cfg(unix)]
#[test]
fn an_index_that_cant_be_opened_is_laid_aside() {
    use std::os::unix::fs::PermissionsExt;
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().join("Ports");
    PortStore::open(&folder).save(kept("/a", "first"), "a").unwrap();
    let index = folder.join("index.json");
    let first = std::fs::read(&index).unwrap();
    std::fs::set_permissions(&index, PermissionsExt::from_mode(0o000)).unwrap();
    if std::fs::read(&index).is_ok() {
        return; // root reads everything
    }
    let mut store = PortStore::open(&folder);
    assert!(store.overrides.is_empty());
    store.save(kept("/b", "second"), "b").unwrap();
    assert_eq!(PortStore::open(&folder).overrides.keys().collect::<Vec<_>>(), ["/b"]);
    let mut files = std::fs::read_dir(&folder).unwrap().map(|it| it.unwrap().path());
    let aside = files.find(|it| it.to_string_lossy().contains("unreadable")).expect("kept");
    std::fs::set_permissions(&aside, PermissionsExt::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read(&aside).unwrap(), first);
}
