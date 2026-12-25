import SwiftUI

/// A container's or a project's state as one colour, in the tabs' status
/// vocabulary: green running, orange on its way (paused, starting,
/// restarting, created), red wrong (exited non-zero, unhealthy, dead),
/// the theme's grey stopped.
package enum DockerStatusStyle {
    /// A container's state as a dot's kind and its words for VoiceOver.
    package static func status(_ container: ContainerSummary) -> (kind: StatusDotKind, word: String) {
        if container.health == "unhealthy" { return (.failed, "Unhealthy") }
        if container.state == .dead { return (.failed, "Dead") }
        if let code = container.exitCode, code != 0 { return (.failed, "Exited with code \(code)") }
        switch container.state {
        case .running: return container.health == "starting" ? (.pending, "Starting") : (.good, "Running")
        case .paused: return (.pending, "Paused")
        case .restarting: return (.pending, "Restarting")
        case .created: return (.pending, "Created")
        case .removing: return (.pending, "Removing")
        default: return (.idle, "Stopped")
        }
    }

    package static func status(_ project: ComposeProject) -> (kind: StatusDotKind, word: String) {
        if !project.failing.isEmpty { return (.failed, "Failing") }
        switch project.status {
        case .running: return (.good, "Running")
        case .partial: return (.pending, "Partly running")
        case .stopped: return (.idle, "Stopped")
        }
    }

    /// A test run: green while anything of it runs. Never red — a test's
    /// containers end 143 or 137 when its run is done with them.
    package static func status(_ session: TestcontainersSession) -> (kind: StatusDotKind, word: String) {
        session.running > 0 ? (.good, "Running") : (.idle, "Stopped")
    }

    /// A kind in the tabs' status vocabulary: green running, orange on its
    /// way, red wrong, the theme's grey stopped.
    package static func color(_ kind: StatusDotKind, idle: Color) -> Color {
        switch kind {
        case .good: TabStatusStyle.done
        case .pending: TabStatusStyle.waiting
        case .failed: TabStatusStyle.failed
        case .idle: idle
        }
    }

    package static func color(_ container: ContainerSummary, idle: Color) -> Color { color(status(container).kind, idle: idle) }
    package static func color(_ project: ComposeProject, idle: Color) -> Color { color(status(project).kind, idle: idle) }
    package static func color(_ session: TestcontainersSession, idle: Color) -> Color { color(status(session).kind, idle: idle) }

    /// The status words' colour in a list: only what failed or waits has one.
    @MainActor
    package static func words(_ container: ContainerSummary, _ theme: ChromeTheme) -> Color {
        switch status(container).kind {
        case .failed: TabStatusStyle.failed
        case .pending: theme.orangeText
        case .good, .idle: theme.text2
        }
    }

    /// What the row says of it: Docker's own words, less what the dot and
    /// the health already say.
    package static func status(_ container: ContainerSummary) -> String {
        container.Status.replacingOccurrences(of: #"\s*\((healthy|unhealthy|health: starting|Paused)\)"#, with: "", options: .regularExpression)
    }
}

/// A state's dot: its colour, a shape with Differentiate Without Colour,
/// its word for VoiceOver.
package struct DockerStatusDot: View {
    package let kind: StatusDotKind
    package let color: Color
    package let label: String

    package init(_ status: (kind: StatusDotKind, word: String), idle: Color) {
        self.init(kind: status.kind, color: DockerStatusStyle.color(status.kind, idle: idle), label: status.word)
    }

    package init(kind: StatusDotKind, color: Color, label: String) {
        self.kind = kind
        self.color = color
        self.label = label
    }

    package var body: some View {
        StatusDot(kind, color: color, label: label)
    }
}

/// A published port, a click from the browser: a `Button`, reached with
/// Tab and Full Keyboard Access (a container's detail).
///
/// In the containers list (`inList`) a tap on its label instead: a button
/// is a control SwiftUI keeps far more for — its style, its press, its
/// focus (the row's key view loop worked out again) — and a list's row is
/// handed new values each time it is reused: the list's scroll step took
/// 18.5 ms with them, 12 without (`dockerPerf`). Still a button to
/// accessibility, opened by its action; the row itself is the keyboard's.
package struct DockerPortPill: View {
    package let port: PublishedPort
    @ObservedObject package var theme: ChromeTheme
    package var inList = false
    package let open: (URL) -> Void

    package var body: some View {
        if inList {
            label
                .contentShape(Rectangle())
                .onTapGesture(perform: press)
                .help(help)
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isButton)
                .accessibilityAction(.default) { press() }
        } else {
            Button(action: press) { label }
                .buttonStyle(.plain)
                .help(help)
                .contextMenu {
                    if let url = port.url {
                        Button("Open") { open(url) }
                        // API-N4: a request to what it publishes, in the API client.
                        if let newRequest = Self.newRequest, ["http", "https"].contains(url.scheme?.lowercased() ?? "") {
                            Button("New API Request to :\(url.port.map(String.init) ?? port.label)" as String) { newRequest(url) }
                        }
                    }
                }
        }
    }

    /// A new API request to a published port (API-N4): the shell's, set
    /// once; nil while the API client is off or out of reach.
    @MainActor package static var newRequest: (@MainActor (URL) -> Void)?

    private var label: some View {
        Text(verbatim: port.label)
            .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
            .foregroundStyle(theme.text2)
            .padding(.horizontal, 6)
            .frame(height: 17)
            .background(RoundedRectangle(cornerRadius: 4).fill(theme.rowHover))
    }

    private var help: String { port.url.map { "Open \($0.absoluteString)" } ?? port.label }

    private func press() {
        if let url = port.url { open(url) }
    }
}

