//! The app's book of Scout scans: begun once, progress, an end, a
//! cancellation forgotten; and the scan an agent names found by tag, ID or
//! the latest by its name — a tag that moved means the new image. Swift's
//! `DockerScoutTests`' cases for `DockerScoutScans`.

use jiff::Timestamp;
use overterm_docker::models::ImageSummary;
use overterm_docker::scans::{Scans, State};
use overterm_docker::scout::{Failure, Report};

fn image(id: &str, tags: &[&str]) -> ImageSummary {
    ImageSummary {
        id: id.into(),
        repo_tags: Some(tags.iter().map(|it| (*it).to_owned()).collect()),
        repo_digests: None,
        created: 0,
        size: 1,
        containers: None,
        labels: None,
    }
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

fn id(letter: char) -> String {
    format!("sha256:{}", letter.to_string().repeat(64))
}

#[test]
fn a_scan_begins_once_says_its_progress_and_ends() {
    let mut scans = Scans::default();
    assert!(scans.begin("sha256:aa", "ot/scanned:1", at(1)));
    assert!(!scans.begin("sha256:aa", "ot/scanned:1", at(2)), "not twice");
    assert!(scans.update("sha256:aa", "Indexed 3 packages"));
    assert!(!scans.update("sha256:aa", "Indexed 3 packages"), "the same line again");
    let State::Scanning { progress, since } = &scans.of("sha256:aa").unwrap().state else {
        panic!("scanning")
    };
    assert_eq!((progress.as_deref(), *since), (Some("Indexed 3 packages"), at(1)));
    scans.finish("sha256:aa", "ot/scanned:1", Some(Ok(Report::default())), at(5));
    assert_eq!(scans.of("sha256:aa").unwrap().state.at(), at(5));
    assert!(!scans.update("sha256:aa", "late"), "no progress once it ended");
    assert_eq!(scans.matching("ot/scanned:1", &[]).unwrap().image_id, "sha256:aa");

    scans.begin("sha256:bb", "x:1", at(1));
    scans.finish("sha256:bb", "x:1", None, at(2));
    assert!(scans.of("sha256:bb").is_none(), "a cancelled one is forgotten");
    scans.begin("sha256:cc", "y:1", at(1));
    scans.forget_running();
    assert!(scans.of("sha256:cc").is_none() && scans.of("sha256:aa").is_some());
    scans.refuse("sha256:dd", "z:1", Failure::Isolated, at(3));
    assert!(matches!(scans.of("sha256:dd").unwrap().state, State::Failed { .. }));
}

#[test]
fn finished_scans_are_found_by_name_or_id() {
    let mut scans = Scans::default();
    scans.finish(&id('a'), "nginx:1.27", Some(Ok(Report::default())), at(1));
    let images = [image(&id('a'), &["nginx:1.27", "web:latest"])];
    assert!(scans.matching("nginx:1.27", &[]).is_some());
    assert!(scans.matching("aaaaaaaaaaaa", &[]).is_some());
    assert!(scans.matching("sha256:aaaaaaaaaaaaaaaa", &[]).is_some());
    assert!(scans.matching("web", &images).is_some(), "another tag, latest by default");
    assert!(scans.matching("redis:7", &images).is_none());
    assert!(scans.matching("  ", &images).is_none());
}

#[test]
fn a_tag_that_moved_means_the_new_image() {
    let mut scans = Scans::default();
    let (old, new) = (id('a'), id('b'));
    scans.finish(&old, "app:latest", Some(Ok(Report::default())), at(1));
    let rebuilt = [image(&new, &["app:latest"]), image(&old, &["<none>:<none>"])];
    assert!(scans.matching("app:latest", &rebuilt).is_none(), "the rebuilt image is unscanned");
    assert!(scans.matching("app", &rebuilt).is_none());
    assert_eq!(scans.matching("aaaaaaaaaaaa", &rebuilt).unwrap().image_id, old, "by its ID");
    scans.finish(&new, "app:latest", Some(Err(Failure::SignedOut)), at(2));
    assert_eq!(scans.matching("app:latest", &rebuilt).unwrap().image_id, new);
    assert_eq!(scans.matching("app:latest", &[]).unwrap().image_id, new, "the latest by name");
    // A registry's port is not a tag.
    let local = id('c');
    scans.finish(&local, "localhost:5000/app:latest", Some(Ok(Report::default())), at(3));
    let pushed = [image(&local, &["localhost:5000/app:latest"])];
    assert_eq!(scans.matching("localhost:5000/app", &pushed).unwrap().image_id, local);
}
