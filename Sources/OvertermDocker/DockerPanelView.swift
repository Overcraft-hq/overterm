import Combine
import SwiftUI

/// A window's Docker panel and what it shows on the right: which checkout
/// the selected tab is in, the container or compose project picked, its tab.
@MainActor
package final class DockerPanelModel: ObservableObject {
    /// The selected tab's checkout (its repository's root, else its folder).
    @Published package var checkout: URL?
    /// Its repository's worktrees, as the window's list has them: with more
    /// than one, the panel shows their stacks side by side (DOCK-N1).
    @Published package var worktrees: [DockerWorktree] = [] {
        didSet { if worktrees != oldValue { readWorktreeComposeFiles() } }
    }
    /// The worktrees with a compose file at their top, by path: read off
    /// the main thread when the list changes or the panel comes on screen,
    /// never in a view's body — the Worktrees section's Up for a stack not
    /// made yet.
    @Published package private(set) var worktreesWithCompose: Set<String> = []
    /// The container in the right-hand pane — or a project, never both.
    @Published package var picked: String? {
        didSet { if picked != nil, pickedProject != nil { pickedProject = nil } }
    }
    @Published package var tab: ContainerTab = .logs
    /// The compose project in the right-hand pane, by name (DOCK-U5): its
    /// Logs and Services, where a container shows.
    @Published package var pickedProject: String? {
        didSet { if pickedProject != nil, picked != nil { picked = nil } }
    }
    /// Its tab, kept from one project to the next.
    @Published package var projectTab: ProjectDetailView.Tab = .logs
    /// Whether that pane shows it now (the window says).
    @Published package var slotVisible = false
    /// Whether the sidebar shows the panel now (the window says): its
    /// views live on while it is collapsed.
    @Published package var panelVisible = false {
        didSet { if panelVisible, !oldValue { readWorktreeComposeFiles() } }
    }
    @Published package var error: String?
    @Published package var collapsed: Set<String> = []
    /// Containers a verb of the panel's is starting, stopping or
    /// restarting now: their rows (and their project's) say so (DOCK-U4).
    @Published package private(set) var busy: Set<String> = []
    /// The row the keyboard stands on (DOCK-U4): a project's tag
    /// (`DockerPageModel.projectTag`), a container's ID, or the test runs'
    /// (`DockerPanelRow.testRunsID`). A click puts it there too.
    @Published package var keyRow: String?
    /// The view behind the row the keyboard stands on: where `m` opens its menu.
    package let keyAnchor = RowMenuAnchor.Holder()
    /// The window's: the keyboard to the sidebar, so a click on a row is
    /// followed by its keys.
    package var takeKeyboard: () -> Void = {}
    /// What can be done to a container or a project here: the page's verbs,
    /// with the panel starting and stopping (its errors are its own). The
    /// window sets them.
    package var verbs: (ContainerSummary) -> [ResourceVerb] = { _ in [] }
    package var projectVerbs: (ComposeProject) -> [ResourceVerb] = { _ in [] }
    /// A service's verbs, in the slot's project (the page's, its logs the slot's).
    package var serviceVerbs: (ComposeService, ComposeProject) -> [ResourceVerb] = { _, _ in [] }
    /// What a project's files say (`DockerPageModel.composeFacts(for:)`):
    /// the page keeps them; the window sets this and tells the panel when
    /// they change.
    package var facts: (ComposeProject) -> ComposeFacts? = { _ in nil }
    /// A test run on the page, by its session (the window sets it).
    package var showRun: (String) -> Void = { _ in }
    /// How a log shows in the slot — kept for the window, as the page
    /// keeps its own (DOCK-U1).
    @Published package var logOptions = LogViewOptions()
    /// Bumped to give the slot's log filter the keyboard (⌘F there).
    @Published package var focusLogFilter = 0
    /// Save As for the slot's log: the page's save panel (the window sets it).
    package var saveLog: ((String, String) -> Void)?

    package let docker: DockerModel
    /// The checkout's compose project before it runs; the page shows it too.
    package let checkoutCompose: ComposeFileModel

    private var streams: AnyCancellable?
    /// Containers outside the checkout that went wrong while watched
    /// (DOCK-U6): listed elsewhere, red, for a while.
    @Published package private(set) var failures = DockerElsewhereFailures()
    private var failureWatch: AnyCancellable?
    /// The stops asked for lately (`kill`, `stop` events): their exits are
    /// no failure.
    private var stopsAsked = DockerStopsAsked()
    private var stopWatch: AnyCancellable?

    package init(docker: DockerModel = .shared, checkoutCompose: ComposeFileModel? = nil) {
        self.docker = docker
        self.checkoutCompose = checkoutCompose ?? ComposeFileModel(docker: docker)
        // The emitted list: @Published fires before it lands.
        failureWatch = docker.$containers.sink { [weak self] containers in self?.noteFailures(containers) }
        // Sent before the list is read again, so a stop is known by its exit.
        stopWatch = docker.events.sink { [weak self] event in self?.stopsAsked.note(event, at: Date()) }
        streams = Publishers.CombineLatest4($picked, $tab, $slotVisible, $pickedProject)
            .combineLatest($projectTab)
            .sink { [weak self] _ in
                // @Published fires before the values land.
                DispatchQueue.main.async { self?.updateStreams() }
            }
    }

    /// What the slot shows is followed while it shows it: a container's
    /// tab, or a project's merged logs on its Logs tab — nothing of a
    /// project on Services or out of sight, nothing once another is picked.
    package func updateStreams() {
        if let name = pickedProject {
            projectSession(for: name).follow(shown: slotVisible && projectTab == .logs)
        } else {
            projectSession?.close()
            projectSession = nil
        }
        guard let id = picked else {
            session?.close()
            session = nil
            return
        }
        session(for: id).follow(tab, shown: slotVisible)
    }

    /// Whether a log shows in the slot now: ⌘F there is its filter's.
    package var showsLog: Bool {
        guard slotVisible else { return false }
        if picked != nil { return tab == .logs }
        if let name = pickedProject { return project(named: name)?.planned == false && projectTab == .logs }
        return false
    }

    /// The slot's project: the one of that name the engine has, else the
    /// checkout's before it runs.
    package func project(named name: String) -> ComposeProject? {
        docker.projects.first { $0.name == name } ?? plan.flatMap { $0.name == name ? $0 : nil }
    }

    /// The slot's project's merged logs: one at a time.
    package private(set) var projectSession: ProjectSession?

    package func projectSession(for name: String) -> ProjectSession {
        if let projectSession, projectSession.name == name { return projectSession }
        projectSession?.close()
        let made = ProjectSession(name: name, docker: docker)
        projectSession = made
        return made
    }

    /// Its window closes: what the slot follows stops now, not at the
    /// sinks' next turn.
    package func close() {
        slotVisible = false
        picked = nil
        pickedProject = nil
        session?.close()
        session = nil
        projectSession?.close()
        projectSession = nil
    }

    /// A service's Show Its Logs, in the slot: the project's Logs, on it.
    package func showLogs(of service: ComposeService, in project: ComposeProject) {
        pickedProject = project.name
        projectTab = .logs
        projectSession(for: project.name).service = service.name
    }

    /// The checkout's compose projects: its stack.
    package var here: [ComposeProject] { checkout.map { docker.projects(in: $0) } ?? [] }

    /// What else runs: containers of other projects, or of none — and those
    /// that went wrong while watched (`failures`). Not Testcontainers': a
    /// test run's dozen would bury the rest (`runs`).
    package var others: [ContainerSummary] { elsewhere(showAll: true) }

    /// The containers the panel lists outside the checkout: what runs when
    /// `showAll` (Settings ▸ Docker) lists it, and what went wrong
    /// whether or not (DOCK-U6) — else a stray container's crash shows
    /// nowhere.
    package func elsewhere(showAll: Bool) -> [ContainerSummary] {
        let mine = Set(here.flatMap(\.containers).map(\.Id))
        return docker.containers.filter { container in
            guard !mine.contains(container.Id), !Testcontainers.isMember(container) else { return false }
            return failures.shows(container.Id) || (showAll && container.state.isUp)
        }
    }

    /// The list read again: what went wrong noted, and looked at again
    /// once the newest of them is due to go.
    private func noteFailures(_ containers: [ContainerSummary]) {
        var next = failures
        next.note(containers, now: Date(), asked: stopsAsked)
        guard next != failures else { return }
        let added = !Set(next.since.keys).subtracting(failures.since.keys).isEmpty
        failures = next
        guard added else { return }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(DockerElsewhereFailures.keep + 1))
            guard let self else { return }
            self.noteFailures(self.docker.containers)
        }
    }

    /// A failure's ×: off the list, until it is up and well again.
    package func dismissFailure(_ id: String) { failures.dismiss(id) }

    /// The test runs with something running, the newest first: one row.
    package var runs: [TestcontainersSession] { docker.testcontainers.filter { $0.running > 0 } }

    private func readWorktreeComposeFiles() {
        let paths = worktrees.count > 1 ? worktrees.map(\.path) : []
        Task { [weak self] in
            let found = await Task.detached(priority: .utility) { Set(paths.filter { ComposeProjects.composeFile(in: $0) != nil }.map(\.path)) }.value
            guard let self, self.worktrees.count > 1 ? self.worktrees.map(\.path) == paths : paths.isEmpty else { return }
            if self.worktreesWithCompose != found { self.worktreesWithCompose = found }
        }
    }

    /// A compose file at the checkout's top, for "Up" when nothing runs.
    package var composeFile: URL? { checkout.flatMap(ComposeProjects.composeFile(in:)) }

    /// The checkout's compose project before it runs: until one of its
    /// name runs here, or one made from its files under another name, when
    /// the labels' project takes its place.
    package var plan: ComposeProject? {
        guard let plan = checkoutCompose.project, !here.contains(where: { ComposeProjects.replaces($0, plan) }) else { return nil }
        return plan
    }

    /// The plan, when it was read from the files as they are now: what the
    /// View menu and the palette act on, Docker on screen or not.
    package var currentPlan: ComposeProject? { checkoutCompose.isCurrent ? plan : nil }

    /// A project of the plan's name running from another folder — usually
    /// another worktree whose file sets `name:`. Its Up asks first.
    package var planElsewhere: ComposeProject? {
        plan.flatMap { plan in docker.projects.first { $0.name == plan.name } }
    }

    package private(set) var session: ContainerSession?

    package func session(for id: String) -> ContainerSession {
        if let session, session.id == id { return session }
        session?.close()
        let made = ContainerSession(id: id, docker: docker, shown: slotVisible)
        session = made
        return made
    }

    /// A verb on containers, through the engine: each row busy until the
    /// engine has answered (DOCK-U4), a failure said in the panel's line.
    package func act(_ action: DockerEngine.ContainerAction, on containers: [ContainerSummary]) {
        for container in containers {
            let id = container.Id
            busy.insert(id)
            Task {
                do {
                    try await docker.perform(action, on: id)
                } catch {
                    self.error = "\(action.rawValue.capitalized) \(container.name): \(error.localizedDescription)"
                }
                self.busy.remove(id)
            }
        }
    }

    /// Whether a verb runs on any of the project's containers.
    package func isBusy(_ project: ComposeProject) -> Bool { project.containers.contains { busy.contains($0.Id) } }

    // MARK: The keyboard (DOCK-U4)

    /// The rows the keyboard walks, in the order drawn: this checkout's
    /// projects, each with its containers unless folded, the plan's row,
    /// then — when `showAll` lists them — what runs elsewhere and the test
    /// runs' row.
    package func keyRows(showAll: Bool) -> [String] {
        var rows: [String] = []
        for project in here {
            let tag = DockerPageModel.projectTag(project.name)
            rows.append(tag)
            if !collapsed.contains(tag) { rows += project.containers.map(\.Id) }
        }
        if let plan { rows.append(DockerPageModel.projectTag(plan.name)) }
        rows += elsewhere(showAll: showAll).map(\.Id)
        if showAll, !runs.isEmpty { rows.append(DockerPanelRow.testRunsID) }
        return rows
    }

    /// The row the keyboard stands on, while it is drawn.
    package func keyItem(showAll: Bool) -> DockerPanelRow? {
        guard let keyRow, keyRows(showAll: showAll).contains(keyRow) else { return nil }
        if keyRow == DockerPanelRow.testRunsID { return .testRuns }
        if let name = DockerPageModel.project(of: keyRow), let found = self.project(named: name) { return .project(found) }
        return docker.container(keyRow).map { .container($0) }
    }

    /// ↑↓: the keyboard to the row above or below, in the panel's order.
    package func moveKey(by step: Int, showAll: Bool) {
        let rows = keyRows(showAll: showAll)
        keyRow = DockerPanelKey.move(from: rows.contains(keyRow ?? "") ? keyRow : nil, by: step, in: rows)
    }

    /// A row clicked: the keyboard stands on it, and the sidebar has it.
    package func clicked(_ row: String) {
        keyRow = row
        takeKeyboard()
    }
}

