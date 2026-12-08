import WebKit
import XCTest

@testable import Overterm

/// Device Mode's pure parts (#149): presets, rotate, a size typed, the fit,
/// the user agent with User Agent's choice, and off giving everything back.
@MainActor
final class BrowserDeviceModeTests: XCTestCase {
    func testPresetsAreTheDevicesAskedFor() {
        let sizes = BrowserDevicePresets.all.map { "\($0.title) \($0.width)×\($0.height) \($0.pixelRatio)x" }
        XCTAssertEqual(
            sizes,
            [
                "iPhone SE 375×667 2x", "iPhone 393×852 3x", "iPhone Pro Max 430×932 3x", "iPad mini 744×1133 2x", "iPad 820×1180 2x",
                "Laptop 1280×800 2x", "Desktop 1920×1080 1x",
            ])
        let agents = Set(BrowserUserAgents.presets(safariVersion: "26.2").joined().map(\.id))
        for preset in BrowserDevicePresets.all { XCTAssertTrue(agents.contains(preset.userAgent), preset.id) }
        let mode = BrowserDeviceMode()
        XCTAssertEqual(mode.presetID, "iPhone")
        XCTAssertEqual(mode.viewport.width, 393)
        XCTAssertEqual(mode.pixelRatio, 3)
        XCTAssertFalse(mode.deviceUserAgent)
        XCTAssertEqual(mode.colorScheme, .auto)
        XCTAssertFalse(mode.printMedia)
    }

    func testRotateTurnsTheViewportAndChoosingKeepsTheOrientation() {
        var mode = BrowserDeviceMode()
        mode.rotate()
        XCTAssertEqual(mode.viewport.width, 852)
        XCTAssertEqual(mode.viewport.height, 393)
        XCTAssertEqual(mode.title, "iPhone — 852 × 393")
        mode.choose(BrowserDevicePresets.preset("iPad")!)
        XCTAssertTrue(mode.landscape)
        XCTAssertEqual(mode.viewport.width, 1180)
        XCTAssertEqual(mode.pixelRatio, 2)
        mode.rotate()
        XCTAssertEqual(mode.viewport.width, 820)
    }

    func testASizeTypedIsCustomAndRefusedOutOfRange() {
        var mode = BrowserDeviceMode()
        mode.rotate()
        XCTAssertTrue(mode.setCustom(width: 852, height: 393), "the same size changes nothing")
        XCTAssertEqual(mode.presetID, "iPhone")
        XCTAssertTrue(mode.setCustom(width: 500, height: 700))
        XCTAssertEqual(mode.presetID, BrowserDevicePresets.customID)
        XCTAssertFalse(mode.landscape)
        XCTAssertEqual(mode.viewport.width, 500)
        XCTAssertEqual(mode.title, "Custom — 500 × 700")
        XCTAssertEqual(mode.userAgentID, "safariIPhone")
        XCTAssertFalse(mode.setCustom(width: 50, height: 700))
        XCTAssertFalse(mode.setCustom(width: 500, height: 9000))
        XCTAssertEqual(mode.viewport.width, 500)
        XCTAssertTrue(mode.setCustom(width: 900, height: 1200))
        XCTAssertEqual(mode.userAgentID, "safariIPad")
        XCTAssertEqual(BrowserDeviceMode.size(" 390 "), 390)
        XCTAssertNil(BrowserDeviceMode.size("39o"))
        XCTAssertNil(BrowserDeviceMode.size("99"))
    }

    func testItFitsAtFullSizeCentredWhenThereIsRoom() {
        let placed = BrowserDeviceFit.layout(viewport: CGSize(width: 393, height: 852), in: CGSize(width: 600, height: 900), canScale: true)
        XCTAssertEqual(placed.scale, 1)
        XCTAssertEqual(placed.frame, CGRect(x: 103, y: 24, width: 393, height: 852))
        XCTAssertNil(BrowserDeviceFit.scaleText(placed.scale))
    }

    func testTooBigItIsScaledToWholePointsAtTheViewportsWidth() {
        let viewport = CGSize(width: 820, height: 1180)
        let placed = BrowserDeviceFit.layout(viewport: viewport, in: CGSize(width: 500, height: 700), canScale: true)
        XCTAssertLessThan(placed.scale, 1)
        XCTAssertEqual(placed.frame.width, placed.frame.width.rounded(), "whole points: WebKit lays out an integer size")
        XCTAssertEqual(placed.frame.width / placed.scale, 820, accuracy: 0.0001, "laid out at the viewport's width")
        XCTAssertLessThanOrEqual(placed.frame.height, 700 - 2 * BrowserDeviceFit.margin)
        XCTAssertGreaterThanOrEqual(placed.frame.minX, 0)
        XCTAssertEqual(BrowserDeviceFit.scaleText(placed.scale), "\(Int((placed.scale * 100).rounded()))% to fit")
        // A docked inspector leaves the page short: the scale follows the height.
        let short = BrowserDeviceFit.layout(viewport: CGSize(width: 393, height: 852), in: CGSize(width: 1100, height: 400), canScale: true)
        XCTAssertEqual(short.frame.height, (852 * short.scale).rounded())
        XCTAssertLessThanOrEqual(short.frame.height, 400 - 2 * BrowserDeviceFit.margin + 1)
        XCTAssertEqual(short.frame.midX, 550, accuracy: 1)
    }

