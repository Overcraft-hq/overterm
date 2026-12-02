import Combine
import Foundation

// MARK: What the page worked out, kept for agents (K8S-G10)

extension KubernetesPageModel {
    /// The Overview's checks, the Helm section's list and each detail's
    /// tree kept in `KubernetesModel.pageFacts` as they are read — what
    /// `k8s_health`, `k8s_tree` and `k8s_helm` answer from first. Set up
    /// once, at init.
    func watchAgentFacts() -> [AnyCancellable] {
        [
            // After the change: the emitted value is the state, the report is read back.
            health.$state.dropFirst().sink { [weak self] _ in DispatchQueue.main.async { self?.keepHealthFacts() } },
            helm.$listState.dropFirst().map { _ in () }.merge(with: helm.$charts.dropFirst().map { _ in () })
                .sink { [weak self] in DispatchQueue.main.async { self?.keepHelmFacts() } },
        ]
    }

    /// The Overview's report, while it holds one: kept; gone with it.
    package func keepHealthFacts() {
        guard health.state == .loaded, let name = health.context, let scope = health.scope, let context = model.contexts.context(named: name) else {
            return model.pageFacts.keepHealth(nil, by: self)
        }
        model.pageFacts.keepHealth(KubePageFacts.Health(context: context, scope: scope, value: health.report, at: Date()), by: self)
    }

    /// Helm's list, while it is live: kept with the charts opened revisions said.
    package func keepHelmFacts() {
        guard helm.listState == .live, let name = helm.context, let scope = helm.scope, let context = model.contexts.context(named: name) else {
            return model.pageFacts.keepHelm(nil, by: self)
        }
        let facts = KubePageFacts.Helm(releases: helm.releases, secretsRefused: helm.secretsRefused, unlisted: helm.unlisted, charts: helm.charts)
        model.pageFacts.keepHelm(KubePageFacts.Kept(context: context, scope: scope, value: facts, at: Date()), by: self)
    }

    /// A detail's tree, as it is built: kept for its object.
    func keepTreeFacts(of session: KubeDetailSession) {
        let ref = session.ref
        session.tree?.loaded = { [weak self] tree, findings in
            guard let self, let context = self.model.contexts.context(named: ref.context) else { return }
            let value = KubePageFacts.Tree(ref: ref, tree: tree, findings: findings)
            self.model.pageFacts.keepTree(KubePageFacts.Kept(context: context, scope: .all, value: value, at: Date()), by: self)
        }
    }
}