/// Whether the Docker view it is in is on screen. The page's overlay is
/// hidden, not removed, and the sidebar's panel stays while the sidebar is
/// collapsed: their views live on, and what one reads for itself (an
/// image's platform) asks only while this says so. Each host sets it — the
/// page, the panel, the right-hand pane; anywhere else nothing shows.
private struct DockerShownKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    package var dockerShown: Bool {
        get { self[DockerShownKey.self] }
        set { self[DockerShownKey.self] = newValue }
    }
}

/// What a container runs, or an image is built for, when this engine runs
/// it emulated: a small orange `amd64`. Showing it is what asks for the
/// platform (`DockerModel.wantPlatform`), so only what is on screen is
/// read (`dockerShown`); an image's asks again after an image event (the
/// key's epoch), a container's only until it is known for good. Nothing
/// when it runs natively — a view of no size, not an EmptyView, whose task
/// may not run.
package struct DockerEmulationBadge: View {
    package enum Subject {
        case container(ContainerSummary)
        /// By its id.
        case image(String?)
    }

    package let subject: Subject
    @ObservedObject package var docker: DockerModel
    @Environment(\.dockerShown) private var shown

    private var emulation: DockerEmulation? {
        switch subject {
        case .container(let container): docker.emulation(of: container)
        case .image(let id): docker.emulation(ofImage: id)
        }
    }

    /// None while it is off screen: nothing asks, and showing it again
    /// asks once.
    private var key: String {
        guard shown else { return "" }
        switch subject {
        case .container(let container): return docker.platformKey(of: container)
        case .image(let id): return docker.platformKey(id)
        }
    }

    package var body: some View {
        Group {
            if let emulation {
                Text(verbatim: emulation.image.short)
                    .font(.system(size: ChromeMetrics.text(10), weight: .semibold, design: .monospaced))
                    .foregroundStyle(TabStatusStyle.waiting)
                    .padding(.horizontal, 4)
                    .frame(height: 14)
                    .background(Capsule().fill(TabStatusStyle.waiting.opacity(0.14)))
                    .fixedSize()
                    .help(emulation.help)
                    .accessibilityIdentifier("docker.emulated")
            } else {
                Color.clear.frame(width: 0, height: 0)
            }
        }
        .task(id: key) {
            guard shown else { return }
            switch subject {
            case .container(let container): docker.wantPlatform(of: container)
            case .image(let id): docker.wantPlatform(of: id)
            }
        }
    }
}

