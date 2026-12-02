#if E2E
import AppKit

/// A11Y-G2: the strip's tabs and island chips as a screen reader finds
/// them — the press view in front of each is the element, with a role, a
/// label from its name, island and state, its selection, a press that does
/// what a click does, and Close as a named action. Read off the views
/// themselves (the window is never key here, and SwiftUI builds the
/// toolbar's accessibility tree lazily); `layout` checks that a press still
/// lands on the same view.
extension E2ERunner {
    /// Every tab's and chip's element in the strip, by its identifier.
    func stripElements() -> [String: StripPressNSView] {
        var found: [String: StripPressNSView] = [:]
        func walk(_ view: NSView) {
            if let press = view as? StripPressNSView, let id = press.element?.identifier { found[id] = press }
            view.subviews.forEach(walk)
        }
        if let strip = app.tabBarView { walk(strip) }
        return found
    }

    func stripElement(for tab: Tab) -> StripPressNSView? { stripElements()["strip.tab.\(tab.id.uuidString)"] }

    /// In `groups`: an island holding `inside` (the first with an agent),
    /// and `loose` outside it.
    func stripAccessibilityChecks(group: TabGroup, inside: [Tab], loose: Tab) async {
        check(
            "every tab and the chip are elements in the strip",
            await eventually(5) { (inside + [loose]).allSatisfy { self.stripElement(for: $0) != nil } && self.stripElements()["strip.group.\(group.id.uuidString)"] != nil },
            "\(stripElements().keys.sorted())")
        guard let first = inside.first, let element = stripElement(for: first) else { return }
        check(
            "a tab is a tab button",
            element.isAccessibilityElement() && element.accessibilityRole() == .radioButton
                && element.accessibilitySubrole()?.rawValue == "AXTabButton", "\(String(describing: element.accessibilityRole()))")
        let label = element.accessibilityLabel() ?? ""
        check(
            "its label says its name, its agent and its island",
            label.hasPrefix(first.title) && label.contains(first.agent?.name ?? "-") && label.contains("in \(group.name)"), label)
        check("a loose tab names no island", stripElement(for: loose)?.accessibilityLabel()?.contains(" in ") == false, stripElement(for: loose)?.accessibilityLabel() ?? "")
        check("it has Close as a named action", element.accessibilityCustomActions()?.contains { $0.name == "Close Tab" } == true)
        check(
            "the selected tab, and only it, says so",
            await eventually(3) {
                self.stripElements().values.filter { $0.element?.kind == .tab && $0.isAccessibilitySelected() }.map(\.element?.identifier)
                    == [self.app.store.selected.map { "strip.tab.\($0.id.uuidString)" }]
            })
        // VoiceOver's press selects, as a click does.
        let other = inside.first { $0 !== app.store.selected } ?? loose
        check("VoiceOver's press selects the tab", stripElement(for: other)?.accessibilityPerformPress() == true && app.store.selected === other)
        check(
            "and its element follows", await eventually(3) { self.stripElement(for: other)?.isAccessibilitySelected() == true && self.stripElement(for: other)?.accessibilityValue() as? NSNumber == 1 }
        )

        // The chip: a button, its value whether the island is folded; its
        // press folds it, as a click does.
        let chipID = "strip.group.\(group.id.uuidString)"
        guard let chip = stripElements()[chipID] else { return check("the chip's element", false) }
        check("the chip is a button", chip.accessibilityRole() == .button)
        check(
            "its label names the island and its tabs", chip.accessibilityLabel()?.hasPrefix("\(group.name), group of \(inside.count) tabs") == true,
            chip.accessibilityLabel() ?? "")
        check("its value says it is open", chip.accessibilityValue() as? String == "expanded")
        check("its actions go to it and rename it", Set(chip.accessibilityCustomActions()?.map(\.name) ?? []) == ["Go to Group", "Rename Group"])
        check("VoiceOver's press folds the island", chip.accessibilityPerformPress() && group.isCollapsed)
        check("and the chip says so", await eventually(3) { self.stripElements()[chipID]?.accessibilityValue() as? String == "collapsed" })
        _ = stripElements()[chipID]?.accessibilityPerformPress()
        check("pressed again it opens", await eventually(3) { !group.isCollapsed && self.stripElements()[chipID]?.accessibilityValue() as? String == "expanded" })
        await eventually(3) { inside.allSatisfy { self.app.store.tabFrames[$0.id] != nil } }
    }

    /// In `attention`: a tab's state is in its words, the moment it is marked.
    func stripSaysMark(of tab: Tab, _ words: String) async {
        check(
            "the strip says the tab \(words)", await eventually(5) { self.stripElement(for: tab)?.accessibilityLabel()?.hasSuffix(words) == true },
            stripElement(for: tab)?.accessibilityLabel() ?? "no element")
    }
}
#endif
