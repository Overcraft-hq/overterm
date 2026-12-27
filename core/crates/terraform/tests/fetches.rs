//! What an init gets from elsewhere, in folders of the test's own.

use std::fs;

use overterm_terraform::disk::Checkout;
use overterm_terraform::fetch::Fetches;

const LOCK: &str =
    "provider \"registry.terraform.io/hashicorp/aws\" {\n  version = \"5.80.0\"\n}\n";
const ROOT: &str = r#"
terraform {
  required_providers {
    aws = { source = "hashicorp/aws" }
  }
}
module "net" { source = "../../modules/net" }
module "vpc" {
  source  = "acme/vpc/aws"
  version = "~> 5.0"
}
module "dns" { source = "git::https://ci:acme-hunter2@git.acme.test/dns.git?ref=main" }
module "gone" { source = "../../modules/gone" }
resource "aws_s3_bucket" "a" {}
resource "terraform_data" "b" {}
"#;

fn fetches(files: &[(&str, &str)]) -> Fetches {
    let made = tempfile::tempdir().unwrap();
    let (top, home) = (made.path().join("repo"), made.path().join("home"));
    fs::create_dir_all(&home).unwrap();
    for (path, text) in files {
        let path = top.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    Checkout::open(&top, &home).unwrap().fetches(&top.join("envs/dev")).unwrap()
}

#[test]
fn an_init_is_said_with_all_that_it_gets() {
    let fetches = fetches(&[
        ("envs/dev/main.tf", ROOT),
        ("envs/dev/.terraform.lock.hcl", LOCK),
        // Its module has one of its own, and calls the root's neighbour again.
        (
            "modules/net/main.tf",
            "resource \"random_pet\" \"a\" {}\nmodule \"again\" {\n  source = \"../net\"\n}\n",
        ),
        (
            "envs/dev/tests/net.tftest.hcl",
            "run \"sets_up\" {\n  module {\n    source = \"acme/setup/aws\"\n  }\n}\n",
        ),
    ]);
    assert_eq!(
        fetches.lines(),
        [
            "the module acme/setup/aws — no version: the newest there is",
            "the module acme/vpc/aws ~> 5.0 — ~> 5.0 is no exact version: the newest that fits",
            "the module git::https://git.acme.test/dns.git?ref=main — a branch (main): it changes \
             under the same lock file",
            "../../modules/gone couldn't be read: what it takes isn't known",
            "the provider hashicorp/aws 5.80.0",
        ]
    );
    assert_eq!(
        fetches.refused_by_the_lock().unwrap(),
        "The lock file has no hashicorp/random, and this init leaves it as it is. Run terraform \
         init in a terminal, and look at what it writes there."
    );
}

#[test]
fn without_a_lock_file_an_init_is_for_a_terminal() {
    let of = |files: &[(&str, &str)]| fetches(files).refused_by_the_lock();
    let only = |text| [("envs/dev/main.tf", text)];
    assert!(of(&only("resource \"aws_s3_bucket\" \"a\" {}\n")).unwrap().starts_with("There is no"));
    let nothing = only("resource \"terraform_data\" \"a\" {}\n");
    assert_eq!(of(&nothing), None);
    assert!(fetches(&nothing).is_nothing());
}

/// What a file says that isn't read is not nothing.
#[test]
fn what_isnt_understood_is_said() {
    let said = fetches(&[
        ("envs/dev/main.tf", "module \"a\" {\n  source = var.where\n}\n"),
        ("envs/dev/b.tf.json", "{}"),
        ("envs/dev/c.tftest.json", "{}"),
        ("envs/dev/d.tftest.hcl", "run \"a\" {\n  module {"),
    ]);
    let unread: Vec<_> = said.unread.iter().map(String::as_str).collect();
    assert_eq!(unread, ["b.tf.json", "c.tftest.json", "d.tftest.hcl", "main.tf"]);
}
