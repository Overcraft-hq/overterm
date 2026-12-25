import Darwin
import Foundation

/// A process's row on the Activity page (docs/design/activity/analysis.md,
/// 6.4, 6.5): what one full snapshot said of it. Values only; a first
/// sample's CPU is nil, drawn "—", never 0.
package struct ActivityProcessRow: ResourceTableRow, Sendable {
    /// Its values, one reference shared by every copy until one of them
    /// changes (10.4): a build copies a row many times — sorted, grouped,
    /// Listening's, the held merge —, each copy a retain.
    private final class Storage: @unchecked Sendable {
        let id: String
        let identity: ActivityProcessID
        let name: String
        var cpu: Double?
        let memory: UInt64?
        let threads: Int32?
        let state: ActivityState
        let started: Date
        let startedText: String
        let user: String
        let isOwn: Bool
        let tab: UUID?
        let tabTitle: String?
        var owner: ActivityOwner? = nil
        var checkout: String? = nil
        var whereText: String = ""
        var listening: [Int] = []
        var depth: Int = 0
        var hasChildren: Bool = false
        var folded: Bool = false
        var agentCounts: String? = nil
        var dimmed: Bool = false
        var parentPID: pid_t = 0
        var group: pid_t = 0
        var nice: Int8 = 0
        var terminal: String? = nil
        var command: String? = nil
        var label: String? = nil
        var path: String? = nil
        var residentSize: UInt64? = nil
        var cpuTime: UInt64? = nil
        var priority: Int32? = nil
        var energy: Double? = nil
        var idleWakeups: Double? = nil
        var diskRead: Double? = nil
        var diskWritten: Double? = nil
        var sleepHold: ActivitySleepHold? = nil
        var strip: [Double?]? = nil
        var stripSince: Date? = nil
        var isNew: Bool = false
        var newSince: Date? = nil
        var ended: Bool = false
        var chips: [ActivityRowChip] = []
        var translated: Bool = false
        var ignoresHangup: Bool = false
        var pane: Int? = nil
        var branch: String? = nil
        var boundUDP: [Int] = []
        var connected: Bool = false
        var stoppedHere: Bool = false
        var backgroundHere: Bool = false
        var bulkEligible: Bool = false

        init(
            id: String, identity: ActivityProcessID, name: String, cpu: Double? = nil, memory: UInt64?, threads: Int32?, state: ActivityState, started: Date, startedText: String, user: String,
            isOwn: Bool, tab: UUID?, tabTitle: String?
        ) {
            self.id = id
            self.identity = identity
            self.name = name
            self.cpu = cpu
            self.memory = memory
            self.threads = threads
            self.state = state
            self.started = started
            self.startedText = startedText
            self.user = user
            self.isOwn = isOwn
            self.tab = tab
            self.tabTitle = tabTitle
        }

        /// A copy of `other`, for a row about to change.
        init(copying other: Storage) {
            id = other.id
            identity = other.identity
            name = other.name
            cpu = other.cpu
            memory = other.memory
            threads = other.threads
            state = other.state
            started = other.started
            startedText = other.startedText
            user = other.user
            isOwn = other.isOwn
            tab = other.tab
            tabTitle = other.tabTitle
            owner = other.owner
            checkout = other.checkout
            whereText = other.whereText
            listening = other.listening
            depth = other.depth
            hasChildren = other.hasChildren
            folded = other.folded
            agentCounts = other.agentCounts
            dimmed = other.dimmed
            parentPID = other.parentPID
            group = other.group
            nice = other.nice
            terminal = other.terminal
            command = other.command
            label = other.label
            path = other.path
            residentSize = other.residentSize
            cpuTime = other.cpuTime
            priority = other.priority
            energy = other.energy
            idleWakeups = other.idleWakeups
            diskRead = other.diskRead
            diskWritten = other.diskWritten
            sleepHold = other.sleepHold
            strip = other.strip
            stripSince = other.stripSince
            isNew = other.isNew
            newSince = other.newSince
            ended = other.ended
            chips = other.chips
            translated = other.translated
            ignoresHangup = other.ignoresHangup
            pane = other.pane
            branch = other.branch
            boundUDP = other.boundUDP
            connected = other.connected
            stoppedHere = other.stoppedHere
            backgroundHere = other.backgroundHere
            bulkEligible = other.bulkEligible
        }

        func same(as other: Storage) -> Bool {
            id == other.id
                && identity == other.identity
                && name == other.name
                && cpu == other.cpu
                && memory == other.memory
                && threads == other.threads
                && state == other.state
                && started == other.started
                && startedText == other.startedText
                && user == other.user
                && isOwn == other.isOwn
                && tab == other.tab
                && tabTitle == other.tabTitle
                && owner == other.owner
                && checkout == other.checkout
                && whereText == other.whereText
                && listening == other.listening
                && depth == other.depth
                && hasChildren == other.hasChildren
                && folded == other.folded
                && agentCounts == other.agentCounts
                && dimmed == other.dimmed
                && parentPID == other.parentPID
                && group == other.group
                && nice == other.nice
                && terminal == other.terminal
                && command == other.command
                && label == other.label
                && path == other.path
                && residentSize == other.residentSize
                && cpuTime == other.cpuTime
                && priority == other.priority
                && energy == other.energy
                && idleWakeups == other.idleWakeups
                && diskRead == other.diskRead
                && diskWritten == other.diskWritten
                && sleepHold == other.sleepHold
                && strip == other.strip
                && stripSince == other.stripSince
                && isNew == other.isNew
                && newSince == other.newSince
                && ended == other.ended
                && chips == other.chips
                && translated == other.translated
                && ignoresHangup == other.ignoresHangup
                && pane == other.pane
                && branch == other.branch
                && boundUDP == other.boundUDP
                && connected == other.connected
                && stoppedHere == other.stoppedHere
                && backgroundHere == other.backgroundHere
                && bulkEligible == other.bulkEligible
        }
    }

    private var storage: Storage

    package init(
        id: String, identity: ActivityProcessID, name: String, cpu: Double? = nil, memory: UInt64?, threads: Int32?, state: ActivityState, started: Date, startedText: String, user: String,
        isOwn: Bool, tab: UUID?, tabTitle: String?
    ) {
        storage = Storage(
            id: id, identity: identity, name: name, cpu: cpu, memory: memory, threads: threads, state: state, started: started, startedText: startedText, user: user, isOwn: isOwn, tab: tab,
            tabTitle: tabTitle)
    }

    /// Its storage, its own: copied first when another row shares it.
    private mutating func unique() -> Storage {
        if !isKnownUniquelyReferenced(&storage) { storage = Storage(copying: storage) }
        return storage
    }

    package static func == (lhs: ActivityProcessRow, rhs: ActivityProcessRow) -> Bool {
        lhs.storage === rhs.storage || lhs.storage.same(as: rhs.storage)
    }

    /// Its identity's "pid:start": the selection's key, never the pid alone.
    package var id: String { storage.id }
    package var identity: ActivityProcessID { storage.identity }
    package var name: String { storage.name }
    package var cpu: Double? {
        get { storage.cpu }
        set { unique().cpu = newValue }
    }
    /// The footprint, Activity Monitor's Memory; nil for another user's.
    package var memory: UInt64? { storage.memory }
    package var threads: Int32? { storage.threads }
    package var state: ActivityState { storage.state }
    /// `p_starttime`.
    package var started: Date { storage.started }
    /// The Started column's words: today's start as its time, an earlier
    /// one as its date — made with the rows, off the main thread.
    package var startedText: String { storage.startedText }
    /// Its effective user's name.
    package var user: String { storage.user }
    package var isOwn: Bool { storage.isOwn }
    /// The tab it runs in (a pane's tree, or what carries the pane's tag),
    /// by its title; nil outside every tab.
    package var tab: UUID? { storage.tab }
    package var tabTitle: String? { storage.tabTitle }
    /// Who it belongs to, and why (6.5).
    package var owner: ActivityOwner? {
        get { storage.owner }
        set { unique().owner = newValue }
    }
    /// Its tab's checkout, by its folder's name.
    package var checkout: String? {
        get { storage.checkout }
        set { unique().checkout = newValue }
    }
    /// The Where column's words: tab · checkout · agent, or its owner.
    package var whereText: String {
        get { storage.whereText }
        set { unique().whereText = newValue }
    }
    /// The TCP ports it listens on, by number.
    package var listening: [Int] {
        get { storage.listening }
        set { unique().listening = newValue }
    }
    /// Its depth in the list's tree, whether it has children there, and
    /// whether they are folded.
    package var depth: Int {
        get { storage.depth }
        set { unique().depth = newValue }
    }
    package var hasChildren: Bool {
        get { storage.hasChildren }
        set { unique().hasChildren = newValue }
    }
    package var folded: Bool {
        get { storage.folded }
        set { unique().folded = newValue }
    }
    /// An agent's row: what runs under it, counted ("12 MCP · 3 shells").
    package var agentCounts: String? {
        get { storage.agentCounts }
        set { unique().agentCounts = newValue }
    }
    /// Kept in a filtered tree only as a match's ancestor: drawn dimmed,
    /// so the match keeps its place (6.6).
    package var dimmed: Bool {
        get { storage.dimmed }
        set { unique().dimmed = newValue }
    }

    // What the other columns, the filter and the detail read (6.5, 6.6):
    // kinfo's record, the masked command, the usage beyond the footprint.
    package var parentPID: pid_t {
        get { storage.parentPID }
        set { unique().parentPID = newValue }
    }
    package var group: pid_t {
        get { storage.group }
        set { unique().group = newValue }
    }
    package var nice: Int8 {
        get { storage.nice }
        set { unique().nice = newValue }
    }
    /// Its controlling terminal's name (`ttys003`); nil without one.
    package var terminal: String? {
        get { storage.terminal }
        set { unique().terminal = newValue }
    }
    /// argv masked as it was read (9.3); nil for another user's, or unread.
    package var command: String? {
        get { storage.command }
        set { unique().command = newValue }
    }
    /// An interpreter's label (`ActivityText.label`).
    package var label: String? {
        get { storage.label }
        set { unique().label = newValue }
    }
    package var path: String? {
        get { storage.path }
        set { unique().path = newValue }
    }
    package var residentSize: UInt64? {
        get { storage.residentSize }
        set { unique().residentSize = newValue }
    }
    /// User and system CPU time, ns.
    package var cpuTime: UInt64? {
        get { storage.cpuTime }
        set { unique().cpuTime = newValue }
    }
    package var priority: Int32? {
        get { storage.priority }
        set { unique().priority = newValue }
    }
    /// W, an estimate.
    package var energy: Double? {
        get { storage.energy }
        set { unique().energy = newValue }
    }
    /// Idle wake-ups a second (`ri_pkg_idle_wkups`, Activity Monitor's).
    package var idleWakeups: Double? {
        get { storage.idleWakeups }
        set { unique().idleWakeups = newValue }
    }
    /// Bytes a second.
    package var diskRead: Double? {
        get { storage.diskRead }
        set { unique().diskRead = newValue }
    }
    package var diskWritten: Double? {
        get { storage.diskWritten }
        set { unique().diskWritten = newValue }
    }
    /// What its power assertions keep awake; nil where nothing was read.
    package var sleepHold: ActivitySleepHold? {
        get { storage.sleepHold }
        set { unique().sleepHold = newValue }
    }
    /// Its CPU, 15 min, a cell of 15 s each (`ActivityRing`), nil where not
    /// sampled; nil without any history. `stripSince`: when it began, when
    /// that is inside the 15 minutes.
    package var strip: [Double?]? {
        get { storage.strip }
        set { unique().strip = newValue }
    }
    package var stripSince: Date? {
        get { storage.stripSince }
        set { unique().stripSince = newValue }
    }
    /// New since the rows shown last (6.7): tinted for a tick, or 3 s
    /// when ticks are faster — since `newSince`.
    package var isNew: Bool {
        get { storage.isNew }
        set { unique().isNew = newValue }
    }
    package var newSince: Date? {
        get { storage.newSince }
        set { unique().newSince = newValue }
    }
    /// Gone since the last census: shown once more, dimmed, "ended".
    package var ended: Bool {
        get { storage.ended }
        set { unique().ended = newValue }
    }
    /// What changed, on this row (6.11).
    package var chips: [ActivityRowChip] {
        get { storage.chips }
        set { unique().chips = newValue }
    }
    /// Intel code under Rosetta.
    package var translated: Bool {
        get { storage.translated }
        set { unique().translated = newValue }
    }
    package var ignoresHangup: Bool {
        get { storage.ignoresHangup }
        set { unique().ignoresHangup = newValue }
    }
    /// Its pane's number in its tab, from 1.
    package var pane: Int? {
        get { storage.pane }
        set { unique().pane = newValue }
    }
    package var branch: String? {
        get { storage.branch }
        set { unique().branch = newValue }
    }
    /// The UDP ports it is bound on.
    package var boundUDP: [Int] {
        get { storage.boundUDP }
        set { unique().boundUDP = newValue }
    }
    /// It holds an established TCP connection.
    package var connected: Bool {
        get { storage.connected }
        set { unique().connected = newValue }
    }
    /// Activity stopped it, or put it in the background (6.10): only those
    /// are said so — the background state can't be read back (3.9).
    package var stoppedHere: Bool {
        get { storage.stoppedHere }
        set { unique().stoppedHere = newValue }
    }
    package var backgroundHere: Bool {
        get { storage.backgroundHere }
        set { unique().backgroundHere = newValue }
    }
    /// Left Behind (6.9): a bulk Stop may take it — certain, not ignoring
    /// SIGHUP, detached, an app nor a terraform write, nor kept.
    package var bulkEligible: Bool {
        get { storage.bulkEligible }
        set { unique().bulkEligible = newValue }
    }

    package var height: CGFloat { ResourceListMetrics.rowHeight }

    /// What VoiceOver says of it (6.4): name, pid, CPU, where.
    package var accessibilityLabel: String {
        var words = ["\(name), pid \(identity.pid)"]
        if let cpu { words.append("\(ActivityRows.percent(cpu)) percent CPU") }
        if let tabTitle {
            words.append("in “\(tabTitle)”")
            if let checkout { words.append(checkout) }
        } else if let label = owner.flatMap(ActivityRows.ownerLabel) {
            words.append(label)
        } else if !isOwn {
            words.append(user)
        }
        if ended { words.append("ended") } else if isNew { words.append("new") }
        return words.joined(separator: ", ")
    }
}