/// A list row's emulation badge, handed what to show: the row reads it.
package struct DockerEmulationTag: View {
    package let emulation: DockerEmulation?
    /// What the platform was read for; asked once while on screen.
    package let key: String
    package let want: () -> Void
    @Environment(\.dockerShown) private var shown

    package var body: some View {
        Group {
            if let emulation {
                Text(verbatim: emulation.image.short)
                    .font(.system(size: ChromeMetrics.text(10), weight: .semibold, design: .monospaced))
                    .foregroundStyle(TabStatusStyle.waiting)
                    .padding(.horizontal, 4)
                    .frame(height: 14)
                    .background(Capsule().fill(TabStatusStyle.waiting.opacity(0.14)))
                    .fixedSize()
                    .help(emulation.help)
                    .accessibilityIdentifier("docker.emulated")
            } else {
                Color.clear.frame(width: 0, height: 0)
            }
        }
        .task(id: shown ? key : "") {
            guard shown else { return }
            want()
        }
    }
}

/// An emulated container's or image's box: why it is slow, what runs it
/// natively, and the verb that does — the port-conflict box's way.
package struct DockerEmulationNote: View {
    package let emulation: DockerEmulation
    package let text: String
    package let verb: ResourceVerb?
    @ObservedObject package var theme: ChromeTheme

    /// The container's verb that runs it natively: the one whose note is
    /// the emulation's. Other verbs have notes too (Kill's): the first
    /// with any note put Kill in the box, its words in place of why. Pure.
    package static func fix(in verbs: [ResourceVerb], for emulation: DockerEmulation) -> ResourceVerb? {
        verbs.first { $0.note?.hasPrefix(emulation.summary) == true }
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top, spacing: 8) {
                Image(systemName: "cpu").foregroundStyle(TabStatusStyle.waiting)
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: emulation.title).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                    Text(verbatim: text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                        .fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                }
            }
            if let verb {
                Button(verb.title) { verb.perform() }
                    .disabled(verb.unavailable != nil)
                    .help(verb.help)
                    .accessibilityIdentifier("docker.emulation.fix")
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(TabStatusStyle.waiting.opacity(0.12)))
        // An element of its own, as the port-conflict box: on a plain
        // stack the identifier was given to every child, its button's too.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("docker.emulation")
    }
}

