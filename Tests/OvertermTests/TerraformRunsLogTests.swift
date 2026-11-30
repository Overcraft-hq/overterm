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

/// The session's Runs (TF-N3, TF-U9): every plan, drift check and init
/// the registry holds, the pane writes it saw, the unlocks that said
/// something — newest first, who started each, how it ended; ↩ opens what
/// the session still holds, nothing else.
@MainActor
final class TerraformRunsLogTests: XCTestCase {
    private func card(_ path: String) -> TerraformRootCard {
        TerraformRootCard(
            path: path, name: path, folder: URL(fileURLWithPath: "/acme/\(path)"), kind: .root, facts: TerraformRootFacts(),
            backendSummary: "local", identity: nil, verdict: .init(rootClass: .local, reason: "local"))
    }

    func testTheRows() throws {
        let registry = TerraformRunRegistry()
        let tests = TerraformTestResults()
        let unlocks = TerraformUnlockModel()
        let plan = TerraformPlanRun(kind: .plan, checkout: URL(fileURLWithPath: "/acme/main"), card: card("envs/dev"))
        var model = TerraformPlan(formatVersion: "1.2", applyable: true, complete: true, errored: false)
        model.resourceChanges = []
        plan.landed(try TerraformPlanReadingTests.record(model), at: Date(timeIntervalSince1970: 1_000))
        let drift = TerraformPlanRun(kind: .plan, checkout: URL(fileURLWithPath: "/acme/feature"), card: card("envs/dev"), agent: "claude", mode: .refreshOnly)
        let initRun = TerraformPlanRun(kind: .initialize, checkout: URL(fileURLWithPath: "/acme/main"), card: card("envs/prod"))
        for run in [plan, drift, initRun] { registry.add(run) }
        let identity = TerraformStateIdentity(product: "terraform", backend: "local", location: "/acme/envs/dev/terraform.tfstate")
        registry.stateWritten(identity, by: "main", operation: "apply", at: Date(timeIntervalSince1970: 2_000))
        unlocks.ended(plan.id, .init(text: "Unlocked: the lock's holder had gone.", unlocked: true), at: Date(timeIntervalSince1970: 3_000))
        unlocks.ended(plan.id, nil)

        let rows = TerraformRunsLog.rows(registry: registry, tests: tests, unlocks: unlocks)
        XCTAssertEqual(rows.map(\.kind).filter { [.unlock, .paneWrite].contains($0) }, [.unlock, .paneWrite], "newest first")
        XCTAssertEqual(rows.count, 5, "one unlock: the one that said nothing isn't a row")
        let planRow = try XCTUnwrap(rows.first { $0.id == plan.id })
        XCTAssertEqual(planRow.kind, .plan)
        XCTAssertEqual(planRow.result, "planned")
        XCTAssertEqual(planRow.outcome, .done)
        XCTAssertEqual(planRow.who, "you")
        XCTAssertTrue(planRow.opens)
        let driftRow = try XCTUnwrap(rows.first { $0.id == drift.id })
        XCTAssertEqual(driftRow.kind, .drift)
        XCTAssertEqual(driftRow.who, "claude")
        XCTAssertEqual(driftRow.outcome, .going)
        XCTAssertEqual(rows.first { $0.id == initRun.id }?.kind, .initialize)
        let write = try XCTUnwrap(rows.first { $0.kind == .paneWrite })
        XCTAssertEqual(write.result, "terraform apply")
        XCTAssertFalse(write.opens)
        let unlock = try XCTUnwrap(rows.first { $0.kind == .unlock })
        XCTAssertEqual(unlock.root, "envs/dev", "its plan's root")
        XCTAssertEqual(unlock.outcome, .done)

        // The same write twice within seconds is one.
        registry.stateWritten(identity, by: "main", operation: "apply", at: Date(timeIntervalSince1970: 2_002))
        XCTAssertEqual(registry.writeLog.count, 1)
    }

    func testOpeningARow() throws {
        let registry = TerraformRunRegistry()
        let plan = TerraformPlanRun(kind: .plan, checkout: URL(fileURLWithPath: "/acme/main"), card: card("envs/dev"))
        plan.landed(try TerraformPlanReadingTests.record(TerraformPlan(formatVersion: "1.2", applyable: true, complete: true, errored: false)))
        registry.add(plan)
        let pane = TerraformPlanPaneModel()
        pane.showRuns()
        XCTAssertTrue(pane.showsRuns)
        let rows = TerraformRunsLog.rows(registry: registry, tests: TerraformTestResults(), unlocks: TerraformUnlockModel())
        XCTAssertTrue(pane.open(rows[0], registry: registry, tests: TerraformTestResults()))
        XCTAssertTrue(pane.run === plan)
        XCTAssertFalse(pane.showsRuns, "a run shown takes the slot back")
        let gone = TerraformRunRow(
            id: "tf-gone", kind: .plan, at: Date(), root: "x", worktree: "y", workspace: nil, who: "you", counts: nil, result: "", outcome: .done, opens: true)
        XCTAssertFalse(pane.open(gone, registry: registry, tests: TerraformTestResults()), "one the session no longer holds")
        XCTAssertTrue(rows[0].said.contains("Plan · envs/dev @default · main · you"), rows[0].said)
    }
}