    func testWithoutAWayToScaleItIsCutOffAtTheTop() {
        let placed = BrowserDeviceFit.layout(viewport: CGSize(width: 820, height: 1180), in: CGSize(width: 500, height: 700), canScale: false)
        XCTAssertEqual(placed.scale, 1)
        XCTAssertEqual(placed.frame, CGRect(x: 0, y: -480, width: 820, height: 1180), "its top left shows")
    }

    func testTheUserAgentIsTheDevicesOnlyWhileAsked() {
        let safari = "26.2"
        let iPhone = BrowserUserAgents.presets(safariVersion: safari).joined().first { $0.id == "safariIPhone" }!.value
        let iPad = BrowserUserAgents.presets(safariVersion: safari).joined().first { $0.id == "safariIPad" }!.value
        var mode = BrowserDeviceMode()
        XCTAssertEqual(BrowserDeviceUserAgent.effective(develop: "Mine", device: mode, safariVersion: safari), "Mine")
        mode.deviceUserAgent = true
        XCTAssertEqual(BrowserDeviceUserAgent.effective(develop: "Mine", device: mode, safariVersion: safari), iPhone)
        mode.choose(BrowserDevicePresets.preset("iPadMini")!)
        XCTAssertEqual(BrowserDeviceUserAgent.effective(develop: nil, device: mode, safariVersion: safari), iPad)
        XCTAssertEqual(BrowserDeviceUserAgent.effective(develop: "Mine", device: nil, safariVersion: safari), "Mine", "off: User Agent's choice back")
        XCTAssertNil(BrowserDeviceUserAgent.effective(develop: nil, device: nil, safariVersion: safari))
    }

    func testOffGivesBackWhatThePageHad() {
        let session = BrowserSession()
        let web = session.webView
        session.setUserAgent("Mine")
        var mode = BrowserDeviceMode()
        mode.deviceUserAgent = true
        mode.colorScheme = .dark
        mode.printMedia = true
        session.setDeviceMode(mode)
        XCTAssertEqual(web.appearance?.name, .darkAqua)
        XCTAssertEqual(web.mediaType, "print")
        XCTAssertTrue(web.customUserAgent?.contains("iPhone") == true)
        XCTAssertEqual(session.develop.userAgent, "Mine", "User Agent's choice is kept underneath")
        session.setDeviceMode(nil)
        XCTAssertNil(session.device)
        // The colour scheme is the page's (BROW-N4): it stays, until set back.
        XCTAssertEqual(web.appearance?.name, .darkAqua)
        session.setColorScheme(.auto)
        XCTAssertNil(web.appearance)
        XCTAssertNil(web.mediaType)
        XCTAssertEqual(web.customUserAgent, "Mine")
        // User Agent chosen while the device's is on wins, and turns it off.
        session.setDeviceMode(mode)
        session.setUserAgent(nil)
        XCTAssertEqual(session.device?.deviceUserAgent, false)
        XCTAssertEqual(web.customUserAgent ?? "", "")
    }

    func testTheContainerLaysTheDeviceOutAndGivesTheWholeAreaBack() {
        let container = BrowserPageContainer(frame: NSRect(x: 0, y: 0, width: 800, height: 1000))
        let web = WKWebView(frame: .zero)
        container.addSubview(web)
        XCTAssertEqual(web.frame, container.bounds)
        container.device = BrowserDeviceMode()
        XCTAssertEqual(web.frame.size, CGSize(width: 393, height: 852))
        XCTAssertEqual(web.frame.midX, 400, accuracy: 1)
        XCTAssertTrue(BrowserDeviceEmulation.emulated.contains(web))
        // The inspector docked below shrinks the container, never the device.
        container.frame = NSRect(x: 0, y: 500, width: 800, height: 500)
        XCTAssertEqual(web.frame.width / container.deviceScale, 393, accuracy: 0.001)
        XCTAssertLessThan(container.deviceScale, 1)
        container.device = nil
        XCTAssertEqual(web.frame, container.bounds)
        XCTAssertEqual(container.deviceScale, 1)
        XCTAssertFalse(BrowserDeviceEmulation.emulated.contains(web))
    }
}
