import XCTest

@testable import Overterm
@testable import OvertermCore

/// The new-page view's and ⌘K's reading of what was typed
/// (`BrowserStartView`: a bare port as one of the tab's servers, whether
/// a query is plainly an address) and the status line's words
/// (`BrowserStatusLine`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class BrowserStartAnswerTests: XCTestCase {
    static let typed = [
        ":5173", ":51", ":5", " :3000 ", ":", ":abc", "5173", ":30001", ":８０", ":0", "localhost", "localhost:3000", "localhost/x", "localhostx",
        "https://", "https://a", "http://x.test", "file:///tmp/a", "www.", "www.a", "www.example.test", "192.168.1.2", "192.168.1.2:8080/x",
        "256.1.1.1", "1.2.3", "1.2.3.4.5", "notes.md", "hello world", "", "  ", "HTTPS://EXAMPLE.TEST", "::1", "10.0.0.1/", ":5173/path",
    ]

    func testTypedPortsAndAddresses() {
        let portSets: [[Int]] = [[], [5173], [5173, 5174, 3000], [3000, 3000, 8080, 51]]
        var cases: [SharedAnswers.Case] = []
        for text in Self.typed {
            for ports in portSets {
                cases.append(
                    SharedAnswers.Case(["typed": text, "ports": ports] as [String: Any], BrowserStartView.server(forTyped: text, ports: ports) ?? NSNull()))
            }
        }
        SharedAnswers.check("browser", "typed-port", cases)
        SharedAnswers.check(
            "browser", "typed-address",
            Self.typed.map {
                SharedAnswers.Case($0, ["barePort": BrowserStartView.isBarePort($0), "looksLikeAddress": BrowserStartView.looksLikeAddress($0)])
            })
    }

    func testStatusLine() {
        var facts: [(String, BrowserStatusLine.Facts)] = []
        func make(_ name: String, _ change: (inout BrowserStatusLine.Facts) -> Void) {
            var value = BrowserStatusLine.Facts()
            change(&value)
            facts.append((name, value))
        }
        make("quiet") { _ in }
        make("logged only") { $0.logged = 4 }
        make("one error") {
            $0.errors = 1
            $0.logged = 9
        }
        make("warnings") { $0.warnings = 3 }
        make("both") {
            $0.errors = 2
            $0.warnings = 5
        }
        make("one request") { $0.requests = 1 }
        make("failures") {
            $0.requests = 127
            $0.failed = 3
        }
        make("no network") { $0.networkAvailable = false }
        make("actions") {
            $0.actions = 6
            $0.refused = 1
            $0.actionsFailed = 1
        }
        make("one action") { $0.actions = 1 }
        make("actions unreached") {
            $0.actions = 4
            $0.agentsReach = false
        }
        make("everything") {
            $0.errors = 1
            $0.warnings = 1
            $0.requests = 2
            $0.failed = 2
            $0.actions = 2
            $0.refused = 2
        }
        var cases: [SharedAnswers.Case] = []
        for (name, value) in facts {
            let input: [String: Any] = [
                "name": name, "errors": value.errors, "warnings": value.warnings, "logged": value.logged, "requests": value.requests, "failed": value.failed,
                "networkAvailable": value.networkAvailable, "actions": value.actions, "refused": value.refused, "actionsFailed": value.actionsFailed,
                "agentsReach": value.agentsReach,
            ]
            var shows: [String: Bool] = [:]
            for mode in BrowserStatusLine.Mode.allCases {
                for drawer in [false, true] {
                    shows["\(mode.rawValue) \(drawer ? "open" : "shut")"] = BrowserStatusLine.shows(mode, facts: value, drawerOpen: drawer)
                }
            }
            cases.append(
                SharedAnswers.Case(
                    input,
                    [
                        "parts": BrowserStatusLine.parts(value).map { ["tab": $0.tab.rawValue, "text": $0.text, "alarming": $0.alarming] as [String: Any] },
                        "text": BrowserStatusLine.text(value), "shows": shows,
                    ] as [String: Any]))
        }
        cases += [true, false].map { SharedAnswers.Case(["tabs": $0], BrowserStatusLine.tabs(agentsReach: $0).map(\.rawValue)) }
        cases += BrowserStatusLine.Tab.allCases.map { SharedAnswers.Case(["tabTitle": $0.rawValue], $0.title) }
        cases += BrowserStatusLine.Mode.allCases.map { SharedAnswers.Case(["modeLabel": $0.rawValue], $0.label) }
        cases += [(0, 0, 0), (0, 0, 1), (1, 1, 0)].map {
            SharedAnswers.Case(["console": [$0.0, $0.1, $0.2]], BrowserStatusLine.console(errors: $0.0, warnings: $0.1, logged: $0.2))
        }
        cases += [(0, 0, true), (1, 1, true), (5, 0, false)].map {
            SharedAnswers.Case(["requests": [$0.0, $0.1, $0.2] as [Any]], BrowserStatusLine.requests(total: $0.0, failed: $0.1, available: $0.2))
        }
        cases += [(0, 0, 0), (1, 0, 3)].map {
            SharedAnswers.Case(["actions": [$0.0, $0.1, $0.2]], BrowserStatusLine.actions($0.0, refused: $0.1, failed: $0.2))
        }
        SharedAnswers.check("browser", "status-line", cases)
    }
}
