import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes
@testable import OvertermTerraform

/// What makes a root production, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): the person's pattern, accounts, Kubernetes contexts and
/// a class by hand, against all that a root names. The answer is the reason the
/// card gives, null for a root that isn't production. The first of `backends` is
/// the one `init` wrote down, and the state is that one's; `states` are backends
/// whose states are production already, `roots` the paths of `terraform.roots`
/// set to production. Every name is made up.
final class TerraformAnswerTests: XCTestCase {
    private static let pattern = #"(^|[-_/.])(prod|prd|production|live)\d*([-_/.]|$)"#

    private func reason(_ input: [String: Any]) -> Any {
        func texts(_ key: String) -> [String] { input[key] as? [String] ?? [] }
        func backends(_ key: String) -> [TerraformConfigFacts.Backend] {
            (input[key] as? [[String: Any]] ?? []).map {
                .init(
                    type: $0["type"] as? String ?? "local", settings: $0["settings"] as? [String: String] ?? [:],
                    workspaceName: $0["workspace"] as? String, workspacePrefix: $0["prefix"] as? String)
            }
        }
        let own = backends("backends")
        let path = input["path"] as? String ?? ""
        let workspace = input["workspace"] as? String ?? "default"
        func state(_ backend: TerraformConfigFacts.Backend) -> TerraformStateIdentity? {
            .of(backend: backend, workspace: workspace, root: URL(fileURLWithPath: "/work/acme/" + path))
        }
        var config = TerraformConfigFacts()
        config.providers = (input["providers"] as? [[String: Any]] ?? []).map {
            .init(name: $0["name"] as? String ?? "", settings: $0["settings"] as? [String: String] ?? [:])
        }
        config.accountIDs = Set(texts("accountIDs"))
        let signals = TerraformSignals(
            workspace: workspace, path: path, backends: own, varFiles: texts("varFiles"),
            awsProfile: input["profile"] as? String, config: config, terragruntTree: input["terragrunt"] as? Bool ?? false)
        var roots = Dictionary(uniqueKeysWithValues: texts("roots").map { ($0, TerraformRootSettings(rootClass: .production)) })
        if let name = input["class"] as? String { roots[path] = TerraformRootSettings(rootClass: TerraformClass(rawValue: name)) }
        let verdict = TerraformClassifier.classify(
            signals, backend: own.first ?? .init(type: "local"), lockProviders: [], identity: own.first.flatMap(state),
            productionIdentities: Set(backends("states").compactMap(state)), set: TerraformRootSettings.entry(for: path, in: roots)?.rootClass,
            pattern: TerraformClassifier.pattern(input["pattern"] as? String ?? ""),
            accounts: Set(texts("accounts")), kubeContexts: Dictionary(uniqueKeysWithValues: texts("contexts").map { ($0, .production) }))
        return verdict.rootClass == .production ? verdict.reason : NSNull()
    }

