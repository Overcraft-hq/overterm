import Foundation
import XCTest

@testable import OvertermDocker

/// What a container's Events tab keeps of the engine's events, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md): an event as an entry
/// (`DockerEventLog.entry`), said in words (`DockerEventLog.summary`), and
/// whether the tab marks it failed (`DockerEventsPane.failed`). Every input
/// is made up.
final class DockerEventLogAnswerTests: XCTestCase {
    private static func event(_ type: String, _ action: String, _ id: String, _ attributes: [String: String]?, time: Int?, nano: Int?) -> DockerEvent {
        DockerEvent(Type: type, Action: action, Actor: .init(ID: id, Attributes: attributes), time: time, timeNano: nano)
    }

    private static func input(_ type: String, _ action: String, _ id: String, _ attributes: [String: String]?, time: Int?, nano: Int?) -> [String: Any] {
        [
            "type": type, "action": action, "id": id, "attributes": attributes.map { $0 as Any } ?? NSNull(), "time": time.map { $0 as Any } ?? NSNull(),
            "timeNano": nano.map { $0 as Any } ?? NSNull(),
        ]
    }

    private static let compose = ["name": "shop-web-1", "com.docker.compose.project": "shop", "com.docker.compose.service": "web", "SECRET_TOKEN": "x"]

    /// (type, action, id, attributes, time, timeNano)
    private static let events: [(String, String, String, [String: String]?, Int?, Int?)] = [
        ("container", "start", "a1", compose, 100, nil),
        ("container", "die", "a1", ["exitCode": "137", "com.docker.compose.project": "shop"], 101, 101_500_000_000),
        ("container", "die", "a1", ["exitCode": "0"], nil, 1_700_000_000_250_000_000),
        ("container", "die", "a1", nil, nil, nil),
        ("container", "kill", "a1", ["signal": "9"], 5, nil),
        ("container", "kill", "a1", [:], 5, nil),
        ("container", "rename", "a1", ["oldName": "/old", "name": "new"], 5, nil),
        ("container", "rename", "a1", ["oldName": "plain"], 5, nil),
        ("container", "rename", "a1", nil, 5, nil),
        ("container", "health_status: healthy", "b2", nil, 6, nil),
        ("container", "health_status: unhealthy", "b2", ["com.docker.compose.project": "shop"], 6, nil),
        ("container", "health_status:", "b2", nil, 6, nil),
        ("container", "health_status", "b2", nil, 6, nil),
        ("container", "health_status:  starting ", "b2", nil, 6, nil),
        ("container", "health_status: a: b", "b2", nil, 6, nil),
        ("container", "health_status: ", "b2", nil, 6, nil),
        ("container", ":health_status", "b2", nil, 6, nil),
        ("container", "create", "c3", nil, 7, nil),
        ("container", "restart", "c3", nil, 7, nil),
        ("container", "stop", "c3", nil, 7, nil),
        ("container", "pause", "c3", nil, 7, nil),
        ("container", "unpause", "c3", nil, 7, nil),
        ("container", "destroy", "c3", nil, 7, nil),
        ("container", "update", "c3", nil, 7, nil),
        ("container", "oom", "c3", nil, 7, nil),
        ("container", "exec_start: sh -c true", "c3", nil, 7, nil),
        ("container", "attach", "c3", nil, 7, nil),
        ("container", "élan", "c3", nil, 7, nil),
        ("container", "ßeta", "c3", nil, 7, nil),
        ("container", "", "c3", nil, 7, nil),
        ("container", " start ", "c3", nil, 7, nil),
        ("image", "pull", "nginx:1.27", ["name": "nginx"], 8, nil),
        ("volume", "create", "data", nil, 8, nil),
        ("network", "connect", "n1", nil, 8, nil),
        ("Container", "start", "c3", nil, 8, nil),
    ]

    private static func entry(_ entry: DockerEventLog.Entry?) -> Any {
        guard let entry else { return NSNull() }
        return [
            "container": entry.container, "name": entry.name.map { $0 as Any } ?? NSNull(), "project": entry.project.map { $0 as Any } ?? NSNull(),
            "service": entry.service.map { $0 as Any } ?? NSNull(), "verb": entry.verb, "summary": entry.summary, "time": entry.time.timeIntervalSince1970,
            "failed": DockerEventsPane.failed(entry),
        ]
    }

    func testEventLog() {
        let now = Date(timeIntervalSince1970: 1000)
        SharedAnswers.check(
            "docker", "event-entry",
            Self.events.map { type, action, id, attributes, time, nano in
                let made = Self.event(type, action, id, attributes, time: time, nano: nano)
                return SharedAnswers.Case(Self.input(type, action, id, attributes, time: time, nano: nano), Self.entry(DockerEventLog.entry(made, id: 0, now: now)))
            })
        SharedAnswers.check(
            "docker", "event-summary",
            Self.events.filter { $0.0 == "container" }.map { type, action, id, attributes, time, nano in
                let made = Self.event(type, action, id, attributes, time: time, nano: nano)
                return SharedAnswers.Case(["action": action, "attributes": attributes.map { $0 as Any } ?? NSNull()], DockerEventLog.summary(made))
            })
    }
}
