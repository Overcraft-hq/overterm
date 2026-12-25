import WebKit
import XCTest

@testable import Overterm

/// Shields: where they apply, the per-site list, and the bundled lists
/// compiling in WebKit within its limits.
final class BrowserShieldsTests: XCTestCase {
    private func url(_ text: String) -> URL { URL(string: text)! }

    func testOnForTheWebOffForLocalServersAgentsHostsAndSitesTurnedOff() {
        let agents = AgentHosts.defaults + ["*.acme.dev"]
        XCTAssertTrue(BrowserShields.applies(to: url("https://news.example.com/a"), enabled: true, siteOff: [], agentHosts: agents))
        XCTAssertFalse(BrowserShields.applies(to: url("https://news.example.com/a"), enabled: false, siteOff: [], agentHosts: agents))
        for local in ["http://localhost:5173/", "http://127.0.0.1:8080/", "http://[::1]:3000/", "http://web.app.localhost/", "http://192.168.1.4/"] {
            XCTAssertFalse(BrowserShields.applies(to: url(local), enabled: true, siteOff: [], agentHosts: []), local)
        }
        XCTAssertFalse(BrowserShields.applies(to: url("https://staging.acme.dev/"), enabled: true, siteOff: [], agentHosts: agents), "an agents' host")
        XCTAssertTrue(BrowserShields.applies(to: url("https://news.example.com/"), enabled: true, siteOff: [], agentHosts: ["*"]), "never * for all")
        XCTAssertFalse(BrowserShields.applies(to: url("https://news.example.com/"), enabled: true, siteOff: ["news.example.com"], agentHosts: []))
        XCTAssertFalse(BrowserShields.applies(to: url("https://a.example.com/"), enabled: true, siteOff: ["*.example.com"], agentHosts: []))
        XCTAssertFalse(BrowserShields.applies(to: url("file:///tmp/a.html"), enabled: true, siteOff: [], agentHosts: []))
        XCTAssertFalse(BrowserShields.applies(to: nil, enabled: true, siteOff: [], agentHosts: []))
    }

    func testTheSitesListTogglesOnce() {
        XCTAssertEqual(BrowserShields.toggling("a.com", in: [], off: true), ["a.com"])
        XCTAssertEqual(BrowserShields.toggling("a.com", in: ["A.com"], off: true), ["a.com"], "never twice")
        XCTAssertEqual(BrowserShields.toggling("a.com", in: ["b.com", "a.com"], off: false), ["b.com"])
    }

    @MainActor
    func testTheBundledListsAreWithinWebKitsLimitAndCompile() async throws {
        let folder = try XCTUnwrap(BrowserShields.folder, "Resources/content-rules is bundled")
        let lists = BrowserShields.encodedLists(in: folder)
        XCTAssertGreaterThanOrEqual(lists.count, 2, "EasyList and EasyPrivacy, split")
        for list in lists {
            let rules = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(list.json.utf8)) as? [[String: Any]], list.name)
            XCTAssertLessThan(rules.count, 150_000, "\(list.name): WebKit's cap")
            XCTAssertEqual(rules.last?["action"].flatMap { ($0 as? [String: Any])?["type"] as? String }, "ignore-previous-rules", "exceptions last")
        }
        let compiled = await BrowserShields.load()
        XCTAssertEqual(compiled.count, lists.count, "every list compiles in WebKit")
    }

    @MainActor
    func testShieldsAreOnByDefault() {
        XCTAssertEqual(SettingsSchema.byKey["browser.shields"]?.defaultValue, .bool(true))
        XCTAssertTrue(Settings.shared.browserShields)
        XCTAssertEqual(Settings.shared.browserShieldsOff, [])
    }
}
