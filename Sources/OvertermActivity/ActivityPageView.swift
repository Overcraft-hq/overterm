import SwiftUI

/// A row of the page's one list: a process's or a listener's. One table for
/// both sections, so the list keeps its place in the view tree — the
/// keyboard and the scroll with it — as the section changes (6.4).
package enum ActivityListRow: ResourceTableRow, Sendable {
    case process(ActivityProcessRow)
    case port(ActivityPortRow)
    /// A group's header, a container, "+N more" (6.5).
    case group(ActivityGroupRow)

    /// Processes' and Left Behind's item as a row.
    package init(_ item: ActivityListItem) {
        switch item {
        case .group(let row): self = .group(row)
        case .process(let row): self = .process(row)
        }
    }

    package var id: String {
        switch self {
        case .process(let row): row.id
        case .port(let row): row.id
        case .group(let row): row.id
        }
    }

    package var height: CGFloat { 24 }

    package var spansColumns: Bool {
        switch self {
        case .group(let row): row.spansColumns
        case .port(let row): row.spansColumns
        case .process: false
        }
    }

    package var reuseKind: String {
        switch self {
        case .process: "process"
        case .port(let row): row.kind == .folded ? "fold" : "port"
        case .group(let row): row.kind == .container ? "container" : "group"
        }
    }

    package var accessibilityLabel: String {
        switch self {
        case .process(let row): row.accessibilityLabel
        case .port(let row): row.accessibilityLabel
        case .group(let row): row.accessibilityLabel
        }
    }
}

