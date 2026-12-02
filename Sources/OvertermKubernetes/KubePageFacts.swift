import Foundation

/// What the page has already worked out, kept for agents (K8S-G10): the
/// Overview's health report, a detail's dependency tree, the Helm
/// section's releases — each as its page last had it, the context as read
/// then, and when. `k8s_health`, `k8s_tree` and `k8s_helm` answer from it
/// before they read anything (`KubeMCP+PageFacts`), and only while the
/// name still reaches the same cluster as the same user
/// (`KubernetesModel.sameCluster`) and for at most `life`.
///
/// A page keeps what it shows and takes it back when it goes (`forget`);
/// what a page gone without a word left is past its life and dropped at
/// the next keep. In memory only; nothing of a Secret's — a tree names
/// Secrets, the Helm list is records' metadata.
@MainActor
package final class KubePageFacts {
    /// How long what a page kept answers an agent.
    package nonisolated static let life: TimeInterval = 300

    package struct Kept<Value: Sendable>: Sendable {
        /// The context as read then.
        package var context: KubeContext
        package var scope: KubeScope
        package var value: Value
        package var at: Date
    }

    /// The Overview's checks of a scope (`KubeHealthSession`).
    package typealias Health = Kept<KubeHealth.Report>

    /// A detail's tree, with what its lists said of the root's relations.
    package struct Tree: Sendable {
        package var ref: KubeObjectRef
        package var tree: KubeTree
        package var findings: [KubeHealth.Finding]
    }

    /// The Helm section's list: its releases, what couldn't be listed, and
    /// the charts opened revisions said (names and versions only).
    package struct Helm: Sendable {
        package var releases: [KubeHelmRelease]
        package var secretsRefused: String?
        package var unlisted: String?
        package var charts: [String: KubeHelmChart]
    }

    private var health: [ObjectIdentifier: Health] = [:]
    private var trees: [ObjectIdentifier: Kept<Tree>] = [:]
    private var helm: [ObjectIdentifier: Kept<Helm>] = [:]

    package init() {}

    // MARK: Kept by pages

    package func keepHealth(_ kept: Health?, by owner: AnyObject, now: Date = Date()) {
        prune(now)
        health[ObjectIdentifier(owner)] = kept
    }

    package func keepTree(_ kept: Kept<Tree>?, by owner: AnyObject, now: Date = Date()) {
        prune(now)
        trees[ObjectIdentifier(owner)] = kept
    }

    package func keepHelm(_ kept: Kept<Helm>?, by owner: AnyObject, now: Date = Date()) {
        prune(now)
        helm[ObjectIdentifier(owner)] = kept
    }

    /// Everything a page kept: forgotten with it.
    package func forget(by owner: AnyObject) {
        let id = ObjectIdentifier(owner)
        health[id] = nil
        trees[id] = nil
        helm[id] = nil
    }

    private func prune(_ now: Date) {
        health = health.filter { now.timeIntervalSince($0.value.at) <= Self.life }
        trees = trees.filter { now.timeIntervalSince($0.value.at) <= Self.life }
        helm = helm.filter { now.timeIntervalSince($0.value.at) <= Self.life }
    }

    // MARK: Asked by the tools

    /// The freshest report of exactly `scope` on `context`'s cluster: a
    /// report of another scope counts other objects, and says nothing of
    /// what it didn't read.
    package func health(of context: KubeContext, scope: KubeScope, now: Date = Date()) -> Health? {
        freshest(health.values, context, now) { $0.scope == scope }
    }

    /// The freshest tree of the object `ref` names on `context`'s cluster.
    package func tree(of context: KubeContext, kind: KubeResourceKind, namespace: String?, name: String, now: Date = Date()) -> Kept<Tree>? {
        freshest(trees.values, context, now) { kept in
            let ref = kept.value.ref
            return ref.kind.group == kind.group && ref.kind.resource == kind.resource && ref.namespace == namespace && ref.name == name
        }
    }

    /// The freshest Helm list on `context`'s cluster whose scope covers
    /// `scope`: every namespace, or each of those asked.
    package func helm(of context: KubeContext, scope: KubeScope, now: Date = Date()) -> Kept<Helm>? {
        freshest(helm.values, context, now) { Self.covers($0.scope, scope) }
    }

    /// Whether what was read of `held` holds every namespace of `wanted`.
    package nonisolated static func covers(_ held: KubeScope, _ wanted: KubeScope) -> Bool {
        guard let names = held.names else { return true }
        guard let asked = wanted.names else { return false }
        return Set(names).isSuperset(of: asked)
    }

    private func freshest<Value>(
        _ values: Dictionary<ObjectIdentifier, Kept<Value>>.Values, _ context: KubeContext, _ now: Date, _ matches: (Kept<Value>) -> Bool
    ) -> Kept<Value>? {
        values.filter {
            $0.context.name == context.name && KubernetesModel.sameCluster($0.context, context) && now.timeIntervalSince($0.at) <= Self.life && matches($0)
        }
        .max { $0.at < $1.at }
    }
}
