//! What a folder's files say, and where its state is.

use std::path::Path;

use overterm_terraform::backend::{Backend, DEFAULT, Workspaces, written_down};
use overterm_terraform::config::{Config, installed, is_config, locked};
use proptest::prelude::*;

const SECRET: &str = "acme-hunter2-SECRET";

fn config(text: &str) -> Config {
    Config::read([("main.tf", text.as_bytes())])
}

fn files<const N: usize>(files: [(&str, &str); N]) -> Config {
    Config::read(files.map(|(name, text)| (name, text.as_bytes())))
}

fn backend(text: &str) -> Backend {
    config(&format!("terraform {{\n{text}\n}}\n")).backend.expect("it names one")
}

fn settings(backend: &Backend) -> Vec<(&str, &str)> {
    backend.settings.iter().map(|(name, value)| (*name, &**value)).collect()
}

#[test]
fn only_what_is_known_and_written_out_is_read() {
    let config = config(&format!(
        r#"
terraform {{
  required_version = ">= 1.5, < 2.0"
  backend "s3" {{
    bucket = "acme-tfstate"
    key    = "net.tfstate" # not "{SECRET}"
    region = "eu-west-1"
    use_lockfile = true
    dynamodb_table = var.table
    access_key = "{SECRET}"
    secret_key = "{SECRET}"
    token = "{SECRET}"
    assume_role {{
      external_id = "{SECRET}"
    }}
  }}
}}

variable "db_password" {{
  default = "{SECRET}"
}}

provider "aws" {{
  profile    = "acme-net"
  secret_key = "{SECRET}"
  assume_role {{
    role_arn    = "arn:aws:iam::123456789012:role/acme-deploy"
    external_id = "{SECRET}"
  }}
}}

resource "aws_db_instance" "acme" {{
  password = "{SECRET}"
  provisioner "local-exec" {{
    command = "echo {SECRET}"
  }}
}}
"#
    ));
    let read = config.backend.as_ref().unwrap();
    assert_eq!(
        settings(read),
        [
            ("bucket", "acme-tfstate"),
            ("key", "net.tfstate"),
            ("region", "eu-west-1"),
            ("use_lockfile", "true")
        ]
    );
    assert_eq!(read.unsaid, ["dynamodb_table"], "it is there, and has to be worked out");
    assert_eq!(config.required_version.as_deref(), Some(">= 1.5, < 2.0"));
    assert_eq!(config.providers[0].settings["profile"], "acme-net");
    assert_eq!(
        config.providers[0].settings["role_arn"],
        "arn:aws:iam::123456789012:role/acme-deploy"
    );
    assert_eq!(config.accounts.iter().collect::<Vec<_>>(), ["123456789012"]);
    assert!(config.has_provisioner && config.has_blocks);
    assert!(!format!("{config:?}").contains(SECRET));
}

