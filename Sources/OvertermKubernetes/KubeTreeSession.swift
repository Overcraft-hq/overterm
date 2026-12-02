import Foundation

/// A detail's dependency tree (docs/design/kubernetes/analysis.md, 3.7):
/// read once its Overview shows, off the object the detail read — the
/// lists its root needs (`KubeTree.reads`), then the ones they lead to
/// (`followUps`), each in the object's namespace, bounded, by a selector
/// where there is one; Secrets, ConfigMaps, PVCs and ServiceAccounts as
/// their Tables' names alone (a Table and nothing else asked for: never a
/// Secret's data) — each answer decoded, and the tree built, off the main
/// thread (`KubeBlocking`). No watch: Refresh reads again. What it read goes with the
/// detail. GETs only.
@MainActor
package final class KubeTreeSession: ObservableObject {
    package enum State: Equatable {
        case idle
        case loading
        case loaded
        case failed(String)
    }

    package let ref: KubeObjectRef
    package let root: KubeTree.Root
    @Published package private(set) var state: State = .idle
    @Published package private(set) var tree: KubeTree?
    /// What the lists read for the tree say of its root's relations (3.9):
    /// a Service selecting no pod, an Ingress to a missing Service or port.
    @Published package private(set) var findings: [KubeHealth.Finding] = []

    private let client: KubeClient?
    /// Where each kind is served; nil: the built-in kinds' own places.
    private let discovery: KubeDiscovery?
    private var task: Task<Void, Never>?
    /// How many of its lists are asked at once (the scale scenario's 1 is
    /// the one-after-the-other it was).
    package static var readWidth = 4

    package init(ref: KubeObjectRef, root: KubeTree.Root, client: KubeClient?, discovery: KubeDiscovery?) {
        self.ref = ref
        self.root = root
        self.client = client
        self.discovery = discovery
    }

    /// The object couldn't be read: neither can its tree.
    package func fail(_ reason: String) {
        guard state != .loaded else { return }
        state = .failed(reason)
    }

    /// Read once (`again`: Refresh), off the object's JSON.
    package func load(_ object: KubeObject, again: Bool = false) {
        guard state != .loading, again || state == .idle else { return }
        guard let client else { return state = .failed("Kubernetes is off, or the context is gone.") }
        state = .loading
        let root = self.root
        let json = object.json
        let reads = KubeTree.reads(root, object: json)
        let data = object.data
        let discovery = self.discovery
        let width = Self.readWidth
        task?.cancel()
        task = Task { [weak self] in
            guard let (tree, findings) = await Self.build(root, json: json, data: data, reads: reads, client: client, discovery: discovery, width: width)
            else { return }
            guard let self, !Task.isCancelled else { return }
            self.tree = tree
            self.findings = findings
            self.state = .loaded
            self.loaded?(tree, findings)
        }
    }

    /// Told each tree built, with its findings: the page keeps it for agents (`KubePageFacts`).
    package var loaded: ((KubeTree, [KubeHealth.Finding]) -> Void)?

    /// A root object's tree read and built: its lists, then the ones they
    /// lead to, then the tree and its relations' findings off the main
    /// thread. Nil when cancelled. The detail's, and an agent's (`k8s_tree`).
    package static func build(
        _ root: KubeTree.Root, object: KubeObject, client: KubeClient, discovery: KubeDiscovery?, width: Int = 4
    ) async -> (KubeTree, [KubeHealth.Finding])? {
        let json = object.json
        return await build(root, json: json, data: object.data, reads: KubeTree.reads(root, object: json), client: client, discovery: discovery, width: width)
    }

    private static func build(
        _ root: KubeTree.Root, json: [String: Any], data: Data, reads: [KubeTree.Read], client: KubeClient, discovery: KubeDiscovery?, width: Int
    ) async -> (KubeTree, [KubeHealth.Finding])? {
        var read = KubeTreeRead(root: data)
        guard await Self.read(reads, into: &read, client: client, discovery: discovery, width: width) else { return nil }
        let followUps = KubeTree.followUps(root, object: json, read: read)
        guard await Self.read(followUps, into: &read, client: client, discovery: discovery, width: width) else { return nil }
        let done = read
        let built = await KubeBlocking.run { (KubeTree.build(root, read: done), KubeHealth.related(root, read: done)) }
        return Task.isCancelled ? nil : built
    }

    /// Where a list is: as the context serves its kind, else — before
    /// discovery — a built-in kind's own place; nil when it isn't served.
    package nonisolated static func kind(_ read: KubeTree.Read, in discovery: KubeDiscovery?) -> KubeResourceKind? {
        if let discovery { return discovery.kinds.first { $0.group == read.group && $0.resource == read.resource } }
        guard ["", "apps", "batch", "networking.k8s.io"].contains(read.group) else { return nil }
        return KubeResourceKind(
            group: read.group, version: "v1", resource: read.resource, kind: read.kind, singular: read.kind.lowercased(), namespaced: true, verbs: ["get", "list"])
    }

    /// The GET a list is: its namespace, its selector, its limit; a
    /// Table's rows only for names (`includeObject=None`).
    package nonisolated static func path(_ read: KubeTree.Read, kind: KubeResourceKind) -> String {
        KubePath.query(
            kind.path(namespace: read.namespace),
            [("labelSelector", read.labelSelector), ("limit", String(read.limit)), ("includeObject", read.table ? "None" : nil)])
    }

    /// What a list asks to be answered as: a names-only read a Table and
    /// nothing else — with no `application/json` to fall back to, a server
    /// that can't make one answers 406 rather than every Secret's data.
    package nonisolated static func accept(_ read: KubeTree.Read) -> String {
        read.table ? KubeClient.tableOnlyAccept : "application/json"
    }

    /// Lists read into `read`, at once (bounded) — none waits for
    /// another's answer —, then added in their order; false when cancelled.
    private static func read(
        _ wanted: [KubeTree.Read], into read: inout KubeTreeRead, client: KubeClient, discovery: KubeDiscovery?, width: Int
    ) async -> Bool {
        guard !Task.isCancelled else { return false }
        // A kind the context doesn't serve (Gateway API's routes, often) is no list.
        let served = wanted.compactMap { wanted in kind(wanted, in: discovery).flatMap { $0.canList ? (wanted, $0) : nil } }
        guard !served.isEmpty else { return true }
        let answers = await client.getAll(served.map { wanted, kind in (path(wanted, kind: kind), accept(wanted)) }, width: width)
        guard !Task.isCancelled else { return false }
        for answer in answers { if case .failure(let error) = answer, error is CancellationError { return false } }
        // A busy namespace's pods are megabytes of JSON: decoded on a
        // global queue, never the main thread.
        let before = read
        read = await KubeBlocking.run {
            var next = before
            for ((wanted, _), answer) in zip(served, answers) {
                switch answer {
                case .success(let body): next.add(wanted, body: body)
                case .failure(let error): next.failed(wanted, KubernetesModel.said(error))
                }
            }
            return next
        }
        return !Task.isCancelled
    }

    /// Navigated away: whatever is being read is dropped, and what was read with it.
    package func cancel() {
        task?.cancel()
        task = nil
        tree = nil
        findings = []
        if state == .loading { state = .idle }
    }
}
