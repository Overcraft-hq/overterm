import Foundation

/// An object's History tab (docs/design/kubernetes/analysis.md, 3.6). Any
/// kind with no revisions of its own (`KubeTimeline.Source.managedFields`:
/// a ConfigMap, a Service…) has its managers' last writes, read off the
/// object the detail already holds, and its own events — one GET, once the
/// tab shows (K8S-G6). A workload's (a Deployment's, an Argo Rollout's, a
/// StatefulSet's, a DaemonSet's) is read
/// once the tab shows — its template revisions (one list of its
/// ReplicaSets or ControllerRevisions by its selector, at most
/// `KubeTimeline.revisionLimit`, owned by its uid), its events, and, when
/// Helm's annotations name its release, that release's records' metadata
/// (no record read for the list) — and joined newest first. A change's
/// diff is made when asked: two templates already read, or two Helm
/// records read then (reading a release is reading a Secret: the page asks
/// first on production). What it holds goes with the detail. GETs only.
@MainActor
package final class KubeTimelineSession: ObservableObject {
    package enum State: Equatable {
        case idle
        case loading
        case loaded
        case failed(String)
    }

    package let ref: KubeObjectRef
    package let source: KubeTimeline.Source
    @Published package private(set) var state: State = .idle
    @Published package private(set) var entries: [KubeTimelineEntry] = []
    /// What couldn't be read, or was left out — said over the list.
    @Published package private(set) var notes: [String] = []
    /// The template revisions read, oldest first — held for the diffs.
    @Published package private(set) var templates: [KubeTemplateRevision] = []
    /// The Helm release the workload says it is part of, and its records.
    @Published package private(set) var release: String?
    @Published package private(set) var helmRecords: [KubeHelmRecord] = []
    /// The change whose diff is being made.
    @Published package private(set) var diffing: KubeTimelineChange?
    /// Why the last diff couldn't be made.
    @Published package var diffProblem: String?

    private let client: KubeClient?
    private var kind = ""
    private var tasks: [Task<Void, Never>] = []

    package init(ref: KubeObjectRef, source: KubeTimeline.Source, client: KubeClient?) {
        self.ref = ref
        self.source = source
        self.client = client
    }

    /// The object couldn't be read: neither can its history.
    package func fail(_ reason: String) {
        guard state != .loaded else { return }
        state = .failed(reason)
    }

    /// Read once (`again`: Refresh), off the workload's object: its uid,
    /// its selector, its Helm annotations.
    package func load(_ object: [String: Any], again: Bool = false) {
        guard state != .loading, again || state == .idle else { return }
        if let client, source == .managedFields { return loadManaged(object, client: client) }
        guard let client, let namespace = ref.namespace else { return state = .failed("Kubernetes is off, or the context is gone.") }
        state = .loading
        let metadata = object["metadata"] as? [String: Any] ?? [:]
        let uid = metadata["uid"] as? String ?? ""
        let selector = KubeSelector.text((object["spec"] as? [String: Any])?["selector"])
        let kind = (object["kind"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? ref.kind.kind
        self.kind = kind
        let helm = KubeTimeline.helmRelease(of: object)
        let source = self.source
        let ref = self.ref
        tasks.append(
            Task { [weak self] in
                var notes: [String] = []
                var revisions: [KubeTemplateRevision] = []
                let what = source == .replicaSets ? "ReplicaSets" : "ControllerRevisions"
                do {
                    let limit = KubeTimeline.revisionLimit
                    let path = KubePath.query(source.path(namespace: namespace), [("labelSelector", selector), ("limit", String(limit))])
                    let body = try await client.get(path).body
                    let read = await KubeBlocking.run { KubeTimeline.revisions(body, source: source, owner: uid) }
                    revisions = read.revisions
                    if read.more { notes.append("More than \(limit) \(what) match its selector: only \(limit) were read.") }
                } catch is CancellationError {
                    return
                } catch {
                    notes.append("Its \(what) couldn't be read: \(KubernetesModel.said(error))")
                }
                var events: [KubeEvent] = []
                do {
                    events = try await client.events(kind: kind, name: ref.name, namespace: namespace, uid: uid.isEmpty ? nil : uid)
                } catch is CancellationError {
                    return
                } catch {
                    notes.append("Its events couldn't be read: \(KubernetesModel.said(error))")
                }
                // What broke is said on what it owns: a Deployment's
                // ReplicaSets (FailedCreate: quota, admission), its pods
                // (BackOff, FailedScheduling…). The namespace's warnings
                // about each Kind, bounded, kept for its own.
                let owned = Set(revisions.map(\.name))
                for about in source == .replicaSets ? ["ReplicaSet", "Pod"] : ["Pod"] {
                    do {
                        let limit = KubeTimeline.warningLimit
                        let read = try await client.warningEvents(about: about, namespace: namespace, limit: limit)
                        events += read.events.filter { KubeTimeline.owns($0, kind: kind, name: ref.name, replicaSets: owned) }
                        if read.more { notes.append("More than \(limit) warnings about \(about)s in \(namespace): only \(limit) were read.") }
                    } catch is CancellationError {
                        return
                    } catch {
                        notes.append("Warnings about its \(about)s couldn't be read: \(KubernetesModel.said(error))")
                    }
                }
                var records: [KubeHelmRecord] = []
                if let helm {
                    let place = helm.namespace ?? namespace
                    for storage in [KubeHelmStorage.secret, .configMap] where records.isEmpty {
                        do {
                            records = try await client.helmRecords(storage, in: .namespace(place), release: helm.name).filter { $0.release == helm.name }
                        } catch is CancellationError {
                            return
                        } catch {
                            notes.append("Helm's revisions of \(helm.name) couldn't be read from its \(storage.said) records: \(KubernetesModel.said(error))")
                        }
                    }
                }
                guard let self, !Task.isCancelled else { return }
                self.loaded(revisions: revisions, events: events, records: records, release: helm?.name, notes: notes)
            })
    }

    /// Any other kind's: its managers' writes, from the object read, and
    /// its own events — by its uid.
    private func loadManaged(_ object: [String: Any], client: KubeClient) {
        state = .loading
        let metadata = object["metadata"] as? [String: Any] ?? [:]
        let uid = metadata["uid"] as? String ?? ""
        let kind = (object["kind"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? ref.kind.kind
        self.kind = kind
        let managed = KubeTimeline.managedChanges(object)
        var notes: [String] = []
        if !managed.contains(where: { $0.kind == .update }) {
            notes.append("It carries no managedFields: only its creation and its events are known.")
        }
        let ref = self.ref
        tasks.append(
            Task { [weak self] in
                var events: [KubeEvent] = []
                do {
                    events = try await client.events(kind: kind, name: ref.name, namespace: ref.namespace, uid: uid.isEmpty ? nil : uid)
                } catch is CancellationError {
                    return
                } catch {
                    notes.append("Its events couldn't be read: \(KubernetesModel.said(error))")
                }
                guard let self, !Task.isCancelled else { return }
                self.loaded(revisions: [], events: events, records: [], release: nil, notes: notes, managed: managed)
            })
    }

    private func loaded(
        revisions: [KubeTemplateRevision], events: [KubeEvent], records: [KubeHelmRecord], release: String?, notes: [String],
        managed: [KubeTimelineEntry] = []
    ) {
        var notes = notes
        templates = revisions
        helmRecords = records.sorted { $0.revision < $1.revision }
        self.release = release
        let (entries, cut) = KubeTimeline.entries(revisions: revisions, helm: records, events: events, kind: kind, managed: managed)
        if cut > 0 { notes.append("\(cut) older change\(cut == 1 ? "" : "s") left out: the newest \(entries.count) are shown.") }
        self.entries = entries
        self.notes = notes
        state = .loaded
    }

    /// The revisions two pickers can compare: the templates', the release's.
    package var templateRevisions: [Int] { templates.map(\.revision) }
    package var helmRevisions: [Int] { helmRecords.map(\.revision) }

    /// A change's diff made, then handed to `show` — unless the detail
    /// went meanwhile: the task is the session's, so `cancel` ends it,
    /// and with it whatever it was reading.
    package func startDiff(_ change: KubeTimelineChange, production: Bool, show: @escaping @MainActor (KubeChangeDiff) -> Void) {
        tasks.append(
            Task { [weak self] in
                guard let diff = await self?.diff(change, production: production), !Task.isCancelled else { return }
                show(diff)
            })
    }

    /// A change's diff, masked; nil, with why, when it can't be made.
    package func diff(_ change: KubeTimelineChange, production: Bool) async -> KubeChangeDiff? {
        diffProblem = nil
        diffing = change
        defer { diffing = nil }
        let namespace = ref.namespace ?? ""
        let workload = "\(kind.lowercased())/\(ref.name)"
        switch change {
        case .template(let from, let to):
            guard let new = templates.first(where: { $0.revision == to }) else {
                diffProblem = "Revision \(to) isn't kept any more."
                return nil
            }
            let old = from.flatMap { number in templates.first { $0.revision == number } }
            if from != nil && old == nil {
                diffProblem = "Revision \(from ?? 0) isn't kept any more."
                return nil
            }
            let kind = self.kind
            let name = ref.name
            let item = await KubeBlocking.run { KubeTimeline.templateDiff(kind: kind, name: name, namespace: namespace, from: old, to: new) }
            let label =
                old.map {
                    "The pod template of revision \(new.revision) (\(new.name)) against revision \($0.revision) (\($0.name)) — stripped; env values that look secret masked, *** (before) and *** (after) where one changed."
                } ?? "Revision \(new.revision)'s pod template (\(new.name)): the oldest kept, so against nothing."
            return KubeChangeDiff(
                id: "\(ref.context)/\(namespace)/\(workload)/template/\(from ?? 0)-\(to)",
                title: "\(workload): revision \(from.map(String.init) ?? "–") → \(to)", context: ref.context, production: production, label: label,
                diff: KubeHelmDiff(items: [item], withheld: 0, secrets: 0))
        case .helm(let from, let to):
            guard let client, let release, let newRecord = helmRecords.first(where: { $0.revision == to }) else {
                diffProblem = "Helm revision \(to) isn't kept any more."
                return nil
            }
            let oldRecord = from.flatMap { number in helmRecords.first { $0.revision == number } }
            do {
                let new = try await client.helmInputs(newRecord)
                var old: KubeHelm.UpgradeInputs?
                try Task.checkCancellation()
                if let oldRecord { old = try await client.helmInputs(oldRecord) }
                guard !Task.isCancelled else { return nil }
                let place = newRecord.namespace
                let previous = old
                let context = ref.context
                return await KubeBlocking.run {
                    KubeTimeline.helmChange(context: context, production: production, release: release, namespace: place, from: previous, to: new)
                }
            } catch is CancellationError {
                return nil
            } catch {
                diffProblem = "Couldn't read Helm's revisions: \(KubernetesModel.said(error))"
                return nil
            }
        }
    }

    /// Navigated away: whatever is being read is dropped, and what was read with it.
    package func cancel() {
        for task in tasks { task.cancel() }
        tasks = []
        templates = []
        helmRecords = []
        entries = []
    }
}
