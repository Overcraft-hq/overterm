import AppKit
import Combine
import Foundation

/// What the Docker page and panel ask the window to do.
package struct DockerActions {
    /// A command typed into a new terminal tab in `folder` (home when nil).
    package var run: (_ command: String, _ folder: URL?) -> Void
    /// Asks — what, why, the button's word — then does it. Replaced after
    /// it was made (a scenario answering for the person), it answers for
    /// the deletes too: `destroy` is dropped with the old one.
    package var confirm: (_ title: String, _ detail: String, _ button: String, _ then: @escaping () -> Void) -> Void {
        didSet { destroy = nil }
    }
    /// The same for what deletes (D-1): the window's says which engine and
    /// leaves Return on Cancel. Unset, `confirm` asks.
    package var destroy: ((_ title: String, _ detail: String, _ button: String, _ then: @escaping () -> Void) -> Void)? = nil

    /// A write on a production engine that takes its name typed (DOCK-G1):
    /// what, why, the button's word, the name; then only once the name
    /// typed matches. `destroys`: Return stays Cancel's until it does.
    /// Unset, `confirmDestroying` asks.
    package var confirmTyped: ((_ title: String, _ detail: String, _ button: String, _ name: String, _ destroys: Bool, _ then: @escaping () -> Void) -> Void)? = nil

    /// Asks before something that deletes: `destroy`, else `confirm`.
    package func confirmDestroying(_ title: String, _ detail: String, _ button: String, _ then: @escaping () -> Void) {
        if let destroy { destroy(title, detail, button, then) } else { confirm(title, detail, button, then) }
    }
    /// A published port, in the browser.
    package var open: (URL) -> Void
    package var copy: (String) -> Void
    /// A revealed secret's value, copied as one of Overterm's secrets
    /// (`PasteboardMarks.writeSecret`): no clipboard history keeps it.
    package var copySecret: (String) -> Void = { _ in }
    /// Settings ▸ Docker.
    package var settings: () -> Void
    /// The page (⌥⌘P), from the panel.
    package var openPage: () -> Void = {}
    /// The page closed, as ⌘W closes it: ⌘W in its Terminal tab.
    package var closePage: () -> Void = {}
    /// A terminal for the detail's Terminal tab, `command` typed into its
    /// shell: the window's surface, a pane's in all but its tab. Nil where
    /// none can be made (a unit test): the page says so.
    package var makeTerminal: (_ command: String) -> TerminalView? = { _ in nil }
    /// A page's live terminal handed to the strip as a tab of its own
    /// (Move to a Tab).
    package var moveTerminalToTab: (TerminalView) -> Void = { _ in }
    /// A container in the right-hand pane, from the panel.
    package var showContainer: (ContainerSummary) -> Void = { _ in }
    /// A compose project in the right-hand pane, from the panel (DOCK-U5).
    package var showProject: (ComposeProject) -> Void = { _ in }
    /// A database container's connection, in the Database panel's form.
    package var openDatabase: (DockerDatabaseGuess.Guess) -> Void = { _ in }
    /// A container's or a volume's file, in the editor — saved back where
    /// it came from.
    package var openFile: (DockerFileSource, String) -> Void = { _, _ in }
    /// A container's or a volume's file, to the Mac.
    package var downloadFile: (DockerFileSource, String) -> Void = { _, _ in }
    /// A tab of the window, brought up.
    package var showTab: (UUID) -> Void = { _ in }
    /// A port's holder on the Activity page (6.12): Listening with the
    /// port selected — its process's row when a pid is known — at the
    /// holding tab's checkout when a tab holds it, else the Mac's; the
    /// port's protocol, its conflict's.
    package var showInActivity: (Int, String, pid_t?, UUID?) -> Void = { _, _, _, _ in }
    /// A file on the Mac, in the editor.
    package var edit: (URL) -> Void = { _ in }
    /// A bind mount's folder on this Mac, in Finder (DOCK-G8).
    package var revealInFinder: (URL) -> Void = { _ in }
    /// The same in the sidebar's Files.
    package var showInFiles: (URL) -> Void = { _ in }
    /// A named volume, on the page's Volumes section.
    package var showVolume: (String) -> Void = { _ in }
    /// A copy made to be read, in the editor; removed when its tab closes.
    package var showCopy: (URL) -> Void = { _ in }
    /// Where to save something: a suggested name, then the place.
    package var pickSave: (String, @escaping (URL) -> Void) -> Void = { _, _ in }
    /// A file to read: then the file.
    package var pickOpen: (@escaping (URL) -> Void) -> Void = { _ in }
    /// Files and folders of the Mac to copy in, several at once: what the
    /// panel says, then them (Copy Here…).
    package var pickFiles: (_ message: String, _ then: @escaping ([URL]) -> Void) -> Void = { _, _ in }
    /// A name asked for: title, what it is for, the first guess, then it.
    package var askName: (String, String, String, @escaping (String) -> Void) -> Void = { _, _, _, _ in }
    /// Asks — what, why, the buttons' words (Cancel is added) — then the
    /// index of the one chosen; nothing when cancelled.
    package var choose: (_ title: String, _ detail: String, _ buttons: [String], _ then: @escaping (Int) -> Void) -> Void = { _, _, _, _ in }
    /// An Up of a checkout's stack through the page (`DockerPageModel.up`):
    /// from the panel, a container's conflict.
    package var composeUp: (ComposeUpTarget, ComposeFreePorts) -> Void = { _, _ in }
    /// Why Up on Free Ports can't help a project here, nil when it can
    /// (`DockerPageModel.freePortsUnavailable`): a conflict's button says it.
    package var freePortsUnavailable: (ComposeProject) -> String? = { _ in nil }
    /// Said in an alert — what, then why: what the page would say, when
    /// the page isn't on screen.
    package var alert: (_ title: String, _ detail: String) -> Void = { _, _ in }
    /// The Ask Agent sheet, on why a container failed or on lines of a log.
    package var askAgent: (DockerAgentQuestion) -> Void = { _ in }

    package init(
        run: @escaping (_ command: String, _ folder: URL?) -> Void, confirm: @escaping (_ title: String, _ detail: String, _ button: String, _ then: @escaping () -> Void) -> Void,
        open: @escaping (URL) -> Void, copy: @escaping (String) -> Void, settings: @escaping () -> Void, openPage: @escaping () -> Void = {},
        showContainer: @escaping (ContainerSummary) -> Void = { _ in }, openDatabase: @escaping (DockerDatabaseGuess.Guess) -> Void = { _ in },
        openFile: @escaping (DockerFileSource, String) -> Void = { _, _ in }, downloadFile: @escaping (DockerFileSource, String) -> Void = { _, _ in }, showTab: @escaping (UUID) -> Void = { _ in },
        showInActivity: @escaping (Int, String, pid_t?, UUID?) -> Void = { _, _, _, _ in }, edit: @escaping (URL) -> Void = { _ in }, showCopy: @escaping (URL) -> Void = { _ in },
        pickSave: @escaping (String, @escaping (URL) -> Void) -> Void = { _, _ in }, pickOpen: @escaping (@escaping (URL) -> Void) -> Void = { _ in },
        pickFiles: @escaping (_ message: String, _ then: @escaping ([URL]) -> Void) -> Void = { _, _ in },
        askName: @escaping (String, String, String, @escaping (String) -> Void) -> Void = { _, _, _, _ in },
        choose: @escaping (_ title: String, _ detail: String, _ buttons: [String], _ then: @escaping (Int) -> Void) -> Void = { _, _, _, _ in },
        composeUp: @escaping (ComposeUpTarget, ComposeFreePorts) -> Void = { _, _ in }, freePortsUnavailable: @escaping (ComposeProject) -> String? = { _ in nil },
        alert: @escaping (_ title: String, _ detail: String) -> Void = { _, _ in }, askAgent: @escaping (DockerAgentQuestion) -> Void = { _ in }
    ) {
        self.run = run
        self.confirm = confirm
        self.open = open
        self.copy = copy
        self.settings = settings
        self.openPage = openPage
        self.showContainer = showContainer
        self.openDatabase = openDatabase
        self.openFile = openFile
        self.downloadFile = downloadFile
        self.showTab = showTab
        self.showInActivity = showInActivity
        self.edit = edit
        self.showCopy = showCopy
        self.pickSave = pickSave
        self.pickOpen = pickOpen
        self.pickFiles = pickFiles
        self.askName = askName
        self.choose = choose
        self.composeUp = composeUp
        self.freePortsUnavailable = freePortsUnavailable
        self.alert = alert
        self.askAgent = askAgent
    }
}