/// What the page says around its lists (6.4): the counts, the busiest
/// five, the meters, whether the census is still reading.
package struct ActivitySummary: Equatable, Sendable {
    /// Every process the table listed, and the user's.
    package var processes = 0
    package var own = 0
    /// The rows shown: fewer than `processes` in a test run (its own tabs')
    /// or with other users' left out.
    package var shown = 0
    /// Left Behind's rows in scope (6.9).
    package var leftBehind = 0
    package var listening = 0
    /// Of those, the ones another machine can reach (ACT-N10, `isExposed`).
    package var exposed = 0
    /// The rows the filter matched, its dimmed ancestors left out: `shown`
    /// when there is no filter.
    package var matched = 0
    /// The user's processes' threads, summed.
    package var threads = 0
    /// The user's processes' energy, summed (6.4): W, an estimate; nil
    /// where none was rated.
    package var energy: Double?
    /// The five busiest rows shown, CPU first: names, pids and rates only.
    package var busiest: [Busy] = []
    package var meters: SystemMeters?
    /// The meters' 15 minutes (6.11): the Mac's CPU and memory used.
    package var history: [TimeChartData] = []
    /// Identities the churn budget left for a later tick: still reading.
    package var unread = 0
    /// No rates yet: the first full tick.
    package var firstSample = true
    /// A test run lists only its own tabs' processes (9.9).
    package var scopedToRun = false
    /// What was read of every user's listeners (D-25).
    package var others = ActivityOtherListeners.off
    /// The user's zombies: ended, not yet reaped by their parent (6.4).
    package var zombies = 0
    /// Every stopped process of the tabs and the leftovers, whoever
    /// stopped it (`state:stopped`): the header counts those Activity
    /// didn't stop beside "stopped here", so a stop a crash forgot still
    /// shows (6.4). At most 1,000.
    package var stopped: [ActivityProcessID] = []
    /// `kern.maxprocperuid`, read once; nil where it couldn't be.
    package var processLimit: Int?

    /// Past 80% of the per-user limit (6.4): a new process may fail, and
    /// the verbs that would start one say so.
    package var nearProcessLimit: Bool {
        guard let processLimit, processLimit > 0 else { return false }
        return own * 5 > processLimit * 4
    }

    /// "9,100 of 10,666 processes", near the limit; nil otherwise.
    package var processLimitText: String? {
        guard nearProcessLimit, let processLimit else { return nil }
        let number = { (value: Int) in value.formatted(.number.locale(Locale(identifier: "en_US"))) }
        return "\(number(own)) of \(number(processLimit)) processes"
    }

    package struct Busy: Equatable, Sendable {
        package let id: String
        package let name: String
        package let cpu: Double
    }
}

