import Combine
import SwiftUI

/// A compose project a detail shows: its services' logs merged by time,
/// each line with its service — what `docker compose logs -f` prints, read
/// only while its Logs tab is on screen.
@MainActor
package final class ProjectSession: ObservableObject {
    package let name: String
    package let feed = LogFeed()
    /// The one service the Logs tab shows, or all of them merged; every
    /// service is followed either way, so all come back at once. A session
    /// is the project's while it is selected: another starts with all.
    @Published package var service: String? {
        didSet {
            guard service != oldValue, let project = docker.projects.first(where: { $0.name == name }) else { return }
            feed.terminalCommand = terminalCommand(project)
        }
    }

    private let docker: DockerModel
    private var followers: [String: LogFollower] = [:]
    private var watching: AnyCancellable?
    private var wanted = false

    package init(name: String, docker: DockerModel = .shared) {
        self.name = name
        self.docker = docker
        if let project = docker.projects.first(where: { $0.name == name }) { feed.terminalCommand = terminalCommand(project) }
        // A service started (or scaled) is followed; one restarted again
        // from where it stopped.
        watching = docker.$projects
            .dropFirst()
            .sink { [weak self] _ in DispatchQueue.main.async { self?.sync() } }
    }

    package func follow(shown: Bool) {
        wanted = shown
        sync()
    }

    private func sync() {
        // Selected before it ran: its command once it exists.
        if feed.terminalCommand == nil, let project = docker.projects.first(where: { $0.name == name }) { feed.terminalCommand = terminalCommand(project) }
        guard wanted, let project = docker.projects.first(where: { $0.name == name }) else {
            followers.values.forEach { $0.stop() }
            updateFollowing()
            return
        }
        for container in project.containers where !container.isOneOff && container.state == .running {
            let follower = followers[container.Id] ?? make(container)
            if !follower.following { follower.start(tail: 200) }
        }
        updateFollowing()
    }

    /// What "Follow Logs in a Tab" types: the service shown, or all.
    private func terminalCommand(_ project: ComposeProject) -> String {
        DockerCommands.compose(project, "logs -f --tail 100", services: service.map { [$0] } ?? [], endpoint: docker.endpoint)
    }

    private func make(_ container: ContainerSummary) -> LogFollower {
        let source = DockerLogSource(id: container.Id, service: container.composeService ?? container.name, docker: docker)
        let follower = LogFollower(source: source, feed: feed, merging: true)
        follower.onChange = { [weak self] in self?.updateFollowing() }
        followers[container.Id] = follower
        return follower
    }

    private func updateFollowing() {
        let any = followers.values.contains { $0.following }
        if feed.following != any { feed.following = any }
    }

    /// Older lines asked of the engine now (`loadOlder`).
    @Published package private(set) var loadingOlder = false
    /// Every service's engine gave its whole log: the logs' start shows.
    @Published package private(set) var reachedStart = false
    private var olderLoad: Task<Void, Never>?

    /// Scrolled to the oldest line: what each service's container has
    /// before its own oldest line shown — a quiet service's is hours before
    /// a chatty one's, and one time for all would skip the chatty one's
    /// lines in between — merged by time among the rest
    /// (`LogFeed.insertOlder`): as many as the feed has room for, up to
    /// `ContainerSession.olderTail` a container. The start only once every
    /// container's engine gave its whole log.
    package func loadOlder() {
        // Asked by what each has shown: a service whose first lines are
        // still on their way in would be asked for all of them again.
        feed.flush()
        guard !loadingOlder, !reachedStart, !feed.lines.isEmpty, feed.lines.count < LogFeed.keep else { return }
        let sources = followers.values.compactMap { $0.source as? DockerLogSource }
        guard !sources.isEmpty else { return }
        let wanted = min(ContainerSession.olderTail, LogFeed.keep - feed.lines.count)
        // Each one's lines shown, by the container its lines carry: a
        // service's replicas share its name, and one's oldest line would
        // hide the others' older ones.
        let asks = sources.map { source in (source, feed.lines.filter { $0.container == source.id }) }
        loadingOlder = true
        olderLoad = Task { [weak self] in
            var merged: [LogLine] = []
            var ended = true
            for (source, held) in asks {
                guard let answer = try? await source.lines(olderThan: held, wanted: wanted) else {
                    ended = false
                    continue
                }
                merged = LogFeed.merged(merged, answer.lines)
                if !answer.atStart { ended = false }
            }
            guard let self, !Task.isCancelled else { return }
            self.loadingOlder = false
            self.feed.insertOlder(merged)
            self.reachedStart = ended
        }
    }

    /// What Save As suggests: the project's name, and the service shown.
    package var logFileName: String { DockerLogSource.fileName([name] + (service.map { [$0] } ?? [])) }

    package func close() {
        olderLoad?.cancel()
        wanted = false
        followers.values.forEach { $0.stop() }
        watching = nil
    }
}

