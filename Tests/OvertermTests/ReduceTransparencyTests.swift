import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// A11Y-G5: macOS's Reduce Transparency read, followed, and the window
/// drawn opaque while it is on — the chrome and the surfaces alike — the
/// Opacity setting kept for when it is off.
@MainActor
final class ReduceTransparencyTests: XCTestCase {
    func testItFollowsTheSystemAsItChanges() {
        var system = false
        let center = NotificationCenter()
        let reduce = ReduceTransparency(system: { system }, center: center)
        XCTAssertFalse(reduce.reduced)
        var said: [Bool] = []
        let sink = reduce.$reduced.dropFirst().sink { said.append($0) }
        system = true
        center.post(name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
        XCTAssertTrue(reduce.reduced, "macOS reduces transparency now")
        center.post(name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
        XCTAssertEqual(said, [true], "another display option's change publishes nothing")
        sink.cancel()
    }

    func testAnOverrideWinsAndGivesItBack() {
        let reduce = ReduceTransparency(system: { true }, center: NotificationCenter())
        reduce.override = false
        XCTAssertFalse(reduce.reduced)
        reduce.override = nil
        XCTAssertTrue(reduce.reduced)
    }

    func testTheWindowIsOpaqueWhileReduced() {
        XCTAssertEqual(ReduceTransparency.opacity(0.8, reduced: true), 1)
        XCTAssertEqual(ReduceTransparency.opacity(0.8, reduced: false), 0.8)
        let theme = ChromeTheme(background: .black, foreground: .white, opacity: ReduceTransparency.opacity(0.7, reduced: true))
        XCTAssertFalse(theme.isTranslucent, "the chrome's ground painted, the window opaque")
    }

    func testTheSurfacesAreOpaqueWhileReducedTheSettingKept() {
        let values: [String: SettingValue] = [
            "appearance.backgroundOpacity": .double(0.8), "appearance.backgroundImage": .string("/tmp/sky.png"),
        ]
        let opaque = Settings.windowLines(values: values, opaque: true)
        XCTAssertFalse(opaque.contains { $0.hasPrefix("background-opacity") || $0.hasPrefix("background-blur") }, "\(opaque)")
        XCTAssertTrue(opaque.contains("background-image = \"/tmp/sky.png\""), "a background image isn't transparency")
        XCTAssertTrue(Settings.windowLines(values: values).contains("background-opacity = 0.8"), "translucent again once it is off")
        XCTAssertFalse(Settings.ghosttyOverrides(values: values, opaque: true).contains("background-opacity"))
    }
}