/// The Activity page (⌥⌘A; docs/design/activity/analysis.md, 6.4): the
/// sections, the busiest and the meters down the left, the list beside.
package struct ActivityPageView: View {
    @ObservedObject package var page: ActivityPageModel
    @ObservedObject package var theme: ChromeTheme
    /// What Activity stopped: the header's "2 stopped here — Resume All".
    @ObservedObject package var held = ActivityHeld.shared
    /// What is watched (ACT-N2): "watching 2" under the list.
    @ObservedObject package var watches = ActivityWatches.shared
    /// The home's volume's free space: the sidebar's Disk and the meters.
    @ObservedObject package var space = DiskSpaceGuard.shared
    /// ⌘C: the selection, as the window copies it.
    package let copy: ([String]) -> Void
    /// The list given the keyboard back (the filter's ↩ and Esc).
    package var focusList: () -> Void = {}

    @FocusState private var filterFocused: Bool
    /// The Ended list's popover (ACT-N6).
    @State private var showsEnded = false

    package init(page: ActivityPageModel, theme: ChromeTheme, held: ActivityHeld = ActivityHeld.shared, copy: @escaping ([String]) -> Void, focusList: @escaping () -> Void = {}) {
        self._page = ObservedObject(wrappedValue: page)
        self._theme = ObservedObject(wrappedValue: theme)
        self._held = ObservedObject(wrappedValue: held)
        self.copy = copy
        self.focusList = focusList
    }

    package var body: some View {
        HStack(spacing: 0) {
            sidebar.frame(width: 210).background(theme.panelGround)
            Rectangle().fill(theme.border).frame(width: 1)
            // The header across the whole page, its controls never pushed
            // aside by the detail; the detail beside the list under it.
            VStack(spacing: 0) {
                header
                Rectangle().fill(theme.border).frame(height: 1)
                ResourceDetailSplit(page: "activity") {
                    list
                    // After the list, so the list keeps its place in the view tree
                    // — the keyboard and the scroll with it — as it comes and goes.
                    if page.showsDetail, let detail = page.detail {
                        ResourceDetailPane(theme: theme) {
                            ActivityDetailView(detail: detail, theme: theme, page: page, verbs: page.verbs(for: page.selection, copy: copy), copy: { copy([$0]) })
                        }
                    }
                }
            }
        }
        .background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
        .overlay {
            if page.cheatSheet {
                ResourceKeySheet<ActivityKey>(
                    theme: theme, identifier: "activity.keys", title: "Keys on the Activity page", footnote: ActivityKey.footnote,
                    windowCommands: ["activity."], filterWords: ActivityFilterKey.help
                ) { page.cheatSheet = false }
            }
        }
        .overlay(alignment: .top) {
            if page.command != nil {
                ResourceCommandBarView(
                    bar: $page.command, theme: theme, placeholder: "listening port:3000 · left · /node", identifier: "activity.command",
                    onRun: { page.runCommand() }, onClose: { page.closeCommand() }
                )
                .padding(.top, 70)
            }
        }
        .onChange(of: page.focusFilter) { _, _ in filterFocused = true }
        // A container of its own: an identifier on the whole page would
        // otherwise be every child's, hiding the list's, the header's.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("activity.page")
    }

    private var summary: ActivitySummary { page.content.summary }

    // MARK: The left

    /// The left, as a value of what it draws: a publish that changes none
    /// of it — the rows' values, the detail — doesn't lay it out again (7.7).
    private var sidebar: some View {
        ActivitySidebar(
            section: page.section, hasRead: page.hasRead, shown: summary.shown, listening: summary.listening, exposed: summary.exposed,
            leftBehind: summary.leftBehind, busiest: summary.busiest, meters: summary.meters, processes: summary.processes, threads: summary.threads, history: summary.history,
            energy: page.columns(.processes).contains { $0.id == "energy" } ? summary.energy : nil, disk: space.space, diskLevel: space.level, page: page,
            theme: theme, copy: copy, themeID: ObjectIdentifier(theme)
        )
        .equatable()
    }

    private func caption(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            .padding(.horizontal, 10)
    }

    // MARK: The header

    private var header: some View {
        HStack(spacing: 10) {
            Text("Activity").font(.system(size: ChromeMetrics.text(14), weight: .semibold)).foregroundStyle(theme.text)
            if page.hasRead {
                Text(verbatim: counts).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).lineLimit(1)
                    // The first to give way in a narrow window: the controls stay.
                    .layoutPriority(-1)
                    .accessibilityIdentifier("activity.counts")
            }
            Spacer(minLength: 8)
            if let scope = page.scopeTitle(page.section) {
                HStack(spacing: 4) {
                    Text(verbatim: scope).lineLimit(1)
                    Button {
                        page.setScope(.mac)
                    } label: {
                        Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .bold))
                    }
                    .buttonStyle(.plain)
                    .help("Back to the whole Mac (])")
                }
                .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text)
                .padding(.horizontal, 8).frame(height: ChromeMetrics.row(22))
                .background(Capsule().fill(theme.selected))
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("activity.scope")
            }
            if page.section == .listening {
                Toggle(isOn: $page.connections) {
                    Text("Connections").font(.system(size: ChromeMetrics.text(11.5)))
                }
                .toggleStyle(.checkbox).controlSize(.small)
                .help("Your established TCP connections too, each paired end to end where both ends are yours (c)")
                .accessibilityIdentifier("activity.connections")
            }
            if page.section == .processes {
                // Each grouping by name, the current one ticked (ACT-U4);
                // `G` still steps through them.
                Menu {
                    Picker("Group by", selection: $page.grouping) {
                        ForEach(ActivityGrouping.allCases, id: \.self) { grouping in
                            Text(verbatim: grouping.title).tag(grouping)
                        }
                    }
                    .pickerStyle(.inline)
                } label: {
                    Text(verbatim: "Group: \(page.grouping.title)").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.visible)
                .fixedSize()
                .help("Group by checkout, tab, agent, app, user or none — G steps to the next")
                .accessibilityIdentifier("activity.grouping")
                Button {
                    page.tree.toggle()
                } label: {
                    Text(page.tree ? "Tree" : "Flat").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                }
                .buttonStyle(.plain)
                .help("A tree of parents and children, or flat and sorted (t)")
                if !page.ended.isEmpty {
                    Button {
                        showsEnded.toggle()
                    } label: {
                        Text(verbatim: "Ended \(page.ended.count)").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    }
                    .buttonStyle(.plain)
                    .help("Your tabs' processes that ended in the last 15 minutes while the page read: how long each lived, its most CPU and memory. Kept in memory only")
                    .accessibilityIdentifier("activity.endedButton")
                    .popover(isPresented: $showsEnded, arrowEdge: .bottom) {
                        ActivityEndedList(ended: page.ended, theme: theme) { tab in
                            showsEnded = false
                            page.actions.goTo(tab, nil)
                        }
                    }
                }
            }
            Picker("", selection: Binding(get: { page.everyone ?? Settings.shared.activityEveryone }, set: { page.everyone = $0 })) {
                Text("Yours").tag(false)
                Text("All").tag(true)
            }
            .pickerStyle(.segmented).labelsHidden().frame(width: 104).controlSize(.small)
            .help("Your processes only, or every user's (u)")
            .accessibilityIdentifier("activity.everyone")
            filterField
            ActivitySavedFilterMenu(page: page, theme: theme)
            Button {
                page.paused.toggle()
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: page.paused ? "play.fill" : "pause.fill").font(.system(size: ChromeMetrics.text(9)))
                    Text(verbatim: page.paused ? "paused" : "every \(Self.seconds(page.interval))")
                }
                .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(page.paused ? theme.text : theme.text3)
            }
            .buttonStyle(.plain)
            .help(page.paused ? "Paused: nothing is read. Resume (Z)" : "How often the page reads the Mac while it shows: Settings ▸ Activity. Pause (Z)")
            .accessibilityIdentifier("activity.pause")
            Button {
                if !page.askAboutList() { page.actions.beep() }
            } label: {
                Image(systemName: "sparkles").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            }
            .buttonStyle(.plain)
            .disabled(!page.hasRead)
            .help("Ask an Agent About This List… — the rows shown or selected as a masked summary: the busiest, what listens, Left Behind, Overterm's notes")
            .accessibilityIdentifier("activity.askList")
            Button {
                page.cheatSheet.toggle()
            } label: {
                Image(systemName: "keyboard").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            }
            .buttonStyle(.plain)
            .help("Keys (?)")
            .accessibilityIdentifier("activity.keysButton")
        }
        .padding(.horizontal, 14)
        .frame(height: ChromeMetrics.row(40))
    }

    // MARK: The status line

    /// Whether the status line under the list has anything to say.
    private var hasStatus: Bool {
        Self.reading(hasRead: page.hasRead, summary) || (page.orderHeld && !page.paused) || page.freeing != nil || held.stoppedCount > 0
            || (page.hasRead && Self.stoppedElsewhere(summary.stopped, here: held.stopped) != nil) || (page.hasRead && summary.processLimitText != nil)
            || page.linkSaid != nil || page.keySaid != nil || page.following || !watches.watches.isEmpty
    }

    /// What the page says of itself — reading, the held order, a verb's
    /// outcome, what is stopped, the process limit, what a link or a key
    /// couldn't do, following — on a line of its own under the list, where
    /// Listening's note is: the header keeps only its controls (ACT-U1).
    private var statusLine: some View {
        HStack(spacing: 12) {
            if Self.reading(hasRead: page.hasRead, summary) {
                Text("Reading…").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3)
                    .accessibilityIdentifier("activity.reading")
            }
            if page.orderHeld, !page.paused {
                Text("order held").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    .help("The rows keep their places while you work the list; values still change. It lets go once the pointer rests 5 s.")
                    .accessibilityIdentifier("activity.orderHeld")
            }
            if let freeing = page.freeing {
                Text(verbatim: freeing).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.orangeText)
                    .help("What became of the port after its owner's verb, watched by the census — never by binding it")
                    .accessibilityIdentifier("activity.freeing")
            }
            if held.stoppedCount > 0 {
                HStack(spacing: 6) {
                    Text(verbatim: "\(held.stoppedCount) stopped here").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(TabStatusStyle.signal)
                    Button("Resume All") { page.actions.resumeAll() }.controlSize(.small)
                        .accessibilityIdentifier("activity.resumeAll")
                }
                .help("Processes you suspended from Activity, still stopped: Resume All continues each, by the process it was stopped as")
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("activity.stoppedHere")
            }
            if page.hasRead, let others = Self.stoppedElsewhere(summary.stopped, here: held.stopped), others > 0 {
                Button {
                    page.section = .processes
                    page.setFilter("state:stopped")
                } label: {
                    Text(verbatim: "\(others) stopped in tabs").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(TabStatusStyle.signal)
                }
                .buttonStyle(.plain)
                .help("Stopped processes of your tabs and Left Behind that Activity didn't stop — a job's ⌃Z, or a stop a crash forgot. Lists them (state:stopped)")
                .accessibilityIdentifier("activity.stoppedElsewhere")
            }
            if page.hasRead, let limit = summary.processLimitText {
                Text(verbatim: limit).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.orangeText)
                    .help("Near the per-user process limit (kern.maxprocperuid): a new process may fail to start, so Sample and Terminal in Its Folder wait")
                    .accessibilityIdentifier("activity.processLimit")
            }
            if let said = page.linkSaid {
                Text(verbatim: said).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    .help("A link asked for this port, and no tick lists it — another user's isn't listed")
                    .accessibilityIdentifier("activity.linkSaid")
            }
            if let said = page.keySaid {
                Text(verbatim: said).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    .help("What the key would have done can't be done now: the reason its menu item is greyed with")
                    .accessibilityIdentifier("activity.keySaid")
            }
            if !watches.watches.isEmpty {
                Text(verbatim: "watching \(watches.watches.count)").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    .help("Waiting for " + watches.watches.map(\.said).joined(separator: "; ") + " — checked every 5 s while Activity shows, 15 s while not; each stopped from the palette")
                    .accessibilityIdentifier("activity.watching")
            }
            if page.following {
                Text("following").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    .help("The selection stays in view as it moves (F)")
                    .accessibilityIdentifier("activity.following")
            }
            Spacer(minLength: 0)
        }
        .lineLimit(1)
        .padding(.horizontal, 14)
        .frame(height: ChromeMetrics.row(26))
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("activity.status")
    }

    private var filterField: some View {
        HStack(spacing: 4) {
            Image(systemName: "line.3.horizontal.decrease").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            TextField("Filter  /", text: Binding(get: { page.filter(page.section) }, set: { page.setFilter($0) }))
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12)))
                .focused($filterFocused)
                .onSubmit { focusList() }
                .onExitCommand {
                    page.setFilter("")
                    focusList()
                }
                .accessibilityIdentifier("activity.filter")
        }
        .padding(.horizontal, 8)
        // Narrower before the controls beside it are pushed out (ACT-U1).
        .frame(minWidth: 110, idealWidth: 200, maxWidth: 200, minHeight: 24, maxHeight: 24)
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
        .help(ResourceFilterWord.tooltip(ActivityFilterKey.help, example: ActivityKey.filterExample))
    }

    /// The header says "Reading…" until rows are made, while the churn
    /// budget leaves processes for a later tick, and while no rate is in.
    package static func reading(hasRead: Bool, _ summary: ActivitySummary) -> Bool {
        !hasRead || summary.unread > 0 || summary.firstSample
    }

    /// "1,297 processes · 864 yours · 23 listening · 2 zombies", or a test run's own.
    private var counts: String { Self.counts(summary) }

    package static func counts(_ summary: ActivitySummary) -> String {
        let number = { (value: Int) in value.formatted(.number.locale(Locale(identifier: "en_US"))) }
        let zombies = summary.zombies > 0 ? " · \(number(summary.zombies)) zombie\(summary.zombies == 1 ? "" : "s")" : ""
        if summary.scopedToRun {
            return "\(number(summary.shown)) of this test run's tabs · \(number(summary.processes)) on this Mac, counted only · \(summary.listening) listening"
                + zombies
        }
        return "\(number(summary.processes)) processes · \(number(summary.own)) yours · \(summary.listening) listening" + zombies
    }

    /// The tabs' and leftovers' stopped processes Activity didn't stop;
    /// nil when there are none. Pure.
    package static func stoppedElsewhere(_ stopped: [ActivityProcessID], here: Set<ActivityProcessID>) -> Int? {
        let others = stopped.count { !here.contains($0) }
        return others > 0 ? others : nil
    }

    package static func seconds(_ duration: Duration) -> String {
        let seconds = duration.components.seconds
        return seconds == 1 ? "1 s" : "\(seconds) s"
    }

    // MARK: The list

    private var list: some View {
        VStack(spacing: 0) {
            // Its own view, observing only what it draws (7.7): a change of
            // the detail, a verb's subject or "order held" leaves the table
            // and its cells alone.
            ActivityListView(list: page.list, page: page, theme: theme, copy: copy).equatable()
            if hasStatus {
                Rectangle().fill(theme.border).frame(height: 1)
                statusLine
            }
            if page.section == .listening, page.hasRead {
                // Every "none" must be true (6.4): what isn't read is said —
                // below the list, never over its last row.
                Rectangle().fill(theme.border).frame(height: 1)
                Text(verbatim: Self.listeningNote(connections: page.connections, dropped: page.content.droppedConnections, others: summary.others))
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).padding(.horizontal, 14).padding(.vertical, 6)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("activity.listeningNote")
                ActivityPortBlocksNote(theme: theme)
            }
        }
    }

    /// What isn't read, and the connections past the cap (6.8): said.
    package nonisolated static func listeningNote(connections: Bool, dropped: Int, others: ActivityOtherListeners = .off) -> String {
        guard connections else { return "Your processes' listeners. \(others.sentence) Connections: c" }
        let more = dropped > 0 ? " +\(dropped) more connection\(dropped == 1 ? "" : "s") not listed." : ""
        return "Your processes' listeners and connections. \(others.sentence)\(more)"
    }

    /// What an empty section says: true of what was read (6.4).
    /// Listening's follows `activity.otherListeners` and what was read
    /// (`others`): "aren't read" only while the setting is off; read and
    /// shown — everyone's, at the Mac's scope (`othersShown`) —, nobody's
    /// listens; anything else is the note's to say, under the list.
    package nonisolated static func emptySentence(
        _ section: ActivityPageModel.Section, scopedToRun: Bool, filter: String = "", others: ActivityOtherListeners = .off, othersShown: Bool = false
    ) -> String {
        let filter = filter.trimmingCharacters(in: .whitespaces)
        if !filter.isEmpty { return "Nothing matches “\(filter)”." }
        switch section {
        case .processes:
            return scopedToRun ? "Nothing runs in this test run's tabs." : "No processes to show."
        case .listening:
            if scopedToRun { return "Nothing in this test run's tabs listens on a port." }
            switch others {
            case .off: return "Nothing of yours listens on a port. Other users' listeners aren't read."
            case .checked, .unchecked:
                return othersShown ? "Nothing listens on a port, yours or other users'." : "Nothing of yours listens on a port."
            case .reading, .unavailable, .blind, .failed: return "Nothing of yours listens on a port."
            }
        case .leftBehind:
            // ACT-G7: an orphan whose terminal closed and group leader died
            // is placed by its folder, read only for agents and the selection.
            return "Nothing was left behind: no closed tab's, ended agent's or earlier Overterm's process runs."
                + " " + leftBehindFolderCaveat
        }
    }

    /// What Left Behind's empty sentence owns up to (ACT-G7): a process
    /// launchd took after its terminal closed is found by its folder,
    /// which isn't read for every process.
    package nonisolated static let leftBehindFolderCaveat =
        "A process with no terminal whose group's leader ended is found only when its folder was read — select it in Processes to read it."

    // MARK: Cells' words

    /// At most three ports, then "+N".
    package nonisolated static func ports(_ ports: [Int]) -> String {
        let shown = ports.prefix(3).map { ":\($0)" }.joined(separator: " ")
        return ports.count > 3 ? "\(shown) +\(ports.count - 3)" : shown
    }

    /// The chips beside a process's name (6.5): its role, what it did.
    package static func chips(_ row: ActivityProcessRow) -> [String] {
        var chips: [String] = []
        if row.stoppedHere { chips.append("suspended here") }
        if row.backgroundHere { chips.append("background") }
        guard let owner = row.owner else { return chips }
        if let counts = row.agentCounts, !counts.isEmpty { chips.append(counts) }
        if owner.paneRole != .agent {
            switch owner.role {
            case .mcp: chips.append("MCP")
            case .server: break
            case .shell where owner.paneRole == .agentChild: chips.append("tool shell")
            case .build: chips.append("build")
            default: break
            }
        }
        if owner.marks.contains(.detached) { chips.append("detached on purpose") }
        if owner.marks.contains(.leftTerminal) { chips.append("↗ left its terminal") }
        if owner.marks.contains(.nohup) { chips.append("nohup") }
        if owner.marks.contains(.setsid), owner.paneRole != .agentChild { chips.append("setsid") }
        return chips
    }

    /// What a strip says: its highest, since when.
    package static func stripHelp(_ row: ActivityProcessRow) -> String { stripHelp(row.strip, since: row.stripSince) }

    package static func stripHelp(_ strip: [Double?]?, since began: Date?) -> String {
        guard let cells = strip else { return "No history: it wasn't read while the page or its tab showed" }
        let read = cells.compactMap { $0 }
        guard let high = read.max() else { return "Not read in the last 15 minutes" }
        let since = began.map { " since \(ActivityRows.clock($0))" } ?? " over 15 min"
        return "CPU\(since): at most \(ActivityRows.percent(high))%, \(read.count) of 60 cells read"
    }

    /// A rate as the page writes it: "—" unread.
    package nonisolated static func rate(_ value: Double?, unit: String) -> String {
        guard let value else { return "—" }
        if unit == "B/s" { return ActivityRows.bytes(UInt64(max(value, 0).rounded())) + "/s" }
        return ActivityRows.fixed(value, digits: value >= 100 ? 0 : 1) + " " + unit
    }


}

