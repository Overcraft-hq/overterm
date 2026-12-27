import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// The command that runs a selection under Bruno's own CLI
/// (`APIRunner.bruCommand`) and the runner's bounded options, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md).
final class APIRunnerAnswerTests: XCTestCase {
    static let root = URL(fileURLWithPath: "/work/shop/bruno")

    static func item(_ path: String, folder: Bool) -> APIItem {
        let url = path.isEmpty ? root : root.appendingPathComponent(path)
        return APIItem(url: url, name: url.lastPathComponent, method: folder ? nil : "GET", children: folder ? [] : nil)
    }

    static let selections: [([String], [Bool], String?)] = [
        ([""], [true], nil), (["users/Get user.bru"], [false], "Local"), (["users", "orders/Create.bru"], [true, false], "it's prod"),
        (["a b/c'd.bru", "x/./y.bru"], [false, false], nil), ([], [], "Local"),
    ]

    @MainActor func testBruCommandsAndOptions() {
        let collection = BrunoCollection(root: Self.root, name: "Shop", ignore: [], tree: Self.item("", folder: true), environments: [], scriptFlow: "sandwich")
        var cases: [SharedAnswers.Case] = Self.selections.map { paths, folders, environment in
            let items = zip(paths, folders).map { Self.item($0, folder: $1) }
            return SharedAnswers.Case(
                ["paths": paths, "folders": folders, "environment": environment.map { $0 as Any } ?? NSNull()],
                APIRunner.bruCommand(for: items, in: collection, environment: environment))
        }
        for (delay, iterations) in [(0, 1), (-5, 0), (70_000, 500), (250, 3)] {
            let bounded = APIRunner.Options(stopAtFirstFailure: true, delay: delay, iterations: iterations).bounded
            cases.append(SharedAnswers.Case(["delay": delay, "iterations": iterations], [bounded.delay, bounded.iterations, bounded.stopAtFirstFailure] as [Any]))
        }
        SharedAnswers.check("api", "runner", cases)
    }
}
