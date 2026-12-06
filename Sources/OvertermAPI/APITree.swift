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

    /// A request opened from elsewhere (⌘K): picked in the tree, its folders
    /// opened — so the tree's ⌘↩ sends this one, not the row picked before.
    /// Nothing changes for a file the picked collection hasn't read.
    package func revealInTree(_ url: URL) {
        guard let collection else { return }
        let path = url.standardizedFileURL.path
        func find(_ items: [APIItem], _ folders: [String]) -> [String]? {
            for item in items {
                if item.url.standardizedFileURL.path == path { return folders + [item.id] }
                if let children = item.children, let found = find(children, folders + [item.id]) { return found }
            }
            return nil
        }
        guard let chain = find(collection.tree.children ?? [], []), let picked = chain.last else { return }
        treeExpanded.formUnion(chain.dropLast())
        treeSelection = picked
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

// MARK: Order and place (API-U11)

/// A folder a request or folder can be moved into: where, and its name as
/// the tree says it ("Users / Admin"; the collection's own name at the top).
package struct APIMoveDestination: Equatable {
    package let url: URL
    package let label: String
}

extension APIWorkspace {
    /// The item of the picked collection's tree at `path` (standardized),
    /// the collection's own folder too. By path: a folder's URL may end in
    /// a slash where a request's parent doesn't.
    package func treeItem(atPath path: String) -> APIItem? {
        guard let collection else { return nil }
        func find(_ item: APIItem) -> APIItem? {
            if item.url.standardizedFileURL.path == path { return item }
            for child in item.children ?? [] {
                if let found = find(child) { return found }
            }
            return nil
        }
        return find(collection.tree)
    }

    /// The requests beside `item` in its folder, in the tree's order (by
    /// seq, then name) — `item` among them. Folders aren't reordered.
    package func siblingRequests(of item: APIItem) -> [APIItem] {
        guard !item.isFolder, let parent = treeItem(atPath: item.url.deletingLastPathComponent().standardizedFileURL.path) else { return [] }
        return (parent.children ?? []).filter { !$0.isFolder }
    }

    /// Puts a request at `index` among the requests beside it, writing the
    /// meta `seq` of only those whose number changes: the numbers they
    /// have are dealt out again in the new order — a swap writes two files
    /// — unless they repeat or are missing, when they are 1, 2, 3… Each
    /// file is rewritten through `BruFile`, every other byte kept. The
    /// files written; none when it is already there.
    @discardableResult
    package func reorder(_ item: APIItem, to index: Int) throws -> [URL] {
        // Each sibling's seq as its file holds it now, not the tree's copy:
        // the tree is read again in the background after a write, and a
        // second move before that dealt numbers from the first one's stale
        // copy (A1 B2 C3, A down then C up, left A2 B3 C2).
        var files: [URL: BruFile] = [:]
        var fresh: [APIItem] = []
        for var sibling in siblingRequests(of: item) {
            // Gone since the tree was read: no longer beside it.
            guard let text = try? String(contentsOf: sibling.url, encoding: .utf8) else { continue }
            let file = BruFile(parsing: text)
            sibling.seq = file.seq
            files[sibling.url] = file
            fresh.append(sibling)
        }
        var siblings = BrunoCollection.sorted(fresh)
        guard let from = siblings.firstIndex(where: { $0.id == item.id }) else { return [] }
        let to = min(max(index, 0), siblings.count - 1)
        guard from != to else { return [] }
        let numbers = siblings.compactMap(\.seq)
        let increasing = numbers.count == siblings.count && zip(numbers, numbers.dropFirst()).allSatisfy { $0 < $1 }
        siblings.insert(siblings.remove(at: from), at: to)
        let dealt = increasing ? numbers : Array(1...siblings.count)
        var written: [URL] = []
        // Read again even when a write failed part way: the tree shows
        // what the files say, and the next move deals from them.
        defer { if !written.isEmpty { reload() } }
        for (sibling, seq) in zip(siblings, dealt) where sibling.seq != seq {
            guard var file = files[sibling.url] else { continue }
            file.seq = seq
            try file.text.write(to: sibling.url, atomically: true, encoding: .utf8)
            written.append(sibling.url)
        }
        return written
    }

    /// Moves a request (its file) or a folder into `folder` of the same
    /// collection — the move rename makes, to another folder: a request
    /// goes last there, its meta `seq` the only line rewritten. Where it
    /// already is, nothing; into itself, refused. Its new URL.
    package func move(_ item: APIItem, into folder: URL) throws -> URL {
        let source = item.url.standardizedFileURL.path
        let destination = folder.standardizedFileURL.path
        guard destination != source, !destination.hasPrefix(source + "/") else { throw FileError.intoItself(item.name) }
        guard item.url.deletingLastPathComponent().standardizedFileURL.path != destination else { return item.url }
        let target = folder.appendingPathComponent(item.url.lastPathComponent, isDirectory: item.isFolder)
        guard !FileManager.default.fileExists(atPath: target.path) else { throw FileError.exists(target.lastPathComponent) }
        let last = (treeItem(atPath: destination)?.children ?? []).filter { !$0.isFolder }.compactMap(\.seq).max() ?? 0
        try FileManager.default.moveItem(at: item.url, to: target)
        defer { reload() }
        guard !item.isFolder else { return target }
        do {
            var file = BruFile(parsing: try String(contentsOf: target, encoding: .utf8))
            if file.seq != last + 1 {
                file.seq = last + 1
                try file.text.write(to: target, atomically: true, encoding: .utf8)
            }
        } catch {
            // The seq not written: the move undone, so the tabs, results
            // and request views — moved only on success — still name the
            // file where it is. If even that fails, the move stands, and
            // returning its place lets everything open follow it there.
            guard (try? FileManager.default.moveItem(at: target, to: item.url)) != nil else { return target }
            throw error
        }
        return target
    }

    /// Where `item` can be moved: the collection's folder and each folder
    /// in it, by the tree's names — not where it is, nor (a folder) into
    /// itself or a folder of its own.
    package func moveDestinations(for item: APIItem) -> [APIMoveDestination] {
        guard let collection else { return [] }
        let source = item.url.standardizedFileURL.path
        let parent = item.url.deletingLastPathComponent().standardizedFileURL.path
        var found: [APIMoveDestination] = []
        func walk(_ folder: APIItem, _ names: [String]) {
            let path = folder.url.standardizedFileURL.path
            if item.isFolder, path == source || path.hasPrefix(source + "/") { return }
            if path != parent { found.append(APIMoveDestination(url: folder.url, label: names.joined(separator: " / "))) }
            for child in folder.children ?? [] where child.isFolder { walk(child, names + [child.name]) }
        }
        walk(collection.tree, [collection.name])
        return found
    }
}

/// A tree row dragged: its path, in a string of its own — read back from
/// the drop itself, never from what an earlier drag left in a view.
package enum APITreeDrag {
    package static let prefix = "overterm-api-item:"

    package static func payload(_ item: APIItem) -> String { prefix + item.url.standardizedFileURL.path }

    /// The dragged item's path, or nil for any other text dropped.
    package static func path(from text: String) -> String? {
        text.hasPrefix(prefix) ? String(text.dropFirst(prefix.count)) : nil
    }

    /// The drop's text, handed back on the main thread. Built nonisolated:
    /// the provider answers on a queue of its own, and a closure written in
    /// a view is main-actor-isolated — Swift 6 traps when the system calls
    /// it there (CLAUDE.md).
    package nonisolated static func read(_ providers: [NSItemProvider], then: @escaping @MainActor @Sendable (String) -> Void) {
        guard let provider = providers.first(where: { $0.canLoadObject(ofClass: NSString.self) }) else { return }
        _ = provider.loadObject(ofClass: NSString.self) { object, _ in
            guard let text = (object as? NSString).map({ String($0) }) else { return }
            DispatchQueue.main.async {
                MainActor.assumeIsolated { then(text) }
            }
        }
    }
}
