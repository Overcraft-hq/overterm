import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// Two plans of one root set side by side (TF-N1): by address, what
/// appeared, went, changed action or values — riskier first —, two
/// sensitive values never compared nor shown, unknown both times quiet,
/// outputs, the text agents read; and which plans a run is offered
/// beside (the same root and workspace, any worktree, never one going).
final class TerraformPlanDiffTests: XCTestCase {
    private func plan(_ changes: [TerraformPlan.ResourceChange], outputs: [TerraformPlan.OutputChange] = []) -> TerraformPlan {
        var plan = TerraformPlan(formatVersion: "1.2", applyable: true, complete: true, errored: false)
        plan.resourceChanges = changes
        plan.outputs = outputs
        return plan
    }

    private func change(_ address: String, _ actions: [String], paths: [String] = [], after: TerraformValue? = nil) -> TerraformPlan.ResourceChange {
        TerraformPlan.ResourceChange(
            address: address, previousAddress: nil, module: nil, mode: "managed", type: String(address.split(separator: ".")[0]),
            name: String(address.split(separator: ".")[1]), index: nil, provider: "registry.terraform.io/hashicorp/aws", actions: actions, reason: nil,
            replacePaths: [], importingID: nil, before: nil, after: after, changedPaths: paths)
    }

    func testByAddress() {
        let older = plan([
            change("aws_s3_bucket.logs", ["update"], paths: ["tags"], after: .object(["tags": .object(["env": .string("dev")])])),
            change("aws_iam_role.app", ["update"], paths: ["name"]),
            change("aws_sqs_queue.jobs", ["create"]),
            change("aws_instance.web", ["update"], paths: ["ami"], after: .object(["ami": .string("ami-1")])),
            change("aws_vpc.main", ["no-op"]),
        ])
        let newer = plan([
            change("aws_s3_bucket.logs", ["update"], paths: ["tags"], after: .object(["tags": .object(["env": .string("prod")])])),
            change("aws_iam_role.app", ["delete", "create"], paths: ["name"]),
            change("aws_instance.web", ["update"], paths: ["ami"], after: .object(["ami": .string("ami-1")])),
            change("aws_vpc.main", ["update"], paths: ["cidr_block"]),
        ])
        let diff = TerraformPlanDiff.between(older, newer)
        XCTAssertEqual(diff.rows.map(\.address), ["aws_iam_role.app", "aws_vpc.main", "aws_s3_bucket.logs", "aws_sqs_queue.jobs"])
        XCTAssertEqual(diff.rows.map(\.change), [.action, .appeared, .values, .gone])
        XCTAssertTrue(diff.rows[0].isRiskier)
        XCTAssertEqual(diff.rows[0].older, .update)
        XCTAssertEqual(diff.rows[0].newer, .replace)
        XCTAssertEqual(diff.rows[2].values, [TerraformPlanDiff.Value(path: "tags.env", older: "\"dev\"", newer: "\"prod\"")])
        XCTAssertEqual(diff.unchanged, 1)
        XCTAssertEqual(diff.said, "1 appeared, 1 gone, 1 action changed, 1 values changed")
    }

    func testSensitiveNeverComparedNorShown() {
        let older = plan([change("aws_db_instance.db", ["update"], paths: ["password", "size"], after: .object(["password": .sensitive, "size": .string("small")]))])
        let newer = plan([change("aws_db_instance.db", ["update"], paths: ["password", "size"], after: .object(["password": .sensitive, "size": .string("large")]))])
        let diff = TerraformPlanDiff.between(older, newer)
        XCTAssertEqual(diff.rows.first?.values.map(\.path), ["size"])
        XCTAssertEqual(diff.rows.first?.sensitive, ["password"])
        // Sensitive on one side only: changed, said as (sensitive).
        let shown = TerraformPlanDiff.compare(.object(["token": .string("open")]), .object(["token": .sensitive]))
        XCTAssertEqual(shown.values, [TerraformPlanDiff.Value(path: "token", older: "\"open\"", newer: "(sensitive)")])
        // Only sensitive and unknown values alike: nothing changed.
        let quiet = TerraformPlanDiff.between(
            plan([change("aws_db_instance.db", ["update"], paths: ["password"], after: .object(["password": .sensitive, "arn": .unknown]))]),
            plan([change("aws_db_instance.db", ["update"], paths: ["password"], after: .object(["password": .sensitive, "arn": .unknown]))]))
        XCTAssertTrue(quiet.isEmpty)
        XCTAssertEqual(quiet.said, "The same changes (1 planned in both)")
    }

