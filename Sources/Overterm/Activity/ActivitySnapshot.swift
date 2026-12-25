import Darwin
import Foundation

/// What a reader asks the census to read (docs/design/activity/analysis.md,
/// 7.3). Each costs what it reads; a reader wants the least that serves it.
package enum ActivityLevel: Hashable, Sendable {
    /// These tabs' panes' processes and Overterm's helpers: usage, the
    /// listening and bound-UDP sockets, the panes' agents' folders — what
    /// the pills, Tab Info and the overview show. Nil: every tab the
    /// context names. A process outside every pane's tree has its markers
    /// read once, to learn whether it carries a pane's tag.
    case light(tabs: Set<UUID>?)
    /// These processes in depth: every socket, peers included, the
    /// descriptor count, the working folder (the detail, a Stop's watch,
    /// Tab Info's rows on screen).
    case focus(Set<ActivityProcessID>)
    /// Every process: the user's read in full (usage, every socket, argv),
    /// the others' named (the page, the switcher, an agent's read).
    case full
    /// The system's meters alone (`SystemMeters`): no process beyond the
    /// table every tick reads — the menu bar item's numbers, a few
    /// counters a tick. Any full tick reads them too.
    case meters
}

/// Every level the readers want, merged into what one tick reads (7.1):
/// one tick serves them all.
package struct ActivityDemand: Hashable, Sendable {
    /// Every process.
    package var full = false
    /// Whose panes the light level reads; nil: every pane the context
    /// names; empty: none.
    package var tabs: Set<UUID>? = []
    /// Processes read in depth.
    package var focus: Set<ActivityProcessID> = []
    /// The system's meters, at any level (`ActivityLevel.meters`).
    package var meters = false

    package init() {}

    package init(_ levels: ActivityLevel...) { self.init(levels) }

    package init(_ levels: [ActivityLevel]) {
        for level in levels { add(level) }
    }

    package mutating func add(_ level: ActivityLevel) {
        switch level {
        case .light(let wanted):
            if let mine = tabs, let wanted { tabs = mine.union(wanted) } else { tabs = nil }
        case .focus(let identities): focus.formUnion(identities)
        case .full: full = true
        case .meters: meters = true
        }
    }

    /// Both read in one tick.
    package func merged(_ other: ActivityDemand) -> ActivityDemand {
        var merged = self
        merged.full = full || other.full
        if let mine = tabs, let theirs = other.tabs { merged.tabs = mine.union(theirs) } else { merged.tabs = nil }
        merged.focus.formUnion(other.focus)
        merged.meters = meters || other.meters
        return merged
    }

    package var isEmpty: Bool { !full && !meters && tabs?.isEmpty == true && focus.isEmpty }

    /// Whether a tick for this reads the meters: a full one always.
    package var readsMeters: Bool { full || meters }

    /// Whether any pane is read: then the user's processes outside every
    /// pane's tree have their markers read, and Overterm's helpers are read
    /// too.
    package var readsPanes: Bool { full || tabs.map { !$0.isEmpty } ?? true }

    /// Whether `pane`'s processes are read: at the full level every pane's.
    package func reads(_ pane: ActivityContext.Pane) -> Bool { full || tabs.map { $0.contains(pane.tab) } ?? true }

    /// Whether a tick for this reads everything `other` asks: a full one
    /// reads every pane and every process's usage and sockets — the folders
    /// it asks for come when they come, never waited for.
    package func covers(_ other: ActivityDemand) -> Bool {
        if full { return true }
        if other.full { return false }
        if other.meters, !meters { return false }
        switch (tabs, other.tabs) {
        case (nil, _): break
        case (.some, nil): return false
        case (let mine?, let theirs?): if !theirs.isSubset(of: mine) { return false }
        }
        return other.focus.isSubset(of: focus)
    }
}

