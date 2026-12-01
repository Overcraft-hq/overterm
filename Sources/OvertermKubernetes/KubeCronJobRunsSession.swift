import Foundation

/// A CronJob's Runs tab (K8S-N12): read once it shows, off the object the
/// detail read — one bounded list of the Jobs in its namespace (no
/// selector names a CronJob's Jobs: they are its by owner uid), decoded
/// and made into runs off the main thread (`KubeBlocking`). No watch:
/// Refresh reads again; what it read goes with the detail. GETs only.
@MainActor
package final class KubeCronJobRunsSession: ObservableObject {
    package enum State: Equatable {
        case idle
        case loading
        case loaded
        case failed(String)
    }

    package let ref: KubeObjectRef
    @Published package private(set) var state: State = .idle
    /// Its Jobs as runs, newest first.
    @Published package private(set) var runs: [KubeCronJobRun] = []
    /// What the list couldn't say: cut short, unreadable.
    @Published package private(set) var notes: [String] = []
    /// K503, when its newest finished runs failed.
    @Published package private(set) var finding: KubeHealth.Finding?
    /// When it runs next, as of the read.
    @Published package private(set) var next: KubeCronJobRuns.Next?
    /// What it keeps of its history (its limits, defaulted).
    @Published package private(set) var kept: (succeeded: Int, failed: Int) = (3, 1)

    private let client: KubeClient?
    private let discovery: KubeDiscovery?
    private var task: Task<Void, Never>?
    /// The object it was last read off, for `next` as time goes by.
    private var object: KubeObject?

    package init(ref: KubeObjectRef, client: KubeClient?, discovery: KubeDiscovery?) {
        self.ref = ref
        self.client = client
        self.discovery = discovery
    }

    /// The object couldn't be read: neither can its runs.
    package func fail(_ reason: String) {
        guard state != .loaded else { return }
        state = .failed(reason)
    }

    /// When it runs next after `now`, from the object read.
    package func nextRun(after now: Date) -> KubeCronJobRuns.Next? {
        object.map { KubeCronJobRuns.next(of: $0.json, after: now) } ?? next
    }

    /// Read once (`again`: Refresh), off the CronJob's object.
    package func load(_ object: KubeObject, again: Bool = false) {
        guard state != .loading, again || state == .idle else { return }
        guard let client else { return state = .failed("Kubernetes is off, or the context is gone.") }
        self.object = object
        let json = object.json
        next = KubeCronJobRuns.next(of: json, after: Date())
        kept = KubeCronJobRuns.kept(json)
        guard let namespace = ref.namespace else { return state = .failed("A CronJob without a namespace.") }
        let read = KubeTree.Read(what: .jobs, namespace: namespace)
        guard let kind = KubeTreeSession.kind(read, in: discovery), kind.canList else {
            return state = .failed("\(ref.context) serves no Jobs to list.")
        }
        state = .loading
        let path = KubeTreeSession.path(read, kind: kind)
        let data = object.data
        task?.cancel()
        task = Task { [weak self] in
            var body: Data?
            var failure: String?
            do {
                body = try await client.get(path).body
            } catch is CancellationError {
                return
            } catch {
                failure = KubernetesModel.said(error)
            }
            guard !Task.isCancelled else { return }
            if let failure {
                self?.state = .failed(failure)
                return
            }
            let answer = body ?? Data()
            let made = await KubeBlocking.run { () -> Made in
                var tree = KubeTreeRead(root: data)
                tree.add(read, body: answer)
                let cronJob = tree.rootObject
                let runs = KubeCronJobRuns.runs(of: cronJob, jobs: tree.items(.jobs))
                // A list cut short may have missed its newest run: no finding from it.
                let whole = tree.list(.jobs)?.complete == true
                return Made(runs: runs, notes: tree.notes, finding: whole ? KubeCronJobRuns.finding(cronJob, runs: runs) : nil)
            }
            guard let self, !Task.isCancelled else { return }
            self.runs = made.runs
            self.notes = made.notes
            self.finding = made.finding
            self.state = .loaded
        }
    }

    private struct Made: Sendable {
        var runs: [KubeCronJobRun] = []
        var notes: [String] = []
        var finding: KubeHealth.Finding?
    }

    /// Navigated away: whatever is being read is dropped, and what was read with it.
    package func cancel() {
        task?.cancel()
        task = nil
        runs = []
        notes = []
        finding = nil
        if state == .loading { state = .idle }
    }
}
