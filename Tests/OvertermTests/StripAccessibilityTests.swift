import AppKit
import XCTest

@testable import Overterm

/// A11Y-G2: the strip's tabs and island chips as a screen reader finds them.
@MainActor
final class StripAccessibilityTests: XCTestCase {
    private let id = UUID()

    private func tab(
        name: String = "api", group: String? = nil, agent: String? = nil, kind: TabKind = .shell, working: Bool = false,
        mark: TabActivity.Mark = .none, suspended: Bool = false, pinned: Bool = false, kube: String? = nil, production: Bool = false,
        selected: Bool = false
    ) -> StripElement {
        .tab(
            id: id, name: name, group: group, agent: agent, kind: kind, working: working, mark: mark, suspended: suspended, pinned: pinned,
            kubeContext: kube, production: production, selected: selected)
    }

    func testAPlainTabIsItsName() {
        let element = tab()
        XCTAssertEqual(element.kind, .tab)
        XCTAssertEqual(element.label, "api")
        XCTAssertEqual(element.identifier, "strip.tab.\(id.uuidString)")
        XCTAssertNil(element.value)
        XCTAssertFalse(element.selected)
    }

    func testATabSaysWhatItIsWhereAndItsState() {
        XCTAssertEqual(
            tab(group: "work", agent: "Claude Code", working: true, mark: .waiting, selected: true).label,
            "api, Claude Code, in work, working, needs you")
        XCTAssertEqual(tab(kind: .server, mark: .failed).label, "api, Server, failed")
        XCTAssertEqual(tab(mark: .done).label, "api, finished")
        XCTAssertTrue(tab(selected: true).selected)
    }

    func testSuspendedSaysOnlyThat() {
        XCTAssertEqual(tab(working: true, mark: .waiting, suspended: true, pinned: true).label, "api, pinned, suspended")
    }

    func testAKubernetesContextIsSaidAndProductionNamed() {
        XCTAssertEqual(tab(kube: "dev").label, "api, context dev")
        XCTAssertEqual(tab(kube: "prod-eu", production: true).label, "api, production context prod-eu")
    }

    func testTheNameIsTheAnnouncersMaskedOne() {
        let name = Announcer.tabName(custom: nil, shellTitle: "mysql --password=hunter2 db")
        XCTAssertFalse(tab(name: name).label.contains("hunter2"), tab(name: name).label)
    }

    func testAnIslandChip() {
        let open = StripElement.group(id: id, name: "work", tabs: 1, needing: 0, working: 0, collapsed: false, current: false)
        XCTAssertEqual(open.kind, .group)
        XCTAssertEqual(open.label, "work, group of 1 tab")
        XCTAssertEqual(open.value, "expanded")
        XCTAssertEqual(open.identifier, "strip.group.\(id.uuidString)")
        let shut = StripElement.group(id: id, name: "work", tabs: 3, needing: 2, working: 1, collapsed: true, current: true)
        XCTAssertEqual(shut.label, "work, group of 3 tabs, 2 need you, 1 working, current")
        XCTAssertEqual(shut.value, "collapsed")
        XCTAssertEqual(StripElement.group(id: id, name: "w", tabs: 2, needing: 1, working: 0, collapsed: true, current: false).label, "w, group of 2 tabs, 1 needs you")
    }

    func testAChipsLabelAndValue() {
        let chip = StripElement.chip("Tabs that need you", count: 3)
        XCTAssertEqual(chip.label, "Tabs that need you")
        XCTAssertEqual(chip.value, "3")
    }

    // MARK: The press view as the element

    func testThePressViewIsATabElementWithItsPressAndClose() {
        let view = StripPressNSView(frame: NSRect(x: 0, y: 0, width: 100, height: 30))
        XCTAssertFalse(view.isAccessibilityElement(), "no element until it is told what it is")
        var pressed = 0
        var closed = 0
        view.element = tab(group: "work", selected: true)
        view.onAccessibilityPress = { pressed += 1 }
        view.actions = [StripAction("Close Tab") { closed += 1 }]
        XCTAssertTrue(view.isAccessibilityElement())
        XCTAssertEqual(view.accessibilityRole(), .radioButton)
        XCTAssertEqual(view.accessibilitySubrole()?.rawValue, "AXTabButton")
        XCTAssertEqual(view.accessibilityLabel(), "api, in work")
        XCTAssertEqual(view.accessibilityValue() as? NSNumber, 1)
        XCTAssertTrue(view.isAccessibilitySelected())
        XCTAssertEqual(view.accessibilityIdentifier(), "strip.tab.\(id.uuidString)")
        XCTAssertTrue(view.accessibilityPerformPress())
        XCTAssertEqual(pressed, 1)
        let close = view.accessibilityCustomActions()?.first
        XCTAssertEqual(close?.name, "Close Tab")
        _ = close?.handler?()
        XCTAssertEqual(closed, 1)
    }

    func testAChipsPressViewIsAButtonWithItsValue() {
        let view = StripPressNSView()
        view.element = .group(id: id, name: "work", tabs: 2, needing: 0, working: 0, collapsed: true, current: false)
        XCTAssertEqual(view.accessibilityRole(), .button)
        XCTAssertNotEqual(view.accessibilitySubrole()?.rawValue, "AXTabButton")
        XCTAssertEqual(view.accessibilityValue() as? String, "collapsed")
        XCTAssertFalse(view.accessibilityPerformPress(), "no press wired, none claimed")
    }

    /// What answers a press is not the accessibility's to change: the view
    /// still takes it, still says it doesn't move the window.
    func testAccessibilityChangesNothingAboutThePress() {
        let view = StripPressNSView(frame: NSRect(x: 0, y: 0, width: 100, height: 30))
        let host = NSView(frame: NSRect(x: 0, y: 0, width: 200, height: 30))
        host.addSubview(view)
        view.element = tab()
        view.onAccessibilityPress = {}
        XCTAssertTrue(host.hitTest(NSPoint(x: 50, y: 15)) === view)
        XCTAssertFalse(view.mouseDownCanMoveWindow)
    }
}
