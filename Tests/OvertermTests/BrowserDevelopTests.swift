import WebKit
import XCTest

@testable import Overterm
@testable import OvertermSimulator

/// View ▸ Develop's pure parts (browser analysis, Stage 7).
@MainActor
final class BrowserDevelopTests: XCTestCase {
    func testPresetsAreSafarisListInItsOrder() {
        let groups = BrowserUserAgents.presets(safariVersion: "26.2")
        XCTAssertEqual(
            groups.map { $0.map(\.title) },
            [
                ["Safari — macOS", "Safari — iOS — iPhone", "Safari — iPadOS — iPad"],
                ["Microsoft Edge — macOS", "Microsoft Edge — Windows"],
                ["Google Chrome — macOS", "Google Chrome — Windows"],
                ["Firefox — macOS", "Firefox — Windows"],
            ])
        let all = groups.joined()
        XCTAssertEqual(Set(all.map(\.value)).count, all.count, "every preset says something different")
        for preset in all {
            XCTAssertTrue(preset.value.hasPrefix("Mozilla/5.0 ("), preset.title)
            XCTAssertFalse(preset.value.contains("\n"), preset.title)
        }
    }

    func testSafariRowsCarryTheInstalledVersion() {
        let safari = BrowserUserAgents.presets(safariVersion: "27.1")[0]
        XCTAssertTrue(safari.allSatisfy { $0.value.contains("Version/27.1 ") })
        XCTAssertTrue(safari[1].value.contains("iPhone; CPU iPhone OS \(BrowserUserAgents.frozenIOSVersion) like Mac OS X"))
        XCTAssertTrue(safari[1].value.contains("Mobile/"))
        XCTAssertFalse(safari[0].value.contains("Mobile/"))
        let chrome = BrowserUserAgents.presets(safariVersion: "27.1")[2]
        XCTAssertTrue(chrome[1].value.contains("Windows NT 10.0") && chrome[1].value.contains("Chrome/"))
        let edge = BrowserUserAgents.presets(safariVersion: "27.1")[1]
        XCTAssertTrue(edge.allSatisfy { $0.value.contains(" Edg/") })
    }

    func testEveryRowIsABindableCommand() {
        let presets = BrowserUserAgents.presets(safariVersion: "26.2").joined().map(\.id)
        XCTAssertEqual(BrowserUserAgents.ids, ["default"] + presets)
        for id in BrowserUserAgents.ids { XCTAssertNotNil(KeyCommands.byID["browser.userAgent.\(id)"], id) }
    }

    func testWhichRowIsTicked() {
        let iPhone = BrowserUserAgents.presets(safariVersion: "26.2")[0][1]
        XCTAssertEqual(BrowserUserAgents.preset(matching: iPhone.value, safariVersion: "26.2"), iPhone)
        XCTAssertNil(BrowserUserAgents.preset(matching: nil, safariVersion: "26.2"), "WebKit's own is Default")
        XCTAssertNil(BrowserUserAgents.preset(matching: "MyBot/1.0", safariVersion: "26.2"), "a typed one is Other…")
    }

    func testOtherAcceptsOneHeaderLine() {
        XCTAssertEqual(BrowserUserAgents.custom("  MyBot/1.0  "), .success("MyBot/1.0"))
        XCTAssertEqual(BrowserUserAgents.custom("   "), .success(nil), "empty goes back to Default")
        XCTAssertEqual(BrowserUserAgents.custom("a\nb"), .failure(.controlCharacters))
        XCTAssertEqual(BrowserUserAgents.custom("a\tb"), .failure(.controlCharacters))
        XCTAssertEqual(BrowserUserAgents.custom(String(repeating: "x", count: BrowserUserAgents.maxLength + 1)), .failure(.tooLong))
    }

