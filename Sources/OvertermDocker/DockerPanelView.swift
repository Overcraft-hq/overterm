import Combine
import SwiftUI

/// A window's Docker panel and the container it shows on the right: which
/// checkout the selected tab is in, the container picked, its tab.
@MainActor
package final class DockerPanelModel: ObservableObject {
    /// The selected tab's checkout (its repository's root, else its folder).
    @Published package var checkout: URL?
    /// The container in the right-hand pane.
    @Published package var picked: String?
    @Published package var tab: ContainerTab = .logs
    /// Whether that pane shows it now (the window says).
    @Published package var slotVisible = false
    /// Whether the sidebar shows the panel now (the window says): its
    /// views live on while it is collapsed.
    @Published package var panelVisible = false
    @Published package var error: String?
    @Published package var collapsed: Set<String> = []
    /// What can be done to a container or a project here: the page's verbs,
    /// with the panel starting and stopping (its errors are its own). The
    /// window sets them.
    package var verbs: (ContainerSummary) -> [ResourceVerb] = { _ in [] }
    package var projectVerbs: (ComposeProject) -> [ResourceVerb] = { _ in [] }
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

    package init(docker: DockerModel = .shared, checkoutCompose: ComposeFileModel? = nil) {
        self.docker = docker
        self.checkoutCompose = checkoutCompose ?? ComposeFileModel(docker: docker)
        streams = Publishers.CombineLatest3($picked, $tab, $slotVisible)
            .sink { [weak self] _ in
                // @Published fires before the values land.
                DispatchQueue.main.async { self?.updateStreams() }
            }
    }

    package func updateStreams() {
        guard let id = picked else {
            session?.close()
            session = nil
            return
        }
        session(for: id).follow(tab, shown: slotVisible)
    }

    /// Whether a log shows in the slot now: ⌘F there is its filter's.
    package var showsLog: Bool { slotVisible && picked != nil && tab == .logs }

    /// The checkout's compose projects: its stack.
    package var here: [ComposeProject] { checkout.map { docker.projects(in: $0) } ?? [] }

    /// What else runs: containers of other projects, or of none. Not
    /// Testcontainers': a test run's dozen would bury the rest (`runs`).
    package var others: [ContainerSummary] {
        let mine = Set(here.flatMap(\.containers).map(\.Id))
        return docker.containers.filter { $0.state.isUp && !mine.contains($0.Id) && !Testcontainers.isMember($0) }
    }

    /// The test runs with something running, the newest first: one row.
    package var runs: [TestcontainersSession] { docker.testcontainers.filter { $0.running > 0 } }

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
        let made = ContainerSession(id: id, docker: docker)
        session = made
        return made
    }

    package func act(_ action: DockerEngine.ContainerAction, on containers: [ContainerSummary]) {
        for container in containers {
            Task {
                do {
                    try await docker.perform(action, on: container.Id)
                } catch {
                    self.error = "\(action.rawValue.capitalized) \(container.name): \(error.localizedDescription)"
                }
            }
        }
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
                Text(verbatim: error).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(TabStatusStyle.failed).lineLimit(3)
                    .padding(.horizontal, 12).padding(.bottom, 6)
                    .onTapGesture { panel.error = nil }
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
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                section("This checkout")
                let here = panel.here
                let plan = panel.plan
                ForEach(here) { project in
                    let group = DockerListGroup(project: project, containers: project.containers)
                    DockerProjectRow(
                        group: group, folded: panel.collapsed.contains(group.id), busy: false, theme: theme,
                        fold: { toggle(group.id) }, act: { _ in }, compact: true, updates: updates.summary(of: project).available.count
                    )
                    .padding(.horizontal, 8)
                    .contextMenu { ResourceVerbMenu(verbs: panel.projectVerbs(project)) }
                    if !panel.collapsed.contains(group.id) {
                        ForEach(project.containers) { container in row(container, inProject: true) }
                    }
                }
                if let plan { planned(plan) }
                if here.isEmpty, plan == nil { nothingHere }
                if settings.bool("docker.showAllContainers") {
                    let others = panel.others
                    let runs = panel.runs
                    if !others.isEmpty || !runs.isEmpty {
                        section("Running elsewhere")
                        ForEach(others) { container in row(container, inProject: false) }
                        if let newest = runs.first { testRuns(runs, newest: newest) }
                    }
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
        .contextMenu { ResourceVerbMenu(verbs: verbs) }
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
        .help("On the Docker page")
        .accessibilityIdentifier("docker.panel.testcontainers")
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
        Button {
            show(container)
        } label: {
            DockerContainerRow(container: container, inProject: inProject, busy: false, docker: docker, theme: theme, open: actions.open, compact: true)
                .padding(.horizontal, 8)
                .background(RoundedRectangle(cornerRadius: 6).fill(panel.picked == container.Id && panel.slotVisible ? theme.rowSel : .clear))
                .padding(.horizontal, 4)
        }
        .buttonStyle(.plain)
        .contextMenu { ResourceVerbMenu(verbs: panel.verbs(container)) }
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

/// The container picked in the panel, in the right-hand pane.
package struct DockerSlotView: View {
    @ObservedObject package var panel: DockerPanelModel
    @ObservedObject package var docker: DockerModel
    @ObservedObject package var theme: ChromeTheme
    package let actions: DockerActions

    package init(panel: DockerPanelModel, docker: DockerModel, theme: ChromeTheme, actions: DockerActions) {
        self._panel = ObservedObject(wrappedValue: panel)
        self._docker = ObservedObject(wrappedValue: docker)
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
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
        } else {
            Text("Pick a container in the Docker panel.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}
