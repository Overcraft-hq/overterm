import AppKit
import SwiftUI

/// A pinned tab is only its icon (TERM-U12): ⌘W on it says why it stays
/// rather than beeping, and Rename Tab… edits its name in a popover under
/// it, since there is no room to edit it in place.
extension TerminalWindowController {
    /// Rename Tab…, a double-click: in place, or in a popover for a pinned tab.
    package func beginRename(_ tab: Tab) {
        if tab.isPinned {
            showPinnedRename(for: tab)
        } else {
            store.renamingID = tab.id
        }
    }

    /// ⌘W on a pinned tab: "Pinned: unpin to close" under it, with Unpin.
    /// It goes by itself after a few seconds, or at the next click.
    package func showPinnedCloseNote(for tab: Tab, waiting: Int = 20) {
        guard let theme else { return NSSound.beep() }
        // Just pinned, the strip lays the tab out a turn later: wait for
        // its frame rather than not appearing, but not forever.
        guard store.tabFrames[tab.id] != nil else {
            guard waiting > 0 else { return NSSound.beep() }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self, weak tab] in
                guard let tab else { return }
                self?.showPinnedCloseNote(for: tab, waiting: waiting - 1)
            }
            return
        }
        let content = PinnedCloseNote(theme: theme) { [weak self, weak tab] in
            self?.pinnedTabPopover?.close()
            guard let self, let tab else { return }
            self.store.setPinned(tab, false)
            self.focusSelectedTerminal()
        }
        guard let popover = showPinnedPopover(NSHostingController(rootView: content), under: tab) else { return NSSound.beep() }
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self, weak popover] in
            guard let popover, self?.pinnedTabPopover === popover else { return }
            popover.close()
        }
    }

    /// A pinned tab's name, edited in a popover under it.
    package func showPinnedRename(for tab: Tab, waiting: Int = 20) {
        guard let theme else { return }
        guard store.tabFrames[tab.id] != nil else {
            guard waiting > 0 else { return NSSound.beep() }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self, weak tab] in
                guard let tab else { return }
                self?.showPinnedRename(for: tab, waiting: waiting - 1)
            }
            return
        }
        let model = PinnedRenameModel(tab: tab) { [weak self] in
            self?.pinnedTabPopover?.close()
            self?.pinnedRename = nil
            self?.focusSelectedTerminal()
        }
        guard showPinnedPopover(NSHostingController(rootView: PinnedRenameView(model: model, theme: theme)), under: tab) != nil else {
            return NSSound.beep()
        }
        pinnedRename = model
    }

    /// One pinned tab's popover at a time, under its tab in the strip.
    private func showPinnedPopover(_ content: NSViewController, under tab: Tab) -> NSPopover? {
        pinnedTabPopover?.close()
        pinnedTabPopover = nil
        pinnedRename = nil
        guard let strip = tabBarView, let theme, let frame = store.tabFrames[tab.id] else { return nil }
        let popover = NSPopover()
        popover.behavior = .transient
        popover.appearance = NSAppearance(named: theme.isDark ? .darkAqua : .aqua)
        popover.contentViewController = content
        // Strip frames are top-left; the host is flipped, so that is its space.
        var rect = frame
        if !strip.isFlipped { rect.origin.y = strip.bounds.height - frame.maxY }
        popover.show(relativeTo: rect, of: strip, preferredEdge: strip.isFlipped ? .maxY : .minY)
        pinnedTabPopover = popover
        return popover
    }
}
