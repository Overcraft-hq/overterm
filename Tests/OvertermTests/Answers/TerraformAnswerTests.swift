import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes
@testable import OvertermTerraform

/// What makes a root production, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): the person's pattern, accounts, Kubernetes contexts and
/// a class by hand, against all that a root names. The answer is the reason the
/// card gives, null for a root that isn't production. Every name is made up.
final class TerraformAnswerTests: XCTestCase {
    private static let pattern = #"(^|[-_/.])(prod|prd|production|live)\d*([-_/.]|$)"#

    private func reason(_ input: [String: Any]) -> Any {
        func texts(_ key: String) -> [String] { input[key] as? [String] ?? [] }
        let backends = (input["backends"] as? [[String: Any]] ?? []).map {
            TerraformConfigFacts.Backend(
                type: $0["type"] as? String ?? "local", settings: $0["settings"] as? [String: String] ?? [:],
                workspaceName: $0["workspace"] as? String, workspacePrefix: $0["prefix"] as? String)
        }
        var config = TerraformConfigFacts()
        config.providers = (input["providers"] as? [[String: Any]] ?? []).map {
            .init(name: $0["name"] as? String ?? "", settings: $0["settings"] as? [String: String] ?? [:])
        }
        config.accountIDs = Set(texts("accountIDs"))
        let signals = TerraformSignals(
            workspace: input["workspace"] as? String ?? "default", path: input["path"] as? String ?? "", backends: backends, varFiles: texts("varFiles"),
            awsProfile: input["profile"] as? String, config: config, terragruntTree: input["terragrunt"] as? Bool ?? false)
        let verdict = TerraformClassifier.classify(
            signals, backend: backends.first ?? .init(type: "local"), lockProviders: [], identity: nil, productionIdentities: [],
            set: (input["class"] as? String).flatMap(TerraformClass.init(rawValue:)), pattern: TerraformClassifier.pattern(input["pattern"] as? String ?? ""),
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
        SharedAnswers.check("terraform", "production", cases.map { .init($0, reason($0)) })
    }
}