/// What one full snapshot makes of the page: its rows, sorted, and what is
/// said around them. Pure, run off the main thread (7.7).
package struct ActivityPageContent: Sendable {
    /// Every process row in scope, flat, sorted: the switcher's, ⌘C's.
    package var processes: [ActivityProcessRow] = []
    /// Processes as the page lists them: grouped, as a tree (6.5).
    package var list: [ActivityListItem] = []
    /// Left Behind's section (6.9): its rows by checkout, by the same filter.
    package var leftBehind: [ActivityListItem] = []
    package var ports: [ActivityPortRow] = []
    /// Every listener of the rows in scope, whatever either filter says:
    /// the detail's, `o`'s (6.6 keeps each section's filter its own).
    package var listeners: [ActivityPortRow] = []
    /// Connection lines past Listening's cap (500): said below the list.
    package var droppedConnections = 0
    /// Every process row in scope before the filter: where the detail's
    /// tree stops (9.9 — a test run's own tabs' processes alone).
    package var identities: Set<ActivityProcessID> = []
    package var summary = ActivitySummary()
    /// The selection's process as a verb sees it (6.10): read here, off the
    /// main thread, with every owner of the snapshot — not only the rows
    /// a scope or a filter left —, so the list and the sheet class it alike.
    package var subject: ActivityVerbSubject?
    /// When its census was read: a process started after it is new to
    /// the next rows (6.7).
    package var madeAt: Date?
    /// Every row id it shows, Processes', its list's and Listening's: made
    /// off the main thread with the rows, what the selection is kept to.
    /// Nil where it wasn't made.
    package var shownIDs: Set<String>?
    /// The selection's history (`Options.historyOf`), made with the rows.
    package var detailHistory: ActivityDetailHistory?
    /// The snapshot's owners when they were read: a selection made between
    /// two publishes is read with them (`ActivityRows.subject`).
    package var attribution: ActivityAttribution?
    /// What making it cost, by part (10.4): times only.
    package var cost = ActivityRows.Cost()
    /// Each section's rows as the list draws them, made with the rest off
    /// the main thread (`ActivityRows.listRows`, 7.7); empty until made.
    package var processRows = ActivityListRows()
    package var leftBehindRows = ActivityListRows()
    package var portRows = ActivityListRows()
    /// Whether the three above were made: a content made elsewhere (a
    /// test's) has its rows mapped when asked.
    package var listRowsMade = false
    /// The tabs' processes as these rows remember them, for the next
    /// build; and the last 15 minutes' ended ones (ACT-N6) — those the
    /// last build remembered that this census no longer lists added, each
    /// one's strips read again.
    package var tabProcesses: [ActivityTabProcess] = []
    package var ended: [ActivityEndedProcess] = []

    /// `section`'s rows as the list draws them: those made with the
    /// content, else mapped now.
    package func listRows(_ section: ActivityPageModel.Section) -> ActivityListRows {
        if listRowsMade {
            switch section {
            case .processes: return processRows
            case .listening: return portRows
            case .leftBehind: return leftBehindRows
            }
        }
        switch section {
        case .processes: return ActivityListRows(list.map(ActivityListRow.init))
        case .listening: return ActivityListRows(ports.map(ActivityListRow.port))
        case .leftBehind: return ActivityListRows(leftBehind.map(ActivityListRow.init))
        }
    }
}

/// A section's rows as the list draws them (7.7): the rows, a token of
/// their ids in order and each id's place — made with the content off the
/// main thread, so the table neither compares every id nor looks the
/// selection up row by row on it.
package struct ActivityListRows: Sendable {
    package private(set) var rows: [ActivityListRow] = []
    /// The ids in order, hashed with their count: equal for the same
    /// order (`ResourceTable.order`).
    package private(set) var order = 0
    /// Each id's row, the first where an id comes twice.
    package private(set) var index: [String: Int] = [:]

    package init() {}

    package init(_ rows: [ActivityListRow]) {
        self.rows = rows
        var hasher = Hasher()
        hasher.combine(rows.count)
        index.reserveCapacity(rows.count)
        for (at, row) in rows.enumerated() {
            let id = row.id
            hasher.combine(id)
            if index[id] == nil { index[id] = at }
        }
        order = hasher.finalize()
    }

    /// These rows in their order with `next`'s values where it has them
    /// (6.7's held order): the order and the places are these.
    package func taking(_ next: ActivityListRows) -> ActivityListRows {
        var out = self
        out.rows = rows.map { row in next.index[row.id].map { next.rows[$0] } ?? row }
        return out
    }
}

