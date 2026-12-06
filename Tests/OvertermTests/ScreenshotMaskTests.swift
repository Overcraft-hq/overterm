import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// Screenshot masking, stage 1: the token shapes beside `Secrets`, which
/// fields and text are boxed, the count, the boxes drawn, and the agent's
/// tool (masked by default, the count said, a production tab asked).
@MainActor
final class ScreenshotMaskTests: XCTestCase {
    private func matched(_ text: String) -> [String] {
        Secrets.tokenRanges(in: text).map { (text as NSString).substring(with: $0) }
    }

    func testTokenShapes() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
        XCTAssertEqual(matched("token: \(jwt) end"), [jwt])
        XCTAssertEqual(matched("ghp_abcdefghijklmnopqrstuvwxyz0123456789"), ["ghp_abcdefghijklmnopqrstuvwxyz0123456789"])
        XCTAssertEqual(matched("x github_pat_11ABCDEFG0123456789_abcdefghijklmnop y"), ["github_pat_11ABCDEFG0123456789_abcdefghijklmnop"])
        XCTAssertEqual(matched("key sk-proj-abcdefghijklmnopqrstuvwx."), ["sk-proj-abcdefghijklmnopqrstuvwx"])
        XCTAssertEqual(matched("sk-ant-api03-abcdefghijklmnopqrst"), ["sk-ant-api03-abcdefghijklmnopqrst"])
        XCTAssertEqual(matched("id AKIAIOSFODNN7EXAMPLE here"), ["AKIAIOSFODNN7EXAMPLE"])
        XCTAssertEqual(matched("xoxb-1234567890-abcdefghij"), ["xoxb-1234567890-abcdefghij"])
        let pem = "-----BEGIN RSA PRIVATE KEY-----\nMIIEow\n-----END RSA PRIVATE KEY-----"
        XCTAssertEqual(matched("a\n\(pem)\nb"), [pem])
        XCTAssertEqual(matched("x -----BEGIN PRIVATE KEY-----\nMIIE cut"), ["-----BEGIN PRIVATE KEY-----\nMIIE cut"], "an unended block runs to the end")
        // Only where a word starts, and none of the ordinary words.
        for plain in ["task-runner", "risk-assessment-documents", "AKIA is short", "myghp_abcdefghijklmnopqrstuvwxyz", "eyJ alone", "Hello world"] {
            XCTAssertEqual(matched(plain), [], plain)
        }
    }

    func testValuesAndJoining() {
        let text = "the key is hunter2-secret and again hunter2-secret"
        let ranges = Secrets.valueRanges(["hunter2-secret"], in: text)
        XCTAssertEqual(ranges.map { (text as NSString).substring(with: $0) }, ["hunter2-secret", "hunter2-secret"])
        XCTAssertEqual(
            Secrets.joined([NSRange(location: 5, length: 3), NSRange(location: 0, length: 6), NSRange(location: 20, length: 2)]),
            [
                NSRange(location: 0, length: 8), NSRange(location: 20, length: 2),
            ])
        // A value inside a token: one region.
        let token = "ghp_abcdefghijklmnopqrstuvwxyz0123456789"
        XCTAssertEqual(ScreenshotMask.textRanges("t \(token)", values: ["abcdefghijkl"]), [NSRange(location: 2, length: token.utf16.count)])
        // UTF-16 offsets, as the DOM counts.
        let emoji = "🙂 AKIAIOSFODNN7EXAMPLE"
        XCTAssertEqual(Secrets.tokenRanges(in: emoji), [NSRange(location: 3, length: 20)])
    }

    func testTabEnvironmentValues() {
        let values = ScreenshotMask.values(env: ["API_TOKEN": "tok-12345678", "PATH": "/usr/bin", "DB_PASSWORD": "pw", "HOME": "/Users/x"])
        XCTAssertEqual(values, ["tok-12345678"], "secret names only, and none shorter than four")
    }

    func testWhichFieldsAreBoxed() {
        let rect: [Double] = [0, 0, 100, 20]
        func boxed(_ field: ScreenshotMask.Field, _ values: [String] = []) -> Bool { ScreenshotMask.isSensitive(field, values: values) }
        XCTAssertTrue(boxed(.init(r: rect, type: "password")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", ac: "one-time-code")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", ac: "section-pay cc-number")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", ac: "new-password")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", name: "api_key")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", id: "clientSecret")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", name: "REDISCLI_AUTH")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", label: "Your API key")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", label: "PIN")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", label: "Personal access token")))
        XCTAssertTrue(boxed(.init(r: rect, type: "text", name: "note", value: "AKIAIOSFODNN7EXAMPLE")), "a token in its value")
        XCTAssertTrue(boxed(.init(r: rect, type: "text", name: "note", value: "is hunter2-secret"), ["hunter2-secret"]), "an env value in its value")
        XCTAssertFalse(boxed(.init(r: rect, type: "text", ac: "email", name: "email", id: "q", label: "Search", value: "hello")))
        XCTAssertFalse(boxed(.init(r: rect, type: "text", label: "Keyboard layout")))
        XCTAssertFalse(boxed(.init(r: rect, type: "text", label: "Spinner speed")), "PIN only as a word")
    }

    func testCountedRegions() {
        let a = CGRect(x: 10, y: 10, width: 100, height: 20)
        let inside = CGRect(x: 20, y: 12, width: 30, height: 10)
        let b = CGRect(x: 10, y: 50, width: 80, height: 20)
        // A wrapped match is one region over two lines; a value inside a token isn't counted again; a duplicate once.
        let regions = ScreenshotMask.distinct([[a], [inside], [b, CGRect(x: 0, y: 72, width: 40, height: 20)], [a], [.zero]])
        XCTAssertEqual(regions.count, 2)
        XCTAssertEqual(regions.first, [a])
    }

    func testPixelRects() {
        // A 2x picture of a 200×100 viewport.
        let rects = ScreenshotMask.pixelRects(
            [[CGRect(x: 10, y: 20, width: 30, height: 10)], [CGRect(x: 190, y: 90, width: 50, height: 50)]], viewport: CGSize(width: 200, height: 100), image: CGSize(width: 400, height: 200))
        XCTAssertEqual(rects.first, CGRect(x: 16, y: 36, width: 68, height: 28), "scaled and padded by 2 CSS px")
        XCTAssertEqual(rects.last, CGRect(x: 376, y: 176, width: 24, height: 24), "clipped to the picture")
    }

    func testBoxesAreOpaqueWhereTheyAreAndNowhereElse() throws {
        let width = 80
        let height = 40
        let context = try XCTUnwrap(
            CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let white = try XCTUnwrap(context.makeImage())
        // Top-left origin: 10 px in from the left, 5 px down.
        let drawn = try XCTUnwrap(ScreenshotMask.draw([CGRect(x: 10, y: 5, width: 20, height: 10)], on: white))
        let png = try XCTUnwrap(ScreenshotMask.png(drawn))
        let decoded = try XCTUnwrap(NSBitmapImageRep(data: png)?.cgImage)
        let bytes = ScreenshotMask.rgba(decoded)
        func isBox(_ x: Int, _ y: Int) -> Bool { ScreenshotMask.isBox(bytes, width: width, x: x, y: y) }
        for (x, y) in [(10, 5), (29, 14), (20, 10)] { XCTAssertTrue(isBox(x, y), "(\(x), \(y)) inside") }
        for (x, y) in [(9, 5), (30, 10), (20, 4), (20, 15), (70, 35)] { XCTAssertFalse(isBox(x, y), "(\(x), \(y)) outside") }
    }

    func testSummaryNeverClaimsComplete() {
        XCTAssertEqual(ScreenshotMask.caption(hidden: 1, masked: true), "1 region hidden")
        XCTAssertEqual(ScreenshotMask.caption(hidden: 0, masked: false), "Not masked")
        let said = ScreenshotMask.summary(hidden: 4, masked: true, unreadFrames: 2)
        XCTAssertTrue(said.hasPrefix("4 regions hidden; 2 embedded frames from other sites could not be read"), said)
        XCTAssertTrue(said.contains("may miss some"), said)
    }
}

