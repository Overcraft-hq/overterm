import XCTest

@testable import Overterm
@testable import OvertermCore

/// BROW-N5: what agents did on a page — each browser tool's row, what is
/// masked in it, the bound, and that every call through the bridge is
/// recorded on the page it acted on.
@MainActor
final class BrowserAgentActionsTests: XCTestCase {
    private let save = BrowserAgentActions.Target(ref: "e3", name: "Save", secret: false)

    func testAClickSaysItsRefAndName() {
        XCTAssertEqual(BrowserAgentActions.describe(tool: "browser_click", arguments: ["ref": "e3"], target: save), "click e3 “Save”")
        XCTAssertEqual(BrowserAgentActions.describe(tool: "browser_click", arguments: ["ref": "e9"], target: nil), "click e9")
    }

    func testTypedTextIsShownIntoItsFieldAndMaskedInASecretOne() {
        let email = BrowserAgentActions.Target(ref: "e4", name: "Email", secret: false)
        XCTAssertEqual(
            BrowserAgentActions.describe(tool: "browser_type", arguments: ["ref": "e4", "text": "ada@example.com"], target: email),
            "type into e4 “Email”: “ada@example.com”")
        let password = BrowserAgentActions.Target(ref: "e5", name: "Password", secret: true)
        let typed = BrowserAgentActions.describe(tool: "browser_type", arguments: ["ref": "e5", "text": "hunter2-Quokka", "submit": true], target: password)
        XCTAssertEqual(typed, "type into e5 “Password”: ‹hidden›, then Enter")
        // A field the page didn't mark, its name says secret.
        let named = BrowserAgentActions.Target(ref: "e6", name: "API key", secret: false)
        XCTAssertFalse(
            BrowserAgentActions.describe(tool: "browser_type", arguments: ["ref": "e6", "text": "plainlooking"], target: named).contains("plainlooking"))
        // A token typed into a plain field is scrubbed.
        let token = "ghp_" + "Q7uokkaR9tVw2XyZ4bC6dE8fG0hJ"
        let plain = BrowserAgentActions.describe(tool: "browser_type", arguments: ["ref": "e4", "text": token], target: email)
        XCTAssertFalse(plain.contains("Q7uokkaR9tVw2XyZ4bC6dE8fG0hJ"), plain)
    }

    func testAnEvaluatesScriptIsScrubbedOnOneLineAndCut() {
        let script = "fetch('/x', {headers: {Authorization: 'Bearer abc'}})\n// password=\"s3cret-pass\"\n" + String(repeating: "x", count: 400)
        let row = BrowserAgentActions.describe(tool: "browser_evaluate", arguments: ["script": script], target: nil)
        XCTAssertTrue(row.hasPrefix("evaluate fetch('/x'"), row)
        XCTAssertFalse(row.contains("s3cret-pass"), row)
        XCTAssertFalse(row.contains("\n"), row)
        XCTAssertLessThanOrEqual(row.count, "evaluate ".count + BrowserAgentActions.scriptLength + 1)
    }

    func testANavigationsAddressLosesItsPassword() {
        let row = BrowserAgentActions.describe(tool: "browser_navigate", arguments: ["url": "https://ada:topsecret@example.com/x"], target: nil)
        XCTAssertFalse(row.contains("topsecret"), row)
        XCTAssertTrue(row.hasPrefix("navigate https://ada:"), row)
    }

    func testStorageValuesAndDialogTextAreNeverShown() {
        let set = BrowserAgentActions.describe(
            tool: "browser_storage_set", arguments: ["kind": "local", "key": "theme", "value": "dark-and-secret"], target: nil)
        XCTAssertEqual(set, "set “theme” in localStorage")
        let answer = BrowserAgentActions.describe(tool: "browser_dialog", arguments: ["accept": true, "text": "my pin 1234"], target: nil)
        XCTAssertEqual(answer, "answer the dialog with OK")
    }

    func testEveryBrowserToolHasWords() {
        for tool in BrowserMCP.tools.compactMap({ $0["name"] as? String }) {
            let row = BrowserAgentActions.describe(tool: tool, arguments: ["ref": "e1", "index": 1, "id": 2, "key": "Enter", "values": ["a"]], target: nil)
            XCTAssertFalse(row.isEmpty, tool)
            XCTAssertFalse(row.hasPrefix("browser_"), "\(tool): \(row)")
        }
    }

    func testTheListIsBoundedAndCountsWhatItDropped() {
        var actions = BrowserAgentActions()
        for index in 0..<(BrowserAgentActions.limit + 7) {
            actions.append(tool: "browser_click", action: "click e\(index)", asker: "Claude Code in the tab “api”", outcome: .done)
        }
        XCTAssertEqual(actions.rows.count, BrowserAgentActions.limit)
        XCTAssertEqual(actions.dropped, 7)
        XCTAssertEqual(actions.rows.first?.action, "click e7")
        XCTAssertEqual(actions.rows.last?.action, "click e\(BrowserAgentActions.limit + 6)")
        XCTAssertTrue(actions.lines.first?.contains("7 older actions dropped") == true, actions.lines.first ?? "")
        actions.clear()
        XCTAssertTrue(actions.rows.isEmpty)
        XCTAssertEqual(actions.dropped, 0)
    }

