#if E2E
import AppKit
import Foundation

/// K8S-U5: each kind's list as it was left — its sort, wide or not, the
/// columns the header's menu took out — after a look at another kind.
extension E2ERunner {
    package func kubernetesListLayoutChecks(_ page: KubernetesPageModel) async {
        guard let services = KubernetesModel.shared.catalog.kind(fullName: "services") else {
            check("fake-dev serves services", false)
            return
        }
        guard let ready = page.columns.first(where: { $0.title == "Ready" }), let restarts = page.columns.first(where: { $0.title == "Restarts" })
        else {
            check("the Pods list's Ready and Restarts", false, "\(page.columns.map(\.title))")
            return
        }
        func table() -> NSTableView? {
            Self.find(NSTableView.self, in: window.contentView, where: { $0.accessibilityIdentifier() == "kubernetes.list" })
        }
        func shows(_ id: String) -> Bool { table().map { $0.column(withIdentifier: NSUserInterfaceItemIdentifier(id)) >= 0 } ?? false }

        // The header's menu: every column, wide's too, Name never; ticked while shown.
        guard let menu = table()?.headerView?.menu else {
            check("the Pods list's header has a column menu", false)
            return
        }
        menu.delegate?.menuNeedsUpdate?(menu)
        let titles = menu.items.map(\.title)
        check(
            "the header's menu offers every column, wide's too, but Name",
            titles.contains("Ready") && titles.contains("IP") && !titles.contains("Name"), "\(titles)")
        check("a shown column ticked", menu.items.first { $0.title == "Ready" }?.state == .on)
        if let item = menu.items.first(where: { $0.title == "Ready" }), let action = item.action {
            NSApp.sendAction(action, to: item.target, from: item)
        }
        check("picked, Ready leaves the list", await eventually(5) { !shows(ready.id) }, "\(page.columns.map(\.title))")
        page.sort = ResourceSort(column: restarts.id, ascending: false)
        // A header dragged, by the table's own move.
        let before = page.columns.map(\.id)
        if before.count > 2 { table()?.moveColumn(1, toColumn: 2) }
        let moved = page.columns.map(\.id)
        check("a column dragged stays there", moved != before && Set(moved) == Set(before), "\(before) \(moved)")

        page.showKind(services)
        check("Services' own list: unsorted, every column", await eventually(10) { page.sort == nil && page.hiddenColumns.isEmpty && page.title == "Services" }, page.title)
        page.showKind(.pods)
        check(
            "back on Pods: sorted by Restarts, Ready still hidden",
            await eventually(10) { page.sort == ResourceSort(column: restarts.id, ascending: false) && page.rows.count >= 2 && !shows(ready.id) },
            "\(String(describing: page.sort)) \(page.columns.map(\.title))")

        check(
            "and the dragged column where it was put",
            await eventually(5) { page.columns.map(\.id) == moved && table()?.tableColumns.map(\.identifier.rawValue) == moved }, "\(page.columns.map(\.id))")
        if let menu = table()?.headerView?.menu {
            menu.delegate?.menuNeedsUpdate?(menu)
            if let item = menu.items.first(where: { $0.title == "Reset Column Order and Widths" }), let action = item.action {
                NSApp.sendAction(action, to: item.target, from: item)
            }
        }
        check("the menu puts the columns back", await eventually(5) { page.columns.map(\.id) == before && !page.hasDraggedColumns }, "\(page.columns.map(\.id))")

        // As the scenario found it.
        page.toggleColumn(ready.id)
        page.sort = nil
        check("Ready shown again", await eventually(5) { shows(ready.id) })
    }
}
#endif
