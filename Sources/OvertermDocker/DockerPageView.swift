import SwiftUI

/// The Docker page (⌥⌘P): over the body like Settings, in its turn. The
/// sections and the engine down the left, the list in the middle, the
/// selected container at the right. Single letters act while the list has
/// the keyboard (DockerKey; `?` lists them).
package struct DockerPageView: View {
    @ObservedObject package var page: DockerPageModel
    @ObservedObject package var docker: DockerModel
    /// The window's checkout's compose project before it runs (the page's
    /// `planned`), observed so the list follows it.
    @ObservedObject package var checkoutCompose: ComposeFileModel
    /// What the registries said: the Images header's count, the projects'
    /// marks.
    @ObservedObject package var updates: DockerImageUpdates
    @ObservedObject package var theme: ChromeTheme
    /// Apple's `container`: whether its section is listed, and its count.
    @ObservedObject private var apple: AppleContainerModel
    /// The containers' names (Settings ▸ Docker ▸ Domains): the rows say them.
    @ObservedObject private var domains = DockerDomains.shared
    package let actions: DockerActions

    package enum Focus: Hashable { case list, filter }
    @FocusState private var focus: Focus?

    package init(page: DockerPageModel, docker: DockerModel, checkoutCompose: ComposeFileModel, updates: DockerImageUpdates, theme: ChromeTheme, actions: DockerActions) {
        self._page = ObservedObject(wrappedValue: page)
        self._docker = ObservedObject(wrappedValue: docker)
        self._checkoutCompose = ObservedObject(wrappedValue: checkoutCompose)
        self._updates = ObservedObject(wrappedValue: updates)
        self._theme = ObservedObject(wrappedValue: theme)
        self._apple = ObservedObject(wrappedValue: page.apple)
        self.actions = actions
    }

    /// The sections listed: Apple Containers only while the tool is there.
    private var sections: [DockerPageModel.Section] {
        DockerPageModel.Section.allCases.filter { $0 != .apple || apple.isInstalled }
    }

    package var body: some View {
        HStack(spacing: 0) {
            sidebar.frame(width: 210).background(theme.panelGround)
            Rectangle().fill(theme.border).frame(width: 1)
            main
        }
        .background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
        // Hidden, its views live on: what they read waits for this.
        .environment(\.dockerShown, page.visible)
        .overlay { if page.cheatSheet { cheatSheet } }
        .overlay(alignment: .top) {
            if page.command != nil {
                ResourceCommandBarView(
                    bar: $page.command, theme: theme, placeholder: "images · containers status:running · /web", identifier: "docker.command",
                    onRun: { page.runCommand() }, onClose: { page.closeCommand() }
                )
                .padding(.top, 70)
            }
        }
        .sheet(isPresented: $page.cleaning) { DockerCleanUpSheet(page: page, docker: docker, theme: theme) }
        .sheet(isPresented: Binding(get: { page.runSpec != nil }, set: { if !$0 { page.runSpec = nil } })) {
            if let spec = page.runSpec { DockerRunSheet(spec: spec, page: page, docker: docker, actions: actions) }
        }
        .sheet(isPresented: Binding(get: { page.profileChoice != nil }, set: { if !$0 { page.profileChoice = nil } })) {
            ComposeProfilesSheet(page: page, endpoint: docker.endpoint)
        }
        .sheet(isPresented: Binding(get: { page.containerSettings != nil }, set: { if !$0 { page.containerSettings = nil } })) {
            if let settings = page.containerSettings { DockerSettingsSheet(settings: settings, page: page, docker: docker, actions: actions) }
        }
        .onChange(of: page.focusList) { _, _ in focus = .list }
        .onChange(of: page.focusFilter) { _, _ in focus = .filter }
        .onAppear { focus = .list }
    }

    // MARK: The left

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(sections) { section in
                Button {
                    page.section = section
                } label: {
                    HStack(spacing: 8) {
                        // A column of their own: the glyphs differ in width.
                        Image(systemName: section.symbol).frame(width: 18)
                        Text(section.title)
                        Spacer()
                        if let count = count(section) {
                            Text(verbatim: "\(count)").foregroundStyle(theme.text3).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                        }
                    }
                    .foregroundStyle(page.section == section ? theme.text : theme.text2)
                    .padding(.horizontal, 10)
                    .frame(height: ChromeMetrics.row(30))
                    .background(RoundedRectangle(cornerRadius: 7).fill(page.section == section ? theme.selected : .clear))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            Spacer()
            if let clients = page.mcpClients, !clients.isEmpty { mcpToolkit(clients).padding(.bottom, 10) }
            DockerDiskSummary(docker: docker, theme: theme).padding(.bottom, 8)
            Button {
                page.cleaning = true
            } label: {
                Label("Clean Up…", systemImage: "sparkles").font(.system(size: ChromeMetrics.text(12))).frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 10).frame(height: ChromeMetrics.row(28)).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.text2)
            .disabled(!docker.connection.isRunning)
            .help("What nothing uses, listed before it goes (c)")
            .accessibilityIdentifier("docker.cleanUp")
            DockerDomainsCard(theme: theme, settings: actions.settings).padding(.bottom, 8)
            engine
        }
        .padding(12)
    }

    /// A section's count, once it has been read.
    private func count(_ section: DockerPageModel.Section) -> Int? {
        switch section {
        case .containers: docker.containers.count
        case .images: docker.images.isEmpty ? nil : docker.images.count
        case .volumes: docker.volumes.isEmpty ? nil : docker.volumes.count
        case .networks: docker.networks.isEmpty ? nil : docker.networks.count
        case .builds: page.builds.isEmpty ? nil : page.builds.count
        case .models: page.models.map(\.models.count)
        case .apple: apple.read.contains(.containers) ? apple.containers.count : nil
        }
    }

    private var engineStatus: (kind: StatusDotKind, word: String) {
        switch docker.connection {
        case .running: (.good, "Engine running")
        case .connecting: (.pending, "Connecting to the engine")
        case .down: (.failed, "Engine not answering")
        case .off: (.idle, "Engine off")
        }
    }

    /// Overterm's agents and Docker's MCP Toolkit: which reach its servers.
    private func mcpToolkit(_ clients: [MCPToolkitClient]) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("MCP Toolkit").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            ForEach(clients) { client in
                HStack(spacing: 6) {
                    DockerStatusDot(client.connected ? (.good, "Connected") : (.idle, "Not connected"), idle: theme.text3)
                    Text(verbatim: client.name).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(client.installed ? theme.text2 : theme.text3).lineLimit(1)
                    Spacer(minLength: 4)
                    Button(client.connected ? "Disconnect" : "Connect") { page.toggleMCP(client) }
                        .buttonStyle(.borderless).font(.system(size: ChromeMetrics.text(11)))
                        .help(DockerMCPToolkit.command(client, connect: !client.connected) + " — in a terminal tab; it changes \(client.name)'s config")
                }
            }
        }
        .padding(.horizontal, 10)
        .accessibilityIdentifier("docker.mcpToolkit")
    }

    /// Which engine, whether it answers, and what can be done to it.
    private var engine: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                DockerStatusDot(engineStatus, idle: theme.text3)
                Text(verbatim: docker.runtime.name).font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text).lineLimit(1)
                remoteMark
                DockerEngineClassMark(docker: docker)
                Spacer(minLength: 0)
                Menu {
                    ForEach([DockerRuntime.Action.start, .stop, .restart], id: \.self) { action in
                        if let command = docker.runtime.command(action, context: docker.endpoint?.context) {
                            Button("\(action.rawValue.capitalized) \(docker.runtime.name)" as String) { actions.run(command, nil) }
                        }
                    }
                    let extras = docker.runtime.extras(context: docker.endpoint?.context)
                    if !extras.isEmpty {
                        Divider()
                        ForEach(extras, id: \.title) { extra in Button(extra.title) { actions.run(extra.command, nil) } }
                    }
                    Divider()
                    if case .ssh(let target) = docker.endpoint?.address {
                        ForEach(target.commands, id: \.title) { command in Button(command.title) { actions.run(command.command, nil) } }
                    } else {
                        Button("Edit Engine Settings…") { page.editEngineConfig() }
                            .help("\(docker.runtime.configFile(context: docker.endpoint?.context)?.path ?? "") — applied when it restarts" as String)
                    }
                    Divider()
                    contexts
                    Divider()
                    Button("Connect Again") { docker.reconnect() }
                    Button("Docker Settings…") { actions.settings() }
                } label: {
                    Image(systemName: "ellipsis").font(.system(size: ChromeMetrics.text(11))).frame(width: 20, height: 18)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .accessibilityLabel("Engine Actions")
                .accessibilityIdentifier("docker.engineMenu")
            }
            Text(verbatim: engineDetail).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(2)
        }
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.rowHover.opacity(0.6)))
        // A remote engine's card is outlined: the page acts over there.
        .overlay {
            if docker.endpoint?.remoteHost != nil { RoundedRectangle(cornerRadius: 8).stroke(theme.orangeText.opacity(0.55)) }
        }
    }

    /// The CLI's contexts: one picked is Overterm's alone (`docker.context`).
    /// A picker (DOCK-U10): the menu ticks the one in use itself.
    @ViewBuilder private var contexts: some View {
        Picker(
            "Context",
            selection: Binding(
                get: { Settings.shared.dockerContext },
                set: { name in Settings.shared.set("docker.context", name.isEmpty ? nil : SettingValue.string(name)) })
        ) {
            Text("The CLI's Current Context").tag("")
            ForEach(DockerEndpoint.contexts().map(\.name), id: \.self) { name in Text(verbatim: name).tag(name) }
        }
        .pickerStyle(.inline)
        .accessibilityIdentifier("docker.contexts")
    }

    /// A remote engine's mark on the card (DOCK-U10): every verb on the
    /// page reaches that host, not this Mac.
    @ViewBuilder private var remoteMark: some View {
        if let host = docker.endpoint?.remoteHost {
            Text("Remote").font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.orangeText)
                .padding(.horizontal, 5).frame(height: 16)
                .background(Capsule().stroke(theme.orangeText.opacity(0.6)))
                .help(DockerEngineMark.remoteHelp(host: host))
                .accessibilityLabel(Text(verbatim: DockerEngineMark.remoteHelp(host: host)))
                .accessibilityIdentifier("docker.engine.remote")
        }
    }

    private var engineDetail: String {
        switch docker.connection {
        case .running(let api):
            return [
                docker.info?.ServerVersion.map { "Engine \($0)" }, "API \(api)", docker.enginePlatform?.short, docker.endpoint?.context,
                docker.publishedHost.map { "on \($0)" },
            ]
            .compactMap { $0 }.joined(separator: " · ")
        case .connecting: return "Connecting…"
        case .down: return docker.runtimeStatus == .starting ? "Starting…" : "Not answering"
        case .off: return "Off"
        }
    }

    /// A detail's log tab: its options kept for the window, Save As through
    /// the page's save panel, ⌘F to its filter (DOCK-U1).
    private var logParts: DockerLogPaneParts {
        DockerLogPaneParts(
            options: $page.logOptions, save: { [weak page] name, text in page?.saveLogs(name, text) }, focusFilter: page.focusLogFilter)
    }

    // MARK: The middle

    private var main: some View {
        VStack(spacing: 0) {
            header
            if let error = page.error { banner(error) }
            if let cleaned = page.cleaned { note(cleaned) }
            if let transferring = page.transferring {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(verbatim: transferring + "…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                    Spacer()
                }
                .padding(.horizontal, 20).padding(.vertical, 6)
            }
            Rectangle().fill(theme.border).frame(height: 1)
            // Apple's tool is its own: whether Docker answers or not.
            if page.section == .apple {
                AppleContainersView(page: page, apple: apple, theme: theme, actions: actions)
            } else {
                dockerMain
            }
        }
    }

    @ViewBuilder private var dockerMain: some View {
        switch docker.connection {
        case .running where page.section == .images:
            DockerImagesView(page: page, docker: docker, updates: updates, scans: page.scans, theme: theme, actions: actions)
        case .running where page.section == .volumes: DockerVolumesView(page: page, docker: docker, theme: theme, actions: actions)
        case .running where page.section == .networks: DockerNetworksView(page: page, docker: docker, theme: theme, actions: actions)
        case .running where page.section == .builds: DockerBuildsView(page: page, theme: theme, actions: actions)
        case .running where page.section == .models: DockerModelsView(page: page, theme: theme, actions: actions)
        case .running:
            if page.isEmpty {
                empty(
                    "No containers", DockerPageModel.noContainersDetail,
                    actions: DockerPageModel.EmptyAction.allCases.map { action in
                        ResourceStateAction(action.title, help: action.help, isDefault: action == .run) { page.perform(action) }
                    })
            } else {
                // The list keeps its place whether or not the detail is
                // beside it: moved into another container, SwiftUI made
                // it again, and its table took the keyboard and the
                // scroll position with it on the first click.
                ResourceDetailSplit(page: "docker") {
                    list
                    if page.showDetail, let container = page.detailed {
                        ResourceDetailPane(theme: theme) {
                            ContainerDetailView(
                                container: container, session: page.session(for: container.Id), tab: $page.detailTab,
                                docker: docker, theme: theme, actions: actions, verbs: { page.verbs(for: container) }, logs: logParts,
                                shell: ContainerShellParts(
                                    terminals: page.terminals, open: { page.openShellHere(container) }, close: { page.closeShell(container.Id) },
                                    move: { page.moveShellToTab(container.Id) })
                            )
                            .id(container.Id)
                        }
                    } else if page.showDetail, let project = page.detailedProject {
                        ResourceDetailPane(theme: theme) {
                            ProjectDetailView(
                                project: project, session: page.projectSession(for: project.name), tab: $page.projectTab, docker: docker,
                                ports: page.ports, updates: updates, theme: theme, actions: actions, verbs: { page.verbs(for: project) },
                                serviceVerbs: { page.verbs(for: $0, in: project) }, facts: page.composeFacts(for: project),
                                pick: { page.selection = [$0.Id] }, logs: logParts,
                                planError: project.planned ? checkoutCompose.error : nil
                            )
                            .id(project.name)
                        }
                    } else if page.showDetail, let session = page.detailedSession {
                        ResourceDetailPane(theme: theme) {
                            TestcontainersSessionView(session: session, page: page, theme: theme, actions: actions)
                                .id(DockerPageModel.sessionTag(session.id))
                        }
                    }
                }
            }
        case .connecting:
            ResourceLoadingView("Connecting to \(docker.runtime.name)…", identifier: "docker.connecting", theme: theme)
        case .down(let reason):
            down(reason)
        case .off:
            empty(
                "Docker isn't connected", AppEnvironment.isIsolated ? "This run reaches no Docker." : "Settings ▸ Docker has it off, or no engine set.")
        }
    }

    private var running: Int { docker.containers.filter { $0.state == .running }.count }

    private var header: some View {
        HStack(spacing: 10) {
            Text(page.section.title).font(.system(size: ChromeMetrics.text(20), weight: .semibold)).foregroundStyle(theme.text)
            if docker.connection.isRunning, page.section == .containers {
                Text(verbatim: "\(running) running · \(docker.containers.count)").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
            }
            if page.section == .builds, case let building = page.builds.filter(\.running).count, building > 0 {
                Text(verbatim: "\(building) running · \(page.builds.count)").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                    .accessibilityIdentifier("docker.builds.running")
            }
            if docker.connection.isRunning, page.section == .images, let lastRun = updates.lastRun {
                let counts = updates.counts(of: docker.images)
                // Its age moves on while it shows, once a minute.
                TimelineView(.everyMinute) { _ in
                    Text(verbatim: DockerImageUpdates.headline(counts) + " · checked " + UsageFormat.age(lastRun))
                        .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(counts.available > 0 ? theme.accentText : theme.text3).lineLimit(1)
                        .help(
                            "What each image's registry said at the last check. Not checked: asked of no registry yet. Differs: its registry has another image, and this one may have been built here."
                        )
                }
                .accessibilityIdentifier("docker.updates")
            }
            if let said = page.keySaid {
                Text(verbatim: said).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.tail)
                    .help("What the key would have done can't be done now: the reason its menu item is greyed with")
                    .accessibilityIdentifier("docker.keySaid")
            }
            Spacer(minLength: 12)
            if page.section == .containers {
                Toggle("Running only", isOn: $page.runningOnly).toggleStyle(.checkbox).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            }
            if docker.connection.isRunning, page.section == .images { updateButtons }
            if docker.connection.isRunning, page.section == .volumes {
                Button("New Volume…") { page.newVolumeAsking() }.font(.system(size: ChromeMetrics.text(12)))
                    .help("An empty volume, by a name you give").accessibilityIdentifier("docker.newVolume")
            }
            if docker.connection.isRunning, page.section == .networks {
                Button("New Network…") { page.newNetworkAsking() }.font(.system(size: ChromeMetrics.text(12)))
                    .help("A bridge network, by a name you give").accessibilityIdentifier("docker.newNetwork")
            }
            HStack(spacing: 4) {
                Image(systemName: "line.3.horizontal.decrease").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                TextField("Filter  /", text: $page.filter)
                    .textFieldStyle(.plain)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .focused($focus, equals: .filter)
                    .onSubmit { focus = .list }
                    .onExitCommand {
                        page.filter = ""
                        focus = .list
                    }
                    .accessibilityLabel(Text(verbatim: "Filter " + page.section.title))
                    .accessibilityIdentifier("docker.filter")
            }
            .padding(.horizontal, 8)
            .frame(width: 240, height: 26)
            .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
            .help(ResourceFilterWord.tooltip(DockerFilterKey.help, example: DockerKey.filterExample))
            Button {
                page.cheatSheet.toggle()
            } label: {
                Image(systemName: "keyboard").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            }
            .buttonStyle(.plain)
            .help("Keys (?)")
            .accessibilityLabel("Keys")
            .accessibilityIdentifier("docker.keysButton")
        }
        .padding(.horizontal, 20)
        .frame(height: 56)
    }

    /// Check for Updates — every image, whatever the filter shows — and,
    /// once some have one, Pull Updates. Checking, how far it is.
    @ViewBuilder private var updateButtons: some View {
        if updates.running {
            HStack(spacing: 6) {
                ProgressView().controlSize(.small)
                Text(verbatim: "Checking \(updates.done) of \(updates.total)…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                Button("Stop") { updates.cancel() }
                    .font(.system(size: ChromeMetrics.text(12)))
                    .help("Stops asking: what was asked stays")
                    .accessibilityIdentifier("docker.checkUpdates.stop")
            }
        } else {
            Button("Check for Updates") { page.checkUpdates(images: docker.images) }
                .font(.system(size: ChromeMetrics.text(12)))
                .disabled(docker.images.isEmpty)
                .help(
                    "Asks each image's registry through docker buildx imagetools — over the network; each counts as a pull on Docker Hub (\(DockerKey.checkUpdates.key))"
                )
                .accessibilityIdentifier("docker.checkUpdates")
        }
        if !updates.running, !updates.images(withUpdates: docker.images).isEmpty {
            Button("Pull Updates") { page.pullUpdates(images: docker.images) }
                .font(.system(size: ChromeMetrics.text(12)))
                .help("Pulls each image whose registry has a newer one: Docker Hub's through the engine, another registry's in a terminal tab, where docker signs in")
                .accessibilityIdentifier("docker.pullUpdates")
        }
    }

    /// What went well, said once.
    private func note(_ text: String) -> some View {
        ResourceBanner(text, tone: .done, actions: [ResourceStateAction("Dismiss") { page.cleaned = nil }], identifier: "docker.cleaned", theme: theme)
    }

    private func banner(_ error: String) -> some View {
        ResourceBanner(
            error, actions: [ResourceStateAction("Dismiss") { page.error = nil }], identifier: "docker.error", copy: { actions.copy($0) }, theme: theme)
    }

    private var list: some View {
        let groups = page.groups
        return VStack(alignment: .leading, spacing: 0) {
            DockerListColumns(sort: $page.sort, theme: theme)
                .padding(.horizontal, 20)
            if groups.isEmpty {
                Text(verbatim: page.filter.isEmpty ? "No container is running." : DockerResourceLists.nothingMatches(page.filter)).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(
                    theme.text3
                )
                .padding(.horizontal, 20).padding(.vertical, 8)
                .accessibilityIdentifier("docker.list.empty")
                Spacer(minLength: 0)
            } else {
                // An AppKit table of the same rows (DockerContainerTable): as a
                // SwiftUI List, 160 containers took 39 ms a scroll step.
                let named = domains.urlsByContainer
                DockerContainerTable(
                    rows: DockerTableRow.rows(groups, collapsed: page.collapsed), selection: $page.selection,
                    cell: { row in rowView(row) }, verbs: { ids in listVerbs(ids, in: groups) },
                    copy: {
                        let names = page.selectedContainers.map(\.name)
                        guard !names.isEmpty else { return }
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(names.joined(separator: "\n"), forType: .string)
                    }, accessibilityIdentifier: "docker.list",
                    accessibilityLabel: { row in row.accessibilityLabel + (named[row.id].map { ", at " + $0 } ?? "") }
                )
                .with { $0.export = page.listExport }
            }
        }
    }

    /// A row of the list, with what the page's views have around them —
    /// a table's cell is its own SwiftUI root, and inherits none of it.
    private func rowView(_ row: DockerTableRow) -> AnyView {
        let view: AnyView
        switch row {
        case .group(let group):
            view = AnyView(
                DockerProjectRow(
                    group: group, folded: page.collapsed.contains(group.id), busy: page.busy.contains(group.id), theme: theme,
                    fold: { page.toggleFold(group.id) }, act: { verb in if let project = group.project { page.compose(verb, project) } },
                    usage: page.usage(of: group), columns: true, updates: group.project.map { updates.summary(of: $0).available.count } ?? 0
                ))
        case .container(let container, let group):
            view = AnyView(
                DockerContainerRow(
                    container: container, inProject: group.project != nil || group.session != nil, busy: page.busy.contains(container.Id),
                    docker: docker,
                    theme: theme, open: actions.open, remoteHost: docker.publishedHost, usage: page.usage(of: container), columns: true
                ))
        case .service(let service, let group):
            view = AnyView(DockerPlannedServiceRow(service: service, theme: theme, folder: group.project?.workingDir, columns: true))
        }
        return AnyView(
            view
                .padding(.horizontal, 8)
                .environment(\.dockerShown, page.visible)
                .environment(\.colorScheme, theme.isDark ? .dark : .light))
    }

    /// The right-click menu's verbs for the rows clicked: the selection
    /// when the click was on it, else the one row.
    private func listVerbs(_ ids: Set<String>, in groups: [DockerListGroup]) -> [ResourceVerb] {
        let containers = groups.flatMap(\.containers).filter { ids.contains($0.Id) }
        if let first = containers.first { return page.verbs(for: first, targets: containers.count > 1 ? containers : nil) }
        guard let id = ids.first, let group = groups.first(where: { $0.id == id || $0.services.contains { DockerPageModel.serviceTag($0) == id } })
        else { return [] }
        if let project = group.project { return page.verbs(for: project) }
        if let session = group.session { return page.verbs(for: session) }
        return []
    }

    private func empty(_ title: String, _ detail: String, actions: [ResourceStateAction] = []) -> some View {
        ResourceStateView(symbol: "shippingbox", title: title, detail: detail, markdown: true, actions: actions, identifier: "docker.empty", theme: theme)
    }

    private func down(_ reason: String) -> some View {
        var buttons: [ResourceStateAction] = []
        if let start = docker.runtime.command(.start, context: docker.endpoint?.context) {
            buttons.append(
                ResourceStateAction("Start \(docker.runtime.name)", isDefault: true) {
                    actions.run(start, nil)
                    docker.reconnect()
                })
        }
        buttons.append(ResourceStateAction("Try Again") { docker.reconnect() })
        return ResourceStateView(
            symbol: "shippingbox", title: docker.runtimeStatus == .starting ? "\(docker.runtime.name) is starting…" : "\(docker.runtime.name) isn't running",
            detail: reason, selectable: true, actions: buttons, identifier: "docker.down", theme: theme)
    }

    /// What `?` lists under the keys (CON-U5).
    package static let filterWords = DockerFilterKey.help

    private var cheatSheet: some View {
        ResourceKeySheet<DockerKey>(
            theme: theme, identifier: "docker.keys", title: "Keys on the Docker page", windowCommands: ["docker."], filterWords: Self.filterWords
        ) {
            page.cheatSheet = false
        }
    }
}