package enum ActivityRows {
    /// How long a new process is tinted at least (6.7): 3 s, and never
    /// less than a tick.
    package static let newFor: TimeInterval = 3

    /// What a build of the rows cost, by part (10.4), ns of the kernel's
    /// clock (`CLOCK_UPTIME_RAW`): the owners, the rows, the list (filter,
    /// sort, groups, Left Behind, the selection's), Listening, the summary.
    package struct Cost: Hashable, Sendable {
        package var attribution: UInt64 = 0
        package var rows: UInt64 = 0
        package var list: UInt64 = 0
        package var ports: UInt64 = 0
        package var summary: UInt64 = 0
    }

    /// The kernel's clock, ns: what `Cost` counts in.
    package static func now() -> UInt64 { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }

    /// What the page lists of `snapshot`.
    package struct Options: Sendable {
        /// Tabs' titles, by id, every window's.
        package var titles: [UUID: String] = [:]
        /// What the main actor says of each tab: its title, checkout,
        /// branch, its place in the strips. `titles` makes them when empty.
        package var tabs: [UUID: ActivityTabFacts] = [:]
        /// The census's context the owners are read against (6.5).
        package var context = ActivityContext()
        /// Every known checkout (the tabs', the worktrees'), and running
        /// apps' bundles by pid.
        package var checkouts: [String] = []
        package var runningApps: [pid_t: String] = [:]
        /// How Processes is grouped and whether as a tree; nil: no list
        /// (the switcher's).
        package var grouping: ActivityGrouping? = .checkout
        package var tree = true
        package var scope = ActivityScope.mac
        /// Folds by row id (true folded); a row not in it takes its default.
        package var folds: [String: Bool] = [:]
        /// The containers running, with their usage (`DockerUsageMonitor`).
        package var containers: [ActivityContainer] = []
        /// A row a link shows: the groups holding it unfolded.
        package var reveal: String?
        /// Process rows a group shows before "+N more".
        package var groupLimit = 500
        /// Other users' processes too (`activity.everyone`).
        package var everyone = true
        /// A test run (`AppEnvironment.isIsolated`): only the run's own
        /// tabs' processes are rows, the rest counted (6.4, 9.9).
        package var isolated = false
        package var processSort: ResourceSort? = ResourceSort(column: "cpu", ascending: false)
        package var portSort: ResourceSort? = ResourceSort(column: "port")
        /// The process the page lists verbs for — the selection's —, and
        /// what the main actor knows of stopped and backgrounded ones.
        package var subjectOf: ActivityProcessID?
        /// The selection whose history the detail charts (6.11): made here,
        /// off the main thread, with the rows.
        package var historyOf: ActivityProcessID?
        package var known = ActivityVerbSubject.Known()
        /// What each section's filter field says (6.6).
        package var processFilter = ""
        package var portFilter = ""
        /// Listening's connections (`c`), the LaunchAgents' programs
        /// (`LaunchdJobs`), the ephemeral range's first port.
        package var connections = false
        package var launchAgents: [LaunchdJobs.Agent] = []
        package var ephemeralFirst = 49_152
        /// Every user's listeners as nettop last read them (D-25), and
        /// what was read of them: shown only where believed. launchd's
        /// socket jobs name pid 1's (`LaunchdSockets`).
        package var others: NettopListeners.Reading?
        package var othersState = ActivityOtherListeners.off
        package var launchdSockets: [LaunchdSockets.Job] = []
        /// The user's unix-socket listeners in Listening (D-32).
        package var unixSockets = false
        /// `kern.maxprocperuid` (6.4): the header's warning past 80%.
        package var processLimit: Int? = ActivityProcessLimit.perUser
        /// The rows shown before this census: what has gone since is shown
        /// once more, "ended" (6.7); one absent from them is new. Empty on
        /// a first build.
        package var previous: [ActivityProcessRow] = []
        /// Rows were shown before: a process absent from them that started
        /// after `shownAt` is new to the person, not merely to a page just
        /// opened.
        package var marksNew = false
        /// When the census `previous` was made of was read: a process
        /// started before it was there to be shown — a wider scope, a
        /// filter cleared, isn't new.
        package var shownAt: Date?
        /// The same census made again (a sort, a fold): `previous`'s ended
        /// rows stay as they were, still once.
        package var repeatsEnded = false
        /// The tabs' processes the last rows remembered (ACT-N6): one
        /// missing from this census ended.
        package var tabProcesses: [ActivityTabProcess] = []
        /// The tabs' processes that ended in the last 15 minutes, as the
        /// page keeps them: kept with this census's, their strips read again.
        package var ended: [ActivityEndedProcess] = []

        package init(
            titles: [UUID: String] = [:], tabs: [UUID: ActivityTabFacts] = [:], context: ActivityContext = ActivityContext(), checkouts: [String] = [], runningApps: [pid_t: String] = [:],
            grouping: ActivityGrouping? = .checkout, tree: Bool = true, scope: ActivityScope = ActivityScope.mac, folds: [String: Bool] = [:], containers: [ActivityContainer] = [],
            reveal: String? = nil, groupLimit: Int = 500, everyone: Bool = true, isolated: Bool = false, processSort: ResourceSort? = ResourceSort(column: "cpu", ascending: false),
            portSort: ResourceSort? = ResourceSort(column: "port"), subjectOf: ActivityProcessID? = nil, historyOf: ActivityProcessID? = nil, processFilter: String = "", portFilter: String = "",
            connections: Bool = false, launchAgents: [LaunchdJobs.Agent] = [], ephemeralFirst: Int = 49_152, others: NettopListeners.Reading? = nil,
            othersState: ActivityOtherListeners = ActivityOtherListeners.off, launchdSockets: [LaunchdSockets.Job] = [], unixSockets: Bool = false, processLimit: Int? = ActivityProcessLimit.perUser,
            previous: [ActivityProcessRow] = [], marksNew: Bool = false, shownAt: Date? = nil, repeatsEnded: Bool = false
        ) {
            self.titles = titles
            self.tabs = tabs
            self.context = context
            self.checkouts = checkouts
            self.runningApps = runningApps
            self.grouping = grouping
            self.tree = tree
            self.scope = scope
            self.folds = folds
            self.containers = containers
            self.reveal = reveal
            self.groupLimit = groupLimit
            self.everyone = everyone
            self.isolated = isolated
            self.processSort = processSort
            self.portSort = portSort
            self.subjectOf = subjectOf
            self.historyOf = historyOf
            self.processFilter = processFilter
            self.portFilter = portFilter
            self.connections = connections
            self.launchAgents = launchAgents
            self.ephemeralFirst = ephemeralFirst
            self.others = others
            self.othersState = othersState
            self.launchdSockets = launchdSockets
            self.unixSockets = unixSockets
            self.processLimit = processLimit
            self.previous = previous
            self.marksNew = marksNew
            self.shownAt = shownAt
            self.repeatsEnded = repeatsEnded
        }
    }

    /// `row`'s 15 minutes from the history (6.11): one of the user's, its
    /// strip and since when it began.
    package static func strip(_ row: inout ActivityProcessRow, in snapshot: ActivitySnapshot) {
        row.strip = snapshot.history.cpuStrip(.process(row.identity), now: snapshot.historyNow)
        row.stripSince = snapshot.history.since(.process(row.identity), now: snapshot.historyNow).map { snapshot.date(of: $0) }
    }

    /// `items` with a strip on each of the user's process rows that has none
    /// yet: what the list draws, a few hundred rows at most of thousands.
    package static func withStrips(_ items: [ActivityListItem], in snapshot: ActivitySnapshot) -> [ActivityListItem] {
        items.map { item in
            guard case .process(var row) = item, row.isOwn, row.strip == nil else { return item }
            strip(&row, in: snapshot)
            return .process(row)
        }
    }

    /// The tabs' facts as the rows read them: a title made into facts, each
    /// title masked — a tab's title is often the command running in it,
    /// masked as every command is wherever it leaves the strip (9.3).
    private static func tabFacts(_ options: Options) -> [UUID: ActivityTabFacts] {
        var tabFacts = options.tabs
        for (id, title) in options.titles where tabFacts[id] == nil { tabFacts[id] = ActivityTabFacts(id: id, title: title) }
        for (id, tab) in tabFacts { tabFacts[id]?.title = ActivityText.title(tab.title) }
        return tabFacts
    }

    /// Whether `owner` is Left Behind by this run's own pane or agent (6.9).
    package static func isRunsOwnLeftover(_ owner: ActivityOwner?) -> Bool {
        switch owner?.leftBehind {
        case .closedPane?, .agentRun?: true
        default: false
        }
    }

    /// Every owner of `snapshot` (6.5), with the main actor's facts.
    private static func owners(of snapshot: ActivitySnapshot, _ options: Options, tabs tabFacts: [UUID: ActivityTabFacts]) -> ActivityAttribution {
        ActivityAttribution.of(
            snapshot, context: options.context,
            inputs: ActivityAttribution.Inputs(
                tabs: tabFacts, checkouts: options.checkouts + tabFacts.values.compactMap(\.checkout), runningApps: options.runningApps))
    }

    /// `identity` as a verb sees it (6.10) in `snapshot`, with every owner:
    /// `attribution` when the rows read it, else read here. Off the main
    /// thread — the page's selection between two publishes.
    package static func subject(_ identity: ActivityProcessID, of snapshot: ActivitySnapshot, _ options: Options, attribution: ActivityAttribution?)
        -> ActivityVerbSubject?
    {
        let owners = attribution ?? owners(of: snapshot, options, tabs: tabFacts(options))
        return ActivityVerbSubject.read(identity, in: snapshot, owners: owners, known: options.known)
    }

    package static func content(of snapshot: ActivitySnapshot, _ options: Options) -> ActivityPageContent {
        var cost = Cost()
        var mark = now()
        func lap(_ part: inout UInt64) {
            let time = now()
            part = time &- mark
            mark = time
        }
        let tabFacts = tabFacts(options)
        let titles = tabFacts.mapValues(\.title)
        // The owners only where something reads them: the switcher's flat
        // rows over the whole Mac are ranked by CPU and port alone — unless
        // a selection's verbs are listed.
        let attribution =
            options.grouping == nil && options.scope == .mac && options.subjectOf == nil ? nil : owners(of: snapshot, options, tabs: tabFacts)
        lap(&cost.attribution)
        let today = Calendar.current.startOfDay(for: snapshot.date)
        // The Started column's words by start minute, as made before for
        // the same day; users' names by uid, one lock each.
        let knownStarts = StartedWords.cached(today: today)
        var madeStarts: [UInt64: String] = [:]
        var users: [uid_t: String] = [:]
        // The 15-minute strips: made for the rows the list draws, after it
        // is laid out (10.4) — for every row only where they sort it.
        let stripsInRows = options.processSort?.column == "cpu15"
        // Where each process runs: the first pane that places it.
        var tabs: [ActivityProcessID: UUID] = [:]
        for slice in snapshot.panes {
            for identity in slice.placed where tabs[identity] == nil { tabs[identity] = slice.tab }
        }
        let uid = snapshot.uid
        var panesByTab: [UUID: [String]] = [:]
        for slice in snapshot.panes { panesByTab[slice.tab, default: []].append(slice.tag) }
        var agentTabs: [ActivityProcessID: UUID] = [:]
        for slice in snapshot.panes { if let agent = slice.agent { agentTabs[agent] = slice.tab } }
        // The rows shown before, by identity: what was new, and each row's
        // id as made then — the same "pid:start", not formatted again.
        let before = options.previous.isEmpty ? [:] : Dictionary(options.previous.map { ($0.identity, $0) }, uniquingKeysWith: { first, _ in first })
        let wholeMac = options.scope == .mac
        var rows: [ActivityProcessRow] = []
        rows.reserveCapacity(snapshot.table.processes.count)
        var threads = 0
        var energy: Double?
        var rated = false
        var stopped: [ActivityProcessID] = []
        var zombies = 0
        for process in snapshot.table.processes {
            let identity = process.identity
            let own = process.isOwn(by: uid)
            if own, process.isZombie { zombies += 1 }
            let facts = snapshot.facts[identity]
            if own, let usage = facts?.usage { threads += Int(usage.threads) }
            if own, let watts = facts?.rates?.energy { energy = (energy ?? 0) + watts }
            if facts?.rates != nil { rated = true }
            // A test run's: its tabs' processes, and what its own closed
            // panes and agents' runs left (6.9).
            if options.isolated, tabs[identity] == nil, !isRunsOwnLeftover(attribution?[identity]) { continue }
            if !own, !options.everyone { continue }
            let owner = attribution?[identity]
            if process.isStopped, stopped.count < 1_000, tabs[identity] != nil || owner?.place == .leftBehind { stopped.append(identity) }
            guard wholeMac || inScope(owner, options.scope, tabs: tabFacts, context: options.context, identity: identity) else { continue }
            let tab = tabs[identity]
            let started = Date(timeIntervalSince1970: Double(identity.start) / 1_000_000)
            let minute = identity.start / 60_000_000
            let startedWords: String
            if let known = madeStarts[minute] ?? knownStarts[minute] {
                startedWords = known
            } else {
                startedWords = startedText(started, today: today)
                madeStarts[minute] = startedWords
            }
            let named = own ? uid : process.effectiveUID
            let user: String
            if let known = users[named] {
                user = known
            } else {
                user = userName(named)
                users[named] = user
            }
            let was = before[identity]
            var row = ActivityProcessRow(
                id: was?.id ?? identity.id, identity: identity, name: snapshot.name(of: identity) ?? process.shortName, cpu: facts?.rates?.cpuPercent,
                memory: facts?.usage?.footprint, threads: facts?.usage?.threads,
                state: ActivityState(status: process.status, runningThreads: own ? facts?.usage?.runningThreads : nil),
                started: started, startedText: startedWords, user: user, isOwn: own, tab: tab, tabTitle: tab.flatMap { titles[$0] })
            row.owner = owner
            row.checkout = tab.flatMap { tabFacts[$0]?.checkout }.map(folderName)
            row.branch = tab.flatMap { tabFacts[$0]?.branch }
            if let records = facts?.sockets?.records, !records.isEmpty {
                row.listening = Array(Set(records.filter(\.isListening).map { Int($0.localPort) })).sorted()
                row.boundUDP = Array(Set(records.filter(\.isBoundUDP).map { Int($0.localPort) })).sorted()
                row.connected = records.contains { $0.kind == .tcp && $0.state == .established }
            }
            row.parentPID = process.parentPID
            row.group = process.group
            row.nice = process.nice
            row.terminal = process.terminal.flatMap(terminalName)
            row.translated = process.flags.contains(.translated)
            row.ignoresHangup = process.ignoresHangup
            row.command = facts?.command
            row.label = facts?.label
            row.path = facts?.path
            row.residentSize = facts?.usage?.residentSize
            row.cpuTime = facts?.usage?.cpuTime
            row.priority = facts?.usage?.priority
            row.energy = facts?.rates?.energy
            row.idleWakeups = facts?.rates?.idleWakeupsPerSecond
            row.diskRead = facts?.rates?.diskReadPerSecond
            row.diskWritten = facts?.rates?.diskWrittenPerSecond
            row.sleepHold = snapshot.sleepHolds.map { $0[process.pid] ?? [] }
            if own {
                if stripsInRows { strip(&row, in: snapshot) }
                let agentTab = agentTabs[identity]
                let waiting = agentTab.flatMap { tabFacts[$0] }.flatMap { $0.waiting ? $0.waitingSince : nil }
                row.chips = ActivityChips.of(identity, agentWaitingSince: waiting, isAgent: agentTab != nil, in: snapshot)
            }
            if options.marksNew {
                if let was {
                    // Tinted on: a tick at least, 3 s at least.
                    if was.isNew, let since = was.newSince, snapshot.date.timeIntervalSince(since) < ActivityRows.newFor {
                        row.isNew = true
                        row.newSince = since
                    }
                } else if let shownAt = options.shownAt, started > shownAt {
                    row.isNew = true
                    row.newSince = snapshot.date
                }
            }
            if case .pane(let tag)? = owner?.place, let tab = owner?.tab {
                row.pane = panesByTab[tab]?.firstIndex(of: tag).map { $0 + 1 }
            }
            row.whereText = whereText(row, tabs: tabFacts)
            row.stoppedHere = process.isStopped && options.known.stoppedHere.contains(identity)
            row.backgroundHere = options.known.backgroundHere.contains(identity)
            if let owner, owner.place == .leftBehind {
                let terraform = TerraformCommandLine.tools.contains(ActivityPaneSet.executableName(process, facts: facts))
                row.bulkEligible = LeftBehind.isBulkEligible(
                    owner, process: process, terraformWrite: terraform, kept: options.context.kept.contains(identity))
            }
            rows.append(row)
        }
        StartedWords.remember(madeStarts, today: today)
        // A server not where it asked to be (6.8, 6.11).
        for (id, chip) in ActivityMovedServers.find(rows, tabs: tabFacts) {
            if let index = rows.firstIndex(where: { $0.id == id }) { rows[index].chips.append(chip) }
        }
        // Listening, the detail and the busiest read every row in scope:
        // Processes' filter is that section's alone (6.6).
        let inScope = rows
        // The tabs' processes remembered, and those remembered last time
        // that this census no longer lists: ended (ACT-N6).
        let remembered = Dictionary(options.tabProcesses.map { ($0.identity, $0) }, uniquingKeysWith: { first, _ in first })
        let tabProcesses = inScope.filter { $0.tab != nil && $0.isOwn }.map { row in
            // Its shell ran it in the foreground: the shell says how it ends.
            let parent = snapshot.table.parent(of: row.identity)
            let childOfShell = parent.flatMap { attribution?[$0.identity]?.paneRole } == .shell
            let shellRan = childOfShell && row.owner?.paneRole == .foreground
            // A shell with job control puts a command line's job in a group
            // of its own; what stays in the shell's is its prompt's or a hook's.
            let inShellsGroup = childOfShell && parent.map { snapshot.table.process(row.identity)?.group == $0.group } == true
            return ActivityTabProcess.remembered(
                row, before: remembered[row.identity], shellRan: shellRan, childOfShell: childOfShell, inShellsGroup: inShellsGroup,
                parentName: parent.map { snapshot.name(of: $0.identity) ?? $0.shortName }, seen: snapshot.date)
        }
        let gone = options.tabProcesses.filter { snapshot.table.process($0.identity) == nil }.map { process in
            ActivityEndedProcess(
                process: process.raised(by: snapshot.history.cellPoints(.process(process.identity), now: snapshot.historyNow)), ended: snapshot.date)
        }
        // The last 15 minutes' with those, their strips read again from the ring.
        let ended = ActivityEndedProcess.withStrips(
            ActivityEndedProcess.kept(options.ended, adding: gone, now: snapshot.date), ring: snapshot.history, now: snapshot.historyNow)
        // What has gone since the rows shown last: once more, dimmed (6.7)
        // — never into what the detail, Listening or the busiest read.
        for var gone in options.previous where (options.repeatsEnded || !gone.ended) && snapshot.table.process(gone.identity) == nil {
            gone.ended = true
            gone.isNew = false
            gone.newSince = nil
            gone.cpu = nil
            gone.chips = []
            gone.listening = []
            rows.append(gone)
        }
        lap(&cost.rows)
        // The filter (6.6): in a tree a match keeps its ancestors, dimmed.
        let filter = ActivityFilter(options.processFilter)
        var matched = rows.count { !$0.ended }
        if !filter.isEmpty {
            let kept = filtered(
                rows, by: filter, now: snapshot.date, ancestorsIn: options.grouping != nil && options.tree ? snapshot.table : nil,
                grouping: options.grouping)
            matched = kept.count { !$0.dimmed && !$0.ended }
            rows = kept
        }
        var content = ActivityPageContent()
        content.madeAt = snapshot.date
        content.attribution = attribution
        content.tabProcesses = tabProcesses
        content.ended = ended
        if let identity = options.subjectOf, let attribution {
            content.subject = ActivityVerbSubject.read(identity, in: snapshot, owners: attribution, known: options.known)
        }
        content.processes = sorted(rows, by: options.processSort)
        if let identity = options.historyOf, snapshot.table.process(identity)?.isOwn(by: uid) == true {
            content.detailHistory = ActivityDetailHistory.make(identity, in: snapshot)
        }
        if let grouping = options.grouping {
            // A checkout's containers are its scope's and wider's (6.5): a
            // tab's is its panes, what left them, its forwards.
            var listed = options
            if case .tab = options.scope { listed.containers = [] }
            // A filtered list shows what matches, never a stack it didn't.
            if !filter.isEmpty { listed.containers = [] }
            content.list = list(rows, grouping: grouping, in: snapshot, tabs: tabFacts, options: listed)
        }
        content.leftBehind = leftBehindList(rows, tabs: tabFacts, options: options)
        content.list = withStrips(content.list, in: snapshot)
        content.leftBehind = withStrips(content.leftBehind, in: snapshot)
        lap(&cost.list)
        // Listening (6.8): its listeners, owners, collisions and, asked
        // for, the user's connections.
        let portFilter = ActivityFilter(options.portFilter)
        var portInputs = ActivityPorts.Inputs()
        portInputs.context = options.context
        portInputs.tabs = tabFacts
        portInputs.containers = options.containers
        portInputs.launchAgents = options.launchAgents
        portInputs.ephemeralFirst = options.ephemeralFirst
        portInputs.connections = options.connections || portFilter.asksConnections
        portInputs.folds = options.folds
        portInputs.unfold = !portFilter.isEmpty
        portInputs.scope = options.scope
        portInputs.others = options.others
        portInputs.everyone = options.everyone
        portInputs.launchdSockets = options.launchdSockets
        portInputs.unixSockets = options.unixSockets
        let made = ActivityPorts.make(of: inScope, in: snapshot, inputs: portInputs)
        content.listeners = made.listeners
        content.droppedConnections = made.droppedConnections
        content.identities = Set(inScope.map(\.identity))
        var ports = made.rows
        if !portFilter.isEmpty { ports = ports.filter { $0.kind != .folded && portFilter.matches($0) } }
        // The fold last, whatever the sort.
        content.ports = sorted(ports.filter { $0.kind != .folded }, by: options.portSort) + ports.filter { $0.kind == .folded }
        lap(&cost.ports)
        var summary = ActivitySummary()
        summary.processes = snapshot.table.processes.count
        summary.own = snapshot.table.processes.lazy.filter { $0.isOwn(by: uid) }.count
        summary.shown = rows.count { !$0.ended }
        summary.leftBehind = inScope.count { $0.owner?.place == .leftBehind }
        summary.matched = matched
        // Every listener in scope, folded or filtered away too.
        summary.listening = made.listeners.count
        summary.exposed = made.listeners.count { $0.isExposed }
        summary.threads = threads
        summary.energy = energy
        summary.busiest = Array(
            inScope.compactMap { row in row.cpu.map { ActivitySummary.Busy(id: row.id, name: row.name, cpu: $0) } }.sorted { Shown.percent($0.cpu) > Shown.percent($1.cpu) }.prefix(5))
        summary.meters = snapshot.meters
        summary.history = ActivityHistoryCharts.charts(.system, subject: "system", measures: ActivityHistoryCharts.systemMeasures, in: snapshot)
        summary.unread = snapshot.unread
        summary.firstSample = !rated
        summary.scopedToRun = options.isolated
        summary.others = options.othersState
        summary.zombies = zombies
        summary.stopped = stopped
        summary.processLimit = options.processLimit
        content.summary = summary
        lap(&cost.summary)
        content.cost = cost
        return content
    }

    /// The rows `filter` keeps: its matches and, with a table to read
    /// parents from, their ancestors in the match's own tree, dimmed
    /// (6.6) — up to the first parent another group or owner holds: a
    /// pane's process up to the pane's login, never Overterm or launchd
    /// pulled into their groups.
    package static func filtered(
        _ rows: [ActivityProcessRow], by filter: ActivityFilter, now: Date, ancestorsIn table: ProcessTable?, grouping: ActivityGrouping? = nil
    ) -> [ActivityProcessRow] {
        var keep = Set<ActivityProcessID>()
        var dim = Set<ActivityProcessID>()
        let present = Dictionary(rows.map { ($0.identity, $0) }, uniquingKeysWith: { first, _ in first })
        for row in rows where filter.matches(row, now: now) {
            keep.insert(row.identity)
            guard let table else { continue }
            // Up the parents among the rows, bounded by their number.
            var current = row.identity
            for _ in 0..<min(rows.count, 256) {
                guard let parent = table.parent(of: current)?.identity, let above = present[parent], sameTree(above, row, grouping: grouping) else {
                    break
                }
                if !keep.contains(parent) { dim.insert(parent) }
                current = parent
            }
        }
        dim.subtract(keep)
        return rows.compactMap { row in
            if keep.contains(row.identity) { return row }
            guard dim.contains(row.identity) else { return nil }
            var dimmed = row
            dimmed.dimmed = true
            return dimmed
        }
    }

    /// Whether `above` sits in `row`'s tree as the list draws it: the same
    /// owner's place and the same group.
    package static func sameTree(_ above: ActivityProcessRow, _ row: ActivityProcessRow, grouping: ActivityGrouping?) -> Bool {
        guard above.owner?.place == row.owner?.place else { return false }
        switch grouping {
        case .agent?: return above.owner?.agent == row.owner?.agent
        case .user?: return above.user == row.user
        case .app?:
            // `byApp`'s key: an app's place, else the executable's name.
            switch row.owner?.place {
            case .app?, .engine?, .overterm?, .anotherOverterm?: return true
            default: return above.name == row.name
            }
        case .checkout?, .tab?, .none?, nil: return true
        }
    }

    private static let terminals = NSLock()
    nonisolated(unsafe) private static var terminalNames: [dev_t: String] = [:]

    /// A terminal's name (`ttys003`), `devname_r`, kept for the app's life.
    package static func terminalName(_ device: dev_t) -> String? {
        if let known = terminals.withLock({ terminalNames[device] }) { return known.isEmpty ? nil : known }
        var buffer = [CChar](repeating: 0, count: 64)
        let name = devname_r(device, S_IFCHR, &buffer, Int32(buffer.count)).map { String(cString: $0) } ?? ""
        terminals.withLock { terminalNames[device] = name }
        return name.isEmpty ? nil : name
    }

    /// The processes in `sort`'s order, a column's missing values last. CPU
    /// and memory by what the column shows (`Shown`), so two processes the
    /// list draws alike keep their places — the order they came in, the
    /// table's — and a re-sort moves a row only for a change a person can
    /// see (6.7).
    /// `ResourceSort.sorted`, made here: called across the module
    /// boundary it is never specialized, and 5,000 rows sorted through its
    /// generic witnesses cost the list 8 ms a tick (activityPerf). The same
    /// order — by `key`, equal keys and none (last) in the order they came.
    private static func order<Item, Key: Comparable>(_ items: [Item], _ sort: ResourceSort, by key: (Item) -> Key?) -> [Item] {
        let keyed = items.map(key)
        let ascending = sort.ascending
        return items.indices
            .sorted { a, b in
                switch (keyed[a], keyed[b]) {
                case (let x?, let y?) where x != y: ascending ? x < y : x > y
                case (.some, nil): true
                case (nil, .some): false
                default: a < b
                }
            }
            .map { items[$0] }
    }

    package static func sorted(_ rows: [ActivityProcessRow], by sort: ResourceSort?) -> [ActivityProcessRow] {
        guard let sort else { return rows }
        switch sort.column {
        case "name": return order(rows, sort) { $0.name.lowercased() }
        case "pid": return order(rows, sort) { $0.identity.pid }
        case "cpu": return order(rows, sort) { $0.cpu.map(Shown.percent) }
        case "memory": return order(rows, sort) { $0.memory.map(Shown.bytes) }
        case "threads": return order(rows, sort) { $0.threads }
        case "state": return order(rows, sort) { $0.state.letter.isEmpty ? nil : $0.state.letter }
        case "started": return order(rows, sort) { $0.started }
        case "user": return order(rows, sort) { $0.user }
        case "where": return order(rows, sort) { $0.tabTitle?.lowercased() }
        case "rss": return order(rows, sort) { $0.residentSize }
        case "time": return order(rows, sort) { $0.cpuTime }
        case "nice": return order(rows, sort) { Int($0.nice) }
        case "priority": return order(rows, sort) { $0.priority }
        case "ppid": return order(rows, sort) { $0.parentPID }
        case "pgid": return order(rows, sort) { $0.group }
        case "tty": return order(rows, sort) { $0.terminal }
        case "kind": return order(rows, sort) { $0.translated ? 1 : 0 }
        case "path": return order(rows, sort) { $0.path }
        case "command": return order(rows, sort) { $0.command }
        case "cpu15": return order(rows, sort) { row in row.strip.flatMap { cells in cells.compactMap { $0 }.max() } }
        case "energy": return order(rows, sort) { $0.energy }
        case "wakeups": return order(rows, sort) { $0.idleWakeups }
        case "diskRead": return order(rows, sort) { $0.diskRead }
        case "diskWritten": return order(rows, sort) { $0.diskWritten }
        case "sleep": return order(rows, sort) { $0.sleepHold.flatMap { $0.isEmpty ? nil : $0.rawValue } }
        default: return rows
        }
    }

    package static func sorted(_ rows: [ActivityPortRow], by sort: ResourceSort?) -> [ActivityPortRow] {
        guard let sort else { return rows }
        switch sort.column {
        case "port": return order(rows, sort) { $0.port }
        case "proto": return order(rows, sort) { $0.proto }
        case "address": return order(rows, sort) { $0.reach }
        case "process": return order(rows, sort) { $0.process.lowercased() }
        case "pid": return order(rows, sort) { $0.holder?.pid }
        case "where": return order(rows, sort) { $0.whereText.isEmpty ? nil : $0.whereText.lowercased() }
        case "owner": return order(rows, sort) { $0.ownerText.lowercased() }
        case "since": return order(rows, sort) { $0.since }
        case "clients": return order(rows, sort) { $0.clients }
        case "backlog": return order(rows, sort) { $0.backlogLimit > 0 ? $0.backlog : nil }
        case "note": return order(rows, sort) { $0.note }
        default: return rows
        }
    }

    /// A value as the list writes it, as a number that sorts as the words
    /// do: equal when they read alike. Pure.
    package enum Shown {
        /// `percent`'s tenths.
        package static func percent(_ value: Double) -> Int { Int((value * 10).rounded()) }

        /// `bytes`' unit and its digits: tenths below 100 of a unit, whole
        /// ones above, the unit first.
        package static func bytes(_ value: UInt64) -> Int {
            var amount = Double(value)
            var unit = 0
            while amount >= 1024, unit < 4 {
                amount /= 1024
                unit += 1
            }
            let tenths = unit == 0 || amount >= 100 ? Int(amount.rounded()) * 10 : Int((amount * 10).rounded())
            return unit * 100_000 + tenths
        }
    }

    /// The Started column's words made so far, by start minute, for one
    /// day (10.4): a crowded Mac's rows format 5,000 dates a tick otherwise,
    /// every tick the same ones. A time of day is its minute's, a date its
    /// day's; a new day starts it again.
    package enum StartedWords {
        private static let lock = NSLock()
        nonisolated(unsafe) private static var day = Date.distantPast
        nonisolated(unsafe) private static var words: [UInt64: String] = [:]

        /// The words made for `today`, none for another day.
        package static func cached(today: Date) -> [UInt64: String] { lock.withLock { day == today ? words : [:] } }

        /// `made` kept for `today`; the lot dropped past 16,384 minutes.
        package static func remember(_ made: [UInt64: String], today: Date) {
            guard !made.isEmpty else { return }
            lock.withLock {
                if day != today || words.count + made.count > 16_384 {
                    day = today
                    words = [:]
                }
                words.merge(made) { _, new in new }
            }
        }
    }

    // Formatting is thread-safe; only these two, made once.
    nonisolated(unsafe) private static let timeFormat: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "HH:mm"
        return formatter
    }()
    nonisolated(unsafe) private static let dayFormat: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "MMM d"
        return formatter
    }()

    /// A time of today as the page says it: "14:02".
    package static func clock(_ date: Date) -> String { timeFormat.string(from: date) }

    /// A start as the Started column says it: since `today`'s midnight as
    /// its time, earlier as its date.
    package static func startedText(_ date: Date, today: Date) -> String {
        (date >= today && date < today.addingTimeInterval(86_400) ? timeFormat : dayFormat).string(from: date)
    }

    /// A CPU share as the page writes it: one decimal, a dot whatever the
    /// locale (`Text(verbatim:)` draws it).
    package static func percent(_ value: Double) -> String { fixed(value, digits: 1) }

    /// `value` with `digits` (0–2) decimals as `%.Nf` writes it in the
    /// POSIX locale — a dot whatever the person's —, made from integers:
    /// Foundation's `String(format:locale:)` goes through ICU's number
    /// formatter, most of what a list's cell cost to write (7.7). A value a
    /// hair from a half, where only the exact binary value says which way
    /// `%f` rounds, and a huge one are Foundation's still. Pure.
    package static func fixed(_ value: Double, digits: Int) -> String {
        let scale: Int64 = digits == 0 ? 1 : digits == 1 ? 10 : 100
        let scaled = value * Double(scale)
        let fraction = scaled - scaled.rounded(.down)
        guard value.isFinite, abs(scaled) < 1e15, abs(fraction - 0.5) > 1e-6 else {
            return String(format: digits == 0 ? "%.0f" : digits == 1 ? "%.1f" : "%.2f", locale: posixLocale, value)
        }
        let magnitude = abs(Int64(scaled.rounded()))
        var text = value.sign == .minus ? "-" : ""
        text += String(magnitude / scale)
        if digits > 0 {
            let decimals = String(magnitude % scale)
            text += "." + String(repeating: "0", count: digits - decimals.count) + decimals
        }
        return text
    }

    /// For what `fixed` leaves to Foundation: made once.
    private static let posixLocale = Locale(identifier: "en_US_POSIX")

    /// A footprint in Activity Monitor's units.
    package static func bytes(_ value: UInt64) -> String {
        let units = ["B", "KB", "MB", "GB", "TB"]
        var amount = Double(value)
        var unit = 0
        while amount >= 1024, unit < units.count - 1 {
            amount /= 1024
            unit += 1
        }
        return fixed(amount, digits: unit == 0 || amount >= 100 ? 0 : 1) + " " + units[unit]
    }

    /// A uid's login name, its number where it has none (`ProcessRole.userName`).
    package static func userName(_ uid: uid_t) -> String { ProcessRole.userName(uid) }
}

