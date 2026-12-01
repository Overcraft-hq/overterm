import XCTest

@testable import Overterm
@testable import OvertermCore

/// TF-G2: a changed line and the plan rows it leads to — the `line:` word,
/// the chains by file and line, a hunk's mark in the changes pane.
final class TerraformLineRowsTests: XCTestCase {
    func testTheLineWord() {
        XCTAssertEqual(TerraformCauseChain.LineQuery("envs/dev/dev.tfvars:2"), .init(file: "envs/dev/dev.tfvars", lines: 2...2))
        XCTAssertEqual(TerraformCauseChain.LineQuery("dev.tfvars:3-7"), .init(file: "dev.tfvars", lines: 3...7))
        XCTAssertEqual(TerraformCauseChain.LineQuery("Dev.TFVARS"), .init(file: "dev.tfvars"), "a file alone: any of its lines")
        XCTAssertEqual(TerraformCauseChain.LineQuery("a:b.tfvars"), .init(file: "a:b.tfvars"), "a colon not before a number is the path's")
        XCTAssertEqual(TerraformCauseChain.LineQuery("dev.tfvars:7-3"), .init(file: "dev.tfvars:7-3"), "a backwards range is no range")
        XCTAssertNil(TerraformCauseChain.LineQuery(":4"))
        XCTAssertEqual(TerraformCauseChain.LineQuery.word(file: "envs/dev.tfvars", lines: 4...4), "line:envs/dev.tfvars:4")
        XCTAssertEqual(TerraformCauseChain.LineQuery.word(file: "envs/dev.tfvars", lines: 4...9), "line:envs/dev.tfvars:4-9")

        let query = TerraformPlanRows.Query("line:dev.tfvars:2 type:terraform_data")
        XCTAssertEqual(query.lines, [.init(file: "dev.tfvars", lines: 2...2)])
        XCTAssertEqual(query.types, ["terraform_data"])
        XCTAssertEqual(query.text, "", "a line word is a word, not address text")

        let links = [
            TerraformCauseChain.Link(text: "triggers_replace", kind: .attribute),
            TerraformCauseChain.Link(text: "envs/dev/dev.tfvars:2", kind: .line, location: .init(file: "envs/dev/dev.tfvars", line: 2), changed: true),
        ]
        XCTAssertTrue(TerraformCauseChain.LineQuery("dev.tfvars:1-2")!.matches(links))
        XCTAssertFalse(TerraformCauseChain.LineQuery("dev.tfvars:3")!.matches(links))
        XCTAssertFalse(TerraformCauseChain.LineQuery("main.tf")!.matches(links))
    }

    func testChangedLinesByFileAndLine() throws {
        var plan = try TerraformPlan.decode(Data(TerraformPlanReadingTests.planted.utf8), scrub: TerraformPlan.scrub)
        let risky = plan.resourceChanges.filter(\.isRisky)
        XCTAssertGreaterThanOrEqual(risky.count, 2)
        let line = TerraformCauseChain.Link(text: "x", kind: .line, location: .init(file: "envs/dev/dev.tfvars", line: 2), changed: true)
        let unchanged = TerraformCauseChain.Link(text: "y", kind: .line, location: .init(file: "envs/dev/main.tf", line: 9), changed: false)
        let chains = [risky[0].address: [line, unchanged], risky[1].address: [line]]
        let byLine = TerraformCauseChain.causedByChangedLines(plan: plan, chains: chains)
        XCTAssertEqual(byLine["envs/dev/dev.tfvars"]?[2]?.map(\.address), [risky[0].address, risky[1].address], "in the plan's order")
        XCTAssertNil(byLine["envs/dev/main.tf"], "only lines this branch changed")
        plan.resourceChanges = []
        XCTAssertTrue(TerraformCauseChain.causedByChangedLines(plan: plan, chains: chains).isEmpty)
    }

    func testAHunksMark() {
        let diff = """
            diff --git a/envs/dev/dev.tfvars b/envs/dev/dev.tfvars
            --- a/envs/dev/dev.tfvars
            +++ b/envs/dev/dev.tfvars
            @@ -1,3 +1,3 @@
             # acme
            -acme_name = "acme-one"
            +acme_name = "acme-two"
             region = "eu"
            @@ -10,2 +10,3 @@
             a = 1
            +b = 2
             c = 3
            """
        let lines = UnifiedDiff.parse(diff).lines
        let replace = DiffHunkMarks.Item(id: "terraform_data.acme", verb: "replace")
        let delete = DiffHunkMarks.Item(id: "random_pet.acme", verb: "delete")
        let marks = DiffHunkMarks.marks(lines, marked: [2: [replace, delete], 1: [replace], 11: []])
        let hunks = lines.filter { $0.kind == .hunk }.map(\.id)
        XCTAssertEqual(marks[hunks[0]], .init(items: [replace, delete], lines: 2...2), "only added lines: line 1 is context")
        XCTAssertNil(marks[hunks[1]], "a line that leads nowhere: no mark")
        XCTAssertEqual(marks[hunks[0]]?.label(noun: "plan"), "plan: 1 replace · 1 delete")
        XCTAssertEqual(DiffHunkMarks.Mark(items: [replace], lines: 2...2).label(noun: "plan"), "plan: replace terraform_data.acme")
        XCTAssertTrue(DiffHunkMarks.marks(lines, marked: [:]).isEmpty)
    }
}
