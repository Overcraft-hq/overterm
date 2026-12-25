import AppKit

/// The Notes tree by keyboard (NOTE-U3): the rows the panel draws, walked
/// as Files' and the API tree's are — ↑↓ (k j), → opens a folder or steps
/// in, ← closes it or steps out, ↩ opens. Pure over the rows.
package enum NotesKeyList {
    /// ↓/↑: the next or previous row — the first (last) when it stands on
    /// none, or on one no longer listed; the ends hold.
    package static func move(from current: String?, by step: Int, in rows: [NotesPanelView.Row]) -> String? {
        SidebarKeyList.move(from: current, by: step, in: rows.map(\.id))
    }

    /// What → does on `current`.
    package enum Expand: Equatable {
        /// A closed folder: opened (its key in `NotesModel.expanded`).
        case open(String)
        /// An open folder: its first child stood on.
        case step(String)
        case nothing
    }

    package static func expand(_ current: String?, in rows: [NotesPanelView.Row]) -> Expand {
        guard let at = rows.firstIndex(where: { $0.id == current }), rows[at].item.isFolder else { return .nothing }
        let row = rows[at]
        guard row.isExpanded else { return .open(row.item.url.standardizedFileURL.path) }
        if at + 1 < rows.count, rows[at + 1].depth > row.depth { return .step(rows[at + 1].id) }
        return .nothing
    }

    /// What ← does on `current`.
    package enum Collapse: Equatable {
        /// An open folder: closed (its key in `NotesModel.expanded`).
        case close(String)
        /// Anything else: its folder stood on.
        case step(String)
        case nothing
    }

    /// While filtering every folder is open, and stays so: ← only steps out.
    package static func collapse(_ current: String?, in rows: [NotesPanelView.Row], filtering: Bool) -> Collapse {
        guard let at = rows.firstIndex(where: { $0.id == current }) else { return .nothing }
        let row = rows[at]
        if row.item.isFolder, row.isExpanded, !filtering { return .close(row.item.url.standardizedFileURL.path) }
        if let parent = rows[..<at].last(where: { $0.depth < row.depth }) { return .step(parent.id) }
        return .nothing
    }

    /// What ↩ opens: the row stood on, else — from the filter, nothing
    /// stood on yet — the first note or file listed (a filter keeps the
    /// folders around its matches), else the first row.
    package static func target(_ current: String?, in rows: [NotesPanelView.Row]) -> NotesPanelView.Row? {
        rows.first { $0.id == current } ?? rows.first { !$0.item.isFolder } ?? rows.first
    }
}

extension NotesModel {
    /// The notes the picked tag is on, as paths; nil with no tag picked.
    package var taggedPaths: Set<String>? {
        guard let tag = tagFilter else { return nil }
        return Set(index.notes(tagged: tag).map { url(of: $0).standardizedFileURL.path })
    }

    /// The tree's rows as the panel draws them now.
    package var panelRows: [NotesPanelView.Row] {
        guard let tree else { return [] }
        return NotesPanelView.rows(tree, query: query, expanded: expanded, tagged: taggedPaths)
    }

    /// The row the keyboard stands on, while it is listed.
    package var keyItem: NoteItem? {
        guard let keyRow else { return nil }
        return panelRows.first { $0.id == keyRow }?.item
    }

    package func moveKey(by step: Int) {
        keyRingShown = true
        keyRow = NotesKeyList.move(from: keyRow, by: step, in: panelRows)
    }

    package func expandKey() {
        keyRingShown = true
        switch NotesKeyList.expand(keyRow, in: panelRows) {
        case .open(let id): expanded.insert(id)
        case .step(let id): keyRow = id
        case .nothing: break
        }
    }

    package func collapseKey() {
        keyRingShown = true
        switch NotesKeyList.collapse(keyRow, in: panelRows, filtering: !query.isEmpty) {
        case .close(let id): expanded.remove(id)
        case .step(let id): keyRow = id
        case .nothing: break
        }
    }

    /// A folder opened or closed — by a click or ↩.
    package func toggleFolder(_ item: NoteItem) {
        let key = item.url.standardizedFileURL.path
        if expanded.contains(key) { expanded.remove(key) } else { expanded.insert(key) }
    }
}
