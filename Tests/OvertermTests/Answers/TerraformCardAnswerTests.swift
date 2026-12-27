import XCTest

@testable import OvertermCore
@testable import OvertermTerraform

/// What a root's card says of it, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): where its state is, by the backend its files name
/// and the one init wrote down; how its lock file differs from another
/// worktree's; and that it is OpenTofu's. Everything here is made up.
final class TerraformCardAnswerTests: XCTestCase {
    private static let folder = URL(fileURLWithPath: "/work/acme/envs/dev", isDirectory: true)

    private static func backend(_ kind: String, _ settings: String) -> String { "terraform {\n  backend \"\(kind)\" {\n\(settings)\n  }\n}\n" }

    private static func written(_ kind: String, _ config: String) -> String { "{\"version\":3,\"backend\":{\"type\":\"\(kind)\",\"config\":\(config),\"hash\":1}}" }

    /// As JSON says it.
    private static func said(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    func testWhereTheStateIs() {
        let s3 = Self.backend("s3", "    bucket = \"acme-tfstate\"\n    key    = \"net.tfstate\"\n    region = \"eu-west-1\"")
        let http = "address = \"https://ci:made-up-pw@State.acme.test:8443/s/A?token=made-up\""
        var cases: [(config: String, record: String?, workspace: String)] = []
        let configs = [
            "", "terraform {}\n", s3, Self.backend("s3", "bucket = \"acme\""), Self.backend("s3", ""), Self.backend("s3", "bucket = \"acme\"\nkey = var.key"),
            Self.backend("s3", "bucket = \"b\"\nkey = \"k\"\nworkspace_key_prefix = \"p\""), Self.backend("s3", "bucket = \"b\"\nkey = \"k\"\nworkspace_key_prefix = local.p"),
            Self.backend("local", ""), Self.backend("local", "path = \"../acme.tfstate\""), Self.backend("local", "path = \"/state/acme.tfstate\"\nworkspace_dir = \"ws\""),
            Self.backend("gcs", "bucket = \"b\""), Self.backend("gcs", "bucket = \"b\"\nprefix = \"p/q/\""),
            Self.backend("azurerm", "storage_account_name = \"acmesa\"\ncontainer_name = \"tf\"\nkey = \"net\""), Self.backend("azurerm", "storage_account_name = \"acmesa\""),
            Self.backend("kubernetes", "secret_suffix = \"acme\""), Self.backend("kubernetes", "secret_suffix = \"acme\"\nnamespace = \"infra\""),
            Self.backend("http", http), Self.backend("pg", "conn_str = \"postgres://acme:made-up-pw@db/tf\"\nschema_name = \"net\""),
            "terraform {\n  cloud {\n    organization = \"globex\"\n    workspaces {\n      name = \"net\"\n    }\n  }\n}\n",
            "terraform {\n  cloud {\n    organization = \"globex\"\n    workspaces {\n      tags = [\"net\"]\n    }\n  }\n}\n",
            "terraform {\n  backend \"remote\" {\n    organization = \"globex\"\n    workspaces {\n      prefix = \"net-\"\n    }\n  }\n}\n",
            "terraform {\n  cloud {\n    organization = \"globex\"\n  }\n}\n",
        ]
        for config in configs { for workspace in ["default", "stage"] { cases.append((config, nil, workspace)) } }
        // What init wrote down is what terraform reads.
        let same = #"{"bucket":"acme-tfstate","key":"net.tfstate","region":"eu-west-1","profile":null,"use_lockfile":true}"#
        for record in [
            Self.written("s3", same), Self.written("s3", same.replacingOccurrences(of: "net", with: "old")), Self.written("gcs", #"{"bucket":"b"}"#),
            Self.written("s3", #"{"bucket":"acme-tfstate","key":"net.tfstate","region":"eu-west-1","secret_key":"made-up-pw"}"#), "{\"version\":3}",
        ] {
            cases.append((s3, record, "default"))
            cases.append(("", record, "stage"))
        }
        SharedAnswers.check(
            "terraform", "state-place",
            cases.map { one in
                let named = TerraformConfigFacts.read([one.config]).backend
                let record = one.record.flatMap { TerraformInitRecord.backend(from: Data($0.utf8)) }
                let backend = TerraformStateIdentity.effective(config: named, record: record)
                return .init(
                    ["config": one.config, "record": Self.said(one.record), "workspace": one.workspace],
                    [
                        "said": TerraformStateIdentity.summary(of: backend, workspace: one.workspace),
                        "state": Self.said(TerraformStateIdentity.of(backend: backend, workspace: one.workspace, root: Self.folder)?.location),
                        "changed": TerraformStateIdentity.changedSinceInit(config: named, record: record),
                    ])
            })
    }

    func testHowLockFilesDiffer() {
        func lock(_ providers: [(String, String)]) -> String {
            "# This file is maintained automatically by \"terraform init\".\n\n"
                + providers.map { "provider \"\($0.0)\" {\n  version     = \"\($0.1)\"\n  constraints = \"~> 1.0\"\n  hashes = [\n    \"h1:made-up=\",\n  ]\n}\n" }.joined(separator: "\n")
        }
        let aws = "registry.terraform.io/hashicorp/aws"
        let own = lock([(aws, "5.80.0"), ("registry.terraform.io/hashicorp/tls", "4.0.6")])
        let many = lock((1...7).map { ("registry.terraform.io/globex/p\($0)", "\($0).0.0") })
        let several = lock([(aws, "6.2.0"), ("registry.terraform.io/globex/acme", "1.0.0"), ("tf.acme.test/infra/dns", "0.3.0"), ("registry.opentofu.org/opentofu/tls", "4.0.6")])
        let asked: [(here: String?, others: [(String, String?)])] = [
            (own, []), (own, [("main", own)]), (own, [("main", nil)]), (nil, [("main", nil)]), (nil, [("main", "")]), ("", [("main", "")]),
            (own, [("main", lock([(aws, "6.2.0"), ("registry.terraform.io/hashicorp/tls", "4.0.6")]))]), (own, [("main", lock([(aws, "5.80.0")]))]),
            (lock([(aws, "5.80.0")]), [("main", own)]), (own, [("main", several)]), (nil, [("main", own)]), (nil, [("bump-eks", many)]), ("", [("bump-eks", many)]),
            (own, [("main", own), ("bump-eks", many)]), (own, [("main", several), ("bump-eks", many)]), (own, [("main", several), ("a", nil), ("b", many), ("c", "")]),
            (lock([("Registry.Terraform.io/HashiCorp/AWS", "5.80.0")]), [("main", lock([(aws, "5.80.0")]))]),
        ]
        SharedAnswers.check(
            "terraform", "lock-drift",
            asked.map { one in
                let here = one.here.map(TerraformLockDrift.versions(in:))
                let drifts = one.others.compactMap { TerraformLockDrift.drift(here: here, there: $0.1.map(TerraformLockDrift.versions(in:)), worktree: $0.0) }
                return .init(
                    ["here": Self.said(one.here), "others": one.others.map { ["worktree": $0.0, "lock": Self.said($0.1)] as [String: Any] }],
                    Self.said(TerraformLockDrift.summary(drifts)))
            })
    }

    func testARootOfTofus() {
        var cases: [SharedAnswers.Case] = []
        for (name, sign) in [
            (".opentofu-version", TerraformOpenTofu.Sign.pin(file: ".opentofu-version")), (".tool-versions", .pin(file: ".tool-versions")), ("mise.toml", .pin(file: "mise.toml")),
            ("lock", .lockRegistry), ("files", .tofuFiles),
        ] {
            for program in ["terraform", "tofu"] {
                cases.append(.init(["sign": name, "runs": program], TerraformOpenTofu.line(sign, binary: "/usr/local/bin/" + program)))
            }
        }
        SharedAnswers.check("terraform", "tofu", cases)
    }
}
