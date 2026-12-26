use std::path::Path;

use overterm_workspace_rules::{Crate, Layer, check, check_workspace};

/// This repository, as it is.
#[test]
fn the_workspace_keeps_its_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let problems = check_workspace(&root).expect("the workspace can be read");
    assert!(problems.is_empty(), "\n{}\n(docs/rust.md, The rules)", problems.join("\n"));
}

const SHARED: &str = "version.workspace = true\nedition.workspace = true\n\
                      license.workspace = true\npublish.workspace = true\n";

fn krate(layer: Layer, name: &str, rest: &str) -> Crate {
    let text = format!("[package]\nname = \"{name}\"\n{SHARED}[lints]\nworkspace = true\n{rest}");
    Crate::parse(layer, &text).expect("a manifest")
}

fn lock(packages: &[(&str, &str, &[&str])]) -> String {
    packages
        .iter()
        .map(|(name, version, dependencies)| {
            format!(
                "[[package]]\nname = \"{name}\"\nversion = \"{version}\"\ndependencies = {dependencies:?}\n"
            )
        })
        .collect()
}

const ROOT: &str = "[workspace.dependencies]\nserde = \"1\"\n";

#[test]
fn a_core_crate_that_reaches_gpui_through_others_is_named_with_the_way() {
    let crates = [krate(Layer::Core, "core-a", ""), krate(Layer::Core, "core-b", "")];
    let lock = lock(&[
        ("core-a", "0.0.0", &["helper 2.0.0"]),
        ("core-b", "0.0.0", &["helper 1.0.0"]),
        ("helper", "1.0.0", &[]),
        ("helper", "2.0.0", &["gpui_util"]),
        ("gpui_util", "0.3.0", &[]),
    ]);
    assert_eq!(
        check(&crates, ROOT, &lock).unwrap(),
        ["core-a is a core crate and depends on the interface: core-a → helper → gpui_util"]
    );
}

#[test]
fn a_core_crate_that_uses_a_desktop_one_is_refused_and_not_the_other_way() {
    let crates = [krate(Layer::Core, "core-a", ""), krate(Layer::Desktop, "views", "")];
    let up = lock(&[("core-a", "0.0.0", &["views"]), ("views", "0.0.0", &[])]);
    assert_eq!(check(&crates, ROOT, &up).unwrap().len(), 1);
    let down = lock(&[
        ("core-a", "0.0.0", &[]),
        ("views", "0.0.0", &["core-a", "gpui"]),
        ("gpui", "0.3.0", &[]),
    ]);
    assert!(check(&crates, ROOT, &down).unwrap().is_empty());
}

#[test]
fn a_crate_without_the_shared_lints_or_edition_is_named() {
    let bare =
        Crate::parse(Layer::Core, "[package]\nname = \"bare\"\nedition = \"2021\"\n").unwrap();
    let problems = check(&[bare], ROOT, &lock(&[("bare", "0.0.0", &[])])).unwrap();
    assert!(problems.contains(&"bare lacks `[lints] workspace = true`".to_owned()), "{problems:?}");
    assert!(problems.contains(&"bare lacks `edition.workspace = true`".to_owned()), "{problems:?}");
}

#[test]
fn a_version_two_crates_name_goes_to_the_root() {
    let crates = [
        krate(Layer::Core, "a", "[dependencies]\nlog = \"0.4\"\nserde = \"1.0.1\"\n"),
        krate(
            Layer::Core,
            "b",
            "[target.'cfg(unix)'.dev-dependencies]\nl = { package = \"log\", version = \"0.4\" }\n",
        ),
        krate(
            Layer::Core,
            "c",
            "[dependencies]\nserde.workspace = true\na = { path = \"../a\" }\nonly-mine = \"1\"\n",
        ),
    ];
    let lock = lock(&[("a", "0.0.0", &[]), ("b", "0.0.0", &[]), ("c", "0.0.0", &["a"])]);
    assert_eq!(
        check(&crates, ROOT, &lock).unwrap(),
        [
            "a gives serde a version of its own: `serde.workspace = true`",
            "log is used by a and b: its version goes in the root Cargo.toml",
        ]
    );
}
