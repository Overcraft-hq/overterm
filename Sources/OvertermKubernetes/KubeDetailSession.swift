import Combine
import Foundation

/// One object's detail, while the page shows it: one GET of the object
/// when it opens (never a Secret's, rule 9 — its `secret` session reads
/// it on Show), its Overview and YAML read from that answer, its events
/// asked for once the Events tab shows, the pods its selector picks once
/// the Overview shows. While the Overview or the YAML shows, the object
/// is followed by its resource buffer's one watch, each object it reads
/// made into the Overview here too (K8S-U2) — never a Secret; where it
/// isn't followed, `refreshSoon` reads it again after a list row moves
/// or a write. The Events tab is asked again while it shows
/// (`showEvents`). Navigating away drops the session and all it read.
@MainActor
package final class KubeDetailSession: ObservableObject, Identifiable {
    package enum State: Equatable {
        case loading
        case loaded
        case failed(String)
        /// A Secret not shown: not read here — one GET would be every value
        /// at once. Show (`secret`) reads it, and its object without the
        /// values makes it `loaded`, until that is dropped.
        case withheld
    }

    /// What was asked for, and how it went.
    package enum Part<Value: Equatable>: Equatable {
        case idle
        case loading
        case loaded(Value)
        case failed(String)

        package var value: Value? {
            if case .loaded(let value) = self { return value }
            return nil
        }
    }

    package let ref: KubeObjectRef
    package nonisolated var id: String { ref.description }
    @Published package private(set) var state: State
    @Published package private(set) var object: KubeObject?
    @Published package private(set) var overview: KubeOverview?
    /// What the object says of itself to the health checks (3.9).
    @Published package private(set) var health: [KubeHealth.Finding] = []
    /// An Argo CD Application or ApplicationSet, a Flux Kustomization or
    /// HelmRelease: what its Overview's GitOps header says, read from the
    /// same answer through the summaries' allow-list (gitops.md 2.9).
    @Published package private(set) var gitOps: KubeGitOpsDetail?
    /// The YAML shows `managedFields` and the last-applied annotation.
    @Published package var showsHidden = false {
        didSet { if showsHidden != oldValue { yaml = makeYAML() } }
    }
    @Published package private(set) var yaml = ""
    @Published package private(set) var events: Part<[KubeEvent]> = .idle
    /// The pods the object's selector picks, as rows of the pod list.
    @Published package private(set) var pods: Part<[KubeListRow]> = .idle
    /// Its YAML in the editor (the YAML tab, `y`): the resource's one
    /// buffer, held while this detail shows it — made the first time the
    /// tab shows, fed from this detail's reads.
    @Published package private(set) var resource: KubeResourceBuffer?
    private weak var resources: KubeResourceBuffers?

    /// A Secret's Show, masked values and reveal; nil for any other kind.
    package let secret: KubeSecretSession?
    /// A pod's Logs tab; nil for any other kind.
    package let logs: KubePodLogSession?
    /// A workload's History tab (its change timeline); nil for any other kind.
    package let timeline: KubeTimelineSession?
    /// A namespace's History tab: its changes as one feed (K8S-N5); nil for any other kind.
    package let changes: KubeNamespaceChangesSession?
    /// The History tab showed before the object was read: read once it is.
    private var historyWanted = false
    /// A CronJob's Runs tab (K8S-N12); nil for any other kind.
    package let runs: KubeCronJobRunsSession?
    /// The Runs tab showed before the object was read: read once it is.
    private var runsWanted = false
    /// A pod's or a Service's Network tab (K8S-N9); nil for any other kind.
    package let network: KubeNetworkSession?
    /// The Network tab showed before the object was read: read once it is.
    private var networkWanted = false
    /// A pod's Files tab (K8S-G4); nil for any other kind.
    package let files: KubePodFilesSession?
    /// The Overview's dependency tree (3.7); nil for a kind that has none.
    package let tree: KubeTreeSession?
    /// The Overview showed before the object was read: its tree read once it is.
    private var treeWanted = false
    /// A workload's (a Job's, a Service's) Logs tab: the pods its selector
    /// picks, merged — made once the object is read and its selector known.
    @Published package private(set) var merged: KubeMergedLogSession?
    /// The Logs tab shows, from this far back: a merged log made later is
    /// shown at once.
    private var logsShown: KubeLogSince?

    /// When the object shown was last read: the detail's GET, the
    /// follow's, a refresh's.
    @Published package private(set) var readAt: Date?
    /// When the events shown were asked for.
    @Published package private(set) var eventsReadAt: Date?
    /// The Events tab shows: asked again every `eventsInterval`.
    private var eventsRepeating: Task<Void, Never>?
    private var eventsAsking = false
    /// How often the Events tab, while it shows, is asked again.
    package var eventsInterval: Duration = .seconds(30)
    /// A read again after a row moved or a write, waited for so a burst is one GET.
    private var refreshing: Task<Void, Never>?
    package var refreshDelay: Duration = .seconds(1)

    private let client: KubeClient?
    private var tasks: [Task<Void, Never>] = []
    private var asked = false
    /// The Events tab showed before the object was read: asked for once it
    /// is, by its uid.
    private var eventsWanted = false

    package init(ref: KubeObjectRef, client: KubeClient?, secret: KubeSecretSession? = nil, discovery: KubeDiscovery? = nil) {
        self.ref = ref
        self.client = client
        state = ref.isSecret ? .withheld : .loading
        self.secret =
            ref.isSecret ? (secret ?? KubeSecretSession(ref: ref, client: client, consent: KubernetesModel.shared.secretConsent, isProduction: true)) : nil
        logs = ref.isPod ? KubePodLogSession(namespace: ref.namespace ?? "", pod: ref.name, client: client) : nil
        timeline = KubeTimeline.Source.of(ref).map { KubeTimelineSession(ref: ref, source: $0, client: client) }
        changes = ref.isNamespace ? KubeNamespaceChangesSession(ref: ref, client: client) : nil
        runs = ref.isCronJob ? KubeCronJobRunsSession(ref: ref, client: client, discovery: discovery) : nil
        network = ref.hasNetwork ? KubeNetworkSession(ref: ref, client: client) : nil
        files = ref.isPod ? KubePodFilesSession(ref: ref) : nil
        tree = ref.isSecret ? nil : KubeTree.Root.of(ref.kind).map { KubeTreeSession(ref: ref, root: $0, client: client, discovery: discovery) }
        self.secret?.onRead = { [weak self] stripped in self?.secretRead(stripped) }
        self.secret?.onDrop = { [weak self] in self?.secretDropped() }
    }

    /// Show read the Secret: its object without values is what the
    /// Overview and the YAML show.
    private func secretRead(_ stripped: Data) {
        guard let object = try? KubeObject(data: stripped) else { return }
        self.object = object
        resource?.take(object.json)
        overview = KubeOverview.of(object.json)
        yaml = makeYAML()
        state = .loaded
    }

    /// The values dropped: so is the object; its events stay — they are no secret.
    private func secretDropped() {
        object = nil
        overview = nil
        yaml = ""
        showsHidden = false
        state = .withheld
        // The YAML made from Show's read goes with it — unless it has edits
        // (they are nowhere else) or the window's editor shows it too.
        if let resource, !resource.isEdited {
            resource.unwatch(by: self)
            resource.onRead(by: self, nil)
            resources?.release(resource, by: self)
            self.resource = nil
        }
    }

    /// The one GET, once.
    package func load() {
        guard state == .loading, !asked else { return }
        asked = true
        guard let client else { return state = .failed("Kubernetes is off, or the context is gone.") }
        let ref = self.ref
        tasks.append(
            Task { [weak self] in
                do {
                    let object = try await client.object(ref.kind, namespace: ref.namespace, name: ref.name)
                    // A GitOps object's header, decoded off the main thread:
                    // an Application's body runs to megabytes.
                    var gitOps: KubeGitOpsDetail?
                    if KubeGitOpsDetail.isGitOps(ref.kind) {
                        let data = object.data
                        gitOps = await KubeBlocking.run { KubeGitOpsDetail.read(data, readAt: Date()) }
                    }
                    guard let self, !Task.isCancelled else { return }
                    self.loaded(object, gitOps: gitOps)
                } catch is CancellationError {
                } catch {
                    guard let self, !Task.isCancelled else { return }
                    self.state = .failed(KubernetesModel.said(error))
                    self.logs?.podFailed(KubernetesModel.said(error))
                    self.timeline?.fail(KubernetesModel.said(error))
                    self.runs?.fail(KubernetesModel.said(error))
                    self.network?.fail(KubernetesModel.said(error))
                    self.tree?.fail(KubernetesModel.said(error))
                    self.askEventsIfWanted()
                }
            })
    }

    private func loaded(_ object: KubeObject, gitOps: KubeGitOpsDetail?) {
        // A Secret is never asked for, whatever comes: a kind discovery
        // named otherwise answering one is dropped, not kept.
        guard !KubeObjectStrip.isSecret(object.json) else {
            state = .withheld
            return
        }
        self.object = object
        readAt = Date()
        let json = object.json
        resource?.take(json)
        overview = KubeOverview.of(json)
        health = KubeHealth.object(json)
        self.gitOps = gitOps
        yaml = makeYAML()
        state = .loaded
        logs?.podRead(json)
        files?.podRead(json)
        if ref.selectsPods, merged == nil, let pods = overview?.pods, !pods.selector.isEmpty {
            let session = KubeMergedLogSession(
                context: ref.context, namespace: pods.namespace, selector: pods.selector,
                title: KubeMergedLogSession.title(kind: object.kind.isEmpty ? ref.kind.kind : object.kind, name: ref.name), client: client,
                cap: { Settings.shared.kubernetesLogStreams },
                capChanged: Settings.shared.changes.filter { $0.contains("kubernetes.logStreams") }.map { _ in () }.eraseToAnyPublisher())
            merged = session
            if let since = logsShown { session.show(since: since) }
        }
        askEventsIfWanted()
        if historyWanted {
            historyWanted = false
            timeline?.load(json)
        }
        if treeWanted {
            treeWanted = false
            tree?.load(object)
        }
        if runsWanted {
            runsWanted = false
            runs?.load(object)
        }
        if networkWanted {
            networkWanted = false
            network?.load(object)
        }
    }

    // MARK: Following (K8S-U2)

    /// Whether the object is followed now: its buffer's watch, held while
    /// the Overview or the YAML shows.
    package var isFollowed: Bool { resource?.isFollowing == true }

    /// An object read again — by the buffer's follow, or `refreshSoon` —
    /// made into the Overview, its health, its GitOps header and the YAML,
    /// as the first read was. The same version is nothing new. Never a
    /// Secret's (the buffer tells none).
    package func reread(_ data: Data) {
        guard !ref.isSecret, state == .loaded, let object = try? KubeObject(data: data) else { return }
        readAt = Date()
        if let version = object.resourceVersion, version == self.object?.resourceVersion { return }
        guard !KubeObjectStrip.isSecret(object.json) else { return }
        let ref = self.ref
        guard KubeGitOpsDetail.isGitOps(ref.kind) else { return updated(object, gitOps: nil) }
        tasks.append(
            Task { [weak self] in
                let gitOps = await KubeBlocking.run { KubeGitOpsDetail.read(data, readAt: Date()) }
                guard let self, !Task.isCancelled else { return }
                self.updated(object, gitOps: gitOps)
            })
    }

    private func updated(_ object: KubeObject, gitOps: KubeGitOpsDetail?) {
        self.object = object
        let json = object.json
        overview = KubeOverview.of(json)
        health = KubeHealth.object(json)
        if KubeGitOpsDetail.isGitOps(ref.kind) { self.gitOps = gitOps }
        yaml = makeYAML()
    }

    /// Read again shortly — a row of the list moved, a write landed —
    /// unless the follow reads it anyway; a burst is one GET. Never a
    /// Secret's, nor before the first read.
    package func refreshSoon() {
        guard !ref.isSecret, state == .loaded, !isFollowed, let client else { return }
        refreshing?.cancel()
        let ref = self.ref
        let delay = refreshDelay
        refreshing = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            guard let object = try? await client.object(ref.kind, namespace: ref.namespace, name: ref.name) else { return }
            guard let self, !Task.isCancelled else { return }
            self.refreshing = nil
            if !self.isFollowed { self.reread(object.data) }
        }
    }

    /// The Events tab shows (the page on screen): asked now if never yet,
    /// then again every `eventsInterval`, the list kept as it was meanwhile.
    package func showEvents() {
        loadEvents()
        guard eventsRepeating == nil else { return }
        let interval = eventsInterval
        eventsRepeating = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: interval)
                guard let self, !Task.isCancelled else { return }
                self.askEventsAgain()
            }
        }
    }

    /// The Events tab is gone, or the page hidden: asked no more.
    package func hideEvents() {
        eventsRepeating?.cancel()
        eventsRepeating = nil
    }

    /// The events asked again, the list shown kept until the answer.
    private func askEventsAgain() {
        guard events.value != nil else { return loadEvents(again: true) }
        guard let client, !eventsAsking, state != .loading else { return }
        eventsAsking = true
        let kind = object?.kind ?? ref.kind.kind
        let uid = object?.uid
        let ref = self.ref
        tasks.append(
            Task { [weak self] in
                let answer = try? await client.events(kind: kind, name: ref.name, namespace: ref.namespace, uid: uid)
                guard let self, !Task.isCancelled else { return }
                self.eventsAsking = false
                // A failed ask again keeps what was shown; its age says how old.
                if let answer {
                    self.events = .loaded(answer)
                    self.eventsReadAt = Date()
                }
            })
    }

    /// The Network tab shows: the namespace's policies and pods read once,
    /// off the object — asked for once it is read.
    package func showNetwork(again: Bool = false) {
        guard let network else { return }
        if let object {
            network.load(object, again: again)
        } else if state == .loading {
            networkWanted = true
        }
    }

    /// The Runs tab shows: its Jobs read once, off the object — asked for
    /// once it is read.
    package func showRuns(again: Bool = false) {
        guard let runs else { return }
        if let object {
            runs.load(object, again: again)
        } else if state == .loading {
            runsWanted = true
        }
    }

    /// The Overview shows: its dependency tree read once, off the object —
    /// asked for once it is read.
    package func showTree(again: Bool = false) {
        guard let tree else { return }
        if let object {
            tree.load(object, again: again)
        } else if state == .loading {
            treeWanted = true
        }
    }

    /// The History tab shows: the timeline read once, off the object —
    /// asked for once it is read.
    package func showHistory(again: Bool = false) {
        if let changes { return changes.load(again: again) }
        guard let timeline else { return }
        if let object {
            timeline.load(object.json, again: again)
        } else if state == .loading {
            historyWanted = true
        }
    }

    /// The Logs tab shows (the page on screen): its log read — a pod's, or
    /// the pods' it picks.
    package func showLogs(since: KubeLogSince) {
        logsShown = since
        logs?.show(since: since)
        merged?.show(since: since)
    }

    /// The Logs tab is gone, or the page hidden: nothing read.
    package func hideLogs() {
        logsShown = nil
        logs?.hide()
        merged?.hide()
    }

    private func askEventsIfWanted() {
        guard eventsWanted else { return }
        eventsWanted = false
        loadEvents()
    }

    private func makeYAML() -> String {
        guard let object else { return "" }
        return KubeYAML.text(KubeObjectStrip.shown(object.json, full: showsHidden))
    }

    /// Whether the YAML's toggle would show anything.
    package var hasHidden: Bool { object.map { KubeObjectStrip.hasHidden($0.json) } ?? false }

    /// The Events tab: its object's events, asked for once (`reload` again).
    package func loadEvents(again: Bool = false) {
        guard let client, again || events == .idle, events != .loading else { return }
        // Not read yet: asked once it is, so by its uid — never by its name
        // alone while the uid is on its way (a deleted namesake's events).
        if state == .loading {
            eventsWanted = true
            return
        }
        // The object's own kind and uid, once read; its name alone when it
        // couldn't be read, or is a Secret, withheld.
        let kind = object?.kind ?? ref.kind.kind
        let uid = object?.uid
        let ref = self.ref
        events = .loading
        tasks.append(
            Task { [weak self] in
                do {
                    let events = try await client.events(kind: kind, name: ref.name, namespace: ref.namespace, uid: uid)
                    guard let self, !Task.isCancelled else { return }
                    self.events = .loaded(events)
                    self.eventsReadAt = Date()
                } catch is CancellationError {
                } catch {
                    guard let self, !Task.isCancelled else { return }
                    self.events = .failed(KubernetesModel.said(error))
                }
            })
    }

    /// The pods the Overview's selector picks: one list, rows only.
    package func loadPods() {
        guard let client, pods == .idle, let selection = overview?.pods else { return }
        pods = .loading
        tasks.append(
            Task { [weak self] in
                do {
                    let table = try await client.list(
                        .pods, in: .namespace(selection.namespace), options: KubeListOptions(labelSelector: selection.selector))
                    guard let self, !Task.isCancelled else { return }
                    let rows = table.rows.sorted { $0.id < $1.id }.map { KubeListRow(row: $0, summary: KubePodSummary(row: $0, columns: table.columns)) }
                    self.pods = .loaded(rows)
                } catch is CancellationError {
                } catch {
                    guard let self, !Task.isCancelled else { return }
                    self.pods = .failed(KubernetesModel.said(error))
                }
            })
    }

    /// The YAML tab shows: the resource's buffer, held — its text from
    /// what this detail read (a Secret's from Show's read, masked).
    @discardableResult
    package func openResource(in resources: KubeResourceBuffers) -> KubeResourceBuffer {
        if let resource { return resource }
        let made = resources.hold(ref, by: self)
        self.resources = resources
        resource = made
        if let object { made.take(object.json) }
        made.onRead(by: self) { [weak self] data in self?.reread(data) }
        return made
    }

    /// Its YAML has edits not applied: leaving keeps them (the registry
    /// does), and the page says so.
    package var keepsEdits: Bool { resource?.isEdited == true }

    /// Navigated away: whatever is still being read is dropped, and a
    /// Secret's values with it.
    package func cancel() {
        if let resource {
            resource.unwatch(by: self)
            resource.onRead(by: self, nil)
            resources?.release(resource, by: self)
        }
        refreshing?.cancel()
        refreshing = nil
        hideEvents()
        for task in tasks { task.cancel() }
        tasks = []
        logs?.cancel()
        merged?.cancel()
        timeline?.cancel()
        runs?.cancel()
        network?.cancel()
        files?.cancel()
        changes?.cancel()
        tree?.cancel()
        secret?.drop(.navigation)
    }
}
