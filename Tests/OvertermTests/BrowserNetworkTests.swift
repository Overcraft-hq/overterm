import AppKit
import WebKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// The network log's model, its cURL and its masking (Stage 6).
final class BrowserNetworkLogTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_000_000)

    private func sent(
        _ id: UInt64, _ url: String, method: String = "GET", kind: BrowserNetworkLog.Kind = .fetch, mainFrame: Bool = false,
        headers: [BrowserNetworkLog.Header] = [], body: Data? = nil, at offset: TimeInterval = 0
    ) -> BrowserNetworkLog.Event {
        .sent(
            loadID: id, url: URL(string: url)!, method: method, kind: kind, mainFrame: mainFrame, headers: headers, body: body,
            bodySize: body?.count ?? 0, fromCache: false, at: start.addingTimeInterval(offset))
    }

    private func done(_ id: UInt64, status: Int?, error: String? = nil, at offset: TimeInterval = 0.05) -> [BrowserNetworkLog.Event] {
        [
            .responded(loadID: id, status: status, headers: [], mimeType: "text/plain", fromCache: false, at: start.addingTimeInterval(offset / 2)),
            .completed(loadID: id, error: error, status: status, headers: [], mimeType: nil, at: start.addingTimeInterval(offset)),
        ]
    }

    func testWebKitsResourceTypes() {
        XCTAssertEqual(BrowserNetworkLog.Kind(rawType: 3), .document)
        XCTAssertEqual(BrowserNetworkLog.Kind(rawType: 4), .image)
        XCTAssertEqual(BrowserNetworkLog.Kind(rawType: 5), .fetch)
        XCTAssertEqual(BrowserNetworkLog.Kind(rawType: 10), .script)
        XCTAssertEqual(BrowserNetworkLog.Kind(rawType: 11), .stylesheet)
        XCTAssertEqual(BrowserNetworkLog.Kind(rawType: 12), .xhr)
        XCTAssertEqual(BrowserNetworkLog.Kind(rawType: -1), .other)
        XCTAssertEqual(BrowserNetworkLog.Kind(rawType: 99), .other)
    }

    func testARequestsLifeAndWhatFails() {
        var log = BrowserNetworkLog()
        log.apply(sent(1, "http://localhost:3000/", kind: .document, mainFrame: true))
        XCTAssertFalse(log.requests[0].isFinished)
        done(1, status: 200).forEach { log.apply($0) }
        log.apply(sent(2, "http://localhost:3000/missing.json", at: 0.1))
        done(2, status: 404, at: 0.2).forEach { log.apply($0) }
        log.apply(sent(3, "http://localhost:3000/api", method: "post", at: 0.2))
        done(3, status: 500, at: 0.4).forEach { log.apply($0) }
        log.apply(sent(4, "http://localhost:9/down", at: 0.3))
        log.apply(.completed(loadID: 4, error: "Could not connect to the server.", status: nil, headers: [], mimeType: nil, at: start.addingTimeInterval(0.5)))
        XCTAssertEqual(log.requests.map(\.id), [1, 2, 3, 4], "in the order sent")
        XCTAssertEqual(log.requests.map(\.isFailed), [false, true, true, true])
        XCTAssertEqual(log.failedCount, 3)
        XCTAssertEqual(log.requests[2].method, "POST")
        XCTAssertEqual(log.requests[1].duration ?? 0, 0.1, accuracy: 0.0001)
        XCTAssertEqual(BrowserNetworkText.status(log.requests[3]), "failed")
        XCTAssertEqual(BrowserNetworkText.duration(log.requests[1]), "100 ms")
        // An event for a load the log doesn't hold changes nothing.
        let before = log
        log.apply(.completed(loadID: 77, error: nil, status: 200, headers: [], mimeType: nil, at: start))
        XCTAssertEqual(log, before)
    }

    func testFailedFirst() {
        var log = BrowserNetworkLog()
        for (id, status) in [(1, 200), (2, 404), (3, 200), (4, 500), (5, 204)] {
            log.apply(sent(UInt64(id), "http://localhost/\(id)", at: Double(id)))
            done(UInt64(id), status: status, at: Double(id) + 0.1).forEach { log.apply($0) }
        }
        XCTAssertEqual(BrowserNetworkLog.failedFirst(log.requests).map(\.id), [2, 4, 1, 3, 5])
        let text = BrowserNetworkText.agentList(log, page: "http://localhost/", filter: BrowserNetworkFilter(), limit: 100, shown: \.absoluteString)
        let failedAt = text.range(of: "Failed (2)")!.lowerBound
        XCTAssertLessThan(failedAt, text.range(of: "#1 GET 200")!.lowerBound, text)
        XCTAssertLessThan(text.range(of: "#2 GET 404")!.lowerBound, text.range(of: "#4 GET 500")!.lowerBound, text)
        let onlyFailed = BrowserNetworkText.agentList(
            log, page: "p", filter: BrowserNetworkFilter(failedOnly: true), limit: 100, shown: \.absoluteString)
        XCTAssertFalse(onlyFailed.contains("#1 GET"), onlyFailed)
        XCTAssertTrue(onlyFailed.contains("#4 GET 500"), onlyFailed)
    }

    func testTheCapKeepsFailedOnesLongest() {
        var log = BrowserNetworkLog()
        log.apply(sent(1, "http://localhost/broken"))
        done(1, status: 500).forEach { log.apply($0) }
        for id in 2...(BrowserNetworkLog.limit + 10) {
            log.apply(sent(UInt64(id), "http://localhost/\(id)", at: Double(id)))
            done(UInt64(id), status: 200, at: Double(id) + 0.01).forEach { log.apply($0) }
        }
        XCTAssertEqual(log.requests.count, BrowserNetworkLog.limit)
        XCTAssertEqual(log.dropped, 10)
        XCTAssertEqual(log.requests.first?.id, 1, "the failed one outlives older successes")
        XCTAssertEqual(log.requests[1].id, 12, "the oldest successes went")
        XCTAssertEqual(log.requests.map(\.id), log.requests.map(\.id).sorted(), "still in the order sent")
    }

    func testANewPageStartsANewLogUnlessPreserved() {
        var log = BrowserNetworkLog()
        log.apply(sent(1, "http://localhost/", kind: .document, mainFrame: true))
        log.apply(sent(2, "http://localhost/app.js", kind: .script, mainFrame: true))
        log.apply(sent(3, "http://localhost/frame.html", kind: .document, mainFrame: false))
        XCTAssertEqual(log.requests.count, 3, "a frame's document is no new page")
        log.apply(sent(4, "http://localhost/next", kind: .document, mainFrame: true))
        XCTAssertEqual(log.requests.map(\.loadID), [4])
        log.apply(sent(5, "http://localhost/again", kind: .document, mainFrame: true), preserve: true)
        XCTAssertEqual(log.requests.map(\.loadID), [4, 5])
    }

    func testARedirectIsTwoRows() {
        var log = BrowserNetworkLog()
        log.apply(sent(1, "http://localhost/old"))
        log.apply(
            .redirected(
                loadID: 1, status: 302, headers: [.init("Location", "/new")], to: URL(string: "http://localhost/new")!, method: "GET", newHeaders: [],
                at: start.addingTimeInterval(0.1)))
        done(1, status: 200, at: 0.2).forEach { log.apply($0) }
        XCTAssertEqual(log.requests.map(\.status), [302, 200])
        XCTAssertEqual(log.requests[0].redirectedTo?.path, "/new")
        XCTAssertEqual(log.requests[1].url.path, "/new")
    }

    func testBodiesAreBoundedAndOlderOnesLetGo() {
        var log = BrowserNetworkLog()
        let big = Data(repeating: 0x61, count: BrowserNetworkLog.bodyLimit + 100)
        log.apply(sent(1, "http://localhost/upload", method: "POST", body: big))
        XCTAssertEqual(log.requests[0].body?.count, BrowserNetworkLog.bodyLimit)
        XCTAssertEqual(log.requests[0].bodySize, BrowserNetworkLog.bodyLimit + 100)
        let count = BrowserNetworkLog.bodyBudget / BrowserNetworkLog.bodyLimit + 2
        for id in 2...count { log.apply(sent(UInt64(id), "http://localhost/\(id)", method: "POST", body: Data(repeating: 0x62, count: BrowserNetworkLog.bodyLimit))) }
        XCTAssertNil(log.requests[0].body, "the oldest body went first")
        XCTAssertNotNil(log.requests.last?.body)
        XCTAssertLessThanOrEqual(log.requests.compactMap(\.body).reduce(0) { $0 + $1.count }, BrowserNetworkLog.bodyBudget)
    }

    func testTheFilter() {
        var log = BrowserNetworkLog()
        log.apply(sent(1, "http://localhost/api/users"))
        done(1, status: 200).forEach { log.apply($0) }
        log.apply(sent(2, "http://localhost/style.css", kind: .stylesheet))
        done(2, status: 404).forEach { log.apply($0) }
        XCTAssertEqual(BrowserNetworkFilter(text: "USERS").shown(log).map(\.id), [1])
        XCTAssertEqual(BrowserNetworkFilter(text: "404").shown(log).map(\.id), [2])
        XCTAssertEqual(BrowserNetworkFilter(text: "stylesheet").shown(log).map(\.id), [2])
        XCTAssertEqual(BrowserNetworkFilter(failedOnly: true).shown(log).map(\.id), [2])
    }
}

