import Foundation

/// Space's card over the list (K8S-N10, `KubeQuickLook`): one row's glance,
/// read once as it opens — a pod's or a Deployment's object, then a pod's
/// last log lines; the object's events beside — GETs only, the detail's
/// own requests, so production asks nothing new. Following the selection
/// (↑ ↓ with the card open) reads the next row after a pause; whatever
/// was being read for the last is dropped. Nothing is kept once it closes.
@MainActor
package final class KubeQuickLookSession: ObservableObject {
    package let ref: KubeObjectRef
    /// The row's cells, as the list showed them when it opened.
    package let facts: [KubeQuickLook.Fact]
    @Published package private(set) var reasons: KubeQuickLook.Part<[KubeQuickLook.Line]> = .none
    @Published package private(set) var log: KubeQuickLook.Part<[KubeQuickLook.Line]> = .none
    /// Whose log it is: `web, last lines`.
    @Published package private(set) var logTitle: String?
    @Published package private(set) var events: KubeQuickLook.Part<[KubeQuickLook.Line]> = .loading

    private var tasks: [Task<Void, Never>] = []

    package init(ref: KubeObjectRef, facts: [KubeQuickLook.Fact]) {
        self.ref = ref
        self.facts = facts
        if KubeQuickLook.readsObject(ref) { reasons = .loading }
        if ref.isPod { log = .loading }
    }

    /// Whether every part has its answer.
    package var isRead: Bool {
        ![reasons, log, events].contains(.loading)
    }

    /// Read, after `delay` (the selection followed: nothing asked for a row passed over).
    package func load(client: KubeClient?, delay: Duration? = nil) {
        guard let client else {
            let said = "Kubernetes is off, or the context is gone."
            if reasons == .loading { reasons = .said(said) }
            if log == .loading { log = .said(said) }
            events = .said(said)
            return
        }
        let ref = self.ref
        tasks.append(
            Task { [weak self] in
                if let delay { try? await Task.sleep(for: delay) }
                guard !Task.isCancelled else { return }
                do {
                    let events = try await client.events(kind: ref.kind.kind, name: ref.name, namespace: ref.namespace, uid: nil)
                    guard let self, !Task.isCancelled else { return }
                    self.events = .loaded(KubeQuickLook.events(events, now: Date()))
                } catch is CancellationError {
                } catch {
                    guard let self, !Task.isCancelled else { return }
                    self.events = .said(KubernetesModel.said(error))
                }
            })
        guard KubeQuickLook.readsObject(ref) else { return }
        tasks.append(
            Task { [weak self] in
                if let delay { try? await Task.sleep(for: delay) }
                guard !Task.isCancelled else { return }
                let object: [String: Any]
                do {
                    object = try await client.object(ref.kind, namespace: ref.namespace, name: ref.name).json
                } catch is CancellationError {
                    return
                } catch {
                    guard let self, !Task.isCancelled else { return }
                    let said = KubernetesModel.said(error)
                    self.reasons = .said(said)
                    if self.log == .loading { self.log = .said(said) }
                    return
                }
                guard let self, !Task.isCancelled else { return }
                self.reasons = .loaded(KubeQuickLook.reasons(object))
                guard ref.isPod, let namespace = ref.namespace else { return }
                let (target, why) = KubeQuickLook.logTarget(object)
                guard let target else { return self.log = .said(why ?? "No log.") }
                self.logTitle = KubeQuickLook.logTitle(target)
                do {
                    let tail = try await client.logTail(
                        namespace: namespace, pod: ref.name, query: KubeQuickLook.logQuery(target), keep: KubeQuickLook.logKeepBytes)
                    guard !Task.isCancelled else { return }
                    self.log = tail.lines.isEmpty ? .said("Its log is empty.") : .loaded(KubeQuickLook.logLines(tail.lines))
                } catch is CancellationError {
                } catch {
                    guard !Task.isCancelled else { return }
                    self.log = .said(KubernetesModel.said(error))
                }
            })
    }

    /// Closed, or another row's: whatever is being read is dropped.
    package func cancel() {
        tasks.forEach { $0.cancel() }
        tasks = []
    }
}