/// What a tick knows of one process beyond `KERN_PROC_ALL`'s record (7.2,
/// 7.5). The reads it was given are cached by identity on the sampler's
/// queue; usage, rates and sockets are this tick's.
package struct ActivityFacts: Hashable, Sendable {
    /// Its values, one reference shared by every copy until one of them
    /// changes (10.4): every reader of a snapshot copies a process's facts
    /// out of its dictionary, often several times a build — a copy is a
    /// retain.
    private final class Storage: @unchecked Sendable {
        var name: String
        var isRead: Bool
        var path: String?
        var codeSigning: ActivityCodeSigning?
        var command: String?
        var label: String?
        var isCut: Bool
        var isTitle: Bool
        var argvAgent: Agent?
        var resumes: String?
        var markers: ProcessMarkers?
        var usage: ActivityUsage?
        var rates: ActivityRates?
        var sockets: SocketScan.Sockets?
        var folder: ProcessFolders.Folder?
        var responsible: ActivityProcessID?
        var responsibilityRead: Bool

        init(
            name: String, isRead: Bool = false, path: String? = nil, codeSigning: ActivityCodeSigning? = nil, command: String? = nil, label: String? = nil, isCut: Bool = false, isTitle: Bool = false,
            argvAgent: Agent? = nil, resumes: String? = nil, markers: ProcessMarkers? = nil, usage: ActivityUsage? = nil, rates: ActivityRates? = nil, sockets: SocketScan.Sockets? = nil,
            folder: ProcessFolders.Folder? = nil, responsible: ActivityProcessID? = nil, responsibilityRead: Bool = false
        ) {
            self.name = name
            self.isRead = isRead
            self.path = path
            self.codeSigning = codeSigning
            self.command = command
            self.label = label
            self.isCut = isCut
            self.isTitle = isTitle
            self.argvAgent = argvAgent
            self.resumes = resumes
            self.markers = markers
            self.usage = usage
            self.rates = rates
            self.sockets = sockets
            self.folder = folder
            self.responsible = responsible
            self.responsibilityRead = responsibilityRead
        }

        /// A copy of `other`, for a value about to change.
        init(copying other: Storage) {
            name = other.name
            isRead = other.isRead
            path = other.path
            codeSigning = other.codeSigning
            command = other.command
            label = other.label
            isCut = other.isCut
            isTitle = other.isTitle
            argvAgent = other.argvAgent
            resumes = other.resumes
            markers = other.markers
            usage = other.usage
            rates = other.rates
            sockets = other.sockets
            folder = other.folder
            responsible = other.responsible
            responsibilityRead = other.responsibilityRead
        }

        func same(as other: Storage) -> Bool {
            name == other.name
                && isRead == other.isRead
                && path == other.path
                && codeSigning == other.codeSigning
                && command == other.command
                && label == other.label
                && isCut == other.isCut
                && isTitle == other.isTitle
                && argvAgent == other.argvAgent
                && resumes == other.resumes
                && markers == other.markers
                && usage == other.usage
                && rates == other.rates
                && sockets == other.sockets
                && folder == other.folder
                && responsible == other.responsible
                && responsibilityRead == other.responsibilityRead
        }

        func hash(into hasher: inout Hasher) {
            hasher.combine(name)
            hasher.combine(isRead)
            hasher.combine(path)
            hasher.combine(codeSigning)
            hasher.combine(command)
            hasher.combine(label)
            hasher.combine(isCut)
            hasher.combine(isTitle)
            hasher.combine(argvAgent)
            hasher.combine(resumes)
            hasher.combine(markers)
            hasher.combine(usage)
            hasher.combine(rates)
            hasher.combine(sockets)
            hasher.combine(folder)
            hasher.combine(responsible)
            hasher.combine(responsibilityRead)
        }
    }

    private var storage: Storage

    package init(name: String) {
        storage = Storage(name: name)
    }

    /// Its storage, its own: copied first when another value shares it.
    private mutating func unique() -> Storage {
        if !isKnownUniquelyReferenced(&storage) { storage = Storage(copying: storage) }
        return storage
    }

    package static func == (lhs: ActivityFacts, rhs: ActivityFacts) -> Bool {
        lhs.storage === rhs.storage || lhs.storage.same(as: rhs.storage)
    }

    package func hash(into hasher: inout Hasher) { storage.hash(into: &hasher) }

    /// What a row calls it (6.5): the user's `pbi_name`, else its path's
    /// file; another user's its path's file — `p_comm`, cut at 16 bytes,
    /// only while nothing of it is read yet.
    package var name: String {
        get { storage.name }
        set { unique().name = newValue }
    }
    /// Read in full: its path and code signing, and for the user's its name
    /// and argv — read, or found unreadable (`command` nil then). One of the
    /// user's whose markers alone were read (outside every tree, at the
    /// light level) is named from its path but waits for its argv, false
    /// until the churn budget lets a level read it: pending, not failed.
    package var isRead: Bool {
        get { storage.isRead }
        set { unique().isRead = newValue }
    }
    package var path: String? {
        get { storage.path }
        set { unique().path = newValue }
    }
    package var codeSigning: ActivityCodeSigning? {
        get { storage.codeSigning }
        set { unique().codeSigning = newValue }
    }
    /// argv masked as it was read (`ProcessArguments`): the user's only;
    /// nil until read, or unreadable.
    package var command: String? {
        get { storage.command }
        set { unique().command = newValue }
    }
    /// An interpreter's or a package runner's label (`ActivityText.label`).
    package var label: String? {
        get { storage.label }
        set { unique().label = newValue }
    }
    /// argv ran past 64 KB: `command` ends "…cut".
    package var isCut: Bool {
        get { storage.isCut }
        set { unique().isCut = newValue }
    }
    /// argv[0] is a title the process wrote over its argv.
    package var isTitle: Bool {
        get { storage.isTitle }
        set { unique().isTitle = newValue }
    }
    /// The agent argv[0]'s file names, and the session id its `--resume`
    /// or `-r` gives, read off the raw words (`ProcessArguments`).
    package var argvAgent: Agent? {
        get { storage.argvAgent }
        set { unique().argvAgent = newValue }
    }
    package var resumes: String? {
        get { storage.resumes }
        set { unique().resumes = newValue }
    }
    /// The four names of its environment (9.2): nil for a process a pane's
    /// tree places (never read), a `CS_RESTRICT` one (hidden by the
    /// kernel), another user's, or one not read yet.
    package var markers: ProcessMarkers? {
        get { storage.markers }
        set { unique().markers = newValue }
    }
    /// This tick's usage, the user's processes the level read; `rates`
    /// nil is "—": a first sample, or none this tick.
    package var usage: ActivityUsage? {
        get { storage.usage }
        set { unique().usage = newValue }
    }
    package var rates: ActivityRates? {
        get { storage.rates }
        set { unique().rates = newValue }
    }
    /// Its sockets as this tick read them: at the light level only its
    /// listening and bound-UDP ones.
    package var sockets: SocketScan.Sockets? {
        get { storage.sockets }
        set { unique().sockets = newValue }
    }
    /// Its working folder, where a level asked (a pane's agent, a process
    /// in focus): the last read, never waited for.
    package var folder: ProcessFolders.Folder? {
        get { storage.folder }
        set { unique().folder = newValue }
    }
    /// The process macOS holds responsible for it, when another (6.5 rule
    /// 13, D-31): read at the full level while `activity.appServices` is
    /// on; nil when off, unknown or its own.
    package var responsible: ActivityProcessID? {
        get { storage.responsible }
        set { unique().responsible = newValue }
    }
    /// Whether `responsible` was read: false while off, where the call
    /// answers nothing, for another user's, or once the one read has gone —
    /// a nil then is unknown, never "none" (D-31).
    package var responsibilityRead: Bool {
        get { storage.responsibilityRead }
        set { unique().responsibilityRead = newValue }
    }
}

