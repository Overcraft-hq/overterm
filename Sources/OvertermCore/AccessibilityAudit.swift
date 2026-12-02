import Foundation

/// What the accessibility audit (A11Y-N2) judges of a window's tree, as
/// VoiceOver would meet it: every pressable element says what it is, a
/// list's rows say what they hold, and something pressable is a button
/// rather than a group or a picture that happens to take a click. The
/// tree is read by the E2E scenario `accessibilityAudit` (its own window,
/// nothing posted, no input); this is the judging, pure.
///
/// Labels first (issue-tracker#58): contrast has its own floor
/// (`ChromeContrast`), and whether the whole app is a VoiceOver target is
/// decision D-16 (#38) — this checks only what any answer to it needs.
package enum AccessibilityAudit {
    /// One element of the tree, as its accessibility methods answer.
    package struct Element: Equatable, Sendable {
        package var role: String
        package var subrole: String?
        package var label: String?
        package var title: String?
        package var value: String?
        package var help: String?
        package var identifier: String?
        /// `AXPress` among its actions: it takes a click.
        package var pressable: Bool
        /// Where it is, for a failure: the nearest identifier above it, and its class.
        package var context: String?
        /// The role of the element it is a part of: a stepper's arrows and a
        /// scroll bar's parts are said by their control.
        package var parentRole: String?
        /// An AppKit control SwiftUI draws (a switch, a menu's popup cell,
        /// a split button's segment): its label is SwiftUI's own node's,
        /// which a window that is never key — an E2E run's — doesn't build.
        package var swiftUIControl: Bool

        package init(
            role: String, subrole: String? = nil, label: String? = nil, title: String? = nil, value: String? = nil, help: String? = nil,
            identifier: String? = nil, pressable: Bool = false, context: String? = nil, parentRole: String? = nil, swiftUIControl: Bool = false
        ) {
            self.swiftUIControl = swiftUIControl
            self.parentRole = parentRole
            self.context = context
            self.role = role
            self.subrole = subrole
            self.label = label
            self.title = title
            self.value = value
            self.help = help
            self.identifier = identifier
            self.pressable = pressable
        }

        /// What VoiceOver says first: its label, else its title — or the
        /// system's own words for a window's close, minimise, zoom and
        /// full-screen buttons, which their subrole names.
        package var spoken: String? {
            if let subrole, AccessibilityAudit.systemSubroles.contains(subrole) { return subrole }
            for text in [label, title] {
                if let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty { return text }
            }
            return nil
        }

        /// How a failure names it: its identifier, else its role and tooltip.
        package var name: String {
            if let identifier, !identifier.isEmpty { return identifier }
            return [role, help.map { "“\($0)”" }, context.map { "in \($0)" }].compactMap { $0 }.joined(separator: " ")
        }
    }

    /// The roles a person presses: each must say what it does.
    package static let pressableRoles: Set<String> = [
        "AXButton", "AXCheckBox", "AXRadioButton", "AXPopUpButton", "AXMenuButton", "AXLink", "AXDisclosureTriangle",
    ]

    /// The window's own buttons, which VoiceOver names by their subrole.
    package static let systemSubroles: Set<String> = ["AXCloseButton", "AXMinimizeButton", "AXZoomButton", "AXFullScreenButton"]

    /// Controls whose parts VoiceOver names itself (increment, decrement,
    /// page up…): their pressable parts need no label of their own.
    package static let partsSaidByTheirControl: Set<String> = ["AXIncrementor", "AXScrollBar"]

    /// A list's rows: each must say what it holds.
    package static let rowRoles: Set<String> = ["AXRow"]

    /// Roles that take a click without being announced as something to
    /// press: a tap gesture on a group, a text or a picture.
    package static let notAButton: Set<String> = ["AXGroup", "AXStaticText", "AXImage"]

    /// What the audit found over a set of elements.
    package struct Report: Equatable, Sendable {
        package var elements = 0
        package var pressables = 0
        package var rows = 0
        /// Pressable, saying nothing.
        package var unlabeled: [Element] = []
        /// Rows saying nothing.
        package var unlabeledRows: [Element] = []
        /// Taking a click, not a button.
        package var clickableNotButtons: [Element] = []
        /// SwiftUI's controls with no label here: theirs is on a node this
        /// walk can't reach, so not judged — counted, and said.
        package var unverified: [Element] = []

        package var isClean: Bool { unlabeled.isEmpty && unlabeledRows.isEmpty && clickableNotButtons.isEmpty }
    }

    package static func audit(_ elements: [Element]) -> Report {
        var report = Report()
        report.elements = elements.count
        for element in elements {
            if let parent = element.parentRole, partsSaidByTheirControl.contains(parent), pressableRoles.contains(element.role) {
                continue
            } else if pressableRoles.contains(element.role) {
                report.pressables += 1
                if element.spoken == nil { element.swiftUIControl ? report.unverified.append(element) : report.unlabeled.append(element) }
            } else if rowRoles.contains(element.role) {
                report.rows += 1
                if element.spoken == nil { report.unlabeledRows.append(element) }
            } else if element.pressable, notAButton.contains(element.role) {
                report.clickableNotButtons.append(element)
            }
        }
        return report
    }

    /// A failure's detail: the offenders by name, a few of each.
    package static func detail(_ elements: [Element], limit: Int = 12) -> String {
        let names = elements.map(\.name)
        let shown = names.prefix(limit).joined(separator: ", ")
        return names.count > limit ? shown + " … and \(names.count - limit) more" : shown
    }
}
