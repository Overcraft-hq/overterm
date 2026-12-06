import Foundation
import XCTest

@testable import Overterm
@testable import OvertermSimulator

/// BROW-G11: Device ▸'s app verbs are simctl lines, pure; nothing here runs one.
final class SimulatorVerbTests: XCTestCase {
    func testEachVerbIsOneSimctlLine() {
        let udid = "ABC"
        XCTAssertEqual(SimulatorControl.Verb.openURL("http://localhost:3000").arguments(udid), ["simctl", "openurl", "ABC", "http://localhost:3000"])
        XCTAssertEqual(
            SimulatorControl.Verb.install(URL(fileURLWithPath: "/tmp/Shop.app")).arguments(udid), ["simctl", "install", "ABC", "/tmp/Shop.app"])
        XCTAssertEqual(SimulatorControl.Verb.launch("com.example.shop").arguments(udid), ["simctl", "launch", "ABC", "com.example.shop"])
        XCTAssertEqual(SimulatorControl.Verb.terminate("com.example.shop").arguments(udid), ["simctl", "terminate", "ABC", "com.example.shop"])
        XCTAssertEqual(SimulatorControl.Verb.install(URL(fileURLWithPath: "/tmp/Shop.app")).failure, "Couldn't install Shop.app")
    }

    func testAnAddressTypedBecomesOneOpenurlTakes() {
        XCTAssertEqual(SimulatorControl.openableURL("localhost:3000"), "http://localhost:3000")
        XCTAssertEqual(SimulatorControl.openableURL("  https://example.com/a?b=1 "), "https://example.com/a?b=1")
        XCTAssertEqual(SimulatorControl.openableURL("myapp://orders/7"), "myapp://orders/7")
        XCTAssertEqual(SimulatorControl.openableURL("example.com"), "http://example.com")
        XCTAssertNil(SimulatorControl.openableURL(""))
        XCTAssertNil(SimulatorControl.openableURL("two words"))
    }

    /// BROW-G3: where the device drops taps from other apps, the pane and
    /// the setting say what still works.
    @MainActor
    func testWhatStillWorksIsSaidWhereTapsDont() {
        XCTAssertTrue(SimulatorViewController.ignoresTapsNote.contains("Device ▸ still opens URLs and launches apps"))
        let help = SettingsSchema.byKey["browser.simulator"]?.help ?? ""
        XCTAssertTrue(help.contains("Xcode 27") && help.contains("Device menu"), help)
    }

    func testAnAppsBundleIdentifierIsReadFromItsInfoPlist() throws {
        let app = FileManager.default.temporaryDirectory.appendingPathComponent("SimVerb-\(UUID().uuidString).app", isDirectory: true)
        try FileManager.default.createDirectory(at: app, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: app) }
        XCTAssertNil(SimulatorControl.bundleIdentifier(of: app), "no Info.plist")
        let plist = try PropertyListSerialization.data(fromPropertyList: ["CFBundleIdentifier": "com.example.shop"], format: .binary, options: 0)
        try plist.write(to: app.appendingPathComponent("Info.plist"))
        XCTAssertEqual(SimulatorControl.bundleIdentifier(of: app), "com.example.shop")
    }
}