/// A container in a list: its dot, what it is called there, its image,
/// its ports, how long it has been up (or how it ended).
package struct DockerContainerRow: View {
    package let container: ContainerSummary
    /// In a project's block, it goes by its service.
    package let inProject: Bool
    package let busy: Bool
    /// Whose platforms the badge reads.
    package let docker: DockerModel
    @ObservedObject package var theme: ChromeTheme
    package let open: (URL) -> Void
    /// The rail's narrow panel: no ports, no status words.
    package var compact = false
    /// A remote engine's host, where its ports are (`DockerModel.publishedHost`).
    package var remoteHost: String?
    /// What it uses now, for the page's columns.
    package var usage: DockerUsage? = nil
    /// The page's CPU and memory columns, at the end of the row.
    package var columns = false
    /// Set in from the left: in a block, unless said otherwise (a run's
    /// detail lists its containers flush).
    package var indented: Bool? = nil

    package init(
        container: ContainerSummary, inProject: Bool, busy: Bool, docker: DockerModel, theme: ChromeTheme, open: @escaping (URL) -> Void, compact: Bool = false, remoteHost: String? = nil,
        usage: DockerUsage? = nil, columns: Bool = false, indented: Bool? = nil
    ) {
        self.container = container
        self.inProject = inProject
        self.busy = busy
        self.docker = docker
        self._theme = ObservedObject(wrappedValue: theme)
        self.open = open
        self.compact = compact
        self.remoteHost = remoteHost
        self.usage = usage
        self.columns = columns
        self.indented = indented
    }

    package var title: String { Self.title(container, inProject: inProject) }

    /// What the row calls a container: its service (and replica) inside a
    /// project, Ryuk in a test run, else its name. Pure.
    package static func title(_ container: ContainerSummary, inProject: Bool) -> String {
        // A test run's reaper, among the run's containers.
        if inProject, Testcontainers.isReaper(container) { return "Ryuk" }
        guard inProject, let service = container.composeService else { return container.name }
        if container.isOneOff { return "\(service) (run)" }
        let number = Int(container.labels["com.docker.compose.container-number"] ?? "") ?? 1
        return number > 1 ? "\(service) #\(number)" : service
    }

    package var body: some View {
        HStack(spacing: 8) {
            DockerStatusDot(DockerStatusStyle.status(container), idle: theme.text3)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 6) {
                    Text(verbatim: title).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(container.state.isUp ? theme.text : theme.text2).lineLimit(1)
                    // Its values read here, once: a badge observing the
                    // whole model was 160 more subscribers, each drawn
                    // again on every change to the engine's state.
                    DockerEmulationTag(emulation: docker.emulation(of: container), key: docker.platformKey(of: container)) {
                        docker.wantPlatform(of: container)
                    }
                }
                if compact {
                    // The rail: its name, when it has one, in the image's place.
                    DockerDomainLink(container: container, theme: theme, open: open, subtitle: true)
                } else {
                    Text(verbatim: container.Image).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.middle)
                }
            }
            .layoutPriority(1)
            Spacer(minLength: 6)
            if !compact {
                DockerDomainLink(container: container, theme: theme, open: open)
                // By place, not by port: a reused row's pills are handed
                // their new ports, where by value each was torn down and
                // made again, its transition and all.
                let ports = Array(PublishedPort.of(container.Ports ?? [], remoteHost: remoteHost).prefix(3))
                ForEach(ports.indices, id: \.self) { index in
                    DockerPortPill(port: ports[index], theme: theme, inList: true, open: open)
                }
                Text(verbatim: DockerStatusStyle.status(container))
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(DockerStatusStyle.words(container, theme)).lineLimit(1)
                    .frame(minWidth: 70, alignment: .trailing)
            }
            if busy { ProgressView().controlSize(.mini) }
            // Last and of fixed widths: they line up down the list,
            // whatever the ports and the status take.
            if columns { DockerUsageCells(usage: usage, reads: container.state.hasStats, theme: theme) }
        }
        .padding(.leading, (indented ?? inProject) ? 20 : 0)
        .frame(height: compact ? ChromeMetrics.row(30) : ResourceListMetrics.tallRowHeight)
        .contentShape(Rectangle())
        .accessibilityIdentifier("docker.container.\(container.name)")
    }
}

