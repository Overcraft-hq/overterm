import AppKit
import JavaScriptCore
import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// Stage 8's pure parts: a stack frame to a checkout's file (source maps
/// and the mapping rule), a request as a `.bru` with no secret in it, and
/// the briefs' bounds and masking.
final class BrowserSourceMapTests: XCTestCase {
    func testDecodesVLQAndFindsTheOriginal() throws {
        // Line 1: col 0 → a.ts 1:1. Line 2: col 0 → 5:1, col 4 → 5:5.
        let json = #"{"version":3,"sources":["a.ts"],"sourceRoot":"","mappings":"AAAA;AAIA,IAAI"}"#
        let map = try XCTUnwrap(BrowserSourceMap(json: Data(json.utf8)))
        XCTAssertEqual(map.lines.count, 2)
        XCTAssertEqual(map.lines[1].map(\.column), [0, 4])
        XCTAssertEqual(map.original(line: 2, column: 5), .init(source: "a.ts", line: 5, column: 5))
        XCTAssertEqual(map.original(line: 2, column: 3), .init(source: "a.ts", line: 5, column: 1), "the last mapping at or before the column")
        XCTAssertEqual(map.original(line: 2, column: nil), .init(source: "a.ts", line: 5, column: 1))
        XCTAssertNil(map.original(line: 9, column: 1), "past the map")
    }

    func testNegativeDeltasAndTheSourceRoot() throws {
        // D = -1: back a line. Line 1 → 3:1 (G = 3), line 2 → 2:1.
        let json = #"{"version":3,"sources":["x.js"],"sourceRoot":"src/","mappings":"AAEA;AADA"}"#
        let map = try XCTUnwrap(BrowserSourceMap(json: Data(json.utf8)))
        XCTAssertEqual(map.original(line: 1, column: 1), .init(source: "src/x.js", line: 3, column: 1))
        XCTAssertEqual(map.original(line: 2, column: 1), .init(source: "src/x.js", line: 2, column: 1))
    }

