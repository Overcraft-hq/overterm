import XCTest

@testable import Overterm
@testable import OvertermCore

/// `browser_network_request`: one request's headers masked, its body asked
/// once a host (every time on production) and masked where it looks
/// secret; no response body.
@MainActor
final class BrowserRequestDetailTests: XCTestCase {
    private let browser = DetailBrowser()
    private var asked: [WriteConfirmation] = []
    private var answer: String? = ""

    static let bearer = "Bearer s3cr3t-bearer-value-9f8e7d"
    static let password = "hunter2-password-value"
    static let apiKey = "api-key-value-q1w2e3"
    static let github = "ghp_" + String(repeating: "A1b2", count: 9)

    override func setUp() async throws {
        BrowserBodyGate.shared.reset()
        AgentHostGate.shared.reset()
        asked = []
        answer = ""
        BrowserBodyGate.shared.ask = { [unowned self] confirmation in
            self.asked.append(confirmation)
            return self.answer
        }
        let json = #"{"name":"Ada","password":"\#(Self.password)","nested":{"api_key":"\#(Self.apiKey)","note":"token \#(Self.github)"},"pin":1234}"#
        browser.log = BrowserNetworkLog()
        browser.log.apply(
            .sent(
                loadID: 1, url: URL(string: "http://localhost:3000/api/login")!, method: "POST", kind: .fetch, mainFrame: false,
                headers: [.init("Authorization", Self.bearer), .init("Content-Type", "application/json")], body: Data(json.utf8), bodySize: json.utf8.count,
                fromCache: false, at: Date()))
        browser.log.apply(.completed(loadID: 1, error: nil, status: 200, headers: [.init("Set-Cookie", "sid=abc-cookie-778")], mimeType: nil, at: Date()))
        let form = "user=ada&password=\(Self.password)&remember=1"
        browser.log.apply(
            .sent(
                loadID: 2, url: URL(string: "http://localhost:3000/form")!, method: "POST", kind: .document, mainFrame: false,
                headers: [.init("Content-Type", "application/x-www-form-urlencoded")], body: Data(form.utf8), bodySize: form.utf8.count, fromCache: false,
                at: Date()))
        browser.log.apply(
            .sent(
                loadID: 3, url: URL(string: "http://localhost:3000/style.css")!, method: "GET", kind: .stylesheet, mainFrame: false, headers: [], body: nil,
                bodySize: 0, fromCache: false, at: Date()))
        browser.log.apply(
            .sent(
                loadID: 4, url: URL(string: "https://analytics.example.com/collect")!, method: "POST", kind: .beacon, mainFrame: false, headers: [],
                body: Data("plain".utf8), bodySize: 5, fromCache: false, at: Date()))
    }

    override func tearDown() async throws {
        BrowserBodyGate.shared.reset()
        BrowserBodyGate.shared.ask = { try await MCPApprovals.shared.ask($0) }
        AgentHostGate.shared.reset()
        AgentHostGate.shared.ask = { try await MCPApprovals.shared.ask($0) }
    }

