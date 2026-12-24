import Foundation

// MARK: Which version runs where (K8S-N11)

extension KubernetesPageModel {
    /// Whether a detail shows the map: a workload, and a pinned context
    /// other than its own.
    package func versionMapOffered(_ ref: KubeObjectRef) -> Bool {
        KubeVersionMap.offered(ref) && model.enabled && model.pinnedContexts.contains { $0 != ref.context }
    }

    /// The detail's Overview on screen: its map, the detail's own object
    /// its own cell, each pinned context's read through a spare slot but
    /// production's, which waits for a press.
    package func showVersionMap(_ detail: KubeDetailSession) {
        let ref = detail.ref
        // A detail closed, or given way to another, its view not gone yet:
        // it asked here once more, and the map of an object no longer open
        // was read and kept.
        guard self.detail === detail else { return }
        guard visible, windowVisible, versionMapOffered(ref) else {
            versionMap.hide(ref)
            return
        }
        let model = self.model
        versionMap.show(
            ref: ref, here: detail.object?.json, pinned: model.pinnedContexts, contexts: model.contexts, discovery: { model.knownDiscovery(of: $0) },
            target: { context in model.enabled ? model.spareClient(for: context) : nil })
    }

    /// A cell pressed: production's held one read; any other shows the
    /// object in that context, its detail open.
    package func pressVersionCell(_ cell: KubeVersionMap.Cell) {
        if cell.state == .held { return versionMap.read(cell.context) }
        guard !cell.isHere, let ref = versionMap.ref else { return }
        openVersionCell(ref, in: cell.context)
    }

    /// `ref`'s kind and name in `context`: that context on the page, the
    /// kind in its namespace, the object's detail open.
    package func openVersionCell(_ ref: KubeObjectRef, in context: String) {
        guard model.contexts.context(named: context) != nil else {
            commandProblem = "No context called \(context) any more."
            return
        }
        if model.selectedName != context { model.select(context) }
        let kind = KubeAllPinned.kind(ref.kind, in: model.knownDiscovery(of: context))
        if let namespace = ref.namespace, !model.scope.includes(namespace) { model.setScope(.namespace(namespace)) }
        showKind(kind)
        detailTab = .overview
        open(KubeObjectRef(context: context, kind: kind, namespace: ref.namespace, name: ref.name), from: .list)
    }
}
