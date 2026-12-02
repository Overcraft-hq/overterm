import Combine
import Foundation

/// The Overview's health checks (`1`; docs/design/kubernetes/analysis.md,
/// 3.9), a window's as its page is: read once the section shows on a page
/// on screen, in the context and namespace shown (every namespace too, each
/// list bounded) — the lists `KubeHealth.reads` names that the context
/// serves and lets be listed, one GET each of whole objects (decision 33:
/// the one read 3.9 adds), never a Secret or a ConfigMap, no watch; each
/// answer decoded, what may carry a secret dropped (`KubeHealth.kept`),
/// and the checks run, off the main thread.
/// Refresh reads again. Hidden — another section, the page or its window
/// off screen — what was read goes. Reads only.
@MainActor
package final class KubeHealthSession: ObservableObject {
    package enum State: Equatable {
        case idle, loading, loaded
    }

    @Published package private(set) var state: State = .idle
    /// What is shown: the checks' report, the findings a person ignored
    /// on this context left out (`KubeHealthIgnores`) — the counts follow.
    @Published package private(set) var report = KubeHealth.Report()
    /// The findings ignored, said "N ignored" (K8S-G11).
    @Published package private(set) var ignored: [KubeHealth.Finding] = []
    /// The report as read, before any ignore.
    package private(set) var whole = KubeHealth.Report()
    /// The ignores applied, the app's.
    package let ignores: KubeHealthIgnoreStore
    private var ignoring: AnyCancellable?
    package private(set) var context: String?
    package private(set) var scope: KubeScope?

    private var task: Task<Void, Never>?
    private var generation = 0
    /// How many of its lists are asked at once (the scale scenario's 1 is
    /// the one-after-the-other it was).
    package static var readWidth = 4
    /// What it read for, to read again only when that changes.
    private struct Key: Equatable {
        var context: String
        var scope: KubeScope
        var kinds: [String]

        package init(context: String, scope: KubeScope, kinds: [String]) {
            self.context = context
            self.scope = scope
            self.kinds = kinds
        }
    }
    private var shown: Key?

    package init(ignores: KubeHealthIgnoreStore = .shared) {
        self.ignores = ignores
        // Emitted before the store changes: the emitted rules are used.
        ignoring = ignores.$rules.dropFirst().sink { [weak self] rules in self?.apply(rules) }
    }

    /// `whole` as shown under `rules`.
    private func apply(_ rules: [KubeHealthIgnore]) {
        let (shown, ignored) = KubeHealthIgnores.apply(whole, rules: rules, context: context)
        if report != shown { report = shown }
        if self.ignored != ignored { self.ignored = ignored }
    }

    /// Shown on `context` in `scope`: read once there — again only when
    /// the context, the namespace or what it serves changed (or `again`).
    package func show(context: String, scope: KubeScope, discovery: KubeDiscovery?, client: KubeClient?, again: Bool = false) {
        let kinds = Self.kinds(discovery)
        let key = Key(context: context, scope: scope, kinds: kinds.map(\.1.fullName))
        if key == shown, !again { return }
        hide()
        guard let client else { return }
        shown = key
        self.context = context
        self.scope = scope
        state = .loading
        let generation = self.generation
        let width = Self.readWidth
        task = Task { [weak self] in
            guard let report = await Self.read(kinds, scope: scope, client: client, width: width) else { return }
            guard let self, self.generation == generation, !Task.isCancelled else { return }
            self.whole = report
            self.apply(self.ignores.rules)
            self.state = .loaded
        }
    }

    /// The checks' lists of `scope` read and checked: the lists at once
    /// (bounded), then decoded in their order — a namespace's pods are
    /// megabytes of JSON, decoded off the main thread. Several namespaces:
    /// a list each (past the cap, across the cluster, kept to them). Nil
    /// when cancelled. The page's read, and an agent's (`k8s_health`).
    package nonisolated static func read(
        _ kinds: [(KubeHealth.Read, KubeResourceKind)], scope: KubeScope, client: KubeClient, width: Int = readWidthDefault
    ) async -> KubeHealth.Report? {
        let requests = kinds.flatMap { read, kind in scope.reads(for: kind).map { (read, kind, $0) } }
        let answers = await client.getAll(
            requests.map { read, kind, namespace in (Self.path(read, kind: kind, namespace: namespace), "application/json") }, width: width)
        guard !Task.isCancelled else { return nil }
        if answers.contains(where: { if case .failure(let error) = $0 { error is CancellationError } else { false } }) { return nil }
        let report = await KubeBlocking.run {
            var lists = KubeHealth.Lists()
            for ((read, kind, namespace), answer) in zip(requests, answers) {
                let place = namespace.map { "namespace \($0)" } ?? (kind.namespaced ? scope.said : "every namespace")
                switch answer {
                case .success(let body): lists.add(read, kind: kind.kind, apiVersion: kind.groupVersion, body: body, place: place, scope: scope)
                case .failure(let error): lists.failed(read, KubernetesModel.said(error), place: place)
                }
            }
            return KubeHealth.report(lists)
        }
        return Task.isCancelled ? nil : report
    }

    package nonisolated static let readWidthDefault = 4

    /// Refresh: the same place read again.
    package func refresh(discovery: KubeDiscovery?, client: KubeClient?) {
        guard let context, let scope else { return }
        show(context: context, scope: scope, discovery: discovery, client: client, again: true)
    }

    /// Off screen: nothing read, nothing kept.
    package func hide() {
        generation += 1
        task?.cancel()
        task = nil
        shown = nil
        context = nil
        scope = nil
        if state != .idle { state = .idle }
        whole = KubeHealth.Report()
        if report != KubeHealth.Report() { report = KubeHealth.Report() }
        if !ignored.isEmpty { ignored = [] }
    }

    /// What it reads of a cluster that serves `discovery`: each of
    /// `KubeHealth.reads` it serves and lets be listed, at its version;
    /// before discovery, pods alone.
    package nonisolated static func kinds(_ discovery: KubeDiscovery?) -> [(KubeHealth.Read, KubeResourceKind)] {
        guard let discovery else { return [(KubeHealth.reads[0], .pods)] }
        return KubeHealth.reads.compactMap { read in
            discovery.kinds.first { $0.group == read.group && $0.resource == read.resource && $0.canList }.map { (read, $0) }
        }
    }

    /// One bounded list's GET, its objects whole (the checks read their specs).
    package nonisolated static func path(_ read: KubeHealth.Read, kind: KubeResourceKind, scope: KubeScope) -> String {
        path(read, kind: kind, namespace: scope.namespace(for: kind))
    }

    package nonisolated static func path(_ read: KubeHealth.Read, kind: KubeResourceKind, namespace: String?) -> String {
        KubePath.query(kind.path(namespace: kind.namespaced ? namespace : nil), [("limit", String(read.limit))])
    }
}
