import SwiftUI

/// A container, at the side of the list: what it is, how it ended, how to
/// reach it, what it was given — and its logs, its inspect data, its use.
/// The same on the page and in the right-hand pane.
package struct ContainerDetailView: View {
    package let container: ContainerSummary
    @ObservedObject package var session: ContainerSession
    /// Which tab; the model that owns the session follows it with the
    /// streams (`ContainerSession.follow`), not this view's appearing —
    /// SwiftUI swaps a view's instances, and one leaving stopped what the
    /// next had started.
    @Binding package var tab: ContainerTab
    /// Its image's platform: emulated or not.
    @ObservedObject package var docker: DockerModel
    @ObservedObject package var theme: ChromeTheme
    package let actions: DockerActions
    /// What can be done to it — the page's, or the panel's (`DockerPageModel.verbs(for:)`):
    /// asked as it draws, so its inspect arriving can add one (an image
    /// listed by its ID, named there).
    package let verbs: () -> [ResourceVerb]
    /// Its log's options, Save As and ⌘F: the page's or the panel's (`DockerLogPaneParts`).
    package var logs = DockerLogPaneParts()
    /// Its Terminal tab's: the page's alone — nil, no Terminal tab.
    package var shell: ContainerShellParts?
    /// The secret env values shown now, by name (DOCK-G11): this view's
    /// alone, masked again after a few seconds.
    @State private var revealed: Set<String> = []

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            tabs
            Rectangle().fill(theme.border).frame(height: 1)
            switch tab {
            case .overview:
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) {
                        if let conflict = session.conflict {
                            portConflict(conflict)
                        } else if let message = session.detail?.State.Error, !message.isEmpty {
                            problem(message)
                        }
                        if let error = session.error { problem(error) }
                        if let emulation = docker.emulation(of: container) {
                            // The verb's words: only the page knows what its files build.
                            let fix = DockerEmulationNote.fix(in: verbs(), for: emulation)
                            DockerEmulationNote(
                                emulation: emulation, text: fix?.note ?? emulation.summary + " " + emulation.advice(for: container, built: nil), verb: fix,
                                theme: theme)
                        }
                        overview
                        if container.state == .running {
                            ContainerRunField(container: container, model: session.runner, docker: docker, theme: theme, actions: actions)
                        }
                    }
                    .padding(16)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            case .logs:
                LogsPane(
                    feed: session.feed, theme: theme, identifier: "docker", runInTerminal: { [actions] in actions.run($0, nil) },
                    ask: { [container, actions] in actions.askAgent(.logLines($0, container)) }, options: logs.options,
                    save: logs.save.map { save -> (String) -> Void in { [session] text in save(session.logFileName, text) } },
                    older: session.reachedStart ? nil : { [weak session] in session?.loadOlder() }, focusFilter: logs.focusFilter, links: container.logLinks)
            case .terminal:
                if let shell {
                    DockerTerminalPane(container: container, terminals: shell.terminals, parts: shell, theme: theme)
                } else {
                    EmptyView()
                }
            case .files: DockerFilesPane(container: container, session: session, theme: theme, actions: actions)
            case .inspect: DockerInspectPane(session: session, theme: theme, actions: actions)
            case .stats: DockerStatsPane(container: container, session: session, theme: theme)
            case .events: DockerEventsPane(log: docker.eventLog, scope: .container(container.Id), theme: theme)
            }
        }
        .accessibilityIdentifier("docker.detail")
    }

    /// Whole words, scrolled sideways where they don't fit: in the right
    /// slot's narrow card they truncated to "Ove… Lo… Fil…".
    private var tabs: some View {
        ScrollView(.horizontal, showsIndicators: false) { tabRow }
    }

    private var tabRow: some View {
        HStack(spacing: 4) {
            ForEach(DockerTerminals.tabs(withTerminal: shell != nil)) { item in
                Button {
                    tab = item
                } label: {
                    Text(item.title)
                        .lineLimit(1).fixedSize()
                        .font(.system(size: ChromeMetrics.text(12), weight: tab == item ? .semibold : .regular))
                        .foregroundStyle(tab == item ? theme.text : theme.text2)
                        .padding(.horizontal, 8)
                        .frame(height: ChromeMetrics.row(24))
                        .background(RoundedRectangle(cornerRadius: 6).fill(tab == item ? theme.selected : .clear))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("docker.tab.\(item.rawValue)")
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                DockerStatusDot(DockerStatusStyle.status(container), idle: theme.text3)
                Text(verbatim: container.name).font(.system(size: ChromeMetrics.text(15), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1)
                    .textSelection(.enabled)
                DockerEmulationBadge(subject: .container(container), docker: docker)
                Spacer(minLength: 0)
            }
            Text(verbatim: subtitle).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.middle)
            ResourceActionBar(verbs: verbs(), theme: theme).padding(.top, 4)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }

    private var subtitle: String {
        var parts: [String] = []
        if let project = container.composeProject { parts.append([project, container.composeService].compactMap { $0 }.joined(separator: " · ")) }
        parts.append(container.Image)
        parts.append(container.Status)
        return parts.joined(separator: "  —  ")
    }

    private func problem(_ message: String) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(TabStatusStyle.failed)
            Text(verbatim: message).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(TabStatusStyle.failed.opacity(0.12)))
    }

    /// Its port is taken: by whom, and the way out.
    private func portConflict(_ conflict: DockerPortConflict) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top, spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(TabStatusStyle.failed)
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: "Port \(conflict.port) is taken").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                    Text(verbatim: PortConflicts.holderText(conflict.holder)).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                        .fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                }
            }
            // Side by side while both fit; else one under the other, so
            // neither is cut.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { conflictButtons(conflict) }
                VStack(alignment: .leading, spacing: 6) { conflictButtons(conflict) }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(TabStatusStyle.failed.opacity(0.12)))
        // An element of its own: its buttons keep their identifiers.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("docker.conflict")
    }

    /// The way out of a conflict: the holder stopped, or this stack moved.
    @ViewBuilder private func conflictButtons(_ conflict: DockerPortConflict) -> some View {
        switch conflict.holder {
        case .container(let id, let name, _, _):
            Button("Stop \(name) and Start This" as String) {
                Task {
                    try? await DockerModel.shared.perform(.stop, on: id)
                    // Its own Start: whoever shows it says if that fails.
                    verbs().first { $0.title == "Start" }?.perform()
                }
            }
            .accessibilityIdentifier("docker.conflict.swap")
        case .tab(let id, _, _):
            Button("Show the Tab") { actions.showTab(id) }
        case .process, .unknown:
            EmptyView()
        }
        // 6.12: who holds it, on Activity's Listening — a local engine's
        // port only: a remote one's is its host's.
        if Settings.shared.activityEnabled, session.docker.publishedHost == nil {
            switch conflict.holder {
            case .tab, .process, .unknown:
                Button("Show Holder in Activity") {
                    switch conflict.holder {
                    case .process(let pid, _): actions.showInActivity(conflict.port, conflict.proto, pid, nil)
                    case .tab(let id, _, _): actions.showInActivity(conflict.port, conflict.proto, nil, id)
                    case .container, .unknown: actions.showInActivity(conflict.port, conflict.proto, nil, nil)
                    }
                }
                .help("Activity's Listening with :\(conflict.port) selected: who holds it, whose it is, and how to free it" as String)
                .accessibilityIdentifier("docker.conflict.activity")
            case .container:
                EmptyView()
            }
        }
        // Its stack beside the other: on ports of its own — or why
        // not (its files elsewhere, an older Compose), as its verb.
        if let project = session.docker.projects.first(where: { $0.name == container.composeProject }) {
            let why = actions.freePortsUnavailable(project)
            // The box above names the stack: a project's long name (a
            // worktree's) cut the words that say what the button does.
            Button("Up on Free Ports") { actions.composeUp(.project(project), .yes) }
                .disabled(why != nil)
                .help(
                    why
                        ?? "Up \(project.name) on ports nothing holds, under a name of its own: an override in Overterm's folder, not in the repository"
                )
                .accessibilityIdentifier("docker.conflict.freePorts")
        }
    }

    // MARK: Overview

    @ViewBuilder private var overview: some View {
        let ports = session.docker.ports(of: container)
        if !ports.isEmpty {
            block("Ports") {
                ForEach(ports, id: \.self) { port in
                    HStack(spacing: 8) {
                        DockerPortPill(port: port, theme: theme, open: actions.open)
                        if let url = port.url { Text(verbatim: url.absoluteString).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3) }
                    }
                }
            }
        }
        if let detail = session.detail {
            block("Container") {
                row("ID", String(detail.Id.prefix(12)), copy: detail.Id)
                row("Command", ((detail.Config.Entrypoint ?? []) + (detail.Config.Cmd ?? [])).joined(separator: " "))
                if let platform = docker.platform(of: container) {
                    row("Platform", platform.description + (docker.emulation(of: container) != nil ? " — emulated here" : ""))
                }
                if let dir = detail.Config.WorkingDir, !dir.isEmpty { row("Working dir", dir) }
                if let user = detail.Config.User, !user.isEmpty { row("User", user) }
                if let memory = detail.HostConfig?.Memory, memory > 0 { row("Memory limit", DockerBytes.string(memory, memory: true)) }
                if let cpus = DockerContainerSettings.Current(detail.HostConfig).cpus { row("CPUs", DockerContainerSettings.number(cpus)) }
                if let policy = detail.HostConfig?.RestartPolicy?.Name, !policy.isEmpty, policy != "no" { row("Restart", policy) }
                if let restarts = DockerHealthHistory.restarts(detail.RestartCount) { row("Restarts", restarts) }
                if let started = detail.State.StartedAt, container.state.isUp { row("Started", Self.date(started)) }
                if let finished = detail.State.FinishedAt, !container.state.isUp, !finished.hasPrefix("0001") {
                    row("Finished", Self.date(finished) + (detail.State.ExitCode.map { " — exit \($0)" } ?? ""))
                }
                if detail.State.OOMKilled == true { row("Memory", "killed: out of memory") }
            }
            if let health = detail.State.Health, health.Log?.isEmpty == false {
                // The checks the engine keeps, newest first, masked (DOCK-G9).
                block("Health") {
                    row("Status", health.Status ?? "")
                    if let streak = DockerHealthHistory.streak(health) { row("Failing", streak) }
                    ForEach(Array(DockerHealthHistory.rows(health, env: detail.env).enumerated()), id: \.offset) { _, probe in
                        row(probe.start.isEmpty ? "Check" : Self.date(probe.start), probe.result)
                            .accessibilityIdentifier(probe.passed ? "docker.health.passed" : "docker.health.failed")
                    }
                }
                .accessibilityIdentifier("docker.health")
            }
            if let mounts = detail.Mounts, !mounts.isEmpty {
                block("Mounts") {
                    ForEach(Array(mounts.enumerated()), id: \.offset) { _, mount in
                        mountRow(mount)
                    }
                }
            }
            if let networks = detail.NetworkSettings?.Networks, !networks.isEmpty {
                block("Networks") {
                    ForEach(networks.keys.sorted(), id: \.self) { name in row(name, networks[name]?.IPAddress ?? "") }
                }
            }
            let env = detail.env
            if !env.isEmpty {
                block("Environment") {
                    let refusal = DockerSecretReveal.refusal(remoteHost: docker.endpoint?.remoteHost, production: docker.engineGuard?.isProduction == true)
                    ForEach(Array(env.enumerated()), id: \.offset) { _, entry in
                        if DockerSecrets.isSecret(entry.key) {
                            secretRow(entry.key, entry.value, refusal: refusal)
                        } else {
                            // A URL's password is masked in it: its copy is a secret's.
                            let masked = DockerSecrets.masked(entry.key, entry.value)
                            row(entry.key, masked, copy: entry.value, secret: masked != entry.value)
                        }
                    }
                }
            }
        } else if session.error == nil {
            ProgressView().controlSize(.small)
        }
    }

    /// A mount: its path or volume copied, a bind mount's host folder in
    /// Finder or Files on an engine on this Mac, a volume on its section
    /// (DOCK-G8).
    private func mountRow(_ mount: DockerMountPoint) -> some View {
        let offer = DockerMountPlace.offer(mount, remote: docker.endpoint?.remoteHost != nil)
        let value = [mount.Name ?? mount.Source ?? "", mount.RW == false ? "read-only" : nil].compactMap { $0 }.joined(separator: " — ")
        return row(mount.Destination, value, copy: offer.copy) {
            if let local = offer.local {
                Button("Reveal in Finder") { actions.revealInFinder(local) }
                Button("Show in Files") { actions.showInFiles(local) }
            }
            if let volume = offer.volume { Button("Show Volume") { actions.showVolume(volume) } }
        }
        .accessibilityIdentifier("docker.mount")
    }

    /// A secret's row (DOCK-G11): masked; Show unmasks it for
    /// `DockerSecretReveal.seconds`, Copy Value copies it — in memory
    /// only, never on a remote or production engine.
    private func secretRow(_ key: String, _ value: String, refusal: String?) -> some View {
        let shown = revealed.contains(key) && refusal == nil
        return HStack(alignment: .firstTextBaseline, spacing: 6) {
            row(key, shown ? value : DockerSecrets.masked(key, value)) {
                if refusal == nil { Button("Copy Value") { actions.copySecret(value) } }
            }
            Button(shown ? "Hide" : "Show") { toggleReveal(key) }
                .buttonStyle(.borderless).font(.system(size: ChromeMetrics.text(11)))
                .disabled(refusal != nil)
                .help(refusal ?? (shown ? "Mask it again" : "Show its value for \(DockerSecretReveal.seconds) seconds, here only"))
                .accessibilityIdentifier("docker.env.show")
        }
    }

    private func toggleReveal(_ key: String) {
        guard !revealed.contains(key) else {
            revealed.remove(key)
            return
        }
        revealed.insert(key)
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(DockerSecretReveal.seconds))
            revealed.remove(key)
        }
    }

    private func block<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.system(size: ChromeMetrics.text(10), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            content()
        }
    }

    private func row(_ key: String, _ value: String, copy: String? = nil, secret: Bool = false) -> some View {
        row(key, value, copy: copy, secret: secret) { EmptyView() }
    }

    /// `more`: the row menu's items after Copy. `secret`: what Copy copies
    /// is masked on screen — copied as one of Overterm's secrets.
    private func row<More: View>(_ key: String, _ value: String, copy: String? = nil, secret: Bool = false, @ViewBuilder more: () -> More) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(verbatim: key).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).frame(width: 120, alignment: .leading).lineLimit(1)
                .truncationMode(.middle)
            Text(verbatim: value).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text).textSelection(.enabled)
                .lineLimit(4).frame(maxWidth: .infinity, alignment: .leading)
        }
        .contextMenu {
            if let copy { Button("Copy") { secret ? actions.copySecret(copy) : actions.copy(copy) } }
            more()
        }
    }

    /// `2026-10-27T10:00:00.123456789Z` → a date as the Mac writes one.
    package static func date(_ text: String) -> String {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let trimmed = text.replacingOccurrences(of: #"(\.\d{3})\d+"#, with: "$1", options: .regularExpression)
        guard let date = formatter.date(from: trimmed) ?? ISO8601DateFormatter().date(from: text) else { return text }
        return date.formatted(date: .abbreviated, time: .standard)
    }
}
