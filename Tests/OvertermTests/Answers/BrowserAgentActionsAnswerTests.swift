import XCTest

@testable import Overterm

/// What the Agent tab says of each call an agent made on a page
/// (`BrowserAgentActions`' words), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
@MainActor
final class BrowserAgentActionsAnswerTests: XCTestCase {
    private static let calls: [(String, String, [String: Any]?)] = [
        ("browser_navigate", #"{"url":"https://u:pw@a.test/x?token=abc"}"#, nil),
        ("browser_snapshot", "{}", nil),
        ("browser_click", #"{"ref":"e3"}"#, ["name": "Save", "secret": false]),
        ("browser_click", #"{"ref":"e3"}"#, nil),
        ("browser_click", #"{}"#, nil),
        ("browser_type", #"{"ref":"e5","text":"hunter2","submit":true}"#, ["name": "Password", "secret": true]),
        ("browser_type", #"{"ref":"e5","text":"hunter2"}"#, ["name": "api token", "secret": false]),
        ("browser_type", #"{"ref":"e6","text":"Ada\nLovelace"}"#, ["name": "Name", "secret": false]),
        ("browser_type", #"{"ref":"e6","text":""}"#, ["name": "Name", "secret": false]),
        ("browser_type", #"{"ref":"e6","text":"ghp_abcdefghijklmnopqrstuvwxyz0123456789"}"#, ["name": "Note", "secret": false]),
        ("browser_screenshot", "{}", nil), ("browser_console", #"{"errors_only":true}"#, nil), ("browser_console", "{}", nil),
        ("browser_network", #"{"id":4}"#, nil), ("browser_network", "{}", nil), ("browser_network_request", #"{"id":4}"#, nil),
        ("browser_evaluate", #"{"script":"document.title\n  + 1"}"#, nil), ("browser_back", "{}", nil), ("browser_reload", "{}", nil),
        ("browser_tabs", "{}", nil), ("browser_tab_new", "{}", nil), ("browser_tab_new", #"{"url":"localhost:3000"}"#, nil),
        ("browser_tab_select", #"{"index":2}"#, nil), ("browser_tab_close", #"{}"#, nil),
        ("browser_wait", #"{"selector":".done","text":"Ready","url":"/x","load":true,"network_idle":true,"gone":true}"#, nil),
        ("browser_wait", "{}", nil), ("browser_scroll", #"{"ref":"e2"}"#, ["name": "List", "secret": false]),
        ("browser_scroll", #"{"direction":"down","amount":300}"#, nil), ("browser_scroll", #"{"to":"bottom"}"#, nil), ("browser_scroll", "{}", nil),
        ("browser_hover", #"{"ref":"e1"}"#, nil), ("browser_press", #"{"key":"Enter"}"#, nil),
        ("browser_press", #"{"key":"Control+a","ref":"e4"}"#, ["name": "Search", "secret": false]),
        ("browser_select", #"{"ref":"e7","values":["S","M","L","XL","XXL","3XL"]}"#, ["name": "Size", "secret": false]),
        ("browser_select", #"{"ref":"e7","value":"M"}"#, ["name": "PIN", "secret": true]), ("browser_dialog", "{}", nil),
        ("browser_dialog", #"{"accept":false,"text":"secret"}"#, nil), ("browser_cookies", "{}", nil), ("browser_storage", #"{"values":true}"#, nil),
        ("browser_storage", "{}", nil), ("browser_storage_set", #"{"kind":"session","key":"token","value":"x"}"#, nil),
        ("browser_storage_set", #"{"kind":"local","key":"theme","remove":true}"#, nil), ("browser_something_new", "{}", nil),
    ]

    func testDescribed() throws {
        var cases: [SharedAnswers.Case] = []
        for (tool, arguments, target) in Self.calls {
            let given = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(arguments.utf8)) as? [String: Any])
            let said = target.map {
                BrowserAgentActions.Target(ref: given["ref"] as? String ?? "", name: $0["name"] as! String, secret: $0["secret"] as! Bool)
            }
            cases.append(
                SharedAnswers.Case(
                    ["tool": tool, "arguments": given, "target": target ?? NSNull()] as [String: Any],
                    BrowserAgentActions.describe(tool: tool, arguments: given, target: said)))
        }
        SharedAnswers.check("browser", "agent-action-describe", cases)
    }

    func testLines() {
        var actions = BrowserAgentActions()
        let at = Date(timeIntervalSince1970: 0)
        actions.append(tool: "browser_click", action: "click e3 “Save”", asker: "Claude Code in the tab “api”", outcome: .done, at: at)
        actions.append(tool: "browser_navigate", action: "navigate https://a.test/", asker: "Codex", outcome: .refused("The person didn't allow a.test"), at: at)
        actions.append(tool: "browser_type", action: "type", asker: "Codex", outcome: .failed(""), at: at)
        for _ in 0..<500 { actions.append(tool: "browser_tabs", action: "list tabs", asker: "Codex", outcome: .done, at: at) }
        let lines = actions.lines.map { $0.replacingOccurrences(of: BrowserAgentActions.time.string(from: at), with: "TIME") }
        SharedAnswers.check(
            "browser", "agent-action-lines",
            [
                SharedAnswers.Case(["first": 3], Array(lines.prefix(3))),
                SharedAnswers.Case(["dropped": actions.dropped], [actions.rows.count, actions.dropped]),
            ])
    }
}