/// The page's left (6.4): the sections with their counts, the busiest
/// five, the meters. Equal while what it draws is, so the page's other
/// publishes skip it.
package struct ActivitySidebar: View, Equatable {
    package let section: ActivityPageModel.Section
    package let hasRead: Bool
    package let shown: Int
    package let listening: Int
    /// Listeners another machine can reach (ACT-N10).
    package let exposed: Int
    package let leftBehind: Int
    package let busiest: [ActivitySummary.Busy]
    package let meters: SystemMeters?
    package let processes: Int
    package let threads: Int
    package let history: [TimeChartData]
    package let energy: Double?
    /// The home's volume's free space, and how low it is.
    package let disk: DiskSpace?
    package let diskLevel: DiskLevel
    /// Read for its actions, never observed.
    package let page: ActivityPageModel
    @ObservedObject package var theme: ChromeTheme
    package let copy: ([String]) -> Void
    /// The theme's identity, as `==` compares it: an observed object's
    /// property is the main actor's, and `==` is nonisolated (Swift 6.1).
    package let themeID: ObjectIdentifier

    package nonisolated static func == (a: ActivitySidebar, b: ActivitySidebar) -> Bool {
        a.section == b.section && a.hasRead == b.hasRead && a.shown == b.shown && a.listening == b.listening && a.exposed == b.exposed && a.leftBehind == b.leftBehind
            && a.busiest == b.busiest && a.meters == b.meters && a.processes == b.processes && a.threads == b.threads && a.history == b.history
            && a.energy == b.energy && a.disk == b.disk && a.diskLevel == b.diskLevel && a.page === b.page && a.themeID == b.themeID
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(ActivityPageModel.Section.allCases) { section in
                Button {
                    page.section = section
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: section.symbol).frame(width: 18)
                        Text(section.title)
                        Spacer()
                        if hasRead {
                            Text(verbatim: "\(section == .processes ? shown : section == .listening ? listening : leftBehind)")
                                .foregroundStyle(theme.text3).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                        }
                    }
                    .foregroundStyle(self.section == section ? theme.text : theme.text2)
                    .padding(.horizontal, 10)
                    .frame(height: ChromeMetrics.row(30))
                    .background(RoundedRectangle(cornerRadius: 7).fill(self.section == section ? theme.selected : .clear))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("\(section.title) (\(section.key))" as String)
                .accessibilityIdentifier("activity.section.\(section.rawValue)")
                if section == .listening, hasRead, exposed > 0 {
                    exposedRow
                }
            }
            diskLink
            if !busiest.isEmpty {
                caption("Busiest").padding(.top, 14)
                ForEach(busiest, id: \.id) { busy in
                    Button {
                        page.reveal(busy.id, in: .processes)
                    } label: {
                        HStack(spacing: 6) {
                            Text(verbatim: busy.name).lineLimit(1).truncationMode(.middle)
                            Spacer(minLength: 4)
                            Text(verbatim: "\(ActivityRows.percent(busy.cpu))%").font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                                .foregroundStyle(busy.cpu >= 50 ? TabStatusStyle.signal : theme.text3)
                        }
                        .font(.system(size: ChromeMetrics.text(11.5)))
                        .foregroundStyle(theme.text2)
                        .padding(.horizontal, 10)
                        .frame(height: ChromeMetrics.row(20))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(verbatim: "\(busy.name), \(ActivityRows.percent(busy.cpu)) percent CPU"))
                }
            }
            Spacer()
            ActivityMetersView(
                meters: meters, processes: processes, threads: threads, history: history, energy: energy, copy: { copy([$0]) }, theme: theme, disk: disk,
                diskLow: diskLevel != .ok, showDisk: { [page] in page.actions.showDisk() })
        }
        .padding(12)
    }

    /// Under Listening (ACT-N10): how many listeners another machine can
    /// reach, Listening filtered to them on a press.
    private var exposedRow: some View {
        Button {
            page.applySavedFilter(.exposed)
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "network").frame(width: 18)
                Text("Reachable from the network")
                Spacer(minLength: 4)
                Text(verbatim: "\(exposed)").font(.system(size: ChromeMetrics.text(11), design: .monospaced))
            }
            .font(.system(size: ChromeMetrics.text(11.5)))
            .foregroundStyle(theme.orangeText)
            .padding(.leading, 18).padding(.trailing, 10)
            .frame(height: ChromeMetrics.row(22))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("Listeners bound past loopback, or published by a tunnel client or an ssh -R: Listening filtered to them (is:exposed). The firewall isn't read.")
        .accessibilityIdentifier("activity.exposed")
    }

    /// Disk, a link (D-1, stage 2): its own page (⌥⌘V), with the
    /// available space as macOS counts it — orange under the threshold.
    private var diskLink: some View {
        Button {
            page.actions.showDisk()
        } label: {
            HStack(spacing: 8) {
                Image(systemName: "internaldrive").frame(width: 18)
                Text("Disk")
                Image(systemName: "arrow.up.forward").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).foregroundStyle(theme.text3)
                Spacer()
                if let disk {
                    Text(verbatim: DiskBytes.text(disk.free))
                        .foregroundStyle(diskLevel == .ok ? theme.text3 : theme.orangeText).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                        .accessibilityIdentifier("activity.section.disk.free")
                }
            }
            .foregroundStyle(theme.text2)
            .padding(.horizontal, 10)
            .frame(height: ChromeMetrics.row(30))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("The Disk page (4): what takes space and what can go")
        .accessibilityIdentifier("activity.section.disk")
    }

    private func caption(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            .padding(.horizontal, 10)
    }
}

