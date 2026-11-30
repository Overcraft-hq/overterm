import Foundation

/// A namespace's History tab (K8S-N5): its changes as one feed, read when
/// the tab shows — and again on Refresh or another window — never on a
/// timer: its ReplicaSets and ControllerRevisions (one list each), its
/// events, its pods (their containers' last ends), its Helm releases'
/// records (their metadata: no record read whole). Every list bounded as
/// History's are, what was cut said. What it holds goes with the detail.
/// GETs only.
@MainActor
package final class KubeNamespaceChangesSession: ObservableObject {
    package enum State: Equatable {
        case idle
        case loading
        case loaded
        case failed(String)
    }

    package let ref: KubeObjectRef
    @Published package private(set) var state: State = .idle
    @Published package private(set) var changes: [KubeNamespaceChange] = []
    /// What couldn't be read, or was left out — said over the feed.
    @Published package private(set) var notes: [String] = []
    /// How far back it looks: an hour, six, a day.
    @Published package private(set) var window: TimeInterval = KubeNamespaceChanges.windows[0]
    /// When it was read.
    @Published package private(set) var readAt: Date?

    private let client: KubeClient?
    package var now: () -> Date = { Date() }
    /// What was read, kept to say another window without asking again.
    private var read: Read?
    private var task: Task<Void, Never>?

    private struct Read: Sendable {
        var replicaSets: Data?
        var controllerRevisions: Data?
        var events: [KubeEvent]
        var pods: Data?
        var helm: [KubeHelmRecord]
    }

    package init(ref: KubeObjectRef, client: KubeClient?) {
        self.ref = ref
        self.client = client
    }

    /// Another window: said from what was read, nothing asked again.
    package func show(window: TimeInterval) {
        self.window = window
        guard let read, let readAt else { return }
        Task { await say(read, at: readAt) }
    }

    /// Read once (`again`: Refresh).
    package func load(again: Bool = false) {
        guard state != .loading, again || state == .idle else { return }
        guard let client else { return state = .failed("Kubernetes is off, or the context is gone.") }
        let namespace = ref.name
        state = .loading
        task = Task { [weak self] in
            var notes: [String] = []
            let ns = KubePath.segment(namespace)
            func list(_ path: String, limit: Int, what: String) async -> Data? {
                do {
                    let body = try await client.get(KubePath.query(path, [("limit", String(limit))]), maxBytes: KubeNamespaceChanges.maxBytes)
                    if await KubeBlocking.run({ KubeNamespaceChanges.more(body) }) {
                        notes.append("More than \(limit) \(what) in \(namespace): only \(limit) were read.")
                    }
                    return body
                } catch {
                    notes.append("Its \(what) couldn't be read: \(KubernetesModel.said(error))")
                    return nil
                }
            }
            let replicaSets = await list("/apis/apps/v1/namespaces/\(ns)/replicasets", limit: KubeNamespaceChanges.replicaSetLimit, what: "ReplicaSets")
            let revisions = await list(
                "/apis/apps/v1/namespaces/\(ns)/controllerrevisions", limit: KubeNamespaceChanges.revisionLimit, what: "ControllerRevisions")
            let pods = await list("/api/v1/namespaces/\(ns)/pods", limit: KubeNamespaceChanges.podLimit, what: "pods")
            let eventsBody = await list("/api/v1/namespaces/\(ns)/events", limit: KubeNamespaceChanges.eventLimit, what: "events")
            let events = eventsBody.flatMap { try? KubeEvent.list($0) } ?? []
            var helm: [KubeHelmRecord] = []
            for storage in [KubeHelmStorage.secret, .configMap] where helm.isEmpty {
                do {
                    helm = try await client.helmRecords(storage, in: .namespace(namespace))
                } catch {
                    notes.append("Helm's revisions couldn't be read from its \(storage.said) records: \(KubernetesModel.said(error))")
                }
            }
            guard !Task.isCancelled, let self else { return }
            let read = Read(replicaSets: replicaSets, controllerRevisions: revisions, events: events, pods: pods, helm: helm)
            self.read = read
            self.notes = notes
            let at = self.now()
            self.readAt = at
            await self.say(read, at: at)
        }
    }

    /// Made off the main thread from what was read.
    private func say(_ read: Read, at: Date) async {
        let since = at.addingTimeInterval(-window)
        let made = await KubeBlocking.run {
            KubeNamespaceChanges.changes(
                replicaSets: read.replicaSets.map { KubeNamespaceChanges.items($0).items } ?? [],
                controllerRevisions: read.controllerRevisions.map { KubeNamespaceChanges.items($0).items } ?? [], events: read.events,
                pods: read.pods.map { KubeNamespaceChanges.items($0).items } ?? [], helm: read.helm, since: since)
        }
        changes = made.changes
        notes.removeAll { $0.hasPrefix("Only the newest") }
        if made.cut > 0 { notes.append("Only the newest \(KubeNamespaceChanges.entryLimit) are shown: \(made.cut) more.") }
        state = .loaded
    }

    package func cancel() {
        task?.cancel()
        task = nil
        read = nil
        changes = []
        if state == .loading { state = .idle }
    }
}