/// No credential leaves unmasked through plain Copy as cURL or `browser_network`.
@MainActor
final class BrowserNetworkMaskingTests: XCTestCase {
    static let bearer = "Bearer s3cr3t-bearer-value-9f8e7d"
    static let cookie = "session=cookie-value-abc123; theme=dark"
    static let setCookie = "sid=set-cookie-value-xyz789; HttpOnly"
    static let apiKey = "api-key-value-q1w2e3"
    static let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
    static let password = "hunter2-password-value"
    static let queryToken = "query-token-value-555"
    static let github = "ghp_" + String(repeating: "A1b2", count: 9)
    static var secrets: [String] {
        ["s3cr3t-bearer-value-9f8e7d", "cookie-value-abc123", "set-cookie-value-xyz789", apiKey, jwt, password, queryToken, github]
    }

    static func request() -> BrowserNetworkLog.Request {
        let body = #"{"name":"Ada","password":"\#(password)"}"#
        var request = BrowserNetworkLog.Request(
            id: 1, loadID: 1, url: URL(string: "http://user:pw-in-url@localhost:3000/api/login?page=2&access_token=\(queryToken)#id_token=\(jwt)")!,
            method: "POST", kind: .fetch,
            requestHeaders: [
                .init("Authorization", bearer), .init("Cookie", cookie), .init("X-Api-Key", apiKey), .init("X-Trace", "t \(github)"),
                .init("Content-Type", "application/json"), .init("Content-Length", "42"),
            ],
            body: Data(body.utf8), bodySize: body.utf8.count, started: Date())
        request.status = 500
        request.responseHeaders = [.init("Set-Cookie", setCookie), .init("Content-Type", "application/json"), .init("X-Session-Id", "abc-session-def")]
        request.finished = Date()
        return request
    }