#[test]
fn providers_types_modules_and_states() {
    let config = config(
        r#"
terraform {
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 5.0"
    }
    random = { source = "hashicorp/random" }
    betteruptime = { source = "BetterStackHQ/better-uptime" }
    tls  = "~> 4.0"
    http = { version = "3.4.0" }
    odd  = { source = var.source }
    terraform = { source = "terraform.io/builtin/terraform" }
  }
}
/* resource "aws_none" "x" {} */
// data "aws_none" "x" {}
data "terraform_remote_state" "net" {
  backend   = "s3"
  workspace = "acme-stage"
  config = {
    bucket : "acme-tfstate", "key" = "net.tfstate"
    secret_key = "acme-hunter2-SECRET"
  }
  defaults = { bucket = "acme-other" }
}
data "terraform_remote_state" "app" {
  backend = "remote"
  config = {
    organization = "globex"
    workspaces = { name = "app" }
  }
}
data "terraform_remote_state" "odd" {
  backend = var.backend
  config  = { for k, v in var.config : k => v }
}
data "local_command" "acme" {}
ephemeral "random_password" "acme" {}
module "net" { source = "../../modules/acme-net" }
module "one" {
  source  = "globex/one/aws"
  version = "1.2.3"
}
module "two" {
  source  = "globex/one/aws"
  version = "2.0.0"
}
module "odd" { source = "${var.source}" }
"#,
    );
    let required = config.required_providers.iter();
    let required: Vec<_> = required.map(|(name, from)| format!("{name}={from}")).collect();
    assert_eq!(
        required,
        [
            "aws=hashicorp/aws",
            "betteruptime=betterstackhq/better-uptime",
            "http=hashicorp/http",
            "random=hashicorp/random",
            "terraform=terraform.io/builtin/terraform",
            "tls=hashicorp/tls",
        ]
    );
    assert_eq!(
        config.types.iter().collect::<Vec<_>>(),
        ["data.local_command", "data.terraform_remote_state", "ephemeral.random_password"]
    );
    let names = ["aws", "betteruptime", "http", "local", "random", "terraform", "tls"];
    assert!(config.provider_names().into_iter().eq(names));

    let [net, app, odd] = &config.remote_states[..] else { panic!("three of them") };
    let read = net.backend.as_ref().unwrap();
    assert_eq!(settings(read), [("bucket", "acme-tfstate"), ("key", "net.tfstate")]);
    assert_eq!(net.workspace.as_deref(), Some("acme-stage"));
    let app = app.backend.as_ref().unwrap();
    assert_eq!(app.workspaces, Workspaces::One("app".into()));
    assert_eq!(app.summary(DEFAULT), "remote · globex/app");
    assert_eq!(odd.backend, None);

    let modules = config.modules.iter().map(|one| (&*one.name, one.version.as_deref()));
    let expected = [("net", None), ("one", Some("1.2.3")), ("two", Some("2.0.0"))];
    assert!(modules.eq(expected));
}

