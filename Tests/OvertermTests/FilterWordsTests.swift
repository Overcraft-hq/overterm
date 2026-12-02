import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermKubernetes

/// CON-U5: one filter language across the pages — `a|b` read by
/// `ResourceFilter` for every page, the shared words (`status:` the
/// lifecycle, `is:` the flags, `name:`) on each, no old name lost, and
/// each page's help made from the names its filter parses.
final class FilterWordsTests: XCTestCase {
    /// Every name a page's filter reads is in its help, and the help
    /// names no key the filter doesn't read.
    private func assertHelpCovers<Key: ResourceFilterKey>(_: Key.Type, file: StaticString = #filePath, line: UInt = #line) {
        let listed = Key.help.flatMap(\.names)
        XCTAssertEqual(Set(listed), Set(Key.names.keys), "\(Key.self)'s help and its names", file: file, line: line)
        XCTAssertEqual(listed.count, Set(listed).count, "each name once", file: file, line: line)
    }

    func testEveryPagesHelpListsEveryName() {
        assertHelpCovers(DockerFilterKey.self)
        assertHelpCovers(KubeFilterKey.self)
        assertHelpCovers(KubeGitOpsFilter.Key.self)
        assertHelpCovers(ActivityFilterKey.self)
    }

    func testTheSharedWordsOnEveryPage() {
        // `status:` the lifecycle, `is:` flags (Docker's and Kubernetes'
        // also read a status, as before), `name:`.
        XCTAssertEqual(DockerFilterKey.names["status"], .status)
        XCTAssertEqual(KubeFilterKey.names["status"], .status)
        XCTAssertEqual(KubeGitOpsFilter.Key.names["status"], .state)
        XCTAssertEqual(ActivityFilterKey.names["status"], .state)
        XCTAssertEqual(ActivityFilterKey.names["is"], .flag)
        XCTAssertEqual(KubeFilterKey.names["is"], .flag)
        for names in [Set(DockerFilterKey.names.keys), Set(KubeFilterKey.names.keys), Set(KubeGitOpsFilter.Key.names.keys), Set(ActivityFilterKey.names.keys)] {
            XCTAssertTrue(names.isSuperset(of: ["status", "state", "is", "name"]), "\(names.sorted())")
        }
        // No abbreviation removed: `s:` is still Docker's service and
        // Kubernetes' status.
        XCTAssertEqual(DockerFilterKey.names["s"], .service)
        XCTAssertEqual(KubeFilterKey.names["s"], .status)
        XCTAssertEqual(DockerFilterKey.names["is"], .status)
        XCTAssertEqual(ActivityFilterKey.names["n"], .name)
    }

    func testAlternativesAreEveryPages() {
        let filter = ResourceFilter<KubeFilterKey>("label:App=Web status:Running|Pending -ns:a|b")
        let status = filter.terms[1]
        XCTAssertEqual(status.alternatives, ["running", "pending"])
        XCTAssertEqual(status.choices.map(\.raw), ["Running", "Pending"], "each choice keeps what was typed")
        XCTAssertEqual(filter.terms[0].choices.map(\.raw), ["App=Web"], "no | : the term itself")
        // A pod in namespace c, Pending.
        func pod(_ term: ResourceFilter<KubeFilterKey>.Term) -> Bool {
            switch term.key {
            case .status: term.value == "pending"
            case .namespace: term.value == "c"
            default: true
            }
        }
        XCTAssertTrue(filter.matchesAny(by: pod), "Running|Pending: either; -ns:a|b: neither")
        XCTAssertFalse(filter.matchesAny { term in term.key != .namespace || term.value == "b" }, "-ns:a|b: neither")
        XCTAssertEqual(ResourceFilter<KubeFilterKey>("status:|").terms.first?.alternatives, ["|"], "no choices: the value as it is")
    }

    func testTheHelpLines() {
        let status = DockerFilterKey.help.first { $0.names.first == "status" }
        XCTAssertEqual(status?.names, ["status", "state", "is"], "the name, then the others longest first")
        XCTAssertEqual(status?.name, "status:")
        XCTAssertTrue(status?.line.hasSuffix(" — also state:, is:") == true, status?.line ?? "")
        XCTAssertEqual(DockerFilterKey.help.first { $0.names.first == "port" }?.line, "a published or exposed port: port:5432", "no other name, no \"also\"")

        let group = KeySheet.filterWords(DockerFilterKey.help)
        XCTAssertEqual(group.title, KeySheet.filterGroup)
        XCTAssertEqual(group.rows.prefix(3).map(\.key), ["words", "-word", "a|b"], "what every page reads alike, first")
        XCTAssertEqual(group.rows.first { $0.key == "project:" }?.title, "the compose project — also stack:, p:")

        let tooltip = ResourceFilterWord.tooltip(ActivityFilterKey.help, example: ActivityKey.filterExample)
        XCTAssertTrue(tooltip.hasPrefix("name:node|bun"), tooltip)
        XCTAssertTrue(tooltip.contains("Keys: name: status: is:"), tooltip)
        XCTAssertTrue(tooltip.hasSuffix("? lists what each takes"), tooltip)
    }

    @MainActor func testTheKubernetesPagesWordsFollowItsSection() {
        XCTAssertTrue(KubeFilterKey.help.contains { $0.names.first == "ns" })
        XCTAssertTrue(KubeGitOpsFilter.Key.help.contains { $0.names.first == "tool" })
    }

    func testTerraformsPlanFilterTakesEither() {
        let query = TerraformPlanRows.Query("type:aws_s3|aws_iam module:root|vpc")
        XCTAssertTrue(query.matches(address: "aws_iam_role.x", previous: nil, type: "aws_iam_role", module: nil, provider: "aws"))
        XCTAssertTrue(query.matches(address: "module.vpc.aws_s3_bucket.x", previous: nil, type: "aws_s3_bucket", module: "module.vpc", provider: "aws"))
        XCTAssertFalse(query.matches(address: "aws_lambda_function.x", previous: nil, type: "aws_lambda_function", module: nil, provider: "aws"))
        XCTAssertFalse(query.matches(address: "module.db.aws_s3_bucket.x", previous: nil, type: "aws_s3_bucket", module: "module.db", provider: "aws"))
        XCTAssertEqual(TerraformPlanRows.Query.help.map(\.name), ["type:", "module:", "provider:", "line:"])
    }
}
