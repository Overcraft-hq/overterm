//! What a container is given of a real repository. Only on a Mac is one made.
#![cfg(target_os = "macos")]

mod common;

use std::os::unix::fs::symlink;
use std::path::Path;

use common::place;
use overterm_agent_container::Checkout;
use overterm_agent_container::checkout::{identity, prepare};
use overterm_agent_container::network::Network;

#[test]
fn a_worktrees_folders_are_gits_own_words() {
    let place = place();
    let checkout = place.checkout();
    let shared = place.repository.join(".git");
    assert_eq!(Path::new(&checkout.worktree), place.worktree);
    assert_eq!(Path::new(&checkout.shared), shared);
    assert_eq!(Path::new(&checkout.own), shared.join("worktrees/shop-x"));
    assert_eq!(Path::new(checkout.repository()), place.repository);
    assert_eq!(checkout.writable, ["objects", "refs", "logs"]);
    // From anywhere in it, and by a link to it.
    let link = place.root.join("link");
    symlink(&place.worktree, &link).unwrap();
    assert_eq!(Checkout::read(&place.git, &link).unwrap(), checkout);
    assert!(Checkout::read(&place.git, &place.root).is_err());
    assert_eq!(identity(&place.git, &place.worktree), None);
    place.run(&place.worktree, &["config", "user.name", "Ada"]);
    place.run(&place.worktree, &["config", "user.email", "ada@example.com"]);
    assert_eq!(identity(&place.git, &place.worktree).unwrap().name, "Ada");
}

#[test]
fn what_a_mount_needs_is_made_and_changes_nothing_for_git() {
    let place = place();
    let spec = place.spec(Network::Open);
    assert_eq!(spec.refusal(), None);
    prepare(&spec).unwrap();
    prepare(&spec).unwrap();
    for mount in spec.mounts() {
        assert!(Path::new(&mount.source).exists(), "{}", mount.source);
    }
    assert_eq!(place.run(&place.worktree, &["status", "--porcelain"]), "");
}

#[test]
fn the_repositorys_own_folder_gets_none() {
    let place = place();
    let mut spec = place.spec(Network::Open);
    spec.checkout = Checkout::read(&place.git, &place.repository).unwrap();
    assert!(spec.refusal().is_some());
}

#[test]
fn a_link_on_the_way_is_refused() {
    let place = place();
    let spec = place.spec(Network::Open);
    // Somebody — an agent that ran there before — has laid one in the git folder.
    let (logs, elsewhere) = (place.repository.join(".git/logs"), place.root.join("home"));
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::remove_dir_all(&logs).unwrap();
    symlink(&elsewhere, &logs).unwrap();
    let why = prepare(&spec).unwrap_err().to_string();
    assert!(why.contains("link"), "{why}");

    let place = common::place();
    let spec = place.spec(Network::Open);
    let config = Path::new(&spec.checkout.own).join("config.worktree");
    symlink(place.root.join("nowhere"), &config).unwrap();
    assert!(prepare(&spec).unwrap_err().to_string().contains("no plain file"));
}
