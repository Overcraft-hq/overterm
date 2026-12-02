import XCTest

@testable import OvertermCore

/// A11Y-N2's judging, pure: what the E2E scenario `accessibilityAudit`
/// reports of a window's tree.
final class AccessibilityAuditTests: XCTestCase {
    typealias Element = AccessibilityAudit.Element

    func testAPressableElementMustSayWhatItIs() {
        let report = AccessibilityAudit.audit([
            Element(role: "AXButton", label: "Close Tab"),
            Element(role: "AXButton", title: "Plan"),
            Element(role: "AXButton", label: "  ", identifier: "terraform.panel.blank"),
            Element(role: "AXCheckBox", help: "Wrap lines"),
            Element(role: "AXStaticText", value: "nothing to press"),
        ])
        XCTAssertEqual(report.elements, 5)
        XCTAssertEqual(report.pressables, 4)
        XCTAssertEqual(report.unlabeled.map(\.name), ["terraform.panel.blank", "AXCheckBox “Wrap lines”"], "a blank label says nothing; a tooltip is not a label")
        XCTAssertFalse(report.isClean)
    }

    func testRowsSayWhatTheyHold() {
        let report = AccessibilityAudit.audit([Element(role: "AXRow", label: "web, running, nginx"), Element(role: "AXRow", identifier: "docker.row")])
        XCTAssertEqual(report.rows, 2)
        XCTAssertEqual(report.unlabeledRows.map(\.name), ["docker.row"])
    }

    func testWhatTakesAClickIsAButton() {
        let report = AccessibilityAudit.audit([
            Element(role: "AXGroup", label: "a card", identifier: "kube.card", pressable: true),
            Element(role: "AXGroup", label: "a box"),
            Element(role: "AXButton", label: "Open", pressable: true),
            Element(role: "AXRow", label: "a row", pressable: true),
        ])
        XCTAssertEqual(report.clickableNotButtons.map(\.name), ["kube.card"], "a row selects, a button presses; a group taking a click is neither")
    }

    /// A stepper's arrows and a scroll bar's parts are said by their
    /// control; SwiftUI's own controls are counted, not judged, where
    /// their label's node isn't built.
    func testPartsAndSwiftUIControls() {
        let report = AccessibilityAudit.audit([
            Element(role: "AXButton", parentRole: "AXIncrementor"),
            Element(role: "AXButton", parentRole: "AXScrollBar"),
            Element(role: "AXButton", subrole: "AXCloseButton"),
            Element(role: "AXButton", swiftUIControl: true),
            Element(role: "AXMenuButton", label: "New Tab", swiftUIControl: true),
        ])
        XCTAssertEqual(report.unlabeled, [])
        XCTAssertEqual(report.unverified.count, 1)
        XCTAssertEqual(report.pressables, 3, "a control's parts aren't counted as its own")
    }

    func testTheDetailIsBounded() {
        let many = (1...20).map { Element(role: "AXButton", identifier: "b\($0)") }
        XCTAssertEqual(AccessibilityAudit.detail(many, limit: 2), "b1, b2 … and 18 more")
        XCTAssertTrue(AccessibilityAudit.audit([]).isClean)
    }
}
