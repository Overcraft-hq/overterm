#if E2E
import AppKit
import Foundation

/// ⌘K over a page that lists resources (SET-N1): the selected row's verbs
/// first, as its right-click menu has them — greyed with the same reasons,
/// done through the same paths. Docker's are in `paletteVerbChecks`.
extension E2ERunner {
    /// The Kubernetes page's selected row (`id`, `namespace/name`): each of
    /// its menu's verbs a row, greyed exactly as the menu item is; Copy
    /// Name chosen copies it.
    func kubernetesPaletteVerbChecks(id: String) async {
        let page = app.kubernetesPage
        if app.store.showingOverlay != .kubernetes { app.showOverlay(.kubernetes) }
        let selection = page.selection
        page.selection = [id]
        app.openPalette(countingTip: false)
        let rows = app.palette.results.filter { $0.group == .selection }
        // A verb the page offers as its own command (Kubernetes: Copy as kubectl) is that row.
        let commands = Set(app.palette.results.filter { $0.group == .action }.map(\.title))
        let menu = page.verbs(for: [id]).filter { $0.children.isEmpty && !commands.contains("Kubernetes: " + $0.title) }
        check("a verb the page offers as a command is listed once", !rows.contains { commands.contains("Kubernetes: " + $0.title) })
        check(
            "⌘K lists the selected row's verbs first, as its menu does",
            app.palette.results.first?.group == .selection && Set(menu.map(\.title)).isSubset(of: Set(rows.map(\.title)))
                && rows.allSatisfy { $0.subtitle?.contains(id) == true },
            "\(rows.map(\.title)) vs \(menu.map(\.title))")
        let mismatched = menu.filter { verb in rows.first { $0.title == verb.title }?.unavailable != verb.unavailable }
        check("each greyed with the menu's reason, or not at all", mismatched.isEmpty, "\(mismatched.map(\.title))")
        var copied: [String] = []
        let actions = page.actions
        page.actions?.copy = { copied.append($0) }
        if let row = rows.first(where: { $0.title == "Copy Name" }) { app.choosePaletteItem(row, run: true) }
        check("Copy Name from ⌘K copies the row's name", copied == [String(id.split(separator: "/").last ?? "")], "\(copied)")
        page.actions = actions
        if app.paletteView?.isHidden == false { app.hidePalette() }
        page.selection = selection
    }

    /// The Activity page's selected row: its verbs first in ⌘K; Copy chosen
    /// copies the row's line, as the menu's does.
    func activityPaletteVerbChecks() async {
        let page = app.activityPage
        if app.store.showingOverlay != .activity { app.showOverlay(.activity) }
        guard let id = page.selection.first, page.selection.count == 1 else { return check("an Activity row selected for ⌘K", false) }
        app.openPalette(countingTip: false)
        let rows = app.palette.results.filter { $0.group == .selection }
        let menu = page.verbs(for: page.selection, copy: { _ in }).filter { $0.children.isEmpty }
        check(
            "⌘K over Activity lists the selected row's verbs first",
            app.palette.results.first?.group == .selection && Set(menu.map(\.title)).isSubset(of: Set(rows.map(\.title))),
            "\(rows.map(\.title)) vs \(menu.map(\.title))")
        let mismatched = menu.filter { verb in rows.first { $0.title == verb.title }?.unavailable != verb.unavailable }
        check("each greyed with the menu's reason, or not at all", mismatched.isEmpty, "\(mismatched.map(\.title))")
        let pasteboard = NSPasteboard.general.string(forType: .string)
        NSPasteboard.general.clearContents()
        if let row = rows.first(where: { $0.title == "Copy" }) { app.choosePaletteItem(row, run: true) }
        let line = page.lines(for: [id]).joined(separator: "\n")
        check(
            "Copy from ⌘K copies the row's line", !line.isEmpty && NSPasteboard.general.string(forType: .string) == line,
            NSPasteboard.general.string(forType: .string) ?? "nothing")
        NSPasteboard.general.clearContents()
        if let pasteboard { NSPasteboard.general.setString(pasteboard, forType: .string) }
        if app.paletteView?.isHidden == false { app.hidePalette() }
    }
}
#endif
