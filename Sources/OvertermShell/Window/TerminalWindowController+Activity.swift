import AppKit
import Combine

/// The census's view of the app (docs/design/activity/analysis.md, 7.1):
/// which pane is which, as one value the sampler's queue reads whole.
extension TerminalWindowController {
    /// Every window's panes, in each strip's order: the pane's tag, its
    /// tab and window, the `login` it was paired with, its pty's device,
    /// the agent its tab was opened for. A surface still waiting for its `login` is paired
    /// first, from the latest census's children of the app: microseconds,
    /// no scan — as far as what holds now lets it, the list being of any
    /// age (`SurfaceProcesses.pair`). What the later stages add — a pane's
    /// title, its checkout and branch, the forwards, the tunnels — comes
    /// with the stage that reads it, and with what rebuilds it when it
    /// changes.
    package static func activityContext(windows: [NSWindow] = NSApp.windows) -> ActivityContext {
        let surfaces = SurfaceProcesses.shared
        if surfaces.hasWaiting, let snapshot = ActivityMonitor.shared.sampler.latest { surfaces.pair(snapshot) }
        var context = ActivityContext()
        context.appServices = Settings.shared.activityAppServices
        // This run's marker: another Overterm's panes are told apart by theirs (6.5 rule 10).
        context.run = OvertermRun.current.marker
        // What Left Behind remembers: closed panes, ended agent runs, kept (6.9).
        LeftBehindLedger.shared.fill(&context)
        for controller in windows.compactMap({ $0.windowController as? TerminalWindowController }) {
            let window = controller.window?.windowNumber
            // One closed a moment ago runs on: nothing in it is left behind yet.
            for tab in controller.store.liveTabs {
                for pane in tab.terminals {
                    let login = surfaces.login(of: pane)
                    // Its pty, asked once more now that its `login` runs (7.10).
                    if login != nil { pane.readTerminalDeviceOncePaired() }
                    context.panes.append(
                        ActivityContext.Pane(
                            tag: pane.processTag, tab: tab.id, window: window, login: login, terminal: pane.terminalDevice, agent: tab.agent))
                }
            }
            // The Docker page's container shells: panes of no tab, each under its own id.
            context.panes += controller.dockerTerminalPanes(surfaces: surfaces)
        }
        return context
    }

    /// The census's context follows this window's tabs and their panes: a
    /// tab opened, closed or moved in, a pane split off or moved between
    /// tabs. Surfaces and pairings say so themselves (`SurfaceProcesses`).
    package func watchActivityContext() {
        store.$tabs
            .map { tabs in Publishers.MergeMany(tabs.map { $0.$splits.map { _ in () } }).prepend(()) }
            .switchToLatest()
            .sink { _ in ActivityMonitor.shared.contextChanged() }
            .store(in: &cancellables)
    }

    /// The app's census, wired once at launch: its context from every
    /// window, and each snapshot that lands pairs the surfaces still
    /// waiting for their `login` — the census lists the app's children and
    /// the logins no pane has on its queue, the main actor pairs them
    /// (7.7) — and a pairing made brings the next tick early, so a new
    /// pane's processes are read a quarter of a second later.
    package static func wireActivityCensus() -> AnyCancellable {
        let monitor = ActivityMonitor.shared
        monitor.contextSource = { activityContext() }
        // Left Behind follows the agents' runs in whatever lands (6.9).
        let ledger = LeftBehindLedger.shared
        ledger.checkouts = { activityTabFacts().checkouts }
        // An agent's run that left processes: its tab's note (D-17).
        ledger.onLeft = { id, run, left in
            guard let (controller, tab) = activityWindow(of: id) else { return }
            controller.markLeftBehind(LeftBehind.note(run.agent, left: left), on: tab)
        }
        ledger.start()
        // `activity.interval`; a change is taken by each window
        // (`activityIntervalChanged`).
        monitor.interval = Settings.shared.activityInterval
        // @Published emits before it changes: the emitted value.
        return monitor.$snapshot.compactMap { $0 }
            .sink { snapshot in
                let surfaces = SurfaceProcesses.shared
                guard surfaces.hasWaiting, surfaces.pair(snapshot) else { return }
                ActivityMonitor.shared.surfacesPaired()
            }
    }
}