/// One pane's processes as the light level found them (6.5): the slices
/// Tab Info, the pills and the overview read.
package struct ActivityPaneSlice: Hashable, Sendable {
    package let tag: String
    package let tab: UUID
    /// Its `login`, while the table has it.
    package let login: ActivityProcessID?
    /// The login's descendants, parents linked by start time, depth first
    /// and oldest first: its tree.
    package let tree: [ActivityProcessID]
    /// Processes carrying its tag outside its tree (nohup, disown), and
    /// their descendants: a place for display, not the pane's set (6.5).
    package let tagged: [ActivityProcessID]
    /// The first agent in its tree (`Agent.of`), and which.
    package let agent: ActivityProcessID?
    package let agentKind: Agent?
    /// Of its tree, a burst's processes left unread for the next tick
    /// (`ActivitySampler.Limits.lightNewPerPane`).
    package var waiting = 0

    /// Where its processes show (6.5): the tree, then the tagged with their
    /// descendants — what the light level reads. For display only, never
    /// what a verb on the pane or its tab acts on: a tag goes further than
    /// the pane (2.4, item 14) — a tmux server and every session's shell on
    /// tmux's own ptys, an app started with `code .` and its helpers,
    /// ssh-agent, a job that ignores SIGHUP all carry it, with whatever
    /// they started. The pane's set (6.5) leaves those out.
    package var placed: [ActivityProcessID] { tree + tagged }
}

