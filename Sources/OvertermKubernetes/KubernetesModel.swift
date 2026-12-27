import Combine
import Foundation

/// Kubernetes for the app, as `DockerModel` is Docker: the kubeconfig's
/// contexts, the one the page shows and its namespace, what that context
/// serves (discovery, kept per context), the kind shown — Pods first —
/// kept live by a watch, and how its proxy stands. One for every window;
/// each window's page holds it while it shows (`show`/`hide`).
///
/// **Nothing is read while nobody looks.** The kubeconfig is read when a
/// page first shows (and again when its settings change while one does),
/// the kind is followed only while a page shows it — the last `hide`
/// ends the watch — and no cluster is asked anything until then: this
/// Mac's current context is production. A proxy is left to its idle close
/// (`KubeProxies`), so coming back within minutes needs no new sign-in.
///
/// **Rows only.** The rows are the server's Table rows (`KubeClient.follow`),
/// the columns `kubectl get` shows for the kind — a CRD's printer columns
/// too; watch events are applied in batches every `flushInterval`
/// (Docker's burst coalescing), and an age is counted on from when its row
/// came (`KubeAge`).
///
/// **What the cluster serves** is read once a context is picked and kept
/// for it (`discoveries`) for `rediscoveryInterval`. A new or removed CRD
/// shows without a reconnect (decision 28): while a page shows, the
/// context's CustomResourceDefinitions are watched where they may be
/// listed, and a change reads discovery again; where they may not,
/// discovery is read again every `rediscoveryInterval`. A kind the server
/// answers 404 for is looked up again once too: gone, the list says so; at
/// another version, it is followed there.
///
/// **Reads only.** Every request is a GET through the context's proxy,
/// whose flags refuse every write on a read-only context (remote and
/// production by default); this model has no verb that writes.
@MainActor
package final class KubernetesModel: ObservableObject {
    package static let shared = KubernetesModel()
    /// The production contexts whose Secrets Show was confirmed for this
    /// session (in memory; asked again after a relaunch).
    package let secretConsent = KubeSecretConsent()
    /// What pages already worked out — health, trees, Helm's list — kept for agents' `k8s_` tools (K8S-G10).
    package let pageFacts = KubePageFacts()
    /// Cluster objects' YAML in the editor, one buffer each (2.8): in memory, never saved.
    package lazy var resourceBuffers = KubeResourceBuffers(model: self)
    /// `kubectl auth can-i`'s answers, a minute each, for the verbs that
    /// start kubectl in a tab (a shell, attach, a log followed).
    package let access = KubeAccessChecks(run: { _, _, _ in .failed("Not asked.") })
    /// A pod's folder listed through kubectl exec (K8S-G4); a test's stands in.
    package var podFolderRun: @MainActor (KubeContext, KubePodFolderRequest) async -> KubePodFolder.Answer = { _, _ in .failed("Not listed.") }
    /// The shells and attaches on production confirmed this session (rule 5).
    package let shellConsent = KubeShellConsent()
    /// The access reviews behind the page's writes (SelfSubjectAccessReview
    /// through a writable context's socket), a minute each per context,
    /// namespace and verb.
    package let writeAccess = KubeAccessChecks(run: { _, _, _ in .failed("Not asked.") })
    /// Usage from metrics.k8s.io, polled only while a page shows it (stage 2d).
    package let metrics = KubeMetricsMonitor()
    private var metricsChanges: AnyCancellable?
    /// Prometheus, where a context opts in, read only while a chart or
    /// the PVC column shows (stage 4).
    package let prometheus = KubePrometheusMonitor()
    private var prometheusChanges: AnyCancellable?
    /// The clusters' own API docs (`/openapi/v3`), read when a manifest's
    /// hover, completion or the explain view asks, kept in memory (3.15).
    package let apiDocs = KubeAPIDocs()

    /// What the settings say, read once a page shows and on each change.
    package struct Configuration: Equatable, Sendable {
        package var enabled = true
        package var extraKubeconfigs: [String] = []
        package var contexts: [String: KubeContextSettings] = [:]
        package var pinned: [String] = []
        /// `kubernetes.favoriteKinds`: kubectl's full names.
        package var favoriteKinds: [String] = []
        package var proxies = KubeProxies.Configuration()
        /// The contexts where agents get write tools, while they are writable for agents (`KubeAgentWrites`).
        package var agentWrites: [String] = []
        /// Why `kubernetes.contexts` couldn't be understood (`Settings.marksNotRead`):
        /// no agent writes meanwhile, what is production not being known.
        package var contextsNotRead: String?
        /// What `E` runs, unless the context names its own.
        package var debugImage = KubeCommands.defaultDebugImage

        package init(
            enabled: Bool = true, extraKubeconfigs: [String] = [], contexts: [String: KubeContextSettings] = [:], pinned: [String] = [],
            proxies: KubeProxies.Configuration = KubeProxies.Configuration(), agentWrites: [String] = [], debugImage: String = KubeCommands.defaultDebugImage,
            favoriteKinds: [String] = []
        ) {
            self.enabled = enabled
            self.extraKubeconfigs = extraKubeconfigs
            self.contexts = contexts
            self.pinned = pinned
            self.proxies = proxies
            self.agentWrites = agentWrites
            self.debugImage = debugImage
            self.favoriteKinds = favoriteKinds
        }
    }

    /// How the list stands.
    package enum ListState: Equatable {
        /// Nobody looks, or there is no context.
        case idle
        /// Listing, the first time.
        case loading
        /// Listed, and watched.
        case live
        /// A 429 or the server's own 5xx: the rows stand while it tries again.
        case retrying(String)
        /// Stopped: why, and the proxy's problem when it was one (its button).
        case failed(String, KubeProxyProblem?)
    }

    @Published package private(set) var enabled = true
    @Published package private(set) var contexts = KubeContextList()
    /// Whether the kubeconfig has been read once: before, the page waits.
    @Published package private(set) var contextsRead = false
    @Published package private(set) var selectedName: String?
    /// The selected context's namespaces: one, several, or all of them.
    @Published package private(set) var scope: KubeScope = .all
    /// The context's namespaces, for the picker: its `accessibleNamespaces`,
    /// else the server's list.
    @Published package private(set) var namespaces: [String] = []
    /// Why the namespaces couldn't be listed (RBAC often refuses it): one is typed.
    @Published package private(set) var namespacesRefused: String?
    /// Of several namespaces, those the list may not show (a 403 each),
    /// and why: the rest are listed.
    @Published package private(set) var unlisted: [String: String] = [:]
    /// Whether listing the kind across the cluster was refused on the
    /// selected context: every namespace ticked stays those namespaces
    /// then, not all of them (`KubePicker.listedAll`).
    @Published package private(set) var clusterListRefused = false
    /// What the selected context serves, once read; nil before.
    @Published package private(set) var discovery: KubeDiscovery?
    /// Discovery's kinds that can be listed and watched, by section.
    @Published package private(set) var catalog = KubeKindCatalog()
    /// Why discovery couldn't be read, when it couldn't.
    @Published package private(set) var discoveryProblem: String?
    /// The kind the list shows.
    @Published package private(set) var kind: KubeResourceKind = .pods
    /// The kind's rows in the scope.
    @Published package private(set) var rows = KubeRows()
    /// What the rows are asked for with: a page's `label:` and `field:`
    /// words, sent to the server (`KubeListSelectors`). Empty: every row in
    /// the scope. They are the page's that asked last (`selectorOwner`), and
    /// go when that page hides: a window's page, or the switcher, never gets
    /// a list narrowed by a filter that isn't on screen.
    @Published package private(set) var selectors = KubeListSelectors()
    /// The page whose filter `selectors` are; nil when nobody's are.
    package private(set) var selectorOwner: ObjectIdentifier?

    package var labelSelector: String? { selectors.label }
    package var fieldSelector: String? { selectors.field }
    /// Where each row's age is counted from.
    @Published package private(set) var anchors: [KubeRowID: KubeAge.Anchor] = [:]
    @Published package private(set) var listState: ListState = .idle
    @Published package private(set) var proxyStatus: KubeProxies.Status = .closed
    /// The contexts whose workloads' rows have shown one of Argo CD's
    /// marks this run (`KubeRow.argoMarked`: the Overview's workloads, a
    /// Deployments, StatefulSets or DaemonSets list with metadata): their
    /// GitOps section has apps to read from marks even where Argo CD isn't
    /// served (gitops.md 14.2.1). In memory only; no request of its own.
    @Published package private(set) var marksSeen: Set<String> = []

    /// A context's rows showed a mark.
    package func sawMarks(in context: String) {
        if !marksSeen.contains(context) { marksSeen.insert(context) }
    }

    /// Why a context's GitOps section reads Argo CD's apps from their marks,
    /// as it last said it (gitops.md 14.3), the cluster it said it of — the
    /// context as read then — and when: an apply there says Argo CD may undo
    /// a change to an object it tracks, never that it will (14.2.3). In
    /// memory only; a window's section tells it.
    private var marksSaid: [String: (context: KubeContext, reason: KubeMarkedAppsMode.Reason, at: Date)] = [:]

    package func noteMarksMode(_ mode: KubeMarkedAppsMode, in context: String, now: Date = Date()) {
        guard case .only(let reason) = mode, let read = contexts.context(named: context) else {
            marksSaid[context] = nil
            return
        }
        marksSaid[context] = (read, reason, now)
    }

    /// What `context`'s section said in the last five minutes
    /// (`markedAppsLife`, as its apps are kept) — only while the name
    /// reaches the same cluster as the same user it said it of
    /// (`sameCluster`): a kubeconfig pointing the name elsewhere since is
    /// another cluster's answer to give, and "none here" said hours ago no
    /// answer now (14.3: "not in" only from a read that is).
    package func marksReason(of context: KubeContext, now: Date = Date()) -> KubeMarkedAppsMode.Reason? {
        guard let said = marksSaid[context.name], Self.sameCluster(said.context, context), now.timeIntervalSince(said.at) <= Self.markedAppsLife else { return nil }
        return said.reason
    }

    /// A context's apps as a GitOps section last ranked them from marks
    /// (gitops.md 14.2.5, 14.4.2): what the checkout's rail takes instead
    /// of reading again — an app's health with its age, option B's members
    /// when they were read whole across the cluster —, and what
    /// `k8s_gitops` answers from with no request (14.2.6): the mode they
    /// were derived in, what the reads could say, the marks counted.
    package struct MarkedAppsKept: Sendable {
        /// The context as read then: its answer only while the name reaches the same cluster (`sameCluster`).
        package var context: KubeContext
        package var apps: [KubeMarkedRanked]
        package var at: Date
        package var scope: KubeScope
        /// Every workload kind's rows read whole.
        package var whole: Bool
        /// The section's mode then: which of `apps` are derived (all of
        /// them `.only`; beside Applications, those listed).
        package var mode: KubeMarkedAppsMode = .off
        /// What the reads could say of what they read.
        package var reading = KubeMarkedReading()
        /// Copies, garbled marks, Helm's instance labels: counted.
        package var tally = KubeMarkedApps.Tally()
        /// Grouped by `app.kubernetes.io/instance` alone (D-5).
        package var probable = false
    }

    /// Kept while the page that ranked them shows, five minutes at most; in memory only.
    private var markedKept: [String: [ObjectIdentifier: MarkedAppsKept]] = [:]
    package nonisolated static let markedAppsLife: TimeInterval = 300

    /// Every context's minute of the GETs its GitOps sections read Argo
    /// CD's marked objects by (gitops.md 14.4.1: 60 a minute, each place
    /// held until a minute after its answer): every window's section
    /// shares it, and it outlives a section's drop — the page hidden or
    /// closed, another context and back give no new 60. In memory only.
    package let markedMinutes = KubeMarkedLedger()

    /// A section's apps, as it ranked them again — nil: forgotten (its
    /// page hidden, another context, a credential failure).
    package func keepMarkedApps(_ kept: MarkedAppsKept?, context: String, by owner: AnyObject) {
        let id = ObjectIdentifier(owner)
        // What a page gone without a word left is past its life: dropped here.
        let now = Date()
        markedKept = markedKept.compactMapValues { kept in
            let fresh = kept.filter { now.timeIntervalSince($0.value.at) <= Self.markedAppsLife }
            return fresh.isEmpty ? nil : fresh
        }
        if let kept {
            markedKept[context, default: [:]][id] = kept
        } else {
            markedKept[context]?[id] = nil
            if markedKept[context]?.isEmpty == true { markedKept[context] = nil }
        }
    }

    /// Every context's apps a page kept: forgotten with it.
    package func forgetMarkedApps(by owner: AnyObject) {
        let id = ObjectIdentifier(owner)
        for name in Array(markedKept.keys) {
            markedKept[name]?[id] = nil
            if markedKept[name]?.isEmpty == true { markedKept[name] = nil }
        }
    }

    /// The freshest apps a section ranked of `context`, under five minutes old, of the same cluster.
    package func markedApps(of context: KubeContext, now: Date = Date()) -> MarkedAppsKept? {
        (markedKept[context.name]?.values ?? [:].values)
            .filter { now.timeIntervalSince($0.at) <= Self.markedAppsLife && Self.sameCluster($0.context, context) }
            .max { $0.at < $1.at }
    }

    @Published package private(set) var version: KubeServerVersion?

    package var selected: KubeContext? { selectedName.flatMap(contexts.context(named:)) }
    package var isShown: Bool { viewers > 0 }
    /// Pages whose chart is expanded into their window's right slot, on
    /// screen while the page itself isn't (metrics.md 2.1, M9): usage and
    /// Prometheus go on being read for it — nothing else (no list, no
    /// discovery, no watch).
    private var chartHolders: Set<ObjectIdentifier> = []
    /// Usage and Prometheus are read: a page shows, or an expanded chart does.
    package var readsMetrics: Bool { isShown || !chartHolders.isEmpty }

    /// `owner`'s expanded chart on screen, its page hidden: usage and
    /// Prometheus kept read for it; false, given back.
    package func holdCharts(_ held: Bool, for owner: AnyObject) {
        let id = ObjectIdentifier(owner)
        guard chartHolders.contains(id) != held else { return }
        if held { chartHolders.insert(id) } else { chartHolders.remove(id) }
        updateMetrics()
    }

    /// The proxies the requests go through.
    package var proxies: KubeProxies
    /// Instead of the context's proxy: a test's transport, the scenario's
    /// stand-in when no kubectl is installed.
    package var connectOverride: ((KubeContext) -> any KubeConnection)?
    /// My Access's rules, a test's or a scenario's in place of the review
    /// or kubectl (`accessRules`).
    package var rulesOverride: (@Sendable (KubeContext, String) async -> KubeRulesAnswer)?
    /// Instead of the context's metrics proxy: likewise (a connection
    /// spoken to directly still reaches only the Service's query paths).
    package var prometheusOverride: ((KubeContext, KubePrometheusService) -> any KubePrometheusTransport)?
    /// Instead of asking the proxies how the context stands.
    package var statusOverride: ((String) async -> KubeProxies.Status)?
    /// Reads the kubeconfig files; blocking, run on a GCD thread.
    package var load: @Sendable (Configuration) -> KubeContextList = { configuration in
        KubeContextList.fromEnvironment(extra: configuration.extraKubeconfigs, settings: configuration.contexts)
    }
    package var readConfiguration: () -> Configuration = { Configuration(Settings.shared) }
    /// Whether it follows `Settings.shared`'s changes itself (a unit test's doesn't).
    package var watchesSettings = true
    /// The proxies were told a list (`tellProxies`): a settings change is
    /// read again even with the page hidden.
    private var toldProxies = false
    /// Whether the context picked is remembered for the next launch.
    package var remembersSelection = !AppEnvironment.isUnitTest
    /// Where the context picked and each context's namespaces are kept:
    /// the app's defaults (an isolated run's own suite); a test's own.
    package var defaults: UserDefaults = AppEnvironment.defaults
    package var flushInterval: Duration = .milliseconds(120)
    /// The wait before a batch of changes shows: longer the more rows there
    /// are, half a second at most — a list of 10,000 is drawn twice a
    /// second, not eight times.
    package nonisolated static func pace(_ interval: Duration, rows: Int) -> Duration {
        guard rows > 1000 else { return interval }
        return max(interval, min(interval * rows / 1000, .milliseconds(500)))
    }
    package var statusInterval: Duration = .seconds(1)
    /// The longest a follow waits before asking a failing server again
    /// (`KubeClient.maxBackoff`); a test's shorter.
    package var maxBackoff: Duration = .seconds(5)
    /// How long a context's discovery is kept, and how often it is read
    /// again while a page shows where CRDs can't be watched (decision 28).
    package var rediscoveryInterval: Duration = .seconds(300)
    /// A burst of CRD changes (one applied, its versions established) is
    /// one read of discovery, this long after the first.
    package var rediscoveryDelay: Duration = .milliseconds(300)

    private var viewers = 0
    /// True when a page starts to show it, false when the last one hides:
    /// what reads on its own (a forward's pod check) stops at once.
    package let visibility = PassthroughSubject<Bool, Never>()
    private var configuration = Configuration()
    /// Each context's namespaces, as last picked — kept for the next
    /// launch with the context picked (`scopesKey`, the app's defaults:
    /// an isolated run's own).
    private lazy var scopes: [String: KubeScope] = rememberedScopes
    private var following: Task<Void, Never>?
    /// Bumped whenever the follow is replaced: a late update of the old one is dropped.
    private var generation = 0
    private var pending: [KubeFollowUpdate] = []
    /// Why the follow waits for the server again, while it does: a flush
    /// leaves the list `.retrying` then — of several namespaces, one may
    /// wait while another's changes come.
    private var followRetrying: String?
    /// The namespaces to show instead of All should its list be refused
    /// (`setScope(_:refusedAcross:)`).
    private var allFallback: KubeScope?
    private var flushing: Task<Void, Never>?
    private var polling: Task<Void, Never>?
    private var reading: Task<Void, Never>?
    private var side: Task<Void, Never>?
    /// The selected context's `/version`, being read: the list waits for
    /// it, as it says whether the server takes a streaming list.
    private var versionRead: Task<KubeServerVersion?, Never>?
    /// Which contexts' servers take a streaming list — their version, a
    /// refusal — for every client the model makes.
    package let streamingLists = KubeStreamingLists()
    private var settingsWatch: AnyCancellable?
    /// Each context's discovery, and when it was read.
    private var discoveries: [String: (discovery: KubeDiscovery, read: ContinuousClock.Instant)] = [:]
    /// The CRD watch, or the timer that stands in for it.
    private var crdWatch: Task<Void, Never>?
    private var rediscovering: Task<Void, Never>?
    /// CRDs changed since discovery was last read: the kind shown is
    /// listed again when it is one of them (its printer columns).
    private var changedCRDs: Set<String> = []
    /// The kind followed has been looked up again after a 404.
    private var lookedUpAfter404 = false
    /// How many times discovery has been read, for the tests.
    package private(set) var discoveryReads = 0

    private static let rememberedKey = "kubernetes.selectedContext"
    package static let scopesKey = "kubernetes.namespaces"

    /// The namespaces picked on each context, as kept: none is all of them.
    private var rememberedScopes: [String: KubeScope] {
        guard remembersSelection, let kept = defaults.dictionary(forKey: Self.scopesKey) as? [String: [String]] else { return [:] }
        return kept.mapValues { KubeScope(persisted: $0) }
    }

    private func rememberScopes() {
        guard remembersSelection else { return }
        defaults.set(scopes.mapValues(\.persisted), forKey: Self.scopesKey)
    }

    /// Each kind's list as it was left (K8S-U5): every page's, read from
    /// the defaults once; kept there only where the selection is.
    private lazy var listLayouts: KubeListLayouts = remembersSelection ? KubeListLayouts.load(defaults) : KubeListLayouts()

    package func listLayout(of kind: String) -> KubeListLayout { listLayouts.layout(of: kind) }

    package func keepListLayout(_ layout: KubeListLayout, for kind: String) {
        guard listLayouts.set(layout, for: kind), remembersSelection else { return }
        listLayouts.save(defaults)
    }

    package init(proxies: KubeProxies = .shared) {
        self.proxies = proxies
        // A sample read is the page's to draw: the list's cells read it.
        metricsChanges = metrics.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }
        prometheusChanges = prometheus.objectWillChange.sink { [weak self] in self?.objectWillChange.send() }
        // The kubectl and the environment the context's proxy would get,
        // as the settings say them when asked.
        // Under the proxies' credential rules: a stopped context isn't
        // asked, an oidc sign-in waits for any other.
        access.run = { [weak self] context, namespace, access in
            guard let (configuration, proxies) = await self?.canIRunWith else { return .failed("Kubernetes is off.") }
            return await KubeCanIRunner.run(context, namespace: namespace, access, configuration: configuration, proxies: proxies)
        }
        // A pod's Files tab: the same kubectl and environment, the same rules.
        podFolderRun = { [weak self] context, request in
            guard let (configuration, proxies) = await self?.canIRunWith else { return .failed("Kubernetes is off.") }
            return await KubePodFolderRunner.run(context, request, configuration: configuration, proxies: proxies)
        }
        // Through the context's socket as it stands now — writable, or
        // the review isn't sent.
        writeAccess.run = { [weak self] context, namespace, access in
            guard let client = await self?.reviewClient(for: context.name) else { return .failed("Kubernetes is off, or the context is gone.") }
            return await client.review(access, namespace: namespace.isEmpty ? nil : namespace)
        }
    }

    private func reviewClient(for name: String) -> KubeClient? { client(for: name) }

    /// `kubernetes.pinnedContexts`, as the settings said them last:
    /// published, so an Overview showing reads the new list's cards.
    @Published package private(set) var pinnedContexts: [String] = []
    /// `kubernetes.favoriteKinds`, as the settings said them last.
    @Published package private(set) var favoriteKinds: [String] = []
    /// The pinned contexts' cards: the app's, whichever windows show them.
    package let pinnedHealth = KubePinnedHealthSession()

    /// Whether `context` is marked production; one no longer in the
    /// kubeconfig, by its settings alone.
    package func isProduction(_ context: String) -> Bool {
        contexts.context(named: context)?.isProduction ?? (configuration.contexts[context]?.contextClass == .production)
    }

    /// What the proxies are started with: which kubectl, the extra kubeconfigs.
    package var proxyConfiguration: KubeProxies.Configuration { configuration.proxies }

    /// The image `E` runs on `context`: its own, else the setting's.
    package func debugImage(for context: KubeContext) -> String {
        if let own = context.settings.debugImage { return own }
        let image = readConfiguration().debugImage
        return image.isEmpty ? KubeCommands.defaultDebugImage : image
    }

    /// The image a node is debugged with: the context's `nodeShellImage`,
    /// else the debug container's (`debugImage(for:)`).
    package func nodeShellImage(for context: KubeContext) -> String {
        context.settings.nodeShellImage ?? debugImage(for: context)
    }

    private var canIRunWith: (KubeProxies.Configuration, KubeProxies) { (configuration.proxies, proxies) }

    // MARK: Who looks

    /// A page shows it: the kubeconfig read, the context's pods followed,
    /// until the last `hide`.
    package func show() {
        viewers += 1
        guard viewers == 1 else { return }
        visibility.send(true)
        watchSettings()
        apply(readConfiguration())
        startPolling()
        reloadContexts()
    }

    package func hide() {
        viewers = max(0, viewers - 1)
        guard viewers == 0 else { return }
        // Whoever looks next asks with its own filter.
        selectorOwner = nil
        selectors = KubeListSelectors()
        stopReading()
        visibility.send(false)
    }

    private func stopReading() {
        endFollow()
        polling?.cancel()
        polling = nil
        side?.cancel()
        side = nil
        versionRead?.cancel()
        versionRead = nil
        endDiscoveryWatch()
        reading?.cancel()
        reading = nil
        listState = .idle
        updateMetrics()
        let proxies = self.proxies
        Task { await proxies.setPage(nil) }
    }

    // MARK: Settings

    private func watchSettings() {
        guard watchesSettings, settingsWatch == nil else { return }
        settingsWatch = Settings.shared.changes
            .filter { $0.contains { $0.hasPrefix("kubernetes.") } }
            .sink { [weak self] _ in self?.settingsChanged() }
    }

    private func apply(_ new: Configuration) {
        configuration = new
        if enabled != new.enabled { enabled = new.enabled }
        if pinnedContexts != new.pinned { pinnedContexts = new.pinned }
        if favoriteKinds != new.favoriteKinds { favoriteKinds = new.favoriteKinds }
        let proxies = self.proxies
        Task { await proxies.configure(new.proxies) }
    }

    /// A `kubernetes.*` setting changed: off, everything stops and every
    /// proxy closes; otherwise the kubeconfig is read again where what it
    /// depends on changed (its files, a context's class).
    package func settingsChanged() {
        let old = configuration
        let new = readConfiguration()
        apply(new)
        guard new.enabled else {
            stopReading()
            rows = KubeRows()
            anchors = [:]
            let proxies = self.proxies
            Task {
                for name in await proxies.connected { await proxies.close(name) }
            }
            return
        }
        if !old.enabled {
            guard isShown else { return }
            startPolling()
            reloadContexts()
        } else if old.extraKubeconfigs != new.extraKubeconfigs || old.contexts != new.contexts {
            // Hidden too, once the proxies were told a list: they work out
            // every socket's flags from it, and a context made read-only
            // while the page is closed must not keep a writable one.
            if isShown || toldProxies { reloadContexts() }
        }
    }

    // MARK: Contexts

    /// The kubeconfig read again, off the main thread.
    package func reloadContexts() {
        guard enabled else { return }
        reading?.cancel()
        let configuration = self.configuration
        let load = self.load
        reading = Task { [weak self] in
            let list = await KubeBlocking.run { load(configuration) }
            guard let self, !Task.isCancelled else { return }
            // The proxies first: from here on no request plans a socket
            // from a copy read before.
            await self.tellProxies(list)
            guard !Task.isCancelled else { return }
            self.reading = nil
            self.loaded(list)
        }
    }

    /// The proxies told the contexts as they are now (`KubeProxies.update`):
    /// they decide every proxy's flags and every write from them, and
    /// close a proxy whose context now reaches another cluster.
    private func tellProxies(_ list: KubeContextList) async {
        toldProxies = true
        await proxies.update(contexts: list)
    }

    private func loaded(_ read: KubeContextList) {
        let list = read
        let before = selected
        // What was read for a context is kept only while it is the same
        // cluster: a name now pointing at another server, cluster or user
        // is read afresh — never another cluster's kinds offered as its.
        discoveries = discoveries.filter { name, _ in
            guard let old = contexts.context(named: name), let new = list.context(named: name) else { return false }
            return Self.sameCluster(old, new)
        }
        // So is what its server's version said of streaming lists (and its
        // kinds' columns): until it is read again, list and watch.
        for old in contexts.contexts where list.context(named: old.name).map({ !Self.sameCluster(old, $0) }) ?? true {
            streamingLists.forget(old.name)
        }
        if let before, let now = list.context(named: before.name), !Self.sameCluster(before, now) {
            discovery = nil
            catalog = KubeKindCatalog()
        }
        // can-i's answers were about a user on a cluster: a context gone,
        // or now another cluster, user, credential or class, is asked again.
        for old in contexts.contexts where list.context(named: old.name).map({ !Self.sameAccess(old, $0) }) ?? true {
            access.forget(context: old.name)
            writeAccess.forget(context: old.name)
        }
        contexts = list
        contextsRead = true
        guard let name = Self.choose(in: list, kept: selectedName, remembered: remembered, pinned: configuration.pinned) else {
            selectedName = nil
            endFollow()
            endDiscoveryWatch()
            rows = KubeRows()
            listState = .idle
            discovery = nil
            catalog = KubeKindCatalog()
            updateMetrics()
            return
        }
        if name != selectedName {
            select(name)
        } else if selected != before || following == nil || side == nil {
            // Its class, its server, its settings may have changed: a
            // context that stopped being writable gets a proxy with the
            // other flags on its next request.
            restartReading()
        }
    }

    /// Whether two readings of a context reach the same cluster as the same user. Pure.
    package nonisolated static func sameCluster(_ old: KubeContext, _ new: KubeContext) -> Bool {
        old.server == new.server && old.cluster == new.cluster && old.user == new.user && old.auth == new.auth
    }

    /// The same cluster, and the same class: what can-i's answers hold for.
    package nonisolated static func sameAccess(_ old: KubeContext, _ new: KubeContext) -> Bool {
        sameCluster(old, new) && old.contextClass == new.contextClass
    }

    /// What `name` is known to serve: the selected context's discovery, or
    /// what was read for another lately; nil when nothing was.
    package func knownDiscovery(of name: String) -> KubeDiscovery? {
        name == selectedName ? discovery : discoveries[name]?.discovery
    }

    /// Which context the page shows: the one it showed, else the one last
    /// picked, else the first pinned, else kubectl's current, else the first. Pure.
    package static func choose(in list: KubeContextList, kept: String?, remembered: String?, pinned: [String]) -> String? {
        let names = Set(list.contexts.map(\.name))
        for candidate in [kept, remembered] + pinned.map(Optional.some) + [list.current] {
            if let candidate, names.contains(candidate) { return candidate }
        }
        return list.contexts.first?.name
    }

    private var remembered: String? {
        remembersSelection ? defaults.string(forKey: Self.rememberedKey) : nil
    }

    /// The page shows `name`: its namespace as last picked (else its own),
    /// the kind shown followed there — what it serves read, or taken from
    /// what was read for it lately.
    package func select(_ name: String) {
        guard let context = contexts.context(named: name) else { return }
        let changed = name != selectedName
        selectedName = name
        if remembersSelection { defaults.set(name, forKey: Self.rememberedKey) }
        scope = scopes[name] ?? Self.defaultScope(context)
        if changed {
            namespaces = []
            namespacesRefused = nil
            clusterListRefused = false
            allFallback = nil
            version = nil
            proxyStatus = .closed
            endDiscoveryWatch()
            let cached = discoveries[name]
            discovery = cached?.discovery
            catalog = cached.map { KubeKindCatalog($0.discovery) } ?? KubeKindCatalog()
            discoveryProblem = nil
            // The kind shown, as this context serves it — else Pods.
            if let cached { kind = Self.resolved(kind, in: cached.discovery) ?? .pods }
        }
        restartReading()
    }

    /// The namespace the page opens a context on: its setting's, else the
    /// context's own, else `default` — as kubectl has it.
    package static func defaultScope(_ context: KubeContext) -> KubeScope {
        .namespace(context.settings.defaultNamespace ?? context.namespace ?? "default")
    }

    /// The list shows `kind` (one of the catalog's), in the scope.
    package func setKind(_ kind: KubeResourceKind) {
        guard kind != self.kind else { return }
        self.kind = kind
        guard selectedName != nil else { return }
        restartReading(side: false)
    }

    /// The kind as a context's discovery has it — another version, maybe —
    /// or nil when it doesn't serve it, or not as a list kept live. Pure.
    package static func resolved(_ kind: KubeResourceKind, in discovery: KubeDiscovery) -> KubeResourceKind? {
        discovery.kinds.first { $0.fullName == kind.fullName && KubeKindCatalog.isOffered($0) }
    }

    /// One namespace, several (each followed, merged — `KubeClient.follow`),
    /// or all of them (`0`).
    ///
    /// `refusedAcross`: what to show instead should listing across the
    /// cluster be refused — the namespaces ticked that made All (none
    /// should be, as far as the picker knew).
    package func setScope(_ scope: KubeScope, refusedAcross fallback: KubeScope? = nil) {
        guard let name = selectedName, scope != self.scope else { return }
        allFallback = scope == .all ? fallback : nil
        scopes[name] = scope
        rememberScopes()
        self.scope = scope
        restartReading(side: false)
    }

    /// The rows asked for again, for `owner`'s filter, with only those the
    /// selectors pick — or all of them, empty. The namespaces and the
    /// version stay as read. Two pages showing at once share one list: the
    /// one that asked last has it, and the other says so (`isSelector(of:)`).
    package func setSelectors(_ selectors: KubeListSelectors, for owner: AnyObject) {
        selectorOwner = ObjectIdentifier(owner)
        changeSelectors(selectors)
    }

    /// Only a label selector (the switcher's tests, the `:` bar's words).
    package func setLabelSelector(_ selector: String?, for owner: AnyObject) {
        setSelectors(KubeListSelectors(label: selector), for: owner)
    }

    /// `owner`'s page hides: the list it narrowed is every row's again.
    /// Another page's selectors are left alone.
    package func releaseSelectors(for owner: AnyObject) {
        guard selectorOwner == ObjectIdentifier(owner) else { return }
        selectorOwner = nil
        changeSelectors(KubeListSelectors())
    }

    /// Whether the list is asked for with `selectors` on `owner`'s behalf —
    /// or, for none, with none at all.
    package func isSelector(_ selectors: KubeListSelectors, of owner: AnyObject) -> Bool {
        selectors == self.selectors && (selectors.isEmpty || selectorOwner == ObjectIdentifier(owner))
    }

    private func changeSelectors(_ new: KubeListSelectors) {
        guard new != selectors else { return }
        selectors = new
        guard selectedName != nil else { return }
        restartReading(side: false)
    }

    /// The sign-in command typed at a terminal (the context bar's Run on
    /// "Sign-in needed"): the proxy whose plugin waits for a browser closed,
    /// the context held until Try Again picks up the token kubelogin kept.
    package func signInAtTerminal() {
        guard let name = selectedName else { return }
        let proxies = self.proxies
        Task { await proxies.signInAtTerminal(name) }
    }

    /// After a sign-in, or a failure put right: the context's requests may go again.
    package func retry() {
        guard let name = selectedName else { return }
        let proxies = self.proxies
        Task { [weak self] in
            await proxies.retry(name)
            // Its version read again first: the cluster may have been
            // upgraded or put back, which says how to list.
            self?.restartReading(waitingForVersion: true)
            self?.metrics.retry()
            self?.prometheus.retry()
        }
    }

    // MARK: The pods

    private func endFollow() {
        following?.cancel()
        following = nil
        flushing?.cancel()
        flushing = nil
        pending = []
        followRetrying = nil
        if !unlisted.isEmpty { unlisted = [:] }
        generation += 1
    }

    private func connection(for context: KubeContext, role: KubeProxies.Role = .page) -> any KubeConnection {
        connectOverride?(context) ?? KubeProxyConnection(proxies: proxies, context: context, role: role)
    }

    /// A client for `context` through its proxy in `role`'s slot: its
    /// follows stream their first list where the context's server is
    /// known to serve them (`streamingLists`), list and watch otherwise.
    private func makeClient(_ context: KubeContext, role: KubeProxies.Role = .page) -> KubeClient {
        var client = KubeClient(connection(for: context, role: role))
        client.streaming = (streamingLists, context.name)
        client.maxBackoff = maxBackoff
        return client
    }

    /// What a page's detail reads through: the context's proxy (the page's
    /// slot; a forward's reads `.background`), or a test's connection. Nil
    /// with Kubernetes off, or for a context the kubeconfig no longer has.
    package func client(for name: String, role: KubeProxies.Role = .page) -> KubeClient? {
        guard enabled, let context = contexts.context(named: name) else { return nil }
        return makeClient(context, role: role)
    }

    // MARK: Agents (KubeMCP)

    /// The kubeconfig's contexts as an agent's tool sees them: the page's,
    /// while one shows; else the files read again now (locally — no
    /// cluster is asked anything), the settings applied to the proxies
    /// first. Nil with Kubernetes off. Nothing the page shows changes.
    package func contextsForAgents() async -> KubeContextList? {
        if isShown, contextsRead { return enabled ? contexts : nil }
        let configuration = readConfiguration()
        apply(configuration)
        await proxies.configure(configuration.proxies)
        guard configuration.enabled else { return nil }
        let load = self.load
        let list = await KubeBlocking.run { load(configuration) }
        await tellProxies(list)
        // Its settings followed from now on: the proxies keep this list.
        watchSettings()
        return list
    }

    /// The context a tool works on unless told another: the one the page
    /// has selected, and nothing else — never the one it would open on,
    /// which falls back to kubectl's current context (production, often):
    /// with no selection a call names its context. A binding (the calling
    /// pane's checkout's, `KubeMCP.defaultContext`) comes before it.
    package func agentDefaultContext(in list: KubeContextList) -> String? {
        guard let name = selectedName, list.context(named: name) != nil else { return nil }
        return name
    }

    /// What `context` — as an agent's tool read it — is known to serve: the
    /// page's discovery only while the page's reading of the name is the
    /// same cluster as the tool's (the kubeconfig may have changed while
    /// the page was hidden); nil otherwise.
    package func knownDiscovery(of context: KubeContext) -> KubeDiscovery? {
        guard let known = knownDiscovery(of: context.name), let read = contexts.context(named: context.name), Self.sameCluster(read, context) else {
            return nil
        }
        return known
    }

    /// The namespace a tool works in unless told another: the page's, on
    /// its context; else the one last picked there, else the context's own.
    package func agentDefaultScope(for context: KubeContext) -> KubeScope {
        context.name == selectedName ? scope : (scopes[context.name] ?? Self.defaultScope(context))
    }

    /// What a tool reads through: the context's proxy in a background slot
    /// — never the page's — or a test's connection. GETs only.
    package func agentClient(for context: KubeContext) -> KubeClient {
        makeClient(context, role: .background)
    }

    /// What an agent's Prometheus query goes through (`k8s_top`'s shares):
    /// the context's metrics proxy in a background slot — never the
    /// page's — or a test's connection. The Service's query paths, GETs only.
    package func agentPrometheusTransport(for context: KubeContext, _ service: KubePrometheusService) -> (any KubePrometheusTransport)? {
        guard enabled else { return nil }
        return prometheusOverride?(context, service) ?? KubePrometheusProxyConnection(proxies: proxies, context: context, service: service, role: .background)
    }

    /// What the attention watches read through: the context's proxy in a
    /// background slot, as a watch — it never opens a browser sign-in, and
    /// its proxy is given up for a request someone made (`KubeProxies.Role.watch`).
    package func watchClient(for context: KubeContext) -> KubeClient {
        makeClient(context, role: .watch)
    }

    /// What the Overview's pinned cards read through: the context's proxy
    /// in a slot free as it stands — none is closed for it, no browser
    /// sign-in is opened (`KubeProxies.Role.spare`).
    package func spareClient(for context: KubeContext) -> KubeClient {
        makeClient(context, role: .spare)
    }

    /// What the rail's panel reads through while it shows a bound
    /// checkout: the context's proxy in a background slot, as an agent's
    /// tools — never the page's slot — or a test's connection.
    package func panelClient(for context: KubeContext) -> KubeClient {
        makeClient(context, role: .background)
    }

    /// The contexts where agents get write tools while Overterm may write
    /// there (`kubernetes.agentWrites`), as the settings say now; empty,
    /// the write tools aren't listed.
    package var agentWrites: [String] { readConfiguration().agentWrites }
    package var contextsNotRead: String? { readConfiguration().contextsNotRead }

    /// How the context's proxy stands, asked of the proxies (nothing started).
    package func agentProxyStatus(of name: String) async -> KubeProxies.Status {
        if let statusOverride { return await statusOverride(name) }
        return await proxies.status(of: name)
    }

    private func restartReading(side readSide: Bool = true, waitingForVersion: Bool = false) {
        endFollow()
        rows = KubeRows()
        anchors = [:]
        lookedUpAfter404 = false
        guard isShown, enabled, let context = selected else {
            listState = .idle
            updateMetrics()
            return
        }
        let client = makeClient(context)
        // Shown again, a kind picked before the kubeconfig was read back
        // (`show` reads it off the main thread) starts the list alone: the
        // side — the version, discovery, the CRD watch — goes with it, or
        // a CRD applied then never shows.
        if readSide || side == nil { self.readSide(context, client) }
        follow(kind, client, waitingForVersion: waitingForVersion)
        updateMetrics()
    }

    /// The list again, the kind as it stands now.
    private func refollow() {
        guard isShown, enabled, let context = selected else { return }
        endFollow()
        rows = KubeRows()
        anchors = [:]
        follow(kind, makeClient(context))
    }

    private func follow(_ kind: KubeResourceKind, _ client: KubeClient, waitingForVersion: Bool = false) {
        listState = .loading
        let scope = self.scope
        let options = selectors.options
        let generation = self.generation
        // The version being read says how to list: a streaming list or
        // list and watch. Read once a context is picked or retried; waited
        // for on a retry and while the context's isn't known — a kind or a
        // namespace changed, a context picked again, doesn't wait.
        let unknown = selected.map { streamingLists.state(of: $0.name) == .unknown } ?? false
        let versionRead = waitingForVersion || unknown ? self.versionRead : nil
        following = Task { [weak self] in
            if let versionRead { _ = await versionRead.value }
            guard !Task.isCancelled else { return }
            do {
                for try await update in client.follow(kind, in: scope, options: options) {
                    guard let self, self.generation == generation else { return }
                    self.received(update)
                }
            } catch is CancellationError {
            } catch {
                guard let self, self.generation == generation else { return }
                self.flush()
                if let api = error as? KubeAPIError, api.isNotFound, !self.lookedUpAfter404 {
                    // Gone, or served at another version now: discovery says which.
                    self.lookedUpAfter404 = true
                    self.listState = .loading
                    self.rediscover(now: true)
                    return
                }
                if Self.refusedAcross(error, kind: kind, scope: scope) {
                    self.clusterListRefused = true
                    // Every namespace ticked made All, which is refused: them.
                    if scope == .all, self.scope == .all, let fallback = self.allFallback {
                        self.allFallback = nil
                        self.setScope(fallback)
                        return
                    }
                }
                self.listState = .failed(Self.said(error), error as? KubeProxyProblem)
            }
        }
    }

    /// The namespaces of several the list can't show, said: `Can't list
    /// pods in locked: …` (the first's reason); nil when it shows them all.
    package var unlistedNote: String? {
        guard !unlisted.isEmpty else { return nil }
        let names = unlisted.keys.sorted()
        let what = KubeKindCatalog.title(of: kind).lowercased()
        let reason = unlisted[names[0]].map { " (\($0))" } ?? ""
        return "Can't list \(what) in \(names.joined(separator: ", "))\(reason): the rest are shown."
    }

    /// Whether `error` says `kind` may not be listed across the cluster:
    /// a 403 to the list of all namespaces, or several past the cap refused. Pure.
    package nonisolated static func refusedAcross(_ error: Error, kind: KubeResourceKind, scope: KubeScope) -> Bool {
        if error is KubeScopeRefused { return true }
        guard kind.namespaced, scope == .all, let api = error as? KubeAPIError else { return false }
        return api.isForbidden
    }

    /// The server's version, what it serves and the namespaces, once a
    /// context is picked; its CRDs watched.
    private func readSide(_ context: KubeContext, _ client: KubeClient) {
        side?.cancel()
        versionRead?.cancel()
        endDiscoveryWatch()
        let accessible = context.settings.accessibleNamespaces
        let name = context.name
        let fresh = discoveries[name].map { ContinuousClock.now - $0.read < rediscoveryInterval } ?? false
        let lists = streamingLists
        let read = Task { () -> KubeServerVersion? in
            let version = try? await client.version()
            if let version { lists.learn(name, minor: version.minorNumber) }
            return version
        }
        versionRead = read
        side = Task { [weak self] in
            if let version = await read.value {
                guard let self, self.selectedName == name else { return }
                self.version = version
            }
            // Cancelled (another context, the page hidden, Kubernetes off):
            // nothing more is asked — a failed version read goes on otherwise.
            guard !Task.isCancelled, self?.selectedName == name else { return }
            if fresh {
                self?.watchDiscovery(client)
            } else {
                await self?.readDiscovery(client, context: name)
            }
            guard !Task.isCancelled else { return }
            if !accessible.isEmpty {
                self?.namespaces = accessible
                return
            }
            do {
                let table = try await client.list(.namespaces)
                guard let self, self.selectedName == name else { return }
                self.namespaces = table.rows.map(\.id.name).sorted()
                self.namespacesRefused = nil
            } catch let error as KubeAPIError where error.isForbidden {
                guard let self, self.selectedName == name else { return }
                self.namespacesRefused = "Listing namespaces isn't allowed here: type one."
            } catch {
                // The list says what failed.
            }
        }
    }

    private func received(_ update: KubeFollowUpdate) {
        // Listed: a later 404 is looked up again.
        if case .listed = update { lookedUpAfter404 = false }
        switch update {
        case .retrying(let error):
            followRetrying = error.message
            listState = .retrying(error.message)
            return
        case .unlisted(let namespace, let error):
            unlisted[namespace] = error.message
            return
        case .listed, .changed, .bookmark:
            followRetrying = nil
        }
        pending.append(update)
        // The first list at once; changes in batches.
        if case .listed = update, pending.count == 1 {
            flush()
            return
        }
        guard flushing == nil else { return }
        let interval = Self.pace(flushInterval, rows: rows.count)
        flushing = Task { [weak self] in
            try? await Task.sleep(for: interval)
            guard !Task.isCancelled, let self else { return }
            self.flushing = nil
            self.flush()
        }
    }

    /// What came since the last flush, applied in one change.
    private func flush() {
        guard !pending.isEmpty else { return }
        var rows = self.rows
        var anchors = self.anchors
        let now = Date()
        for update in pending {
            rows.apply(update)
            switch update {
            case .listed(let table):
                anchors = Dictionary(table.rows.map { ($0.id, KubeAge.anchor($0, columns: table.columns, received: now)) }, uniquingKeysWith: { $1 })
            case .changed(let changes, _):
                for change in changes {
                    switch change {
                    case .added(let row), .modified(let row): anchors[row.id] = KubeAge.anchor(row, columns: rows.columns, received: now)
                    case .deleted(let id): anchors[id] = nil
                    }
                }
            case .bookmark, .retrying, .unlisted: break
            }
        }
        if let name = selectedName, !marksSeen.contains(name), Self.marksKinds.contains(kind.fullName),
            pending.contains(where: KubeClusterOverviewSession.marked)
        {
            sawMarks(in: name)
        }
        pending = []
        self.rows = rows
        self.anchors = anchors
        // Live — unless a namespace of several still waits for the server.
        let state = followRetrying.map(ListState.retrying) ?? .live
        if listState != state { listState = state }
    }

    /// The lists whose rows tell `marksSeen`.
    package nonisolated static let marksKinds: Set<String> = ["deployments.apps", "statefulsets.apps", "daemonsets.apps"]

    // MARK: What the cluster serves

    /// Discovery read for `context` and applied, then its CRDs watched.
    private func readDiscovery(_ client: KubeClient, context name: String) async {
        discoveryReads += 1
        do {
            let discovery = try await client.discover()
            guard selectedName == name, !Task.isCancelled else { return }
            applyDiscovery(discovery, context: name)
            watchDiscovery(client)
        } catch is CancellationError {
        } catch {
            guard selectedName == name, !Task.isCancelled else { return }
            discoveryProblem = Self.said(error)
            // Read again in `rediscoveryInterval`.
            watchDiscovery(client, crds: false)
        }
    }

    private func applyDiscovery(_ new: KubeDiscovery, context name: String) {
        discoveries[name] = (new, ContinuousClock.now)
        discoveryProblem = nil
        let changed = changedCRDs
        changedCRDs = []
        if new != discovery {
            discovery = new
            let newCatalog = KubeKindCatalog(new)
            if newCatalog != catalog { catalog = newCatalog }
            updateMetrics()
        }
        // The kind shown, as the cluster serves it now.
        guard let current = Self.resolved(kind, in: new) else {
            // Pods are always asked for: their list says what's wrong —
            // unless it said 404, and discovery read again has no pods.
            guard kind.fullName != KubeResourceKind.pods.fullName else {
                if lookedUpAfter404 {
                    listState = .failed("\(name) answers 404 for pods, and doesn't serve them as a list.", nil)
                }
                return
            }
            endFollow()
            rows = KubeRows()
            anchors = [:]
            listState = .failed("\(name) doesn't serve \(KubeKindCatalog.title(of: kind)) (\(kind.fullName)) as a list.", nil)
            return
        }
        if current.groupVersion != kind.groupVersion || current.namespaced != kind.namespaced || lookedUpAfter404 || changed.contains(kind.fullName) {
            kind = current
            refollow()
        } else if current != kind {
            // Its verbs or short names: nothing to read again.
            kind = current
        }
    }

    private func endDiscoveryWatch() {
        crdWatch?.cancel()
        crdWatch = nil
        rediscovering?.cancel()
        rediscovering = nil
        changedCRDs = []
    }

    /// While a page shows: the context's CRDs watched where they may be
    /// listed and watched, a change reading discovery again; else (or once
    /// the watch is refused) discovery read again every `rediscoveryInterval`.
    private func watchDiscovery(_ client: KubeClient, crds: Bool = true) {
        crdWatch?.cancel()
        guard isShown, let name = selectedName else { return }
        let crdKind = crds ? discovery?.kinds.first { $0.fullName == Self.crdName && KubeKindCatalog.isOffered($0) } : nil
        let interval = rediscoveryInterval
        crdWatch = Task { [weak self] in
            if let crdKind {
                var known: Set<String>?
                do {
                    for try await update in client.follow(crdKind) {
                        guard let self, self.selectedName == name, !Task.isCancelled else { return }
                        switch update {
                        case .listed(let table):
                            let names = Set(table.rows.map(\.id.name))
                            if let known {
                                // Listed again (a 410): whatever differs.
                                if known != names { self.crdsChanged(names.symmetricDifference(known)) }
                            } else {
                                // The first list: a CRD discovery didn't have.
                                let served = Set(self.discovery?.kinds.map(\.fullName) ?? [])
                                if !names.isSubset(of: served) { self.crdsChanged(names.subtracting(served)) }
                            }
                            known = names
                        case .changed(let changes, _):
                            self.crdsChanged(Set(changes.map(\.id.name)))
                            for change in changes {
                                if case .deleted(let id) = change { known?.remove(id.name) } else { known?.insert(change.id.name) }
                            }
                        case .bookmark, .retrying, .unlisted: break
                        }
                    }
                    return
                } catch {
                    // Refused (RBAC), or failing: discovery on a timer instead.
                    guard !Task.isCancelled else { return }
                }
            }
            while !Task.isCancelled {
                try? await Task.sleep(for: interval)
                guard let self, !Task.isCancelled, self.selectedName == name else { return }
                self.rediscover(now: true)
            }
        }
    }

    package static let crdName = "customresourcedefinitions.apiextensions.k8s.io"

    /// CRDs added, changed or removed: discovery read again, once a burst.
    private func crdsChanged(_ names: Set<String>) {
        changedCRDs.formUnion(names)
        rediscover(now: false)
    }

    /// Discovery read again for the context shown: at once, or after
    /// `rediscoveryDelay` (a burst of CRD changes is one read).
    package func rediscover(now: Bool = true) {
        guard isShown, let context = selected else { return }
        if !now, rediscovering != nil { return }
        rediscovering?.cancel()
        let delay = now ? Duration.zero : rediscoveryDelay
        let client = makeClient(context)
        let name = context.name
        rediscovering = Task { [weak self] in
            if delay > .zero { try? await Task.sleep(for: delay) }
            guard !Task.isCancelled, let self, self.selectedName == name else { return }
            self.discoveryReads += 1
            do {
                let discovery = try await client.discover()
                guard !Task.isCancelled, self.selectedName == name else { return }
                self.rediscovering = nil
                self.applyDiscovery(discovery, context: name)
            } catch {
                guard !Task.isCancelled, self.selectedName == name else { return }
                self.rediscovering = nil
                self.discoveryProblem = Self.said(error)
                if self.lookedUpAfter404 {
                    self.listState = .failed("\(self.kind.fullName) isn't found (404), and discovery couldn't be read: \(Self.said(error))", nil)
                }
            }
        }
    }

    // MARK: Usage

    /// Where usage is read: the context shown, its namespace, the list's
    /// label selector, and whether discovery says metrics-server is there
    /// (`metrics: none` skips it). Nobody looking, nowhere.
    package func updateMetrics() {
        guard readsMetrics, enabled, let context = selected else {
            metrics.update(nil) { nil }
            prometheus.update(nil, client: { nil }, transport: { _ in nil }, close: { _ in })
            return
        }
        let name = context.name
        let proxies = self.proxies
        prometheus.update(
            KubePrometheusMonitor.Situation(
                context: name, use: KubePrometheusUse.of(context.settings), scope: scope,
                cluster: KubePrometheusMonitor.cluster(of: context)),
            client: { [weak self] in self?.client(for: name) },
            transport: { [weak self] service in
                guard let self, self.enabled, let context = self.contexts.context(named: name) else { return nil }
                return self.prometheusOverride?(context, service) ?? KubePrometheusProxyConnection(proxies: proxies, context: context, service: service)
            },
            close: { name in Task { await proxies.closePrometheus(name) } })
        metrics.update(
            KubeMetricsMonitor.Situation(
                context: name, scope: scope, labels: labelSelector,
                availability: KubeMetricsAvailability.of(discovery, source: context.settings.metrics ?? .auto),
                cluster: KubePrometheusMonitor.cluster(of: context))
        ) { [weak self] in self?.client(for: name) }
    }

    // MARK: The proxy

    private func startPolling() {
        guard polling == nil else { return }
        polling = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                if let name = self.selectedName {
                    let status: KubeProxies.Status
                    if let override = self.statusOverride { status = await override(name) } else { status = await self.proxies.status(of: name) }
                    if self.selectedName == name, status != self.proxyStatus { self.proxyStatus = status }
                }
                try? await Task.sleep(for: self.statusInterval)
            }
        }
    }

    /// What went wrong, in words.
    package nonisolated static func said(_ error: Error) -> String {
        switch error {
        case let problem as KubeProxyProblem: return problem.reason
        case let api as KubeAPIError where api.isForbidden: return "Not allowed: \(api.message)"
        case let api as KubeAPIError: return api.message
        default: return error.localizedDescription
        }
    }
}

extension KubernetesModel.Configuration {
    @MainActor
    package init(_ settings: Settings) {
        self.init(
            enabled: settings.kubernetesEnabled, extraKubeconfigs: settings.kubernetesKubeconfigs, contexts: settings.kubernetesContexts,
            pinned: settings.kubernetesPinnedContexts, proxies: settings.kubernetesProxyConfiguration, agentWrites: settings.kubernetesAgentWrites,
            debugImage: settings.kubernetesDebugImage, favoriteKinds: settings.kubernetesFavoriteKinds)
        contextsNotRead = settings.marksNotRead[SettingsMarks.contexts]
    }
}
