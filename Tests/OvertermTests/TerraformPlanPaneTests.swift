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

/// The plan in the right slot as a model (analysis 6.3, Section 7): rows
/// kept, not built in a body; the list's keys; a long string and JSON in a
/// string diffed by line; a plan past the bound said with the stream's
/// counts; an agent's summary with its cause chains (3.5).
@MainActor
final class TerraformPlanPaneTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-tf-pane-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder.appendingPathComponent("envs/dev"), withIntermediateDirectories: true)
        try "variable \"acme_name\" {\n  type = string\n}\n\nresource \"terraform_data\" \"acme\" {\n  triggers_replace = var.acme_name\n}\n".write(
            to: folder.appendingPathComponent("envs/dev/main.tf"), atomically: true, encoding: .utf8)
        try "# acme\nacme_name = \"acme-two\"\n".write(to: folder.appendingPathComponent("envs/dev/dev.tfvars"), atomically: true, encoding: .utf8)
    }

    override func tearDown() async throws { try? FileManager.default.removeItem(at: folder) }

    /// "Open block" for a module's resources (2.2): through init's
    /// `modules.json`, a call's folder inside the checkout — never one outside it.
    func testAModulesResourcesOpenAtTheirBlock() throws {
        let manager = FileManager.default
        try manager.createDirectory(at: folder.appendingPathComponent("modules/worker"), withIntermediateDirectories: true)
        try manager.createDirectory(at: folder.appendingPathComponent("envs/dev/.terraform/modules"), withIntermediateDirectories: true)
        try "# the worker\n\nresource \"terraform_data\" \"globex\" {\n  input = 1\n}\n".write(
            to: folder.appendingPathComponent("modules/worker/main.tf"), atomically: true, encoding: .utf8)
        let manifest =
            #"{"Modules":[{"Key":"","Source":"","Dir":"."},{"Key":"globex_worker","Source":"../../modules/worker","Dir":"../../modules/worker"},"#
            + #"{"Key":"globex_app.globex_worker","Source":"../../modules/worker","Dir":"../../modules/worker"},{"Key":"outside","Source":"/","Dir":"/etc"}]}"#
        try manifest.write(to: folder.appendingPathComponent("envs/dev/.terraform/modules/modules.json"), atomically: true, encoding: .utf8)
        let sources = TerraformPlanPaneModel.sources(folder: folder.appendingPathComponent("envs/dev"), prefix: "envs/dev/", varFiles: [])
        XCTAssertEqual(sources.blocks["terraform_data.acme"], .init(file: "envs/dev/main.tf", line: 5), "the root's own")
        XCTAssertEqual(sources.blocks["module.globex_worker.terraform_data.globex"], .init(file: "modules/worker/main.tf", line: 3))
        XCTAssertEqual(sources.blocks["module.globex_app.module.globex_worker.terraform_data.globex"], .init(file: "modules/worker/main.tf", line: 3))
        XCTAssertFalse(sources.blocks.keys.contains { $0.hasPrefix("module.outside") }, "never a folder outside the checkout")
        XCTAssertEqual(TerraformModulesManifest.addressPrefix("a.b"), "module.a.module.b")
    }

    private func planned() throws -> TerraformPlanRun {
        let card = TerraformRootCard(
            path: "envs/dev", name: "envs/dev", folder: folder.appendingPathComponent("envs/dev"), kind: .root, facts: TerraformRootFacts(),
            backendSummary: "local", identity: nil, verdict: .init(rootClass: .local, reason: "local"))
        let run = TerraformPlanRun(kind: .plan, checkout: folder, card: card, varFiles: ["dev.tfvars"])
        let plan = try TerraformPlan.decode(Data(TerraformPlanReadingTests.planted.utf8), scrub: TerraformPlan.scrub)
        run.landed(try TerraformPlanReadingTests.record(plan))
        return run
    }

    private final class Done {
        var discarded = 0
        var opened: [(URL, Int?)] = []
    }

    private func actions(_ done: Done) -> TerraformPlanActions {
        TerraformPlanActions(
            planAgain: { _, _ in }, discard: { _ in done.discarded += 1 }, copySummary: { _ in }, askWhy: { _ in }, chooseVarFiles: { _, _ in },
            open: { url, line in done.opened.append((url, line)) }, close: {})
    }

    func testTheRowsAreKeptAndTheKeysMoveOnThem() async throws {
        let pane = TerraformPlanPaneModel()
        let run = try planned()
        pane.show(run)
        XCTAssertEqual(pane.rows.first?.address, "local_file.acme_config", "kept on show, drift first")
        let all = pane.rows.count
        pane.filter = "acme_logs"
        XCTAssertEqual(pane.rows.map(\.address), [#"aws_s3_bucket.acme_logs["a"]"#], "rebuilt by the filter, not by a body")
        pane.filter = ""
        XCTAssertEqual(pane.rows.count, all)
        pane.toggle(.delete)
        XCTAssertTrue(pane.rows.allSatisfy { $0.section != .changes })
        pane.toggle(.delete)

        XCTAssertEqual(TerraformPlanPaneModel.key(keyCode: 125, characters: "\u{F701}"), .down)
        XCTAssertEqual(TerraformPlanPaneModel.key(keyCode: 126, characters: "\u{F700}"), .up)
        XCTAssertEqual(TerraformPlanPaneModel.key(keyCode: 36, characters: "\r"), .detail)
        XCTAssertEqual(TerraformPlanPaneModel.key(keyCode: 51, characters: "\u{7F}"), .discard)
        XCTAssertEqual(TerraformPlanPaneModel.key(keyCode: 31, characters: "o"), .open)
        XCTAssertEqual(TerraformPlanPaneModel.key(keyCode: 0, characters: "a"), .askWhy)
        XCTAssertEqual(TerraformPlanPaneModel.key(keyCode: 44, characters: "/"), .filter)
        XCTAssertNil(TerraformPlanPaneModel.key(keyCode: 9, characters: "v"))

        let done = Done()
        let actions = actions(done)
        XCTAssertTrue(pane.press(.down, actions: actions))
        XCTAssertEqual(pane.selected, pane.rows[0].id)
        XCTAssertTrue(pane.press(.down, actions: actions))
        XCTAssertEqual(pane.selectedRow?.address, "terraform_data.acme")
        XCTAssertEqual(pane.copyAddress(), "terraform_data.acme", "⌘C: the address")
        XCTAssertTrue(pane.press(.detail, actions: actions))
        XCTAssertTrue(pane.expanded.contains(pane.rows[1].id), "↩ opens the detail")
        // The sources are read off the main thread once the plan shows.
        for _ in 0..<200 where pane.block(of: "terraform_data.acme") == nil { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertTrue(pane.press(.open, actions: actions))
        XCTAssertEqual(done.opened.last?.1, 5, "o: the block's line")
        XCTAssertFalse(pane.press(.askWhy, actions: actions), "Ask Why is for a failed run")
        let focus = pane.filterFocus
        XCTAssertTrue(pane.press(.filter, actions: actions))
        XCTAssertEqual(pane.filterFocus, focus + 1)
        XCTAssertTrue(pane.press(.discard, actions: actions))
        XCTAssertEqual(done.discarded, 1)
        XCTAssertEqual(pane.causes(pane.rows[1]).map(\.text), ["triggers_replace", "var.acme_name", "envs/dev/dev.tfvars:2"])
        XCTAssertEqual(pane.causes(pane.rows[1]).last?.changed, false, "nothing changed in this branch yet")
        pane.changedLines = ["envs/dev/dev.tfvars": [2]]
        XCTAssertEqual(pane.causes(pane.rows[1]).last?.changed, true, "the changes pane's lines join the run's")
    }

    /// TF-G3: ⌃⌘E's rows are the plan's, whatever the filter; one picked
    /// is selected, the filter and chips cleared when they hid it.
    func testASwitcherRowIsSelectedEvenWhenTheFilterHidesIt() throws {
        let pane = TerraformPlanPaneModel()
        let run = try planned()
        pane.show(run)
        let every = pane.switcherRows()
        XCTAssertEqual(every.map(\.address), pane.rows.filter { $0.section != .reads || $0.count == 1 }.map(\.address))
        XCTAssertEqual(pane.switcherRows(limit: 1).count, 1, "bounded")
        pane.filter = "acme_logs"
        pane.toggle(.delete)
        let acme = try XCTUnwrap(every.first { $0.address == "terraform_data.acme" })
        let keyboard = pane.keyboard
        XCTAssertTrue(pane.select(row: acme.id))
        XCTAssertEqual(pane.filter, "", "the filter hid it: cleared")
        XCTAssertTrue(pane.chips.isEmpty)
        XCTAssertEqual(pane.selectedRow?.address, "terraform_data.acme")
        XCTAssertEqual(pane.keyboard, keyboard + 1, "the list takes the keyboard")
        pane.filter = "acme"
        let shown = pane.rows.first { $0.address != "terraform_data.acme" }
        if let shown {
            XCTAssertTrue(pane.select(row: shown.id))
            XCTAssertEqual(pane.filter, "acme", "a row the filter shows keeps the filter")
        }
        XCTAssertFalse(pane.select(row: "change.nowhere"), "no such row")
    }

    /// TF-G2: the chains by file and line — a changed line's rows for
    /// the changes pane, `line:` in the filter.
    func testAChangedLineLeadsToItsRows() async throws {
        let pane = TerraformPlanPaneModel()
        let run = try planned()
        pane.show(run)
        for _ in 0..<200 where pane.causesByAddress["terraform_data.acme"]?.contains(where: { $0.location != nil }) != true { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertTrue(pane.causedByLine.isEmpty, "nothing changed in this branch yet: no line leads anywhere")
        pane.changedLines = ["envs/dev/dev.tfvars": [2]]
        XCTAssertEqual(pane.causedByLine["envs/dev/dev.tfvars"]?[2], [.init(address: "terraform_data.acme", action: .replace)])
        let all = pane.rows.count
        pane.showRows(causedBy: "envs/dev/dev.tfvars", lines: 1...3)
        XCTAssertEqual(pane.filter, "line:envs/dev/dev.tfvars:1-3")
        XCTAssertEqual(pane.rows.map(\.address), ["terraform_data.acme"], "only the rows its chain goes through")
        XCTAssertEqual(pane.selectedRow?.address, "terraform_data.acme")
        XCTAssertFalse(pane.causes(pane.rows[0]).isEmpty, "the row keeps its chain")
        pane.filter = "line:dev.tfvars:5"
        XCTAssertTrue(pane.rows.isEmpty, "a line no chain goes through")
        pane.filter = "line:main.tf"
        XCTAssertTrue(pane.rows.isEmpty, "main.tf is in no chain's lines")
        pane.filter = ""
        XCTAssertEqual(pane.rows.count, all)

        let marks = TerminalWindowController.hunkMarks(pane.causedByLine, root: folder, checkout: run.checkout)
        XCTAssertEqual(marks["envs/dev/dev.tfvars"]?[2], [.init(id: "terraform_data.acme", verb: "replace")])
        XCTAssertTrue(
            TerminalWindowController.hunkMarks(pane.causedByLine, root: folder.appendingPathComponent("other"), checkout: run.checkout).isEmpty,
            "another checkout's changes: no marks")
    }

    func testAnAgentsSummaryHasTheCauseChains() async throws {
        let run = try planned()
        run.changedLines = ["envs/dev/dev.tfvars": [2]]
        let status = await TerraformMCP.status(of: run)
        XCTAssertTrue(
            status.contains("why: ← triggers_replace ← var.acme_name ← envs/dev/dev.tfvars:2  changed in this branch"), status)
        for sentinel in TerraformPlanReadingTests.sentinels { XCTAssertFalse(status.contains(sentinel)) }
    }

    func testAPlanPastTheBoundIsSaidWithTheStreamsCounts() throws {
        let run = try planned()
        run.absorb([
            TerraformUIMessage.decode(#"{"type":"change_summary","changes":{"add":2000,"change":3,"remove":1,"import":0,"operation":"plan"}}"#)
        ])
        XCTAssertEqual(
            run.tooLargeText(), "Plan: 2000 to add, 3 to change, 1 to destroy. The plan is over 64 MB: too large to show attribute diffs.")
    }

    func testALongStringAndJSONInAStringAreDiffedByLine() {
        let before = #"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"arn:aws:s3:::acme/*"}]}"#
        let after = #"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:*","Resource":"arn:aws:s3:::acme/*"}]}"#
        let lines = TerraformAttributeDiff.textDiff(before, after)
        XCTAssertTrue(lines.contains { $0.kind == .removed && $0.text.contains(#""Action" : "s3:GetObject""#) }, "\(lines.map(\.said))")
        XCTAssertTrue(lines.contains { $0.kind == .added && $0.text.contains(#""Action" : "s3:*""#) })
        XCTAssertFalse(lines.contains { $0.kind == .removed && $0.text.contains("Version") }, "pretty-printed first: only the line that changed")
        let change = TerraformPlan.ResourceChange(
            address: "aws_iam_policy.acme", mode: "managed", type: "aws_iam_policy", name: "acme", provider: "aws", actions: ["update"], replacePaths: [],
            before: .object(["policy": .string(before), "name": .string("acme")]), after: .object(["policy": .string(after), "name": .string("acme")]),
            changedPaths: ["policy"])
        let diff = TerraformAttributeDiff.lines(change)
        XCTAssertNotNil(diff.lines.first { $0.path == "policy" }?.text, "a JSON string gets its line diff")
        XCTAssertEqual(diff.unchanged, 1)
        let script = (1...30).map { "echo acme-\($0)" }.joined(separator: "\n")
        let edited = script.replacingOccurrences(of: "echo acme-15", with: "echo globex-15")
        let text = TerraformAttributeDiff.textDiff(script, edited)
        XCTAssertEqual(text.filter { $0.kind == .removed }.map(\.text), ["echo acme-15"])
        XCTAssertEqual(text.filter { $0.kind == .same }.count, 4, "two lines of context either side")
        XCTAssertEqual(text.first?.kind, .gap)
        XCTAssertEqual(text.last?.kind, .gap)
    }

    /// A policy whose Action and Resource both change has one line between
    /// the two that stays: it crashed there (a range past its end).
    func testTwoChangesNearEachOtherAreDiffed() {
        let before = #"{"Action":"s3:GetObject","Effect":"Allow","Resource":"arn:aws:s3:::acme"}"#
        let after = #"{"Action":"s3:PutObject","Effect":"Allow","Resource":"arn:aws:s3:::globex"}"#
        XCTAssertEqual(
            TerraformAttributeDiff.textDiff(before, after).map(\.said),
            [
                "  {", #"-   "Action" : "s3:GetObject","#, #"+   "Action" : "s3:PutObject","#, #"    "Effect" : "Allow","#,
                #"-   "Resource" : "arn:aws:s3:::acme""#, #"+   "Resource" : "arn:aws:s3:::globex""#, "  }",
            ])
        // Every distance between two changed lines, near and far.
        let lines = (0..<12).map { "acme-\($0)" }
        for first in 0..<12 {
            for second in first..<12 {
                var edited = lines
                edited[first] = "globex-a"
                edited[second] = "globex-b"
                let said = TerraformAttributeDiff.textDiff(lines.joined(separator: "\n"), edited.joined(separator: "\n"))
                XCTAssertEqual(said.filter { $0.kind == .added }.map(\.text), first == second ? ["globex-b"] : ["globex-a", "globex-b"])
                XCTAssertEqual(said.filter { $0.kind == .removed }.map(\.text), first == second ? [lines[first]] : [lines[first], lines[second]])
                XCTAssertFalse(said.contains { $0.kind == .same && $0.text.hasPrefix("globex") }, "\(first), \(second)")
            }
        }
    }
}
