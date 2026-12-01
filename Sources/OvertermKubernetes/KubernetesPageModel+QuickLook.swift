import Foundation

// MARK: Space's quick look (K8S-N10)

extension KubernetesPageModel {
    /// The selected row (the first, of several, in the list's order), as a card opens on it.
    private var quickLookRow: (row: KubeListRow, ref: KubeObjectRef)? {
        guard showsSection, let row = rows.first(where: { selection.contains($0.id) }), let ref = ref(for: row.id) else { return nil }
        return (row, ref)
    }

    /// Space: the card over the list for the selected row, or closed.
    @discardableResult
    package func toggleQuickLook() -> Bool {
        if quickLook != nil {
            closeQuickLook()
            return true
        }
        guard let (row, ref) = quickLookRow else { return false }
        openQuickLook(row.row, ref)
        return true
    }

    /// The card on `ref`, read now — or after a pause, as the selection is followed.
    private func openQuickLook(_ row: KubeRow, _ ref: KubeObjectRef, delay: Duration? = nil) {
        quickLook?.cancel()
        let session = KubeQuickLookSession(ref: ref, facts: KubeQuickLook.facts(row, columns: model.rows.columns))
        quickLook = session
        session.load(client: model.client(for: ref.context), delay: delay)
    }

    /// The card closed: what it was reading dropped, nothing kept.
    package func closeQuickLook() {
        guard let quickLook else { return }
        quickLook.cancel()
        self.quickLook = nil
    }

    /// The selection moved with the card open (↑ ↓): the card follows it,
    /// read after a pause; none selected, it closes.
    package func followQuickLook() {
        guard let current = quickLook else { return }
        guard let (row, ref) = quickLookRow else { return closeQuickLook() }
        guard ref != current.ref else { return }
        openQuickLook(row.row, ref, delay: KubeQuickLook.followDelay)
    }

    /// A key while the card shows: ↑ ↓ (and the page keys) go on to the
    /// list, which moves the selection and the card with it; ↩ closes it
    /// and opens the detail; any other key only closes it. Nil: no card.
    package func quickLookPress(_ characters: String) -> Bool? {
        guard quickLook != nil else { return nil }
        if Self.movesSelection(characters) { return false }
        closeQuickLook()
        if characters == "\r" { return openSelected() }
        return true
    }

    /// ↑ ↓, Page Up/Down, Home and End: the list's own keys.
    nonisolated package static func movesSelection(_ characters: String) -> Bool {
        ["\u{F700}", "\u{F701}", "\u{F72C}", "\u{F72D}", "\u{F729}", "\u{F72B}"].contains(characters)
    }
}