/// What a tick cost (7.3, 7.4), counts and times only.
package struct ActivityTickCost: Hashable, Sendable {
    /// From the table's read to the snapshot, on the kernel's clock
    /// (`CLOCK_UPTIME_RAW`): what the stretched cadence weighs.
    package var wall: UInt64 = 0
    /// The sampler's thread's CPU time (`CLOCK_THREAD_CPUTIME_ID`).
    package var cpu: UInt64 = 0
    package var processes = 0
    /// The user's.
    package var own = 0
    /// Identities read this tick: path, code signing, name, markers or argv.
    package var identitiesRead = 0
    /// argv read and masked this tick.
    package var commandsRead = 0
    /// Usage read this tick.
    package var usageRead = 0
    /// Processes whose sockets were walked this tick.
    package var socketsRead = 0
    /// New processes of a burst in a pane left for the next tick, unread
    /// (`ActivitySampler.Limits.lightNewPerPane`).
    package var deferred = 0
    /// Merging the tick into the history, ns of the Mac's own clock
    /// (`CLOCK_UPTIME_RAW`, a fake kernel's too: the work itself) (6.11).
    package var history: UInt64 = 0
}

/// One census (7.1): what one tick read, as values the main actor takes in
/// one hop. `table` is every process; `facts` what the tick's levels read,
/// and at the full level every process's.
package struct ActivitySnapshot: Sendable {
    /// Counts the sampler's ticks from 1.
    package let tick: Int
    /// What it read.
    package let demand: ActivityDemand
    /// When the table was read: `CLOCK_UPTIME_RAW`, ns, on the kernel's
    /// clock — an age is measured against it — and the wall clock then.
    package let time: UInt64
    package var date: Date
    /// The user it read for.
    package let uid: uid_t
    package let table: ProcessTable
    package let facts: [ActivityProcessID: ActivityFacts]
    /// The panes it read, in the context's order.
    package let panes: [ActivityPaneSlice]
    /// Overterm's helpers: the app's children that aren't panes' `login`s,
    /// and their descendants.
    package let helpers: [ActivityProcessID]
    /// The app's live children, oldest first, with `p_comm`, listed on the
    /// sampler's queue: what the main actor pairs each surface's `login`
    /// with when the snapshot lands (`SurfaceProcesses.pair`, 7.7). A
    /// zombie is left out: a `login` that ended before it was paired never
    /// pairs (7.10) — listed, the next surface's `login` shifted onto it.
    package let appChildren: [(pid: pid_t, start: UInt64, name: String)]
    /// Of those, the `login`s no pane of the tick's context was paired
    /// with, oldest first (`SurfaceProcesses.unclaimedLogins`, pure, run on
    /// the sampler's queue): the main actor only hands them to the
    /// surfaces waiting, in microseconds.
    package let unclaimedLogins: [ActivityProcessID]
    /// New identities its level wanted read and the churn budget left for
    /// a later tick: named from `p_comm` until then (7.3).
    package let unread: Int
    package var cost: ActivityTickCost
    /// The cadence is stretched to 5 s: a busy Mac (7.3).
    package let isStretched: Bool
    /// The system's meters, read at the full level (6.4); nil at the others
    /// and where they can't be read.
    package var meters: SystemMeters? = nil
    /// Who holds a sleep assertion, by pid (`IOPMCopyAssertionsByProcess`),
    /// read at the full level; nil where it wasn't read.
    package var sleepHolds: [pid_t: ActivitySleepHold]? = nil
    /// Every tick's history to this one (6.11): strips, the details.
    package var history = ActivityRing()
    /// When the table was read on the continuous clock
    /// (`CLOCK_MONOTONIC_RAW`, ns, which runs while the Mac sleeps): the
    /// history's times. Nil where it wasn't read: `time` then.
    package var historyTime: UInt64? = nil

    /// The history's now (6.11): a sleep lies between two of its times.
    package var historyNow: UInt64 { historyTime ?? time }

    /// Whether this reads everything `demand` asks.
    package func covers(_ demand: ActivityDemand) -> Bool { self.demand.covers(demand) }

    /// A time on the history's clock (`historyNow`'s) as the wall clock's,
    /// by this snapshot's own pair: a time before a sleep keeps its date.
    package func date(of history: UInt64) -> Date {
        date.addingTimeInterval(-(Double(historyNow) - Double(history)) / 1e9)
    }

    package func pane(_ tag: String) -> ActivityPaneSlice? { panes.first { $0.tag == tag } }

    /// Whether a pane `demand` reads has a burst's processes left for the
    /// next tick (`ActivityPaneSlice.waiting`): a lookup asks again then.
    package func waits(within demand: ActivityDemand) -> Bool {
        panes.contains { pane in pane.waiting > 0 && (demand.full || demand.tabs.map { $0.contains(pane.tab) } ?? true) }
    }

    package func panes(of tab: UUID) -> [ActivityPaneSlice] { panes.filter { $0.tab == tab } }

    /// What a row calls it: its facts' name, else `p_comm`.
    package func name(of identity: ActivityProcessID) -> String? {
        facts[identity]?.name ?? table.process(identity)?.shortName
    }
}
