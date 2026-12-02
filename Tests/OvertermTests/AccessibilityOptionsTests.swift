import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// Settings ▸ Accessibility (A11Y-N1): four settings, each following macOS
/// until set, handed to the objects that already ask the system.
@MainActor
final class AccessibilityOptionsTests: XCTestCase {
    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-a11y-\(UUID().uuidString)")

    override func tearDown() {
        try? FileManager.default.removeItem(at: dir)
    }

    func testTheSectionHasFourSettingsThatFollowTheSystem() {
        let specs = SettingsSchema.specs(in: .accessibility)
        XCTAssertEqual(Set(specs.map(\.key)), AccessibilityOptions.keys)
        XCTAssertEqual(SettingsSchema.byKey["accessibility.motion"]?.defaultValue, .string("system"))
        XCTAssertEqual(SettingsSchema.byKey["accessibility.contrast"]?.defaultValue, .string("system"))
        XCTAssertEqual(SettingsSchema.byKey["accessibility.statusShapes"]?.defaultValue, .string("system"))
        XCTAssertEqual(SettingsSchema.byKey["accessibility.announceAgents"]?.defaultValue, .bool(true))
        XCTAssertTrue(SettingsSection.accessibility.matches("reduce motion"))
        XCTAssertTrue(SettingsSection.accessibility.matches("VoiceOver"))
        XCTAssertFalse(SettingsSection.accessibility.matches("theme"), "the settings scenario's search for theme finds Themes and Editor alone")
    }

    func testUntouchedSettingsChangeNothing() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        XCTAssertEqual(AccessibilityOptions.Choices { settings.value($0) }, AccessibilityOptions.Choices())

