import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// The rail's Docker panel, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): which containers outside the checkout went wrong
/// while watched (`DockerElsewhereFailures`, with the stops asked for —
/// `DockerStopsAsked`), and what their section is called
/// (`DockerPanelView.elsewhereTitle`). Every input is made up.
final class DockerPanelAnswerTests: XCTestCase {
    private static func decode<T: Decodable>(_ type: T.Type, _ value: Any) -> T {
        let data = try! JSONSerialization.data(withJSONObject: value)
        return try! JSONDecoder().decode(type, from: data)
    }

    private static func container(_ id: String, _ state: String, _ status: String, tests: Bool = false) -> [String: Any] {
        var it: [String: Any] = ["Id": id, "Names": ["/" + id], "Image": "x", "Created": 1, "State": state, "Status": status]
        if tests { it["Labels"] = ["org.testcontainers": "true"] }
        return it
    }

    private static func note(_ at: Double, _ containers: [[String: Any]]) -> [String: Any] { ["at": at, "note": containers] }

    private static func stop(_ at: Double, _ id: String, action: String = "kill", type: String = "container") -> [String: Any] {
        ["at": at, "event": ["Type": type, "Action": action, "Actor": ["ID": id, "Attributes": [:] as [String: String]]]]
    }

    /// Each case a run of steps; the answer, after each, the ids listed.
    func testFailures() {
        let keep = DockerElsewhereFailures.keep
        let asked = DockerAttention.asked
        let up = [
            Self.container("api", "running", "Up 2 minutes"), Self.container("job", "running", "Up 1 minute"),
            Self.container("pg", "running", "Up", tests: true), Self.container("old", "exited", "Exited (1) 3 hours ago"),
        ]
        let down = [
            Self.container("api", "exited", "Exited (137) 1 second ago"), Self.container("job", "exited", "Exited (0) 1 second ago"),
            Self.container("pg", "exited", "Exited (137) 1 second ago", tests: true), Self.container("old", "exited", "Exited (1) 3 hours ago"),
        ]
        let two = [Self.container("api", "running", "Up 2 minutes"), Self.container("web", "running", "Up 2 minutes")]
        let twoDown = [Self.container("api", "exited", "Exited (137) 1 second ago"), Self.container("web", "exited", "Exited (137) 1 second ago")]
        let unhealthy = [Self.container("web", "running", "Up 5 minutes (unhealthy)")]
        let healthy = [Self.container("web", "running", "Up 6 minutes (healthy)")]
        let runs: [[[String: Any]]] = [
            [Self.note(0, up), Self.note(10, down), Self.note(10 + keep - 1, down), Self.note(10 + keep + 1, down)],
            [Self.note(0, two), Self.stop(1, "api"), Self.note(11, twoDown)],
            [Self.note(0, two), Self.stop(1, "api", action: "stop"), Self.stop(2, "web", type: "image"), Self.note(11, twoDown)],
            [Self.note(0, two), Self.stop(1, "web", action: "die"), Self.note(11, twoDown)],
            [Self.note(0, [two[0]]), Self.stop(1, "api"), Self.note(1 + asked + 1, [twoDown[0]])],
            [
                Self.note(0, unhealthy), Self.note(keep * 2, unhealthy), ["dismiss": "web"], Self.note(keep * 3, unhealthy),
                Self.note(keep * 3, healthy), Self.note(keep * 3, unhealthy),
            ],
            [Self.note(0, [Self.container("x", "restarting", "Restarting (1) 2 seconds ago")]), Self.note(5, [Self.container("x", "dead", "Dead")])],
            [Self.note(0, [Self.container("x", "running", "Up")]), Self.note(5, [Self.container("x", "exited", "Exited")])],
            [Self.note(0, [Self.container("x", "running", "Up")]), Self.note(5, [Self.container("x", "removing", "Removal In Progress")])],
            [Self.note(0, [Self.container("x", "running", "Up")]), Self.note(5, [])],
            [Self.note(0, [Self.container("x", "running", "Up")]), ["dismiss": "x"], Self.note(5, [Self.container("x", "dead", "Dead")])],
            [Self.note(0, [Self.container("x", "paused", "Up (Paused)")]), Self.note(5, [Self.container("x", "exited", "Exited (2) now")])],
        ]
        SharedAnswers.check(
            "docker", "panel-failures",
            runs.map { steps in
                var failures = DockerElsewhereFailures()
                var stops = DockerStopsAsked()
                let start = Date(timeIntervalSince1970: 1_800_000_000)
                let shown = steps.map { step -> [String] in
                    let at = start.addingTimeInterval(step["at"] as? Double ?? 0)
                    if let id = step["dismiss"] as? String {
                        failures.dismiss(id)
                    } else if let event = step["event"] {
                        stops.note(Self.decode(DockerEvent.self, event), at: at)
                    } else if let containers = step["note"] {
                        failures.note(Self.decode([ContainerSummary].self, containers), now: at, asked: stops)
                    }
                    return failures.since.keys.sorted()
                }
                return SharedAnswers.Case(steps, shown)
            })
    }

    func testTitles() {
        let cases = [(true, false), (true, true), (false, true), (false, false)]
        SharedAnswers.check(
            "docker", "panel-elsewhere-title",
            cases.map { showAll, failing in
                SharedAnswers.Case(["showAll": showAll, "failing": failing], DockerPanelView.elsewhereTitle(showAll: showAll, failing: failing))
            })
    }
}
