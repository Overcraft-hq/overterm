import AppKit
import SwiftUI
import OvertermDocker

/// Tab Info: where the tab is, and what it is running.
package struct TabInfoView: View {
    @ObservedObject package var model: TabInfoModel
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    /// A port's Open: the window's browser when Settings ▸ Browser says so.
    package var openURL: (URL) -> Void = { NSWorkspace.shared.open($0) }
    /// Show in Activity (6.12): the page at the tab, a process or a port;
    /// nil with Activity off. Tab Info itself signals nothing.
    package var showInActivity: ((ActivityLink) -> Void)? = nil
    /// A port's Free… — Stop… for a forward —: the pane pill's own path
    /// (`TerminalWindowController.freePort`), asked and identity-checked
    /// there; Tab Info itself signals nothing.
    package var freePort: ((ListeningPort) -> Void)? = nil
    /// Show in Disk (design 6.3): Activity ▸ Disk ▸ Big Files at the
    /// checkout; nil with Activity off.
    package var showInDisk: ((String) -> Void)? = nil
    /// The Disk section by folder rather than by class.
    @State private var diskByFolder = false

    package init(
        model: TabInfoModel, theme: ChromeTheme, openURL: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) },
        showInActivity: ((ActivityLink) -> Void)? = nil, freePort: ((ListeningPort) -> Void)? = nil, showInDisk: ((String) -> Void)? = nil
    ) {
        self.model = model
        self.theme = theme
        self.openURL = openURL
        self.showInActivity = showInActivity
        self.freePort = freePort
        self.showInDisk = showInDisk
    }

    /// What a port's ⋯ calls its Free: a forward's is its Stop, as on the
    /// pane pill. Pure.
    package nonisolated static func freeTitle(_ port: ListeningPort) -> String { port.forward == nil ? "Free…" : "Stop…" }

    /// A process row's Show in Activity (6.12): Processes, it selected
    /// and followed, in its tab's scope. Pure.
    package nonisolated static func processLink(_ node: ProcessNode, tab: UUID) -> ActivityLink {
        .process(node.identity, tab: tab)
    }

    /// A port row's Show in Activity (6.12): Listening at the tab's
    /// checkout, its holder's row when a process holds it — a container's
    /// or a forward's has none. Pure.
    package nonisolated static func portLink(_ port: ListeningPort, tab: UUID) -> ActivityLink {
        .port(port.port, proto: port.proto, pid: port.pid > 0 ? port.pid : nil, tab: tab)
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            header
            locationSection
            processSection
            containerSection
            terraformSection
            portSection
            AgentCallsSection(log: .shared, panes: model.tab.terminals.map(\.processTag), theme: theme)
            sessionSection
            diskSection
        }
        .padding(16)
        .frame(width: 480)
        .foregroundStyle(theme.text)
        .background(theme.strip)
    }

    private var header: some View {
        HStack(spacing: 8) {
            Image(systemName: model.tab.agent?.symbol ?? "terminal").font(.system(size: ChromeMetrics.text(13)))
            Text(model.tab.title).font(.system(size: ChromeMetrics.text(14), weight: .semibold)).lineLimit(1)
            Spacer()
            if let showInActivity {
                Button {
                    showInActivity(.tab(model.tab.id))
                } label: {
                    Image(systemName: "gauge.with.dots.needle.33percent").font(.system(size: ChromeMetrics.text(13)))
                }
                .buttonStyle(.borderless)
                .help(KeyHints.help("Show in Activity", command: "activity.page", keys: keys) + ": this tab's processes and ports, with every verb")
                .accessibilityIdentifier("tabInfo.showInActivity")
            }
        }
    }

    @ViewBuilder private var locationSection: some View {
        if let location = model.location {
            VStack(alignment: .leading, spacing: 4) {
                Label {
                    Text((location.directory as NSString).abbreviatingWithTildeInPath)
                        .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .textSelection(.enabled)
                } icon: {
                    Image(systemName: "folder")
                }
                if location.checkout != nil {
                    HStack(spacing: 6) {
                        Image(systemName: "arrow.triangle.branch").frame(width: 16)
                        Text(location.branch ?? "(detached)")
                        if let main = location.worktreeOf {
                            Text(verbatim: "· worktree of \(main)").foregroundStyle(theme.dimText)
                        }
                        if let changed = location.changedFiles {
                            Text(changed == 0 ? "· clean" : "· \(changed) changed").foregroundStyle(theme.dimText)
                        }
                    }
                }
            }
            .font(.system(size: ChromeMetrics.text(12)))
        }
    }

    private var processSection: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text("Running").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.dimText)
                Spacer()
                Text("CPU").frame(width: 60, alignment: .trailing)
                    .help("Share of one core since the last sample: 100% is a whole core, as htop counts")
                Text("Memory").frame(width: 80, alignment: .trailing)
                    .help("What Activity Monitor calls Memory: the footprint. Real memory (RSS) is in each row's tooltip")
            }
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.dimText)
            let rows = model.rows
            ScrollView {
                VStack(spacing: 0) {
                    if rows.isEmpty {
                        Text(model.hasRead ? "Nothing runs here" : "Reading…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                            .frame(maxWidth: .infinity, alignment: .leading).frame(height: ChromeMetrics.row(20))
                    }
                    ForEach(rows) { row in
                        switch row.kind {
                        case .pane(let label):
                            PaneLabelRow(label: label, theme: theme)
                        case .process(let node, let depth, let isShell, let leftTerminal):
                            ProcessRow(node: node, depth: depth, isShell: isShell, leftTerminal: leftTerminal, theme: theme)
                                .contextMenu {
                                    Button("Copy PID") {
                                        NSPasteboard.general.clearContents()
                                        NSPasteboard.general.setString(String(node.pid), forType: .string)
                                    }
                                    if let showInActivity {
                                        Button("Show in Activity") { showInActivity(Self.processLink(node, tab: model.tab.id)) }
                                    }
                                }
                        }
                    }
                }
            }
            // As tall as its rows, up to 12 of them; then it scrolls.
            .frame(height: CGFloat(min(max(rows.count, 1), 12)) * 20)
            Divider().opacity(0.4)
            HStack {
                Text("Total").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                Spacer()
                // Its last 15 minutes beside the number (6.12, ACT-G3).
                if let strip = model.cpuStrip {
                    CPUStripView(percents: strip, dark: theme.isDark, track: theme.text3, identifier: "info.cpuStrip")
                }
                if let memory = model.memoryStrip {
                    MemoryStripView(bytes: memory, dark: theme.isDark, track: theme.text3, identifier: "info.memoryStrip")
                }
                Text(verbatim: Self.cpu(model.totalCPU)).frame(width: 60, alignment: .trailing)
                Text(verbatim: Self.memory(model.totalFootprint)).frame(width: 80, alignment: .trailing)
                    .help("Real memory (RSS): \(Self.memory(model.totalMemory))" as String)
            }
            .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
        }
    }

    /// What runs in the agent containers its panes are in: `docker top`,
    /// since this Mac's tree holds only the `docker` that execs there.
    @ViewBuilder private var containerSection: some View {
        ForEach(model.containerProcesses) { top in
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: "In the container \(top.container)").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase)
                    .foregroundStyle(theme.dimText)
                if let problem = top.problem {
                    Text(verbatim: problem).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                } else {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            ForEach(top.processes) { process in
                                HStack(spacing: 8) {
                                    Text(verbatim: process.pid).frame(width: 56, alignment: .trailing).foregroundStyle(theme.dimText)
                                    Text(verbatim: process.user).frame(width: 64, alignment: .leading).foregroundStyle(theme.dimText)
                                    Text(verbatim: ActivityText.title(process.command)).lineLimit(1).truncationMode(.middle)
                                    Spacer(minLength: 0)
                                }
                                .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                                .frame(height: ChromeMetrics.row(20))
                                .help(Text(verbatim: "pid \(process.pid) in the container's VM — not this Mac's"))
                            }
                        }
                    }
                    .frame(height: CGFloat(min(max(top.processes.count, 1), 8)) * 20)
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("tabInfo.container")
        }
    }

    /// Terraform running here: what it does, the root and workspace, for how
    /// long, its provider plugins and the root's `.terraform` on disk.
    @ViewBuilder private var terraformSection: some View {
        if !model.terraform.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                Text("Terraform").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.dimText)
                ForEach(model.terraform, id: \.pid) { row in
                    HStack(spacing: 8) {
                        Text(verbatim: row.operation).font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                        Text(verbatim: "\(row.root) · workspace \(row.workspace)")
                            .foregroundStyle(row.production ? KubernetesPageView.production : theme.dimText)
                            .lineLimit(1).truncationMode(.middle)
                        Spacer()
                        if let since = row.started {
                            Text(verbatim: TerraformInfoRow.elapsed(since: since)).foregroundStyle(theme.dimText)
                        }
                        if row.providers > 0 {
                            Text(verbatim: "\(row.providers) provider\(row.providers == 1 ? "" : "s")").foregroundStyle(theme.dimText)
                        }
                        if let bytes = row.dataBytes {
                            Text(verbatim: ".terraform " + ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)).foregroundStyle(theme.dimText)
                        }
                    }
                    .font(.system(size: ChromeMetrics.text(12)))
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("tabInfo.terraform")
                }
            }
        }
    }

    @ViewBuilder private var portSection: some View {
        if !model.ports.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                Text("Listening").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.dimText)
                ForEach(model.ports) { port in
                    HStack(spacing: 8) {
                        Text(verbatim: ":\(port.port)").font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                        if let forward = port.forward {
                            Label(
                                "\(forward.target) → \(forward.pod ?? "…") · \(forward.context)/\(forward.namespace)",
                                systemImage: "arrow.left.arrow.right"
                            )
                            .foregroundStyle(forward.production ? KubernetesPageView.production : theme.dimText)
                            .help("kubectl port-forward · \(forward.state)" as String)
                        } else if let container = port.container {
                            Label(container, systemImage: "shippingbox").foregroundStyle(theme.dimText)
                        } else {
                            Text(port.process).foregroundStyle(theme.dimText)
                        }
                        if let address = Self.address(of: port) {
                            Text(verbatim: address).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
                        }
                        Text(verbatim: Self.portWords(port)).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
                            .accessibilityIdentifier("tabInfo.portWords")
                        Spacer()
                        if let url = port.url {
                            Button {
                                openURL(url)
                            } label: {
                                Label("Open", systemImage: "arrow.up.forward.app")
                            }
                            .controlSize(.small)
                            .help(url.absoluteString)
                        }
                        Menu {
                            Button(port.url == nil ? "Copy Address" : "Copy URL") {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(port.url?.absoluteString ?? port.endpoint, forType: .string)
                            }
                            if let freePort {
                                // Asked, and checked: Interrupt, Stop or the
                                // owner's own verb, as the class table says.
                                Button(Self.freeTitle(port)) { freePort(port) }
                            }
                            if let showInActivity {
                                Button("Show in Activity") {
                                    showInActivity(Self.portLink(port, tab: model.tab.id))
                                }
                            }
                        } label: {
                            Image(systemName: "ellipsis")
                        }
                        .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                        .help("Copy its URL, free it — asked first —, or show it in Activity")
                        .accessibilityIdentifier("tabInfo.port.\(port.proto).\(port.port)")
                    }
                    .font(.system(size: ChromeMetrics.text(12)))
                }
            }
        }
    }

    /// The tab's agent's session (ACT-G4): Claude Code's and Codex's read
    /// from their own logs, any other agent's said not read.
    @ViewBuilder private var sessionSection: some View {
        if model.readingSession {
            HStack(spacing: 6) {
                ProgressView().controlSize(.small)
                Text(verbatim: "Reading the \(model.sessionAgent?.name ?? "agent") session…").foregroundStyle(theme.dimText)
            }
            .font(.system(size: ChromeMetrics.text(12)))
        } else if model.sessionAgent == .claude {
            claudeSection
        } else if model.sessionAgent == .codex {
            codexSection
        } else if let agent = model.sessionAgent {
            VStack(alignment: .leading, spacing: 4) {
                sessionHeading(agent)
                Text(verbatim: Self.unreadSentence(agent))
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("tabInfo.session.unread")
            }
        }
    }

    private func sessionHeading(_ agent: Agent) -> some View {
        Text(verbatim: "\(agent.name) session").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase)
            .foregroundStyle(theme.dimText)
    }

    /// What the section says for an agent whose usage isn't read. Pure.
    package nonisolated static func unreadSentence(_ agent: Agent) -> String {
        "\(agent.productName)'s usage isn't read: Overterm reads only Claude Code's and Codex's own logs."
    }

    /// The Codex session's line under its numbers: turns aren't counted,
    /// the money is an estimate, and a quota reading carries its age —
    /// a window that has rolled over gives no percentage. Pure.
    package nonisolated static func codexLines(_ usage: CodexSessionUsage, taskBudget: Double? = nil, now: Date = Date()) -> [String] {
        var total = "\(tokens(usage.tokens.total)) tokens in all"
        if usage.reasoning > 0 { total += " · \(tokens(usage.reasoning)) of the output reasoning" }
        if let dollars = usage.dollars {
            total += " · ≈ " + String(format: "$%.2f", dollars) + " at list prices (an estimate)"
        }
        var lines = [total]
        if let budget = UsageBudget.ofTask(usage.dollars, cap: taskBudget) { lines.append(budget) }
        if let meter = usage.meters.first(where: \.isSession) ?? usage.meters.first {
            let age = usage.lastActivity.map { " · as of " + duration(max(0, now.timeIntervalSince($0))) + " ago" } ?? ""
            let reading = meter.isSpent(now) ? "rolled over — no reading for the window running now" : "\(meter.reading(now)) used, \(meter.resets(now))"
            lines.append("\(meter.name) window: \(reading)\(age)")
        }
        return lines
    }

    @ViewBuilder private var codexSection: some View {
        if let usage = model.codex {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 6) {
                    sessionHeading(.codex)
                    Spacer()
                    if let modelName = usage.model { Text(verbatim: modelName).foregroundStyle(theme.dimText) }
                    if let started = usage.started, let last = usage.lastActivity, last > started {
                        Text(verbatim: "· " + Self.duration(last.timeIntervalSince(started))).foregroundStyle(theme.dimText)
                    }
                }
                .font(.system(size: ChromeMetrics.text(11)))
                HStack(spacing: 14) {
                    tokenStat("input", usage.tokens.input)
                    tokenStat("output", usage.tokens.output)
                    tokenStat("cache read", usage.tokens.cacheRead)
                }
                ForEach(Self.codexLines(usage, taskBudget: Settings.shared.usageTaskBudget), id: \.self) { line in
                    Text(verbatim: line).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                }
            }
            .accessibilityIdentifier("tabInfo.session.codex")
        } else {
            VStack(alignment: .leading, spacing: 4) {
                sessionHeading(.codex)
                Text(verbatim: "No Codex session with usage found for this folder yet.")
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
            }
        }
    }

    /// What a Claude session cost at list prices, an estimate; nil where
    /// its model has no price. Pure.
    package nonisolated static func claudeDollars(_ usage: ClaudeUsage) -> Double? {
        guard let model = usage.model else { return nil }
        return ModelPricing.cost(
            UsageTokens(
                input: usage.input, output: usage.output, cacheRead: usage.cacheRead, cacheWrite5m: usage.cacheWrite - usage.cacheWrite1h,
                cacheWrite1h: usage.cacheWrite1h), model: model)
    }

    /// The Claude session's lines under its numbers: replies and tokens, the
    /// estimate, and the task budget it is counted against (ERA-N5). Pure.
    package nonisolated static func claudeLines(_ usage: ClaudeUsage, taskBudget: Double? = nil) -> [String] {
        var total = "\(usage.replies) replies · \(tokens(usage.total)) tokens in all"
        let dollars = claudeDollars(usage)
        if let dollars { total += " · ≈ " + String(format: "$%.2f", dollars) + " at list prices (an estimate)" }
        return [total] + [UsageBudget.ofTask(dollars, cap: taskBudget)].compactMap { $0 }
    }

    @ViewBuilder private var claudeSection: some View {
        if let usage = model.claude {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 6) {
                    Text("Claude session").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.dimText)
                    Spacer()
                    if let modelName = usage.model {
                        Text(verbatim: modelName.replacingOccurrences(of: "claude-", with: "")).foregroundStyle(theme.dimText)
                    }
                    if let started = usage.started, let last = usage.lastActivity {
                        Text(verbatim: "· " + Self.duration(last.timeIntervalSince(started))).foregroundStyle(theme.dimText)
                    }
                }
                .font(.system(size: ChromeMetrics.text(11)))
                HStack(spacing: 14) {
                    tokenStat("input", usage.input)
                    tokenStat("output", usage.output)
                    tokenStat("cache read", usage.cacheRead)
                    tokenStat("cache write", usage.cacheWrite)
                }
                ForEach(Self.claudeLines(usage, taskBudget: Settings.shared.usageTaskBudget), id: \.self) { line in
                    Text(verbatim: line).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                }
            }
        }
    }

    @ViewBuilder private var diskSection: some View {
        if model.measuringDisk {
            HStack(spacing: 6) {
                ProgressView().controlSize(.small)
                Text("Measuring the checkout on disk…").foregroundStyle(theme.dimText)
            }
            .font(.system(size: ChromeMetrics.text(12)))
        } else if let disk = model.disk {
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text("Disk").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.dimText)
                    if model.diskClasses != nil {
                        Button(diskByFolder ? "By Class" : "By Folder") { diskByFolder.toggle() }
                            .buttonStyle(.borderless).font(.system(size: ChromeMetrics.text(11)))
                            .accessibilityIdentifier("tabInfo.disk.byFolder")
                    }
                    Spacer()
                    Text(verbatim: DiskText.header(total: Int64(disk.total), frees: model.diskClasses?.frees, files: disk.files, partial: disk.partial))
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(theme.dimText)
                        .accessibilityIdentifier("tabInfo.disk.header")
                }
                if let classes = model.diskClasses, !diskByFolder {
                    ForEach(classes.rows) { row in
                        diskBar(row.title, bytes: row.bytes, of: classes.total, note: DiskText.folders(row))
                    }
                } else {
                    ForEach(disk.largest, id: \.name) { entry in
                        diskBar(entry.name, bytes: Int64(entry.bytes), of: Int64(disk.total), note: nil)
                    }
                }
                ForEach(model.diskAgents?.lines ?? [], id: \.self) { line in
                    Text(verbatim: line).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                }
                HStack {
                    if let volume = DiskText.volume(model.diskVolume, name: nil) {
                        Text(verbatim: volume).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                            .accessibilityIdentifier("tabInfo.disk.volume")
                    }
                    Spacer()
                    if let showInDisk {
                        Button("Show in Disk") { showInDisk(disk.root.path) }
                            .buttonStyle(.borderless).font(.system(size: ChromeMetrics.text(11)))
                            .accessibilityIdentifier("tabInfo.showInDisk")
                    }
                }
            }
        }
    }

    private func diskBar(_ name: String, bytes: Int64, of total: Int64, note: String?) -> some View {
        HStack(spacing: 8) {
            Text(verbatim: name).lineLimit(1).frame(width: 130, alignment: .leading)
            GeometryReader { proxy in
                Capsule()
                    .fill(theme.dimText.opacity(0.5))
                    .frame(width: max(2, proxy.size.width * CGFloat(bytes) / CGFloat(max(total, 1))))
            }
            .frame(height: 5)
            Text(verbatim: Self.memory(UInt64(max(0, bytes)))).frame(width: 70, alignment: .trailing)
        }
        .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
        .help(Text(verbatim: note ?? ""))
    }

    private func tokenStat(_ label: String, _ value: Int) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(verbatim: Self.tokens(value)).font(.system(size: ChromeMetrics.text(13), weight: .semibold, design: .monospaced))
            Text(label).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
        }
    }

    /// 1234 → 1.2K, 38_400_000 → 38M.
    package nonisolated static func tokens(_ n: Int) -> String { TokenCount.text(n) }

    package nonisolated static func duration(_ seconds: TimeInterval) -> String {
        let formatter = DateComponentsFormatter()
        formatter.allowedUnits = seconds >= 3600 ? [.hour, .minute] : [.minute, .second]
        formatter.unitsStyle = .abbreviated
        return formatter.string(from: seconds) ?? ""
    }

    /// "—" for none yet: a first sample has no rate, never 0 (7.5).
    package nonisolated static func cpu(_ percent: Double?) -> String { InfoText.cpu(percent) }

    /// The address said beside a listening port (docs/design/activity/
    /// analysis.md, 6.8): a process's when it is bound to one address that
    /// isn't loopback, a forward's wherever it isn't this Mac's alone — a
    /// pod forwarded to the whole network (`0.0.0.0`, `::`) or to one LAN
    /// address must never look like a loopback one. Pure.
    package nonisolated static func address(of port: ListeningPort) -> String? {
        if port.forward != nil { return port.scope == .thisMac ? nil : port.address }
        return port.scope == .oneAddress ? port.address : nil
    }

    /// What a Listening row says of its socket (6.12): "tcp · v4 + v6 ·
    /// This Mac" — its families only when read (a container's and a
    /// forward's aren't). Pure.
    package nonisolated static func portWords(_ port: ListeningPort) -> String {
        var words = [port.proto]
        switch (port.families.contains(.v4), port.families.contains(.v6)) {
        case (true, true): words.append("v4 + v6")
        case (true, false): words.append("v4")
        case (false, true): words.append("v6")
        default: break
        }
        words.append(port.scope == .thisMac ? "This Mac" : "Network")
        return words.joined(separator: " · ")
    }

    package nonisolated static func memory(_ bytes: UInt64) -> String { InfoText.memory(bytes) }
}