/// What the census's light tick says of one tab (docs/design/activity/
/// analysis.md, 7.8's agent-poll row): what its processes listen on, each
/// pane's own, and where its agent works. Pure: a value from a snapshot.
package struct TabLightRead: Equatable {
    /// Where the tab's agent works.
    package enum Agent: Equatable, Sendable {
        /// No agent runs in any pane, or its folder can't be read: nothing
        /// to follow.
        case absent
        /// The first pane's agent, its folder not read yet or its file
        /// system not answering: what the tab follows is kept as it was,
        /// never dropped for a tick.
        case unread
        case folder(String)
    }

    /// Its processes' listening TCP ports — a pane's tree and what carries
    /// its tag outside it — each holder's once, sorted: of those, only what
    /// runs as the user alone holds a pill (`ProcessInspector.running`, as
    /// the poll's `tree()` gave it), since a pill's Kill acts on it — a
    /// setuid program the pane runs, its effective uid the user's for now
    /// and root kept as its saved one, is root's (6.10's never-list).
    package var ports: [ListeningPort] = []
    /// The same by pane, the index in the panes asked: a pane's header
    /// says its own, never its neighbour's server.
    package var panePorts: [Int: [ListeningPort]] = [:]
    package var agent = Agent.absent

    /// `tags`, a tab's panes — the focused one first, so its agent comes
    /// first and a process two panes place is the focused one's — as
    /// `snapshot` read them. A pane the snapshot has for another tab (one
    /// moved since its context was built) isn't this tab's yet.
    package static func of(_ tags: [String], tab: UUID, in snapshot: ActivitySnapshot) -> TabLightRead {
        var read = TabLightRead()
        var seen = Set<String>()
        for (index, tag) in tags.enumerated() {
            guard let slice = snapshot.pane(tag), slice.tab == tab else { continue }
            for port in ListeningPorts.of(ProcessInspector.running(slice.placed, in: snapshot), in: snapshot) where seen.insert(port.id).inserted {
                read.ports.append(port)
                read.panePorts[index, default: []].append(port)
            }
        }
        read.agent = agent(tags, tab: tab, in: snapshot)
        read.ports.sort { ($0.port, $0.pid, $0.proto) < ($1.port, $1.pid, $1.proto) }
        return read
    }

    /// Where the tab's agent works, as `snapshot` read `tags`' panes: the
    /// first pane's agent, the focused one first, its folder the one the
    /// census knew at the tick — or `folder`'s answer, a read waited for
    /// (an MCP call's), nil when none came in time.
    package static func agent(
        _ tags: [String], tab: UUID, in snapshot: ActivitySnapshot, folder: ((ActivityProcessID) -> ProcessFolders.Folder?)? = nil
    ) -> Agent {
        for tag in tags {
            guard let slice = snapshot.pane(tag), slice.tab == tab, let identity = slice.agent else { continue }
            let known: ProcessFolders.Folder?
            if let folder { known = folder(identity) } else { known = snapshot.facts[identity]?.folder }
            switch known {
            case .path(let path)?: return .folder(path)
            case .unknown?: return .absent
            case .notAnswering?, nil: return .unread
            }
        }
        return .absent
    }
}