/// What the engine card says of a remote engine (DOCK-U10). Pure.
/// The engine's class on its card (DOCK-G1): Production in production's
/// red, Read-only when its entry says `writable: false`; nothing for a
/// local or remote engine that isn't. Its own view, so a settings change
/// redraws the mark alone.
package struct DockerEngineClassMark: View {
    @ObservedObject package var docker: DockerModel
    @ObservedObject private var settings = Settings.shared

    package init(docker: DockerModel) { self.docker = docker }

    package var body: some View {
        if let engine = docker.engineGuard, let label = engine.label {
            let red = Color(nsColor: WriteConfirmation.productionRed)
            let colour = engine.isProduction ? red : Color.secondary
            Text(verbatim: label).font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(colour)
                .padding(.horizontal, 5).frame(height: 16)
                .background(Capsule().stroke(colour.opacity(0.7)))
                .help(DockerEngineMark.classHelp(engine))
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Text(verbatim: label + " — " + DockerEngineMark.classHelp(engine)))
                .accessibilityIdentifier("docker.engine.class")
        }
    }
}

package enum DockerEngineMark {
    /// What the class mark's tooltip says. Pure.
    package static func classHelp(_ engine: DockerEngineGuard) -> String {
        var said = engine.isProduction ? "\(engine.name) is production: removes, down, Clean Up and shells ask for its name typed; stop and restart ask first" : ""
        if !engine.writable { said += (said.isEmpty ? "" : ". ") + "\(engine.name) is read-only for Overterm (docker.engines)" }
        return said
    }


    package static func remoteHelp(host: String) -> String {
        "A remote engine on \(host): every verb on this page reaches it there, not this Mac"
    }
}
