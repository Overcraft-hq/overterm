//! What `terraform test` would do in a folder, in folders of the test's own.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use overterm_terraform::disk::Checkout;
use overterm_terraform::testing::Reach;
use tempfile::TempDir;

/// A checkout whose root is `net`, and somebody's home that it isn't in.
struct Made {
    folder: TempDir,
}

impl Made {
    fn new(files: &[(&str, &str)]) -> Self {
        let made = Self { folder: tempfile::tempdir().unwrap() };
        for folder in ["home", "repo/net"] {
            fs::create_dir_all(made.folder.path().join(folder)).unwrap();
        }
        for (path, text) in files {
            made.write(path, text);
        }
        made
    }

    fn root(&self) -> PathBuf {
        self.folder.path().join("repo/net")
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn open(&self) -> Checkout {
        let folder = self.folder.path();
        Checkout::open(&folder.join("repo"), &folder.join("home")).expect("it is a checkout")
    }

    /// Every test file with what it reaches.
    fn files(&self) -> Vec<(String, BTreeSet<Reach>)> {
        let tests = self.open().tests(&self.root(), None).expect("it is in the checkout");
        tests.files.into_iter().map(|file| (file.path, file.reaches)).collect()
    }

    fn reaches(&self) -> BTreeSet<Reach> {
        self.open().tests(&self.root(), None).expect("it is in the checkout").reaches()
    }
}

fn provider(name: &str) -> Reach {
    Reach::Provider(name.into())
}

fn unread(path: &str) -> Reach {
    Reach::Unread(path.into())
}

const CODE: &str = r#"
terraform {
  required_providers {
    aws = { source = "hashicorp/aws" }
  }
}
resource "aws_s3_bucket" "acme" {
  bucket = "acme-logs"
}
resource "terraform_data" "acme" {
  input = 1
}
"#;

const RUN: &str = "run \"plans\" {\n  command = plan\n}\n";

/// What a root of `code` reaches that is tested by `test`.
fn reach(code: &str, test: &str) -> BTreeSet<Reach> {
    Made::new(&[("main.tf", code), ("net.tftest.hcl", test)]).reaches()
}

#[test]
fn a_provider_that_is_mocked_reaches_nothing() {
    assert_eq!(reach(CODE, &format!("mock_provider \"aws\" {{}}\n{RUN}")), [].into());
    assert_eq!(reach(CODE, RUN), [provider("aws")].into());
    let mocks = r#"
mock_provider "aws" {
  source = "./mocks"
  mock_data "aws_iam_policy_document" {
    defaults = {
      json = "{}"
    }
  }
  override_resource {
    target = aws_s3_bucket.acme
    values = {}
  }
}
"#;
    assert_eq!(reach(CODE, &format!("{mocks}{RUN}")), [].into());
    // What it is said with, and nothing of a made-up name is said as it is.
    let odd = provider("a\u{202e}ws").to_string();
    assert!(!odd.contains('\u{202e}'), "{odd}");
    assert_eq!(provider("aws.eu").to_string(), "the provider aws.eu isn't mocked");
}

/// Each of these has `aws` mocked, and something that isn't.
#[test]
fn what_a_mock_leaves_real() {
    let mock = "mock_provider \"aws\" {}\n";
    let cases: [(&str, &str, &[Reach]); 12] = [
        ("resource \"random_pet\" \"acme\" {}\n", "", &[provider("random")]),
        // `external` and `local` run programs, `http` asks a server: as any provider.
        ("data \"external\" \"acme\" {}\n", "", &[provider("external")]),
        ("check \"up\" {\n  data \"http\" \"acme\" {}\n}\n", "", &[provider("http")]),
        // Another of the same provider, and one that a resource takes for itself.
        ("provider \"aws\" {\n  alias = \"eu\"\n}\n", "", &[provider("aws.eu")]),
        ("resource \"aws_vpc\" \"acme\" {\n  provider = other.eu\n}\n", "", &[provider("other")]),
        ("", "provider \"aws\" {\n  alias = \"real\"\n}\n", &[provider("aws.real")]),
        // A run that names its providers has no other of the file's.
        ("", "run \"b\" {\n  providers = {\n    random = random\n  }\n}\n", &[provider("aws")]),
        (
            "resource \"aws_vpc\" \"acme\" {\n  provisioner \"local-exec\" {\n    command = \"date\"\n  }\n}\n",
            "",
            &[Reach::Provisioner],
        ),
        (
            "removed {\n  from = aws_vpc.acme\n  provisioner \"local-exec\" {\n    when = destroy\n  }\n}\n",
            "",
            &[Reach::Provisioner],
        ),
        (
            "data \"terraform_remote_state\" \"dns\" {\n  backend = \"s3\"\n}\n",
            "",
            &[Reach::State("dns".into())],
        ),
        (
            "",
            "run \"b\" {\n  backend \"s3\" {\n    bucket = \"acme-tfstate\"\n  }\n}\n",
            &[Reach::Backend("s3".into())],
        ),
        // One name for two providers.
        (
            "terraform {\n  required_providers {\n    aws = { source = \"acme/aws\" }\n  }\n}\n",
            "",
            &[provider("aws")],
        ),
    ];
    for (code, test, expected) in cases {
        let made = Made::new(&[
            ("main.tf", CODE),
            ("more.tf", code),
            ("net.tftest.hcl", &format!("{mock}{test}{RUN}")),
        ]);
        assert_eq!(made.reaches(), expected.iter().cloned().collect(), "{code}{test}");
    }
}

#[test]
fn a_mock_is_the_one_of_its_name() {
    let fake = "mock_provider \"aws\" {\n  alias = \"fake\"\n}\n";
    assert_eq!(reach(CODE, &format!("{fake}{RUN}")), [provider("aws")].into());
    let given = "run \"a\" {\n  providers = {\n    aws = aws.fake\n  }\n}\n";
    assert_eq!(reach(CODE, &format!("{fake}{given}")), [].into());
    // Only that run has it so.
    assert_eq!(reach(CODE, &format!("{fake}{given}{RUN}")), [provider("aws")].into());
    let eu = "provider \"aws\" {\n  alias = \"eu\"\n}\n";
    let both = "mock_provider \"aws\" {}\nmock_provider \"aws\" {\n  alias = \"eu\"\n}\n";
    assert_eq!(reach(&format!("{CODE}{eu}"), &format!("{both}{RUN}")), [].into());
    // Its own way to call the provider.
    let named = "terraform {\n  required_providers {\n    amazon = { source = \"hashicorp/aws\" }\n  }\n}\n\
                 resource \"aws_vpc\" \"acme\" {\n  provider = amazon\n}\n";
    let mock = format!("mock_provider \"amazon\" {{}}\n{RUN}");
    assert_eq!(reach(named, &mock), [provider("aws")].into(), "more than there is, never less");
    // How many tofu makes of it isn't known.
    let many = "mock_provider \"aws\" {\n  for_each = var.regions\n}\n";
    assert_eq!(reach(CODE, &format!("{many}{RUN}")), [provider("aws")].into());
}

#[test]
fn the_state_of_another_root_may_be_made_up() {
    let code = "data \"terraform_remote_state\" \"dns\" {\n  backend = \"s3\"\n}\n";
    let test = "override_data {\n  target = data.terraform_remote_state.dns\n  values = {}\n}\n";
    assert_eq!(reach(code, &format!("{test}{RUN}")), [].into());
    let other = test.replace("dns", "net");
    assert_eq!(reach(code, &format!("{other}{RUN}")), [Reach::State("dns".into())].into());
}

/// Nothing of it can be left out of the answer.
#[test]
fn what_cant_be_read_counts_as_real() {
    let mock = &*format!("mock_provider \"aws\" {{}}\n{RUN}");
    let large = &*format!("# {}\n", "x".repeat(300 << 10));
    let cases: [(&str, &str); 14] = [
        ("more.tf", "resource \"aws_vpc\" \"acme\" {\n"),
        ("more.tf", "resource \"${var.kind}\" \"acme\" {}\n"),
        ("more.tf", "resource \"aws_vpc\" \"acme\" {\n  provider = var.eu ? aws.eu : aws\n}\n"),
        ("more.tf", "module \"net\" {\n  source = var.source\n}\n"),
        (
            "more.tf",
            "terraform {\n  required_providers {\n    aws = { source = var.aws }\n  }\n}\n",
        ),
        ("more.tf", large),
        // Two fields of one name are one for some readers and two for others.
        ("more.tf.json", "{}"),
        ("tests/b.tftest.json", "{}"),
        ("tests/b.tftest.hcl", large),
        ("tests/b.tftest.hcl", "mock_provider \"aws\" {}\nrun \"a\" {\n"),
        ("tests/b.tftest.hcl", "mock_provider \"aws\" {\n  alias = var.alias\n}\n"),
        // A block that came after this was written.
        ("more.tf", "launch \"acme\" {}\n"),
        ("tests/b.tftest.hcl", "mock_provider \"aws\" {}\nlaunch \"acme\" {}\n"),
        ("tests/b.tftest.hcl", "mock_provider \"aws\" {}\nrun \"a\" {\n  launch {}\n}\n"),
    ];
    for (path, text) in cases {
        let made = Made::new(&[("main.tf", CODE), ("net.tftest.hcl", mock), (path, text)]);
        assert_eq!(made.reaches(), [unread(path)].into(), "{path}: {text:.80}");
    }
    let made = Made::new(&[("main.tf", CODE), ("net.tftest.hcl", mock), ("tests", "no folder")]);
    assert_eq!(made.reaches(), [unread("tests")].into());
    let bytes = Made::new(&[("main.tf", CODE)]);
    fs::write(bytes.root().join("net.tftest.hcl"), b"mock_provider \"aws\" {}\n# \xff\n").unwrap();
    assert_eq!(bytes.reaches(), [unread("net.tftest.hcl")].into());
}

#[test]
fn modules_are_read_where_init_put_them() {
    let code = &*format!("{CODE}module \"dns\" {{\n  source = \"globex/dns/aws\"\n}}\n");
    let mock = &*format!("mock_provider \"aws\" {{}}\n{RUN}");
    let setup =
        &*format!("{mock}run \"setup\" {{\n  module {{\n    source = \"./setup\"\n  }}\n}}\n");
    let manifest = r#"{"Modules":[
        {"Key":"","Source":"","Dir":"."},
        {"Key":"dns","Source":"registry.terraform.io/globex/dns/aws","Version":"1.0.0",
         "Dir":".terraform/modules/dns"},
        {"Key":"test.tests.setup.setup","Source":"./setup","Dir":"setup"}]}"#;
    let made = Made::new(&[
        ("main.tf", code),
        (".terraform/modules/modules.json", manifest),
        (".terraform/modules/dns/main.tf", "resource \"tls_private_key\" \"acme\" {}\n"),
        ("setup/main.tf", "resource \"random_pet\" \"acme\" {}\n"),
        ("tests/net.tftest.hcl", mock),
        ("tests/setup.tftest.hcl", setup),
    ]);
    // Only the file that has it runs what is set up for it.
    assert_eq!(
        made.files(),
        [
            ("tests/net.tftest.hcl".into(), [provider("tls")].into()),
            ("tests/setup.tftest.hcl".into(), [provider("random"), provider("tls")].into()),
        ]
    );
    let only = made.open().tests(&made.root(), Some("tests/net.tftest.hcl")).unwrap();
    assert_eq!((only.files.len(), only.reaches()), (1, [provider("tls")].into()));
    let none = made.open().tests(&made.root(), Some("tests/no.tftest.hcl")).unwrap();
    assert!(none.files.is_empty());

    // A provider of a module's own is no one's to take the place of.
    made.write(".terraform/modules/dns/main.tf", "provider \"aws\" {}\n");
    made.write("setup/main.tf", "");
    assert_eq!(made.reaches(), [provider("aws")].into());
    // The same name, and another provider than the root's.
    let other = "terraform {\n  required_providers {\n    aws = { source = \"acme/aws\" }\n  }\n}\n\
                 resource \"aws_vpc\" \"acme\" {}\n";
    made.write(".terraform/modules/dns/main.tf", other);
    assert_eq!(made.reaches(), [provider("aws")].into());
    made.write("main.tf", "module \"dns\" {\n  source = \"globex/dns/aws\"\n}\n");
    assert_eq!(made.reaches(), [provider("aws")].into(), "to the tests it is hashicorp's");

    made.write(".terraform/modules/dns/main.tf", "");
    assert_eq!(made.reaches(), [].into());
    let outside = made.folder.path().join("home");
    let outside = outside.to_str().unwrap().replace('\\', "/");
    for (manifest, path) in [
        (
            manifest.replace("\"Dir\":\"setup\"", "\"dir\":\"setup\""),
            ".terraform/modules/modules.json",
        ),
        (manifest.replace("\"Dir\":\"setup\"", "\"Dir\":\"\""), ".terraform/modules/modules.json"),
        ("{".to_owned(), ".terraform/modules/modules.json"),
        (manifest.replace("\"Dir\":\"setup\"", "\"Dir\":\"../../home\""), "../../home"),
        (manifest.replace("\"Dir\":\"setup\"", &format!("\"Dir\":\"{outside}\"")), &outside),
        (manifest.replace("\"Dir\":\"setup\"", "\"Dir\":\"gone\""), "gone"),
    ] {
        made.write(".terraform/modules/modules.json", &manifest);
        assert_eq!(made.reaches(), [unread(path)].into(), "{manifest}");
    }
}