/// The light tick (D-5; docs/design/activity/analysis.md, 7.3, 7.8, 7.9):
/// while this window is on screen it wants the census's light level for its
/// own tabs, and every snapshot that read them gives each tab its ports, its
/// panes' ports — so the pills, `TabKind.server`, the browser's empty page,
/// the API client's discovery and Docker's conflicts say what runs now — and
/// where its agent works: every tab, never only the selected one, where the
/// agent poll walked the selected tab every 2 s and ran lsof every 6 s. A
/// minimized or wholly covered window, or one on another Space, gives its
/// want back, and its tabs are read again as it shows. With no window on
/// screen there is no light tick: what must read then (`TerraformPaneMonitor`,
/// the one-off censuses) reads on its own, and the agents of a window off
/// screen are followed on their own (`OffScreenAgents`).
extension TerminalWindowController {
    /// On screen, for the light tick: visible and not wholly covered. An
    /// isolated run stays in the background, often under the user's own
    /// windows: there the window says nothing about the run, and counts as
    /// shown, as Docker's page does — unless a scenario says otherwise.
    package var lightTickShown: Bool {
        if let lightTickVisibility { return lightTickVisibility }
        guard let window, window.isVisible, !window.isMiniaturized else { return false }
        return AppEnvironment.isIsolated || window.occlusionState.contains(.visible)
    }

    /// This window's tabs at the light level while it is on screen, at the
    /// census's interval; given back otherwise. `tabs`: the window's, as a
    /// change of them is emitted — before it is set.
    package func updateLightTick(tabs: [Tab]? = nil) {
        defer { OffScreenAgents.shared.update() }
        guard lightTickShown else {
            if lightTickWanted { endLightTick() }
            return
        }
        lightTickWanted = true
        ActivityMonitor.shared.want(self, .light(tabs: Set((tabs ?? store.tabs).map(\.id))))
    }

    /// `activity.interval` changed: the census's cadence, and this
    /// window's want again at it — a want keeps the interval it was made at.
    package func activityIntervalChanged() {
        ActivityMonitor.shared.interval = Settings.shared.activityInterval
        if lightTickWanted { updateLightTick() }
    }

    /// The window going: its want given back.
    package func endLightTick() {
        ActivityMonitor.shared.unwant(self)
        lightTickWanted = false
        OffScreenAgents.shared.update()
    }

    /// Wants what the window's tabs are as they change, and takes every
    /// snapshot that lands — whoever's tick it was.
    package func watchLightTick() {
        // @Published emits before it changes: the emitted value.
        store.$tabs
            .sink { [weak self] tabs in self?.updateLightTick(tabs: tabs) }
            .store(in: &cancellables)
        ActivityMonitor.shared.$snapshot.compactMap { $0 }
            .sink { [weak self] snapshot in self?.takeLightTick(snapshot) }
            .store(in: &cancellables)
    }

    /// Each tab `snapshot` read at the light level: its ports, its panes',
    /// where its agent works. Only what changed is set.
    package func takeLightTick(_ snapshot: ActivitySnapshot) {
        let tabs = store.tabs
        lightTickAgents = lightTickAgents.filter { entry in tabs.contains { $0.id == entry.key } }
        for tab in tabs where snapshot.covers(ActivityDemand(.light(tabs: [tab.id]))) {
            let panes = Self.focusedFirst(tab)
            let read = TabLightRead.of(panes.map(\.processTag), tab: tab.id, in: snapshot)
            if tab.ports != read.ports { tab.ports = read.ports }
            var byPane: [ObjectIdentifier: [ListeningPort]] = [:]
            for (index, ports) in read.panePorts { byPane[ObjectIdentifier(panes[index])] = ports }
            if tab.panePorts != byPane { tab.panePorts = byPane }
            if !agentContainerListening.isEmpty { mergeAgentContainerPanePorts(tab) }
            follow(read.agent, of: tab)
            notePaneAgents(tab, in: snapshot)
        }
    }

    /// A Claude's conversation off its session file, read on a GCD thread.
    nonisolated static func claudeSession(of identity: ActivityProcessID) async -> String? {
        await withCheckedContinuation { (continuation: CheckedContinuation<String?, Never>) in
            DispatchQueue.global(qos: .utility).async { @Sendable in
                continuation.resume(returning: ClaudeProcessSession.sessionID(pid: identity.pid, started: identity.start))
            }
        }
    }

