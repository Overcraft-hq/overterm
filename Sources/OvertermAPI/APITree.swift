import AppKit

/// One row of the API panel's tree: a folder or a request, how deep.
package struct APITreeRow: Identifiable, Equatable {
    package let item: APIItem
    package let depth: Int
    package let isExpanded: Bool
    package var id: String { item.id }

    /// What VoiceOver says of it: a request's method, name and how its
    /// last send went; a folder's name and whether it is open.
    package func accessibilityLabel(result: APIExecution.Result?, sending: Bool) -> String {
        if item.isFolder { return "Folder \(item.name), \(isExpanded ? "expanded" : "collapsed")" }
        var label = "\(item.method ?? "GET") \(item.name)"
        if sending {
            label += ", sending"
        } else if let result {
            if let response = result.response {
                label += ", last status \(response.status)"
            } else if result.error != nil {
                label += ", last send failed"
            }
            if !result.tests.isEmpty { label += ", \(result.passed) of \(result.tests.count) tests passed" }
        }
        return label
    }
}

/// The API tree's own keys beyond the sidebar's arrows and Return (API-U1),
/// read before them — ⌘↩ carries a modifier.
package enum APITreeKey: Equatable {
    /// ⌘↩: the request picked, sent.
    case send
    /// ⌫ (⌘⌫ too): Move to Trash…, asked.
    case trash

    /// Pure over the key code and the modifiers held.
    package init?(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) {
        let held = modifiers.intersection([.command, .control, .option, .shift])
        if held == .command, keyCode == 36 || keyCode == 76 {
            self = .send
        } else if held.isEmpty || held == .command, keyCode == 51 || keyCode == 117 {
            self = .trash
        } else {
            return nil
        }
    }
}

/// The tree as the panel draws it and the keyboard walks it: from the
/// collection already read, the filter applied — never a read of its own.
extension APIWorkspace {
    /// The picked collection's tree, filtered by the panel's field.
    package var treeRoot: APIItem? {
        guard let collection else { return nil }
        return collection.tree.filtered(search) ?? APIItem(url: collection.root, name: collection.name, children: [])
    }

    /// The rows on screen: every open folder's contents; all of them while filtering.
    package var treeRows: [APITreeRow] {
        guard let root = treeRoot else { return [] }
        let filtering = !search.isEmpty
        var rows: [APITreeRow] = []
        func walk(_ items: [APIItem], _ depth: Int) {
            for item in items {
                let open = item.isFolder && (filtering || treeExpanded.contains(item.id))
                rows.append(APITreeRow(item: item, depth: depth, isExpanded: open))
                if open, let children = item.children { walk(children, depth + 1) }
            }
        }
        walk(root.children ?? [], 0)
        return rows
    }

    /// The first time a collection shows, its top folders are open.
    package func seedTree() {
        guard let collection, !treeSeeded.contains(collection.root.path) else { return }
        treeSeeded.insert(collection.root.path)
        for child in collection.tree.children ?? [] where child.isFolder { treeExpanded.insert(child.id) }
    }

    package func toggleFolder(_ id: String) {
        if treeExpanded.contains(id) { treeExpanded.remove(id) } else { treeExpanded.insert(id) }
    }

    /// The row picked, while it is on screen.
    package var selectedTreeRow: APITreeRow? { treeRows.first { $0.id == treeSelection } }

    /// A click on a row: picked, and the keyboard to the tree, as a click
    /// in Files does — so the arrows go on from there.
    package func treeClicked(_ item: APIItem) {
        treeSelection = item.id
        takeKeyboard()
    }

    /// ↓/↑: the next or previous row — the first (last) when none is picked.
    package func moveTreeSelection(by step: Int) {
        let rows = treeRows
        guard !rows.isEmpty else { return }
        guard let at = rows.firstIndex(where: { $0.id == treeSelection }) else {
            treeSelection = (step > 0 ? rows.first : rows.last)?.id
            return
        }
        treeSelection = rows[min(max(at + step, 0), rows.count - 1)].id
    }

    /// →: a closed folder opened; an open one's first child picked.
    package func expandTreeSelection() {
        guard let row = selectedTreeRow, row.item.isFolder else { return }
        guard row.isExpanded else { return toggleFolder(row.id) }
        let rows = treeRows
        if let at = rows.firstIndex(of: row), at + 1 < rows.count, rows[at + 1].depth > row.depth { treeSelection = rows[at + 1].id }
    }

    /// ←: an open folder closed; anything else's parent folder picked.
    package func collapseTreeSelection() {
        guard let row = selectedTreeRow else { return }
        if row.item.isFolder, row.isExpanded, search.isEmpty { return toggleFolder(row.id) }
        let rows = treeRows
        guard let at = rows.firstIndex(of: row) else { return }
        if let parent = rows[..<at].last(where: { $0.depth < row.depth }) { treeSelection = parent.id }
    }
}