    func testALineSaysOutcomeReasonAndWhoAsked() {
        var actions = BrowserAgentActions()
        actions.append(tool: "browser_navigate", action: "navigate https://shop.example/", asker: "Codex in the tab “web”", outcome: .refused("not allowed"))
        let line = BrowserAgentActions.line(actions.rows[0])
        XCTAssertTrue(line.hasSuffix("navigate https://shop.example/  — refused: not allowed · Codex in the tab “web”"), line)
    }

    func testOutcomesFromReplies() {
        XCTAssertEqual(BrowserAgentActions.outcome(of: ["result": BrowserMCP.textResult("ok")], refusal: nil, asked: nil), .done)
        XCTAssertEqual(
            BrowserAgentActions.outcome(of: ["result": BrowserMCP.errorResult("No element e9")], refusal: nil, asked: nil), .failed("No element e9"))
        XCTAssertEqual(
            BrowserAgentActions.outcome(of: ["error": ["code": -32602, "message": "browser_click needs “ref”."]], refusal: nil, asked: nil),
            .failed("browser_click needs “ref”."))
        if case .refused = BrowserAgentActions.outcome(of: ["result": BrowserMCP.errorResult("x")], refusal: "The person didn't allow it", asked: nil) {
        } else {
            XCTFail("a thrown refusal is refused")
        }
        if case .refused = BrowserAgentActions.outcome(of: ["result": BrowserMCP.errorResult("x")], refusal: nil, asked: .declined) {
        } else {
            XCTFail("a declined question is refused")
        }
    }

    // MARK: Through the bridge

    private func call(_ name: String, _ arguments: [String: Any], browser: AgentBrowser) async -> [String: Any]? {
        await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]], browser: { browser })
    }

    func testEveryCallThroughTheBridgeIsRecordedOnItsPage() async {
        let browser = ActionsBrowser()
        _ = await call("browser_click", ["ref": "e3"], browser: browser)
        _ = await call("browser_type", ["ref": "e5", "text": "hunter2-Quokka"], browser: browser)
        _ = await call("browser_evaluate", ["script": "document.title"], browser: browser)
        _ = await call("browser_click", [:], browser: browser)
        let rows = browser.rows
        XCTAssertEqual(rows.map(\.action), ["click e3 “Save”", "type into e5 “Password”: ‹hidden›", "evaluate document.title", "click (no ref)"])
        XCTAssertEqual(rows.map(\.outcome.words), ["done", "done", "done", "failed"])
        XCTAssertTrue(rows.allSatisfy { $0.asker == "an agent" })
        XCTAssertEqual(browser.marked, ["e3", "e5"])
        XCTAssertFalse(rows.map(\.action).joined().contains("hunter2"))
    }
}

/// A page that marks e3 as Save and e5 as a password field, and keeps its rows.
private final class ActionsBrowser: AgentBrowser, BrowserAgentActionLog {
    var rows: [(action: String, outcome: BrowserAgentActions.Outcome, asker: String)] = []
    var marked: [String] = []
    var agentActionLog: BrowserAgentActionLog? { self }
    func recordAgentAction(tool: String, action: String, asker: String, outcome: BrowserAgentActions.Outcome, permission: String?) {
        rows.append((action, outcome, asker))
    }
    func markAgentTarget(ref: String, ring: Bool) async -> BrowserAgentActions.Target? {
        marked.append(ref)
        return BrowserAgentActions.Target(ref: ref, name: ref == "e3" ? "Save" : "Password", secret: ref == "e5")
    }
    var currentURL: URL? { URL(string: "http://localhost:3000/") }
    func navigate(_ url: URL, timeout: TimeInterval) async throws {}
    func snapshot() async throws -> String { "Page: Demo" }
    func click(ref: String) async throws {}
    func type(ref: String, text: String, submit: Bool) async throws {}
    func evaluate(_ script: String) async throws -> String { "Demo" }
    func screenshot(masked: Bool) async throws -> PageScreenshot { PageScreenshot(png: Data()) }
    var isProductionPinned: Bool { false }
    func consoleText(onlyErrors: Bool, limit: Int) -> String { "" }
    func goBack() {}
    func reload() {}
    func waitForLoad(timeout: TimeInterval) async throws {}
    func tabsDescription(showing: (URL) -> String) -> String { "" }
    func url(ofTab index: Int) -> URL? { nil }
    func openTab(_ url: URL?, timeout: TimeInterval) async throws {}
    func selectTab(_ index: Int) throws {}
    func closeTab(_ index: Int) throws {}
    func holdAgentGuard(_ allows: @escaping (URL) -> Bool) {}
    func releaseAgentGuard(after seconds: TimeInterval) {}
    func takeBlockedNavigation() -> BlockedNavigation? { nil }
    func follow(_ blocked: BlockedNavigation, timeout: TimeInterval) async throws {}
}