    func testPlainCurlMasksEveryCredential() {
        let curl = BrowserNetworkText.curl(Self.request())
        for secret in Self.secrets + ["pw-in-url"] { XCTAssertFalse(curl.contains(secret), "\(secret) left in:\n\(curl)") }
        XCTAssertTrue(curl.hasPrefix("curl 'http://user:"), curl)
        XCTAssertTrue(curl.contains("-X 'POST'"), curl)
        XCTAssertTrue(curl.contains("-H 'Authorization: ••••••'"), curl)
        XCTAssertTrue(curl.contains("-H 'Content-Type: application/json'"), curl)
        XCTAssertTrue(curl.contains("page=2"), "a harmless parameter stays: \(curl)")
        XCTAssertTrue(curl.contains("\"name\":\"Ada\""), "the body's harmless part stays: \(curl)")
        XCTAssertFalse(curl.contains("Content-Length"), "curl computes its own")
    }

    func testCurlWithCredentialsIsWhole() {
        let curl = BrowserNetworkText.curl(Self.request(), withCredentials: true)
        for secret in ["s3cr3t-bearer-value-9f8e7d", "cookie-value-abc123", Self.apiKey, Self.password, Self.queryToken] {
            XCTAssertTrue(curl.contains(secret), "\(secret) missing:\n\(curl)")
        }
    }

