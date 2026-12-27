import XCTest

@testable import Overterm
@testable import OvertermCore

/// Where an agent's browser goes without asking (`AgentHosts`: a page's
/// host, `browser.agentHosts`' patterns, the question's words) and what
/// this run's answers make of it (`AgentHostGate`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md). Every host here is made up.
final class BrowserAgentHostsAnswerTests: XCTestCase {
    func testHostsAndPatterns() {
        let urls = [
            "http://localhost:3000/", "https://App.Localhost/", "http://[::1]:8080/", "http://127.0.0.1", "https://example.test./x", "file:///tmp/a",
            "about:blank", "data:text/html,hi", "javascript:void(0)", "blob:https://x.test/1", "ws://localhost/", "https://user:pw@admin.example.test/",
            "http://", "https://0.0.0.0:9/",
        ]
        var cases = urls.map { text in
            SharedAnswers.Case(["host": text], URL(string: text).map { AgentHosts.host(of: $0) ?? NSNull() as Any } ?? "unreadable")
        }
        let texts = [
            "localhost", " LOCALHOST ", "https://example.test:8443/path?q#f", "[::1]:3000", "[::1]", "::1", "fe80::1", "127.0.0.1:80", "example.test.",
            "example.test...", "user@host.test", "a@b@host.test:1", "*.localhost", "*", "", "host/path", "host?x", "host#y", "[unclosed",
        ]
        cases += texts.map { SharedAnswers.Case(["normalized": $0], AgentHosts.normalized($0)) }
        let hosts = ["localhost", "app.localhost", "a.b.localhost", "localhost.evil.test", "example.test", "admin.example.test", "::1", "127.0.0.1", ""]
        let patterns = [
            "localhost", "*.localhost", "*", "*.example.test", "example.test", "https://Example.Test/", "[::1]", "127.0.0.1:3000", "", "*.", ".localhost",
        ]
        for host in hosts {
            cases.append(SharedAnswers.Case(["host": host, "patterns": patterns], patterns.filter { AgentHosts.matches(host, $0) }))
            cases.append(SharedAnswers.Case(["host": host, "defaults": true], AgentHosts.allows(host, in: AgentHosts.defaults)))
        }
        let shown = [
            "https://user:pw@admin.example.test:8443/a/b?token=1#frag", "http://localhost:3000", "https://x.test/p%20q?x", "file:///tmp/a?b",
            "about:blank",
        ]
        cases += shown.map { SharedAnswers.Case(["shown": $0], AgentHosts.shown(URL(string: $0)!)) }
        cases += [
            SharedAnswers.Case("defaults", AgentHosts.defaults), SharedAnswers.Case("guardTail", AgentHosts.guardTail),
            SharedAnswers.Case(["declined": "admin.example.test"], AgentHosts.declined("admin.example.test")),
            SharedAnswers.Case(
                ["repeatAfterAllowing": "admin.example.test", "method": "POST"], AgentHosts.repeatAfterAllowing("admin.example.test", method: "POST")),
        ]
        SharedAnswers.check("browser", "agent-hosts", cases)
    }

    @MainActor func testQuestion() {
        let asked: [(String, String, String)] = [
            ("admin.example.test", "https://user:pw@admin.example.test/users?token=1#x", "open a page"),
            ("x.test", "http://x.test:81/a", "click “Delete”"),
        ]
        SharedAnswers.check(
            "browser", "agent-host-question",
            asked.map { host, url, doing in
                let question = AgentHosts.question(host: host, url: URL(string: url)!, doing: doing)
                return SharedAnswers.Case(
                    ["host": host, "url": url, "doing": doing],
                    ["title": question.title, "detail": question.detail, "button": question.button, "cancel": question.cancel])
            })
    }

    /// A run of calls, each its address and what the person answers if
    /// asked: whether it was asked, and what the call came to.
    @MainActor func testGateRuns() async {
        let runs: [([String], [(String, Bool)])] = [
            (AgentHosts.defaults, [("http://localhost:3000/", false), ("file:///tmp/a", false), ("https://admin.example.test/", true), ("https://admin.example.test/x", false)]),
            (AgentHosts.defaults, [("https://evil.test/", false), ("https://evil.test/again", true), ("http://EVIL.test:81/", true), ("https://other.test/", true)]),
            (["*.example.test"], [("https://example.test/", true), ("https://a.example.test/", false), ("http://localhost/", false), ("http://localhost/", true)]),
            ([], [("about:blank", false), ("data:text/html,x", false), ("https://x.test/", false)]),
        ]
        var cases: [SharedAnswers.Case] = []
        for (list, calls) in runs {
            let gate = AgentHostGate()
            var steps: [[String: Any]] = []
            for (address, answer) in calls {
                let url = URL(string: address)!
                var asked: String? = nil
                gate.ask = { question in
                    asked = question.title
                    return answer ? "allowed" : nil
                }
                let before = gate.allows(url, list: list)
                var outcome = "ok"
                do {
                    try await gate.check(url, list: list, doing: "open a page")
                } catch let refused as AgentHostRefused {
                    outcome = refused.message
                } catch {
                    outcome = "error"
                }
                steps.append(["allowedBefore": before, "asked": asked ?? NSNull(), "outcome": outcome, "allowedAfter": gate.allows(url, list: list)])
            }
            cases.append(
                SharedAnswers.Case(
                    ["list": list, "calls": calls.map { [$0.0, $0.1] as [Any] }] as [String: Any],
                    ["steps": steps, "answers": gate.answers] as [String: Any]))
        }
        SharedAnswers.check("browser", "agent-host-gate", cases)
    }
}