    /// How often a running Claude's session file is read again: `/clear`
    /// and `/resume` change its conversation under the same process.
    package static let paneSessionReread: TimeInterval = 30

    /// Each pane's agent as `snapshot` read it, for the session to save
    /// (`Tab.paneResumes`): a Claude's conversation read off its session
    /// file off the main thread, for a new process or now and then.
    package func notePaneAgents(_ tab: Tab, in snapshot: ActivitySnapshot, now: Date = Date()) {
        var resumes: [ObjectIdentifier: AgentResume] = [:]
        var reads = tab.paneAgentReads
        for pane in tab.terminals {
            let key = ObjectIdentifier(pane)
            // A pane the snapshot hasn't paired yet keeps what it had.
            guard let slice = snapshot.pane(pane.processTag), slice.tab == tab.id else {
                resumes[key] = tab.paneResumes[key]
                continue
            }
            guard let agent = PaneAgent.first([pane.processTag], tab: tab.id, in: snapshot) else {
                reads[key] = nil
                noteBridgeHint(nil, identity: nil, command: "", in: pane, of: tab)
                // An agent in a container isn't in this Mac's tree: its pane says which it started.
                if case .contained(let box) = pane.sandbox, let agent = box.agent { resumes[key] = AgentResume(agent: agent, isolation: .container) }
                // One that wasn't started, or not yet, keeps what it was to pick up, for the next save.
                if blocks(of: pane).refusedStart != nil || pane.untyped != nil { resumes[key] = tab.paneResumes[key] }
                continue
            }
            noteBridgeHint(agent.kind, identity: agent.identity, command: agent.command, in: pane, of: tab)
            // An agent runs here, by whoever's hand: none is missing.
            if blocks(of: pane).refusedStart != nil { blocks(of: pane).refusedStart = nil }
            if pane.untyped?.gaveUp == true { pane.forgetFirstLine() }
            let last = reads[key]
            let same = last?.identity == agent.identity
            var resume = AgentResume(agent: agent.kind, session: same ? tab.paneResumes[key]?.session : nil, isolation: pane.sandbox.isolation)
            if resume.session == nil { resume.session = agent.resumes }
            resumes[key] = resume
            guard agent.kind == .claude, !same || now.timeIntervalSince(last?.readAt ?? .distantPast) >= Self.paneSessionReread else {
                continue
            }
            reads[key] = (agent.identity, now)
            let identity = agent.identity
            Task { @MainActor [weak self, weak tab, weak pane] in
                let id = await Self.claudeSession(of: identity)
                guard let tab, let pane, let id, tab.paneAgentReads[ObjectIdentifier(pane)]?.identity == identity,
                    tab.paneResumes[ObjectIdentifier(pane)]?.session != id
                else { return }
                tab.paneResumes[ObjectIdentifier(pane)]?.session = id
                self?.noteTaskAgent(tab)
            }
        }
        tab.paneAgentReads = reads.filter { resumes[$0.key] != nil }
        if tab.paneResumes != resumes { tab.paneResumes = resumes }
        noteTaskAgent(tab)
    }

    /// A tab's panes, the focused one first: its agent comes first.
    package static func focusedFirst(_ tab: Tab) -> [TerminalView] {
        [tab.terminal] + tab.terminals.filter { $0 !== tab.terminal }
    }

    /// The tab follows where its agent works: nothing where none runs, as
    /// it was while the folder isn't read yet, else the folder when it
    /// isn't the shell's checkout.
    package func follow(_ agent: TabLightRead.Agent, of tab: Tab) {
        let following: String?
        switch agent {
        case .absent: following = nil
        case .unread: following = tab.agentDirectory
        case .folder(let folder): following = agentFollowing(folder, of: tab)
        }
        if tab.agentDirectory != following { tab.agentDirectory = following }
    }