/// The tab's agents' last calls on Overterm's MCP server (MCP-U3): when,
/// which tool, its arguments masked, how it ended and its answer's size —
/// memory only, gone when the app quits. Nothing while there are none.
private struct AgentCallsSection: View {
    @ObservedObject var log: MCPCallLog
    let panes: [String]
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        let calls = Array(log.calls(of: panes).prefix(12))
        if !calls.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                Text("Agent's calls").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.dimText)
                ForEach(calls) { call in
                    VStack(alignment: .leading, spacing: 1) {
                        HStack(spacing: 8) {
                            Text(verbatim: Self.time.string(from: call.at)).foregroundStyle(theme.dimText).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                            Text(verbatim: call.tool).font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                            if call.viaCLI { Text(verbatim: "overterm command").foregroundStyle(theme.dimText) }
                            Spacer()
                            Text(verbatim: (call.allowed ? "allowed · " : "") + call.outcome.words)
                                .foregroundStyle(call.outcome == .declined || call.outcome == .timedOut || call.outcome == .done(error: true) ? TabStatusStyle.failed : theme.dimText)
                            if let bytes = call.bytes {
                                Text(verbatim: ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)).foregroundStyle(theme.dimText)
                            }
                        }
                        if !call.arguments.isEmpty {
                            Text(verbatim: call.arguments).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText)
                                .lineLimit(2).truncationMode(.tail)
                        }
                    }
                    .font(.system(size: ChromeMetrics.text(12)))
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("tabInfo.agentCall")
                }
            }
        }
    }

    private static let time: DateFormatter = {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm:ss"
        return formatter
    }()
}