/// The rail's Docker panel: the selected tab's checkout's stack first —
/// its compose projects and their containers — then what else runs. A
/// container clicked opens in the right-hand pane.
package struct DockerPanelView: View {
    @ObservedObject package var panel: DockerPanelModel
    @ObservedObject package var docker: DockerModel
    /// The panel's, observed for its plan.
    @ObservedObject package var checkoutCompose: ComposeFileModel
    /// What the registries said: a project's mark.
    @ObservedObject package var updates: DockerImageUpdates
    @ObservedObject package var settings: Settings
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    package let group: TabGroup?
    package let actions: DockerActions
    package let openPage: () -> Void
    /// A container in the right-hand pane.
    package let show: (ContainerSummary) -> Void

    package init(
        panel: DockerPanelModel, docker: DockerModel, checkoutCompose: ComposeFileModel, updates: DockerImageUpdates, settings: Settings, theme: ChromeTheme, group: TabGroup?, actions: DockerActions,
        openPage: @escaping () -> Void, show: @escaping (ContainerSummary) -> Void
    ) {
        self._panel = ObservedObject(wrappedValue: panel)
        self._docker = ObservedObject(wrappedValue: docker)
        self._checkoutCompose = ObservedObject(wrappedValue: checkoutCompose)
        self._updates = ObservedObject(wrappedValue: updates)
        self._settings = ObservedObject(wrappedValue: settings)
        self._theme = ObservedObject(wrappedValue: theme)
        self.group = group
        self.actions = actions
        self.openPage = openPage
        self.show = show
    }

    package var body: some View {
        VStack(spacing: 0) {
            PanelHeader(title: "Docker", group: group, theme: theme, help: panel.checkout?.path) {
                PanelHeaderButton(symbol: "macwindow", help: KeyHints.help("The Docker page", command: "docker.page", keys: keys), action: openPage, theme: theme)
            }
            if let error = panel.error {
                // Dismissed by its ×, said as such (DOCK-U4) — not by a
                // click anywhere on it, which nothing showed.
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(verbatim: error).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(TabStatusStyle.failed).lineLimit(3)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button {
                        panel.error = nil
                    } label: {
                        Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).foregroundStyle(theme.text3)
                            .frame(width: 16, height: 16).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help("Dismiss")
                    .accessibilityLabel("Dismiss")
                    .accessibilityIdentifier("docker.panel.error.dismiss")
                }
                .padding(.horizontal, 12).padding(.bottom, 6)
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("docker.panel.error")
            }
            switch docker.connection {
            case .running: content
            case .connecting: ProgressView().controlSize(.small).frame(maxWidth: .infinity).padding(.top, 20)
            case .down(let reason): down(reason)
            case .off: note("Docker is off in Settings.")
            }
            Spacer(minLength: 0)
        }
        .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
        .clipped()
        .environment(\.dockerShown, panel.panelVisible)
        .accessibilityIdentifier("docker.panel")
    }

    private var content: some View {
        ScrollViewReader { proxy in
            rows
                // The row the keyboard stands on is brought into view.
                .onChange(of: panel.keyRow) { _, row in
                    guard let row else { return }
                    proxy.scrollTo(row)
                }
        }
    }

    private var rows: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                section("This checkout")
                let here = panel.here
                let plan = panel.plan
                ForEach(here) { project in
                    let group = DockerListGroup(project: project, containers: project.containers)
                    DockerProjectRow(
                        group: group, folded: panel.collapsed.contains(group.id), busy: panel.isBusy(project), theme: theme,
                        fold: { toggle(group.id) }, act: { _ in }, compact: true, updates: updates.summary(of: project).available.count
                    )
                    .padding(.horizontal, 8)
                    .modifier(
                        PanelRowMarks(id: group.id, picked: panel.pickedProject == project.name, panel: panel, theme: theme) { actions.showProject(project) }
                    )
                    .contextMenu { ResourceVerbMenu(verbs: panel.projectVerbs(project)) }
                    .id(group.id)
                    if !panel.collapsed.contains(group.id) {
                        ForEach(project.containers) { container in row(container, inProject: true) }
                    }
                }
                if let plan { planned(plan) }
                if here.isEmpty, plan == nil { nothingHere }
                // The repository's worktrees' stacks side by side (DOCK-N1),
                // from the projects the model already has.
                if panel.worktrees.count > 1 {
                    section("Worktrees")
                    DockerWorktreeStacksView(
                        rows: DockerWorktreeStacks.rows(
                            panel.worktrees, projects: docker.projects, current: panel.checkout, remoteHost: docker.publishedHost,
                            moved: { ComposePortStore.shared.override(of: $0) != nil }),
                        theme: theme, actions: actions, projectVerbs: { panel.projectVerbs($0) }, withCompose: panel.worktreesWithCompose
                    )
                    .accessibilityIdentifier("docker.panel.worktrees")
                }
                let showAll = settings.bool("docker.showAllContainers")
                let others = panel.elsewhere(showAll: showAll)
                let runs = showAll ? panel.runs : []
                if !others.isEmpty || !runs.isEmpty {
                    section(Self.elsewhereTitle(showAll: showAll, failing: others.contains { panel.failures.shows($0.Id) }))
                    ForEach(others) { container in elsewhereRow(container) }
                    if let newest = runs.first { testRuns(runs, newest: newest) }
                }
            }
            .padding(.bottom, 8)
        }
    }

    /// The checkout's project before it runs: its services as Compose will
    /// make them, and Up.
    @ViewBuilder private func planned(_ plan: ComposeProject) -> some View {
        let group = DockerListGroup(project: plan, containers: [], services: plan.services)
        let verbs = panel.projectVerbs(plan)
        DockerProjectRow(
            group: group, folded: panel.collapsed.contains(group.id), busy: false, theme: theme, fold: { toggle(group.id) }, act: { _ in },
            compact: true, updates: updates.summary(of: plan).available.count
        )
        .padding(.horizontal, 8)
        .modifier(PanelRowMarks(id: group.id, picked: panel.pickedProject == plan.name, panel: panel, theme: theme) { actions.showProject(plan) })
        .contextMenu { ResourceVerbMenu(verbs: verbs) }
        .id(group.id)
        if !panel.collapsed.contains(group.id) {
            ForEach(plan.services) { service in
                DockerPlannedServiceRow(service: service, theme: theme, compact: true, folder: plan.workingDir)
                    .padding(.horizontal, 12)
                    .contextMenu { ResourceVerbMenu(verbs: verbs) }
            }
        }
        VStack(alignment: .leading, spacing: 5) {
            if let up = verbs.first(where: { $0.key == "u" }) {
                Button {
                    up.perform()
                } label: {
                    Label("Up — not created yet", systemImage: "play.fill").font(.system(size: ChromeMetrics.text(11.5)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.accentText)
                .help("docker compose up -d, in a terminal tab in the checkout — another worktree's ports or name taken, asked first")
                .accessibilityIdentifier("docker.panel.up")
            }
            if let other = panel.planElsewhere {
                Text(verbatim: "“\(other.name)” runs from \(other.workingDir.map { ($0 as NSString).abbreviatingWithTildeInPath } ?? "another folder")")
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(2).truncationMode(.head)
            }
            if let error = checkoutCompose.error { composeError(error) }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }

    /// Testcontainers' runs, summed up in one row: the newest on the page.
    /// Two lines, as a container's row: the rail is narrow, and one line
    /// cut the count off.
    private func testRuns(_ runs: [TestcontainersSession], newest: TestcontainersSession) -> some View {
        let running = runs.reduce(0) { $0 + $1.running }
        return Button {
            // The page takes the keyboard: the row is only stood on.
            panel.keyRow = DockerPanelRow.testRunsID
            panel.showRun(newest.id)
        } label: {
            HStack(spacing: 8) {
                Image(systemName: "testtube.2").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).frame(width: 10)
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: "Testcontainers").font(.system(size: ChromeMetrics.text(12.5))).foregroundStyle(theme.text).lineLimit(1)
                    Text(verbatim: "\(running) running in \(runs.count) run\(runs.count == 1 ? "" : "s")")
                        .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .frame(height: ChromeMetrics.row(30))
            .padding(.horizontal, 12)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(theme.accentText.opacity(panel.keyRow == DockerPanelRow.testRunsID ? 0.8 : 0), lineWidth: 1.5).padding(.horizontal, 4))
        .background { if panel.keyRow == DockerPanelRow.testRunsID { RowMenuAnchor(panel.keyAnchor) } }
        .help("On the Docker page")
        .accessibilityIdentifier("docker.panel.testcontainers")
        .id(DockerPanelRow.testRunsID)
    }

    /// No project here, before it runs or since.
    private var nothingHere: some View {
        VStack(alignment: .leading, spacing: 8) {
            if checkoutCompose.reading, let file = panel.composeFile {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.mini)
                    Text(verbatim: "Reading \(file.lastPathComponent)…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                }
            } else {
                Text("No compose project runs here.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            }
            if let error = checkoutCompose.error { composeError(error) }
            if let file = panel.composeFile {
                Button {
                    if let checkout = panel.checkout { actions.composeUp(.checkout(checkout), .ask) }
                } label: {
                    Label("Up — \(file.lastPathComponent)" as String, systemImage: "play.fill").font(.system(size: ChromeMetrics.text(11.5)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.accentText)
                .help("docker compose up -d, in a terminal tab in the checkout — another worktree's ports or name taken, asked first")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }

    private func composeError(_ error: String) -> some View {
        Text(verbatim: error).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(TabStatusStyle.failed).lineLimit(3)
            .fixedSize(horizontal: false, vertical: true)
            .help("What docker compose config said; the services are from the last time it could read the file")
    }

    private func section(_ title: String) -> some View {
        Text(title).font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            .padding(.horizontal, 12).padding(.top, 10).padding(.bottom, 4)
    }

    private func row(_ container: ContainerSummary, inProject: Bool) -> some View {
        DockerContainerRow(
            container: container, inProject: inProject, busy: panel.busy.contains(container.Id), docker: docker, theme: theme, open: actions.open, compact: true
        )
        .padding(.horizontal, 8)
        .modifier(PanelRowMarks(id: container.Id, picked: panel.picked == container.Id, panel: panel, theme: theme) { show(container) })
        .contextMenu { ResourceVerbMenu(verbs: panel.verbs(container)) }
        .id(container.Id)
    }

    /// What the section of containers outside the checkout is called: what
    /// runs there, with what went wrong among it, or — Settings ▸ Docker
    /// listing nothing else — only what went wrong (DOCK-U6). Pure.
    package nonisolated static func elsewhereTitle(showAll: Bool, failing: Bool) -> String {
        guard showAll else { return "Failed elsewhere" }
        return failing ? "Elsewhere" : "Running elsewhere"
    }

    /// A container outside the checkout: one that went wrong while watched
    /// says how — red, its exit code — with a × to let it go; Ask Why is in
    /// its menu, as on any that failed (DOCK-U6).
    @ViewBuilder private func elsewhereRow(_ container: ContainerSummary) -> some View {
        if panel.failures.shows(container.Id) {
            HStack(spacing: 4) {
                row(container, inProject: false)
                Text(verbatim: DockerAttention.trouble(of: container)?.detail ?? "failed").font(.system(size: ChromeMetrics.text(10.5)))
                    .foregroundStyle(TabStatusStyle.failed).lineLimit(1).fixedSize()
                    .accessibilityIdentifier("docker.panel.failed.\(container.name)")
                Button {
                    panel.dismissFailure(container.Id)
                } label: {
                    Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).foregroundStyle(theme.text3)
                        .frame(width: 16, height: 16).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("Dismiss: off the list until it runs again")
                .accessibilityLabel(Text(verbatim: "Dismiss \(container.name)"))
            }
            .padding(.trailing, 8)
        } else {
            row(container, inProject: false)
        }
    }

    private func toggle(_ id: String) {
        if panel.collapsed.contains(id) { panel.collapsed.remove(id) } else { panel.collapsed.insert(id) }
    }

    private func note(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).padding(.horizontal, 12).padding(.top, 8)
    }

    private func down(_ reason: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(docker.runtimeStatus == .starting ? "\(docker.runtime.name) is starting…" : "\(docker.runtime.name) isn't running")
                .font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text)
            Text(verbatim: reason).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 10) {
                if let start = docker.runtime.command(.start, context: docker.endpoint?.context) {
                    Button("Start") {
                        actions.run(start, nil)
                        docker.reconnect()
                    }
                }
                Button("Try Again") { docker.reconnect() }
            }
            .controlSize(.small)
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
    }
}

/// A container's or a project's row in the panel: a click opens it in the
/// right slot (a project's chevron still folds it — DOCK-U5) and stands
/// the keyboard on it, giving the sidebar the keyboard (DOCK-U4). Shown
/// on the right, it is filled; the keyboard's row is outlined, and holds
/// the anchor `m` opens its menu at.
private struct PanelRowMarks: ViewModifier {
    let id: String
    /// Whether the slot was given it: filled while the slot shows.
    let picked: Bool
    @ObservedObject var panel: DockerPanelModel
    @ObservedObject var theme: ChromeTheme
    let open: () -> Void

    func body(content: Content) -> some View {
        let keyed = panel.keyRow == id
        content
            .background(RoundedRectangle(cornerRadius: 6).fill(picked && panel.slotVisible ? theme.rowSel : .clear).padding(.horizontal, 4))
            .overlay(RoundedRectangle(cornerRadius: 6).stroke(theme.accentText.opacity(keyed ? 0.8 : 0), lineWidth: 1.5).padding(.horizontal, 4))
            .background { if keyed { RowMenuAnchor(panel.keyAnchor) } }
            .contentShape(Rectangle())
            .onTapGesture {
                open()
                panel.clicked(id)
            }
            .accessibilityAddTraits(.isButton)
            .accessibilityAddTraits(keyed ? .isSelected : [])
    }
}

/// The container or compose project picked in the panel, in the
/// right-hand pane: one at a time, in the one slot (DOCK-U5).
package struct DockerSlotView: View {
    @ObservedObject package var panel: DockerPanelModel
    @ObservedObject package var docker: DockerModel
    @ObservedObject package var theme: ChromeTheme
    package let actions: DockerActions
    /// A project's line saying what Up on Free Ports moved.
    package let ports: ComposePortStore
    /// A project's line saying which services' images are newer.
    package let updates: DockerImageUpdates

    package init(
        panel: DockerPanelModel, docker: DockerModel, theme: ChromeTheme, actions: DockerActions, ports: ComposePortStore = .shared,
        updates: DockerImageUpdates = .shared
    ) {
        self._panel = ObservedObject(wrappedValue: panel)
        self._docker = ObservedObject(wrappedValue: docker)
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
        self.ports = ports
        self.updates = updates
    }

    /// The slot's log tab: its options kept for the window, Save As
    /// through the page's save panel, ⌘F to its filter (DOCK-U1).
    private var logParts: DockerLogPaneParts {
        DockerLogPaneParts(options: $panel.logOptions, save: panel.saveLog, focusFilter: panel.focusLogFilter)
    }

    package var body: some View {
        if let id = panel.picked, let container = docker.container(id) {
            ContainerDetailView(
                container: container, session: panel.session(for: id), tab: $panel.tab, docker: docker, theme: theme, actions: actions,
                verbs: { panel.verbs(container) }, logs: logParts
            )
            .id(id)
            .environment(\.dockerShown, panel.slotVisible)
        } else if let name = panel.pickedProject, let project = panel.project(named: name) {
            ProjectDetailView(
                project: project, session: panel.projectSession(for: name), tab: $panel.projectTab, docker: docker, ports: ports, updates: updates,
                theme: theme, actions: actions, verbs: { panel.projectVerbs(project) }, serviceVerbs: { panel.serviceVerbs($0, project) },
                facts: panel.facts(project), pick: { actions.showContainer($0) }, logs: logParts,
                planError: project.planned ? panel.checkoutCompose.error : nil
            )
            .id("project:" + name)
            .environment(\.dockerShown, panel.slotVisible)
        } else {
            Text("Pick a container or a project in the Docker panel.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}