/// One block of the containers list: a compose project with its
/// containers, a Testcontainers run with its, or the containers in none
/// (both nil).
package struct DockerListGroup: Identifiable, Equatable {
    package var project: ComposeProject?
    package var containers: [ContainerSummary]
    /// A project before it runs: its services' rows, since it has no
    /// containers.
    package var services: [ComposeService] = []
    /// A test run's block (`project` nil).
    package var session: TestcontainersSession? = nil

    package var id: String {
        if let session { return DockerPageModel.sessionTag(session.id) }
        return project.map { DockerPageModel.projectTag($0.name) } ?? DockerPageModel.looseTag
    }
}

/// The containers list's order: by name (projects, then the rest), or the
/// busiest first.
package enum DockerListSort: String, CaseIterable, Sendable {
    case name, cpu, memory

    /// The order after a click on `column`'s name in the header: by it,
    /// the busiest first; clicked again, or Name, back by name.
    package func clicked(_ column: DockerListSort) -> DockerListSort { column == self ? .name : column }

    package func value(_ usage: DockerUsage) -> Double {
        switch self {
        case .name: 0
        case .cpu: usage.cpuPercent
        case .memory: Double(usage.memoryBytes)
        }
    }
}

/// A window's Docker page: which section, what the filter says, what is
/// selected, which projects are folded. The containers are the app's
/// (`DockerModel`).
@MainActor
package final class DockerPageModel: ObservableObject {
    package enum Section: String, CaseIterable, Identifiable {
        case containers, images, volumes, networks, builds, models, apple

        package var id: String { rawValue }
        package var title: String { self == .apple ? "Apple Containers" : rawValue.capitalized }
        package var symbol: String {
            switch self {
            case .containers: "shippingbox"
            case .images: "square.stack.3d.down.right"
            case .volumes: "externaldrive"
            case .networks: "point.3.filled.connected.trianglepath.dotted"
            case .builds: "hammer"
            case .models: "cpu"
            case .apple: "apple.logo"
            }
        }

        /// What the model reads for it.
        package var resource: DockerModel.Resource? {
            switch self {
            case .containers: nil
            case .images: .images
            case .volumes: .volumes
            case .networks: .networks
            case .builds, .models, .apple: nil
            }
        }
    }

    @Published package var section: Section = .containers
    /// What each section's filter says (DOCK-U2): typed in one section, it
    /// stays there — another section's list is never emptied by words it
    /// reads otherwise.
    @Published package var filters: [Section: String] = [:]
    /// Images', volumes' and networks' order, by a column's title
    /// (DOCK-U3): nil, the model's — by name, what nobody named last.
    @Published package var imageSort: ResourceSort?
    @Published package var volumeSort: ResourceSort?
    @Published package var networkSort: ResourceSort?
    /// Where the page is, written as it moves (`remember(in:)`).
    package var remembering: AnyCancellable?
    /// The filter of the section on screen.
    package var filter: String {
        get { filters[section] ?? "" }
        set { filters[section] = newValue.isEmpty ? nil : newValue }
    }
    /// Stopped containers hidden.
    @Published package var runningOnly = false
    /// Container ids, `project:<name>` for a project's own row,
    /// `service:<project>/<name>` for a service of one before it runs, and
    /// `testcontainers:<session>` for a test run's row.
    @Published package var selection: Set<String> = []
    /// The blocks folded: a test run's is, the first time it shows
    /// (`folding`).
    @Published package var collapsed: Set<String> = []
    /// The test runs listed so far, by tag: one not seen before is folded.
    private var seenSessions: Set<String> = []
    private var foldingRuns: AnyCancellable?
    /// What the last action said when it failed, until dismissed.
    @Published package var error: String?
    /// Why the last key did nothing — its verb's greyed reason (rule 6 of
    /// docs/vocabulary.md) — until the next key or another selection.
    @Published package private(set) var keySaid: String?
    private var keySaidClearing: AnyCancellable?
    /// Containers (and projects) with an action on its way.
    @Published package var busy: Set<String> = []
    /// `?`: the keys.
    @Published package var cheatSheet = false
    /// `:`: a section by name, then a filter (`ResourceCommandBar`, CON-G4).
    @Published package var command: ResourceCommandBar?
    /// Bumped to put the keyboard in the filter field (`/`).
    @Published package var focusFilter = 0
    /// The other sections' selections: image ids, volume names, network ids.
    @Published package var imageSelection: Set<String> = []
    @Published package var volumeSelection: Set<String> = []
    @Published package var networkSelection: Set<String> = []
    /// Images being pulled, by name: their layers' progress.
    @Published package var pulls: [String: DockerPull] = [:]
    /// Clean Up's sheet, and what it would remove.
    @Published package var cleaning = false
    @Published package var cleanChoice = DockerPrunePlan.Choice()
    /// What Clean Up freed, said once — and what an export or an import
    /// did.
    @Published package var cleaned: String?
    /// An export or import on its way: what it is.
    @Published package var transferring: String?
    /// Builds, as `buildx history` keeps them: read every few seconds
    /// while the section shows, so a build started anywhere is there while
    /// it runs (`watchBuilds`).
    @Published package var builds: [DockerBuildRecord] = []
    @Published package var buildSelection: Set<String> = []
    @Published package var buildsError: String?
    /// The detail's build, followed while it shows: one at a time, made
    /// and closed by `updateBuildStream` alone — never while a view draws.
    @Published package private(set) var buildSession: DockerBuildSession?
    /// A unit test's stub `docker` for builds.
    package var buildsCLIOverride: DockerCLI?
    /// A test's interval between reads of the list; nil is 3 s, 10 s over
    /// ssh, where each read is a connection.
    package var buildPoll: TimeInterval?
    package var buildWatch: Task<Void, Never>?
    /// The section shows where someone can see it: the list is polled. A
    /// read that failed stops the poll; the next that doesn't starts it.
    package var buildsWatched = false
    private var buildStreams: AnyCancellable?
    private var buildsWanting: AnyCancellable?
    /// The running builds selected for the user once, when nothing was:
    /// never again, so it doesn't fight one who moved away.
    package var autoSelected: Set<String> = []
    package var readingBuilds = false
    /// The Run window, open on this.
    @Published package var runSpec: DockerRunSpec?
    /// The Settings sheet, open on this.
    @Published package var containerSettings: DockerContainerSettings?
    /// Docker Model Runner's: where it is, then what it has — nil while
    /// it isn't answering (`loadModels`).
    @Published package var modelsPlace: ModelRunner.Place?
    @Published package var models: ModelRunner.Contents?
    @Published package var modelsError: String?
    @Published package var modelSelection: Set<String> = []
    /// The agents as Docker's MCP Toolkit sees them, read each
    /// time the page shows; nil without the Toolkit.
    @Published package var mcpClients: [MCPToolkitClient]?
    /// Whether `docker scout` is there, for the images' menu.
    package lazy var hasScout = DockerCLI.hasPlugin("scout")
    /// What each project's files say, by its name (`ComposeFacts`): read
    /// when something on screen draws its verbs, again when its files
    /// change (`DockerPageModel+Compose`).
    @Published package var composeFacts: [String: ComposeFacts] = [:]
    /// The reads on their way, by project name, with the files' stamp each
    /// was asked for.
    package var composeFactReads: [String: (stamp: ComposeFacts.Stamp, task: Task<ComposeFacts?, Never>)] = [:]
    /// Up With Profiles…, open on this.
    @Published package var profileChoice: ComposeProfileChoice?
    /// The profiles last ticked for each project, this run only.
    package var lastProfiles: [String: Set<String>] = [:]
    /// The checkouts whose stacks run on ports of their own.
    package let ports: ComposePortStore
    /// What `docker compose version --short` said, once it has.
    package var composeVersion: String?
    /// The containers list's order, this window's, this run's.
    @Published package var sort: DockerListSort = .name
    /// The monitor's values (`DockerModel.usage`), while this page's
    /// Containers section shows — empty otherwise, so a hidden page in
    /// another window draws nothing again for them.
    @Published package private(set) var usage: [String: DockerUsage] = [:]
    private var wantsUsage = false
    private var usageFeed: AnyCancellable?

    package let docker: DockerModel
    /// Apple's `container`, the Apple Containers section's: the app's.
    package let apple: AppleContainerModel
    /// What the section shows: containers, images or volumes.
    @Published package var appleTab: AppleContainerModel.Part = .containers
    /// Its selections: container ids, image ids, volume names.
    @Published package var appleSelection: Set<String> = []
    @Published package var appleImageSelection: Set<String> = []
    @Published package var appleVolumeSelection: Set<String> = []
    /// The selected container's tab.
    @Published package var appleDetailTab: AppleContainerTab = .overview
    /// The selected container's Logs, followed while they show.
    package var appleSession: AppleContainerSession?
    /// What the section holds the model to (`AppleContainerModel.want`).
    package var appleWanted: AppleContainerModel.Part?
    private var appleWanting: AnyCancellable?
    private var appleStreams: AnyCancellable?
    /// What the registries said of the images (Check for Updates): the
    /// app's, for the app's engine.
    package let updates: DockerImageUpdates
    /// What Docker Scout found in the images the user scanned: the app's,
    /// for the app's engine.
    package let scans: DockerScoutScans
    /// An image's detail's tab, kept from one image to the next.
    @Published package var imageTab: DockerImageTab = .overview
    /// What its Vulnerabilities tab lists, kept from one image to the next.
    @Published package var scoutFilter = DockerScoutFilter()

    /// The containers' shells in their detail's Terminal tab: this
    /// window's, kept while it lives (`DockerTerminals`).
    package let terminals = DockerTerminals()
    private var terminalPruning: AnyCancellable?

    private var streams: AnyCancellable?
    private var volumeStreams: AnyCancellable?
    private var wanting: AnyCancellable?
    private var usageWanting: AnyCancellable?
    private var showing: AnyCancellable?
    /// The resource this page holds the model to (`DockerModel.want`).
    private var wanted: DockerModel.Resource?

    /// `updates`, `scans`: the app's for the app's engine; another
    /// engine's (a test's) gets its own, which asks no registry and runs
    /// no Scout.
    package init(
        docker: DockerModel = .shared, ports: ComposePortStore = .shared, updates: DockerImageUpdates? = nil, scans: DockerScoutScans? = nil,
        apple: AppleContainerModel = .shared
    ) {
        self.docker = docker
        self.apple = apple
        self.ports = ports
        self.updates = updates ?? (docker === DockerModel.shared ? .shared : DockerImageUpdates(docker: docker, cli: { _ in nil }))
        self.scans = scans ?? (docker === DockerModel.shared ? .shared : DockerScoutScans())
        // A section on screen is read, and kept current, while it shows.
        wanting = $section.combineLatest($visible)
            .sink { [weak self] section, visible in
                DispatchQueue.main.async {
                    self?.want(visible ? section.resource : nil)
                    if visible, section == .models { self?.loadModels() }
                }
            }
        // The list's CPU and memory: only while someone can see them.
        usageWanting = $section.combineLatest($visible, $windowVisible)
            .sink { [weak self] section, visible, windowVisible in
                DispatchQueue.main.async { self?.wantUsage(visible && windowVisible && section == .containers) }
            }
        showing = $visible.removeDuplicates().filter { $0 }
            .sink { [weak self] _ in
                DispatchQueue.main.async {
                    self?.loadMCPToolkit()
                    // Installed while the app ran: its section shows now.
                    self?.apple.relocate()
                }
            }
        // Apple's lists are read while their section shows.
        appleWanting = Publishers.CombineLatest3($section, $visible, $appleTab)
            .sink { [weak self] section, visible, tab in
                DispatchQueue.main.async { self?.wantApple(visible && section == .apple ? tab : nil) }
            }
        // The selected container's Logs: followed while they show, afresh
        // when it starts again.
        appleStreams = Publishers.CombineLatest4($appleSelection, $appleDetailTab, $visible, $showDetail)
            .combineLatest($section, apple.$containers.map { $0.map { "\($0.id) \($0.state.rawValue)" } }.removeDuplicates())
            // Images or Volumes shown, the Logs aren't: their follower stops.
            .combineLatest($appleTab)
            .sink { [weak self] _ in
                // @Published fires before the values land.
                DispatchQueue.main.async { self?.updateAppleStream() }
            }
        // A key's reason is about the selection it was pressed on.
        keySaidClearing = $selection.dropFirst().sink { [weak self] _ in self?.keySaid = nil }
        // The detail's streams follow what it shows and whether it shows.
        streams = Publishers.CombineLatest4($selection, $detailTab, $visible, $showDetail)
            .combineLatest($projectTab)
            .sink { [weak self] _ in
                // @Published fires before the values land.
                DispatchQueue.main.async { self?.updateStreams() }
            }
        // Builds' list, read every few seconds: only while someone can see
        // it — not under another app's window, nor minimized.
        buildsWanting = $section.combineLatest($visible, $windowVisible)
            .sink { [weak self] section, visible, windowVisible in
                DispatchQueue.main.async { self?.watchBuilds(visible && windowVisible && section == .builds) }
            }
        // The build the detail shows is followed while it shows — not while
        // an error stands in for the list and the detail.
        buildStreams = Publishers.CombineLatest4($buildSelection, $section, $visible, $showDetail)
            .combineLatest($builds.map { $0.map(\.id) }.removeDuplicates(), $buildsError.map { $0 == nil }.removeDuplicates())
            .sink { [weak self] _ in
                // @Published fires before the values land.
                DispatchQueue.main.async { self?.updateBuildStream() }
            }
        // A volume's Files tab: its helper runs only while the tab shows —
        // and its volume is listed, as the detail is drawn only then.
        volumeStreams = Publishers.CombineLatest4($volumeSelection, $volumeTab, $visible, $showDetail)
            .combineLatest($section, docker.$volumes.map { $0.map(\.Name) }.removeDuplicates())
            .sink { [weak self] _ in
                // @Published fires before the values land.
                DispatchQueue.main.async { self?.updateVolumeFiles() }
            }
        // A test run folded as it first shows: at once, with the emitted
        // runs (@Published fires before they land) — a turn later, it
        // would show unfolded for a frame.
        foldingRuns = docker.$testcontainers.sink { [weak self] sessions in
            guard let self else { return }
            let (collapsed, seen) = Self.folding(self.collapsed, seen: self.seenSessions, sessions: sessions)
            self.seenSessions = seen
            if collapsed != self.collapsed { self.collapsed = collapsed }
        }
        // An ended shell whose container is gone has nothing to open again.
        // The emitted list: @Published fires before it lands.
        terminalPruning = docker.$containers.sink { [weak self] containers in
            self?.terminals.prune(listed: Set(containers.map(\.Id)))
        }
    }

    /// The folds after a list of runs: one not seen before folded, one gone
    /// forgotten, one the user unfolded left so; projects' untouched. Pure.
    package nonisolated static func folding(
        _ collapsed: Set<String>, seen: Set<String>, sessions: [TestcontainersSession]
    ) -> (collapsed: Set<String>, seen: Set<String>) {
        let tags = Set(sessions.map { sessionTag($0.id) })
        var collapsed = collapsed
        collapsed.formUnion(tags.subtracting(seen))
        collapsed.subtract(seen.subtracting(tags))
        return (collapsed, tags)
    }

    private func want(_ resource: DockerModel.Resource?) {
        guard resource != wanted else { return }
        if let wanted { docker.unwant(wanted) }
        wanted = resource
        if let resource { docker.want(resource) }
        // Their sizes on the left, whichever section shows.
        if visible, docker.diskUsage == nil { docker.load(.volumes) }
    }

    /// The list's CPU and memory, read while its section shows.
    private func wantUsage(_ wants: Bool) {
        guard wants != wantsUsage else { return }
        wantsUsage = wants
        if wants {
            docker.usage.want()
            // The emitted value: @Published fires before it lands.
            usageFeed = docker.usage.$byContainer.sink { [weak self] in self?.usage = $0 }
        } else {
            usageFeed = nil
            docker.usage.unwant()
            if !usage.isEmpty { usage = [:] }
        }
    }

    /// Its window closes: everything it reads stops now, not at the sinks'
    /// next turn of the run loop, which may find the page gone — and the
    /// monitor wanted for good.
    package func close() {
        visible = false
        want(nil)
        wantUsage(false)
        updateStreams()
        closeVolumeFiles()
        watchBuilds(false)
        updateBuildStream()
        wantApple(nil)
        updateAppleStream()
    }

    /// What a container uses now, while it runs or is paused.
    package func usage(of container: ContainerSummary) -> DockerUsage? { container.state.hasStats ? usage[container.Id] : nil }

    /// A block's: its containers' added up.
    package func usage(of group: DockerListGroup) -> DockerUsage? { DockerUsage.sum(group.containers.compactMap { usage(of: $0) }) }

    package func updateStreams() {
        if let project = detailedProject {
            projectSession(for: project.name).follow(shown: visible && showDetail && projectTab == .logs)
        } else {
            projectSession?.close()
            projectSession = nil
        }
        guard let container = detailed else {
            session?.close()
            session = nil
            return
        }
        session(for: container.Id).follow(detailTab, shown: visible && showDetail)
    }

    /// The one project the detail shows: the selection, if it is one (or
    /// a service of one before it runs).
    package var detailedProject: ComposeProject? {
        guard selection.count == 1, let tag = selection.first, let name = Self.project(of: tag) ?? Self.service(of: tag)?.project else { return nil }
        return project(named: name)
    }

    /// The window's: the selected tab's checkout's compose project before
    /// it runs, which the panel shows too.
    package var checkoutCompose: ComposeFileModel?

    /// That project, listed among the others until one of its name exists —
    /// from this checkout or another folder: the list has one row a name —
    /// or one made from its files under another name.
    package var planned: ComposeProject? {
        guard let plan = checkoutCompose?.project, !docker.projects.contains(where: { ComposeProjects.replaces($0, plan) }) else { return nil }
        return plan
    }

    /// Nothing for the list to show: no container, and no project before it
    /// runs that it would list (Running only leaves that out).
    package var isEmpty: Bool { docker.containers.isEmpty && (planned == nil || runningOnly) }

    /// A project by name: the labels' one, else the one before it runs.
    package func project(named name: String) -> ComposeProject? {
        docker.projects.first { $0.name == name } ?? planned.flatMap { $0.name == name ? $0 : nil }
    }

    /// The project detail's session: one at a time.
    package private(set) var projectSession: ProjectSession?

    package func projectSession(for name: String) -> ProjectSession {
        if let projectSession, projectSession.name == name { return projectSession }
        projectSession?.close()
        let made = ProjectSession(name: name, docker: docker)
        projectSession = made
        return made
    }

    package nonisolated static let looseTag = "loose"
    package nonisolated static func projectTag(_ name: String) -> String { "project:" + name }
    package nonisolated static func project(of tag: String) -> String? { tag.hasPrefix("project:") ? String(tag.dropFirst("project:".count)) : nil }
    /// A service row of a project before it runs.
    package nonisolated static func serviceTag(_ service: ComposeService) -> String { "service:" + service.id }
    package nonisolated static func service(of tag: String) -> (project: String, service: String)? {
        guard tag.hasPrefix("service:") else { return nil }
        let id = tag.dropFirst("service:".count)
        guard let slash = id.firstIndex(of: "/") else { return nil }
        return (String(id[..<slash]), String(id[id.index(after: slash)...]))
    }
    /// A Testcontainers run's row, by its session ("" for those in none).
    package nonisolated static func sessionTag(_ id: String) -> String { "testcontainers:" + id }
    package nonisolated static func session(of tag: String) -> String? {
        tag.hasPrefix("testcontainers:") ? String(tag.dropFirst("testcontainers:".count)) : nil
    }

    /// The window's, set when it makes the page.
    package var actions: DockerActions?
    /// What the banner offers beside what it says, while it says `text`:
    /// the next step of a container that opens in no database.
    @Published package var errorSteps: (text: String, steps: [ResourceStateAction]) = ("", [])
    /// Export List as CSV…'s write: the window's save panel, or a test
    /// run's own folder (`TerminalWindowController.saveListFile`).
    package var saveList: ((String, String) -> Void)?
    /// Why the last export wrote no file; nil once one is written.
    package var exportProblem: String?
    /// The selected container's detail beside the list (Space).
    @Published package var showDetail = true
    /// Its tab, kept from one container to the next.
    @Published package var detailTab: ContainerTab = .overview
    /// A project's detail's tab.
    @Published package var projectTab: ProjectDetailView.Tab = .logs
    /// How a container's or a project's log shows — wrap, timestamps,
    /// newest first, the search as a regular expression or marking —
    /// kept for the window (DOCK-U1).
    @Published package var logOptions = LogViewOptions()
    /// Bumped to give a detail's log filter the keyboard (⌘F there).
    @Published package var focusLogFilter = 0
    /// Whether the page is on screen (the window says): a hidden page's
    /// detail reads no logs and no stats.
    @Published package var visible = false
    /// Whether its window is on screen at all — not under another app's,
    /// minimized or hidden (its occlusion, which the window says). The
    /// list's CPU and memory heed it: read every few seconds, they aren't
    /// read for nobody.
    @Published package var windowVisible = true

    /// The list as shown: projects first, by name, then the rest, then
    /// Testcontainers' runs, newest first; the filter applied; a block kept
    /// while any of its containers matches. `planned`, the checkout's
    /// project before it runs, is among them until one of its name exists;
    /// nothing of it runs, so Running only leaves it out. By CPU or memory,
    /// the busiest first (`sorted`).
    package nonisolated static func groups(
        projects: [ComposeProject], planned: ComposeProject? = nil, loose: [ContainerSummary], sessions: [TestcontainersSession] = [],
        filter: DockerFilter, runningOnly: Bool, sort: DockerListSort = .name, usage: [String: DockerUsage] = [:]
    ) -> [DockerListGroup] {
        func shown(_ containers: [ContainerSummary]) -> [ContainerSummary] {
            containers.filter { (!runningOnly || $0.state.isUp) && filter.matches($0) }
        }
        var groups = projects.compactMap { project -> DockerListGroup? in
            let containers = shown(project.services.flatMap(\.containers))
            return containers.isEmpty ? nil : DockerListGroup(project: project, containers: containers)
        }
        if let planned, !runningOnly, !projects.contains(where: { ComposeProjects.replaces($0, planned) }) {
            let services = planned.services.filter(filter.matches)
            if !services.isEmpty {
                let at = groups.firstIndex { ($0.project?.name ?? "") > planned.name } ?? groups.count
                groups.insert(DockerListGroup(project: planned, containers: [], services: services), at: at)
            }
        }
        let rest = shown(loose)
        if !rest.isEmpty { groups.append(DockerListGroup(project: nil, containers: rest)) }
        for session in sessions {
            let containers = shown(session.containers)
            if !containers.isEmpty { groups.append(DockerListGroup(project: nil, containers: containers, session: session)) }
        }
        return sort == .name ? groups : sorted(groups, by: sort, usage: usage)
    }

    /// The busiest first: each block's containers by what they use, those
    /// with nothing read (stopped, or not read yet) after them in the order
    /// they came; then the blocks by what theirs add up to — "Other
    /// containers" among them like any project.
    package nonisolated static func sorted(_ groups: [DockerListGroup], by sort: DockerListSort, usage: [String: DockerUsage]) -> [DockerListGroup] {
        func value(_ container: ContainerSummary) -> Double? { container.state.hasStats ? usage[container.Id].map(sort.value) : nil }
        let ordered = groups.map { group -> (group: DockerListGroup, total: Double) in
            var group = group
            let values = group.containers.map(value)
            group.containers = zip(group.containers, values).enumerated()
                .sorted { a, b in
                    switch (a.element.1, b.element.1) {
                    case (let x?, let y?) where x != y: x > y
                    case (.some, nil): true
                    case (nil, .some): false
                    default: a.offset < b.offset
                    }
                }
                .map { $0.element.0 }
            return (group, values.compactMap { $0 }.reduce(0, +))
        }
        return ordered.enumerated()
            .sorted { a, b in a.element.total != b.element.total ? a.element.total > b.element.total : a.offset < b.offset }
            .map { $0.element.group }
    }

    package var groups: [DockerListGroup] {
        Self.groups(
            projects: docker.projects, planned: planned, loose: docker.loose, sessions: docker.testcontainers,
            // The containers' own filter, whichever section shows: `filter` is the shown one's.
            filter: DockerFilter(filters[.containers] ?? ""),
            runningOnly: runningOnly, sort: sort, usage: usage)
    }

    /// The images as listed: their section's filter, their order.
    package var imageRows: [DockerImageTableRow] {
        DockerResourceLists.images(docker.images, users: { docker.containers(using: $0) }, filter: DockerFilter(filters[.images] ?? ""), sort: imageSort)
    }

    package var volumeRows: [DockerVolumeTableRow] {
        DockerResourceLists.volumes(
            docker.volumes, users: { docker.containers(mounting: $0) }, filter: DockerFilter(filters[.volumes] ?? ""), sort: volumeSort)
    }

    package var networkRows: [DockerNetworkTableRow] {
        DockerResourceLists.networks(
            docker.networks, members: { docker.containers(on: $0) }, filter: DockerFilter(filters[.networks] ?? ""), sort: networkSort)
    }

    /// The rows as the keyboard walks them: a project's row, then its
    /// containers unless folded.
    package var rows: [String] {
        groups.flatMap { group in
            [group.id] + (collapsed.contains(group.id) ? [] : group.containers.map(\.Id) + group.services.map(Self.serviceTag))
        }
    }

    /// The containers the selection means: a project's row stands for all
    /// of its containers, a test run's for its own — not Ryuk, which still
    /// removes them when the run ends.
    package var selectedContainers: [ContainerSummary] {
        var seen = Set<String>()
        var result: [ContainerSummary] = []
        for tag in selection {
            let members: [ContainerSummary] =
                if let name = Self.project(of: tag) {
                    docker.projects.first { $0.name == name }?.containers.filter { !$0.isOneOff } ?? []
                } else if Self.service(of: tag) != nil {
                    []
                } else if let id = Self.session(of: tag) {
                    docker.testcontainers.first { $0.id == id }?.members ?? []
                } else if tag == Self.looseTag {
                    docker.loose
                } else {
                    docker.container(tag).map { [$0] } ?? []
                }
            for container in members where seen.insert(container.Id).inserted { result.append(container) }
        }
        return result.sorted { $0.name < $1.name }
    }

    /// The one container the detail shows: the selection, if it is one.
    package var detailed: ContainerSummary? {
        guard selection.count == 1, let tag = selection.first, Self.project(of: tag) == nil, Self.service(of: tag) == nil, Self.session(of: tag) == nil
        else { return nil }
        return docker.container(tag)
    }

    /// The one test run the detail shows: the selection, if it is its row.
    package var detailedSession: TestcontainersSession? {
        guard selection.count == 1, let tag = selection.first, let id = Self.session(of: tag) else { return nil }
        return docker.testcontainers.first { $0.id == id }
    }

    /// The project the selection is in, when it is all in one.
    package var selectedProject: ComposeProject? {
        let names = Set(
            selection.compactMap { tag in Self.project(of: tag) ?? Self.service(of: tag)?.project ?? docker.container(tag)?.composeProject })
        guard names.count == 1, let name = names.first else { return nil }
        return project(named: name)
    }

    /// The detail's session: one at a time, the last one closed.
    package private(set) var session: ContainerSession?

    /// A volume's detail's tab, kept from one volume to the next.
    @Published package var volumeTab: VolumeTab = .overview
    /// The selected volume's Files tab: one at a time, the last one closed.
    /// Made and followed by `updateVolumeFiles` alone — the view only
    /// reads it, so none is made that nothing shows.
    @Published package private(set) var volumeFiles: VolumeFilesSession?
    /// Volumes being removed (Remove, Clean Up): their Files tab makes no
    /// helper meanwhile, which would hold them again.
    package var removingVolumes: Set<String> = []

    private func volumeFiles(for name: String) -> VolumeFilesSession {
        if let volumeFiles, volumeFiles.volume == name { return volumeFiles }
        volumeFiles?.close()
        let made = VolumeFilesSession(volume: name, docker: docker)
        volumeFiles = made
        return made
    }

    /// The session gone: its helper's removal, for a caller that must wait
    /// till the volume is free.
    @discardableResult
    package func closeVolumeFiles() -> Task<Void, Never>? {
        guard let volumeFiles else { return nil }
        self.volumeFiles = nil
        return volumeFiles.close()
    }

    /// Its helper runs while the Files tab is on screen; hidden, the
    /// session keeps its folder for when it shows again. Another volume,
    /// or another section, forgets it. A volume the list no longer has
    /// (pruned, removed in a terminal) shows no detail, so no helper:
    /// bound by its name, one would make the volume again.
    package func updateVolumeFiles() {
        guard section == .volumes, volumeSelection.count == 1, let name = volumeSelection.first else {
            closeVolumeFiles()
            return
        }
        let listed = docker.volumes.contains { $0.Name == name } && !removingVolumes.contains(name)
        if visible && showDetail && volumeTab == .files && listed {
            volumeFiles(for: name).follow(shown: true)
        } else if let volumeFiles, volumeFiles.volume == name {
            volumeFiles.follow(shown: false)
        } else {
            closeVolumeFiles()
        }
    }

    /// Browse Files: the page on the volume's Files tab.
    package func browseFiles(of volume: VolumeSummary) {
        if !visible { actions?.openPage() }
        section = .volumes
        volumeSelection = [volume.Name]
        showDetail = true
        volumeTab = .files
    }

    /// The one build the detail shows: the selection, if it is one.
    package var detailedBuild: DockerBuildRecord? {
        guard buildSelection.count == 1, let id = buildSelection.first else { return nil }
        return builds.first { $0.id == id }
    }

    /// The detail's session: one at a time, the last one closed. A build
    /// that ends has the list read again, for its record's end.
    private func makeBuildSession(for build: DockerBuildRecord) -> DockerBuildSession {
        if let buildSession, buildSession.ref == build.shortRef { return buildSession }
        buildSession?.close()
        let made = DockerBuildSession(ref: build.shortRef, cli: buildsCLI, running: build.running)
        made.onEnd = { [weak self] in self?.loadBuilds() }
        buildSession = made
        return made
    }

    /// The detailed build is followed while the page, its section and the
    /// detail all show — an error stands in for the detail when the list
    /// couldn't be read; another build, or none, closes the last.
    package func updateBuildStream() {
        guard let build = detailedBuild else {
            buildSession?.close()
            buildSession = nil
            return
        }
        makeBuildSession(for: build).follow(shown: visible && showDetail && section == .builds && buildsError == nil)
    }

    package func session(for id: String) -> ContainerSession {
        if let session, session.id == id { return session }
        session?.close()
        let made = ContainerSession(id: id, docker: docker, shown: visible && showDetail)
        session = made
        return made
    }

    /// Bumped when the page comes up, to give the list the keyboard.
    @Published package var focusList = 0

    package func toggleFold(_ tag: String) {
        if collapsed.contains(tag) { collapsed.remove(tag) } else { collapsed.insert(tag) }
    }

    // MARK: Acting

    /// Start the stopped ones, stop the running ones — what `s` does.
    package func startOrStop() {
        let containers = selectedContainers
        guard !containers.isEmpty else { return }
        let action: DockerEngine.ContainerAction = containers.contains { $0.state.isUp } ? .stop : .start
        act(action, on: containers)
    }

    package func restart() { act(.restart, on: selectedContainers) }

    /// What is wrong with it (`DockerAttention.trouble`): its summary, and
    /// the inspect already read — given, or the detail's own. Nothing is
    /// read for it.
    package func trouble(of container: ContainerSummary, detail: ContainerDetail? = nil) -> DockerAttention.Trouble? {
        let known = [detail, session?.detail].first { $0?.Id == container.Id } ?? nil
        return DockerAttention.trouble(of: container, detail: known)
    }

    /// Ask Why: the window reads it, then opens the sheet.
    package func askWhy(_ container: ContainerSummary) { actions?.askAgent(.failure(container)) }

    /// `a`, and ⌘L while the page shows: the first selected container that
    /// failed. False when none did.
    package func askWhySelected() -> Bool {
        if section == .builds, let build = builds.first(where: { buildSelection.contains($0.id) }), let session = buildSession,
            session.ref == build.shortRef, session.secretsKnown, DockerBuildBrief.failed(build, progress: session.progress, detail: session.detail)
        {
            askWhy(build, session: session)
            return true
        }
        guard section == .containers, let failed = selectedContainers.first(where: { trouble(of: $0) != nil }) else { return false }
        askWhy(failed)
        return true
    }

    // MARK: The command bar

    /// The sections `:` names: those the sidebar lists.
    package var commandSections: [ResourceCommandBar.Section] {
        Section.allCases.filter { $0 != .apple || apple.isInstalled }.map {
            ResourceCommandBar.Section(name: $0.rawValue, title: $0.title, aliases: [])
        }
    }

    /// `:`: the bar over the page.
    package func openCommand() {
        cheatSheet = false
        command = ResourceCommandBar(sections: commandSections)
    }

    /// Esc: closed, the list has the keyboard again.
    package func closeCommand() {
        command = nil
        focusList += 1
    }

    /// ↩: the section and the filter the bar says; when it names no
    /// section, why, the bar left open.
    package func runCommand() {
        guard var bar = command else { return }
        guard let said = bar.command() else {
            command = bar
            return
        }
        if let name = said.section, let section = Section(rawValue: name) { self.section = section }
        if let filter = said.filter { self.filter = filter }
        closeCommand()
    }

    package func pauseOrUnpause() {
        let containers = selectedContainers.filter { $0.state == .running || $0.state == .paused }
        guard !containers.isEmpty else { return }
        act(containers.allSatisfy { $0.state == .paused } ? .unpause : .pause, on: containers)
    }

    /// A verb on containers: asked first where the engine's class says
    /// (`guardedAct`), then through the engine.
    package func act(_ action: DockerEngine.ContainerAction, on containers: [ContainerSummary]) {
        guardedAct(action, on: containers) { [weak self] action in self?.actNow(action, on: containers) }
    }

    private func actNow(_ action: DockerEngine.ContainerAction, on containers: [ContainerSummary]) {
        for container in containers {
            busy.insert(container.Id)
            Task {
                defer { self.busy.remove(container.Id) }
                do {
                    try await docker.perform(action, on: container.Id)
                } catch {
                    self.error = "\(action.rawValue.capitalized) \(container.name): \(error.localizedDescription)"
                }
            }
        }
    }

    // MARK: Keys

    /// A key typed while the list has the keyboard (DockerKey, read by
    /// `ResourceKey.press`). Whether it meant something; anything else goes
    /// on to the list.
    @discardableResult
    package func press(_ characters: String) -> Bool {
        guard let press = DockerKey.press(characters, sheetShowing: cheatSheet) else { return false }
        keySaid = nil
        let key: DockerKey
        switch press {
        case .closeSheet:
            cheatSheet = false
            return true
        case .section(let section):
            // Its section is listed only while the tool is there.
            guard section != .apple || apple.isInstalled else { return false }
            self.section = section
            return true
        case .filter:
            focusFilter += 1
            return true
        case .help:
            cheatSheet = true
            return true
        case .key(let pressed): key = pressed
        }
        switch key {
        case .command:
            openCommand()
            return true
        case .closeDetail:
            // Esc: the detail goes; with none, the key is the list's.
            guard showDetail else { return false }
            showDetail = false
            return true
        case _ where section == .apple:
            return pressApple(key)
        case .cleanUp:
            if !refusedReadOnly("Clean Up") { cleaning = true }
            return true
        case .run where section == .models:
            for model in selectedModels.prefix(1) { runModel(model) }
            return true
        case .run:
            if refusedReadOnly("Run") { return true }
            let image = section == .images ? docker.images.first { imageSelection.contains($0.Id) }?.tags.first : detailed?.Image
            runSpec = DockerRunSpec(image: image ?? "")
            return true
        default: break
        }
        guard section == .containers else { return pressInList(key) }
        let selected = selectedContainers
        let endpoint = docker.endpoint
        switch key {
        case .details, .logs:
            showDetail = true
            detailTab = .logs
        case .inspect:
            showDetail = true
            detailTab = .inspect
        case .files:
            showDetail = true
            detailTab = .files
        case .toggleDetail: showDetail.toggle()
        case .startStop: startOrStop()
        case .restart: restart()
        case .askAgent: if !askWhySelected() { return refuse(key, among: selected) }
        case .pause:
            guard selected.contains(where: { $0.state == .running || $0.state == .paused }) else { return refuse(key, among: selected) }
            pauseOrUnpause()
        case .followLogs:
            for container in selected.prefix(4) { actions?.run(DockerCommands.followLogs(of: container, endpoint: endpoint), nil) }
        case .shell:
            // In the detail's Terminal tab: the first running one's, or a
            // shell still open there.
            let open = selected.first { terminals.terminal(for: $0.Id)?.ended == false }
            guard let container = open ?? selected.first(where: { $0.state == .running }) else { return refuse(key, among: selected) }
            openShellHere(container)
        case .debugShell:
            guard let container = selected.first(where: { $0.state == .running }) else { return refuse(key, among: selected) }
            guardedExec(container, "Open a debug shell") { [weak self] in
                self?.actions?.run(DockerCommands.debugShell(beside: container, image: Settings.shared.dockerDebugImage, endpoint: endpoint), nil)
            }
        case .client:
            let client = selected.first { $0.state == .running && (clientKind(of: $0) != nil || DockerClient.listsImageByID($0)) }
            guard let client else { return refuse(key, among: selected) }
            guardedExec(client, "Open its client") { [weak self] in self?.openClient(client) }
        case .open:
            guard let url = selected.compactMap({ docker.ports(of: $0).first?.url }).first else { return refuse(key, among: selected) }
            actions?.open(url)
        case .database:
            guard let container = selected.first, Settings.shared.databaseEnabled else { return refuse(key, among: selected) }
            openInDatabase(container)
        case .vulnerabilities:
            // Its image's tab, as it stands: nothing is scanned for a key.
            if let id = selected.compactMap(\.ImageID).first(where: { !$0.isEmpty }) {
                section = .images
                imageSelection = [id]
                showDetail = true
                imageTab = .vulnerabilities
            }
        case .settings:
            // As its verb: not for one Docker is removing.
            guard let container = detailed ?? selected.first, let verb = verbs(for: container).first(where: { $0.key == DockerKey.settings.key }),
                verb.unavailable == nil
            else { return refuse(key, among: (detailed ?? selected.first).map { [$0] } ?? []) }
            verb.perform()
        case .remove:
            // A run's row: all of it, as Ryuk would remove it.
            if let session = detailedSession { confirmRemove(session: session) } else { confirmRemove(selected) }
        case .composeUp:
            if let project = selectedProject { compose("up", project) }
        case .composeUpFreePorts:
            // As its verb: when it can't help, it says why and does nothing.
            if let project = selectedProject {
                if let why = freePortsUnavailable(project) { error = "Up on Free Ports: " + why } else { startUp(.project(project), freePorts: .yes) }
            }
        case .composeDown:
            if let project = selectedProject { compose("down", project) }
        case .checkUpdates:
            if let project = selectedProject { checkUpdates(project) }
        case .rebuild: rebuild(Self.rebuilds(of: selection, in: docker.projects))
        case .watch:
            if let project = selectedProject { startWatch(project) }
        default: break
        }
        return true
    }

    /// Rule 6 of docs/vocabulary.md: a key that can't act says why, in
    /// its verb's words — the reason its menu item is greyed with — and
    /// beeps; it means something, so it goes on to nothing else.
    private func refuse(_ key: DockerKey, among selected: [ContainerSummary]) -> Bool {
        keySaid = keyRefusal(key, among: selected)
        NSSound.beep()
        return true
    }

    /// Why `key` does nothing for `selected`: the first one's greyed verb's
    /// reason, else why it has no such verb.
    package func keyRefusal(_ key: DockerKey, among selected: [ContainerSummary]) -> String {
        guard !selected.isEmpty else { return Self.noContainerSelected }
        for container in selected {
            if let why = verbs(for: container).first(where: { $0.key == key.key })?.unavailable { return why }
        }
        switch key {
        case .pause, .shell, .debugShell: return "It isn't running."
        case .client: return selected.contains { $0.state == .running } ? Self.noClient : "It isn't running."
        case .open: return Self.noPort
        case .askAgent: return Self.nothingFailed
        case .database:
            guard Settings.shared.databaseEnabled else { return Self.databaseOff }
            return DockerDatabaseGuess.Refusal.notADatabase(clientKind(of: selected[0])).said(of: selected[0])
        default: return Self.noContainerSelected
        }
    }

    /// What the empty Containers list offers (DOCK-U11): the page's own
    /// Run… (`n`), and Images, to pull one first. A checkout with a compose
    /// file lists its project instead, its Up a click away.
    package enum EmptyAction: Equatable, CaseIterable {
        case run, images

        package var title: String {
            switch self {
            case .run: "Run an Image…"
            case .images: "Pull an Image…"
            }
        }

        package var help: String {
            switch self {
            case .run: "The Run window: an image, its ports, volumes and environment (" + DockerKey.run.key + ")"
            case .images: "Images, where one is pulled by name or found on Docker Hub (2)"
            }
        }
    }

    package static let noContainersDetail =
        "Run an image, or `docker compose up` in a checkout — the selected tab's compose project is listed here before it runs."

    /// The empty list's buttons: Run's window, or Images.
    package func perform(_ action: EmptyAction) {
        switch action {
        case .run: runSpec = DockerRunSpec(image: "")
        case .images:
            section = .images
            focusList += 1
        }
    }

    package static let noContainerSelected = "No container is selected."
    package static let noClient = "Its image is no database's this page knows: no client of its own."
    package static let noPort = "It publishes no port a browser opens."
    package static let nothingFailed = "Nothing selected has failed: Ask Why is for one that did."

    /// Images, volumes, networks: what a key means there.
    private func pressInList(_ key: DockerKey) -> Bool {
        switch key {
        case .remove:
            switch section {
            case .images: confirmRemove(images: docker.images.filter { imageSelection.contains($0.Id) })
            case .volumes: confirmRemove(volumes: docker.volumes.filter { volumeSelection.contains($0.Name) })
            case .networks: confirmRemove(networks: docker.networks.filter { networkSelection.contains($0.Id) })
            case .builds: confirmRemove(builds: builds.filter { buildSelection.contains($0.id) })
            case .models: confirmRemove(models: selectedModels)
            case .containers, .apple: break
            }
            return true
        case .toggleDetail:
            showDetail.toggle()
            return true
        case .files where section == .volumes:
            showDetail = true
            volumeTab = .files
            return true
        case .followLogs where section == .builds:
            if let build = detailedBuild { actions?.run(DockerCommands.buildLog(build, endpoint: docker.endpoint), nil) }
            return true
        case .details:
            // ↩: the selection's detail, in every section (a build's steps).
            showDetail = true
            return true
        case .vulnerabilities where section == .images:
            showDetail = true
            imageTab = .vulnerabilities
            return true
        case .checkUpdates where section == .images:
            let selected = docker.images.filter { imageSelection.contains($0.Id) }
            checkUpdates(images: selected.isEmpty ? docker.images : selected)
            return true
        default:
            return false
        }
    }

    /// A project's verbs: `up` (its ports looked at first, `startUp`),
    /// `down` (asked first), `watch` and the logs in a terminal tab;
    /// `start`, `stop`, `restart` on its containers here.
    package func compose(_ verb: String, _ project: ComposeProject) {
        let lasting = project.containers.filter { !$0.isOneOff }
        let folder = project.workingDir.map { URL(fileURLWithPath: $0) }
        let endpoint = docker.endpoint
        // A read-only engine is changed by none of them but the logs.
        if verb != "logs", let why = engineGuard?.readOnlyReason { return refuse("Compose \(verb)", why) }
        if project.planned { return composePlanned(verb, project, in: folder) }
        switch verb {
        case "up": startUp(.project(project))
        case "logs": runCompose(project, "logs -f --tail 100", in: folder)
        case "watch": runCompose(project, "watch", in: folder)
        case "pull": guardedChange("Pull \(project.name)'s images") { [weak self] in self?.runCompose(project, "pull", in: folder) }
        case "start": act(.start, on: lasting)
        case "stop": act(.stop, on: lasting.filter { $0.state.isUp })
        case "restart": act(.restart, on: lasting)
        case "down", "down -v":
            // Its volumes named, with their sizes, staying or going (DOCK-G4).
            let removing = verb == "down -v"
            let volumes = ComposeDown.volumes(of: project.name, in: docker.volumes)
            if docker.volumes.isEmpty { docker.load(.volumes) }
            askDestroying(
                .down,
                removing ? "Take “\(project.name)” down and remove its volumes?" : "Take “\(project.name)” down?",
                ComposeDown.detail(removingVolumes: removing, volumes: volumes, listed: !docker.volumes.isEmpty), removing ? "Down and Remove" : "Down"
            ) { [weak self] in self?.actions?.run(DockerCommands.compose(project, verb, endpoint: endpoint), folder) }
        default: break
        }
    }

    /// A project before it runs: only `up`, `watch` (which ups it first)
    /// and `pull`, in its folder and without `-p`, so Compose reads its
    /// files as it did for the list — or, when its checkout has ports of
    /// its own, under that name with that override. Up looks at its ports
    /// and its name first (`startUp`); Watch asks when a project of its
    /// name runs from another folder: Compose would make that one again
    /// from this checkout's files.
    private func composePlanned(_ verb: String, _ project: ComposeProject, in folder: URL?) {
        switch verb {
        case "up": startUp(.project(project))
        case "watch":
            let watch: () -> Void = { [weak self] in self?.runCompose(project, "watch", in: folder) }
            guard ports.override(of: project) == nil, let there = runsElsewhere(project) else { return watch() }
            actions?.confirm(
                "Watch “\(project.name)” from this checkout?",
                "A project of that name runs from \(there). Compose makes it again from this checkout's files and replaces its containers.", "Watch",
                watch)
        case "pull": guardedChange("Pull \(project.name)'s images") { [weak self] in self?.runCompose(project, "pull", in: folder) }
        default: break
        }
    }

    package func confirmRemove(_ containers: [ContainerSummary]) {
        guard !containers.isEmpty else { return }
        let running = containers.filter { $0.state.isUp }.count
        askDestroying(
            .remove,
            containers.count == 1 ? "Remove “\(containers[0].name)”?" : "Remove \(containers.count) containers?",
            (running > 0 ? "Running ones are stopped first. " : "") + "Their volumes stay.", "Remove"
        ) { [weak self] in self?.remove(containers) }
    }

    /// Removes them — running ones stopped first, as `docker rm -f`. The
    /// window asks before.
    package func remove(_ containers: [ContainerSummary]) {
        for container in containers {
            busy.insert(container.Id)
            Task {
                defer { self.busy.remove(container.Id) }
                do {
                    try await docker.remove(container.Id, force: true)
                    self.selection.remove(container.Id)
                } catch {
                    self.error = "Remove \(container.name): \(error.localizedDescription)"
                }
            }
        }
    }
}