/// A compose project, at the side of the list: its state, its verbs, its
/// services' merged logs and the services themselves — before it runs,
/// its services as its compose files say them. The same on the page and
/// in the right slot (the panel's project): whoever shows it hands it its
/// tab, its verbs and what its files say.
package struct ProjectDetailView: View {
    package let project: ComposeProject
    @ObservedObject package var session: ProjectSession
    /// Logs or Services: the page's, or the panel's.
    @Binding package var tab: Tab
    /// Its containers' rows read their platforms here.
    package let docker: DockerModel
    /// Observed for the line saying what Up on Free Ports moved.
    @ObservedObject package var ports: ComposePortStore
    /// Observed for the line saying which services' images are newer in
    /// their registries.
    @ObservedObject package var updates: DockerImageUpdates
    @ObservedObject package var theme: ChromeTheme
    package let actions: DockerActions
    /// What can be done to it (`DockerPageModel.verbs(for:)`), asked as it draws.
    package let verbs: () -> [ResourceVerb]
    /// A service's verbs (`DockerPageModel.verbs(for:in:)`).
    package let serviceVerbs: (ComposeService) -> [ResourceVerb]
    /// What its files say (`DockerPageModel.composeFacts(for:)`): which
    /// services Watch watches, why Compose couldn't read them.
    package let facts: ComposeFacts?
    /// A service's container clicked: its detail.
    package let pick: (ContainerSummary) -> Void
    /// Its log's options, Save As and ⌘F.
    package var logs = DockerLogPaneParts()
    /// What Compose said when it last couldn't read the files, for a
    /// project before it runs.
    package var planError: String? = nil
    /// Which services' images are older than their code (DOCK-N2).
    @ObservedObject package var stale = ComposeStaleImages.shared

    package enum Tab: String, CaseIterable { case logs, services, graph, events }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    DockerStatusDot(DockerStatusStyle.status(project), idle: theme.text3)
                    Text(verbatim: project.name).font(.system(size: ChromeMetrics.text(15), weight: .semibold)).foregroundStyle(theme.text).textSelection(.enabled)
                    Spacer(minLength: 0)
                }
                Text(verbatim: subtitle).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.head)
                updatesLine
                if let kept = ports.override(of: project) { ownPorts(kept) }
                ResourceActionBar(verbs: verbs(), theme: theme).padding(.top, 4)
                if project.planned, let planError {
                    Text(verbatim: planError).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(TabStatusStyle.failed).lineLimit(3)
                        .fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                        .help("What docker compose config said; the services are from the last time it could read the file")
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            if project.planned {
                Rectangle().fill(theme.border).frame(height: 1)
                plannedServices
            } else {
                tabs
            }
        }
        .accessibilityIdentifier("docker.project.detail")
    }

    /// What Up on Free Ports moved for this checkout, and where it is kept.
    private func ownPorts(_ kept: ComposePortOverride) -> some View {
        let summary = kept.summary
        let text = kept.moves.isEmpty ? summary.prefix(1).uppercased() + summary.dropFirst() : "Own ports: " + summary
        return HStack(alignment: .firstTextBaseline, spacing: 6) {
            Image(systemName: "arrow.left.arrow.right").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.accentText).accessibilityHidden(true)
            Text(verbatim: text).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(2).textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
        }
        // One element that reads as the line does.
        .accessibilityElement(children: .combine)
        .help(
            "Up on Free Ports moved these for this checkout — \(ports.file(of: kept).path). Every Up from Overterm uses it; ⋯ ▸ Back to the File's Ports forgets it."
        )
        .accessibilityIdentifier("docker.project.ports")
    }

    /// What Check for Updates found for its services, once it has looked:
    /// newer in the registry, pulled and waiting for an Up, couldn't ask.
    @ViewBuilder private var updatesLine: some View {
        let summary = updates.summary(of: project)
        if summary.checkedAt != nil {
            TimelineView(.everyMinute) { _ in
                if let line = summary.line(ago: { UsageFormat.age($0) }) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Image(systemName: "arrow.down.circle").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.accentText).accessibilityHidden(true)
                        Text(verbatim: line).font(.system(size: ChromeMetrics.text(11)))
                            .foregroundStyle(summary.available.isEmpty && summary.recreate.isEmpty ? theme.text2 : theme.accentText)
                            .lineLimit(3).fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("docker.project.updates")
                }
            }
        }
    }

    private var subtitle: String {
        let folder = project.workingDir.map { ($0 as NSString).abbreviatingWithTildeInPath }
        let count = project.services.count
        let state =
            project.planned
            ? "not created: \(count) service\(count == 1 ? "" : "s")" : "\(project.running) of \(project.expected) running"
        return [folder, state].compactMap { $0 }.joined(separator: "  —  ")
    }

    /// Before it runs: its services as Compose will make them.
    private var plannedServices: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(project.services) { service in
                    DockerPlannedServiceRow(service: service, theme: theme, folder: project.workingDir, indented: false)
                }
            }
            .padding(16)
        }
    }

    private var tabs: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 4) {
                ForEach(Tab.allCases, id: \.self) { item in
                    Button {
                        tab = item
                    } label: {
                        Text(item.rawValue.capitalized)
                            .font(.system(size: ChromeMetrics.text(12), weight: tab == item ? .semibold : .regular))
                            .foregroundStyle(tab == item ? theme.text : theme.text2)
                            .padding(.horizontal, 8).frame(height: ChromeMetrics.row(24))
                            .background(RoundedRectangle(cornerRadius: 6).fill(tab == item ? theme.selected : .clear))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("docker.project.tab.\(item.rawValue)")
                }
                Spacer()
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 8)
            Rectangle().fill(theme.border).frame(height: 1)
            switch tab {
            case .logs:
                LogsPane(
                    feed: session.feed, theme: theme, identifier: "docker", runInTerminal: { [actions] in actions.run($0, nil) },
                    sources: project.services.map(\.name), source: $session.service,
                    ask: { [project, actions] in actions.askAgent(.projectLogLines($0, project)) }, options: logs.options,
                    save: logs.save.map { save -> (String) -> Void in { [session] text in save(session.logFileName, text) } },
                    older: session.reachedStart ? nil : { [weak session] in session?.loadOlder() }, focusFilter: logs.focusFilter, links: project.logLinks)
            case .services: services
            case .graph: ComposeGraphView(project: project, graph: ComposeGraph.of(project, remoteHost: docker.publishedHost), theme: theme, pick: pick)
            case .events: DockerEventsPane(log: docker.eventLog, scope: .project(project.name), theme: theme)
            }
        }
    }

    /// Each service with its verbs on its header and in its right-click
    /// menu, an eye on the ones Watch watches, its containers under it.
    private var services: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                ForEach(project.services) { service in
                    VStack(alignment: .leading, spacing: 4) {
                        let verbs = serviceVerbs(service)
                        HStack(spacing: 6) {
                            Text(verbatim: service.name).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                            if facts?.watched.contains(service.name) == true {
                                Image(systemName: "eye").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                                    .help("develop.watch: Watch syncs or rebuilds it as its files change")
                            }
                            if !service.dependsOn.isEmpty {
                                Text(verbatim: "after " + service.dependsOn.joined(separator: ", ")).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                                    .lineLimit(1)
                            }
                            Spacer(minLength: 8)
                            ResourceActionBar(verbs: verbs, theme: theme, words: 0)
                        }
                        .contentShape(Rectangle())
                        .contextMenu { ResourceVerbMenu(verbs: verbs) }
                        .accessibilityIdentifier("docker.service." + service.name)
                        // Its image older than the code it is built from (DOCK-N2).
                        if let said = ComposeStaleImage.said(service: service.name, changes: stale.found(service, in: project)) {
                            ComposeStaleImageLine(text: said, rebuild: verbs.first { $0.title.hasPrefix("Rebuild") }, theme: theme)
                        }
                        ForEach(service.containers) { container in
                            Button {
                                pick(container)
                            } label: {
                                DockerContainerRow(
                                    container: container, inProject: true, busy: false, docker: docker, theme: theme, open: actions.open,
                                    remoteHost: docker.publishedHost)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    // Read while the row shows, again as its image or its
                    // build folder changes.
                    .task(id: (service.containers.first { !$0.isOneOff }?.ImageID ?? "") + "|" + (facts?.contexts[service.name] ?? "")) {
                        await stale.check(service, in: project, facts: facts, docker: docker)
                    }
                }
                if let problem = facts?.problem {
                    Text(verbatim: "Compose couldn't read its files: " + problem).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(3)
                        .fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                        .help("What docker compose config said: Watch and Up With Profiles… need it")
                }
            }
            .padding(16)
        }
    }

    private func button(_ symbol: String, _ help: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(11))).frame(width: 24, height: 22).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.text2)
        .help(help)
        .accessibilityLabel(Text(verbatim: help))
    }
}

