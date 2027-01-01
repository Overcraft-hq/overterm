//! Swift's `ComposeDownTests`: a project's volumes for its Down, by the
//! compose label, largest first, with their sizes.

use std::collections::BTreeMap;

use overterm_docker::compose_down::{detail, line, volumes};
use overterm_docker::models::{VolumeSummary, VolumeUsage};

fn volume(name: &str, project: Option<&str>, size: Option<i64>) -> VolumeSummary {
    let labels = project
        .map(|it| BTreeMap::from([("com.docker.compose.project".to_owned(), it.to_owned())]));
    VolumeSummary {
        name: name.into(),
        driver: "local".into(),
        mountpoint: String::new(),
        created_at: None,
        labels,
        scope: None,
        usage_data: size.map(|size| VolumeUsage { size, ref_count: 1 }),
    }
}

#[test]
fn a_projects_volumes_largest_first() {
    let all = [
        volume("shop_cache", Some("shop"), Some(2_000)),
        volume("shop_db", Some("shop"), Some(12_500_000)),
        volume("shop_unsized", Some("shop"), None),
        volume("other_db", Some("other"), Some(99_000_000)),
        volume("data", None, Some(5)),
    ];
    let names: Vec<String> = volumes("shop", &all).into_iter().map(|it| it.name).collect();
    assert_eq!(names, ["shop_db", "shop_cache", "shop_unsized"]);
}

#[test]
fn a_volume_is_said_with_its_size() {
    assert_eq!(line(&volume("shop_db", Some("shop"), Some(12_500_000))), "shop_db (12.5 MB)");
    assert_eq!(line(&volume("shop_db", Some("shop"), None)), "shop_db");
    let hash = "0123456789abcdef".repeat(4);
    assert_eq!(line(&volume(&hash, Some("shop"), None)), "0123456789ab");
}

#[test]
fn the_question_says_what_stays_and_what_goes() {
    let its = [volume("shop_db", Some("shop"), Some(12_500_000))];
    let staying = detail(false, &its, true);
    assert!(staying.ends_with("Its volumes stay: shop_db (12.5 MB)."), "{staying}");
    let going = detail(true, &its, true);
    assert!(going.contains("With -v its volumes go too"), "{going}");
    assert!(going.ends_with(": shop_db (12.5 MB)."), "{going}");
    assert!(detail(false, &[], true).ends_with("Its volumes stay."));
    assert!(detail(true, &[], true).ends_with(": it has none named."));
    assert!(detail(true, &[], false).ends_with(" — named and anonymous."));
}