    func testWhatIsProduction() {
        let pattern = Self.pattern
        func backend(_ type: String, _ settings: [String: String], _ more: [String: Any] = [:]) -> [[String: Any]] {
            [["type": type, "settings": settings].merging(more) { $1 }]
        }
        func provider(_ name: String, _ settings: [String: String]) -> [[String: Any]] { [["name": name, "settings": settings]] }
        var cases: [[String: Any]] = []
        for path in [
            "", "prod", "acme-api/prod", "infra/envs/PRD/eks", "prod1", "prd01", "envs/production2", "envs/prod-copy", "envs/prod2-eu", "live", "live/dev",
            "live/acme-prod/net", "live-eu/net", "product-catalog", "delivery", "envs/staging", "reproduce", "envs/dev",
        ] {
            cases.append(["path": path, "pattern": pattern])
            cases.append(["path": path])
            if path.hasPrefix("live") { cases.append(["path": path, "pattern": pattern, "terragrunt": true]) }
        }
        for workspace in ["default", "prod", "dev", "Production"] { cases.append(["path": "x", "workspace": workspace, "pattern": pattern]) }
        for (key, value) in [
            ("bucket", "acme-prod"), ("key", "prod/net.tfstate"), ("prefix", "prd/"), ("workspace_key_prefix", "live"), ("organization", "globex-prod"),
            ("hostname", "tfe.prod.globex.example"), ("address", "https://state.prod.globex.example/x"), ("container_name", "prod"),
            ("storage_account_name", "acme-prd"), ("profile", "acme-prod-admin"), ("role_arn", "arn:aws:iam::123456789012:role/prod/x"), ("secret_suffix", "prod"),
            ("namespace", "acme-prod"), ("config_context", "acme-prod"), ("path", "prod/terraform.tfstate"), ("region", "prod-1"), ("dynamodb_table", "prod"),
            ("endpoint", "https://s3.prod.globex.example"),
        ] {
            cases.append(["path": "x", "pattern": pattern, "backends": backend("s3", [key: value])])
            cases.append(["path": "x", "pattern": pattern, "providers": provider("aws", [key: value])])
        }
        for (key, value) in [("project", "globex-prd"), ("subscription_id", "prod-1")] {
            cases.append(["path": "x", "pattern": pattern, "providers": provider("google", [key: value])])
        }
        cases += [
            ["path": "x", "pattern": pattern, "backends": backend("remote", [:], ["workspace": "net-prod"])],
            ["path": "x", "pattern": pattern, "backends": backend("remote", [:], ["prefix": "prod-"])],
            ["path": "x", "pattern": pattern, "backends": backend("s3", ["bucket": "acme"]) + backend("s3", ["bucket": "acme-prod"])],
            ["path": "x", "pattern": pattern, "varFiles": ["terraform.tfvars", "prod.auto.tfvars"]],
            ["path": "x", "pattern": pattern, "profile": "acme-prod-admin"], ["path": "x", "profile": "acme-prod-admin"],
            ["path": "x", "pattern": "blue", "profile": "acme-blue"], ["path": "envs/Blue", "pattern": " blue "],
            ["path": "x", "accounts": ["123456789012"], "accountIDs": ["123456789012"]], ["path": "x", "accounts": ["123456789012"], "accountIDs": ["123456789013"]],
            ["path": "x", "accounts": ["123456789012"], "backends": backend("s3", ["role_arn": "arn:aws:iam::123456789012:role/x"])],
            ["path": "x", "contexts": ["globex-main"], "providers": provider("kubernetes", ["config_context": "globex-main"])],
            ["path": "x", "contexts": ["globex-main"], "providers": provider("kubernetes", ["config_context": "globex"])],
            ["path": "x", "contexts": ["globex-main"], "backends": backend("kubernetes", ["config_context": "globex-main"])],
            ["path": "x", "class": "production"], ["path": "x", "class": "remote"], ["path": "envs/prod", "class": "remote", "pattern": pattern],
        ]
        let (net, other) = (backend("s3", ["bucket": "acme", "key": "net"]), backend("s3", ["bucket": "acme", "key": "other"]))
        cases += [
            ["path": "x", "states": net, "backends": net], ["path": "x", "states": net, "backends": other],
            // The files name another backend than `init` wrote down.
            ["path": "x", "states": net, "backends": net + other], ["path": "x", "states": net, "backends": other + net],
            ["path": "envs/prod", "roots": ["envs/prod"]], ["path": "envs/prod", "roots": ["./envs/prod/"]], ["path": "envs/prod", "roots": ["envs"]],
            ["path": "", "roots": ["."]],
            ["path": "x", "accounts": ["1234-5678-9012"], "accountIDs": ["123456789012"]],
            // A pattern that looks ahead, and one that is none.
            ["path": "envs/prod", "pattern": "prod(?!uct)"], ["path": "product", "pattern": "prod(?!uct)"], ["path": "envs/prod", "pattern": "(prod"],
        ]
        SharedAnswers.check("terraform", "production", cases.map { .init($0, reason($0)) })
    }
}