private struct ProcessRow: View {
    let node: ProcessNode
    let depth: Int
    /// The pane's shell: its group's root, dimmed.
    let isShell: Bool
    /// It carries the pane's tag outside its tree: it left its terminal.
    let leftTerminal: Bool
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        HStack(spacing: 4) {
            if depth > 0, leftTerminal {
                Text(verbatim: "↗").foregroundStyle(theme.dimText).padding(.leading, CGFloat(depth - 1) * 14)
                    .help("Left its terminal: it carries the pane's tag outside its tree (nohup, disown)")
            } else if depth > 0 {
                Text(verbatim: "└").foregroundStyle(theme.dimText).padding(.leading, CGFloat(depth - 1) * 14)
            }
            Text(verbatim: node.name).lineLimit(1).foregroundStyle(isShell ? theme.dimText : theme.text)
            Text(verbatim: String(node.pid)).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
            Spacer(minLength: 8)
            Text(verbatim: TabInfoView.cpu(node.cpuPercent))
                .foregroundStyle((node.cpuPercent ?? 0) >= 50 ? TabStatusStyle.signal : (isShell ? theme.dimText : theme.text))
                .frame(width: 60, alignment: .trailing)
            Text(verbatim: TabInfoView.memory(node.footprint)).frame(width: 80, alignment: .trailing)
                .foregroundStyle(isShell ? theme.dimText : theme.text)
                .help(TabInfoView.memoryHelp(for: node))
        }
        .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
        .frame(height: ChromeMetrics.row(20))
        .help(TabInfoView.help(for: node))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("tabInfo.process")
    }
}

