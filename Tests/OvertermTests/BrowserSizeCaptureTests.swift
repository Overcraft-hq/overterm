import AppKit
import XCTest

@testable import Overterm

/// Capture All Sizes (BROW-N4): its presets — Device Mode's own —, the
/// files' and folder's names, what can be pictured, the PNG drawn at the
/// size asked, and the brief an agent gets; the page's colour scheme.
@MainActor
final class BrowserSizeCaptureTests: XCTestCase {
    func testPresetsAreDeviceModesPhoneTabletLaptopDesktopEachLightAndDark() {
        XCTAssertEqual(BrowserSizeCapture.presets.map(\.id), ["iPhone", "iPad", "laptop", "desktop"])
        XCTAssertEqual(BrowserSizeCapture.presets, BrowserSizeCapture.presetIDs.compactMap(BrowserDevicePresets.preset))
        let shots = BrowserSizeCapture.shots
        XCTAssertEqual(shots.count, 8)
        XCTAssertEqual(shots.prefix(2).map(\.scheme), [.light, .dark])
        XCTAssertEqual(Set(shots.map(\.preset.id)).count, 4)
        XCTAssertEqual(shots.last?.preset.width, 1920)
    }

    func testFileAndFolderNames() {
        let shots = BrowserSizeCapture.shots
        XCTAssertEqual(BrowserSizeCapture.fileName(shots[0], index: 0), "1-iPhone-393x852-light.png")
        XCTAssertEqual(BrowserSizeCapture.fileName(shots[7], index: 7), "8-desktop-1920x1080-dark.png")
        let names = shots.enumerated().map { BrowserSizeCapture.fileName($1, index: $0) }
        XCTAssertEqual(Set(names).count, names.count)
        let date = Date(timeIntervalSince1970: 1_765_000_000)
        XCTAssertEqual(BrowserSizeCapture.folderName(at: date, timeZone: TimeZone(identifier: "UTC")!), "Sizes 2025-12-06 at 05.46.40")
    }

    func testOnlyTheWebAndFilesArePictured() {
        XCTAssertTrue(BrowserSizeCapture.canCapture(URL(string: "http://localhost:3000/")))
        XCTAssertTrue(BrowserSizeCapture.canCapture(URL(string: "https://example.com/a")))
        XCTAssertTrue(BrowserSizeCapture.canCapture(URL(fileURLWithPath: "/tmp/a.html")))
        XCTAssertFalse(BrowserSizeCapture.canCapture(URL(string: "about:blank")))
        XCTAssertFalse(BrowserSizeCapture.canCapture(URL(string: "data:text/html,hi")))
        XCTAssertFalse(BrowserSizeCapture.canCapture(nil))
    }

    func testAPictureIsDrawnAtExactlyTheSizeAsked() throws {
        // A 2x snapshot of a 4 × 3 viewport: 8 × 6 pixels.
        let rep = try XCTUnwrap(
            NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: 8, pixelsHigh: 6, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
        let resized = try XCTUnwrap(BrowserSizeCapture.resized(png, width: 4, height: 3))
        let out = try XCTUnwrap(NSBitmapImageRep(data: resized))
        XCTAssertEqual([out.pixelsWide, out.pixelsHigh], [4, 3])
        XCTAssertEqual(BrowserSizeCapture.resized(png, width: 8, height: 6), png, "already the size: as it was")
        XCTAssertNil(BrowserSizeCapture.resized(Data("not a png".utf8), width: 4, height: 3))
    }

    func testTheBriefListsEachPictureMasksTheAddressAndSaysWhatWasntSettled() {
        let shots = BrowserSizeCapture.shots
        var report = BrowserSizeCapture.Report(folder: URL(fileURLWithPath: "/tmp/Sizes"), loaded: true)
        report.outcomes = [
            .init(shot: shots[0], file: URL(fileURLWithPath: "/tmp/Sizes/1-iPhone-393x852-light.png"), settled: true, hidden: 1),
            .init(shot: shots[1], file: URL(fileURLWithPath: "/tmp/Sizes/2-iPhone-393x852-dark.png"), settled: false),
            .init(shot: shots[2], file: URL(fileURLWithPath: "/tmp/Sizes/3-iPad-820x1180-light.png"), settled: true, laidOut: [820, 1100]),
            .init(shot: shots[3], settled: false, problem: "The page's secret fields couldn't be read, so no screenshot was taken."),
        ]
        let secret = "hunter2-very-secret"
        let page = URL(string: "http://ada:pw@localhost:3000/app?token=abc123&tab=\(secret)")!
        let brief = BrowserAgentBrief.sizes(report, page: page, title: "Shop", masked: true, secretValues: [secret])
        XCTAssertTrue(brief.text.contains("at 2 sizes, light and dark"), brief.text)
        XCTAssertTrue(brief.text.contains("- iPhone, 393 × 852, light: /tmp/Sizes/1-iPhone-393x852-light.png\n"), brief.text)
        XCTAssertTrue(brief.text.contains("2-iPhone-393x852-dark.png (not settled within 5 s, what showed then)"), brief.text)
        XCTAssertTrue(brief.text.contains("(the page laid out at 820 × 1100)"), brief.text)
        XCTAssertTrue(brief.text.contains("- iPad, 820 × 1180, dark: not taken — The page's secret fields"), brief.text)
        XCTAssertTrue(brief.text.contains("Secrets boxed out"))
        XCTAssertTrue(brief.text.contains("the viewport, not the whole page"))
        XCTAssertFalse(brief.text.contains("abc123"), "a token parameter masked")
        XCTAssertFalse(brief.text.contains("pw@"), "the address's credentials masked")
        XCTAssertFalse(brief.text.contains(secret), "the tab's secret values out")
        XCTAssertEqual(brief.subject, "“Shop” at 2 sizes")
        XCTAssertFalse(brief.message.isEmpty)

        report.loaded = false
        report.loadLimit = 2
        let unloaded = BrowserAgentBrief.sizes(report, page: page, title: "", masked: false)
        XCTAssertTrue(unloaded.text.contains("still loading after 2 s"), unloaded.text)
        XCTAssertTrue(unloaded.text.contains("Not masked: browser.agentScreenshotMasking is off."))
        XCTAssertFalse(unloaded.text.contains("not settled within"), "the load's sentence says it once")
        XCTAssertEqual(unloaded.subject, "localhost:3000 at 2 sizes")
    }

    func testThePagesColourSchemeIsItsOwnAndDeviceModeKeepsIt() {
        XCTAssertEqual(BrowserColorScheme.auto.title, "Follow Overterm")
        XCTAssertNil(BrowserColorScheme.auto.appearance)
        XCTAssertEqual(BrowserColorScheme.dark.appearance?.name, .darkAqua)
        let page = BrowserSession()
        XCTAssertEqual(page.colorScheme, .auto)
        page.setColorScheme(.dark)
        XCTAssertEqual(page.webView.appearance?.name, .darkAqua)
        page.toggleDeviceMode()
        XCTAssertEqual(page.device?.colorScheme, .dark, "Device Mode on keeps the page's scheme")
        page.setColorScheme(.light)
        XCTAssertEqual(page.device?.colorScheme, .light, "…and the bar shows a change made elsewhere")
        page.toggleDeviceMode()
        XCTAssertNil(page.device)
        XCTAssertEqual(page.colorScheme, .light, "off, the page's scheme stays")
        XCTAssertEqual(page.webView.appearance?.name, .aqua)
        page.setColorScheme(.auto)
        XCTAssertNil(page.webView.appearance)
    }
}