/// The meters (6.4): CPU a bar a core, memory as Activity Monitor counts it,
/// pressure, swap, load, uptime, thermal state and Low Power Mode, tasks and
/// threads. "—" for what the census hasn't read yet.
package struct ActivityMetersView: View {
    package let meters: SystemMeters?
    package let processes: Int
    package let threads: Int
    /// The Mac's 15 minutes: CPU and memory used (6.11).
    package var history: [TimeChartData] = []
    /// The user's processes' energy, W: given only while the Energy column
    /// is on (6.4).
    package var energy: Double?
    /// Copy Values as CSV, the charts' menu.
    package var copy: ((String) -> Void)? = nil
    @ObservedObject package var theme: ChromeTheme
    /// The home's volume's free space, orange when low: a link to the Disk page.
    package var disk: DiskSpace? = nil
    package var diskLow = false
    package var showDisk: (() -> Void)? = nil
    @StateObject private var cursor = TimeChartCursor()

    package var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            readings
            ForEach(history, id: \.id) { data in
                TimeChartView(data: data, cursor: cursor, span: "last 15 min", height: 44, copy: copy, theme: theme).padding(.horizontal, 10)
            }
        }
    }

    private var readings: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text("CPU").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            cpu
            if let meters {
                line("Memory", "\(ActivityRows.bytes(meters.used)) of \(ActivityRows.bytes(meters.memory))")
                    .help(
                        "Used: app memory \(ActivityRows.bytes(meters.app)), wired \(ActivityRows.bytes(meters.wired)), compressed \(ActivityRows.bytes(meters.compressed)). Cached files \(ActivityRows.bytes(meters.cached))."
                    )
                line("Pressure", meters.pressure.rawValue, meters.pressure == .normal || meters.pressure == .unknown ? nil : TabStatusStyle.signal)
                line("Swap", meters.swapTotal == 0 ? "none" : "\(ActivityRows.bytes(meters.swapUsed)) of \(ActivityRows.bytes(meters.swapTotal))")
                line("Load", meters.load.map { String(format: "%.2f", locale: Locale(identifier: "en_US_POSIX"), $0) }.joined(separator: " "))
                // The Mac's network and disks a second (ACT-U12): read in the
                // full tick, "—" until a second read gives a rate.
                line("Network", Self.transfer(meters.network, into: "↓", out: "↑"))
                    .help("Every interface but loopback: received ↓ and sent ↑ a second, since the last read")
                line("Disk", Self.transfer(meters.disk, into: "R", out: "W"))
                    .help("Every disk: read and written a second, since the last read")
                line("Up", Self.uptime(meters.uptime))
                line("Thermal", meters.thermal.rawValue, meters.thermal == .nominal ? nil : TabStatusStyle.signal)
                if meters.lowPower { line("Low Power Mode", "on") }
            }
            if let disk {
                Button {
                    showDisk?()
                } label: {
                    line("Disk available", "\(DiskBytes.text(disk.free)) of \(DiskBytes.text(disk.total))", diskLow ? TabStatusStyle.signal : nil).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(showDisk == nil)
                .help(
                    "The home's volume, as macOS counts what is available for important use: purgeable space counted in. Low under Settings ▸ Disk's threshold — the Disk page shows what could go"
                )
                .accessibilityIdentifier("activity.meters.disk")
            }
            if processes > 0 { line("Tasks", "\(processes) · \(threads) threads yours") }
            if let energy {
                line("Energy", String(format: "%.2f W yours, estimate", locale: Locale(identifier: "en_US_POSIX"), energy))
                    .help("The sum of your processes' energy, from macOS's energy counter: an estimate")
            }
        }
        .padding(.horizontal, 10)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("activity.meters")
    }

    /// "↓ 1.2 MB/s ↑ 30 KB/s", or "—" with no rate yet. Pure.
    package nonisolated static func transfer(_ rate: SystemTransferRate?, into: String, out: String) -> String {
        guard let rate else { return "—" }
        let each = { (value: Double) in ActivityRows.bytes(UInt64(max(value, 0).rounded())) + "/s" }
        return "\(into) \(each(rate.into)) \(out) \(each(rate.out))"
    }

    @ViewBuilder
    private var cpu: some View {
        if let meters, !meters.cores.isEmpty {
            HStack(alignment: .bottom, spacing: 2) {
                ForEach(Array(meters.cores.enumerated()), id: \.offset) { _, share in
                    ZStack(alignment: .bottom) {
                        RoundedRectangle(cornerRadius: 1.5).fill(theme.text3.opacity(0.25))
                        RoundedRectangle(cornerRadius: 1.5).fill(share >= 0.8 ? TabStatusStyle.signal : theme.text2).frame(height: max(1, 22 * share))
                    }
                    .frame(height: 22)
                }
            }
            .frame(maxWidth: .infinity)
            .accessibilityLabel(Text(verbatim: "CPU \(ActivityRows.percent((meters.cpu ?? 0) * 100)) percent"))
            HStack {
                Text(verbatim: "\(ActivityRows.percent((meters.cpu ?? 0) * 100))% of \(meters.cores.count) cores")
                Spacer(minLength: 2)
                if let performance = meters.performanceCores, let efficiency = meters.efficiencyCores {
                    Text(verbatim: "P \(performance) · E \(efficiency)")
                }
            }
            .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text3)
        } else {
            Text(verbatim: "—").font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
        }
    }

    private func line(_ label: String, _ value: String, _ color: Color? = nil) -> some View {
        HStack(spacing: 4) {
            Text(label).foregroundStyle(theme.text3)
            Spacer(minLength: 4)
            Text(verbatim: value).foregroundStyle(color ?? theme.text2).lineLimit(1)
        }
        .font(.system(size: ChromeMetrics.text(11)))
    }

    package static func uptime(_ seconds: TimeInterval) -> String {
        let minutes = Int(seconds) / 60
        let days = minutes / 1_440
        let hours = (minutes % 1_440) / 60
        if days > 0 { return "\(days) d \(hours) h" }
        return hours > 0 ? "\(hours) h \(minutes % 60) min" : "\(minutes) min"
    }
}

