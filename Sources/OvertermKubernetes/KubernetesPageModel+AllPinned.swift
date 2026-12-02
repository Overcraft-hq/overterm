import Foundation

// MARK: All Pinned — one kind across the pinned contexts (K8S-G9)

extension KubernetesPageModel {
    /// Whether the merged list is on screen: asked for, a kind's list
    /// showing, something pinned, the page on screen.
    package var allPinnedShows: Bool {
        allPinned && showsSection && visible && windowVisible && model.enabled && !model.pinnedContexts.isEmpty
    }

    /// Whether All Pinned can be asked for here: a kind's list, a context pinned.
    package var allPinnedOffered: Bool { showsSection && model.enabled && !model.pinnedContexts.isEmpty }

    /// Shown: each pinned context's rows of the kind, read through a spare
    /// slot in the namespace the page would show it in, again every
    /// interval; hidden, nothing.
    package func updateAllPinnedReading() {
        guard allPinnedShows else {
            allPinnedRead.hide()
            return
        }
        let model = self.model
        allPinnedRead.show(
            kind: model.kind, pinned: model.pinnedContexts, contexts: model.contexts, discovery: { model.knownDiscovery(of: $0) },
            target: { context in
                guard model.enabled else { return nil }
                return (model.spareClient(for: context), model.agentDefaultScope(for: context))
            })
    }

    /// The merged list's rows as the filter and the order leave them.
    package var allPinnedRows: [KubeAllPinned.Row] {
        KubeAllPinned.sorted(KubeAllPinned.rows(allPinnedRead.sources, filter: filter), by: allPinnedSort)
    }

    package var allPinnedColumns: [KubeColumn] {
        KubeAllPinned.columns(allPinnedRead.sources, namespaced: (allPinnedRead.kind ?? model.kind).namespaced, wide: wide)
    }

    /// ↩ on a merged row: its context on the page, the kind in the row's
    /// namespace, the row's detail open — All Pinned put away. Nothing is
    /// written from the merged list itself.
    @discardableResult
    package func openAllPinnedSelected() -> Bool {
        guard let row = allPinnedRows.first(where: { allPinnedSelection.contains($0.id) }) else { return false }
        return openAllPinned(row)
    }

    @discardableResult
    package func openAllPinned(_ row: KubeAllPinned.Row) -> Bool {
        guard model.contexts.context(named: row.context) != nil else {
            commandProblem = "No context called \(row.context) any more."
            return false
        }
        let shown = allPinnedRead.kind ?? model.kind
        allPinned = false
        allPinnedSelection = []
        if model.selectedName != row.context { model.select(row.context) }
        let kind = KubeAllPinned.kind(shown, in: model.knownDiscovery(of: row.context))
        if kind.namespaced, let namespace = row.row.id.namespace, !model.scope.includes(namespace) { model.setScope(.namespace(namespace)) }
        showKind(kind)
        let ref = KubeObjectRef(context: row.context, kind: kind, namespace: kind.namespaced ? row.row.id.namespace : nil, name: row.row.id.name)
        if ref.isPod { detailTab = .overview }
        open(ref, from: .list)
        return true
    }

    /// A merged row's menu: only Show in its context — never a write.
    package func allPinnedVerbs(for ids: Set<String>) -> [ResourceVerb] {
        guard ids.count == 1, let row = allPinnedRows.first(where: { ids.contains($0.id) }) else { return [] }
        return [
            ResourceVerb(title: "Show in \(row.context)", symbol: "arrow.right.circle", key: KubernetesKey.open.key) { [weak self] in
                self?.openAllPinned(row)
            }
        ]
    }

    /// A key while All Pinned shows: ↩ opens the row in its context; the
    /// page's own keys (sections, `:`, `c`, `n`, `?`, `/`, `w`) act; Esc
    /// puts the merged list away; the list's verbs are refused — nothing
    /// acts on several clusters at once. Nil: the page's to decide.
    package func allPinnedPress(_ characters: String) -> Bool? {
        if characters == "\u{1B}" {
            allPinned = false
            return true
        }
        guard case .key(let key) = KubernetesKey.press(characters, sheetShowing: cheatSheet) else { return nil }
        if key == .open { return openAllPinnedSelected() }
        return [.command, .namespace, .context, .allNamespaces, .wide].contains(key) ? nil : false
    }
}