    func testSettingsArePerPageAndStartOff() {
        let settings = BrowserDevelopSettings()
        XCTAssertNil(settings.userAgent)
        XCTAssertFalse(settings.javaScriptDisabled)
        XCTAssertFalse(settings.imagesDisabled)
        var changed = settings
        changed.javaScriptDisabled = true
        XCTAssertNotEqual(changed, settings)
    }

    func testOnlyTheWebsAndFilesAddressesGoOver() {
        XCTAssertTrue(BrowserOpenIn.canOpen(URL(string: "http://localhost:3000/a")))
        XCTAssertTrue(BrowserOpenIn.canOpen(URL(string: "https://example.com")))
        XCTAssertTrue(BrowserOpenIn.canOpen(URL(fileURLWithPath: "/tmp/page.html")))
        XCTAssertFalse(BrowserOpenIn.canOpen(URL(string: "about:blank")))
        XCTAssertFalse(BrowserOpenIn.canOpen(URL(string: "data:text/html,hi")))
        XCTAssertFalse(BrowserOpenIn.canOpen(nil))
    }

    func testTechnologyPreviewOnlyWhenInstalled() {
        let safariOnly: (String) -> URL? = { $0 == "com.apple.Safari" ? URL(fileURLWithPath: "/Applications/Safari.app") : nil }
        XCTAssertEqual(BrowserOpenIn.installed(safariOnly), [.safari])
        let both: (String) -> URL? = { URL(fileURLWithPath: "/Applications/\($0).app") }
        XCTAssertEqual(BrowserOpenIn.installed(both), [.safari, .technologyPreview])
        XCTAssertEqual(BrowserOpenIn.Target.technologyPreview.rawValue, "com.apple.SafariTechnologyPreview")
        XCTAssertTrue(BrowserOpenIn.note(.safari).contains("signed out"))
    }

    func testAnIsolatedRunRecordsRatherThanOpens() async {
        let before = BrowserOpenIn.recorded.count
        let url = URL(string: "http://127.0.0.1:9/page")!
        let problem = await BrowserOpenIn.open(url, in: .safari)
        XCTAssertNil(problem)
        XCTAssertEqual(BrowserOpenIn.recorded.count, before + 1)
        XCTAssertEqual(BrowserOpenIn.recorded.last?.target, "com.apple.Safari")
        XCTAssertEqual(BrowserOpenIn.recorded.last?.url, url)
        let refused = await BrowserOpenIn.open(URL(string: "about:blank")!, in: .safari)
        XCTAssertNotNil(refused)
    }

    func testEmptyCachesKeepsCookiesAndSaysWhose() {
        XCTAssertFalse(BrowserCaches.types.contains(WKWebsiteDataTypeCookies))
        XCTAssertFalse(BrowserCaches.types.contains(WKWebsiteDataTypeLocalStorage))
        XCTAssertTrue(BrowserCaches.types.contains(WKWebsiteDataTypeDiskCache))
        XCTAssertTrue(BrowserCaches.question(checkout: nil).detail.contains("every tab's browser shares"))
        XCTAssertTrue(BrowserCaches.question(checkout: "/work/shop-feature").detail.contains("(shop-feature)"))
        XCTAssertTrue(BrowserCaches.question(checkout: nil).detail.contains("nobody is signed out"))
    }

    func testSaveNames() {
        XCTAssertEqual(BrowserSession.saveName(title: "Demo", url: nil, extension: "pdf"), "Demo.pdf")
        XCTAssertEqual(BrowserSession.saveName(title: " ", url: URL(string: "http://localhost:3000"), extension: "webarchive"), "localhost.webarchive")
        XCTAssertEqual(BrowserSession.saveName(title: "a/b: c", url: nil, extension: "pdf"), "a-b- c.pdf")
    }

    func testSimctlOpenURL() {
        XCTAssertEqual(
            SimulatorControl.openURLArguments("booted", url: URL(string: "http://localhost:3000/?q=1")!),
            ["simctl", "openurl", "booted", "http://localhost:3000/?q=1"])
    }
}
