//! Is there a newer Overterm, as Swift's `UpdateChecker` and `Changelog`
//! answer it (`Tests/Answers/updates`).

use overterm_answers::{load, text, texts};
use overterm_onboarding::first_run::Launch;
use overterm_update::cask::{self, Cask};
use overterm_update::changelog::{self, Entry};
use overterm_update::release::{self, Release};
use overterm_update::said::{self, Build, DownloadCheck};
use overterm_update::version;
use serde_json::{Value, json};

fn optional<'a>(input: &'a Value, field: &str) -> Option<&'a str> {
    input[field].as_str()
}

#[test]
fn versions_compare() {
    load("updates", "newer")
        .check(|input| json!(version::is_newer(text(input, "candidate"), text(input, "current"))));
}

fn release_json(release: &Release) -> Value {
    json!({
        "version": release.version,
        "url": release.url,
        "dmgName": release.dmg_name,
        "dmgDigest": release.dmg_digest,
    })
}

#[test]
fn the_latest_release() {
    let answers = load("updates", "latest");
    answers.check(|input| match release::parse_latest(text(input, "json").as_bytes()) {
        Ok(release) => release_json(&release),
        Err(_) => json!({ "error": true }),
    });
    answers.survives("json", 64, |it| release::parse_latest(it.as_bytes()));
}

#[test]
fn digests() {
    load("updates", "sha256-hex").check(|input| json!(release::sha256_hex(text(input, "text"))));
    let notes = load("updates", "notes-digest");
    notes.check(|input| json!(release::notes_digest(text(input, "body"), text(input, "name"))));
    notes.survives("body", 64, |it| release::notes_digest(it, "a.dmg"));
}

fn check(key: &str) -> Option<DownloadCheck> {
    match key {
        "matched" => Some(DownloadCheck::Matched),
        "unpublished" => Some(DownloadCheck::Unpublished),
        "mismatched" => Some(DownloadCheck::Mismatched { found: "0".repeat(64) }),
        "unreadable" => Some(DownloadCheck::Unreadable),
        "none" => None,
        other => panic!("{other}"),
    }
}

#[test]
fn what_a_download_says() {
    load("updates", "refusal").check(|input| {
        let check = check(text(input, "check")).expect("a check");
        json!(said::refusal(&check, text(input, "name")))
    });
    load("updates", "downloaded-text").check(|input| {
        json!(said::downloaded_text(text(input, "name"), check(text(input, "check")).as_ref()))
    });
}

fn build(value: &Value) -> Build {
    Build {
        version: text(value, "version").to_owned(),
        number: text(value, "number").to_owned(),
        commit: text(value, "commit").to_owned(),
    }
}

#[test]
fn a_newer_bundle_under_the_running_app() {
    load("updates", "installed-words").check(|input| {
        json!(said::installed_words(&build(&input["running"]), &build(&input["disk"])))
    });
}

const CHANGELOG: &str = "# Changelog

Preamble.

## 1.6.9 — 2026-11-28

- this one
- and more
  continued
* not a line

## 1.6.8 — 2026-11-26

- skipped

## 1.6.7 — 2026-11-20

## 1.6.6 — 2026-11-18

- skipped too

## 1.6.5 — 2026-11-10

- ran before
##1.6.4
- not a heading's";

fn changelog_text(key: &str) -> &'static str {
    match key {
        "main" => CHANGELOG,
        "empty" => "",
        "heading only" => "# Changelog\n",
        "crlf" => "## 1.0.0\r\n- a\r\n- b\r\n",
        other => panic!("{other}"),
    }
}

fn entries_json(entries: &[Entry]) -> Value {
    json!(
        entries
            .iter()
            .map(|it| json!({ "version": it.version, "lines": it.lines }))
            .collect::<Vec<_>>()
    )
}

#[test]
fn the_changelog() {
    load("updates", "changelog-entry").check(|input| {
        json!(changelog::entry(text(input, "version"), changelog_text(text(input, "text"))))
    });
    load("updates", "changelog-entries").check(|input| {
        entries_json(&changelog::entries(
            optional(input, "last"),
            text(input, "current"),
            changelog_text(text(input, "text")),
        ))
    });
}

#[test]
fn whats_new() {
    load("updates", "whats-new").check(|input| {
        let text_given = input["changelog"].as_bool().expect("changelog");
        json!(changelog::whats_new(
            optional(input, "from"),
            optional(input, "seen"),
            text_given.then_some(CHANGELOG),
            text(input, "current"),
            input["enabled"].as_bool().expect("enabled"),
        ))
    });
}

fn launch(value: &Value) -> Launch {
    if value.get("fresh").is_some() {
        Launch::Fresh
    } else if value.get("same").is_some() {
        Launch::Same
    } else {
        Launch::Upgraded { from: value["upgraded"].as_str().map(str::to_owned) }
    }
}

#[test]
fn the_version_an_update_came_from() {
    load("updates", "pending-from").check(|input| {
        json!(changelog::pending_from(
            &launch(&input["launch"]),
            optional(input, "remembered"),
            optional(input, "seen"),
            optional(input, "current"),
        ))
    });
}

#[test]
fn the_cask() {
    load("updates", "cask-app").check(|input| {
        json!(cask::OVERTERM.is_cask_app(
            text(input, "bundle"),
            text(input, "caskroom"),
            text(input, "home")
        ))
    });
    load("updates", "caskroom").check(|input| {
        let present = texts(input, "exists");
        json!(cask::OVERTERM.caskroom(|it| present.iter().any(|path| path == it)))
    });
    let preview: Cask = cask::PREVIEW;
    assert_eq!(preview.upgrade(), "brew upgrade --cask overterm-preview");
    assert!(preview.is_cask_app("/Applications/Overterm Preview.app", "/x", "/Users/person"));
    assert!(!preview.is_cask_app("/Applications/Overterm.app", "/x", "/Users/person"));
}
