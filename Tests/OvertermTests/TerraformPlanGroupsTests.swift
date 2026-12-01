import XCTest

@testable import OvertermCore

/// The plan list's filter words, chips and groups (TF-G9): `type:`
/// `module:` `provider:`, drift / moved / imported chips, and the rows
/// grouped by module or type — all from the masked model.
final class TerraformPlanGroupsTests: XCTestCase {
    func plan() throws -> TerraformPlan {
        try TerraformPlan.decode(Data(TerraformPlanReadingTests.planted.utf8), scrub: TerraformPlan.scrub)
    }

    func testTheFilterWords() throws {
        let plan = try plan()
        let buckets = TerraformPlanRows.build(plan, filter: "type:aws_s3")
        XCTAssertEqual(buckets.map(\.section), [.changes])
        XCTAssertEqual(buckets.first?.count, 2, "still folded ×2")
        XCTAssertEqual(
            TerraformPlanRows.build(plan, filter: "provider:random").map(\.address), ["random_password.acme_db", "random_id.acme_imported"])
        XCTAssertEqual(TerraformPlanRows.build(plan, filter: "module:globex").map(\.address), ["module.globex_worker.terraform_data.w"])
        XCTAssertEqual(
            TerraformPlanRows.build(plan, filter: "module:root").map(\.section), [.drift, .risky, .risky, .actions, .changes, .imported],
            "the root module's: everything but the moved one")
        XCTAssertEqual(TerraformPlanRows.build(plan, filter: "acme TYPE:terraform_data").map(\.address), ["terraform_data.acme"], "words and text together")
        XCTAssertEqual(TerraformPlanRows.build(plan, filter: "type:nothing_here"), [])
        XCTAssertEqual(TerraformPlanRows.build(plan, filter: "provider:local").map(\.address), ["local_file.acme_config", "action.local_command.acme"])
    }

    func testTheQueryRead() {
        let query = TerraformPlanRows.Query("  Bucket type:aws_s3  module:vpc provider:aws ")
        XCTAssertEqual(query.text, "bucket")
        XCTAssertEqual(query.types, ["aws_s3"])
        XCTAssertEqual(query.modules, ["vpc"])
        XCTAssertEqual(query.providers, ["aws"])
        XCTAssertEqual(TerraformPlanRows.Query("type:").text, "type:", "a word with no value is text")
        XCTAssertEqual(TerraformPlanRows.Query(#"aws_x.y["a  b"]"#).text, #"aws_x.y["a  b"]"#, "no words: the text as typed, spaces kept")
    }

    func testTheNewChips() throws {
        let plan = try plan()
        XCTAssertEqual(TerraformPlanRows.build(plan, chips: [.drift]).map(\.section), [.drift], "only drift")
        XCTAssertEqual(TerraformPlanRows.build(plan, chips: [.moved]).map(\.section), [.moved])
        XCTAssertEqual(TerraformPlanRows.build(plan, chips: [.imported]).map(\.address), ["random_id.acme_imported"])
        XCTAssertEqual(TerraformPlanRows.build(plan, chips: [.replace, .drift]).map(\.section), [.drift, .risky, .actions])
        XCTAssertFalse(TerraformPlanRows.build(plan, chips: [.update]).contains { $0.section == .drift }, "an action chip alone hides drift")
    }

    func testGroupedByModule() throws {
        let plan = try plan()
        let groups = TerraformPlanRows.groups(plan, grouping: .module)
        XCTAssertEqual(groups.map(\.title), ["root module", "module.globex_worker"])
        XCTAssertEqual(groups.flatMap(\.rows).count, TerraformPlanRows.build(plan).count)
        XCTAssertEqual(Set(groups.flatMap(\.rows).map(\.id)).count, groups.flatMap(\.rows).count, "ids unique across groups")
        XCTAssertEqual(groups[1].resources, 1)
        let filtered = TerraformPlanRows.groups(plan, filter: "globex", grouping: .module)
        XCTAssertEqual(filtered.map(\.title), ["module.globex_worker"], "an empty group isn't shown")
    }

    func testGroupedByType() throws {
        let plan = try plan()
        let groups = TerraformPlanRows.groups(plan, grouping: .type)
        XCTAssertEqual(groups.map(\.title), ["aws_s3_bucket", "local_command", "local_file", "random_id", "random_password", "terraform_data"])
        XCTAssertEqual(groups[0].resources, 2, "the two buckets, folded in their group")
        XCTAssertEqual(groups[0].rows.count, 1)
        XCTAssertEqual(groups.last?.rows.map(\.section), [.risky, .moved], "each group keeps the sections' order")
        let one = TerraformPlanRows.groups(plan)
        XCTAssertEqual(one.count, 1)
        XCTAssertNil(one[0].title, "by section: the list as it was")
        XCTAssertEqual(one[0].rows, TerraformPlanRows.build(plan))
    }

    func testModuleOfAnAddress() {
        XCTAssertEqual(TerraformPlanRows.module(of: #"module.a["x.y"].module.b.aws_x.y[0]"#), #"module.a["x.y"].module.b"#)
        XCTAssertEqual(TerraformPlanRows.module(of: "module.net.aws_vpc.main"), "module.net")
        XCTAssertNil(TerraformPlanRows.module(of: "aws_vpc.main"))
        XCTAssertNil(TerraformPlanRows.module(of: "action.local_command.acme"))
        XCTAssertNil(TerraformPlanRows.module(of: "module.x"), "a module call alone is no resource's module")
    }
}
