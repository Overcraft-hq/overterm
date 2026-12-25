import XCTest

@testable import Overterm

/// `browser.userAgent`: Safari's by default, built the way Safari builds it.
final class BrowserUserAgentChoiceTests: XCTestCase {
    func testSafarisTailOnWebKitsOwnMakesSafarisAgent() {
        let tail = BrowserUserAgents.applicationName(.safari, safariVersion: "26.2")
        XCTAssertEqual(tail, "Version/26.2 Safari/605.1.15")
        // WebKit's own on a Mac, then the tail: Safari's preset exactly.
        let webkit = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)"
        let safari = BrowserUserAgents.presets(safariVersion: "26.2").joined().first { $0.id == "safariMac" }?.value
        XCTAssertEqual("\(webkit) \(tail!)", safari)
        XCTAssertNil(BrowserUserAgents.applicationName(.overterm, safariVersion: "26.2"), "WebKit's own: nothing added")
        XCTAssertNil(BrowserUserAgents.applicationName(.custom, safariVersion: "26.2"))
    }

    func testTheCustomTextOnlyWhenChosenAndOneLine() {
        XCTAssertEqual(BrowserUserAgents.fallback(.custom, custom: "  Mine/1.0 "), "Mine/1.0")
        XCTAssertNil(BrowserUserAgents.fallback(.safari, custom: "Mine/1.0"))
        XCTAssertNil(BrowserUserAgents.fallback(.custom, custom: ""))
        XCTAssertNil(BrowserUserAgents.fallback(.custom, custom: "two\nlines"))
    }

    @MainActor
    func testTheDefaultIsSafari() {
        XCTAssertEqual(SettingsSchema.byKey["browser.userAgent"]?.defaultValue, .string("safari"))
        XCTAssertEqual(Settings.shared.browserUserAgent, .safari)
        let page = BrowserSession()
        XCTAssertEqual(
            page.webView.configuration.applicationNameForUserAgent,
            BrowserUserAgents.applicationName(.safari, safariVersion: BrowserUserAgents.installedSafariVersion))
        page.close()
    }
}
