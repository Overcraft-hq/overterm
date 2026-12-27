import XCTest

@testable import Overterm
@testable import OvertermCore

/// A tab's listeners as servers (`BrowserServers`: named by what runs
/// them, the agents' own left out) and an agent driving a page
/// (`BrowserDriving`'s words and rules), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md). Every name here is made up.
final class BrowserServersAnswerTests: XCTestCase {
    func testAgentListeners() {
        let names = [
            "claude", "codex", "opencode", "pi", "gemini", "Claude", " claude ", "2.1.358", "1.0", "1", "1.", ".1", "1..2", "v1.2", "١.٢",
            "node", "vite", "mcp-server-github", "MyMCP", "postgres", "", "  ",
        ]
        SharedAnswers.check(
            "browser", "agent-listener",
            names.map {
                SharedAnswers.Case($0, ["agent": BrowserServers.isAgentListener(process: $0), "version": BrowserServers.looksLikeVersion($0)])
            })
    }

    func testServersNamed() {
        let listeners: [(String, String, Int, String?, Bool)] = [
            ("vite", "127.0.0.1:5173", 5173, nil, false), ("node", "localhost:3000", 3000, nil, false), ("", "[::1]:8080", 8080, nil, false),
            (" rails ", "0.0.0.0:3000", 3000, nil, false), ("postgres", "127.0.0.1:5432", 5432, "db-1", false), ("", "127.0.0.1:6379", 6379, "cache", false),
            ("svc/web", "127.0.0.1:8080", 8080, nil, true), ("", "localhost:9090", 9090, nil, true), ("api", "192.168.1.4:8000", 8000, "api-1", true),
            ("", "10.0.0.2:80", 80, nil, false), ("x", "127.0.0.2:1", 1, nil, false),
        ]
        SharedAnswers.check(
            "browser", "server-named",
            listeners.map { process, endpoint, port, container, forward in
                let named = BrowserServers.name(process: process, endpoint: endpoint, port: port, container: container, isForward: forward)
                return SharedAnswers.Case(
                    ["process": process, "endpoint": endpoint, "port": port, "container": container ?? NSNull(), "forward": forward] as [String: Any],
                    ["name": named.name, "place": named.place, "via": named.via])
            })
    }

    func testDriving() {
        let states: [(String, String?, Bool)?] = [
            nil, ("Claude Code in the tab “feat/x”", nil, true), ("claude Code in the tab “main”", "clicked “Save”", false), ("codex", "", true),
            ("ünal's agent", "typed into “Search”", true), ("", nil, false),
        ]
        var cases: [SharedAnswers.Case] = []
        for state in states {
            for takenOver in [false, true] {
                let made = state.map { BrowserDriving.State(asker: $0.0, lastAction: $0.1, running: $0.2) }
                let input: [String: Any] = [
                    "state": state.map { ["asker": $0.0, "lastAction": $0.1 ?? NSNull(), "running": $0.2] as [String: Any] } ?? NSNull(),
                    "takenOver": takenOver,
                ]
                cases.append(
                    SharedAnswers.Case(
                        input,
                        [
                            "words": made.map { BrowserDriving.words($0, takenOver: takenOver) } ?? NSNull(),
                            "shows": BrowserDriving.shows(made, takenOver: takenOver),
                        ] as [String: Any]))
            }
        }
        cases += ["browser_tabs", "browser_click", "browser_tab_select", ""].map {
            SharedAnswers.Case(["allowsWhileTakenOver": $0], BrowserDriving.allowsWhileTakenOver($0))
        }
        cases += [(3, 0, 0), (1, 1, 1)].map {
            SharedAnswers.Case(["summary": [$0.0, $0.1, $0.2]], BrowserDriving.summary(actions: $0.0, refused: $0.1, failed: $0.2))
        }
        cases += [
            SharedAnswers.Case("takenOverRefusal", BrowserDriving.takenOverRefusal),
            SharedAnswers.Case("stoppedByPerson", BrowserDriving.stoppedByPerson),
            SharedAnswers.Case("takenOverInFlight", BrowserDriving.takenOverInFlight),
            SharedAnswers.Case("linger", BrowserDriving.linger),
        ]
        cases += BrowserDriving.Position.allCases.map { SharedAnswers.Case(["position": $0.rawValue], $0.label) }
        SharedAnswers.check("browser", "driving", cases)
    }
}