/// A split tab's pane, over its group: what it runs, else its title.
private struct PaneLabelRow: View {
    let label: String
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "rectangle.split.2x1").font(.system(size: ChromeMetrics.text(10)))
            Text(verbatim: label).lineLimit(1).truncationMode(.middle)
            Spacer()
        }
        .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
        .foregroundStyle(theme.dimText)
        .frame(height: ChromeMetrics.row(20))
        .accessibilityIdentifier("tabInfo.pane")
    }
}

extension TabInfoView {
    /// A row's tooltip (6.12): its command as it was masked when read
    /// (9.3) — a password on a command line is never a hover away on a
    /// screen share — then where it works, when the census read it, and
    /// when it started.
    package nonisolated static func help(for node: ProcessNode) -> String {
        var lines = [node.maskedCommand.isEmpty ? node.name : node.maskedCommand]
        if let folder = node.workingDirectory { lines.append((folder as NSString).abbreviatingWithTildeInPath) }
        let started = Date(timeIntervalSince1970: Double(node.identity.start) / 1_000_000)
        lines.append("Started " + DateFormatter.localizedString(from: started, dateStyle: .short, timeStyle: .medium))
        return lines.joined(separator: "\n")
    }

    /// The memory cell's: the footprint shown is Activity Monitor's Memory;
    /// real memory, resident, beside it.
    package nonisolated static func memoryHelp(for node: ProcessNode) -> String {
        "Memory (footprint): \(memory(node.footprint)) · real memory (RSS): \(memory(node.memory))"
    }
}