/// The agent's tool: masked unless the setting says not, the count said,
/// a production-pinned tab asked first.
@MainActor
final class ScreenshotMaskMCPTests: XCTestCase {
    private let browser = ShotBrowser()
    private var asked: [WriteConfirmation] = []
    private var answer: String? = ""

    override func setUp() async throws {
        asked = []
        answer = ""
        BrowserMCP.screenshotAsk = { [unowned self] in
            self.asked.append($0)
            return self.answer
        }
    }

    override func tearDown() async throws {
        BrowserMCP.screenshotAsk = { try await MCPApprovals.shared.ask($0) }
        Settings.shared.set("browser.agentScreenshotMasking", nil)
    }

    private func shot() async -> (content: [[String: Any]], error: String?) {
        let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": "browser_screenshot"]]) {
            self.browser
        }
        let result = answer?["result"] as? [String: Any]
        let content = result?["content"] as? [[String: Any]] ?? []
        let error = result?["isError"] as? Bool == true ? content.first?["text"] as? String : (answer?["error"] as? [String: Any])?["message"] as? String
        return (content, error)
    }

    func testMaskedByDefaultAndCounted() async {
        let (content, error) = await shot()
        XCTAssertNil(error)
        XCTAssertEqual(browser.asked, [true])
        XCTAssertEqual(content.count, 2)
        XCTAssertTrue((content.last?["text"] as? String ?? "").hasPrefix("2 regions hidden"))
        XCTAssertTrue(asked.isEmpty, "a tab not pinned to production isn't asked")
    }

    func testTheSettingTurnsItOff() async {
        Settings.shared.set("browser.agentScreenshotMasking", .bool(false))
        let (content, _) = await shot()
        XCTAssertEqual(browser.asked, [false])
        XCTAssertEqual(content.last?["text"] as? String, "Not masked: the page as it shows.")
        XCTAssertTrue(SettingsSchema.heldKeys.contains("browser.agentScreenshotMasking"), "held when edited outside the page")
    }

    func testProductionIsAskedFirst() async {
        browser.isProductionPinned = true
        let (content, error) = await shot()
        XCTAssertNil(error)
        XCTAssertEqual(asked.count, 1)
        XCTAssertTrue(asked.first?.production == true && asked.first?.detail.contains("pinned to production") == true)
        XCTAssertEqual(content.count, 2)
        answer = nil
        let (_, declined) = await shot()
        XCTAssertTrue(declined?.contains("declined") == true, declined ?? "")
        XCTAssertEqual(browser.asked, [true], "a declined screenshot is never taken")
    }
}

private final class ShotBrowser: AgentBrowser {
    var asked: [Bool] = []
    var isProductionPinned = false
    var currentURL: URL? { URL(string: "http://localhost:3000/") }
    func screenshot(masked: Bool) async throws -> PageScreenshot {
        asked.append(masked)
        return PageScreenshot(png: Data([0x89, 0x50, 0x4E, 0x47]), hidden: masked ? 2 : 0, masked: masked)
    }
    func navigate(_ url: URL, timeout: TimeInterval) async throws {}
    func snapshot() async throws -> String { "" }
    func click(ref: String) async throws {}
    func type(ref: String, text: String, submit: Bool) async throws {}
    func evaluate(_ script: String) async throws -> String { "" }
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