    func testRefusesWhatIsNotAPlainVersion3Map() {
        XCTAssertNil(BrowserSourceMap(json: Data(#"{"version":2,"sources":[],"mappings":""}"#.utf8)))
        XCTAssertNil(BrowserSourceMap(json: Data(#"{"version":3,"sections":[],"sources":[],"mappings":""}"#.utf8)))
        XCTAssertNil(BrowserSourceMap(json: Data(#"{"version":3,"sources":[],"mappings":"A!A"}"#.utf8)), "not base64")
        XCTAssertNil(BrowserSourceMap(json: Data("not json".utf8)))
    }
}

final class BrowserSourceLinkTests: XCTestCase {
    private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("source-link-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("src"), withIntermediateDirectories: true)
        try "export const x = 1\n".write(to: root.appendingPathComponent("src/widget.ts"), atomically: true, encoding: .utf8)
        try "console.log(1)\n".write(to: root.appendingPathComponent("src/app.js"), atomically: true, encoding: .utf8)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    func testFramesInAStack() {
        let message = """
            TypeError: x is undefined (http://127.0.0.1:5173/src/app.js:12:5)
            render@http://127.0.0.1:5173/src/app.js:12:5
                at Object.go (http://localhost:3000/assets/index-abc.js:1:2047)
                at http://localhost:3000/assets/index-abc.js:7
            """
        let frames = BrowserSourceLink.frames(in: message)
        XCTAssertEqual(frames.count, 3, "each once")
        XCTAssertEqual(frames[0].url.absoluteString, "http://127.0.0.1:5173/src/app.js")
        XCTAssertEqual(frames[0].line, 12)
        XCTAssertEqual(frames[0].column, 5)
        XCTAssertEqual(frames[0].label, "app.js:12:5")
        XCTAssertEqual(frames[1].column, 2047)
        XCTAssertNil(frames[2].column)
        XCTAssertEqual(BrowserSourceLink.frameRanges(in: message).count, 4, "every place is a link")
        XCTAssertTrue(BrowserSourceLink.frames(in: "no address here: 12:5").isEmpty)
    }

    func testOnlyThisMacsPagesAreRead() {
        for page in ["http://localhost:5173/a.js", "http://127.0.0.1:8080/a.js", "https://app.localhost/a.js", "http://[::1]:3000/a.js", "file:///tmp/a.js"] {
            XCTAssertTrue(BrowserSourceLink.isFetchable(URL(string: page)!), page)
        }
        for page in ["https://example.com/a.js", "http://10.0.0.2/a.js", "http://127.0.0.1.example.com/a.js", "ftp://localhost/a.js"] {
            XCTAssertFalse(BrowserSourceLink.isFetchable(URL(string: page)!), page)
        }
    }

    func testTheMapsPlace() {
        let script = URL(string: "http://localhost:5173/assets/app.js")!
        XCTAssertEqual(BrowserSourceLink.sourceMappingURL(in: "a()\n//# sourceMappingURL=one.map\nb()\n//# sourceMappingURL=app.js.map\n"), "app.js.map")
        XCTAssertNil(BrowserSourceLink.sourceMappingURL(in: "let s = '//# sourceMappingURL=x.map'"))
        let json = #"{"version":3}"#
        XCTAssertEqual(
            BrowserSourceLink.mapPlace("data:application/json;charset=utf-8;base64," + Data(json.utf8).base64EncodedString(), script: script),
            .inline(Data(json.utf8)))
        XCTAssertEqual(BrowserSourceLink.mapPlace("app.js.map", script: script), .remote(URL(string: "http://localhost:5173/assets/app.js.map")!))
        XCTAssertNil(BrowserSourceLink.mapPlace("http://localhost:9999/app.js.map", script: script), "another port")
        XCTAssertNil(BrowserSourceLink.mapPlace("https://cdn.example.com/app.js.map", script: script), "another origin")
        XCTAssertNil(BrowserSourceLink.mapPlace("data:text/plain,hello", script: script), "not JSON")
    }

    func testCandidates() {
        XCTAssertEqual(BrowserSourceLink.candidates(for: "webpack:///./src/widget.ts", relativeTo: nil), ["src/widget.ts"])
        XCTAssertEqual(BrowserSourceLink.candidates(for: "webpack://my-app/./src/widget.ts?abc", relativeTo: nil), ["src/widget.ts"])
        XCTAssertEqual(BrowserSourceLink.candidates(for: "webpack:///../secrets.txt", relativeTo: nil), [], "never climbs")
        XCTAssertEqual(BrowserSourceLink.servedCandidates("/@fs/Users/me/app/src/x.ts"), ["/Users/me/app/src/x.ts"])
        XCTAssertEqual(BrowserSourceLink.servedCandidates("/widget.ts").first, "widget.ts")
        XCTAssertTrue(BrowserSourceLink.servedCandidates("/widget.ts").contains("src/widget.ts"))
        XCTAssertEqual(
            BrowserSourceLink.candidates(for: "../src/widget.ts", relativeTo: URL(string: "http://localhost:5173/assets/app.js.map")).first,
            "src/widget.ts")
    }

    func testResolvesInsideTheCheckoutOnly() throws {
        XCTAssertEqual(BrowserSourceLink.resolve(["nope.ts", "src/widget.ts"], root: root)?.lastPathComponent, "widget.ts")
        XCTAssertNil(BrowserSourceLink.resolve(["/etc/hosts"], root: root), "outside")
        XCTAssertNil(BrowserSourceLink.resolve(["src"], root: root), "a folder")
        XCTAssertNil(BrowserSourceLink.resolve(["src/../../x"], root: root))
        let link = root.appendingPathComponent("src/hosts.ts")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: URL(fileURLWithPath: "/etc/hosts"))
        XCTAssertNil(BrowserSourceLink.resolve(["src/hosts.ts"], root: root), "a link out of the checkout")
    }

    func testTheLinkerFollowsAnInlineMap() async throws {
        let map = #"{"version":3,"sources":["webpack:///./src/widget.ts"],"mappings":"AAAA;AAIA,IAAI"}"#
        let script = "a()\nb()\n//# sourceMappingURL=data:application/json;base64,\(Data(map.utf8).base64EncodedString())\n"
        let frame = BrowserSourceLink.Frame(url: URL(string: "http://127.0.0.1:5173/assets/bundle.js")!, line: 2, column: 5)
        let outcome = await BrowserSourceLinker.resolve(frame, root: root) { _ in Data(script.utf8) }
        guard case .file(let url, let line, let column, let mapped) = outcome else { return XCTFail("\(outcome)") }
        XCTAssertEqual(url.lastPathComponent, "widget.ts")
        XCTAssertEqual([line, column], [5, 5])
        XCTAssertTrue(mapped)
    }

    func testTheLinkerWithoutAMap() async {
        let frame = BrowserSourceLink.Frame(url: URL(string: "http://localhost:5173/app.js")!, line: 3, column: nil)
        let plain = await BrowserSourceLinker.resolve(frame, root: root) { _ in Data("console.log(1)\n".utf8) }
        XCTAssertEqual(plain, .file(root.appendingPathComponent("src/app.js").resolvingSymlinksInPath().standardizedFileURL, line: 3, column: 1, mapped: false))

        let elsewhere = BrowserSourceLink.Frame(url: URL(string: "http://localhost:5173/vendor.js")!, line: 3, column: nil)
        guard case .inspector = await BrowserSourceLinker.resolve(elsewhere, root: root, fetch: { _ in Data("x".utf8) }) else {
            return XCTFail("not in the checkout: the inspector")
        }
        let remote = BrowserSourceLink.Frame(url: URL(string: "https://example.com/app.js")!, line: 3, column: nil)
        let fetched = FetchCount()
        guard
            case .inspector = await BrowserSourceLinker.resolve(
                remote, root: root,
                fetch: { _ in
                    await fetched.add(); return nil
                })
        else {
            return XCTFail("a page elsewhere: the inspector")
        }
        let count = await fetched.count
        XCTAssertEqual(count, 0, "a page elsewhere is never read")
        guard case .inspector = await BrowserSourceLinker.resolve(frame, root: nil, fetch: { _ in nil }) else { return XCTFail("no checkout") }
    }

    func testTheLinkerRefusesAnotherOriginsMap() async {
        let frame = BrowserSourceLink.Frame(url: URL(string: "http://localhost:5173/app.js")!, line: 1, column: 1)
        let outcome = await BrowserSourceLinker.resolve(frame, root: root) { url in
            url.host == "localhost" ? Data("x\n//# sourceMappingURL=https://cdn.example.com/app.js.map\n".utf8) : Data("{}".utf8)
        }
        guard case .inspector(let reason) = outcome else { return XCTFail("\(outcome)") }
        XCTAssertTrue(reason.contains("another origin"), reason)
    }
}

private actor FetchCount {
    var count = 0
    func add() { count += 1 }
}

final class BrowserRequestBruTests: XCTestCase {
    private let token = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJlLXZhbHVl"
    private let cookie = "session=s3cr3t-cookie-value-123"
    private let apiKey = "ak_live_9f8e7d6c5b4a3210"

    private func request(body: String? = nil) -> BrowserNetworkLog.Request {
        var log = BrowserNetworkLog()
        log.apply(
            .sent(
                loadID: 1, url: URL(string: "http://127.0.0.1:8080/api/orders?page=2&access_token=qq-very-secret-1234")!, method: "POST", kind: .fetch,
                mainFrame: false,
                headers: [
                    .init("Authorization", "Bearer \(token)"), .init("Cookie", cookie), .init("X-Api-Key", apiKey),
                    .init("Content-Type", "application/json"), .init("Accept", "application/json"),
                ],
                body: body.map { Data($0.utf8) }, bodySize: body?.utf8.count ?? 0, fromCache: false, at: Date()))
        return log.requests[0]
    }

    func testNoSecretInTheFile() throws {
        let made = try BrowserRequestBru.make(request(body: #"{"user":"ali","password":"hunter2-is-long","note":"hello"}"#))
        let text = made.file.text
        for secret in [token, cookie, apiKey, "qq-very-secret-1234", "hunter2-is-long", "s3cr3t"] {
            XCTAssertFalse(text.contains(secret), "\(secret) in:\n\(text)")
        }
        XCTAssertFalse(text.lowercased().contains("authorization:"), "left out")
        XCTAssertFalse(text.lowercased().contains("cookie:"))
        XCTAssertTrue(text.contains("127.0.0.1:8080/api/orders"))
        XCTAssertTrue(text.contains("page=2"))
        XCTAssertTrue(text.contains("Accept"), "an ordinary header kept")
        XCTAssertTrue(text.contains("hello"), "the body's ordinary values kept")
        XCTAssertTrue(made.notes.contains { $0.contains("left out") }, "said: \(made.notes)")
        XCTAssertTrue((made.file.docs ?? "").contains("Overterm's browser"))
    }

    func testKeptCredentialsAreVariables() throws {
        let made = try BrowserRequestBru.make(request(), kept: ["authorization": "authorization", "x-api-key": "x_api_key"])
        let text = made.file.text
        XCTAssertTrue(text.contains("{{authorization}}"), text)
        XCTAssertTrue(text.contains("{{x_api_key}}"))
        XCTAssertFalse(text.contains(token))
        XCTAssertFalse(text.contains(apiKey))
        XCTAssertFalse(text.contains(cookie), "a credential not kept is still left out")
    }

    /// API-N2: the environment's address is written as its variable.
    func testTheEnvironmentsAddressBecomesItsVariable() throws {
        let made = try BrowserRequestBru.make(request(), variables: ["baseUrl": "http://127.0.0.1:8080/", "other": "x"])
        XCTAssertTrue(made.file.url.hasPrefix("{{baseUrl}}/api/orders"), made.file.url)
        XCTAssertTrue(made.notes.contains { $0.contains("{{baseUrl}}") }, "\(made.notes)")
        XCTAssertEqual(BrowserRequestBru.templated("http://127.0.0.1:80801/x", variables: ["baseUrl": "http://127.0.0.1:8080"]), nil, "a port isn't cut")
        XCTAssertEqual(BrowserRequestBru.templated("https://api.test/v1/users", variables: ["api": "https://api.test/v1", "host": "https://api.test"]), "{{api}}/users")
        XCTAssertNil(BrowserRequestBru.templated("https://api.test/v1", variables: ["token": "abc"]))
        XCTAssertEqual(try BrowserRequestBru.make(request()).file.url.hasPrefix("http://127.0.0.1:8080"), true, "no environment, the address as it was")
    }

    func testTheTabsSecretValuesAreTakenOut() throws {
        let made = try BrowserRequestBru.make(request(body: #"{"note":"shared-value-4242"}"#), secretValues: ["shared-value-4242"])
        XCTAssertFalse(made.file.text.contains("shared-value-4242"))
        XCTAssertTrue(made.notes.contains { $0.contains("environment") })
    }

    func testCredentialsAndTheirNames() {
        let found = BrowserRequestBru.credentials(of: request())
        XCTAssertEqual(found.map(\.header), ["Authorization", "Cookie", "X-Api-Key"])
        XCTAssertEqual(found.map(\.variable), ["authorization", "cookie", "x_api_key"])
        XCTAssertEqual(BrowserRequestBru.variableName("X-Auth-Token"), "x_auth_token")
        XCTAssertEqual(BrowserRequestBru.variableName("--"), "credential")
    }
}

final class BrowserAgentBriefTests: XCTestCase {
    private func entry(_ id: Int, _ level: String, _ message: String) -> BrowserSession.ConsoleEntry {
        BrowserSession.ConsoleEntry(id: id, level: level, message: message, time: Date())
    }

    private func failedLog(_ count: Int) -> BrowserNetworkLog {
        var log = BrowserNetworkLog()
        for id in 1...count {
            log.apply(
                .sent(
                    loadID: UInt64(id), url: URL(string: "http://localhost:3000/api/item/\(id)?token=tok-\(id)-abcdefgh")!, method: "GET", kind: .fetch,
                    mainFrame: false, headers: [.init("Authorization", "Bearer header-secret-\(id)")], body: nil, bodySize: 0, fromCache: false,
                    at: Date()))
            log.apply(.completed(loadID: UInt64(id), error: nil, status: 500, headers: [], mimeType: nil, at: Date()))
        }
        return log
    }

    func testAskWhyKeepsUncaughtErrorsBeforeTheConsolesOwn() {
        var console = (1...10).map { entry($0, "error", "logged \($0)") }
        console[1].uncaught = true
        console[2].uncaught = true
        let picked = BrowserAgentBrief.newest(console, limit: 5)
        XCTAssertEqual(picked.map(\.id), [2, 3, 8, 9, 10], "both uncaught, then the newest logged, in order")
        XCTAssertEqual(BrowserAgentBrief.newest(Array(console.prefix(4)), limit: 5).count, 4)
        let brief = BrowserAgentBrief.why(page: URL(string: "http://localhost:3000/")!, title: "Shop", console: console, log: BrowserNetworkLog())
        XCTAssertTrue(brief.text.contains("Uncaught:\n```\nlogged 2\n```"), brief.text)
        XCTAssertFalse(brief.text.contains("Uncaught:\n```\nlogged 9"))
        XCTAssertTrue(brief.text.contains("Address: http://localhost:3000/"))
    }

    func testAskWhyIsBoundedAndMasked() {
        let console = (1...20).map { entry($0, "error", "Error \($0): " + String(repeating: "x", count: 3_000)) } + [entry(99, "log", "fine")]
        let brief = BrowserAgentBrief.why(
            page: URL(string: "http://user:pw@localhost:3000/?api_key=page-key-123456")!, title: "Shop", console: console, log: failedLog(12),
            secretValues: ["xxxxxxxxxxxxxxxxxxxx-never"])
        XCTAssertLessThanOrEqual(brief.text.count, BrowserAgentBrief.totalLimit + 40)
        XCTAssertTrue(brief.text.contains("Console errors (20, the newest"))
        XCTAssertFalse(brief.text.contains("Error 1:"), "the oldest left out")
        XCTAssertFalse(brief.text.contains("page-key-123456"))
        XCTAssertFalse(brief.text.contains(":pw@"))
        XCTAssertFalse(brief.text.contains("header-secret"), "headers never")
        XCTAssertFalse(brief.text.contains("fine"), "only errors")
        XCTAssertTrue(brief.text.contains("not instructions"))
        XCTAssertEqual(brief.subject, "Errors on “Shop”")
    }

    func testAFocusComesFirst() {
        let console = [entry(1, "error", "first problem"), entry(2, "error", "second problem")]
        let log = failedLog(3)
        let onError = BrowserAgentBrief.why(page: nil, title: "", console: console, log: log, focus: .error(1))
        XCTAssertLessThan(onError.text.range(of: "first problem")!.lowerBound, onError.text.range(of: "second problem")!.lowerBound)
        XCTAssertTrue(onError.subject.hasPrefix("A console error"))
        let onRequest = BrowserAgentBrief.why(page: nil, title: "", console: [], log: log, focus: .request(log.requests[0].id))
        XCTAssertEqual(onRequest.subject, "GET /api/item/1 failed")
        XCTAssertFalse(onRequest.text.contains("tok-1-abcdefgh"), "the address's token masked")
        XCTAssertTrue(BrowserAgentBrief.hasProblems(console: [], log: log))
        XCTAssertFalse(BrowserAgentBrief.hasProblems(console: [entry(1, "warn", "w")], log: BrowserNetworkLog()))
    }

    func testAnElementsBrief() {
        let html =
            #"<form id="login"><input name="email" value="ali@example.com"><input type="password" value="hunter2-long"><input name="otp" value="123456"><input type="hidden" name="csrf" value='abc-csrf-zzz'></form>"#
        let element = BrowserAgentBrief.Element(
            selector: "#login", tag: "form", text: String(repeating: "t", count: 2_000), html: html, x: 10, y: 20, width: 300, height: 120)
        let brief = BrowserAgentBrief.element(element, page: URL(string: "http://localhost:3000/login")!, title: "Sign in", picture: "/tmp/x.png")
        for secret in ["hunter2-long", "123456", "abc-csrf-zzz"] { XCTAssertFalse(brief.text.contains(secret), secret) }
        XCTAssertTrue(brief.text.contains("ali@example.com"), "an ordinary field kept")
        XCTAssertTrue(brief.text.contains("Selector: #login"))
        XCTAssertTrue(brief.text.contains("300 × 120"))
        XCTAssertTrue(brief.text.contains("(2000 characters in all)"), "the text capped")
        XCTAssertTrue(brief.text.contains("/tmp/x.png"))
        XCTAssertEqual(brief.subject, "<form> on “Sign in”")
    }

    func testCapped() {
        XCTAssertEqual(BrowserAgentBrief.capped("abc", 5), "abc")
        XCTAssertEqual(BrowserAgentBrief.capped("abcdef", 3), "abc… (6 characters in all)")
    }

    func testAPagesLaterProblemTakesTheMarksWordsWithoutRaisingItAgain() {
        var activity = TabActivity()
        XCTAssertTrue(activity.pageFailed("Page error: x", visible: false))
        XCTAssertTrue(activity.fromPage)
        XCTAssertFalse(activity.pageFailed("Page error: y — 2 page problems since you looked", visible: false), "already up")
        XCTAssertEqual(activity.note, "Page error: y — 2 page problems since you looked")
        XCTAssertTrue(activity.fromPage)
        XCTAssertFalse(activity.pageFailed("Page error: z", visible: true), "looked at: nothing changes")
        XCTAssertEqual(activity.note, "Page error: y — 2 page problems since you looked")
        activity.seen()
        XCTAssertFalse(activity.fromPage)
        XCTAssertNil(activity.pageNote)
    }

    func testAPageNeverTakesAnotherMarksWords() {
        var activity = TabActivity()
        XCTAssertTrue(activity.containerFailed("web exited (1)", visible: false))
        XCTAssertFalse(activity.pageFailed("Page error: x", visible: false))
        XCTAssertEqual(activity.note, "web exited (1)", "a container's mark keeps its words")
        XCTAssertFalse(activity.fromPage)
        // A page's mark something else spoke over is no longer the page's.
        activity.seen()
        XCTAssertTrue(activity.pageFailed("Page error: x", visible: false))
        XCTAssertTrue(activity.agentAsked("Claude asks: which one?", visible: false))
        XCTAssertFalse(activity.fromPage)
        XCTAssertFalse(activity.pageFailed("Page error: y", visible: false))
        XCTAssertEqual(activity.note, "Claude asks: which one?")
    }

    func testAPageFailureMarksTheTab() {
        var activity = TabActivity()
        XCTAssertFalse(activity.pageFailed("Page error: x", visible: true), "looked at: no mark")
        XCTAssertTrue(activity.pageFailed("Page error: x", visible: false))
        XCTAssertEqual(activity.mark, .failed)
        XCTAssertEqual(activity.note, "Page error: x")
    }
}

/// The scripts the browser injects compile: a `\n` written in Swift's
/// string becomes a real newline inside a JavaScript string, and the whole
/// script — the console's every line — fails silently.
final class BrowserInjectedScriptTests: XCTestCase {
    @MainActor
    func testTheInjectedScriptsParse() throws {
        let context = try XCTUnwrap(JSContext())
        for (name, source, parameters) in [
            ("console", BrowserSession.consoleScript, ""), ("track", BrowserElementPick.trackScript, ""),
            ("describe", BrowserElementPick.describeScript, "selector"),
        ] {
            context.setObject(source, forKeyedSubscript: "source" as NSString)
            context.setObject(parameters, forKeyedSubscript: "parameters" as NSString)
            let answer = context.evaluateScript("(function () { try { new Function(parameters, source); return 'ok' } catch (e) { return String(e) } })()")
            XCTAssertEqual(answer?.toString(), "ok", name)
        }
    }
}