    private func call(_ arguments: [String: Any]) async -> (text: String, error: Bool, protocolError: Bool) {
        let answer = await BrowserMCP.handle(
            ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": "browser_network_request", "arguments": arguments]]) { self.browser }
        let result = answer?["result"] as? [String: Any]
        let text = (result?["content"] as? [[String: Any]])?.compactMap { $0["text"] as? String }.joined(separator: "\n")
        let failure = (answer?["error"] as? [String: Any])?["message"] as? String
        return (text ?? failure ?? "", result?["isError"] as? Bool ?? (failure != nil), failure != nil)
    }

    private func assertClean(_ text: String, file: StaticString = #filePath, line: UInt = #line) {
        for secret in ["s3cr3t-bearer-value-9f8e7d", Self.password, Self.apiKey, Self.github, "abc-cookie-778"] {
            XCTAssertFalse(text.contains(secret), "\(secret) in: \(text)", file: file, line: line)
        }
    }

    func testTheBodyIsAskedOnceAHostThenMasked() async {
        let first = await call(["id": 1])
        XCTAssertFalse(first.error, first.text)
        XCTAssertEqual(asked.count, 1)
        XCTAssertEqual(asked.first?.scope, "localhost:3000")
        XCTAssertEqual(asked.first?.production, false)
        XCTAssertTrue(first.text.contains("Authorization: ••••••") && first.text.contains("Set-Cookie: ••••••"), first.text)
        XCTAssertTrue(first.text.contains(#""name":"Ada""#), "a harmless value stays: \(first.text)")
        XCTAssertTrue(first.text.contains(#""password":"••••••""#) && first.text.contains(#""api_key":"••••••""#), first.text)
        XCTAssertTrue(first.text.contains(BrowserNetworkText.responseBodyLine), first.text)
        assertClean(first.text)
        let form = await call(["id": 2])
        XCTAssertEqual(asked.count, 1, "the same host: not asked again")
        XCTAssertTrue(form.text.contains("user=ada") && form.text.contains("password=••••••") && form.text.contains("remember=1"), form.text)
        assertClean(form.text)
    }

    func testDeclinedIsRefusedWithoutAskingAgainAndHeadersStayFree() async {
        answer = nil
        let declined = await call(["id": 1])
        XCTAssertTrue(declined.error && declined.text.contains("didn't allow"), declined.text)
        XCTAssertFalse(declined.text.contains("Ada"))
        let again = await call(["id": 2])
        XCTAssertTrue(again.error)
        XCTAssertEqual(asked.count, 1)
        let headers = await call(["id": 1, "body": false])
        XCTAssertFalse(headers.error, headers.text)
        XCTAssertTrue(headers.text.contains("Request body: \(browser.log.requests[0].bodySize) bytes (not included)"), headers.text)
        assertClean(headers.text)
        XCTAssertEqual(asked.count, 1, "headers only: nothing asked")
    }

    func testProductionAsksEveryTime() async {
        browser.isProductionPinned = true
        _ = await call(["id": 1])
        _ = await call(["id": 1])
        XCTAssertEqual(asked.count, 2)
        XCTAssertEqual(asked.map(\.production), [true, true])
        XCTAssertTrue(asked[0].detail.contains("asked every time"), asked[0].detail)
    }

    func testNoBodyNoQuestion() async {
        let css = await call(["id": 3])
        XCTAssertFalse(css.error, css.text)
        XCTAssertTrue(css.text.contains("Request body: none"), css.text)
        XCTAssertTrue(asked.isEmpty)
        let missing = await call(["id": 99])
        XCTAssertTrue(missing.error && missing.text.contains("No request #99"), missing.text)
        let wrong = await call([:])
        XCTAssertTrue(wrong.protocolError)
    }

    /// A body sent to a host the agent may not use: that host is asked
    /// first (P11), and declined, nothing of the body is read.
    func testAnUnlistedHostsBodyAsksTheHostFirst() async {
        var hostAsked: [WriteConfirmation] = []
        AgentHostGate.shared.ask = { question in
            hostAsked.append(question)
            return nil
        }
        let said = await call(["id": 4])
        XCTAssertTrue(said.error && said.text.contains("analytics.example.com"), said.text)
        XCTAssertEqual(hostAsked.count, 1)
        XCTAssertTrue(asked.isEmpty, "the body's question never came")
    }

    func testMaskingKeepsShapes() {
        XCTAssertEqual(BrowserNetworkText.agentBody(#"{"token":{"a":1},"ok":true}"#, contentType: nil), #"{"ok":true,"token":"••••••"}"#)
        XCTAssertEqual(BrowserNetworkText.agentBody("a=1&secret=x", contentType: nil), "a=1&secret=••••••")
        XCTAssertEqual(BrowserNetworkText.agentBody("hello world", contentType: "text/plain"), "hello world")
        let long = String(repeating: "a", count: BrowserNetworkText.agentBodyLimit + 10)
        XCTAssertTrue(BrowserNetworkText.agentBody(long, contentType: "text/plain").hasSuffix("shown)"))
        XCTAssertFalse(BrowserNetworkText.agentBody("key \(Self.github)", contentType: "text/plain").contains(Self.github))
    }

    func testListedAndClassed() {
        XCTAssertTrue(BrowserAgentTools.names.contains("browser_network_request"))
        XCTAssertEqual(MCPToolAnnotations.hints(for: "browser_network_request").readOnly, true)
    }
}

@MainActor
private final class DetailBrowser: AgentBrowser {
    var log = BrowserNetworkLog()
    var isProductionPinned = false
    var currentURL: URL? { URL(string: "http://localhost:3000/") }
    func networkLog(ofTab index: Int?) -> BrowserNetworkReading? {
        index == nil ? BrowserNetworkReading(log: log, available: true, url: currentURL) : nil
    }
    func navigate(_ url: URL, timeout: TimeInterval) async throws {}
    func snapshot() async throws -> String { "" }
    func click(ref: String) async throws {}
    func type(ref: String, text: String, submit: Bool) async throws {}
    func evaluate(_ script: String) async throws -> String { "" }
    func screenshot(masked: Bool) async throws -> PageScreenshot { PageScreenshot(png: Data()) }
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