    func testPathsMovedWithNoValueToShow() {
        let diff = TerraformPlanDiff.between(
            plan([change("aws_instance.web", ["update"], paths: ["ami"])]), plan([change("aws_instance.web", ["update"], paths: ["ami", "tags"])]))
        XCTAssertEqual(diff.rows.first?.values, [TerraformPlanDiff.Value(path: "(changes)", older: "ami", newer: "ami, tags")])
    }

    func testOutputs() {
        let older = plan(
            [],
            outputs: [
                .init(name: "url", actions: ["update"], sensitive: false, after: .string("https://a.example")),
                .init(name: "key", actions: ["update"], sensitive: true, after: nil),
                .init(name: "old", actions: ["create"], sensitive: false, after: .string("x")),
            ])
        let newer = plan(
            [],
            outputs: [
                .init(name: "url", actions: ["update"], sensitive: false, after: .string("https://b.example")),
                .init(name: "key", actions: ["update"], sensitive: true, after: nil),
                .init(name: "new", actions: ["create"], sensitive: true, after: nil),
            ])
        let diff = TerraformPlanDiff.between(older, newer)
        XCTAssertEqual(diff.outputs.map(\.name), ["new", "old", "url"])
        XCTAssertEqual(diff.outputs[0].newer, "(sensitive)")
        XCTAssertEqual(diff.outputs[2].older, "\"https://a.example\"")
    }

    func testText() {
        let diff = TerraformPlanDiff.between(
            plan([change("aws_iam_role.app", ["update"], paths: ["name"])]), plan([change("aws_iam_role.app", ["delete", "create"], paths: ["name"])]))
        let text = diff.text(older: "main 14:02", newer: "feature 14:20")
        XCTAssertTrue(text.hasPrefix("Plan diff — main 14:02 → feature 14:20: 1 action changed."), text)
        XCTAssertTrue(text.contains("action aws_iam_role.app: update → replace (riskier)"), text)
    }

    @MainActor func testComparablePlans() throws {
        let registry = TerraformRunRegistry()
        func card(_ workspace: String) -> TerraformRootCard {
            TerraformRootCard(
                path: "envs/dev", name: "envs/dev", folder: URL(fileURLWithPath: "/acme/envs/dev"), kind: .root, facts: TerraformRootFacts(workspace: workspace),
                backendSummary: "local", identity: nil, verdict: .init(rootClass: .local, reason: "local"))
        }
        func run(_ checkout: String, workspace: String = "default", landed: Bool = true) throws -> TerraformPlanRun {
            let run = TerraformPlanRun(kind: .plan, checkout: URL(fileURLWithPath: "/acme/\(checkout)"), card: card(workspace))
            if landed { run.landed(try TerraformPlanReadingTests.record(plan([]))) }
            return run
        }
        let main = try run("main")
        let feature = try run("feature")
        let otherWorkspace = try run("main", workspace: "staging")
        let going = try run("main", landed: false)
        let latest = try run("feature")
        for each in [main, feature, otherWorkspace, going, latest] { registry.add(each) }
        XCTAssertEqual(registry.comparable(to: latest).map(ObjectIdentifier.init), [feature, main].map(ObjectIdentifier.init))
    }
}