/// What Listening knows of every user's listeners (D-25), said under the
/// list: every "none" must be true (6.4).
package enum ActivityOtherListeners: Equatable, Sendable {
    /// `activity.otherListeners` is off.
    case off
    /// Nothing can be read here: why ("not read in a test run").
    case unavailable(String)
    /// Not read yet.
    case reading
    /// Read, and its answer held every listener of yours libproc found;
    /// read again every `period` seconds.
    case checked(Date, period: TimeInterval)
    /// Read, with none of yours to check it against.
    case unchecked(Date, period: TimeInterval)
    /// Read blind: its answer lacked yours — unknown, nothing shown.
    case blind(missing: Int)
    /// nettop failed: why.
    case failed(String)

    /// Its state for a reading, against what libproc finds now; reads
    /// every `period` seconds (5 × `activity.interval`).
    package static func of(_ reading: NettopListeners.Reading?, period: TimeInterval) -> ActivityOtherListeners {
        guard let reading else { return .reading }
        switch reading.outcome {
        case .read(.checked): return .checked(reading.date, period: period)
        case .read(.unchecked): return .unchecked(reading.date, period: period)
        case .read(.blind(let missing)): return .blind(missing: missing)
        case .failed(let why): return .failed(why)
        }
    }

    /// "10 s", "2.5 s".
    private static func seconds(_ period: TimeInterval) -> String {
        let rounded = (period * 10).rounded() / 10
        return rounded == rounded.rounded() ? "\(Int(rounded)) s" : String(format: "%.1f s", locale: Locale(identifier: "en_US_POSIX"), rounded) + ""
    }

    /// The note's sentence.
    package var sentence: String {
        switch self {
        case .off: return "Other users' listeners — root's, macOS's — aren't read (Settings ▸ Activity)."
        case .unavailable(let why): return "Other users' listeners: \(why)."
        case .reading: return "Other users' listeners: reading…"
        case .checked(_, let period): return "Other users' listeners from nettop, every \(Self.seconds(period)), checked against yours."
        case .unchecked(_, let period):
            return "Other users' listeners from nettop, every \(Self.seconds(period)) — unchecked: none of yours listens to compare with."
        case .blind(let missing):
            return "Other users' listeners: unknown — nettop's answer lacked \(missing) of your own listener\(missing == 1 ? "" : "s"), so it was read blind."
        case .failed(let why): return "Other users' listeners: unknown — \(why)."
        }
    }
}

/// The per-user process limit (6.4): `kern.maxprocperuid`, read once.
package enum ActivityProcessLimit {
    package static let perUser: Int? = {
        var value: Int32 = 0
        var size = MemoryLayout<Int32>.size
        guard sysctlbyname("kern.maxprocperuid", &value, &size, nil, 0) == 0, value > 0 else { return nil }
        return Int(value)
    }()
}
