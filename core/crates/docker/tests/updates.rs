//! Check for Updates: the local side and the header's words against Swift's
//! answers (`DockerUpdatesAnswerTests`); the book of answers and the asking,
//! after Swift's `DockerImageUpdatesTests` — each registry once, four at a
//! time, a silent registry asked once, no buildx stopping it all.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use jiff::Timestamp;
use overterm_answers::load;
use overterm_docker::image_updates::{
    self, Answer, Counts, RegistryDigest, Target, UpdateFailure, UpdateState, Updates,
};
use overterm_docker::models::ImageSummary;
use overterm_platform::process::Cancel;
use serde_json::json;

#[test]
fn the_local_side_and_the_headline_are_swifts() {
    load("docker", "update-local").check(|input| {
        let images: Vec<ImageSummary> = serde_json::from_value(input.clone()).unwrap();
        json!({
            "local": image_updates::local_digests(&images),
            "unproven": image_updates::unproven_tags(&images, false),
            "unprovenContainerd": image_updates::unproven_tags(&images, true),
            "tagged": image_updates::tagged_images(&images),
        })
    });
    load("docker", "update-headline").check(|input| {
        let count = |key: &str| usize::try_from(input[key].as_u64().unwrap()).unwrap();
        json!(image_updates::headline(Counts {
            available: count("available"),
            differs: count("differs"),
            failed: count("failed"),
            unchecked: count("unchecked"),
        }))
    });
}

fn digest(letter: char) -> String {
    format!("sha256:{}", letter.to_string().repeat(64))
}

fn image(id: &str, tags: &[&str], digests: &[String]) -> ImageSummary {
    ImageSummary {
        id: id.into(),
        repo_tags: Some(tags.iter().map(|it| (*it).to_owned()).collect()),
        repo_digests: Some(digests.to_vec()),
        created: 0,
        size: 1,
        containers: None,
        labels: None,
    }
}

fn named(top: char) -> RegistryDigest {
    RegistryDigest { digest: digest(top), media_type: None, manifests: Vec::new() }
}

fn now() -> Timestamp {
    Timestamp::from_second(1_800_000_000).unwrap()
}

/// What `ask_all` heard, fed into the book as the app does.
fn check(
    updates: &Mutex<Updates>,
    targets: Vec<Target>,
    parallel: usize,
    ask: &(dyn Fn(&Target) -> Result<RegistryDigest, UpdateFailure> + Sync),
) -> image_updates::Outcome {
    let heard = |target: &Target, answer: Answer| {
        let mut book = updates.lock().unwrap();
        match answer {
            Answer::Named(remote) => book.answered(target, remote, now()),
            Answer::Failed { why, absent } => book.failed(target, &why, absent, now()),
        }
        book.done += 1;
    };
    let outcome = image_updates::ask_all(targets, parallel, &Cancel::new(), ask, &heard);
    updates.lock().unwrap().end(&outcome, now());
    outcome
}

#[test]
fn each_tag_is_asked_once_and_what_it_says_is_where_it_stands() {
    let images = [
        image("sha256:1", &["nginx:1.27"], &[format!("nginx@{}", digest('a'))]),
        image("sha256:2", &["postgres:16"], &[format!("postgres@{}", digest('c'))]),
        image("sha256:3", &["shop-api:dev"], &[]),
    ];
    let mut book = Updates::default();
    assert_eq!(book.state("nginx:1.27"), UpdateState::Local, "nothing read, nothing known");
    book.set_local(&images, false);
    assert_eq!(book.state("nginx:1.27"), UpdateState::Unchecked);
    let words = ["nginx:1.27", "docker.io/library/nginx:1.27", "postgres:16", "shop-api:dev", "@"];
    let (targets, skipped) = book.begin(&words.map(str::to_owned));
    assert_eq!(skipped, 2, "the one built here, and a name that isn't one");
    let asked: Vec<&str> = targets.iter().map(|it| it.reference.as_str()).collect();
    assert_eq!(asked, ["nginx:1.27", "postgres:16"], "each tag once, by its name");
    assert_eq!(book.state("nginx:1.27"), UpdateState::Checking);
    let book = Mutex::new(book);
    let outcome = check(&book, targets, 4, &|target| {
        Ok(named(if target.reference == "nginx:1.27" { 'b' } else { 'c' }))
    });
    assert_eq!((outcome.asked, outcome.failure), (2, None));
    let book = book.into_inner().unwrap();
    assert_eq!(book.state("nginx:1.27"), UpdateState::Available);
    assert_eq!(book.state("docker.io/library/nginx:1.27"), UpdateState::Available);
    assert_eq!(book.state("postgres:16"), UpdateState::Current);
    assert_eq!(book.state("shop-api:dev"), UpdateState::Local);
    assert_eq!(book.last_run, Some(now()));
    assert_eq!(book.counts(&images), Counts { available: 1, ..Counts::default() });
    assert_eq!(book.with_updates(&images).len(), 1);
    assert_eq!(book.uncheckable(&images[2]), Some("Built or tagged here: no registry to ask."));
    assert_eq!(book.uncheckable(&images[0]), None);
}

