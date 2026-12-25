import Foundation

/// What a screen reader is told of a tab or an island chip in the strip
/// (A11Y-G2): drawn by SwiftUI into layers, they were no elements at all —
/// VoiceOver found the × of a tab and nothing else. The press view in front
/// of each (`StripPressNSView`) is the element now: it already answers the
/// press, so taking the role, the label and the press action there changes
/// nothing about what a click reaches.
///
/// Pure: the words come from what the strip already shows — the tab's name
/// as `Announcer` says it (masked, short), its island, its agent, its
/// state's words (`GroupFocus.describe`) — never a mark's note, which is the
/// pane's own text.
package struct StripElement: Equatable, Sendable {
    package enum Kind: Equatable, Sendable {
        /// A tab: a radio button whose subrole is a tab, as AppKit's own
        /// tab views say theirs — selected or not.
        case tab
        /// An island's chip: a button that folds the island, its value
        /// whether it is folded.
        case group
    }

    package var kind: Kind
    /// Who it is, for the scenarios: `strip.tab.<id>`, `strip.group.<id>`.
    package var identifier: String
    package var label: String
    /// A chip's "collapsed" / "expanded"; a tab says its selection instead.
    package var value: String?
    package var selected: Bool

    /// A tab: its name, then what it is and where, then its state.
    package static func tab(
        id: UUID, name: String, group: String?, agent: String?, kind: TabKind, working: Bool, mark: TabActivity.Mark,
        suspended: Bool, pinned: Bool, muted: Bool = false, kubeContext: String?, production: Bool, selected: Bool
    ) -> StripElement {
        var words = [name]
        if let agent { words.append(agent) } else if kind != .shell { words.append(kind.name) }
        if let group { words.append("in \(group)") }
        if pinned { words.append("pinned") }
        if muted { words.append("muted") }
        if suspended {
            words.append("suspended")
        } else {
            if working { words.append("working") }
            if mark != .none { words.append(GroupFocus.describe(mark)) }
        }
        if let kubeContext { words.append(production ? "production context \(kubeContext)" : "context \(kubeContext)") }
        return StripElement(kind: .tab, identifier: "strip.tab.\(id.uuidString)", label: words.joined(separator: ", "), value: nil, selected: selected)
    }

    /// An island's chip: its name, how many tabs, what needs you inside.
    package static func group(id: UUID, name: String, tabs: Int, needing: Int, working: Int, collapsed: Bool, current: Bool) -> StripElement {
        var words = [name, "group of \(count(tabs, "tab"))"]
        if needing > 0 { words.append("\(needing) \(needing == 1 ? "needs" : "need") you") }
        if working > 0 { words.append("\(working) working") }
        if current { words.append("current") }
        return StripElement(
            kind: .group, identifier: "strip.group.\(id.uuidString)", label: words.joined(separator: ", "), value: collapsed ? "collapsed" : "expanded",
            selected: current)
    }

    /// A chip's label and value: "Tabs that need you", "3".
    package static func chip(_ label: String, count: Int) -> (label: String, value: String) {
        (label, "\(count)")
    }

    private static func count(_ n: Int, _ noun: String) -> String { "\(n) \(noun)\(n == 1 ? "" : "s")" }
}

/// One of an element's actions beside its press, by name (VoiceOver's
/// Actions rotor): a tab's Close, a chip's Go to Group.
package struct StripAction {
    package let name: String
    package let perform: () -> Void

    package init(_ name: String, perform: @escaping () -> Void) {
        self.name = name
        self.perform = perform
    }
}
