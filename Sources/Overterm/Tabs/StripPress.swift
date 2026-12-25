import AppKit
import SwiftUI

/// What a press in the strip is on.
package enum StripPressSubject {
    case tab(Tab)
    case group(TabGroup)
}

package enum StripPressPhase {
    case down, drag, up
}

/// Under each tab and island chip: the view a press on it reaches, from the
/// frame view down, as a real one does.
///
/// The strip is in the title bar, and AppKit asks the view a title-bar
/// press lands on whether it moves the window. SwiftUI draws the tabs into
/// layers, so that view was SwiftUI's scroll content, which says yes: a tab
/// dragged to reorder dragged the window, and the window's event monitor
/// never got the drag. This view says no and takes the press, the drag and
/// the release itself — AppKit sends all three to the view that took the
/// press, wherever the pointer goes. What they do is the window's
/// (`TerminalWindowController.stripPress`).
package final class StripPressNSView: NSView {
    package var onEvent: ((NSEvent, StripPressPhase) -> Void)?

    package override var mouseDownCanMoveWindow: Bool { false }
    package override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    package override func mouseDown(with event: NSEvent) { onEvent?(event, .down) }
    package override func mouseDragged(with event: NSEvent) { onEvent?(event, .drag) }
    package override func mouseUp(with event: NSEvent) { onEvent?(event, .up) }

    /// The pointer over the tab, for its card (`TabHoverPanel`): true as it
    /// comes, false as it goes or the view leaves its window.
    package var onHover: ((NSView, Bool) -> Void)? {
        didSet { if (onHover == nil) != (oldValue == nil) { updateTrackingAreas() } }
    }
    private var hoverArea: NSTrackingArea?

    package override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let hoverArea { removeTrackingArea(hoverArea) }
        hoverArea = nil
        guard onHover != nil else { return }
        let area = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self)
        addTrackingArea(area)
        hoverArea = area
    }
    package override func mouseEntered(with event: NSEvent) { onHover?(self, true) }
    package override func mouseExited(with event: NSEvent) { onHover?(self, false) }
    package override func viewWillMove(toWindow newWindow: NSWindow?) {
        super.viewWillMove(toWindow: newWindow)
        if newWindow == nil { onHover?(self, false) }
    }

    // MARK: Accessibility (A11Y-G2)
    //
    // The element a screen reader finds for the tab or chip: this view,
    // since it is the one in front. None of it is asked by `hitTest` or by
    // AppKit's press handling — what a click reaches is unchanged.

    /// What it is said to be; nil leaves it out of the accessibility tree.
    package var element: StripElement? {
        didSet {
            guard element != oldValue else { return }
            setAccessibilityIdentifier(element?.identifier)
            guard window != nil, oldValue != nil else { return }
            if element?.label != oldValue?.label { NSAccessibility.post(element: self, notification: .titleChanged) }
            if element?.selected != oldValue?.selected || element?.value != oldValue?.value {
                NSAccessibility.post(element: self, notification: .valueChanged)
            }
        }
    }
    /// VoiceOver's press (VO-Space): what a click does — a tab selected, a
    /// chip folded or opened.
    package var onAccessibilityPress: (() -> Void)?
    /// The rest, by name: a tab's Close, a chip's Go to Group.
    package var actions: [StripAction] = [] {
        didSet {
            setAccessibilityCustomActions(
                actions.isEmpty
                    ? nil
                    : actions.map { action in
                        NSAccessibilityCustomAction(name: action.name) {
                            action.perform(); return true
                        }
                    })
        }
    }

    package override func isAccessibilityElement() -> Bool { element != nil }
    package override func accessibilityRole() -> NSAccessibility.Role? {
        guard let element else { return super.accessibilityRole() }
        return element.kind == .tab ? .radioButton : .button
    }
    package override func accessibilitySubrole() -> NSAccessibility.Subrole? {
        element?.kind == .tab ? NSAccessibility.Subrole(rawValue: "AXTabButton") : super.accessibilitySubrole()
    }
    package override func accessibilityLabel() -> String? { element?.label ?? super.accessibilityLabel() }
    package override func accessibilityValue() -> Any? {
        guard let element else { return super.accessibilityValue() }
        return element.kind == .tab ? NSNumber(value: element.selected) : element.value
    }
    package override func isAccessibilitySelected() -> Bool { element?.selected ?? false }
    package override func accessibilityPerformPress() -> Bool {
        guard let onAccessibilityPress else { return false }
        onAccessibilityPress()
        return true
    }
}

package struct StripPressView: NSViewRepresentable {
    package let help: String?
    /// What a screen reader is told it is, its press and its actions.
    package var element: StripElement? = nil
    package var onAccessibilityPress: (() -> Void)? = nil
    package var actions: [StripAction] = []
    /// Given, the tab's card shows in place of `help`'s tooltip, which a
    /// screen reader still reads.
    package var onHover: ((NSView, Bool) -> Void)? = nil
    package let onEvent: (NSEvent, StripPressPhase) -> Void

    package init(
        help: String?, element: StripElement? = nil, onAccessibilityPress: (() -> Void)? = nil, actions: [StripAction] = [],
        onHover: ((NSView, Bool) -> Void)? = nil, onEvent: @escaping (NSEvent, StripPressPhase) -> Void
    ) {
        self.help = help
        self.element = element
        self.onAccessibilityPress = onAccessibilityPress
        self.actions = actions
        self.onHover = onHover
        self.onEvent = onEvent
    }

    package func makeNSView(context: Context) -> StripPressNSView {
        let view = StripPressNSView()
        update(view)
        return view
    }

    package func updateNSView(_ view: StripPressNSView, context: Context) { update(view) }

    private func update(_ view: StripPressNSView) {
        view.onEvent = onEvent
        view.toolTip = onHover == nil ? help : nil
        view.setAccessibilityHelp(help)
        view.onHover = onHover
        view.element = element
        view.onAccessibilityPress = onAccessibilityPress
        view.actions = actions
    }
}

/// A tab's ×, as an AppKit button: over the tab's press view, a SwiftUI
/// Button never saw its click — AppKit gave it to the view under it.
package struct CloseTabButton: NSViewRepresentable {
    package let color: Color
    package let visible: Bool
    /// What VoiceOver calls it: "Close <the tab's name>".
    package var label = "Close Tab"
    package let action: () -> Void
    /// Its tooltip names Close's key as bound now.
    @ObservedObject var keys = Keybindings.shared

    package final class Coordinator: NSObject {
        package var action: () -> Void
        package init(action: @escaping () -> Void) { self.action = action }
        @objc package func clicked() { action() }
    }

    package func makeCoordinator() -> Coordinator { Coordinator(action: action) }

    package func makeNSView(context: Context) -> NSButton {
        let image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close Tab")?
            .withSymbolConfiguration(.init(pointSize: 9, weight: .bold))
        let button = NSButton(image: image ?? NSImage(), target: context.coordinator, action: #selector(Coordinator.clicked))
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.imagePosition = .imageOnly
        button.toolTip = KeyHints.help("Close Tab", command: "tabs.close", keys: keys)
        button.setAccessibilityIdentifier("tabClose")
        button.setAccessibilityLabel(label)
        return button
    }

    package func updateNSView(_ button: NSButton, context: Context) {
        context.coordinator.action = action
        button.toolTip = KeyHints.help("Close Tab", command: "tabs.close", keys: keys)
        button.contentTintColor = NSColor(color)
        button.setAccessibilityLabel(label)
        button.alphaValue = visible ? 1 : 0
    }
}