/// What isn't may have something in it that Terraform sees and nobody here.
#[test]
fn what_is_well_written_is_understood_to_its_end() {
    let text = r##"
variable "ports" {
  type    = map(object({ from = number, to = optional(number, 80) }))
  default = { 80 = { from = 80 }, "443" : { from = 443 }, }
  validation {
    condition     = alltrue([for name, port in var.ports : port.from > 0 && port.from < 65536])
    error_message = "A port of ${var.name} isn't one: %{ for p in var.ports ~}${p.from} %{ endfor ~}"
  }
}
locals {
  is_eu = (
    var.region == "eu-west-1"
    || var.region == "eu-west-3" // Paris
  )
  size  = local.is_eu ? "t3.micro" : lookup({ a = "b" }, "a", "c")
  names = [
    for one in var.names : # a comment
    upper(one) if one != ""
  ]
  tags   = merge(var.tags, { (var.key) = "acme", "a/b" = 1, })
  arn    = provider::aws::arn_parse(aws_vpc.acme[0].arn).account_id
  all    = aws_vpc.acme[*].id
  first  = aws_vpc.acme.0.id
  minus  = -1 * !true ? 1.5e3 : 0
  escape = "\"{\\\" $${not} %%{this} \u00e9"
  policy = jsonencode({
    Statement = [{ Effect = "Allow", Action = ["s3:*"] }]
  })
  özel  = <<-EOT
    { "a": [ ${join(",", [for x in var.x : "${x}"])}
  EOT
  script = templatestring(<<EOF
#!/bin/sh
echo "{
EOF
  , { a = 1 })
}
resource aws_vpc "acme" {
  for_each = toset(["a", "b"])
  provider = aws.eu
  dynamic "ingress" {
    for_each = var.ports
    content { from_port = ingress.value.from }
  }
  lifecycle { ignore_changes = [tags["a"], tags] }
  timeouts {}
}
/* one */ output "id" { value = aws_vpc.acme["a"].id } # two
moved {
  from = aws_vpc.old
  to   = aws_vpc.acme["a"]
}
check "up" {
  data "http" "acme" { url = "https://acme.test/#{" }
  assert {
    condition     = data.http.acme.status_code == 200
    error_message = "It is down."
  }
}"##;
    for text in [text.to_owned(), text.replace('\n', "\r\n"), format!("\u{FEFF}{text}")] {
        let config = config(&text);
        assert_eq!((config.unread, config.half_read), (vec![], vec![]));
        assert!(config.types.iter().eq(["aws_vpc", "data.http"]));
        assert!(config.chosen_providers.iter().eq(["aws"]));
    }
    for odd in [
        "resource \"aws_vpc\" \"acme\" {\n",
        "resource \"${x}\" \"acme\" {}\n",
        "resource \"aws_vpc\" \"acme\" {\n  a = foo(\n}\n",
        "locals {\n  a = <<EOF\n}\n",
        "}\nresource \"aws_vpc\" \"acme\" {}\n",
        "resource \"aws_vpc\" \"acme\"\n{\n}\n",
        "resource \"aws_vpc\" \"acme\" {\n  provider = var.which[0]\n}\n",
        "module \"net\" {\n  source = \"${path.module}/net\"\n}\n",
        "provider \"aws\" {\n  alias = var.alias\n}\n",
    ] {
        assert_eq!(config(odd).half_read, ["main.tf"], "{odd}");
    }
}

#[test]
fn a_backend_is_found_whatever_stands_before_it() {
    let backend = "terraform {\n  backend \"gcs\" {\n    bucket = \"acme\"\n  }\n}\n";
    let before = [
        "x = <<EOF\n terraform { ${\"}\"} EOF\n  EOF\n",
        "locals {\n  p = <<-EOT\n    { \"Statement\": [ { \"Effect\": \"Allow\" } }\n    EOT\n}\n",
        "locals { a = \"${join(\"-\", [\"a\", \"}\"])}\" }\n",
        "locals {\n  a = \"$${not a template\"\n  b = \"%%{nor this\"\n}\n",
        "locals {\n  a = 1 << 2\n  b = file(<<X\n}\nX\n)\n}\n",
        "# { \" /*\n// <<EOF\n/* { \" */\n",
        "locals {\n  never = \"closed\n}\n",
        "a = { for k, v in x : k => { b = v } }\n",
        "} ] ) , ; \"x\" = 1\n",
        "resource \"${x}\" \"y\" { a = 1 }\n",
        "\u{FEFF}",
        "é = 1\n",
    ];
    for before in before {
        for text in
            [format!("{before}{backend}"), format!("{before}{backend}").replace('\n', "\r\n")]
        {
            let read = config(&text).backend;
            assert_eq!(read.map(|one| one.kind).as_deref(), Some("gcs"), "{text}");
        }
    }
    // And none where it is only talked of.
    for text in [
        format!("/*\n{backend}*/"),
        format!("x = <<EOF\n{backend}EOF\n"),
        format!("module \"x\" {{\n{backend}}}\n"),
        backend.replace("terraform", "terraform \"x\" {}\nother"),
    ] {
        assert_eq!(config(&text).backend, None, "{text}");
    }
}

#[test]
fn the_other_way_to_write_it_says_the_same() {
    let config = files([(
        "main.tf.json",
        r#"{
          "//": "acme-hunter2-SECRET",
          "terraform": [{
            "required_version": "~> 1.9",
            "backend": {"s3": {"bucket": "acme-tfstate", "key": "a", "region": "${var.r}",
                               "secret_key": "acme-hunter2-SECRET"}},
            "required_providers": {"aws": {"source": "hashicorp/aws"}, "tls": "~> 4.0"}
          }],
          "provider": {"aws": [{"profile": "one"}, {"profile": "two"}]},
          "resource": {"aws_instance": {"a": {"provisioner": [{"local-exec": {"command": "date"}}]}}},
          "data": [{"terraform_remote_state": {"net": {"backend": "local",
                                                      "config": {"path": "../net.tfstate"}}}}],
          "module": {"net": {"source": "./net"}}
        }"#,
    )]);
    assert_eq!(config.unread, [""; 0]);
    let read = config.backend.as_ref().unwrap();
    assert_eq!(settings(read), [("bucket", "acme-tfstate"), ("key", "a")]);
    assert_eq!(config.required_version.as_deref(), Some("~> 1.9"));
    assert_eq!(config.required_providers.len(), 2);
    assert_eq!(config.providers[1].settings["profile"], "two");
    assert!(config.has_provisioner);
    assert_eq!(
        config.remote_states[0].backend.as_ref().unwrap().settings["path"],
        "../net.tfstate"
    );
    assert_eq!(config.modules[0].source, "./net");
    assert!(!format!("{config:?}").contains(SECRET));

    let odd = files([("a.tf.json", "{"), ("b.tf.json", "[]"), ("c.tf", "")]);
    assert_eq!(odd.unread, ["a.tf.json"], "what can't be read may have named a backend");
}

#[test]
fn files_are_read_in_terraforms_order() {
    let named = |kind| format!("terraform {{\n  backend \"{kind}\" {{}}\n}}\n");
    let kind = |config: Config| config.backend.unwrap().kind;
    // An override is read last, whatever its name begins with.
    let config = files([("a_override.tf", &named("local")), ("main.tf", &named("s3"))]);
    assert_eq!(kind(config), "local");
    // tofu reads its own file instead of the one beside it.
    let config = files([("main.tf", &named("s3")), ("main.tofu", "")]);
    assert_eq!(config.backend, None);
    let config = files([("z.tf", &named("s3")), ("main.tofu", &named("gcs"))]);
    assert_eq!(kind(config), "s3");
    for (name, is_one) in [
        ("main.tf", true),
        ("main.tofu.json", true),
        (".#main.tf", false),
        ("main.tf~", false),
        ("a.tftest.hcl", false),
        ("a.tfvars", false),
    ] {
        assert_eq!(is_config(name), is_one, "{name}");
    }
    let versions = "terraform {\n  required_version = \"";
    let config = files([
        ("a.tf", &format!("{versions}>= 1.5\"\n}}")),
        ("b.tf", &format!("{versions}< 2.0\"\n}}")),
    ]);
    assert_eq!(config.required_version.as_deref(), Some(">= 1.5, < 2.0"), "both count");
}

#[test]
fn an_address_loses_who_signs_in_to_it() {
    let http =
        |address| backend(&format!("  backend \"http\" {{\n    address = \"{address}\"\n  }}"));
    for address in [
        "https://ci:glpat-SECRET@state.acme.test/s/acme",
        "https://glpat-SECRET@state.acme.test/s/acme?token=glpat-SECRET#glpat-SECRET",
        "https://ci:p@glpat-SECRET@state.acme.test/s/acme",
    ] {
        assert_eq!(http(address).settings["address"], "https://state.acme.test/s/acme");
    }
    assert!(http("ci:glpat-SECRET@state.acme.test/s").settings.is_empty(), "none to Terraform");

    let module = |source| config(&format!("module \"net\" {{\n  source = \"{source}\"\n}}\n"));
    let sources = [
        ("git::https://ci:glpat-SECRET@git.acme.test/net.git?ref=v1.2.0", "?ref=v1.2.0"),
        ("git::ssh://git@git.acme.test/net.git?sshkey=SECRET&ref=v1", "?sshkey=••••••&ref=v1"),
        ("s3::https://s3.acme.test/net.zip?aws_access_key_secret=SECRET", "secret=••••••"),
    ];
    for (source, end) in sources {
        let read = &module(source).modules[0].source;
        assert!(read.ends_with(end) && !read.contains("SECRET"), "{read}");
    }
}

#[test]
fn what_init_wrote_down_is_read_by_name() {
    let json = format!(
        r#"{{"version":3,"terraform_version":"1.17.1","backend":{{"type":"http","config":{{
          "address":"http://ci:{SECRET}@127.0.0.1:8080/state/acme","username":"acme",
          "password":"{SECRET}","lock_address":"http://127.0.0.1:8080/lock","namespace":null,
          "skip_cert_verification":false}},"hash":1}}}}"#
    );
    let read = written_down(json.as_bytes()).unwrap().unwrap();
    assert_eq!(read.kind, "http");
    assert_eq!(settings(&read), [("address", "http://127.0.0.1:8080/state/acme")]);
    assert!(!format!("{read:?}").contains(SECRET));

    let cloud = |workspaces: &str| {
        let json = format!(
            r#"{{"backend":{{"type":"cloud","config":{{"organization":"globex","token":"{SECRET}",
               "workspaces":{workspaces}}}}}}}"#
        );
        written_down(json.as_bytes()).unwrap().unwrap().workspaces
    };
    assert_eq!(cloud(r#"{"name":"net","tags":null}"#), Workspaces::One("net".into()));
    assert_eq!(cloud(r#"[{"name":null,"prefix":"net-"}]"#), Workspaces::Prefix("net-".into()));
    assert_eq!(cloud(r#"{"name":null,"tags":["net"]}"#), Workspaces::Tags);
    assert_eq!(cloud(r#"{"name":null,"tags":null}"#), Workspaces::Unsaid);
    assert_eq!(cloud("null"), Workspaces::Unsaid);

    assert_eq!(written_down(b"{\"version\":3}"), Ok(None));
    let error = written_down(format!("{{\"backend\":\"{SECRET}\"}}").as_bytes()).unwrap_err();
    assert!(!format!("{error} {error:?}").contains(SECRET));
}

#[test]
fn a_lock_file_and_the_modules_that_were_installed() {
    let lock = r#"
# This file is maintained automatically by "terraform init".
provider "registry.terraform.io/hashicorp/aws" {
  version     = "5.80.0"
  constraints = "~> 5.0"
  hashes = [
    "h1:acme=",
  ]
}
provider "registry.opentofu.org/BetterStackHQ/better-uptime" { version = "0.3.1" }
provider "odd" {}
"#;
    for text in [lock.to_owned(), lock.replace('\n', "\r\n")] {
        let read = locked(&text);
        let said: Vec<_> =
            read.iter().map(|one| (one.provider.to_string(), one.version.as_deref())).collect();
        let expected = [
            ("registry.terraform.io/hashicorp/aws".into(), Some("5.80.0")),
            ("registry.opentofu.org/betterstackhq/better-uptime".into(), Some("0.3.1")),
        ];
        assert_eq!(said, expected);
    }
    let required = |source| {
        let body = format!("required_providers {{ one = {{ source = \"{source}\" }} }}");
        config(&format!("terraform {{\n{body}\n}}\n")).unlocked(&locked(lock)).len()
    };
    assert_eq!(required("hashicorp/aws"), 0);
    assert_eq!(required("BetterStackHQ/better-uptime"), 0, "whichever registry it came from");
    assert_eq!(required("terraform.io/builtin/terraform"), 0);
    assert_eq!(required("hashicorp/tls"), 1);
    assert_eq!(required("registry.acme.test/hashicorp/aws"), 1, "another registry's");

    let manifest = br#"{"Modules":[{"Key":"","Source":"","Dir":"."},
        {"Key":"app.net","Source":"../net","Version":"1.0.0","Dir":"../../modules/net"}]}"#;
    let read = installed(manifest).unwrap();
    assert_eq!(read.len(), 1, "the root itself isn't one");
    assert_eq!(
        (&*read[0].folder, &*read[0].address()),
        ("../../modules/net", "module.app.module.net")
    );
    assert!(installed(b"{}").is_err());
}

/// By whichever path the root was found.
#[cfg(windows)]
#[test]
fn a_local_state_is_the_same_by_both_paths_of_windows() {
    let local = backend("backend \"local\" {\n path = \"../acme.tfstate\"\n}");
    for workspace in [DEFAULT, "stage"] {
        let at = |root: &str| local.identity(workspace, Path::new(root)).unwrap();
        assert_eq!(at(r"\\?\C:\work\acme\dev"), at(r"c:\work\acme\dev"));
        assert_eq!(at(r"\\?\UNC\files\acme\dev"), at(r"\\files\acme\dev"));
    }
}

#[test]
fn a_state_is_the_same_wherever_it_is_read_from() {
    let root = Path::new("/work/acme-infra/envs/dev");
    let at = |text: &str, workspace| {
        let backend = backend(text);
        backend.identity(workspace, root).map(|one| one.location)
    };
    let local = "backend \"local\" {\n path = \"../acme.tfstate\"\n}";
    let is = |found: Option<String>, path: &str| {
        // By its parts: the separators are the system's.
        assert_eq!(Path::new(&found.unwrap()), Path::new(path));
    };
    is(at(local, DEFAULT), "/work/acme-infra/envs/acme.tfstate");
    is(at(local, "stage"), "/work/acme-infra/envs/dev/terraform.tfstate.d/stage/terraform.tfstate");

    let cases = [
        ("backend \"s3\" {\n bucket = \"b\"\n key = \"k\"\n}", "b/k", "b/env:/ws/k"),
        (
            "backend \"s3\" {\n bucket = \"b\"\n key = \"k\"\n workspace_key_prefix = \"p\"\n}",
            "b/k",
            "b/p/ws/k",
        ),
        ("backend \"gcs\" {\n bucket = \"b\"\n}", "b/default.tfstate", "b/ws.tfstate"),
        (
            "backend \"gcs\" {\n bucket = \"b\"\n prefix = \"p/\"\n}",
            "b/p/default.tfstate",
            "b/p/ws.tfstate",
        ),
        (
            "backend \"azurerm\" {\n storage_account_name = \"a\"\n container_name = \"c\"\n \
             key = \"k\"\n}",
            "a/c/k",
            "a/c/kenv:ws",
        ),
        (
            "backend \"kubernetes\" {\n secret_suffix = \"s\"\n namespace = \"n\"\n}",
            "n/tfstate-default-s",
            "n/tfstate-ws-s",
        ),
        (
            "backend \"http\" {\n address = \"https://u:p@State.acme.test:8443/s/A?x=1\"\n}",
            "state.acme.test:8443/s/A",
            "state.acme.test:8443/s/A",
        ),
        ("cloud {\n organization = \"o\"\n workspaces {\n name = \"n\"\n }\n}", "o/n", "o/n"),
        (
            "backend \"remote\" {\n organization = \"o\"\n workspaces {\n prefix = \"n-\"\n }\n}",
            "o/n-default",
            "o/n-ws",
        ),
        (
            "cloud {\n organization = \"o\"\n workspaces {\n tags = [\"t\"]\n }\n}",
            "o/default",
            "o/ws",
        ),
    ];
    for (text, default, named) in cases {
        assert_eq!(at(text, DEFAULT).as_deref(), Some(default), "{text}");
        assert_eq!(at(text, "ws").as_deref(), Some(named), "{text}");
    }
    for unsaid in [
        "backend \"s3\" {\n bucket = \"b\"\n}",
        "backend \"s3\" {\n bucket = \"b\"\n key = \"\"\n}",
        "backend \"pg\" {\n conn_str = \"postgres://u:p@h/db\"\n schema_name = \"s\"\n}",
        "cloud {\n organization = \"o\"\n}",
        "backend \"local\" {\n path = var.state\n}",
        "backend \"s3\" {\n bucket = \"b\"\n key = \"k\"\n workspace_key_prefix = local.p\n}",
        "state_store \"aws_s3\" {\n bucket = \"b\"\n key = \"k\"\n}",
    ] {
        assert_eq!(at(unsaid, DEFAULT), None, "{unsaid}");
    }
}

/// Every S3 that isn't Amazon's has a bucket of the same name.
#[test]
fn a_bucket_is_another_on_another_server() {
    const BUCKET: &str = "bucket = \"b\"\n key = \"k\"\n";
    let root = Path::new("/work/acme-infra");
    let s3 = |more: &str| backend(&format!("backend \"s3\" {{\n{BUCKET}{more}\n}}"));
    let at = |more: &str| s3(more).identity(DEFAULT, root).map(|one| one.location);
    let one = |endpoint: &str| at(&format!("endpoint = \"{endpoint}\""));
    let now = |endpoint: &str| at(&format!("endpoints = {{ s3 = \"{endpoint}\" }}"));

    let minio = Some("minio.acme.test:9000/b/k");
    for endpoint in [
        "http://minio.acme.test:9000",
        "http://MinIO.acme.test:9000/",
        &format!("http://ci:{SECRET}@minio.acme.test:9000/?token={SECRET}"),
    ] {
        assert_eq!(one(endpoint).as_deref(), minio);
        assert_eq!(now(endpoint).as_deref(), minio);
    }
    assert_ne!(one("http://minio.acme.test:9001").as_deref(), minio);
    for endpoint in ["https://s3.acme.test", "https://s3.acme.test:443", "http://s3.acme.test:80"] {
        assert_eq!(one(endpoint).as_deref(), Some("s3.acme.test/b/k"), "{endpoint}");
    }
    assert_eq!(one("https://acme.test:443/s3/").as_deref(), Some("acme.test/s3/b/k"));

    // A bucket of Amazon's is the same one by each of its addresses.
    for endpoint in [
        "https://s3.eu-west-1.amazonaws.com",
        "https://bucket.vpce-1.s3.eu-west-1.vpce.amazonaws.com:443/",
        "https://s3.cn-north-1.amazonaws.com.cn",
        "https://s3.dualstack.eu-west-1.api.aws",
    ] {
        assert_eq!(one(endpoint), at(""), "{endpoint}");
    }
    assert_ne!(one("https://s3.amazonaws.com.acme.test"), at(""), "that is somebody else's");
    assert_eq!(at("endpoints = { sts = \"https://sts.acme.test\" }"), at(""));

    // It has to be worked out, or is no address.
    for unsaid in ["endpoint = var.s3", "endpoints = var.all", "endpoints = { s3 = var.s3 }"] {
        assert_eq!(at(unsaid), None, "{unsaid}");
    }
    assert_eq!(one("minio.acme.test:9000"), None);

    // As `init` writes it down.
    let written = |more: &str| {
        let config = format!(r#"{{"bucket":"b","key":"k","region":null,{more}}}"#);
        let json = format!(r#"{{"backend":{{"type":"s3","config":{config}}}}}"#);
        written_down(json.as_bytes()).unwrap().unwrap()
    };
    let by_service =
        r#""endpoint":null,"endpoints":{"dynamodb":null,"s3":"http://minio.acme.test:9000"}"#;
    for (more, location) in [
        (by_service, minio),
        (r#""endpoint":"http://minio.acme.test:9000","endpoints":null"#, minio),
        (r#""endpoint":null,"endpoints":{"dynamodb":null,"s3":null}"#, Some("b/k")),
        (r#""endpoint":null,"endpoints":null"#, Some("b/k")),
        // A list with one in it, from some versions.
        (r#""endpoints":[{"dynamodb":null,"s3":"http://minio.acme.test:9000"}]"#, minio),
        (r#""endpoints":[{"dynamodb":null,"s3":null}]"#, Some("b/k")),
        (r#""endpoints":[]"#, Some("b/k")),
    ] {
        let found = written(more).identity(DEFAULT, root).map(|one| one.location);
        assert_eq!(found.as_deref(), location, "{more}");
    }
    let moved = s3("endpoints = { s3 = \"http://minio.acme.test:9001\" }");
    assert!(moved.has_changed_since(&written(by_service)));
    assert_eq!(written(by_service).summary(DEFAULT), "s3 · minio.acme.test:9000/b/k");
}

#[test]
fn a_backend_is_said_on_one_line() {
    let said = |text| backend(text).summary(DEFAULT);
    let s3 =
        "backend \"s3\" {\n bucket = \"acme\"\n key = \"net.tfstate\"\n region = \"eu-west-1\"\n}";
    assert_eq!(said(s3), "s3 · acme/net.tfstate · eu-west-1");
    assert_eq!(Backend::new("local").summary(DEFAULT), "local · terraform.tfstate");
    let named = "local · terraform.tfstate.d/stage/terraform.tfstate";
    assert_eq!(Backend::new("local").summary("stage"), named);
    assert_eq!(said("backend \"pg\" {\n conn_str = \"x\"\n}"), "pg");
    let odd = "backend \"s3\" {\n bucket = \"a\\u202eb\\nc\"\n}";
    assert_eq!(said(odd), "s3 · a\\u{202E}b\\u{000A}c");
}

#[test]
fn another_backend_than_init_saw_is_told() {
    let one = "backend \"s3\" {\n bucket = \"b\"\n key = \"a\"\n use_lockfile = true\n}";
    let init = backend(&one.replace("true", "false"));
    assert!(!backend(one).has_changed_since(&init), "how it is locked moves nothing");
    let mut more = init.clone();
    more.settings.insert("region", "eu-west-1".into());
    assert!(!backend(one).has_changed_since(&more), "given to init alone");
    assert!(more.has_changed_since(&init), "nothing that init has seen");
    assert!(backend(&one.replace("\"a\"", "\"z\"")).has_changed_since(&init));
    assert!(Backend::new("local").has_changed_since(&init));
    let cloud = |name| backend(&format!("cloud {{\n workspaces {{\n name = \"{name}\"\n }}\n}}"));
    assert!(cloud("net-prod").has_changed_since(&cloud("net-dev")));
}

#[test]
fn a_file_of_nothing_but_beginnings_is_read_in_time() {
    let started = std::time::Instant::now();
    for one in
        ["{", "\"${", "<<a", "<<a\n", "a{", "a={", "${", "/*", "$", "(", "a \"", "arn:aws:", "\\"]
    {
        for before in ["", "x = \"", "x = <<EOF\n", "x = "] {
            let text = before.to_owned() + &one.repeat((256 << 10) / one.len());
            assert_eq!(config(&text).backend, None);
        }
    }
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

#[test]
fn a_letter_of_several_bytes_ends_nothing() {
    for text in [
        "<<backend\né",
        "a = <<é\n\u{301}\né\né",
        "a = \"\\é\"",
        "é = <<-E\n é\n E",
        "a = \"é",
        "EOF\"é",
    ] {
        let config = config(&format!("{text}\nterraform {{\n  cloud {{}}\n}}\n"));
        assert_eq!(config.backend.is_some(), !text.contains("backend"), "{text:?}");
    }
}

proptest! {
    #[test]
    fn nothing_stops_it(text in "([ab={}\\[\\]()\"$%\\\\/*#,:\n\r]|<<|EOF|é|\u{301}|backend|terraform)*") {
        config(&text);
        locked(&text);
    }

    /// Where a block is closed, what comes after it is read.
    #[test]
    fn a_whole_block_hides_nothing(text in "[a-z0-9 \"${}%#*/\\\\<]*") {
        let quoted: String = text.chars().filter(|letter| !"\"\\$%".contains(*letter)).collect();
        let all = format!("locals {{\n  a = \"{quoted}\"\n}}\nterraform {{\n  cloud {{}}\n}}\n");
        prop_assert!(config(&all).backend.is_some());
    }
}

/// Whoever asks whose credentials a provider has is told that there is an answer, and that it
/// isn't here.
#[test]
fn a_provider_says_what_it_leaves_to_terraform() {
    let text = "provider \"aws\" {\n  profile = var.profile\n  region = \"eu-1\"\n  \
                max_retries = var.retries\n  assume_role {\n    role_arn = local.role\n  }\n}\n";
    let config = Config::read([("main.tf", text.as_bytes())]);
    let provider = &config.providers[0];
    assert_eq!(provider.unsaid, ["profile", "role_arn"]);
    assert_eq!(provider.settings.keys().collect::<Vec<_>>(), [&"region"]);
}
