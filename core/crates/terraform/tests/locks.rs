//! Who holds a lock, in the words of Terraform 1.17.1; every name is made up.

mod common;

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use overterm_terraform::diagnostic::{Diagnostic, Severity};
use overterm_terraform::lock::Lock;
use proptest::prelude::*;

use crate::common::{SECRETS, assert_kept_back};

/// Of a local backend's `plan -json`.
const LOCAL: &str = "Error message: resource temporarily unavailable\nLock Info:\n  \
    ID:        864669d0-00d0-31f2-ed5d-37161463d31b\n  Path:      terraform.tfstate\n  \
    Operation: OperationTypeApply\n  Who:       acme@globex-mac.local\n  \
    Version:   1.17.1\n  Created:   2026-11-12 11:33:00.759159 +0000 UTC\n  \
    Info:      \n\n\nTerraform acquires a state lock to protect the state from being written\n\
    by multiple users at the same time.";

/// `state rm`'s, of the http backend, on a narrow terminal.
const HELD: &str = "
Error: Error acquiring the state lock

Error message: HTTP remote state already locked:
ID=5b1d0c7e-acme-0000-0000-00000000beef
Lock Info:
  ID:        5b1d0c7e-acme-0000-0000-00000000beef
  Path:
  Operation: OperationTypeApply
  Who:       ci@globex-runner-9
  Version:   1.17.1
  Created:   2026-11-12 19:24:59.92231 +0000 UTC
  Info:


Terraform acquires a state lock to protect the state from being written
by multiple users at the same time. Please resolve the issue above and try
again. For most commands, you can disable locking with the \"-lock=false\"
flag, but this is not recommended.
";

const BOXED: &str = "
╷
│ Warning: something else
│
│ Lock Info:
│   ID:        not-this-one
╵
╷
│ Error: Error acquiring the state lock
│
│ Error message: operation error S3: PutObject, https response error StatusCode: 412
│ Lock Info:
│   ID:        8a3c1e52-acme-0000-0000-0000000f00d5
│   Path:      acme-tfstate/prod/network.tfstate
│   Operation: OperationTypeApply
│   Who:       ci@globex-runner-7
│   Version:   1.17.1
│   Created:   2026-11-08 09:00:12.353924 +0000 UTC
│   Info:
│
│ Terraform acquires a state lock to protect the state from being written
│ by multiple users at the same time.
╵
";

fn diagnostic(detail: &str) -> Diagnostic {
    Diagnostic {
        severity: Severity::Error,
        summary: "Error acquiring the state lock".into(),
        detail: detail.into(),
        file: None,
        start: None,
        end: None,
        code: None,
        address: None,
        own: None,
    }
}

fn lock(detail: &str) -> Lock {
    Lock::of(&diagnostic(detail)).unwrap_or_else(|| panic!("no lock in {detail}"))
}

fn utc(time: &str) -> ZonedDateTime {
    time.parse::<Timestamp>().unwrap().to_zoned_datetime(TimeZone::UTC)
}

#[test]
fn a_streams_lock() {
    let found = lock(LOCAL);
    let expected = Lock {
        id: "864669d0-00d0-31f2-ed5d-37161463d31b".into(),
        path: Some("terraform.tfstate".into()),
        operation: Some("OperationTypeApply".into()),
        who: Some("acme@globex-mac.local".into()),
        version: Some("1.17.1".into()),
        created: Some("2026-11-12T11:33:00.759159Z".parse().unwrap()),
        info: None,
        is_http: false,
    };
    assert_eq!(found, expected);
    // What a Windows program writes, and what others' words may do to it.
    assert_eq!(lock(&LOCAL.replace('\n', "\r\n")), expected);
    assert_eq!(lock(&LOCAL.replace("Info:      \n", "Info:      \n  ID:  another\n")), expected);
    assert_eq!(
        lock(&LOCAL.replace("ID: ", "ID:\u{301} ")).id,
        format!("\u{301}        {}", found.id)
    );
    let other =
        Diagnostic { summary: "No value for required variable".into(), ..diagnostic(LOCAL) };
    assert_eq!(Lock::of(&other), None);
    assert_eq!(Lock::of(&diagnostic("Error message: no such bucket")), None);
}

#[test]
fn the_http_backends() {
    for (detail, id) in [
        ("Error message: HTTP remote state already locked: ID=acme-1", "acme-1"),
        ("Error message: HTTP remote state already locked: ID=a=b, sent", "a=b"),
        ("Error message: HTTP remote state already locked:\nID=acme-2\n", "acme-2"),
        ("Error message: HTTP remote\nstate already\nlocked: ID=acme-3\n", "acme-3"),
    ] {
        let found = lock(detail);
        assert_eq!((&*found.id, found.is_http, &found.who), (id, true, &None), "{detail}");
    }
    assert_eq!(Lock::of(&diagnostic("HTTP remote state already locked: ID=")), None);
}

