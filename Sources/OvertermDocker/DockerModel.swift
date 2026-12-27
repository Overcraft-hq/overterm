import Combine
import Foundation

/// Docker for the app, one like `DatabaseModel`: whether the engine
/// answers, its containers, and the compose projects and Testcontainers'
/// runs among them, kept current by the engine's events. Images, volumes
/// and networks are read when a list asks for them.
///
/// While nothing shows Docker, only the event stream (idle until something
/// changes) and a list per change run. A list on screen (`show`) adds a
/// slow poll, for what events don't carry ("Up 2 minutes" ageing). An
/// engine that goes away is retried at growing intervals, its runtime asked
/// whether it is starting or stopped while someone is looking.
@MainActor
package final class DockerModel: ObservableObject {
    package static let shared = DockerModel()

    package enum Connection: Equatable, Sendable {
        /// Docker is off in Settings, or this run must not reach the user's.
        case off
        case connecting
        /// The API version both sides speak.
        case running(String)
        /// The engine didn't answer; what was said.
        case down(String)

        package var isRunning: Bool {
            if case .running = self { return true }
            return false
        }
    }

    @Published package private(set) var connection: Connection = .off
    @Published package private(set) var endpoint: DockerEndpoint?
    /// Where a remote engine's published ports are: its host, by the name
    /// ~/.ssh/config gives it for `ssh://`. Nil for an engine on this Mac.
    @Published package private(set) var publishedHost: String?
    @Published package private(set) var runtime: DockerRuntime = .engine
    /// Asked of the runtime while the engine is down and Docker is on screen.
    @Published package private(set) var runtimeStatus: DockerRuntime.Status = .unknown
    @Published package private(set) var info: EngineInfo?
    /// Every container, stopped ones too, by name.
    @Published package private(set) var containers: [ContainerSummary] = []
    @Published package private(set) var projects: [ComposeProject] = []
    /// The containers in no compose project.
    @Published package private(set) var loose: [ContainerSummary] = []
    /// Testcontainers' runs (`Testcontainers`), taken out of `projects` and
    /// `loose` before those are grouped: a test's compose stack (Go's
    /// compose module labels it both ways) is its run's, not a checkout's.
    @Published package private(set) var testcontainers: [TestcontainersSession] = []

    /// What a section lists besides containers, read only while one shows
    /// it (`want`), then kept current by its events.
    package enum Resource: Hashable, Sendable { case images, volumes, networks }
    @Published package private(set) var images: [ImageSummary] = []
    /// From `/system/df`, which says each one's size and users.
    @Published package private(set) var volumes: [VolumeSummary] = []
    @Published package private(set) var networks: [NetworkSummary] = []
    /// What the images, volumes, containers and build cache take.
    @Published package private(set) var diskUsage: DockerDiskUsage?
    private var wanted: [Resource: Int] = [:]
    private var loading: [Resource: Task<Void, Never>] = [:]
    /// Asked for again while a read was on its way: read once more after it.
    private var again: Set<Resource> = []

    /// Each listed event as it comes — what the attention marks read.
    package let events = PassthroughSubject<DockerEvent, Never>()
    /// The containers' events kept, for the Events tabs (DOCK-G10).
    package let eventLog = DockerEventLog()

    /// What its running containers use, while a page's Containers section
    /// shows.
    package lazy var usage = DockerUsageMonitor(docker: self)

    /// Each image's platform, by its id, as its inspect last said: read
    /// only for what shows (`wantPlatform`) or an agent asks about
    /// (`readPlatforms`), once an id till the next image event.
    @Published package private(set) var platforms: [String: DockerPlatform] = [:]
    /// Each container's, by its id, as its image's said when first read
    /// for it — a container's platform never changes, but in the
    /// containerd image store an id is the image's index, and a pull can
    /// add the engine's own platform to it. One that says its own
    /// (`ContainerSummary.ownPlatform`, API 1.48) isn't kept here.
    @Published package private(set) var containerPlatforms: [String: DockerPlatform] = [:]
    /// One more at each burst of image events: what shows an image asks
    /// again (`platformKey`).
    @Published package private(set) var platformEpoch = 0
    /// Asked since the last image event, misses too: not read again till
    /// the next.
    private var platformsAsked: Set<String> = []
    private var platformsWaiting: Set<String> = []
    /// Being read now: an agent asking about one waits for it.
    private var platformsInFlight: Set<String> = []
    /// Read since the last image event: what a container listed meanwhile
    /// is kept to (`pinPlatforms`).
    private var platformsFresh: Set<String> = []
    /// One more at each image event, at once: a read begun before one may
    /// say what an index held then.
    private var imageGeneration = 0
    private var platformsReading: Task<Void, Never>?
    private var platformRefresh: Task<Void, Never>?

    package private(set) var engine: DockerEngine?
    private let resolve: @MainActor () -> DockerEndpoint?
    private let retries: [Duration]
    private let poll: Duration
    private var watching: Task<Void, Never>?
    /// A remote engine's ssh being closed (`closeForward`).
    private var closing: Task<Void, Never>?
    private var reloading: Task<Void, Never>?
    /// An event came while the list was read for the ones before it: the
    /// answer on its way may not have what it says, so it is read once more.
    private var changedMeanwhile = false
    /// Reads of the list so far, and the last one whose answer was taken:
    /// one asked for earlier and answered later says what was.
    private var listsAsked = 0
    private var listTaken = 0
    private var polling: Task<Void, Never>?
    /// The engine whose first list was looked through for helpers a run
    /// before this left (`DockerHelpers.sweep`).
    private weak var sweptHelpers: DockerEngine?
    private var viewers = 0
    /// How many pages and panels are looking — for checks.
    package var viewerCount: Int { viewers }
    private var attempt = 0

    /// - Parameter endpoint: where to look, asked at each (re)connection —
    ///   AppEnvironment's, by default.
    /// - Parameter retries: the waits between attempts while the engine is
    ///   away, the last one repeated.
    package init(
        endpoint: @escaping @MainActor () -> DockerEndpoint? = {
            Settings.shared.dockerEnabled
                ? AppEnvironment.dockerEndpoint(setting: Settings.shared.dockerEndpoint, context: Settings.shared.dockerContext) : nil
        },
        retries: [Duration] = [.seconds(1), .seconds(2), .seconds(5), .seconds(10), .seconds(30)], poll: Duration = .seconds(15)
    ) {
        resolve = endpoint
        self.retries = retries
        self.poll = poll
        // A read-only engine's reason follows the settings (DOCK-G1): read
        // again once a change has landed.
        settingsChange = Settings.shared.objectWillChange.sink { [weak self] _ in
            DispatchQueue.main.async { self?.updateWriteRefusal() }
        }
    }

    /// Each engine's `docker.engines` entry; a test's own in place of the
    /// settings'.
    package var engineSettings: @MainActor () -> [String: DockerEngineSettings] = { Settings.shared.dockerEngines } {
        didSet { updateWriteRefusal() }
    }
    private var settingsChange: AnyCancellable?

    /// The engine refuses writes while its entry says `writable: false`:
    /// the API's own check (`DockerEngine.checkWrite`), under the page's.
    package func updateWriteRefusal() {
        engine?.writeRefusal = engineGuard?.readOnlyReason
    }

    // MARK: Connecting

    /// The engine it is on, or would connect to; nil while Docker is off.
    package var target: DockerEndpoint? { override ?? resolve() }

    /// Whether it watches an engine (or waits to retry one).
    package var isWatching: Bool { watching != nil }

    /// Starts watching the engine, if it isn't already.
    package func start() {
        lookedOnly = false
        begin()
    }

    private func begin() {
        guard watching == nil else { return }
        watching = Task { [weak self] in await self?.watch() }
    }

    /// Who only looks at the list (the Database panel's Found Here), and
    /// whether the engine is watched for them alone.
    private var lookers = 0
    private var lookedOnly = false

    /// Looks at the containers without showing Docker: no poll, and Docker
    /// Desktop asked quietly, never woken. A remote engine's ssh isn't
    /// opened for it: that one is looked at once something else watches it.
    package func look() {
        lookers += 1
        guard watching == nil, let endpoint = override ?? resolve() else { return }
        if case .ssh = endpoint.address { return }
        lookedOnly = true
        begin()
    }

    /// Looked no more: a watch nothing else asked for since ends.
    package func endLook() {
        lookers = max(0, lookers - 1)
        guard lookers == 0, lookedOnly, viewers == 0, wanted.isEmpty else { return }
        lookedOnly = false
        stop()
    }

    /// Stops it: nothing is read, the lists empty; a remote engine's ssh
    /// is closed.
    package func stop() {
        watching?.cancel()
        watching = nil
        reloading?.cancel()
        reloading = nil
        changedMeanwhile = false
        engine = nil
        closeForward()
        connection = .off
        clear()
    }

    /// Now rather than at the next retry: after "Start Docker Desktop",
    /// a context switched, the endpoint setting changed.
    package func reconnect() {
        stop()
        attempt = 0
        begin()
    }

    /// A scenario's own engine (the fake one), in place of the user's.
    private var override: DockerEndpoint?

    package func use(_ endpoint: DockerEndpoint?) {
        override = endpoint
        reconnect()
    }

    private func watch() async {
        // A reconnect's stop closed the forward: done before this one opens
        // its own, or it would close the new one.
        await closing?.value
        while !Task.isCancelled {
            guard let endpoint = override ?? resolve() else {
                closeForward()
                self.endpoint = nil
                connection = .off
                clear()
                return
            }
            if self.endpoint != endpoint {
                closeForward()
                // Another engine's events are not this one's.
                eventLog.clear()
                self.endpoint = endpoint
                publishedHost = endpoint.remoteHost
                if case .ssh(let target) = endpoint.address, let name = await DockerSSHForward.hostName(of: target) { publishedHost = name }
            }
            // Watched in the background only: Docker Desktop's Resource
            // Saver has paused its VM, or it is stopped, and a ping would
            // wake it — its own CLI (the host's side) is asked instead.
            if viewers == 0, attemptQuietly(endpoint) {
                let status = await DockerCLI.status(of: .dockerDesktop, endpoint: endpoint)
                // Someone looking meanwhile reconnected: the new watch has
                // the engine, and this answer is not this one's to act on.
                guard !Task.isCancelled else { return }
                runtimeStatus = status
                if status == .paused || status == .stopped {
                    connection = .down(status == .paused ? "Docker Desktop is resting (Resource Saver)." : "Docker Desktop isn't running.")
                    clear()
                    try? await Task.sleep(for: retries.last ?? .seconds(30))
                    continue
                }
            }
            if !connection.isRunning { connection = .connecting }
            let engine = DockerEngine(endpoint: endpoint)
            do {
                // Bounded: a socket that takes the connection while Docker
                // Desktop's VM is wedged or waking never answered, and the
                // watch stayed on "Connecting…" with no retry.
                guard let version = await DockerUsageMonitor.within(.seconds(10), { try? await engine.ping() }) else {
                    throw DockerError.unreachable("Docker didn't answer within 10 seconds.")
                }
                // Events first, so a change while the list is read is not
                // missed: the stream connects as it is made.
                let events = engine.events()
                self.engine = engine
                updateWriteRefusal()
                info = await DockerUsageMonitor.within(.seconds(10), { try? await engine.info() })
                runtime = DockerRuntime.of(endpoint, operatingSystem: info?.OperatingSystem)
                runtimeStatus = .running
                updateWriteRefusal()
                connection = .running(version)
                attempt = 0
                await reload()
                for resource in wanted.keys { load(resource) }
                for try await event in events {
                    self.events.send(event)
                    eventLog.add(event)
                    switch event.Type {
                    case "image":
                        reloadWanted(.images)
                        imageChanged()
                    case "volume": reloadWanted(.volumes)
                    case "network": reloadWanted(.networks)
                    default: scheduleReload()
                    }
                }
                // Stopped (the stream ends when its task is cancelled), or
                // the engine went away: Docker Desktop quit.
                guard !Task.isCancelled else { return }
                connection = .down("\(runtime.name) stopped answering.")
            } catch is CancellationError {
                return
            } catch {
                guard !Task.isCancelled else { return }
                runtime = DockerRuntime.of(endpoint, operatingSystem: info?.OperatingSystem)
                var refusal: String?
                if case .ssh(let target) = endpoint.address { refusal = await DockerSSHForwards.shared.refusal(target) }
                connection = .down(Self.reason(error, endpoint: endpoint, runtime: runtime, refusal: refusal))
            }
            self.engine = nil
            clear()
            if viewers > 0 {
                let status = await DockerCLI.status(of: runtime, endpoint: endpoint)
                guard !Task.isCancelled else { return }
                runtimeStatus = status
            }
            let wait = retries.isEmpty ? .seconds(30) : retries[min(attempt, retries.count - 1)]
            attempt += 1
            try? await Task.sleep(for: wait)
        }
    }

    /// A remote engine's ssh, closed when it is no longer the engine.
    private func closeForward() {
        guard case .ssh(let target) = endpoint?.address else { return }
        let before = closing
        closing = Task {
            await before?.value
            await DockerSSHForwards.shared.close(target)
        }
    }

    /// A container's published ports, where they are reached from here.
    package func ports(of container: ContainerSummary) -> [PublishedPort] {
        PublishedPort.of(container.Ports ?? [], remoteHost: publishedHost)
    }

    /// Whether to ask Docker Desktop before pinging it: only its own
    /// socket, and only when its CLI is there to ask.
    private func attemptQuietly(_ endpoint: DockerEndpoint) -> Bool {
        DockerRuntime.of(endpoint) == .dockerDesktop && DockerCLI.locate("docker") != nil
    }

    /// What the bar says when the engine doesn't answer. `refusal` is what
    /// a remote host's ssh said of its engine's socket.
    package nonisolated static func reason(_ error: Error, endpoint: DockerEndpoint, runtime: DockerRuntime, refusal: String? = nil) -> String {
        if case .unix(let path) = endpoint.address, !FileManager.default.fileExists(atPath: path) {
            return "\(runtime.name) isn't running — no socket at \(path)."
        }
        if case .ssh(let target) = endpoint.address {
            if let refusal { return "\(target.host)'s engine refused the connection (\(refusal))." }
            if let error = error as? DockerError, error.message.hasPrefix("SSH: ") { return error.message }
        }
        if let error = error as? DockerError, error.status > 0 { return error.message }
        return "\(runtime.name) isn't answering at \(endpoint.host)."
    }

    private func clear() {
        info = nil
        if !images.isEmpty { images = [] }
        if !volumes.isEmpty { volumes = [] }
        if !networks.isEmpty { networks = [] }
        diskUsage = nil
        if !containers.isEmpty { containers = [] }
        if !projects.isEmpty { projects = [] }
        if !loose.isEmpty { loose = [] }
        if !testcontainers.isEmpty { testcontainers = [] }
        platformsReading?.cancel()
        platformsReading = nil
        platformRefresh?.cancel()
        platformRefresh = nil
        platformsAsked = []
        platformsWaiting = []
        platformsInFlight = []
        platformsFresh = []
        if !platforms.isEmpty { platforms = [:] }
        if !containerPlatforms.isEmpty { containerPlatforms = [:] }
        usage.reset()
    }

    // MARK: Reading

    /// The containers again, now.
    package func reload() async {
        guard let engine else { return }
        listsAsked += 1
        let asked = listsAsked
        guard let list = try? await engine.containers(all: true), self.engine === engine, asked > listTaken else { return }
        listTaken = asked
        // What a run before this left, once an engine connects.
        if sweptHelpers !== engine {
            sweptHelpers = engine
            DockerHelpers.sweep(list.filter(\.isHelper), on: engine)
        }
        // Overterm's own helpers are nobody's: not the lists', the panel's,
        // the palette's, an agent's — nor what mounts a volume.
        let sorted = list.filter { !$0.isHelper }.sorted { $0.name < $1.name }
        guard sorted != containers else { return }
        containers = sorted
        pinPlatforms()
        let tests = Testcontainers.sessions(sorted)
        let grouped = ComposeProjects.group(tests.rest)
        if tests.sessions != testcontainers { testcontainers = tests.sessions }
        if grouped.projects != projects { projects = grouped.projects }
        if grouped.loose != loose { loose = grouped.loose }
    }

    /// Events come in bursts (`compose up` makes, starts and checks a dozen
    /// containers): one list for a burst, read soon after it starts — and
    /// once more when another came while it was read.
    private func scheduleReload() {
        guard reloading == nil else {
            changedMeanwhile = true
            return
        }
        reloading = Task { [weak self] in
            repeat {
                try? await Task.sleep(for: .milliseconds(120))
                guard !Task.isCancelled else { return }
                self?.changedMeanwhile = false
                await self?.reload()
                guard !Task.isCancelled else { return }
            } while self?.changedMeanwhile == true
            self?.reloading = nil
        }
    }

    /// Something shows Docker: the slow poll runs until the last `hide`.
    package func show() {
        viewers += 1
        // Waiting out a quiet retry in the background: now someone looks.
        if viewers == 1, watching != nil, !connection.isRunning {
            reconnect()
        } else {
            start()
        }
        guard polling == nil else { return }
        polling = Task { [weak self, poll] in
            while !Task.isCancelled {
                try? await Task.sleep(for: poll)
                guard !Task.isCancelled else { return }
                await self?.reload()
            }
        }
    }

    package func hide() {
        viewers = max(0, viewers - 1)
        guard viewers == 0 else { return }
        polling?.cancel()
        polling = nil
    }

    // MARK: Images, volumes, networks

    /// A section shows it: read now, and again as its events come.
    package func want(_ resource: Resource) {
        wanted[resource, default: 0] += 1
        start()
        load(resource)
    }

    /// Whether a section reads it now (and so after each of its events).
    package func isWanted(_ resource: Resource) -> Bool { wanted[resource] != nil }

    package func unwant(_ resource: Resource) {
        let count = (wanted[resource] ?? 0) - 1
        wanted[resource] = count > 0 ? count : nil
    }

    private func reloadWanted(_ resource: Resource) {
        if wanted[resource] != nil { load(resource) }
        // An image pulled or removed changes what containers say they run.
        if resource == .images { scheduleReload() }
    }

    /// Read it. A read already on its way may have started before what
    /// changed: it is followed by one more, not by one each.
    package func load(_ resource: Resource) {
        guard loading[resource] == nil else {
            again.insert(resource)
            return
        }
        guard let engine else { return }
        loading[resource] = Task { [weak self] in
            defer {
                self?.loading[resource] = nil
                if self?.again.remove(resource) != nil { self?.load(resource) }
            }
            switch resource {
            case .images:
                if let images = try? await engine.images() {
                    self?.images = images.sorted { ($0.tags.first ?? "~" + $0.Id) < ($1.tags.first ?? "~" + $1.Id) }
                }
            case .volumes:
                // `/volumes` says nothing of size or users; `/system/df` does.
                if let usage = try? await engine.diskUsage() {
                    self?.diskUsage = usage
                    self?.volumes = (usage.Volumes ?? []).sorted { ($0.isAnonymous ? 1 : 0, $0.Name) < ($1.isAnonymous ? 1 : 0, $1.Name) }
                }
            case .networks:
                if let networks = try? await engine.networks() {
                    self?.networks = networks.sorted { ($0.isBuiltIn ? 1 : 0, $0.Name) < ($1.isBuiltIn ? 1 : 0, $1.Name) }
                }
            }
        }
    }

    // MARK: Platforms

    /// What the engine runs on: `/info`'s, read once a connection.
    package var enginePlatform: DockerPlatform? { info.flatMap { DockerPlatform(engine: $0.Architecture, os: $0.OSType) } }

    /// What a container runs: what it says itself (API 1.48), what its
    /// image said when first read for it, else what its image says now.
    package func platform(of container: ContainerSummary) -> DockerPlatform? {
        container.ownPlatform ?? containerPlatforms[container.Id] ?? container.ImageID.flatMap { platforms[$0] }
    }

    /// Known for good: nothing needs reading for it again.
    private func settled(_ container: ContainerSummary) -> Bool { container.ownPlatform != nil || containerPlatforms[container.Id] != nil }

    /// What a view asking for an image's platform keys its task by: the
    /// epoch in it asks again after an image event.
    package func platformKey(_ imageID: String?) -> String { "\(imageID ?? "")#\(platformEpoch)" }

    /// A container's: the epoch's only until it is settled.
    package func platformKey(of container: ContainerSummary) -> String { settled(container) ? container.Id : platformKey(container.ImageID) }

    /// A row or a detail shows the container: its image's platform is
    /// read, unless it is settled.
    package func wantPlatform(of container: ContainerSummary) {
        guard !settled(container) else { return }
        wantPlatform(of: container.ImageID)
    }

    /// A row or a detail shows the image: its platform is read, with the
    /// others asked for meanwhile (a screen's rows appear together), unless
    /// it was since the last image event.
    package func wantPlatform(of imageID: String?) {
        guard let id = imageID, !id.isEmpty, engine != nil, enginePlatform != nil, platformsAsked.insert(id).inserted else { return }
        platformsWaiting.insert(id)
        guard platformsReading == nil else { return }
        platformsReading = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(30))
            await self?.readWaitingPlatforms()
        }
    }

    private func readWaitingPlatforms() async {
        while !Task.isCancelled, let engine, !platformsWaiting.isEmpty {
            let ids = platformsWaiting
            platformsWaiting = []
            platformsInFlight.formUnion(ids)
            let generation = imageGeneration
            let found = await engine.platforms(ofImages: ids.sorted())
            // Cancelled: `clear` emptied the sets.
            guard !Task.isCancelled, self.engine === engine else { return }
            platformsInFlight.subtract(ids)
            merge(found, read: ids, generation: generation)
        }
        if !Task.isCancelled { platformsReading = nil }
    }

    /// What was read for `ids`: a miss removes what was known, an image
    /// gone since. The containers made from them are kept to it, unless an
    /// image event came while they were read.
    private func merge(_ found: [String: DockerPlatform], read ids: Set<String>, generation: Int) {
        var next = platforms
        for id in ids { next[id] = found[id] }
        if next != platforms { platforms = next }
        guard generation == imageGeneration else { return }
        platformsFresh.formUnion(ids)
        pinPlatforms()
    }

    /// The containers not yet settled whose image was read since the last
    /// image event: kept to what it said. The gone forgotten.
    private func pinPlatforms() {
        var next = containerPlatforms
        for container in containers where container.ownPlatform == nil && next[container.Id] == nil {
            guard let image = container.ImageID, platformsFresh.contains(image), let platform = platforms[image] else { continue }
            next[container.Id] = platform
        }
        let listed = Set(containers.map(\.Id))
        next = next.filter { listed.contains($0.key) }
        if next != containerPlatforms { containerPlatforms = next }
    }

    /// The platforms of `ids`, read where they weren't since the last image
    /// event — an agent asking waits for them, and for a view's read of
    /// them on its way. Misses aren't asked again till the next event.
    @discardableResult
    package func readPlatforms(of ids: [String]) async -> [String: DockerPlatform] {
        let wanted = Set(ids.filter { !$0.isEmpty })
        guard engine != nil, enginePlatform != nil else { return [:] }
        for id in wanted where platformsAsked.insert(id).inserted { platformsWaiting.insert(id) }
        var awaited: Task<Void, Never>?
        while !platformsWaiting.isDisjoint(with: wanted) || !platformsInFlight.isDisjoint(with: wanted), !Task.isCancelled {
            if platformsReading == nil { platformsReading = Task { [weak self] in await self?.readWaitingPlatforms() } }
            // The same read again: it ended without them (the engine went).
            guard let reading = platformsReading, reading != awaited else { break }
            awaited = reading
            await reading.value
        }
        return platforms.filter { wanted.contains($0.key) }
    }

    /// What `containers` run, read where it isn't settled: an agent waits.
    package func readPlatforms(for containers: [ContainerSummary]) async {
        await readPlatforms(of: containers.filter { !settled($0) }.compactMap(\.ImageID))
    }

    /// An image event: in the containerd image store an id is the image's
    /// index, and a pull can add a platform to it. What was read is no
    /// longer fresh, at once; what shows asks again once a burst (a prune
    /// removes dozens). No epoch when nothing was asked.
    private func imageChanged() {
        let asked = !platforms.isEmpty || !platformsAsked.isEmpty
        imageGeneration += 1
        platformsFresh = []
        // Those waiting are read after it.
        platformsAsked = platformsWaiting
        guard asked, platformRefresh == nil else { return }
        platformRefresh = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled, let self else { return }
            self.platformRefresh = nil
            self.platformEpoch += 1
        }
    }

    /// An image that runs emulated here; nil when it runs natively or
    /// isn't known yet.
    package func emulation(ofImage id: String?) -> DockerEmulation? {
        DockerEmulation(image: id.flatMap { platforms[$0] }, engine: enginePlatform)
    }

    /// A container that runs emulated: by what it runs (`platform(of:)`),
    /// not by what its image's index offers now.
    package func emulation(of container: ContainerSummary) -> DockerEmulation? { DockerEmulation(image: platform(of: container), engine: enginePlatform) }

    /// What uses an image: containers made from it, stopped ones too.
    package func containers(using image: ImageSummary) -> [ContainerSummary] {
        containers.filter { $0.ImageID == image.Id }
    }

    /// What mounts a volume.
    package func containers(mounting volume: VolumeSummary) -> [ContainerSummary] { containers(mountingVolume: volume.Name) }

    package func containers(mountingVolume name: String) -> [ContainerSummary] {
        containers.filter { ($0.Mounts ?? []).contains { $0.Name == name } }
    }

    /// What is on a network, as the list says (a network's own record says
    /// it only for running containers).
    package func containers(on network: NetworkSummary) -> [ContainerSummary] {
        let members = Set((network.Containers ?? [:]).keys)
        return containers.filter { members.contains($0.Id) || $0.networkNames.contains(network.Name) }
    }

    package func container(_ idOrName: String) -> ContainerSummary? {
        containers.first { $0.Id == idOrName || $0.name == idOrName } ?? containers.first { $0.Id.hasPrefix(idOrName) }
    }

    /// The projects a checkout holds — its compose stack.
    package func projects(in checkout: URL) -> [ComposeProject] {
        ComposeProjects.projects(projects, in: FileTreeModel.realPath(checkout))
    }

    // MARK: Acting

    /// An action, then the list at once rather than at the event.
    package func perform(_ action: DockerEngine.ContainerAction, on id: String) async throws {
        guard let engine else { throw DockerError.unreachable("Docker isn't running.") }
        try await engine.perform(action, on: id)
        await reload()
    }

    package func remove(_ id: String, force: Bool = false, volumes: Bool = false) async throws {
        guard let engine else { throw DockerError.unreachable("Docker isn't running.") }
        try await engine.remove(container: id, force: force, volumes: volumes)
        await reload()
    }

    /// Its new name, and the list saying it at once.
    package func rename(_ id: String, to name: String) async throws {
        guard let engine else { throw DockerError.unreachable("Docker isn't running.") }
        try await engine.rename(container: id, to: name)
        await reload()
    }
}
