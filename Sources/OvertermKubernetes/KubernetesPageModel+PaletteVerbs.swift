import Foundation

extension KubernetesPageModel {
    /// The list on screen's selected rows and their verbs, as its right-click
    /// menu has them (`verbs(for:)`, `gitOpsVerbs(for:)`, `allPinnedVerbs(for:)`):
    /// ⌘K's rows while the page shows (SET-N1) — a write among them asked
    /// through the same guard. Nil where no list shows (the Overview, Helm,
    /// Forwards) or nothing is selected.
    package func selectedVerbs() -> ResourceSelection? {
        func subject(_ names: [String]) -> String? {
            guard let first = names.first else { return nil }
            return names.count > 1 ? "\(first) and \(names.count - 1) more" : first
        }
        switch listIdentifier {
        case Self.gitOpsTable:
            let ids = gitOpsView.selection
            let names = gitOpsAllRows.filter { ids.contains($0.id) }.map(\.ref.description).sorted()
            guard let said = subject(names) ?? (ids.isEmpty ? nil : "Group") else { return nil }
            return ResourceSelection(subject: said, verbs: gitOpsVerbs(for: ids))
        case Self.allPinnedTable:
            guard let row = allPinnedRows.first(where: { allPinnedSelection.contains($0.id) }) else { return nil }
            return ResourceSelection(subject: "\(row.context) \(row.row.id.description)", verbs: allPinnedVerbs(for: allPinnedSelection))
        default:
            guard showsSection else { return nil }
            let names = model.rows.sorted.filter { selection.contains($0.id.description) }.map(\.id.description)
            guard let said = subject(names) else { return nil }
            return ResourceSelection(subject: "\(KubeKindCatalog.title(of: model.kind)) \(said)", verbs: verbs(for: selection))
        }
    }
}
