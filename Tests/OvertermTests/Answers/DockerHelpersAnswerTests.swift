import Foundation
import XCTest

@testable import OvertermDocker

/// Which of Overterm's own helpers a run before this one left behind
/// (`DockerHelpers.leftBehind`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). `this-run` in an input stands for this run's mark,
/// `DockerHelpers.run`, which is new at every launch. Every input is made up.
final class DockerHelpersAnswerTests: XCTestCase {
    static let now = 1_800_000_000

    func testLeftBehind() throws {
        let labelSets: [[String: String]?] = [
            nil, ["overterm.helper": "1"], ["overterm.helper": "1", "overterm.run": "this-run"],
            ["overterm.helper": "1", "overterm.run": "0b3c9f2e-5a7d-4e1b-9c3a-2f6d8e4a1b7c"],
            ["overterm.helper": "1", "overterm.run": ""], ["overterm.helper": "0", "overterm.run": "0b3c"], ["overterm.helper": "true"],
            ["overterm.run": "0b3c"], ["com.docker.compose.project": "shop"],
        ]
        let states = ["running", "exited", "created", "paused", "dead", "restarting", "removing", "Running", "weird"]
        let ages = [0, 599, 600, 601, 3600]
        var cases: [SharedAnswers.Case] = []
        var index = 0
        for labels in labelSets {
            for state in states {
                for age in ages {
                    index += 1
                    let helper = Self.helper("h\(index)", labels: labels, state: state, created: Self.now - age)
                    cases.append(SharedAnswers.Case(["helpers": [helper], "now": Self.now], try Self.leftBehind([helper])))
                }
            }
        }
        let mixed: [[String: Any]] = [
            Self.helper("c", labels: ["overterm.helper": "1"], state: "created", created: Self.now - 4000),
            Self.helper("a", labels: ["overterm.helper": "1", "overterm.run": "this-run"], state: "created", created: Self.now - 4000),
            Self.helper("b", labels: ["overterm.helper": "1", "overterm.run": "old"], state: "exited", created: Self.now - 700),
            Self.helper("d", labels: ["overterm.helper": "1", "overterm.run": "old"], state: "running", created: Self.now - 700),
            Self.helper("e", labels: nil, state: "exited", created: 0),
        ]
        cases.append(SharedAnswers.Case(["helpers": mixed, "now": Self.now], try Self.leftBehind(mixed)))
        cases.append(SharedAnswers.Case(["helpers": [] as [Any], "now": Self.now], try Self.leftBehind([])))
        SharedAnswers.check("docker", "helpers-left-behind", cases)
    }

    static func helper(_ id: String, labels: [String: String]?, state: String, created: Int) -> [String: Any] {
        var helper: [String: Any] = ["Id": id, "Names": ["/overterm-helper-\(id)"], "Image": "alpine", "Created": created, "State": state, "Status": ""]
        if let labels { helper["Labels"] = labels }
        return helper
    }

    /// `this-run` made this run's mark, read as the engine's list is read.
    static func leftBehind(_ helpers: [[String: Any]]) throws -> [String] {
        let marked = helpers.map { helper -> [String: Any] in
            var helper = helper
            if var labels = helper["Labels"] as? [String: String], labels["overterm.run"] == "this-run" {
                labels["overterm.run"] = DockerHelpers.run
                helper["Labels"] = labels
            }
            return helper
        }
        let data = try JSONSerialization.data(withJSONObject: marked)
        let summaries = try JSONDecoder().decode([ContainerSummary].self, from: data)
        return DockerHelpers.leftBehind(summaries, now: Date(timeIntervalSince1970: Double(now)))
    }
}