    /// The agent's folder, when it differs from the shell's checkout: an
    /// agent in the tab's own folder changes nothing. The checkouts are
    /// looked for on disk only when the folder or the shell's moved.
    /// Never on the main thread: the walk asks the disk for `.git` up the
    /// folders, and an agent's folder may sit on a mount that stopped
    /// answering (7.2). A folder not walked yet keeps what the tab follows
    /// as it was until its walk lands (`AgentTreeRoots`).
    private func agentFollowing(_ folder: String, of tab: Tab) -> String? {
        if let known = lightTickAgents[tab.id], known.folder == folder, known.shell == tab.workingDirectory { return known.following }
        let roots = AgentTreeRoots.shared
        let agent = roots.root(for: folder)
        var shell: URL?
        if let directory = tab.workingDirectory {
            guard let root = roots.root(for: directory) else { return tab.agentDirectory }
            shell = root
        }
        guard let agent else { return tab.agentDirectory }
        let following = agent == shell ? nil : folder
        lightTickAgents[tab.id] = (folder, tab.workingDirectory, following)
        return following
    }
}

/// Each folder's checkout root as `FileTreeModel.treeRoot` finds it,
/// walked on a queue of its own — never the main thread's — and kept (at
/// most 512): `root(for:)` answers what is known and asks for the rest.
/// `prime` walks on the caller's own thread, a GCD one (`agentsNow`), so a
/// read waited for (an MCP call's) follows at once.
package final class AgentTreeRoots: @unchecked Sendable {
    package static let shared = AgentTreeRoots()

    private let lock = NSLock()
    private var roots: [String: URL] = [:]
    private var asked: Set<String> = []
    private let queue = DispatchQueue(label: "Overterm.treeRoots", qos: .utility)

    /// `folder`'s root when it is known; else nil, its walk asked for.
    package func root(for folder: String) -> URL? {
        let (known, ask) = lock.withLock { () -> (URL?, Bool) in
            if let root = roots[folder] { return (root, false) }
            return (nil, asked.insert(folder).inserted)
        }
        if ask { queue.async { @Sendable [self] in self.walk(folder) } }
        return known
    }

    /// The roots of `folders`, walked here: off the main thread only.
    package func prime(_ folders: [String]) {
        for folder in folders where lock.withLock({ roots[folder] == nil }) { walk(folder) }
    }

    private func walk(_ folder: String) {
        let root = FileTreeModel.treeRoot(for: folder)
        lock.withLock {
            if roots.count >= 512 { roots = [:] }
            roots[folder] = root
            asked.remove(folder)
        }
    }
}

