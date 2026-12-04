import Foundation

// MARK: The detail kept current (K8S-U2)

/// The Overview follows from the YAML's own watch (`updateYAMLReading`);
/// where that watch isn't running, a move of the object's row in the list
/// shown reads the detail again, after a short wait (`refreshSoon`). Only
/// while the page is on screen, never a Secret.
extension KubernetesPageModel {
    /// The list's rows changed: the detail's object's row, when it moved.
    package func detailRowMoved(_ rows: KubeRows) {
        guard let detail, detail.ref.context == model.selectedName, detail.ref.kind.fullName == model.kind.fullName else {
            detailRowSeen = nil
            return
        }
        let id = KubeRowID(namespace: detail.ref.namespace, name: detail.ref.name)
        let row = rows[id]
        // The row before: as last seen for this detail, else the list's
        // still (the emitted value comes before the property is set).
        let before = detailRowSeen.flatMap { $0.ref == detail.ref ? $0.row : nil } ?? model.rows[id]
        detailRowSeen = (detail.ref, row)
        guard Self.rowMoved(before, row) else { return }
        guard visible, windowVisible, !detail.isFollowed else { return }
        detail.refreshSoon()
    }

    /// Whether a row moved: its cells, conditions or labels changed. A row
    /// gone or come is the list's to say, not a read. Pure.
    package static func rowMoved(_ before: KubeRow?, _ after: KubeRow?) -> Bool {
        guard let before, let after else { return false }
        return before != after
    }
}

/// How old a read is, as the Events tab says it beside its count. Pure.
package enum KubeReadAge {
    package static func said(_ read: Date?, now: Date = Date()) -> String? {
        guard let read else { return nil }
        let seconds = max(0, Int(now.timeIntervalSince(read)))
        if seconds < 10 { return "read just now" }
        if seconds < 60 { return "read \(seconds) s ago" }
        if seconds < 3600 { return "read \(seconds / 60) min ago" }
        return "read \(seconds / 3600) h ago"
    }
}
