import AppKit
import Combine
import SwiftUI

/// Shows a tab's card under it once the pointer has rested there, one for
/// the app. A window of its own, because the strip is in the title bar; it
/// never becomes key, and the pointer goes through it, so it can't take the
/// keyboard or stand in the way of a press or a drag. Any press, scroll or
/// key closes it, as does leaving the tab.
@MainActor
package final class TabHoverPanel {
    package static let shared = TabHoverPanel()

    /// How long the pointer rests before a card, and before the next one
    /// while one shows.
    package static let rest: TimeInterval = 0.6
    package static let next: TimeInterval = 0.1

    private final class Panel: NSPanel {
        override var canBecomeKey: Bool { false }
        override var canBecomeMain: Bool { false }
    }

    private var panel: Panel?
    private var pending: DispatchWorkItem?
    private var monitor: Any?
    private var changes: AnyCancellable?
    private var resigned: NSObjectProtocol?
    private weak var anchor: NSView?
    /// The tab whose card is up.
    package private(set) var shown: Tab.ID?
    package private(set) var card: TabHoverCard?
    private var lastHidden = Date.distantPast

    package var window: NSWindow? { shown == nil ? nil : panel }

    /// The pointer came to `tab`, drawn by `view`.
    package func entered(_ tab: Tab, over view: NSView, theme: ChromeTheme, card: @escaping @MainActor (Tab) -> TabHoverCard) {
        let wait = shown != nil || Date().timeIntervalSince(lastHidden) < 0.3 ? Self.next : Self.rest
        hide()
        anchor = view
        let work = DispatchWorkItem { [weak self, weak tab, weak view] in
            MainActor.assumeIsolated {
                guard let self, let tab, let view, NSEvent.pressedMouseButtons == 0 else { return }
                self.show(tab, over: view, theme: theme, card: card)
            }
        }
        pending = work
        watch()
        DispatchQueue.main.asyncAfter(deadline: .now() + wait, execute: work)
    }

    /// The pointer left `view`: nothing if another tab has it already.
    package func left(_ view: NSView) {
        guard anchor === view else { return }
        hide()
    }

    package func hide() {
        pending?.cancel()
        pending = nil
        changes = nil
        anchor = nil
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        if let resigned { NotificationCenter.default.removeObserver(resigned) }
        resigned = nil
        guard shown != nil else { return }
        shown = nil
        card = nil
        lastHidden = Date()
        panel?.orderOut(nil)
    }

    /// Anything done while a card is up or coming closes it; the event goes
    /// on to where it was going.
    private func watch() {
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel, .keyDown]) { [weak self] event in
            MainActor.assumeIsolated { self?.hide() }
            return event
        }
        resigned = NotificationCenter.default.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.hide() }
        }
    }

    private func show(_ tab: Tab, over view: NSView, theme: ChromeTheme, card: @escaping @MainActor (Tab) -> TabHoverCard) {
        guard view.window?.isVisible == true else { return hide() }
        shown = tab.id
        render(card(tab), over: view, theme: theme)
        changes = tab.objectWillChange.receive(on: DispatchQueue.main).sink { [weak self, weak tab, weak view] _ in
            guard let self, let tab, let view, self.shown == tab.id else { return }
            let next = card(tab)
            if next != self.card { self.render(next, over: view, theme: theme) }
        }
    }

    private func render(_ card: TabHoverCard, over view: NSView, theme: ChromeTheme) {
        guard let window = view.window else { return hide() }
        self.card = card
        let panel = self.panel ?? makePanel()
        self.panel = panel
        let host = NSHostingView(rootView: TabHoverCardView(card: card, theme: theme))
        host.setAccessibilityElement(false)
        let size = host.fittingSize
        panel.contentView = host
        let tab = window.convertToScreen(view.convert(view.bounds, to: nil))
        let frame = Self.frame(size: size, under: tab, in: (window.screen ?? NSScreen.main)?.visibleFrame ?? tab)
        panel.setFrame(frame, display: true)
        panel.invalidateShadow()
        panel.orderFront(nil)
    }

    /// Under the tab, its left edge the tab's, kept on the screen. Pure.
    package nonisolated static func frame(size: CGSize, under tab: CGRect, in screen: CGRect) -> CGRect {
        let x = min(max(tab.minX, screen.minX + 8), max(screen.minX + 8, screen.maxX - size.width - 8))
        let y = max(tab.minY - 6 - size.height, screen.minY)
        return CGRect(x: x.rounded(), y: y.rounded(), width: size.width, height: size.height)
    }

    private func makePanel() -> Panel {
        let panel = Panel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.isReleasedWhenClosed = false
        panel.ignoresMouseEvents = true
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.level = .floating
        panel.hidesOnDeactivate = true
        panel.isExcludedFromWindowsMenu = true
        panel.animationBehavior = .none
        panel.collectionBehavior = [.transient, .ignoresCycle, .fullScreenAuxiliary]
        return panel
    }
}