/// Where the agents of windows off screen work (docs/design/activity/
/// analysis.md, 7.1, 7.8, 12's "a guard that starves while hidden"). No light
/// tick reads a window's tabs while it is off screen (D-5, 7.9), yet what
/// follows a tab's agent reads on: the checkout `TerraformPaneMonitor` walks
/// and classes an ask against, the agents' `tf_` and `k8s_` tools, an MCP
/// confirmation's line, Docker's and Kubernetes' marks by checkout — and agents
/// work exactly while the person looks elsewhere. The poll it replaced kept
/// the selected tab's agent folder current every 2 s, window on screen or
/// not. So every 2 s, while a window is off screen, the tabs of those windows
/// where an agent may work — opened for one, a command running in a pane, an
/// agent's folder followed (`agentMayWork`) — have their agents' folders read:
/// one lookup in the app's census at the light level of those tabs alone,
/// their ports left for the window to read as it shows. A tab at its prompt,
/// with none of those, isn't read, as `TerraformPaneMonitor` doesn't walk one.
@MainActor
package final class OffScreenAgents {
    package static let shared = OffScreenAgents()
    package static let interval: Duration = .seconds(2)

    private var loop: Task<Void, Never>?
    /// Rounds that read a tab (a scenario's count).
    package private(set) var reads = 0

    package var isFollowing: Bool { loop != nil }

    /// A window came on screen or left it, or went: the rounds run while
    /// any window is off screen.
    package func update() {
        let offScreen = Self.windows().contains { !$0.lightTickShown }
        if offScreen, loop == nil {
            loop = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: Self.interval)
                    guard let self, !Task.isCancelled, await self.round() else { break }
                }
            }
        } else if !offScreen, let loop {
            loop.cancel()
            self.loop = nil
        }
    }

    /// One round; false once no window is off screen.
    private func round() async -> Bool {
        let hidden = Self.windows().filter { !$0.lightTickShown }
        guard !hidden.isEmpty else {
            loop = nil
            return false
        }
        var tabs: [(TerminalWindowController, Tab)] = []
        for window in hidden {
            for tab in window.store.tabs where window.agentMayWork(in: tab) { tabs.append((window, tab)) }
        }
        guard !tabs.isEmpty else { return true }
        reads += 1
        await TerminalWindowController.followAgents(tabs)
        return true
    }

    /// Every terminal window's; none before the app is up (a unit test).
    private static func windows() -> [TerminalWindowController] {
        ((NSApp as NSApplication?)?.windows ?? []).compactMap { $0.windowController as? TerminalWindowController }
    }
}

extension TerminalWindowController {
    /// Whether an agent may be working in `tab`: it was opened for one, a
    /// command runs in one of its panes (an agent typed there), or it
    /// follows an agent's folder already — which goes when the agent does.
    package func agentMayWork(in tab: Tab) -> Bool {
        tab.agent != nil || tab.agentDirectory != nil || tab.terminals.contains { blocks(of: $0).ledger.running != nil }
    }

    /// Where these tabs' agents work, read now — one lookup in the app's
    /// census at the light level of these tabs alone, on a GCD thread (7.7)
    /// — and followed by the light tick's rule: what a window off screen has
    /// instead of the light tick (`OffScreenAgents`). Their ports aren't
    /// taken: the window reads them again as it shows. A tab whose window
    /// came on screen meanwhile is the light tick's again. `fresh`, an MCP
    /// call's: the lookup ticks now, and each agent's folder is a read begun
    /// since the call, waited for (`ProcessFolders.folder(readSince:of:)`,
    /// 200 ms at most), never the one known while a read goes on — the
    /// freshest there is, taken whichever window shows.
    package static func followAgents(_ tabs: [(TerminalWindowController, Tab)], fresh: Bool = false) async {
        guard !tabs.isEmpty else { return }
        // The lookup reads the context the monitor last built: a rebuild
        // waiting is made now, so a tab opened since has its panes in it.
        ActivityMonitor.shared.flushContext()
        let asked = tabs.map { _, tab in (id: tab.id, tags: focusedFirst(tab).map(\.processTag)) }
        let shells = tabs.compactMap { _, tab in tab.workingDirectory }
        guard let (snapshot, agents) = await agentsNow(asked, shells: shells, fresh: fresh) else { return }
        // A pairing the snapshot brings, as a landing tick's does (7.7).
        let surfaces = SurfaceProcesses.shared
        if surfaces.hasWaiting, surfaces.pair(snapshot) { ActivityMonitor.shared.surfacesPaired() }
        for (window, tab) in tabs where fresh || !window.lightTickShown {
            if let agent = agents[tab.id] { window.follow(agent, of: tab) }
        }
        // The agents' runs of windows off screen: no tick reads them (6.9).
        LeftBehindLedger.shared.observe(snapshot)
    }