/// Under Listening: the port blocks New Task reserved (ACT-N1), each with
/// its checkout — reserved, whether or not anything listens in them yet.
package struct ActivityPortBlocksNote: View {
    @ObservedObject package var reservations = TaskPortReservations.shared
    @ObservedObject package var theme: ChromeTheme

    package init(theme: ChromeTheme) { self.theme = theme }

    package var body: some View {
        if let summary = TaskPortAllocation.summary(reservations.blocks) {
            Text(verbatim: summary)
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).padding(.horizontal, 14).padding(.bottom, 6)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityIdentifier("activity.portBlocks")
        }
    }
}

/// The tabs' processes that ended in the last 15 minutes (ACT-N6): name,
/// tab, how long it lived, its most CPU and memory; a press goes to its
/// tab while the tab is still open.
package struct ActivityEndedList: View {
    package let ended: [ActivityEndedProcess]
    @ObservedObject package var theme: ChromeTheme
    package let goTo: (UUID) -> Void

    package init(ended: [ActivityEndedProcess], theme: ChromeTheme, goTo: @escaping (UUID) -> Void) {
        self.ended = ended
        self._theme = ObservedObject(wrappedValue: theme)
        self.goTo = goTo
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Ended in the last 15 minutes").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                .padding(.horizontal, 12).padding(.vertical, 8)
            Rectangle().fill(theme.border).frame(height: 1)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(ended) { item in
                        Button {
                            if let tab = item.process.tab { goTo(tab) }
                        } label: {
                            VStack(alignment: .leading, spacing: 2) {
                                HStack(spacing: 6) {
                                    Text(verbatim: item.process.name).font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text)
                                    Text(verbatim: "pid \(item.process.identity.pid)").font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                                        .foregroundStyle(theme.text3)
                                    if let title = item.process.tabTitle {
                                        Text(verbatim: "“\(title)”").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1)
                                    }
                                }
                                Text(verbatim: item.summary).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                            }
                            .padding(.horizontal, 12).padding(.vertical, 6)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("activity.ended.\(item.id)")
                    }
                }
            }
            .frame(maxHeight: 360)
        }
        .frame(width: 420)
        .background(theme.panelGround)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("activity.ended")
    }
}