/// A compose project's own row: fold, state, name, where it was started,
/// how much of it runs; up, stop and restart on hover. A Testcontainers
/// run's: its library and session, how long ago it started, how much of
/// it runs.
package struct DockerProjectRow: View {
    package let group: DockerListGroup
    package let folded: Bool
    package let busy: Bool
    @ObservedObject package var theme: ChromeTheme
    package let fold: () -> Void
    /// `up`, `stop`, `restart`, `down`.
    package let act: (String) -> Void
    package var compact = false
    /// Its containers' use added up, for the page's columns.
    package var usage: DockerUsage? = nil
    package var columns = false
    /// Its services whose registries name a newer image (Check for Updates).
    package var updates = 0
    @State private var hovering = false

    package var body: some View {
        HStack(spacing: 6) {
            Button(action: fold) {
                Image(systemName: folded ? "chevron.right" : "chevron.down")
                    .font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.text3).frame(width: 12, height: 20)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(folded ? "Unfold" : "Fold")
            if let project = group.project {
                DockerStatusDot(DockerStatusStyle.status(project), idle: theme.text3)
                Text(verbatim: project.name).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1)
                if !compact, let folder = project.workingDir {
                    Text(verbatim: (folder as NSString).abbreviatingWithTildeInPath)
                        .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.head)
                }
                Spacer(minLength: 6)
                if busy { ProgressView().controlSize(.mini) }
                if hovering && !compact {
                    button("play.fill", "Up — docker compose up -d, in a tab") { act("up") }
                    if !project.planned {
                        button("stop.fill", "Stop its containers") { act("stop") }
                        button("arrow.clockwise", "Restart its containers") { act("restart") }
                    }
                }
                if updates > 0 { updateMark(project) }
                Text(verbatim: "\(project.running)/\(project.expected)")
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                    .help(project.planned ? "Not created yet" : "\(project.running) running")
            } else if let session = group.session {
                DockerStatusDot(DockerStatusStyle.status(session), idle: theme.text3)
                Image(systemName: "testtube.2").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                Text("Testcontainers").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1)
                Text(verbatim: session.subtitle).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
                Spacer(minLength: 6)
                if busy { ProgressView().controlSize(.mini) }
                // Only while it is on screen, once a minute; the rest of the
                // row follows the list.
                TimelineView(.everyMinute) { _ in
                    Text(verbatim: UsageFormat.age(session.startedDate)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
                }
                Text(verbatim: "\(session.running)/\(session.members.count)")
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                    .help("\(session.running) running" as String + (session.reaper == nil ? "" : "; Ryuk removes them when the run ends"))
            } else {
                Text("Other containers").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text2)
                Spacer(minLength: 6)
                Text(verbatim: "\(group.containers.count)").font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
            }
            if columns { DockerUsageCells(usage: usage, reads: group.containers.contains { $0.state.hasStats }, theme: theme) }
        }
        .frame(height: ChromeMetrics.row(28))
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .accessibilityIdentifier(accessibilityID)
    }

    /// A chip on the page — `update`, `2 updates` — and on the rail's
    /// narrow panel a glyph, saying the same in its help.
    @ViewBuilder private func updateMark(_ project: ComposeProject) -> some View {
        let words = updates == 1 ? "update" : String(updates) + " updates"
        let help = "Newer in the registry for \(updates == 1 ? "a service" : String(updates) + " services") — Pull Updates pulls them"
        Group {
            if compact {
                Image(systemName: "arrow.down.circle.fill").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.accentText)
            } else {
                Text(verbatim: words).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.accentText)
                    .padding(.horizontal, 6).background(Capsule().stroke(theme.accentText.opacity(0.5)))
            }
        }
        .help(help)
        .accessibilityIdentifier("docker.project.updates.\(project.name)")
    }

    private var accessibilityID: String {
        if let session = group.session { return "docker.testcontainers." + (session.id.isEmpty ? "reused" : session.shortID) }
        return "docker.project.\(group.project?.name ?? "other")"
    }

    private func button(_ symbol: String, _ help: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text2).frame(width: 20, height: 20).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
        .accessibilityLabel(Text(verbatim: help))
    }
}

/// A service of a project before it runs: a hollow dot, what it runs — its
/// image or the folder it is built from, the services it waits for — and,
/// with room, the host ports it will publish, as words: nothing listens yet.
package struct DockerPlannedServiceRow: View {
    package let service: ComposeService
    @ObservedObject package var theme: ChromeTheme
    /// The rail's narrow panel: no ports, no status words.
    package var compact = false
    /// The checkout, for a build folder said from it.
    package var folder: String?
    /// Under its project's row, as a container is.
    package var indented = true
    /// The page's CPU and memory columns: blank, so its words line up
    /// with the containers'.
    package var columns = false

    package var body: some View {
        let replicas = service.spec?.replicas ?? 1
        HStack(spacing: 8) {
            Circle().strokeBorder(theme.text3, lineWidth: 1.2).frame(width: 7, height: 7)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 4) {
                    Text(verbatim: service.name).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).lineLimit(1)
                    if replicas > 1 {
                        Text(verbatim: "×\(replicas)").font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                    }
                    if service.spec?.watched == true {
                        Image(systemName: "eye").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                            .help("develop.watch: Watch syncs or rebuilds it as its files change")
                    }
                }
                Text(verbatim: service.spec?.summary(in: folder) ?? "")
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.middle)
            }
            .layoutPriority(1)
            Spacer(minLength: 6)
            if !compact {
                ForEach((service.spec?.ports ?? []).filter { $0.published != nil }.prefix(3), id: \.self) { port in
                    Text(verbatim: port.label)
                        .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                        .foregroundStyle(theme.text3)
                        .padding(.horizontal, 6)
                        .frame(height: 17)
                        .background(RoundedRectangle(cornerRadius: 4).stroke(theme.border))
                        .help("Published on this port once it runs")
                }
                Text("Not created").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1).frame(minWidth: 70, alignment: .trailing)
            }
            if columns { DockerUsageCells(usage: nil, reads: false, theme: theme) }
        }
        .padding(.leading, indented ? 20 : 0)
        .frame(height: compact ? ChromeMetrics.row(30) : ResourceListMetrics.tallRowHeight)
        .contentShape(Rectangle())
        .accessibilityIdentifier("docker.planned.\(service.name)")
    }
}

