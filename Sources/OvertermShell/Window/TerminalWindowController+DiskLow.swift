import AppKit
import Combine

/// Disk's stage 4 in the window (docs/design/disk/analysis.md, 6.9, 8.2):
/// a command that failed for want of space marks its tab and labels its
/// pane; the label goes when the volume has room again; agents' `disk_`
/// reads are answered with the pane's checkout and its tab's note; the
/// guard reads the volumes the known checkouts are on beside the home's.
extension TerminalWindowController {
    /// Set once for the app: every window answers alike.
    package func wireDiskAgents() {
        DiskMCP.scene = { tag in await TerminalWindowController.diskMCPScene(pane: tag) }
        // disk_trash's checks, read as a person's Move to Trash reads them (stage 6).
        func any() -> TerminalWindowController? {
            for window in (NSApp as NSApplication?)?.windows ?? [] {
                if let controller = window.windowController as? TerminalWindowController { return controller }
            }
            return nil
        }
        DiskMCP.trashHost = DiskMCP.TrashHost(
            checkouts: { TerminalWindowController.diskAllKnownCheckouts() },
            live: { paths in await any()?.diskLiveFacts(paths) ?? [:] },
            tabsOpen: { any()?.diskCheckoutsWithTabs() ?? [] },
            production: { checkouts in any()?.diskProductionCheckouts(checkouts) ?? checkouts })
        DiskSpaceGuard.shared.checkouts = { TerminalWindowController.diskAllKnownCheckouts() }
        DiskLowWatch.shared.start()
        DiskFullLabel.showInDisk = { (NSApp.keyWindow?.windowController as? TerminalWindowController)?.showDiskPage(.tools) }
    }

    /// Pane `tag`'s scene: nil for a pane no window has.
    package static func diskMCPScene(pane tag: String) async -> DiskMCP.Scene? {
        guard locate(pane: tag) != nil else { return nil }
        let checkout = await paneCheckout(tag)
        guard let (controller, tab) = locate(pane: tag) else { return nil }
        let path = checkout.map { FileTreeModel.realPath($0) } ?? controller.diskCheckout(of: tab)
        let known = await withCheckedContinuation { (continuation: CheckedContinuation<[DiskKnownCheckout], Never>) in
            diskEveryCheckout { continuation.resume(returning: $0) }
        }
        let note = tab.activity.fromDisk ? tab.activity.note : nil
        return DiskMCP.Scene(checkout: path, tabNote: note, known: known)
    }

    /// Every window's known checkouts: the guard's other volumes.
    package static func diskAllKnownCheckouts() -> [String] {
        var seen = Set<String>()
        var all: [String] = []
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            for path in controller.diskKnownCheckouts() where seen.insert(path).inserted { all.append(path) }
        }
        return all
    }

    /// A pane's command ended (6.9): failed, and its volume under 1 GB or
    /// its last lines saying so — the screen read only then — marks the
    /// tab "disk full — 180 MB available" and labels the pane.
    package func diskCommandFinished(exit: Int?, in pane: TerminalView, of tab: Tab) {
        guard Settings.shared.diskEnabled, let exit, exit != 0 else { return }
        let guarded = DiskSpaceGuard.shared
        let folder = pane.workingDirectory ?? diskCheckout(of: tab)
        let reading = guarded.reading(for: folder)
        guard DiskFailure.caused(exit: exit, available: reading?.space.free, screen: { pane.visibleText }) else { return }
        let available = reading?.space.free
        DiskPaneMarks.shared.mark(pane.processTag, DiskPaneMarks.Mark(label: DiskFailure.label(available: available), volume: reading?.key, available: available))
        if tab.activity.diskFull(DiskFailure.note(available: available), visible: isVisible(tab)) {
            tab.marked(by: pane)
            notifyUnlessHeld(tab)
            updateAttentionBadge()
        }
        // The figure may be a minute old: read it now, for the label's clearing.
        guarded.read()
    }
}

/// Clears the disk-full labels and marks when their volume has room again
/// (above the low-space line), from the guard's figures — nothing read
/// for it.
@MainActor
package final class DiskLowWatch {
    package static let shared = DiskLowWatch()
    private var watching: AnyCancellable?

    package func start() {
        guard watching == nil else { return }
        let guarded = DiskSpaceGuard.shared
        watching = guarded.$space.combineLatest(guarded.$others).dropFirst()
            .receive(on: DispatchQueue.main)
            .sink { _ in MainActor.assumeIsolated { DiskLowWatch.shared.settle() } }
    }

    /// Each mark whose volume is above the line again, taken off — the
    /// pane's label and its tab's mark, unless something else marked it.
    package func settle() {
        let guarded = DiskSpaceGuard.shared
        let gone = DiskPaneMarks.shared.clear { mark in
            let reading = guarded.readings.first { $0.key == (mark.volume ?? "home") } ?? guarded.readings.first
            guard let reading else { return false }
            return Settings.shared.diskEnabled && mark.roomy(free: reading.space.free, lineGB: Settings.shared.diskLowSpaceGB)
        }
        guard !gone.isEmpty else { return }
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            var changed = false
            for tab in controller.store.liveTabs where tab.terminals.contains(where: { gone.contains($0.processTag) }) {
                // Only when no other pane of the tab still says it.
                guard !tab.terminals.contains(where: { DiskPaneMarks.shared.marks[$0.processTag] != nil }) else { continue }
                if tab.activity.diskRecovered() { changed = true }
            }
            if changed { controller.updateAttentionBadge() }
        }
    }
}
