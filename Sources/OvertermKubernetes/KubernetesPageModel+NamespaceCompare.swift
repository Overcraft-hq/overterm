import Foundation

// MARK: Compare Namespace with… (K8S-N6)

/// A namespace against another — in another context, or the same one —
/// kind by kind (`KubeNamespaceCompare`): picked as Compare with… picks
/// the other side, read once both sides are known — asked first where
/// either is production —, shown in its sheet; a row of an object kind
/// opens that object's masked diff (`compare`). Reads only.
extension KubernetesPageModel {
    package static let compareNamespaceTitle = "Compare Namespace with…"

    /// On a namespace's row or detail.
    package func compareNamespaceVerb(for ref: KubeObjectRef) -> ResourceVerb? {
        guard ref.isNamespace else { return nil }
        let why: String? = model.contexts.context(named: ref.context) == nil ? "The context is gone." : nil
        return ResourceVerb(title: Self.compareNamespaceTitle, label: "Compare", symbol: "rectangle.split.2x1", unavailable: why, group: 4) {
            [weak self] in self?.openCompareNamespace(context: ref.context, namespace: ref.name)
        }
    }

    /// The other side's picker: every other context in this namespace,
    /// then this context's other namespaces; one typed.
    package func openCompareNamespace(context: String, namespace: String) {
        endCompare()
        compareRef = nil
        compareNamespaceFrom = (context, namespace)
        openPicker(.compare(context: context, namespace: namespace))
    }

    /// `namespace` in `context` against `otherNamespace` in `other`: asked
    /// first where either side is production, then read.
    package func compareNamespace(context: String, namespace: String, with other: String, otherNamespace: String) {
        namespaceCompare?.cancel()
        namespaceCompare = nil
        guard model.enabled, let here = model.contexts.context(named: context), let there = model.contexts.context(named: other) else {
            commandProblem = "Kubernetes is off, or the context is gone."
            return
        }
        guard other != context || otherNamespace != namespace else {
            commandProblem = "That is the namespace itself: pick another context or namespace."
            return
        }
        let from = KubeCompare.Side(context: here.name, namespace: namespace, production: here.isProduction)
        let to = KubeCompare.Side(context: there.name, namespace: otherNamespace, production: there.isProduction)
        let production = [from, to].filter(\.production).map(\.said)
        guard production.isEmpty else {
            actions?.confirm(
                "Read both namespaces' lists to compare them?",
                "PRODUCTION · \(production.joined(separator: ", "))\nOne page of each kind's list a side: Deployments, StatefulSets, DaemonSets, Services and HPAs reduced to a hash as they are read; ConfigMaps' keys only — their values dropped as read, never shown or kept; Secrets by name only, never read. Nothing is written.",
                "Read and Compare"
            ) { [weak self] in self?.readNamespaceComparison(from, to) }
            return
        }
        readNamespaceComparison(from, to)
    }

    private func readNamespaceComparison(_ from: KubeCompare.Side, _ to: KubeCompare.Side) {
        guard let left = model.client(for: from.context, role: from.context == model.selectedName ? .page : .background),
            let right = model.client(for: to.context, role: to.context == model.selectedName ? .page : .background)
        else {
            commandProblem = "Kubernetes is off, or the context is gone."
            return
        }
        commandProblem = nil
        let session = KubeNamespaceCompareSession(here: from, there: to)
        namespaceCompare = session
        let model = self.model
        session.start(hereClient: left, thereClient: right, discovery: { model.knownDiscovery(of: $0) })
    }

    /// A row of the sheet: an object kind's masked diff, both sides read again.
    package func openNamespaceItem(_ item: KubeNamespaceCompare.Item) {
        guard item.opensDiff, let session = namespaceCompare else { return }
        let kind = KubeAllPinned.kind(item.kind, in: model.knownDiscovery(of: session.here.context))
        let ref = KubeObjectRef(context: session.here.context, kind: kind, namespace: session.here.namespace, name: item.name)
        compare(ref, with: session.there.context, namespace: session.there.namespace)
    }

    package func closeNamespaceCompare() {
        namespaceCompare?.cancel()
        namespaceCompare = nil
        giveListTheKeyboard()
    }
}
