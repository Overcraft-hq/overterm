//! `.proto` files through protoc — a stand-in of the test's own that says
//! what it was asked and writes a descriptor set made by hand, as protoc's
//! `--descriptor_set_out` does.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use futures::executor::block_on;
use overterm_api::protobuf::{Wire, Writer};
use overterm_api_script::protoc::{self, Protoc};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Environment, Processes, Runner};

/// `echo.proto`: `message Echo { string text = 1; }` and
/// `service Echoer { rpc Say(Echo) returns (Echo); }`.
fn descriptor_set() -> Vec<u8> {
    let mut field = Writer::default();
    field.field(1, b"text");
    field.tag(3, Wire::Varint);
    field.varint(1);
    field.tag(4, Wire::Varint);
    field.varint(1);
    field.tag(5, Wire::Varint);
    field.varint(9);
    let mut message = Writer::default();
    message.field(1, b"Echo");
    message.field(2, &field.data);
    let mut method = Writer::default();
    method.field(1, b"Say");
    method.field(2, b".test.Echo");
    method.field(3, b".test.Echo");
    let mut service = Writer::default();
    service.field(1, b"Echoer");
    service.field(2, &method.data);
    let mut file = Writer::default();
    file.field(1, b"echo.proto");
    file.field(2, b"test");
    file.field(4, &message.data);
    file.field(6, &service.data);
    let mut set = Writer::default();
    set.field(1, &file.data);
    set.data
}

/// A protoc that writes its arguments beside itself, then `set.pb` where
/// it was asked to — or fails as protoc does on a file it can't read.
const STAND_IN: &str = r#"#!/bin/sh
here="$(dirname "$0")"
printf '%s\n' "$@" > "$here/asked"
for word in "$@"; do
  case "$word" in
    --descriptor_set_out=*) out="${word#--descriptor_set_out=}" ;;
    *broken.proto) echo "broken.proto:3:1: Expected \"=\"." >&2; exit 1 ;;
  esac
done
cp "$here/set.pb" "$out"
"#;

struct Desk {
    folder: tempfile::TempDir,
    protoc: Protoc,
}

fn desk() -> Desk {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("protoc");
    fs::write(&program, STAND_IN).unwrap();
    fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    fs::write(folder.path().join("set.pb"), descriptor_set()).unwrap();
    let scratch = folder.path().join("scratch");
    fs::create_dir(&scratch).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let protoc = Protoc {
        runner: Runner::new(&processes, 1),
        environment: Environment::empty()
            .with("PATH", format!("{}:/usr/bin:/bin", folder.path().display())),
        program: None,
        scratch,
    };
    Desk { folder, protoc }
}

fn asked(folder: &Path) -> Vec<String> {
    fs::read_to_string(folder.join("asked")).unwrap().lines().map(str::to_owned).collect()
}

#[test]
fn protoc_on_the_path_compiles_the_files() {
    let desk = desk();
    let root = PathBuf::from("/c/protos");
    let files = [root.join("shop.proto"), PathBuf::from("/c/other/b.proto")];
    let imports = [root.clone(), PathBuf::from("/c/shared")];
    let registry = block_on(desk.protoc.registry(&files, &imports)).unwrap();
    assert_eq!(registry.paths(), ["/test.Echoer/Say"]);
    let said = asked(desk.folder.path());
    assert_eq!(said[0], "--include_imports");
    assert!(said[1].starts_with("--descriptor_set_out="));
    assert_eq!(
        &said[2..],
        ["-I/c/protos", "-I/c/shared", "-I/c/other", "/c/protos/shop.proto", "/c/other/b.proto"]
    );
    // Its descriptor set is gone once read.
    assert_eq!(fs::read_dir(&desk.protoc.scratch).unwrap().count(), 0);
}

#[test]
fn what_protoc_says_is_the_failure() {
    let desk = desk();
    let failed = block_on(desk.protoc.registry(&[PathBuf::from("/c/broken.proto")], &[]))
        .unwrap_err()
        .message;
    assert_eq!(failed, "protoc: broken.proto:3:1: Expected \"=\".");
    assert_eq!(fs::read_dir(&desk.protoc.scratch).unwrap().count(), 0);
}

#[test]
fn without_protoc_the_person_is_told_how_to_get_it() {
    let mut desk = desk();
    desk.protoc.environment = Environment::empty().with("PATH", "/nowhere");
    let found = protoc::locate(&desk.protoc.environment);
    // Homebrew's may be on this machine; the PATH's never is.
    assert!(
        found
            .as_ref()
            .is_none_or(|it| protoc::FALLBACK_FOLDERS.iter().any(|folder| it.starts_with(folder)))
    );
    if found.is_none() {
        let failed =
            block_on(desk.protoc.registry(&[PathBuf::from("/c/a.proto")], &[])).unwrap_err();
        assert_eq!(
            failed.message,
            "protoc isn't installed — `brew install protobuf` — or use a server with reflection."
        );
    }
    assert_eq!(
        protoc::locate(&Environment::empty().with("PATH", desk.folder.path())),
        Some(desk.folder.path().join("protoc"))
    );
}