        let motion = Motion(system: { true }, center: NotificationCenter())
        let contrast = IncreaseContrast(system: { false }, center: NotificationCenter())
        let shapes = StatusShapes(system: { false }, center: NotificationCenter())
        let announcer = Announcer(records: true)
        AccessibilityOptions.apply(.init(), motion: motion, contrast: contrast, shapes: shapes, announcer: announcer)
        XCTAssertTrue(motion.reduced, "the system's Reduce Motion")
        XCTAssertFalse(contrast.high)
        XCTAssertFalse(shapes.differentiate)
        XCTAssertTrue(announcer.announcesMarks)
    }

    func testTheSettingsAreRead() throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        settings.set("accessibility.motion", .string("full"))
        settings.set("accessibility.contrast", .string("high"))
        settings.set("accessibility.statusShapes", .string("always"))
        settings.set("accessibility.announceAgents", .bool(false))
        XCTAssertEqual(
            AccessibilityOptions.Choices { settings.value($0) },
            AccessibilityOptions.Choices(motion: .full, contrast: .high, shapes: .always, announceAgents: false))
        // A value the schema doesn't know is the default.
        let odd = AccessibilityOptions.Choices { $0 == "accessibility.motion" ? .string("sideways") : nil }
        XCTAssertEqual(odd.motion, .system)
    }

    func testASetChoiceAnswersForTheAppWhateverTheSystemSays() {
        var system = true
        let center = NotificationCenter()
        let motion = Motion(system: { system }, center: center)
        let contrast = IncreaseContrast(system: { system }, center: center)
        let shapes = StatusShapes(system: { !system }, center: center)
        let announcer = Announcer(records: true)
        AccessibilityOptions.apply(
            .init(motion: .full, contrast: .standard, shapes: .always, announceAgents: false),
            motion: motion, contrast: contrast, shapes: shapes, announcer: announcer)
        XCTAssertFalse(motion.reduced, "full, though macOS reduces motion")
        XCTAssertFalse(contrast.high, "standard, though macOS increases contrast")
        XCTAssertTrue(shapes.differentiate, "always, though macOS doesn't ask")
        XCTAssertFalse(announcer.announcesMarks)

        AccessibilityOptions.apply(.init(motion: .reduced, contrast: .high), motion: motion, contrast: contrast, shapes: shapes, announcer: announcer)
        system = false
        center.post(name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
        XCTAssertTrue(motion.reduced, "reduced, though macOS no longer does")
        XCTAssertTrue(contrast.high)
        XCTAssertTrue(shapes.differentiate, "back to the system, which now asks")

        // A scenario's override still wins over the setting.
        motion.override = false
        XCTAssertFalse(motion.reduced)
        AccessibilityOptions.apply(.init(), motion: motion, contrast: contrast, shapes: shapes, announcer: announcer)
        motion.override = nil
        XCTAssertFalse(motion.reduced, "the system again")
        XCTAssertFalse(contrast.high)
    }

    func testTheDecisions() {
        XCTAssertTrue(Motion.decide(override: nil, preference: true, system: false))
        XCTAssertFalse(Motion.decide(override: nil, preference: false, system: true))
        XCTAssertFalse(Motion.decide(override: false, preference: true, system: true))
        XCTAssertTrue(StatusShapes.decide(override: nil, always: true, system: false))
        XCTAssertTrue(StatusShapes.decide(override: nil, always: false, system: true))
        XCTAssertFalse(StatusShapes.decide(override: false, always: true, system: true))
    }

    func testAgentsAreNotAnnouncedWhenTurnedOff() {
        let announcer = Announcer(records: true)
        let tab = Tab(terminal: TerminalView())
        tab.customTitle = "api"
        announcer.announcesMarks = false
        announcer.announceMark(on: tab, mark: .waiting)
        XCTAssertTrue(announcer.recorded.isEmpty)
        announcer.announce("Deleted pod web")
        XCTAssertEqual(announcer.recorded.map(\.text), ["Deleted pod web"], "a write's outcome is still said")
        announcer.announcesMarks = true
        announcer.announceMark(on: tab, mark: .waiting)
        XCTAssertEqual(announcer.recorded.last?.text, "api needs you")
    }

    /// High contrast: the secondary and tertiary text to 7:1 and 4.5:1 where
    /// the grounds allow it, and heavier hairlines.
    func testHighContrastRaisesTheFloorsAndTheHairlines() {
        let background = NSColor(srgbRed: 0.16, green: 0.17, blue: 0.20, alpha: 1)
        let foreground = NSColor(srgbRed: 0.55, green: 0.57, blue: 0.60, alpha: 1)
        let standard = ChromeTheme(background: background, foreground: foreground)
        let high = ChromeTheme(background: background, foreground: foreground, highContrast: true)
        XCTAssertTrue(high.highContrast)
        func rgb(_ color: NSColor) -> (ChromeContrast.RGB, Double) {
            let c = color.usingColorSpace(.sRGB) ?? color
            return (ChromeContrast.RGB(Double(c.redComponent), Double(c.greenComponent), Double(c.blueComponent)), Double(c.alphaComponent))
        }
        func worst(_ theme: ChromeTheme, _ text: NSColor) -> Double {
            let (color, alpha) = rgb(text)
            return [theme.winNS, theme.cardNS].map { rgb($0).0 }.map { ChromeContrast.ratio(color.over($0, alpha: alpha), $0) }.min() ?? 0
        }
        XCTAssertLessThan(worst(standard, standard.text2NS), 7)
        XCTAssertGreaterThanOrEqual(worst(high, high.text2NS), 7 - 0.01)
        XCTAssertGreaterThanOrEqual(worst(high, high.text3NS), 4.5 - 0.01)
        XCTAssertGreaterThan(high.borderNS.alphaComponent, standard.borderNS.alphaComponent)

        // The same colours with the contrast changed: drawn again.
        let revision = standard.revision
        standard.apply(background: background, foreground: foreground, highContrast: true)
        XCTAssertEqual(standard.revision, revision + 1)
        standard.apply(background: background, foreground: foreground, highContrast: true)
        XCTAssertEqual(standard.revision, revision + 1, "the same again says nothing")
    }
}