/// Up With Profiles…: one toggle a profile the project's files name, and
/// the command it types. Services in a profile ticked start with the rest;
/// a service named in no profile always does.
package struct ComposeProfilesSheet: View {
    @ObservedObject package var page: DockerPageModel
    package let endpoint: DockerEndpoint?

    package var body: some View {
        if let choice = page.profileChoice {
            VStack(alignment: .leading, spacing: 12) {
                Text(verbatim: "Up “\(choice.project.name)” With Profiles").font(.system(size: ChromeMetrics.text(15), weight: .semibold))
                Text("Services in a profile ticked start with the rest; the ones in none always do.")
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(choice.profiles, id: \.self) { profile in
                        Toggle(isOn: ticked(profile)) {
                            Text(verbatim: profile).font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                        }
                        .toggleStyle(.checkbox)
                    }
                }
                Text(verbatim: choice.command(page.ports, endpoint: endpoint)).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(.secondary)
                    .textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                HStack {
                    Spacer()
                    Button("Cancel") { page.profileChoice = nil }.keyboardShortcut(.cancelAction)
                    Button("Up") { page.upWithProfiles() }
                        .keyboardShortcut(.defaultAction)
                        .disabled(choice.chosen.isEmpty)
                        .accessibilityIdentifier("docker.profiles.up")
                }
            }
            .padding(20)
            .frame(width: 440)
            .accessibilityIdentifier("docker.profiles")
        }
    }

    private func ticked(_ profile: String) -> Binding<Bool> {
        Binding(
            get: { page.profileChoice?.chosen.contains(profile) == true },
            set: { on in
                if on { page.profileChoice?.chosen.insert(profile) } else { page.profileChoice?.chosen.remove(profile) }
            })
    }
}