    /// The lookup and the agents it read, off the main thread: a GCD
    /// thread's, never a blocked Swift-concurrency thread's (7.7).
    private nonisolated static func agentsNow(_ tabs: [(id: UUID, tags: [String])], shells: [String], fresh: Bool) async -> (
        ActivitySnapshot, [UUID: TabLightRead.Agent]
    )? {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let census = ActivitySampler.app
                let since = census.kernel.uptime()
                let demand = ActivityDemand(.light(tabs: Set(tabs.map(\.id))))
                // Unpaced: a window off screen's app may be napped, and
                // its slow ticks would keep the cadence stretched after.
                guard
                    let snapshot = census.lookup(
                        within: fresh ? 0 : ProcessInspector.freshness, demand: demand, context: census.appContext, paced: false,
                        answers: { $0.covers(demand) })
                else { return continuation.resume(returning: nil) }
                var agents: [UUID: TabLightRead.Agent] = [:]
                for tab in tabs {
                    agents[tab.id] = TabLightRead.agent(
                        tab.tags, tab: tab.id, in: snapshot, folder: fresh ? { census.folders.folder(readSince: since, of: $0) } : nil)
                }
                // Their checkouts walked here, so the main thread follows
                // them at once without asking the disk (7.2).
                AgentTreeRoots.shared.prime(agents.values.compactMap { if case .folder(let folder) = $0 { folder } else { nil } } + shells)
                continuation.resume(returning: (snapshot, agents))
            }
        }
    }

    /// The checkout pane `tag` works in, for an agent's MCP call — the
    /// `tf_` and `k8s_` tools' scope, an MCP confirmation's line: its tab's,
    /// `Tab.checkoutSource`, in any window. While that window is off screen
    /// no light tick reads its tabs (7.9), and agents ask exactly while the
    /// person looks elsewhere (7.1): its agent's folder is read again first
    /// and waited for (`followAgents(fresh:)`), so an agent that moved into
    /// a worktree is scoped to it at its first call. Nil for a pane no
    /// window has.
    package static func paneCheckout(_ tag: String) async -> URL? {
        guard let (window, tab) = locate(pane: tag) else { return nil }
        if !window.lightTickShown { await followAgents([(window, tab)], fresh: true) }
        return tab.checkoutSource?.root
    }

    /// The same, as the tab says it now, read again by nothing: what a
    /// call's helpers ask once its start has read it (`KubeMCP.paneFollow`).
    package static func knownCheckout(ofPane tag: String) -> URL? {
        locate(pane: tag)?.1.checkoutSource?.root
    }

    /// The window and the tab of pane `tag`, over every pane of every tab
    /// (`tab.terminals`) of every window.
    package static func locate(pane tag: String) -> (TerminalWindowController, Tab)? {
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            if let tab = controller.store.liveTabs.first(where: { $0.terminals.contains { $0.processTag == tag } }) { return (controller, tab) }
        }
        return nil
    }
}

/// Left Behind's retired panes (docs/design/activity/analysis.md, 6.9).
extension TerminalWindowController {
    /// `pane` of `tab` closes: its tag, title, checkout and agent kept in
    /// memory, so what still carries the tag says whose it was.
    package func retireForLeftBehind(_ pane: TerminalView, of tab: Tab) {
        LeftBehindLedger.shared.retire(
            ActivityContext.Pane(
                tag: pane.processTag, tab: tab.id, window: window?.windowNumber, title: ActivityText.title(tab.title),
                checkout: Self.activityCheckout(of: tab), agent: ActivityMonitor.shared.snapshot?.pane(pane.processTag)?.agentKind ?? tab.agent))
    }
}

extension TerminalWindowController {
    /// The Inbox's Show on a Left Behind note: Activity's Left Behind, the
    /// tab's (6.9).
    package func showLeftBehind(of id: UUID) {
        guard Settings.shared.activityEnabled else { return openSettings(.activity, focus: "activity.enabled") }
        if let (controller, _) = Self.activityWindow(of: id), controller !== self { return controller.showLeftBehind(of: id) }
        showActivityPage(.leftBehind)
        activityPage.setScope(.tab(id), for: .leftBehind)
    }
}