#[test]
fn what_is_written_for_people() {
    let held = Lock::in_text(HELD).unwrap();
    assert_eq!(held.id, "5b1d0c7e-acme-0000-0000-00000000beef");
    assert_eq!(held.who.as_deref(), Some("ci@globex-runner-9"));
    assert!(held.is_http && held.path.is_none() && held.created.is_some());
    let boxed = Lock::in_text(BOXED).unwrap();
    assert_eq!(boxed.id, "8a3c1e52-acme-0000-0000-0000000f00d5");
    assert_eq!(boxed.path.as_deref(), Some("acme-tfstate/prod/network.tfstate"));
    assert!(!boxed.is_http);
    assert_eq!(Lock::in_text(&BOXED.replace('\n', "\r\n")), Some(boxed));
    for none in [
        "No state file was found!\n",
        "Error: No valid credential sources found\n",
        "Error: Error acquiring the state lock\n\nError: another\n\nLock Info:\n  ID: acme\n",
    ] {
        assert_eq!(Lock::in_text(none), None, "{none}");
    }
}

#[test]
fn what_is_said_of_it() {
    let found = lock(LOCAL);
    let said = "Locked by acme@globex-mac.local since 11:33 (an apply, version 1.17.1)";
    assert_eq!(found.said(&utc("2026-11-12T12:20:00Z")), said);
    let later = found.said(&utc("2026-11-13T00:20:00Z"));
    assert!(later.contains("since 2026-11-12 11:33 ("), "{later}");
    // Where it is another day already than in Greenwich.
    let east = TimeZone::fixed(jiff::tz::offset(13));
    let there = "2026-11-12T12:20:00Z".parse::<Timestamp>().unwrap().to_zoned_datetime(east);
    assert!(found.said(&there).contains("since 00:33 ("), "{}", found.said(&there));
    assert_eq!(lock("already locked: ID=a").said(&there), "Locked by someone");
    let odd = Lock { who: Some("a\u{202E}b".into()), ..Lock::default() };
    assert_eq!(odd.said(&there), "Locked by a\\u{202E}b");

    let age = |now: &str| found.age(now.parse().unwrap()).unwrap();
    assert_eq!(age("2026-11-12T11:34:00Z"), "59 s");
    assert_eq!(age("2026-11-12T11:50:01Z"), "17 min");
    assert_eq!(age("2026-11-12T14:33:01Z"), "3 h");
    assert_eq!(age("2026-11-20T14:33:01Z"), "8 days");
    assert_eq!(age("2026-11-12T11:00:00Z"), "0 s", "a clock that goes behind");

    let operation = |word: &str| Lock { operation: Some(word.into()), ..Lock::default() };
    assert_eq!(operation("OperationTypePlan").operation_said().as_deref(), Some("a plan"));
    assert_eq!(operation("OperationTypeInvalid").operation_said(), None);
    assert_eq!(operation("migrate").operation_said().as_deref(), Some("migrate"));
}

#[test]
fn a_time_that_cannot_be_read_costs_the_time_alone() {
    let with = |time: &str| lock(&LOCAL.replace("2026-11-12 11:33:00.759159 +0000 UTC", time));
    for (time, expected) in [
        ("2026-11-08T11:42:46.353924Z", Some("2026-11-08T11:42:46.353924Z")),
        ("2026-11-08 11:42:46 +0300 +03", Some("2026-11-08T08:42:46Z")),
        ("yesterday", None),
        ("2026-13-45 11:42:46 +0000 UTC", None),
    ] {
        let expected: Option<Timestamp> = expected.map(|time| time.parse().unwrap());
        assert_eq!((with(time).created, with(time).who.is_some()), (expected, true), "{time}");
    }
}

#[test]
fn whose_it_is() {
    let by = |who: &str| Lock { who: Some(who.into()), ..Lock::default() };
    assert!(by("acme@globex-mac.local").is_of("acme", "globex-mac.local"));
    assert!(by("acme@Globex-Mac").is_of("acme", "globex-mac.lan"));
    assert!(by("GLOBEX\\acme@GLOBEX-PC").is_of("acme", "globex-pc"));
    assert!(!by("acme@globex-mac.local").is_of("acme", "initech-mac"));
    assert!(!by("ci@globex-mac.local").is_of("acme", "globex-mac.local"));
    assert!(!by("acme@").is_of("acme", ""));
    assert!(!Lock::default().is_of("acme", "globex-mac"));
}

#[test]
fn a_credential_in_the_text_is_masked() {
    let text = BOXED.replace("acme-tfstate/", "https://acme:acme-hunter2-SECRET@state.example/");
    let found = Lock::in_text(&text).unwrap();
    assert!(found.path.is_some());
    assert_kept_back(&format!("{found:?}"), &SECRETS);
}

proptest! {
    #[test]
    fn any_text_is_read(text in "([│╵ \r\n:=,a]|Lock Info:|\n  ID: |already locked:|ID=|Error: |Error: Error acquiring the state lock\n){0,20}") {
        let _ = Lock::in_text(&text);
        let _ = Lock::of(&diagnostic(&text));
    }
}