/// A row's CPU and memory on the page's list, as `docker stats` says them:
/// a dash while a running one waits for its second read and for one that
/// isn't running. Memory turns orange near its limit.
package struct DockerUsageCells: View {
    package static let cpuWidth: CGFloat = 52
    package static let memoryWidth: CGFloat = 70

    package let usage: DockerUsage?
    /// Whether it is read at all: running or paused.
    package let reads: Bool
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        HStack(spacing: 8) {
            cell(usage?.cpuLabel, width: Self.cpuWidth, color: theme.text2)
                .help("Of one CPU, as docker stats says it — 200% is two CPUs flat out")
            cell(usage?.memoryLabel, width: Self.memoryWidth, color: usage?.nearMemoryLimit == true ? TabStatusStyle.waiting : theme.text2)
                .help(memoryHelp)
        }
        .accessibilityIdentifier("docker.usage")
    }

    private func cell(_ read: String?, width: CGFloat, color: Color) -> some View {
        let label = reads ? read : nil
        return Text(verbatim: label ?? ResourceListMetrics.missing)
            .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
            .foregroundStyle(label == nil ? theme.text3 : color)
            .lineLimit(1)
            .frame(width: width, alignment: .trailing)
    }

    private var memoryHelp: String {
        guard let usage else { return "Memory in use, as docker stats works it out" }
        guard usage.memoryLimit > 0 else { return "In use: \(usage.memoryLabel)" }
        return "\(usage.memoryLabel) of \(DockerBytes.string(usage.memoryLimit, memory: true)) — " + String(format: "%.0f%%", usage.memoryPercent)
    }
}

/// The page's list header: the columns' names; CPU and Memory sort by
/// themselves, the busiest first, and again (or Name) back by name.
package struct DockerListColumns: View {
    @Binding package var sort: DockerListSort
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        HStack(spacing: 8) {
            column("Name", .name, help: "By name: projects, then the rest")
            Spacer(minLength: 6)
            column("CPU", .cpu, help: "Sort by CPU, the busiest first (again: by name)")
                .frame(width: DockerUsageCells.cpuWidth, alignment: .trailing)
            column("Memory", .memory, help: "Sort by memory, the biggest first (again: by name)")
                .frame(width: DockerUsageCells.memoryWidth, alignment: .trailing)
        }
        .frame(height: ChromeMetrics.row(32))
    }

    private func column(_ title: String, _ order: DockerListSort, help: String) -> some View {
        let active = sort == order
        return Button {
            sort = sort.clicked(order)
        } label: {
            HStack(spacing: 4) {
                if active && order != .name { Image(systemName: "chevron.down").font(.system(size: ChromeMetrics.text(10), weight: .semibold)) }
                Text(title)
            }
            .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
            .foregroundStyle(active ? theme.text : theme.text2)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
        .accessibilityIdentifier("docker.sort.\(order.rawValue)")
    }
}
