import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// Each engine's own settings, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): its class — where it is, raised only by hand,
/// production never by a name —, whether it may be written to, what each
/// write asks there, whether agents may ask to change it, and its card's label
/// (`DockerEngineClassifier`, `DockerEngineGuard`). Every input is made up.
final class DockerEnginesAnswerTests: XCTestCase {
    private static let writes: [(String, DockerWrite)] = [
        ("remove", .remove), ("down", .down), ("prune", .prune), ("exec", .exec), ("stop", .stop), ("restart", .restart), ("change", .change),
        ("other", .other),
    ]

    private static func said(_ gate: DockerWriteGate) -> Any {
        switch gate {
        case .none: "none"
        case .plain: "plain"
        case .typed(let name): ["typed": name]
        case .refused(let why): ["refused": why]
        }
    }

    private static func said(_ value: String?) -> Any { value.map { $0 as Any } ?? NSNull() }

    /// An entry as the setting's JSON has it; a class nobody knows is none.
    private static func entry(_ fields: [String: Any]) -> DockerEngineSettings {
        DockerEngineSettings(
            engineClass: (fields["class"] as? String).flatMap(DockerEngineClass.init(rawValue:)), writable: fields["writable"] as? Bool,
            agentWrites: fields["agentWrites"] as? Bool)
    }

    func testGuards() {
        let entries: [String: [String: Any]] = [
            "acme": ["class": "production", "writable": false], "build-box": ["agentWrites": true], "tcp://10.0.0.4:2376": ["class": "production"],
            "odd": ["class": "staging"], "prod-box": ["writable": true], "live-box": ["class": "production", "agentWrites": true],
            "desktop-linux": ["class": "remote"], "unix:///var/run/docker.sock": ["class": "production"],
        ]
        let cases: [(String, String?, String)] = [
            ("unix:///var/run/docker.sock", nil, "engine"), ("unix:///Users/x/.docker/run/docker.sock", "desktop-linux", "dockerDesktop"),
            ("tcp://127.0.0.1:2375", nil, "engine"), ("unix:///tmp/tunnel.sock", "acme", "engine"), ("tcp://10.0.0.4:2376", nil, "engine"),
            ("ssh://build-box", nil, "engine"), ("ssh://me@build-box", "acme", "engine"), ("ssh://prod-box", nil, "engine"),
            ("ssh://live-box", nil, "orbStack"), ("ssh://elsewhere", nil, "engine"), ("ssh://odd", nil, "engine"),
            ("unix:///var/run/docker.sock", "default", "colima"), ("tcp://docker.prod.example.com:2376", "production", "engine"),
        ]
        let all = entries.mapValues(Self.entry)
        SharedAnswers.check(
            "docker", "engines-guard",
            cases.map { host, context, runtime in
                let endpoint = DockerEndpoint(address: DockerEndpoint.address(of: host), context: context, source: "test")
                let engine = DockerEngineGuard(endpoint: endpoint, runtime: DockerRuntime(rawValue: runtime) ?? .engine, settings: all)
                var gates: [String: Any] = [:]
                for (name, write) in Self.writes { gates[name] = Self.said(engine.gate(write)) }
                return SharedAnswers.Case(
                    ["host": host, "context": Self.said(context), "runtime": runtime, "entries": entries],
                    [
                        "class": engine.engineClass.rawValue, "writable": engine.writable, "agentWritesSet": engine.agentWritesSet.map { $0 as Any } ?? NSNull(),
                        "name": engine.name, "scope": engine.scope, "questionScope": engine.questionScope, "label": Self.said(engine.label),
                        "readOnly": Self.said(engine.readOnlyReason), "gates": gates,
                        "agentRefusal": ["on": Self.said(engine.agentRefusal(agentWrites: true)), "off": Self.said(engine.agentRefusal(agentWrites: false))],
                    ])
            })
    }

    func testWritesOfActions() {
        let actions: [DockerEngine.ContainerAction] = [.start, .stop, .restart, .pause, .unpause, .kill]
        SharedAnswers.check(
            "docker", "engines-write-of",
            actions.map { action in
                let write = DockerWrite.of(action)
                return SharedAnswers.Case(action.rawValue, Self.writes.first { $0.1 == write }?.0 ?? "?")
            })
    }
}