#[test]
fn which_files_are_tests() {
    let made = Made::new(&[
        ("main.tf", CODE),
        ("b.tftest.hcl", ""),
        (".hidden.tftest.hcl", ""),
        ("tests/a.tftest.hcl", ""),
        ("tests/.hidden.tftest.hcl", ""),
        ("tests/deeper/c.tftest.hcl", ""),
        ("tests/README.md", ""),
        ("other/d.tftest.hcl", ""),
        ("e.tofutest.hcl", ""),
    ]);
    let files: Vec<String> = made.files().into_iter().map(|file| file.0).collect();
    let expected =
        ["b.tftest.hcl", "e.tofutest.hcl", "tests/.hidden.tftest.hcl", "tests/a.tftest.hcl"];
    assert_eq!(files, expected);
    assert_eq!(made.open().tests(&made.folder.path().join("home"), None), None);
    let none = Made::new(&[("main.tf", CODE)]);
    assert_eq!((none.files(), none.reaches()), (vec![], [].into()));
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_checkout_isnt_read() {
    use std::os::unix::fs::symlink;
    let mock = format!("mock_provider \"aws\" {{}}\n{RUN}");
    for (from, to) in
        [("net.tftest.hcl", "theirs.hcl"), ("tests", "theirs"), ("more.tf", "theirs.tf")]
    {
        let made = Made::new(&[("main.tf", CODE), ("a.tftest.hcl", &mock)]);
        let home = made.folder.path().join("home");
        fs::write(home.join("theirs.hcl"), &mock).unwrap();
        fs::write(home.join("theirs.tf"), "").unwrap();
        fs::create_dir(home.join("theirs")).unwrap();
        symlink(home.join(to), made.root().join(from)).unwrap();
        assert_eq!(made.reaches(), [unread(from)].into());
    }
}