#[test]
fn without_buildx_the_check_stops_and_a_silent_registry_is_asked_once() {
    let images = [
        image("sha256:1", &["nginx:1.27"], &[format!("nginx@{}", digest('a'))]),
        image("sha256:2", &["postgres:16"], &[format!("postgres@{}", digest('c'))]),
    ];
    let mut updates = Updates::default();
    updates.set_local(&images, false);
    let (targets, _) = updates.begin(&["nginx:1.27".into(), "postgres:16".into()]);
    let book = Mutex::new(updates);
    let calls = AtomicUsize::new(0);
    let outcome = check(&book, targets, 1, &|_| {
        calls.fetch_add(1, Ordering::SeqCst);
        Err(UpdateFailure::NoBuildx)
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1, "stopped at the first");
    assert_eq!(outcome.failure.as_deref(), Some(image_updates::NO_BUILDX));
    let book = book.into_inner().unwrap();
    assert!(book.checks.is_empty() && book.last_run.is_none());
    assert_eq!(book.state("postgres:16"), UpdateState::Unchecked);

    let images = [
        image("sha256:1", &["ghcr.io/a/one:1"], &[format!("ghcr.io/a/one@{}", digest('a'))]),
        image("sha256:2", &["ghcr.io/a/two:1"], &[format!("ghcr.io/a/two@{}", digest('b'))]),
        image("sha256:3", &["nginx:1.27"], &[format!("nginx@{}", digest('c'))]),
    ];
    let mut updates = Updates::default();
    updates.set_local(&images, false);
    let words = ["ghcr.io/a/one:1", "ghcr.io/a/two:1", "nginx:1.27"].map(str::to_owned);
    let (targets, _) = updates.begin(&words);
    let book = Mutex::new(updates);
    let asked = Mutex::new(Vec::new());
    let outcome = check(&book, targets, 1, &|target| {
        asked.lock().unwrap().push(target.reference.clone());
        if target.registry == "ghcr.io" {
            Err(UpdateFailure::Unreachable("ghcr.io didn't answer.".into()))
        } else {
            Ok(named('c'))
        }
    });
    assert_eq!(*asked.lock().unwrap(), ["ghcr.io/a/one:1", "nginx:1.27"]);
    assert_eq!(outcome.asked, 2);
    let book = book.into_inner().unwrap();
    assert_eq!(book.state("ghcr.io/a/two:1"), UpdateState::Failed("ghcr.io didn't answer.".into()));
    assert_eq!(book.done, 3);
}

#[test]
fn four_at_a_time_never_more() {
    let images: Vec<ImageSummary> = (0..9)
        .map(|n| {
            image(
                &format!("sha256:{n}"),
                &[&format!("ot/img{n}:1")],
                &[format!("ot/img{n}@{}", digest('a'))],
            )
        })
        .collect();
    let mut updates = Updates::default();
    updates.set_local(&images, false);
    let words: Vec<String> = (0..9).map(|n| format!("ot/img{n}:1")).collect();
    let (targets, _) = updates.begin(&words);
    let book = Mutex::new(updates);
    let (running, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let outcome = check(&book, targets, 4, &|_| {
        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
        most.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(60));
        running.fetch_sub(1, Ordering::SeqCst);
        Ok(named('a'))
    });
    assert_eq!(outcome.asked, 9);
    assert_eq!(most.load(Ordering::SeqCst), 4);
}

#[test]
fn the_containerd_store_proves_nothing_until_an_answer_names_the_one_here() {
    let built = digest('d');
    let images = [
        image(&built, &["shop-api:dev"], &[format!("shop-api@{built}")]),
        image(&digest('a'), &["nginx:1.27"], &[format!("nginx@{}", digest('a'))]),
        image(
            &digest('e'),
            &["ghcr.io/acme/web:latest"],
            &[format!("ghcr.io/acme/web@{}", digest('e'))],
        ),
    ];
    let mut updates = Updates::default();
    updates.set_local(&images, true);
    let words = ["shop-api:dev", "ghcr.io/acme/web:latest", "nginx:1.27"].map(str::to_owned);
    let (targets, _) = updates.begin(&words);
    assert_eq!(targets.len(), 3, "nothing here says which were built");
    let book = Mutex::new(updates);
    check(&book, targets, 4, &|target| match target.reference.as_str() {
        "shop-api:dev" => Err(UpdateFailure::Absent("not there".into())),
        "nginx:1.27" => Ok(named('a')),
        _ => Ok(named('c')),
    });
    let mut book = book.into_inner().unwrap();
    assert_eq!(book.state("shop-api:dev"), UpdateState::NotInRegistry("not there".into()));
    assert_eq!(book.state("ghcr.io/acme/web:latest"), UpdateState::Differs);
    assert_eq!(book.state("nginx:1.27"), UpdateState::Current);
    assert_eq!(book.counts(&images), Counts { differs: 1, ..Counts::default() });
    assert!(book.with_updates(&images).is_empty());
    // nginx's answer named the one here: when its registry moves on, that
    // is an update.
    let (targets, _) = book.begin(&["nginx:1.27".into()]);
    book.answered(&targets[0], named('b'), now());
    assert_eq!(book.state("nginx:1.27"), UpdateState::Available);
    assert_eq!(book.confirmed["docker.io/library/nginx:1.27"], BTreeSet::from([digest('a')]));
}