    func testQuotingSurvivesAQuote() {
        XCTAssertEqual(BrowserNetworkText.quoted("it's"), #"'it'\''s'"#)
    }

    func testTheAgentsTextHasNoCredential() {
        var log = BrowserNetworkLog()
        let request = Self.request()
        log.apply(
            .sent(
                loadID: 1, url: request.url, method: "POST", kind: .fetch, mainFrame: false, headers: request.requestHeaders, body: request.body,
                bodySize: request.bodySize, fromCache: false, at: Date()))
        log.apply(.completed(loadID: 1, error: nil, status: 500, headers: request.responseHeaders, mimeType: "application/json", at: Date()))
        let list = BrowserNetworkText.agentList(log, page: "p", filter: BrowserNetworkFilter(), limit: 10, shown: \.absoluteString)
        let detail = BrowserNetworkText.agentDetail(log.requests[0], shown: \.absoluteString)
        for text in [list, detail] {
            for secret in Self.secrets + ["pw-in-url", "abc-session-def", "\"name\""] { XCTAssertFalse(text.contains(secret), "\(secret) in:\n\(text)") }
        }
        XCTAssertTrue(detail.contains("Authorization: ••••••") && detail.contains("Set-Cookie: ••••••"), detail)
        XCTAssertTrue(detail.contains("(not included)"), "a body is named, never given: \(detail)")
    }

    func testBrowserNetworkThroughTheServerIsMasked() async throws {
        let browser = NetworkBrowser()
        browser.log.apply(
            .sent(
                loadID: 1, url: URL(string: "http://localhost:3000/api?access_token=\(Self.queryToken)")!, method: "POST", kind: .fetch, mainFrame: false,
                headers: Self.request().requestHeaders, body: Self.request().body, bodySize: Self.request().bodySize, fromCache: false, at: Date()))
        browser.log.apply(.completed(loadID: 1, error: nil, status: 404, headers: Self.request().responseHeaders, mimeType: nil, at: Date()))
        browser.log.apply(
            .sent(
                loadID: 2, url: URL(string: "https://cdn.example.com/lib.js?key=\(Self.apiKey)")!, method: "GET", kind: .script, mainFrame: false,
                headers: [], body: nil, bodySize: 0, fromCache: false, at: Date()))
        func call(_ arguments: [String: Any]) async -> String {
            let answer = await BrowserMCP.handle(
                ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": "browser_network", "arguments": arguments]]) { browser }
            let result = answer?["result"] as? [String: Any]
            return ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "\(answer as Any)"
        }
        let list = await call([:])
        XCTAssertTrue(list.contains("Failed (1)") && list.contains("#1 POST 404"), list)
        XCTAssertTrue(list.contains("https://cdn.example.com/lib.js") && !list.contains("lib.js?"), "an unlisted host's address without its query: \(list)")
        let detail = await call(["id": 1])
        XCTAssertTrue(detail.contains("Request headers:"), detail)
        for text in [list, detail] {
            for secret in Self.secrets { XCTAssertFalse(text.contains(secret), "\(secret) in:\n\(text)") }
            XCTAssertFalse(text.contains("Ada"), "no body: \(text)")
        }
        browser.byScript = true
        let byScript = await call([:])
        XCTAssertTrue(byScript.hasPrefix(BrowserNetworkRecorder.scriptNote) && byScript.contains("Failed (1)"), byScript)
        browser.available = false
        let unavailable = await call([:])
        XCTAssertEqual(unavailable, BrowserNetworkRecorder.unavailableText)
    }

    /// The delegate missing and nowhere for scripts: nothing called, the
    /// recorder says so.
    func testWithoutTheDelegateNothingIsCalled() {
        let recorder = BrowserNetworkRecorder()
        XCTAssertFalse(recorder.attach(to: NSObject()))
        XCTAssertFalse(recorder.isAvailable)
        XCTAssertNil(recorder.source)
        recorder.detach(from: NSObject())
    }

    /// The delegate missing (an object that doesn't answer the setter): the
    /// fallback's two scripts, the page's wrapper saying nothing to the app.
    func testWithoutTheDelegateTheScriptsRecord() {
        let recorder = BrowserNetworkRecorder()
        let scripts = WKUserContentController()
        XCTAssertTrue(recorder.attach(to: NSObject(), scripts: scripts))
        XCTAssertTrue(recorder.isAvailable)
        XCTAssertEqual(recorder.source, .script)
        XCTAssertEqual(scripts.userScripts.count, 2)
        let world = scripts.userScripts[0].source, page = scripts.userScripts[1].source
        XCTAssertTrue(world.contains("messageHandlers.\(BrowserNetworkScript.handlerName)"), "Overterm's world posts to the app")
        XCTAssertFalse(page.contains("messageHandlers"), "the page's world has no way to the app")
        XCTAssertTrue(page.contains("window.fetch = function") && page.contains("XHR.prototype.send = function"))
        func eventName(_ source: String) -> String? {
            source.range(of: "overterm-network-[0-9a-f]{32}", options: .regularExpression).map { String(source[$0]) }
        }
        let event = eventName(page)
        XCTAssertNotNil(event)
        XCTAssertTrue(world.contains(event ?? "-"), "the world listens for the page's own event")
        let other = WKUserContentController()
        let second = BrowserNetworkRecorder()
        second.attach(to: NSObject(), scripts: other)
        XCTAssertNotEqual(event, eventName(other.userScripts[1].source), "a page's event name is its own")
        second.detach(from: NSObject())
        recorder.detach(from: NSObject())
    }

    /// Where WebKit's delegate answers, the fallback can still be forced:
    /// the scenario's way to run it on this macOS.
    func testTheFallbackCanBeForced() {
        let recorder = BrowserNetworkRecorder()
        let webView = WKWebView()
        let scripts = webView.configuration.userContentController
        BrowserNetworkRecorder.prefersDelegate = false
        defer { BrowserNetworkRecorder.prefersDelegate = true }
        XCTAssertTrue(recorder.attach(to: webView, scripts: scripts))
        XCTAssertEqual(recorder.source, .script)
        recorder.detach(from: webView)
    }

    /// The scripts' messages, as the page's world could make them: checked
    /// field by field, the rows the delegate's would be, failed first and
    /// masked in what an agent reads.
    func testTheScriptsMessagesAreRowsMaskedAsTheDelegates() {
        XCTAssertNil(BrowserNetworkScript.event(from: "text"))
        XCTAssertNil(BrowserNetworkScript.event(from: ["t": "sent", "id": 1]), "no address")
        XCTAssertNil(BrowserNetworkScript.event(from: ["t": "other", "id": 1]))
        XCTAssertNil(BrowserNetworkScript.event(from: ["t": "done", "id": -4]))
        let recorder = BrowserNetworkRecorder()
        recorder.preserves = { false }
        let messages: [[String: Any]] = [
            ["t": "sent", "id": 1, "url": "http://localhost:3000/", "method": "GET", "kind": "document", "main": true, "headers": [], "size": 0, "at": 1_000],
            [
                "t": "sent", "id": 2, "url": "http://localhost:3000/api?access_token=\(Self.queryToken)", "method": "POST", "kind": "xhr", "main": true,
                "headers": [["Authorization", Self.bearer], ["Content-Type", "application/json"]],
                "body": "{\"name\":\"Ada\",\"password\":\"\(Self.password)\"}", "size": 40, "at": 1_010,
            ],
            ["t": "sent", "id": 3, "url": "http://localhost:3000/app.css", "kind": "stylesheet", "headers": [], "at": 1_020],
            ["t": "done", "id": 3, "status": 200, "headers": [], "at": 1_030],
            ["t": "done", "id": 2, "status": 500, "headers": [["Set-Cookie", "sid=abc-session-def"]], "mime": "application/json", "at": 1_040],
            ["t": "done", "id": 1, "at": 1_050],
            ["t": "sent", "id": 4, "url": "http://localhost:3000/gone", "kind": "fetch", "headers": [], "at": 1_060],
            ["t": "done", "id": 4, "error": "Load failed", "at": 1_070],
        ]
        for message in messages { if let event = BrowserNetworkScript.event(from: message) { recorder.apply(event) } }
        let log = recorder.log
        XCTAssertEqual(log.requests.map(\.url.path), ["/", "/api", "/app.css", "/gone"])
        XCTAssertEqual(log.requests.map(\.kind), [.document, .xhr, .stylesheet, .fetch])
        XCTAssertTrue(log.requests.allSatisfy { $0.loadID >= BrowserNetworkScript.idBase }, "never a WebKit id")
        XCTAssertEqual(log.failedCount, 2)
        let post = log.requests[1]
        XCTAssertEqual(post.requestHeaders.map(\.name), ["Authorization", "Content-Type"])
        XCTAssertTrue(String(decoding: post.body ?? Data(), as: UTF8.self).contains(Self.password), "the person's detail has the body")
        XCTAssertEqual(post.started, Date(timeIntervalSince1970: 1.010))
        let list = BrowserNetworkText.agentList(log, page: "p", filter: BrowserNetworkFilter(), limit: 10, shown: \.absoluteString)
        XCTAssertTrue(list.range(of: "#2 POST 500")!.lowerBound < list.range(of: "#1 GET")!.lowerBound, "failed first: \(list)")
        XCTAssertTrue(list.contains("Load failed"), list)
        let detail = BrowserNetworkText.agentDetail(post, shown: \.absoluteString)
        let curl = BrowserNetworkText.curl(post, withCredentials: false)
        for text in [list, detail, curl] {
            for secret in ["s3cr3t-bearer-value-9f8e7d", Self.queryToken, Self.password, "abc-session-def"] { XCTAssertFalse(text.contains(secret), "\(secret) in:\n\(text)") }
        }
    }
}

@MainActor
private final class NetworkBrowser: AgentBrowser {
    var log = BrowserNetworkLog()
    var available = true
    var byScript = false
    var currentURL: URL? { URL(string: "http://localhost:3000/") }
    func networkLog(ofTab index: Int?) -> BrowserNetworkReading? {
        index == nil ? BrowserNetworkReading(log: log, available: available, url: currentURL, byScript: byScript) : nil
    }
    func navigate(_ url: URL, timeout: TimeInterval) async throws {}
    func snapshot() async throws -> String { "" }
    func click(ref: String) async throws {}
    func type(ref: String, text: String, submit: Bool) async throws {}
    func evaluate(_ script: String) async throws -> String { "" }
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