/// Beside the filter field (ACT-N8): Save This Filter…, each saved
/// filter — Overterm's own first — applied with one press, the person's
/// removed. Also in ⌘K.
package struct ActivitySavedFilterMenu: View {
    @ObservedObject package var page: ActivityPageModel
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    @ObservedObject package var store: ActivitySavedFilters = .shared

    package init(page: ActivityPageModel, theme: ChromeTheme) {
        self._page = ObservedObject(wrappedValue: page)
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View {
        let text = page.filter(page.section).trimmingCharacters(in: .whitespaces)
        let own = store.saved
        Menu {
            Button("Save This Filter…") { page.actions.nameFilter(text, page.section) }
                .disabled(text.isEmpty)
            Divider()
            ForEach(store.all) { saved in
                Button(saved.name + " — " + saved.said) { page.applySavedFilter(saved) }
            }
            if !own.isEmpty {
                Divider()
                Menu("Remove") {
                    ForEach(own) { saved in Button(saved.name) { store.remove(saved.id) } }
                }
            }
        } label: {
            Image(systemName: own.isEmpty ? "bookmark" : "bookmark.fill").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help(KeyHints.help("Saved filters, Overterm's and yours — also in the palette", command: "palette.show", keys: keys))
        .accessibilityIdentifier("activity.savedFilters")
    }
}
