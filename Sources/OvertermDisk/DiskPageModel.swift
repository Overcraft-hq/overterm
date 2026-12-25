import AppKit
import Combine
import Foundation

/// A row of the Disk page's list: a checkout or its group (Checkouts), a
/// tool's cache (Tools), an item of the folder Folders shows, a folder
/// that grew, or a line of What Grew.
package enum DiskListRow: ResourceTableRow, Sendable {
    case checkout(DiskCheckoutRow)
    case cache(DiskCacheRow)
    case item(DiskItemRow)
    case change(DiskChange)
    case grew(DiskGrowthRow)

    package var id: String {
        switch self {
        case .checkout(let row): row.id
        case .cache(let row): "cache:" + row.id
        case .item(let row): row.id
        case .change(let row): "change:" + row.path
        case .grew(let row): row.id
        }
    }

    package var height: CGFloat { ResourceListMetrics.rowHeight }

    package var accessibilityLabel: String {
        switch self {
        case .checkout(let row):
            "\(row.name), \(row.figures.map { DiskBytes.text($0.size) + ($0.kept.map { " as read " + DiskPageModel.keptAge($0) } ?? "") } ?? "not read yet")"
        case .cache(let row): "\(row.entry.name), \(row.sizeText)"
        case .item(let row): "\(row.name), \(DiskBytes.text(row.size))"
        case .change(let row): "\(row.path), \(DiskBytes.delta(row.delta))"
        case .grew(let row): "\(row.name), \(row.delta.map { DiskBytes.delta($0) } ?? "not listed then")"
        }
    }
}

/// An item of the folder Folders shows: a folder, a file, or what is
/// too small to list.
package struct DiskItemRow: Equatable, Sendable {
    /// `notRead`: the protected folders the scan passed over, named in one row.
    package enum Kind: Equatable, Sendable { case folder, file, smaller, notRead }

    package var id: String
    package var name: String
    package var path: String
    package var kind: Kind
    package var size: Int64
    /// Its share of the folder shown, 0…1.
    package var share: Double
    /// Its change since the scan compared with; nil when not known.
    package var delta: Int64?
    /// It couldn't be read, or what is under it wasn't all read.
    package var unreadable = false
    package var unread = false
    /// Folders under it macOS didn't let the scan list: at least this much.
    package var notReadable = 0
    /// On another volume: listed, never walked.
    package var otherVolume = false
    /// What it was at the scan: what Move to Trash compares at the button.
    package var identity: DiskIdentity?
    /// Its class, inside a checkout the census classed (design 6.4).
    package var diskClass: DiskClass?
    /// What removing it frees, when the scan knows (design 7.4).
    package var frees: Int64?
    /// A rule named this folder itself, not one above it (6.4).
    package var ruled = false
    /// How it comes back, as its rule says.
    package var comesBack: String?
    /// Files under it, as the scan counted.
    package var files: Int?
    /// Ticked for the review (`x`).
    package var ticked = false

    /// The Class column: "Build output", "Dependencies"…; nil unclassed.
    package var classText: String? {
        guard kind == .folder, let diskClass else { return nil }
        return diskClass == .notRecognised ? "Not recognised" : diskClass.title
    }

    /// The Frees column: "about 1.2 GB", said only where it differs from
    /// the size; nil else.
    package var freesText: String? {
        guard let frees, kind == .folder || kind == .file, !unread, notReadable == 0 else { return nil }
        guard abs(frees - size) > max(size / 20, 0) else { return nil }
        return "about " + DiskBytes.text(frees)
    }

    /// Its size as the list says it: "≥" where not all of it was read.
    package var sizeText: String {
        if kind == .notRead || otherVolume { return "—" }
        var words = (unread || notReadable > 0 ? "≥ " : "") + DiskBytes.text(size)
        if notReadable > 0 { words += " (\(notReadable) folder\(notReadable == 1 ? "" : "s") not readable)" }
        return words
    }
}

/// A Move to Trash as the window asks it (`WriteConfirmation`): what goes,
/// what it is, and what the never-list and the button check again.
package struct DiskTrashRequest: Sendable {
    package var title: String
    package var items: [DiskReclaimItem]
    /// What they hold together; nil: not all measured.
    package var total: Int64?
    /// What it is, in the question: a cache's note, or "Not recognised".
    package var what: String
    /// Asked typed before the button (D-8: a Not recognised row from 1 GB).
    package var typedName: String?
    package var context: DiskReclaimContext
    /// A checkout's folders (stage 3): reviewed row by row, Frees over
    /// their union from `tables` (each scan's shared table, by its root;
    /// one missing: not known), the typed name the window's to decide with
    /// what it knows of tabs and production (`DiskReclaimCheck.typedName`).
    package var review: [DiskReviewRow] = []
    package var tables: [String: DiskSharedTable] = [:]
    /// Asked again just before the button acts: a reason it may not now
    /// (a Terraform run going in the plugin cache).
    package var stillRefused: (@MainActor @Sendable () -> String?)?

    package init(
        title: String, items: [DiskReclaimItem], total: Int64?, what: String, typedName: String? = nil, context: DiskReclaimContext, review: [DiskReviewRow] = [],
        tables: [String: DiskSharedTable] = [:], stillRefused: (@MainActor @Sendable () -> String?)? = nil
    ) {
        self.title = title
        self.items = items
        self.total = total
        self.what = what
        self.typedName = typedName
        self.context = context
        self.review = review
        self.tables = tables
        self.stillRefused = stillRefused
    }
}

/// What the Disk page asks of the window: each change asked first
/// (`WriteConfirmation`), done there.
package struct DiskPageActions {
    /// Move these to the Trash, asked with each path, what it is and what
    /// they hold together; then `DiskReclaim` — read again, identity
    /// compared, gated —; `done` with the ones that went.
    package var trash: @MainActor (_ request: DiskTrashRequest, _ done: @escaping @MainActor ([String]) -> Void) -> Void = { _, _ in }
    /// Delete one checkout's Build output permanently (stage 6): asked
    /// more strongly than the Trash, its name typed; everything read again
    /// at the button, then `DiskReclaim.delete`; `done` with what it did.
    package var delete: @MainActor (_ request: DiskTrashRequest, _ done: @escaping @MainActor (DiskReclaim.Deletion) -> Void) -> Void = { _, _ in }
    /// What runs in each folder, mounts it, or writes its checkout's state
    /// (6.8, checks 3–5), by path — read off the main thread; a path left
    /// out of the answer couldn't be read, and is refused. `paths`: each
    /// folder and the known checkout it is in.
    package var live: @MainActor (_ paths: [String: String], _ done: @escaping @MainActor ([String: DiskLiveFacts]) -> Void) -> Void = { _, done in done([:]) }
    /// A cache's own command (or its dry run), asked with the command,
    /// then typed into a new tab and left for Return (D-7); `typed` once it is.
    package var type: @MainActor (_ entry: DiskCacheEntry, _ command: String, _ dryRun: Bool, _ frees: String?, _ typed: @escaping @MainActor () -> Void) -> Void = {
        _, _, _, _, _ in
    }
    /// Clean Selected (several Tools rows): one question for the plan —
    /// its commands typed into one new tab and left for Return, `trash`'s
    /// folders through the same checks as a single Move to Trash (the
    /// never-list and what runs read before the question, everything again
    /// at the button) —; `typed` once the line is typed, `moved` with what
    /// went to the Trash.
    package var cleanSelected:
        @MainActor (
            _ plan: DiskCleanPlan, _ trash: DiskTrashRequest?, _ typed: @escaping @MainActor () -> Void, _ moved: @escaping @MainActor ([String]) -> Void
        ) -> Void = { _, _, _, _ in }
    /// The checkouts Overterm knows: the window's tabs' and their worktrees'.
    package var checkouts: @MainActor () -> [String] = { [] }
    /// Every checkout every window knows, with what the windows say of it
    /// (Checkouts, 6.5): its repository's worktrees listed by git where no
    /// window lists them — `done` once, off nothing but git.
    package var knownCheckouts: @MainActor (_ done: @escaping @MainActor ([DiskKnownCheckout]) -> Void) -> Void = { done in done([]) }
    /// The selected tab's checkout: Folders' folder until another is chosen (D-3).
    package var selectedCheckout: @MainActor () -> String? = { nil }
    /// Remove Worktree…, the window's own removal — asked there, never
    /// `--force` from here.
    package var removeWorktree: @MainActor (String) -> Void = { _ in }
    /// Its tab brought forward, whichever window holds it; false: none.
    package var goToTab: @MainActor (String) -> Bool = { _ in false }
    /// The Files panel on the folder: false when it isn't in the window's tree.
    package var showInFiles: @MainActor (String) -> Void = { _ in }
    /// Docker's Clean Up, on the Docker page.
    package var dockerCleanUp: @MainActor () -> Void = {}
    /// Docker's sizes wanted while Tools shows (the engine's `/system/df`).
    package var wantDocker: @MainActor (Bool) -> Void = { _ in }
    /// Docker is on in Settings.
    package var dockerEnabled: @MainActor () -> Bool = { false }
    package var reveal: @MainActor (String) -> Void = { path in NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)]) }
    /// Several rows' folders selected in one Finder window.
    package var revealPaths: @MainActor ([String]) -> Void = { paths in NSWorkspace.shared.activateFileViewerSelecting(paths.map { URL(fileURLWithPath: $0) }) }
    /// Storage Settings, Disk Utility: an isolated run records them.
    package var openExternal: @MainActor (URL) -> Void = { url in NSWorkspace.shared.open(url) }
    /// A folder for Folders, picked by the person.
    package var chooseFolder: @MainActor (_ then: @escaping @MainActor (String) -> Void) -> Void = { _ in }
    package var copy: @MainActor (String) -> Void = { text in
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
    /// A key whose verb can't be done now: beeped, its reason said.
    package var beep: @MainActor () -> Void = {}

    package init() {}
}

/// The Disk page (⌥⌘V; docs/design/disk/analysis.md, 6.5): what takes
/// space and what can go — every checkout Overterm knows by what removing
/// it would free (Checkouts), the tools' caches with what cleans them
/// (Tools), a folder ranked by size and compared with an earlier scan
/// (Folders), and the volume's figures (Volume). It reads nothing while it
/// isn't the page on screen in a window that shows: Checkouts wants its
/// checkouts of the census, Tools measures, Folders scans when asked, and
/// all of it stops when it hides. Every walk is off the main thread and
/// bounded. Nothing is cleaned or moved but by a verb, asked first; files
/// go to the Trash, a worktree through the window's own removal.
@MainActor
package final class DiskPageModel: ObservableObject {
    package enum Section: String, CaseIterable, Identifiable, Sendable {
        case checkouts, tools, folders, volume, agents, grew

        package var id: String { rawValue }

        package var title: String {
            switch self {
            case .checkouts: "Checkouts"
            case .tools: "Tools"
            case .folders: "Folders"
            case .volume: "Volume"
            case .agents: "Agents"
            case .grew: "What Grew"
            }
        }

        package var symbol: String {
            switch self {
            case .checkouts: "arrow.triangle.branch"
            case .tools: "hammer"
            case .folders: "folder"
            case .volume: "internaldrive"
            case .agents: "person.2"
            case .grew: "chart.line.uptrend.xyaxis"
            }
        }

        /// Its digit on the page.
        package var key: String {
            switch self {
            case .checkouts: "1"
            case .tools: "2"
            case .folders: "3"
            case .volume: "4"
            case .agents: "5"
            case .grew: "6"
            }
        }

        /// Tools, Volume, Agents and What Grew are the Mac's whatever the scope (6.5, 6.10).
        package var isScoped: Bool { self == .checkouts || self == .folders }
    }

    /// The ladder (6.5, `[` and `]`): every checkout, one, or the
    /// selected tab's, following the selection.
    package enum Scope: String, CaseIterable, Identifiable, Sendable {
        case mac, checkout, tab

        package var id: String { rawValue }

        package var title: String {
            switch self {
            case .mac: "Mac"
            case .checkout: "Checkout"
            case .tab: "Tab"
            }
        }
    }

    @Published package var section: Section = .checkouts {
        didSet {
            guard section != oldValue else { return }
            AppEnvironment.defaults.set(section.rawValue, forKey: Self.sectionKey)
            selection = []
            said = nil
            keySaid = nil
            updateReading()
        }
    }
    @Published package private(set) var scope: Scope = .mac {
        didSet {
            guard scope != oldValue else { return }
            AppEnvironment.defaults.set(scope.rawValue, forKey: Self.scopeKey)
            selection = []
            if !rootChosen { followSelectedCheckout() }
            wantCheckouts()
        }
    }
    /// The checkout the Checkout rung holds; the Tab rung's follows the tab.
    @Published package private(set) var scopedCheckout: String?
    @Published package private(set) var tabCheckout: String?
    @Published package var grouping: DiskCheckoutGrouping = .repository {
        didSet {
            guard grouping != oldValue else { return }
            AppEnvironment.defaults.set(grouping.rawValue, forKey: Self.groupingKey)
            selection = []
        }
    }
    /// Each section's filter field.
    @Published package private(set) var filters: [Section: String] = [:]
    @Published package var cheatSheet = false
    @Published package var command: ResourceCommandBar?
    /// Bumped: the filter field takes the keyboard (`/`).
    @Published package private(set) var focusFilter = 0
    /// Bumped: the list takes the keyboard back.
    @Published package private(set) var focusList = 0
    /// Why the last key did nothing (rule 6); gone at the next key.
    @Published package internal(set) var keySaid: String?

    // Checkouts
    @Published package internal(set) var known: [DiskKnownCheckout] = []
    /// Their figures from the census, by path.
    @Published package internal(set) var figures: [String: DiskCheckoutFigures] = [:]
    /// Being walked now, by path.
    @Published package internal(set) var readingCheckouts: Set<String> = []
    @Published package var folded: Set<String> = []
    @Published package var checkoutSort = ResourceSort(column: "frees", ascending: false)
    /// The known checkouts were asked for and answered at least once.
    @Published package internal(set) var knownRead = false
    /// The hidden columns shown (Files, Shared, Cache, Other, Path).
    @Published package var shownExtras: Set<String> = [] {
        didSet { AppEnvironment.defaults.set(Array(shownExtras).sorted(), forKey: Self.extrasKey) }
    }

    // Tools
    @Published package private(set) var caches: [DiskCacheRow] = []
    /// When the caches were last measured: again when shown after 10 min.
    /// Published: the tests wait on it, not on time.
    @Published package private(set) var measuredAt: Date?

    // Folders
    /// Folders' scan going: files and bytes seen so far.
    @Published package private(set) var scanning: (files: Int, bytes: Int64)?
    @Published package private(set) var scanned: DiskScanResult?
    /// The folder Folders shows, under the scan's.
    @Published package private(set) var folder: String?
    /// What grew or shrank since the scan compared with; nil without one.
    @Published package private(set) var changes: [DiskChange]?
    @Published package private(set) var baseline: DiskSnapshot?
    /// Folders' treemap asked for (`m`): drawn while the folder is a checkout's.
    @Published package internal(set) var showsTreemap = false
    /// The treemap's size as last drawn: where ← → and a press find a tile.
    package var treemapSize = CGSize(width: 800, height: 260)
    @Published package var showsChanges = false {
        didSet { if showsChanges != oldValue { selection = [] } }
    }
    /// The folder Folders scans: the scope's checkout until the person
    /// picks another (D-3) — never the home unasked; nil: none yet.
    @Published package private(set) var root: String?
    /// The person chose `root` (Choose Folder…, Scan Home…): it stays.
    package private(set) var rootChosen = false
    /// Downloads' row was pressed: listed from now on (D-9).
    @Published package private(set) var downloadsLooked = false

    // Volume
    @Published package private(set) var volume: DiskVolumeFacts?

    // Agents
    /// The agents' transcripts and sessions, and the worktrees they made
    /// (6.5, 4): read only — Reveal, never a cleaning verb.
    @Published package internal(set) var agentRows: [DiskCacheRow] = []
    /// When they were last measured: again when shown after 10 min.
    @Published package internal(set) var agentsMeasuredAt: Date?
    var agentsMeasuring = DiskCancel()

    // What Grew
    /// The checkpoints kept (6.10), oldest first: read once off the main
    /// thread when the section first shows, or when one is taken.
    @Published package internal(set) var checkpoints: [DiskCheckpoint] = []
    @Published package internal(set) var checkpointsRead = false
    var readingCheckpoints = false
    /// The readings kept from an earlier launch (`DiskKept`), by path; read
    /// once, the first time Checkouts or What Grew shows.
    package internal(set) var keptReadings: [String: DiskKeptReading] = [:]
    @Published package internal(set) var keptRead = false
    var readingKept = false
    /// The checkpoint picked (`<` `>`, the header's menu), by its date;
    /// nil: the newest a day old, else the oldest.
    @Published package internal(set) var since: Date?
    @Published package var grewSort = ResourceSort(column: "change", ascending: false)

    @Published package var selection: Set<String> = [] {
        didSet {
            if selection != oldValue {
                keySaid = nil
                readLive()
            }
        }
    }
    @Published package var sort: ResourceSort? = ResourceSort(column: "size", ascending: false)
    /// What a verb or a scan said last, under the list.
    @Published package internal(set) var said: String?
    /// The tree changed in place (a Move to Trash): the rows again.
    @Published package internal(set) var revision = 0
    /// Rows ticked for the review (`x`, 6.6), in the order ticked.
    @Published package internal(set) var ticked: [DiskReviewRow] = []
    /// Each ticked row's scan's shared table, by the scan's root: Frees
    /// over their union. A scan whose Frees isn't known has none.
    var tickTables: [String: DiskSharedTable] = [:]
    /// What runs in a folder and the rest (6.8, 3–5), read for the
    /// selection; a path absent: not read yet.
    @Published package internal(set) var liveFacts: [String: DiskLiveFacts] = [:]
    var liveAsked: Set<String> = []
    /// The classes of the scan shown: how each ruled folder comes back.
    var scannedClasses: DiskClassify.Classes?

    package var actions = DiskPageActions()
    /// It is the page on screen (`WorkspacePage.visibilityChanged`).
    package var visible = false {
        didSet { if visible != oldValue { updateReading() } }
    }
    /// Its window is on screen; an isolated run's always counts as shown.
    package var windowVisible = true {
        didSet { if windowVisible != oldValue { updateReading() } }
    }
    /// It reads: the page on screen in a window that shows.
    package var isShown: Bool { visible && windowVisible }

    private var measuring = DiskCancel()
    private var scanCancel = DiskCancel()
    /// Scans of a folder outside every known checkout, by root: compared
    /// in memory for the session, never written (D-14).
    private var sessionHistory: [String: [DiskSnapshot]] = [:]
    /// What the never-list reads of a row, kept for the scan shown.
    var factsCache: [String: DiskPathFacts] = [:]
    /// The checkouts' chains (`DiskReclaimContext.resolved`), read once for
    /// the list they were read for.
    var resolvedChains: (checkouts: [String], chains: [String: [DiskIdentity]])?
    /// Each walk calls this from where it runs, saying whether that is one
    /// of Disk's GCD queues (`DiskQueues`) — the tests' check that no walk
    /// holds a Swift-concurrency thread.
    package var walkStarted: (@Sendable (Bool) -> Void)?
    /// Folders' bounds (a test's own, smaller).
    package var scanLimits = DiskScanner.Limits()
    /// The census the page reads through: the app's, a test's own.
    package var census: DiskCensus = .shared {
        didSet { followCensus() }
    }
    /// The root the census is walking for Folders.
    private var scanningRoot: String?
    private var censusFollows: Set<AnyCancellable> = []
    /// What runs once the next scan is shown (a Move to Trash read again first).
    private var afterScan: (@MainActor () -> Void)?
    private var wantsDocker = false
    /// Docker's sizes as the engine said them last, by row id.
    private var dockerSizes: [String: Int64]?
    /// Checkouts' want of the census: an owner apart from Folders' scan.
    package let checkoutsOwner = DiskOwner()
    /// The roots wanted for Checkouts now.
    package internal(set) var wantedCheckouts: Set<String> = []
    /// Figures made, by path, with what they were made from.
    var figuresMade: [String: (at: Date, nested: [String])] = [:]
    /// The volume read going.
    private var readingVolume = false

    package nonisolated static let sectionKey = "disk.page.section"
    package nonisolated static let scopeKey = "disk.page.scope"
    package nonisolated static let groupingKey = "disk.page.grouping"
    package nonisolated static let extrasKey = "disk.page.columns"
    /// A measurement older than this is made again when Tools shows.
    package nonisolated static let stale: TimeInterval = 600
    /// Each cache's walk: at most this long.
    package nonisolated static let measureSeconds: TimeInterval = 60
    /// Caches measured at once: disk-bound, more is slower.
    package nonisolated static let measureWidth = 4

    package init() {
        let defaults = AppEnvironment.defaults
        if let raw = defaults.string(forKey: Self.sectionKey), let saved = Section(rawValue: raw) { section = saved }
        if let raw = defaults.string(forKey: Self.scopeKey), let saved = Scope(rawValue: raw), saved != .checkout { scope = saved }
        if let raw = defaults.string(forKey: Self.groupingKey), let saved = DiskCheckoutGrouping(rawValue: raw) { grouping = saved }
        if let saved = defaults.stringArray(forKey: Self.extrasKey) { shownExtras = Set(saved).intersection(Self.extraColumns) }
        showsTreemap = defaults.bool(forKey: Self.treemapKey)
        followCensus()
    }

    /// Folders' progress, and Checkouts' readings, as the census walks.
    private func followCensus() {
        censusFollows = []
        census.$progress.sink { [weak self] progress in
            // @Published emits before it changes: the emitted value.
            guard let self else { return }
            if self.scanning != nil, let root = self.scanningRoot, let seen = progress[root] { self.scanning = (seen.files, seen.bytes) }
            let walking = self.wantedCheckouts.intersection(progress.keys)
            if walking != self.readingCheckouts { self.readingCheckouts = walking }
        }
        .store(in: &censusFollows)
        census.$readings.sink { [weak self] readings in self?.readingsChanged(readings) }.store(in: &censusFollows)
    }

    var home: String { AppEnvironment.diskHome.path }

    /// Shown: the section's reading — Checkouts wanted of the census,
    /// Tools measured (again when stale, or when a hide stopped a
    /// measurement) with Docker's sizes wanted, Folders' folder the scope's
    /// checkout unless the person chose one — nothing scanned unasked —,
    /// the volume read. Hidden: every walk and scan stopped, every want
    /// given back, Docker let go.
    private func updateReading() {
        let shown = isShown
        let docker = shown && (section == .tools || section == .grew) && actions.dockerEnabled()
        if docker != wantsDocker {
            wantsDocker = docker
            actions.wantDocker(docker)
        }
        // Checkouts and What Grew stop following the census: what they
        // read whole is kept as a checkpoint first (6.10).
        if !shown || (section != .checkouts && section != .grew) {
            takeCheckpoint()
            keepReadings()
        }
        guard shown else {
            measuring.cancel()
            agentsMeasuring.cancel()
            if scanning != nil { stopScan() }
            unwantCheckouts()
            return
        }
        switch section {
        case .checkouts:
            refreshKnown()
        case .tools:
            unwantCheckouts()
            if measuredAt.map({ Date().timeIntervalSince($0) > Self.stale }) ?? true || caches.contains(where: { $0.state == .measuring }) {
                measure()
            }
        case .folders:
            unwantCheckouts()
            followSelectedCheckout()
        case .volume:
            unwantCheckouts()
            readVolume()
        case .agents:
            unwantCheckouts()
            if agentsMeasuredAt.map({ Date().timeIntervalSince($0) > Self.stale }) ?? true || agentRows.contains(where: { $0.state == .measuring }) {
                measureAgents()
            }
        case .grew:
            readGrew()
        }
    }

    // MARK: The scope

    /// `[`: one rung narrower — the Mac, the selected tab's checkout (held),
    /// the tab (followed). Nil: why not.
    @discardableResult
    package func narrower() -> String? {
        switch scope {
        case .mac:
            guard let checkout = actions.selectedCheckout() else { return Self.noCheckoutHere }
            scopedCheckout = DiskCensus.standard(checkout)
            scope = .checkout
        case .checkout:
            tabCheckout = actions.selectedCheckout().map(DiskCensus.standard)
            scope = .tab
        case .tab:
            return "Already at the tab: ] goes back to the whole Mac"
        }
        return nil
    }

    /// `]`: back towards the whole Mac.
    @discardableResult
    package func wider() -> String? {
        switch scope {
        case .mac: return "Already the whole Mac"
        case .checkout: scope = .mac
        case .tab: scope = scopedCheckout == nil ? .mac : .checkout
        }
        return nil
    }

    /// The ladder's picker: a rung by name.
    package func setScope(_ scope: Scope) {
        switch scope {
        case .mac: self.scope = .mac
        case .checkout:
            guard let checkout = scopedCheckout ?? actions.selectedCheckout() else { return say(Self.noCheckoutHere) }
            scopedCheckout = DiskCensus.standard(checkout)
            self.scope = .checkout
        case .tab:
            tabCheckout = actions.selectedCheckout().map(DiskCensus.standard)
            self.scope = .tab
        }
    }

    /// A link's: the page at `checkout`, at the Checkout rung, or at the
    /// tab's, following it.
    package func scope(to checkout: String?, followingTab: Bool) {
        if followingTab {
            tabCheckout = checkout.map(DiskCensus.standard)
            scope = .tab
        } else if let checkout {
            scopedCheckout = DiskCensus.standard(checkout)
            scope = .checkout
        } else {
            scope = .mac
        }
        wantCheckouts()
    }

    /// The selected tab changed (any window's selection in this window):
    /// the Tab rung follows it, and Folders with it.
    package func selectedCheckoutChanged(_ checkout: String?) {
        let checkout = checkout.map(DiskCensus.standard)
        guard scope == .tab, checkout != tabCheckout else { return }
        tabCheckout = checkout
        selection = []
        if !rootChosen { followSelectedCheckout() }
        wantCheckouts()
    }

    /// The checkout the scope narrows to; nil at the Mac's.
    package var scopeCheckout: String? {
        switch scope {
        case .mac: nil
        case .checkout: scopedCheckout
        case .tab: tabCheckout
        }
    }

    /// The ladder's words: "Mac", "Checkout: feature-x", "Tab: feature-x".
    package var scopeTitle: String {
        guard scope != .mac else { return "Mac" }
        guard let path = scopeCheckout else { return scope == .tab ? "Tab: not in a checkout" : scope.title }
        return scope.title + ": " + (known.first { $0.path == path }?.name ?? (path as NSString).lastPathComponent)
    }

    package nonisolated static let noCheckoutHere = "This tab isn't in a checkout: the scope stays the Mac"

    // MARK: Tools

    /// Every cache listed, then each measured as its walk ends — four at
    /// a time, on Disk's GCD queues —, and every feature's rows
    /// (`DiskSource`) read beside them. `measuredAt` is set when the last
    /// one is in: a hide before then leaves it unset, so the next show
    /// measures.
    package func measure() {
        measuring.cancel()
        let cancel = DiskCancel()
        measuring = cancel
        let home = AppEnvironment.diskHome
        let docker = actions.dockerEnabled()
        let downloads = downloadsLooked
        let checkouts = actions.checkouts()
        let observe = walkStarted
        let sources = DiskSource.all
        let model = self
        DiskQueues.walk.async { @Sendable in
            observe?(DiskQueues.onDiskQueue)
            let entries = DiskWalkThread.withoutMaterialising {
                DiskCaches.catalog(home: home, docker: docker, downloads: downloads, pinned: MisePins.read(checkouts: checkouts))
            }
            // The main queue, not a Task: its order is the order sent, so the
            // list comes before the rows and the rows before the end.
            DispatchQueue.main.async { @Sendable in MainActor.assumeIsolated { model.listed(entries, cancel: cancel) } }
            let width = DispatchSemaphore(value: Self.measureWidth)
            let group = DispatchGroup()
            for entry in entries where entry.clean != .docker {
                if cancel.isCancelled { break }
                width.wait()
                group.enter()
                DiskQueues.measure.async { @Sendable in
                    defer {
                        width.signal()
                        group.leave()
                    }
                    guard !cancel.isCancelled else { return }
                    let row = Self.measured(entry, cancel: cancel)
                    DispatchQueue.main.async { @Sendable in MainActor.assumeIsolated { model.took(row, cancel: cancel) } }
                }
            }
            for source in sources {
                if cancel.isCancelled { break }
                width.wait()
                group.enter()
                DiskQueues.measure.async { @Sendable in
                    defer {
                        width.signal()
                        group.leave()
                    }
                    guard !cancel.isCancelled else { return }
                    observe?(DiskQueues.onDiskQueue)
                    let rows = DiskWalkThread.withoutMaterialising { source.checkedRows() }.map(Self.row)
                    DispatchQueue.main.async { @Sendable in MainActor.assumeIsolated { model.sourced(source.id, rows, cancel: cancel) } }
                }
            }
            group.wait()
            DispatchQueue.main.async { @Sendable in MainActor.assumeIsolated { model.finishedMeasuring(cancel: cancel) } }
        }
    }

    /// A feature's row as Tools lists it: Reveal, or its command typed.
    package nonisolated static func row(_ source: DiskSourceRow) -> DiskCacheRow {
        let clean: DiskCacheClean =
            if source.trash, let path = source.path { .trash([path]) } else { source.command.map { .command($0) } ?? .none(source.why.isEmpty ? "Reveal it in Finder" : source.why) }
        var note = source.note
        if let used = source.lastUsed { note += (note.isEmpty ? "" : " · ") + "last used " + DiskPageModel.day(used) }
        let entry = DiskCacheEntry(id: "source:" + source.id, name: source.name, paths: source.path.map { [$0] } ?? [], clean: clean, note: note, strong: source.strong)
        return DiskCacheRow(entry: entry, bytes: source.bytes, partial: source.partial, state: source.bytes == nil ? .unreadable("not known") : .measured)
    }

    private func sourced(_ id: String, _ rows: [DiskCacheRow], cancel: DiskCancel) {
        guard !cancel.isCancelled else { return }
        let prefix = "source:\(id):"
        caches = caches.filter { !$0.id.hasPrefix(prefix) } + rows
    }

    private func finishedMeasuring(cancel: DiskCancel) {
        guard !cancel.isCancelled else { return }
        measuredAt = Date()
    }

    /// One cache's row, measured: unreadable when its folder can't be
    /// listed; Downloads' unread row not measured at all. Blocking.
    package nonisolated static func measured(_ entry: DiskCacheEntry, cancel: DiskCancel? = nil, fresh: Bool = false) -> DiskCacheRow {
        if case .look = entry.clean { return DiskCacheRow(entry: entry, state: .measured) }
        let fileManager = FileManager.default
        for path in entry.paths {
            var isFolder: ObjCBool = false
            if fileManager.fileExists(atPath: path, isDirectory: &isFolder), isFolder.boolValue, (try? fileManager.contentsOfDirectory(atPath: path)) == nil {
                return DiskCacheRow(entry: entry, state: .unreadable("not readable: macOS's privacy protection"))
            }
        }
        guard !entry.paths.isEmpty else { return DiskCacheRow(entry: entry, bytes: 0, state: .measured) }
        // The census's: every window's Tools share one measurement.
        let size = DiskCensus.sized(entry.paths, key: entry.id, seconds: measureSeconds, fresh: fresh, isCancelled: { cancel?.isCancelled ?? false })
        return DiskCacheRow(entry: entry, bytes: size?.bytes ?? 0, partial: size?.partial ?? false, state: .measured, unreadable: size?.unreadable ?? 0, frees: size?.frees)
    }

    private func listed(_ entries: [DiskCacheEntry], cancel: DiskCancel) {
        guard !cancel.isCancelled else { return }
        let sourced = caches.filter { $0.id.hasPrefix("source:") }
        caches =
            entries.map { entry in
                if entry.clean == .docker { return dockerRow(entry) }
                // What was measured stays until its new size comes.
                if let old = caches.first(where: { $0.id == entry.id }), old.state == .measured {
                    return DiskCacheRow(entry: entry, bytes: old.bytes, partial: old.partial, state: .measuring)
                }
                return DiskCacheRow(entry: entry)
            } + sourced
    }

    private func took(_ row: DiskCacheRow, cancel: DiskCancel) {
        guard !cancel.isCancelled, let at = caches.firstIndex(where: { $0.id == row.id }) else { return }
        var row = row
        row.dryRunTyped = caches[at].dryRunTyped && caches[at].entry.dryRun == row.entry.dryRun
        caches[at] = row
    }

    private func dockerRow(_ entry: DiskCacheEntry) -> DiskCacheRow {
        guard let dockerSizes else { return DiskCacheRow(entry: entry, state: .unreadable("the engine hasn't answered")) }
        return DiskCacheRow(entry: entry, bytes: dockerSizes[entry.id] ?? 0, state: .measured)
    }

    /// The engine's sizes, as Docker's model has them: nil while it
    /// doesn't answer.
    package func setDocker(_ sizes: [String: Int64]?) {
        dockerSizes = sizes
        caches = caches.map { $0.entry.clean == .docker ? dockerRow($0.entry) : $0 }
    }

    /// The rows as a test lays them out.
    package func setCachesForTesting(_ rows: [DiskCacheRow]) { caches = rows }

    /// What the caches' Clean would free, all of them, at most.
    package var reclaimable: Int64 { caches.compactMap(\.reclaimable).reduce(0, +) }

    /// The header's words: "up to" where a command keeps part (design 6.1, 4).
    package var reclaimableText: String? {
        guard reclaimable > 0 else { return nil }
        let partly = caches.contains { $0.reclaimable != nil && !$0.entry.removesWhole }
        return (partly ? "up to " : "") + DiskBytes.text(reclaimable) + " could go"
    }

    /// The largest the low-disk banner names, largest first.
    package var suggestions: [DiskCacheRow] {
        caches.filter { $0.reclaimable != nil }.sorted { ($0.bytes ?? 0) > ($1.bytes ?? 0) }.prefix(3).map { $0 }
    }

    /// A cache's Clean, asked first: its command typed into a new tab and
    /// left for Return — its dry run first, where the tool has one —, its
    /// folders to the Trash, Docker's on its page.
    /// The `DiskSource` a Tools row came from, its `busy`: "source:<id>:…".
    static func sourceBusy(_ rowID: String) -> (@MainActor @Sendable () -> String?)? {
        guard rowID.hasPrefix("source:") else { return nil }
        let rest = rowID.dropFirst("source:".count)
        guard let id = rest.split(separator: ":").first else { return nil }
        return DiskSource.all.first { $0.id == String(id) }?.busy
    }

    package func clean(_ id: String) {
        guard let row = caches.first(where: { $0.id == id }) else { return }
        switch row.entry.clean {
        case .command(let command):
            let dryRun = row.entry.dryRun.flatMap { row.dryRunTyped ? nil : $0 }
            actions.type(
                row.entry, dryRun ?? command, dryRun != nil, row.reclaimableText,
                { [weak self] in
                    guard let self, let at = self.caches.firstIndex(where: { $0.id == id }) else { return }
                    if dryRun != nil {
                        self.caches[at].dryRunTyped = true
                        self.said = "\(row.entry.name): its dry run is typed in a new tab — press Return there; Clean again types the command itself."
                    } else {
                        self.caches[at].state = .ranInTab
                        self.caches[at].dryRunTyped = false
                        self.said = "\(row.entry.name): typed in a new tab, not run — press Return there, then Measure Again."
                    }
                })
        case .trash(let paths):
            let context = DiskReclaimContext(home: home, checkouts: actions.checkouts(), source: .catalog)
            // A feature's own cache: what its source says may stop it now.
            let busy = Self.sourceBusy(id)
            if let why = busy?() {
                said = "\(row.entry.name): \(why)"
                return
            }
            actions.trash(
                DiskTrashRequest(
                    title: "Move “\(row.entry.name)” to the Trash?", items: paths.map { DiskReclaimItem(path: $0) }, total: row.partial || row.unreadable > 0 ? nil : row.bytes,
                    what: row.entry.note, context: context, stillRefused: busy),
                { [weak self] moved in
                    guard let self else { return }
                    self.said = "\(row.entry.name): \(moved.count) item\(moved.count == 1 ? "" : "s") moved to the Trash — the space comes back once it is emptied."
                    self.remeasure(id)
                })
        case .docker:
            actions.dockerCleanUp()
        case .look:
            lookInDownloads()
        case .none:
            break
        }
    }

    /// Downloads listed, now that the person asked (D-9): macOS may ask
    /// first — the row said so.
    package func lookInDownloads() {
        downloadsLooked = true
        remeasure(DiskCaches.downloadsID)
    }

    /// Clean Selected's commands typed: each row as its own Clean leaves
    /// it — its dry run typed, or run in the tab.
    func markTyped(_ plan: DiskCleanPlan) {
        for step in plan.typed {
            guard let at = caches.firstIndex(where: { $0.id == step.id }) else { continue }
            if step.dryRun {
                caches[at].dryRunTyped = true
            } else {
                caches[at].state = .ranInTab
                caches[at].dryRunTyped = false
            }
        }
    }

    /// One cache measured again; a feature's rows read again.
    package func remeasure(_ id: String) {
        guard let at = caches.firstIndex(where: { $0.id == id }) else { return }
        if id.hasPrefix("source:") { return measure() }
        let home = AppEnvironment.diskHome
        let docker = actions.dockerEnabled()
        let old = caches[at].entry
        caches[at].state = .measuring
        let cancel = measuring
        let downloads = downloadsLooked
        let checkouts = actions.checkouts()
        let observe = walkStarted
        let model = self
        DiskQueues.measure.async { @Sendable in
            observe?(DiskQueues.onDiskQueue)
            // Listed again: a cleaned folder's paths are others now.
            let entry =
                DiskWalkThread.withoutMaterialising {
                    DiskCaches.catalog(home: home, docker: docker, downloads: downloads, pinned: MisePins.read(checkouts: checkouts)).first { $0.id == id }
                } ?? old
            let row = Self.measured(entry, cancel: cancel, fresh: true)
            DispatchQueue.main.async { @Sendable in MainActor.assumeIsolated { model.took(row, cancel: cancel) } }
        }
    }

    // MARK: Folders

    /// Folders' folder: the scope's checkout — at the Mac's, the selected
    /// tab's —, until one is chosen.
    package func followSelectedCheckout() {
        guard !rootChosen, scanning == nil else { return }
        let checkout = (scopeCheckout ?? actions.selectedCheckout()).map { ($0 as NSString).standardizingPath }
        guard checkout != root else { return }
        root = checkout
        scanned = nil
        folder = nil
        changes = nil
        baseline = nil
        factsCache = [:]
        resolvedChains = nil
    }

    /// Folders' folder scanned, bounded — by the census (`DiskCensus`),
    /// on Disk's GCD queue, its tree shared with Tab Info and other windows;
    /// compared with an earlier whole scan of it, and kept for the next one
    /// — on disk only for a folder inside a known checkout, else in memory
    /// for the session (D-14). A partial scan is neither compared nor kept:
    /// it would read as shrinking. `fresh`: walked again whatever the
    /// census keeps (the person's Scan); else a reading under a minute old
    /// is shown as it is (Show in Disk from Tab Info).
    package func scan(fresh: Bool = true) {
        guard let root else { return }
        scanCancel.cancel()
        let cancel = DiskCancel()
        scanCancel = cancel
        scanning = (0, 0)
        said = nil
        factsCache = [:]
        resolvedChains = nil
        if let walkStarted { census.walkStarted = walkStarted }
        let kind = scanKind(root)
        // Another folder: the one before is no longer Folders' to want.
        if let before = scanningRoot, before != root { census.unwant(self, root: before) }
        scanningRoot = root
        census.want(root, as: kind, owner: self)
        census.await(root, as: kind, within: nil, fresh: fresh) { [weak self] reading in
            guard let self, !cancel.isCancelled else { return }
            guard let reading else {
                if self.scanCancel === cancel { self.scanning = nil }
                return
            }
            self.compare(reading, cancel: cancel)
        }
    }

    /// How the census reads `root`: as the checkout it is in, classed, or
    /// as a chosen folder.
    private func scanKind(_ root: String) -> DiskCensus.Kind {
        let checkout = actions.checkouts().map(DiskReclaimCheck.standard).filter { DiskReclaimCheck.isInside(root, $0) }.max { $0.count < $1.count }
        guard let checkout else { return .folder(limits: scanLimits) }
        return .checkout(top: checkout, limits: scanLimits == DiskScanner.Limits() ? .checkout : scanLimits)
    }

    /// A reading compared with the history, off the main thread.
    private func compare(_ reading: DiskCensus.Reading, cancel: DiskCancel) {
        let root = reading.root
        let result = reading.result
        let directory = AppEnvironment.diskScansDirectory
        // On disk only inside a known checkout (D-14), and only while
        // `disk.history` keeps what grew.
        let onDisk = Settings.shared.diskHistory && actions.checkouts().contains { DiskReclaimCheck.isInside(root, DiskReclaimCheck.standard($0)) }
        let kept = sessionHistory[root] ?? []
        let classes = reading.classes
        let model = self
        DiskQueues.walk.async { @Sendable in
            var history = onDisk ? DiskHistory.load(for: root, in: directory) : kept
            var baseline: DiskSnapshot?
            var changes: [DiskChange]?
            if !result.partial {
                baseline = DiskHistory.baseline(in: history, now: result.date)
                changes = baseline.map { DiskHistory.changes(root: result.root, since: $0) }
                // One reading compared once: a shared tree shown again is not a new scan.
                if history.last?.date != result.date { history.append(DiskSnapshot(root: result.root, date: result.date)) }
                if onDisk { DiskHistory.save(history, for: root, in: directory) }
            }
            let snapshots = Array(history.suffix(DiskHistory.keep))
            DispatchQueue.main.async { @Sendable in
                MainActor.assumeIsolated {
                    if !onDisk { model.sessionHistory[root] = snapshots }
                    model.scannedClasses = classes
                    model.scanned(result, baseline: baseline, changes: changes, cancel: cancel)
                }
            }
        }
    }

    private func scanned(_ result: DiskScanResult, baseline: DiskSnapshot?, changes: [DiskChange]?, cancel: DiskCancel) {
        guard !cancel.isCancelled else { return }
        scanning = nil
        scanned = result
        folder = result.root.path
        self.baseline = baseline
        self.changes = changes
        selection = []
        var words = "Scanned \(DiskBytes.text(result.root.size)) in \(result.root.fileCount.formatted(.number.locale(Locale(identifier: "en_US")))) files"
        if result.partial { words += " — stopped at its bound: at least this much, and not compared" }
        if result.unreadable > 0 { words += " · \(result.unreadable) folder\(result.unreadable == 1 ? "" : "s") not readable" }
        said = words + "."
        if let then = afterScan {
            afterScan = nil
            then()
        }
    }

    package func stopScan() {
        scanCancel.cancel()
        scanning = nil
        census.unwant(self)
    }

    /// Another folder for Folders, picked by the person, then scanned.
    package func chooseFolder() {
        actions.chooseFolder({ [weak self] path in self?.scanFolder(path) })
    }

    /// The home scanned, as the person asked (D-3): the folders macOS
    /// protects passed over and named — choosing one scans it.
    package func scanHome() { scanFolder(home) }

    /// What Scan Home… says beside it: what macOS will and won't be asked.
    package nonisolated static let scanHomeHelp =
        "Ranks your home folder by size. Desktop, Documents, Downloads, iCloud Drive and the apps' own data are passed over and named — macOS asks before Overterm reads one of them, so choose one with Choose Folder… to scan it."

    /// `path` scanned, the person's choice: it stays Folders' folder.
    package func scanFolder(_ path: String) {
        rootChosen = true
        root = (path as NSString).standardizingPath
        scanned = nil
        folder = nil
        changes = nil
        baseline = nil
        scan()
    }

    /// Folders at `path` (Tab Info's Show in Disk, a checkout's ↩): the
    /// census's reading of it shown if it is under a minute old, else
    /// read; it stays Folders' folder.
    package func show(_ path: String) {
        section = .folders
        let path = (path as NSString).standardizingPath
        rootChosen = true
        if root != path || scanned == nil {
            root = path
            scanned = nil
            folder = nil
            changes = nil
            baseline = nil
            scan(fresh: false)
        }
    }

    /// The folder shown, as the scan has it.
    package var shownFolder: DiskFolder? {
        guard let scanned, let folder else { return nil }
        return scanned.root.folder(at: folder) ?? scanned.root
    }

    /// Into a folder of the list.
    package func open(_ path: String) {
        guard let scanned, scanned.root.folder(at: path) != nil else { return }
        folder = path
        showsChanges = false
        selection = []
    }

    /// Up a folder, never above the scan's.
    @discardableResult
    package func up() -> Bool {
        guard let scanned, let shown = shownFolder, shown !== scanned.root, let parent = shown.parent else { return false }
        let from = shown.path
        folder = parent.path
        selection = ["item:" + from]
        return true
    }

    /// The folders from the scan's down to the one shown: the crumbs.
    package var crumbs: [(name: String, path: String)] {
        var out: [(name: String, path: String)] = []
        var at = shownFolder
        var steps = 0
        while let folder = at, steps < 256 {
            out.insert((folder.parent == nil ? DiskBytes.tilde(folder.path, home: home) : folder.name, folder.path), at: 0)
            at = folder.parent
            steps += 1
        }
        return out
    }

    /// A path relative to the scan's folder, as a snapshot keys it.
    private func relative(_ path: String) -> String? {
        guard let root = scanned?.root.path else { return nil }
        if path == root { return "" }
        return path.hasPrefix(root + "/") ? String(path.dropFirst(root.count + 1)) : nil
    }

    /// A folder's change since the baseline: nil — said "—" — for a path
    /// deeper than a snapshot keeps or absent from it, which isn't growth.
    package nonisolated static func change(of size: Int64, at relative: String?, since baseline: DiskSnapshot?) -> Int64? {
        guard let baseline, let relative, relative.split(separator: "/").count <= DiskSnapshot.depth, let before = baseline.sizes[relative] else { return nil }
        return size - before
    }

    // MARK: Volume

    /// The volume's figures, read once off the main thread each time
    /// Volume shows: the capacity keys, and the local snapshots where
    /// tmutil answers without asking (D-19) — never in a test run.
    package func readVolume() {
        guard !readingVolume else { return }
        readingVolume = true
        let home = AppEnvironment.diskHome
        let isolated = AppEnvironment.isIsolated || AppEnvironment.isUnitTest
        let override = DiskSpaceGuard.shared.override
        let model = self
        DiskQueues.measure.async { @Sendable in
            let facts = isolated ? DiskVolumeFacts.standIn(override) : DiskVolumeFacts.read(at: home)
            DispatchQueue.main.async { @Sendable in
                MainActor.assumeIsolated {
                    model.readingVolume = false
                    model.volume = facts
                }
            }
        }
    }

    /// What Overterm lists of the volume — the checkouts and the tools,
    /// as measured —, the rest Elsewhere (6.5).
    package var listedBytes: Int64 {
        let checkouts = known.compactMap { figures[$0.path]?.size }.reduce(0, +)
        let tools = caches.filter { $0.entry.clean != .docker && $0.entry.id != "lib-caches" }.compactMap(\.bytes).reduce(0, +)
        return checkouts + tools
    }

    package func openStorageSettings() {
        actions.openExternal(URL(string: "x-apple.systempreferences:com.apple.settings.Storage")!)
    }

    package func openDiskUtility() {
        actions.openExternal(URL(fileURLWithPath: "/System/Applications/Utilities/Disk Utility.app"))
    }

    // MARK: Rows

    /// The section's filter field.
    package func filter(_ section: Section) -> String { filters[section] ?? "" }

    package func setFilter(_ text: String, for section: Section? = nil) {
        let section = section ?? self.section
        guard filter(section) != text else { return }
        filters[section] = text
    }

    /// The rows shown: the section's, filtered and sorted.
    package func rows(filter: String) -> [DiskListRow] {
        let parsed = DiskFilter(filter)
        func matches(_ subject: DiskFilter.Subject) -> Bool { parsed.matches(subject) }
        switch section {
        case .checkouts:
            return checkoutRows(filter: parsed).map(DiskListRow.checkout)
        case .tools:
            let shown = caches.filter { cache in
                var flags: Set<String> = []
                if cache.reclaimable != nil { flags.insert("regenerable") }
                if cache.partial { flags.insert("partial") }
                return matches(DiskFilter.Subject(name: cache.entry.name, path: cache.entry.clean.said(home: home), flags: flags, size: cache.bytes))
            }
            return Self.sorted(shown, by: sort, name: { $0.entry.name }, size: { $0.bytes ?? -1 }).map(DiskListRow.cache)
        case .folders where showsChanges:
            let shown = (changes ?? []).filter { matches(DiskFilter.Subject(name: $0.path, size: $0.size)) }
            return Self.sorted(shown, by: sort, name: { $0.path }, size: { $0.size }, change: { $0.delta }).map(DiskListRow.change)
        case .folders:
            let shown = items().filter { item in
                if item.kind == .smaller || item.kind == .notRead { return true }
                var flags: Set<String> = []
                if item.unread || item.notReadable > 0 { flags.insert("partial") }
                if let frees = item.frees, item.size - frees > max(item.size / 20, 0) { flags.insert("shared") }
                if let diskClass = item.diskClass, [.build, .dependencies, .cache].contains(diskClass) { flags.insert("regenerable") }
                return matches(
                    DiskFilter.Subject(name: item.name, path: item.path, flags: flags, classes: item.diskClass.map { [$0.rawValue] } ?? [], size: item.size))
            }
            let last = shown.filter { $0.kind == .smaller || $0.kind == .notRead }
            return (Self.sorted(shown.filter { $0.kind != .smaller && $0.kind != .notRead }, by: sort, name: { $0.name }, size: { $0.size }, change: { $0.delta ?? 0 }) + last)
                .map(DiskListRow.item)
        case .volume:
            return []
        case .agents:
            let shown = agentRows.filter { row in
                matches(DiskFilter.Subject(name: row.entry.name, path: row.entry.note, flags: row.partial ? ["partial"] : [], size: row.bytes))
            }
            return Self.sorted(shown, by: sort, name: { $0.entry.name }, size: { $0.bytes ?? -1 }).map(DiskListRow.cache)
        case .grew:
            let shown = growthRows().filter { matches(DiskFilter.Subject(name: $0.name, size: $0.now)) }
            return Self.sorted(shown, by: grewSort, name: { $0.name }, size: { $0.now }, change: { $0.delta ?? .min }).map(DiskListRow.grew)
        }
    }

    /// The scan says what its rows free: whole, and no shared table overflowed.
    private var freesKnown: Bool { scanned?.freesKnown ?? false }

    /// A folder inside a classed folder: its class's, said down the tree.
    private func classOf(_ folder: DiskFolder) -> DiskClass? {
        var at = folder.parent
        var steps = 0
        while let parent = at, steps < 64 {
            if let diskClass = parent.diskClass, diskClass != .state { return diskClass }
            at = parent.parent
            steps += 1
        }
        return nil
    }

    /// A folder of a classed checkout scan no rule named, nor one above it
    /// (6.4): Source where HEAD has it, else Not recognised; nil when git
    /// wasn't read — not classed at all.
    private func unruledClass(_ folder: DiskFolder) -> DiskClass? {
        guard let classes = scannedClasses, classes.gitRead else { return nil }
        return classes.tracked.contains(folder.path) ? .source : .notRecognised
    }

    /// The folder shown's items: its folders, its files, the rest as one.
    package func items() -> [DiskItemRow] {
        guard let shown = shownFolder else { return [] }
        let total = max(shown.size, 1)
        var rows: [DiskItemRow] = []
        for child in shown.children {
            let delta = child.otherVolume ? nil : Self.change(of: child.size, at: relative(child.path), since: baseline)
            rows.append(
                DiskItemRow(
                    id: "item:" + child.path, name: child.name, path: child.path, kind: .folder, size: child.size, share: Double(child.size) / Double(total), delta: delta,
                    unreadable: child.unreadable, unread: child.unread, notReadable: child.unreadableBelow, otherVolume: child.otherVolume, identity: child.identity,
                    diskClass: child.diskClass ?? classOf(child) ?? unruledClass(child), frees: freesKnown ? child.frees : nil, ruled: child.diskClass != nil,
                    comesBack: scannedClasses?.comesBack[child.path], files: child.fileCount, ticked: isTicked(child.path)))
        }
        for file in shown.files {
            let path = (shown.path as NSString).appendingPathComponent(file.name)
            rows.append(
                DiskItemRow(
                    id: "item:" + path, name: file.name, path: path, kind: .file, size: file.size, share: Double(file.size) / Double(total), delta: nil,
                    identity: file.identity))
        }
        if let scanned, shown === scanned.root, !scanned.passedOver.isEmpty {
            let names = DiskScanner.spoken(scanned.passedOver, home: home)
            rows.append(
                DiskItemRow(
                    id: "notRead:" + shown.path, name: "Not read: \(names.joined(separator: ", ")) — choose one to scan it", path: shown.path, kind: .notRead, size: 0,
                    share: 0, delta: nil))
        }
        if shown.otherCount > 0 {
            rows.append(
                DiskItemRow(
                    id: "smaller:" + shown.path, name: "\(shown.otherCount.formatted(.number.locale(Locale(identifier: "en_US")))) smaller items", path: shown.path, kind: .smaller,
                    size: shown.otherBytes, share: Double(shown.otherBytes) / Double(total), delta: nil))
        }
        return rows
    }

    /// `items` in `sort`'s order: by name, else by size or change, largest first by default. Pure.
    package nonisolated static func sorted<Item>(
        _ items: [Item], by sort: ResourceSort?, name: (Item) -> String, size: (Item) -> Int64, change: ((Item) -> Int64)? = nil
    ) -> [Item] {
        let sort = sort ?? ResourceSort(column: "size", ascending: false)
        switch sort.column {
        case "name", "path", "class": return sort.sorted(items) { name($0).lowercased() }
        case "change" where change != nil: return sort.sorted(items) { change?($0) }
        default: return sort.sorted(items) { size($0) }
        }
    }

    /// Checkouts' columns hidden by default (6.5), offered in the header's menu.
    package nonisolated static let extraColumns: Set<String> = ["files", "shared", "cache", "other", "path"]

    /// Every column Checkouts offers, in order.
    package nonisolated static let checkoutColumns: [ResourceColumn] = [
        ResourceColumn(id: "name", title: "Name", width: 240, minWidth: 120),
        ResourceColumn(id: "size", title: "Size", width: 90, minWidth: 60, numeric: true),
        ResourceColumn(id: "frees", title: "Frees", width: 90, minWidth: 60, help: "What removing it gives back once the Trash is emptied: clones and hard links outside keep part", numeric: true),
        ResourceColumn(id: "build", title: "Build", width: 80, minWidth: 50, help: "Build output, by rule: what a build makes again", numeric: true),
        ResourceColumn(id: "deps", title: "Deps", width: 80, minWidth: 50, help: "Dependencies, by rule: what an install downloads again", numeric: true),
        ResourceColumn(id: "used", title: "Used", width: 140, minWidth: 60, help: "The newest change under it", numeric: true),
        ResourceColumn(id: "where", title: "Where", width: 220, minWidth: 80, help: "Its tab, merged, no tab, the agent that made it — ● something runs in it"),
        ResourceColumn(id: "files", title: "Files", width: 80, minWidth: 50, numeric: true),
        ResourceColumn(id: "shared", title: "Shared", width: 80, minWidth: 50, help: "Of its size, what clones and hard links outside it keep", numeric: true),
        ResourceColumn(id: "cache", title: "Cache", width: 80, minWidth: 50, numeric: true),
        ResourceColumn(id: "other", title: "Other", width: 80, minWidth: 50, help: "What no rule recognises and git doesn't track", numeric: true),
        ResourceColumn(id: "path", title: "Path", width: 280, minWidth: 80),
    ]

    /// The columns of the section shown.
    package var columns: [ResourceColumn] {
        switch section {
        case .checkouts:
            return Self.checkoutColumns.filter { !Self.extraColumns.contains($0.id) || shownExtras.contains($0.id) }
        case .tools:
            return [
                ResourceColumn(id: "name", title: "Tool", width: 220, minWidth: 120),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70, numeric: true),
                ResourceColumn(id: "clean", title: "What Clean Does", width: 320, minWidth: 120, sortable: false, help: "Exactly what runs, or what goes to the Trash — asked first"),
                ResourceColumn(id: "note", title: "Note", width: 280, minWidth: 80, sortable: false),
            ]
        case .folders where showsChanges:
            return [
                ResourceColumn(id: "path", title: "Folder", width: 420, minWidth: 160),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70, numeric: true),
                ResourceColumn(id: "change", title: "Change", width: 120, minWidth: 70, numeric: true),
            ]
        case .folders:
            return [
                ResourceColumn(id: "name", title: "Name", width: 320, minWidth: 140),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70, numeric: true),
                ResourceColumn(
                    id: "frees", title: "Frees", width: 110, minWidth: 60, help: "What moving it to the Trash would give back once emptied, where links or clones outside keep part", numeric: true),
                ResourceColumn(id: "class", title: "Class", width: 120, minWidth: 60, help: "What it is, by rule, inside a checkout: Build output, Dependencies, Cache, Source"),
                ResourceColumn(id: "share", title: "Of Folder", width: 120, minWidth: 60, sortable: false),
                ResourceColumn(id: "change", title: "Change", width: 110, minWidth: 70, help: "Since the scan compared with", numeric: true),
            ]
        case .volume:
            return []
        case .agents:
            return [
                ResourceColumn(id: "name", title: "Agent's", width: 260, minWidth: 120),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70, numeric: true),
                ResourceColumn(id: "clean", title: "Kept By", width: 340, minWidth: 120, sortable: false, help: "Who keeps it and for how long — Overterm offers no cleaning verb here"),
                ResourceColumn(id: "note", title: "Note", width: 280, minWidth: 80, sortable: false),
            ]
        case .grew:
            return [
                ResourceColumn(id: "name", title: "What", width: 360, minWidth: 140, help: "A checkout's class, a tool, an agent's files, or Elsewhere — no folder below a class"),
                ResourceColumn(id: "before", title: "Then", width: 110, minWidth: 70, sortable: false, help: "At the checkpoint", numeric: true),
                ResourceColumn(id: "size", title: "Now", width: 110, minWidth: 70, numeric: true),
                ResourceColumn(id: "change", title: "Change", width: 120, minWidth: 70, help: "Two readings of the same thing — never a cause", numeric: true),
            ]
        }
    }

    /// The header's column menu: a hidden column of Checkouts shown or not.
    package func toggleColumn(_ id: String) {
        guard Self.extraColumns.contains(id) else { return }
        if shownExtras.contains(id) { shownExtras.remove(id) } else { shownExtras.insert(id) }
    }

    /// The empty list's one sentence.
    package var emptySentence: String {
        switch section {
        case .checkouts:
            if !knownRead { return "Reading…" }
            if known.isEmpty { return "No checkouts are open — Disk lists the checkouts of your tabs and their worktrees." }
            if scope != .mac, scopeCheckout == nil { return Self.noCheckoutHere + ": ] goes back to the whole Mac." }
            return "Nothing matches."
        case .tools: return caches.isEmpty ? "No cache Overterm knows is on this Mac." : "Nothing matches."
        case .folders where showsChanges:
            guard changes != nil else { return "No earlier scan of this folder to compare with: the next scan will say what grew." }
            return "Nothing grew or shrank by 100 MB or more since \(baseline.map { Self.day($0.date) } ?? "the last scan")."
        case .folders:
            if scanning != nil { return "Scanning…" }
            guard let root else { return "This tab isn't in a checkout: choose a folder to rank what takes space in it, or scan your home folder." }
            return scanned == nil ? "Scan \(DiskBytes.tilde(root, home: home)) to rank what takes space." : "Nothing here."
        case .volume: return ""
        case .agents: return agentsMeasuredAt == nil && agentRows.isEmpty ? "Reading…" : agentRows.isEmpty ? Self.noAgentFiles : "Nothing matches."
        case .grew:
            if !checkpointsRead { return "Reading…" }
            guard let baseline = grewBaseline else { return Self.noCheckpoint }
            return filter(.grew).isEmpty ? DiskGrowth.summary([], since: baseline.date, now: Date()) + "." : "Nothing matches."
        }
    }

    package nonisolated static func day(_ date: Date) -> String {
        date.formatted(.dateTime.locale(Locale(identifier: "en_US")).month(.abbreviated).day().hour().minute())
    }

    // MARK: Verbs and keys

    private func row(_ id: String) -> DiskListRow? { rows(filter: "").first { $0.id == id } }

    /// The verbs of `ids`' rows: one list, the right-click menu's and ⌘K's.
    package func verbs(for ids: Set<String>) -> [ResourceVerb] {
        // Several of Tools' rows: Clean Selected and the rest, for them all.
        if ids.count > 1, section == .tools { return selectionVerbs(ids) }
        guard ids.count == 1, let id = ids.first, let row = row(id) else { return [] }
        if section == .agents, case .cache(let agent) = row { return agentVerbs(agent) }
        switch row {
        case .checkout(let checkout): return checkoutVerbs(checkout)
        case .cache(let cache): return cacheVerbs(cache)
        case .item(let item): return itemVerbs(item)
        case .grew(let line): return grewVerbs(line)
        case .change(let change):
            guard let root = scanned?.root.path else { return [] }
            let path = (root as NSString).appendingPathComponent(change.path)
            return [
                ResourceVerb(title: "Show in Folders", symbol: "folder", place: .button, key: DiskKey.open.key, group: 0, perform: { [weak self] in self?.open(path) }),
                ResourceVerb(title: "Show in Files", symbol: "sidebar.left", key: DiskKey.reveal.key, group: 0, perform: { [weak self] in self?.actions.showInFiles(path) }),
                ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", key: "⌥o", group: 0, perform: { [weak self] in self?.actions.reveal(path) }),
                ResourceVerb(title: "Copy Path", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(path) }),
            ]
        }
    }

    private func cacheVerbs(_ cache: DiskCacheRow) -> [ResourceVerb] {
        let id = cache.id
        var verbs: [ResourceVerb] = []
        let unavailable: String? =
            switch (cache.entry.clean, cache.state) {
            case (.none(let why), _): "Nothing to do here: \(why)"
            case (.look, _): nil
            case (_, .measuring): "Still measuring"
            case (.docker, .unreadable): "Docker's engine hasn't answered"
            case (_, .unreadable(let why)): why
            default: nil
            }
        let title =
            switch cache.entry.clean {
            case .docker: "Clean Up on the Docker Page…"
            case .trash: "Move to Trash…"
            case .look: "Look in Downloads"
            case .command where cache.entry.dryRun != nil && !cache.dryRunTyped: "Dry Run in a New Tab…"
            default: "Clean in a New Tab…"
            }
        // ⌫ moves to the Trash; `c` types a tool's command, or Docker's page.
        let key: String =
            switch cache.entry.clean {
            case .trash: DiskKey.trash.key
            case .look: DiskKey.open.key
            default: DiskKey.clean.key
            }
        verbs.append(ResourceVerb(title: title, symbol: "trash", place: .remove, key: key, unavailable: unavailable, group: 0, perform: { [weak self] in self?.clean(id) }))
        if let path = cache.entry.paths.first {
            verbs.append(
                ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", place: .button, key: "⌥o", group: 0, perform: { [weak self] in self?.actions.reveal(path) }))
        }
        if case .command(let command) = cache.entry.clean {
            verbs.append(ResourceVerb(title: "Copy Command", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(command) }))
        }
        if cache.entry.clean != .docker, !Self.isLook(cache.entry.clean) {
            verbs.append(
                ResourceVerb(
                    title: "Measure Again", symbol: "arrow.clockwise", key: DiskKey.measure.key, unavailable: cache.state == .measuring ? "Still measuring" : nil, group: 1,
                    perform: { [weak self] in self?.remeasure(id) }))
        }
        return verbs
    }

    private static func isLook(_ clean: DiskCacheClean) -> Bool {
        if case .look = clean { return true }
        return false
    }

    private func itemVerbs(_ item: DiskItemRow) -> [ResourceVerb] {
        guard item.kind != .smaller, item.kind != .notRead else { return [] }
        let path = item.path
        var verbs: [ResourceVerb] = []
        if item.kind == .folder, !item.otherVolume {
            verbs.append(ResourceVerb(title: "Open", symbol: "folder", place: .button, key: DiskKey.open.key, group: 0, perform: { [weak self] in self?.open(path) }))
        }
        verbs.append(ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", place: .button, key: "⌥o", group: 0, perform: { [weak self] in self?.actions.reveal(path) }))
        verbs.append(ResourceVerb(title: "Show in Files", symbol: "sidebar.left", key: DiskKey.reveal.key, group: 0, perform: { [weak self] in self?.actions.showInFiles(path) }))
        verbs.append(ResourceVerb(title: "Copy Path", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(path) }))
        verbs.append(
            ResourceVerb(
                title: "Move to Trash…", symbol: "trash", place: .remove, key: DiskKey.trash.key, unavailable: trashRefusal(item), group: 2,
                perform: { [weak self] in self?.trash(item) }))
        verbs.append(contentsOf: reclaimVerbs(item))
        return verbs
    }

    /// Where a Move to Trash of a Folders row comes from.
    func trashContext() -> DiskReclaimContext? {
        guard let scanned else { return nil }
        let checkouts = actions.checkouts()
        var context = DiskReclaimContext(
            home: home, checkouts: checkouts, source: .folders(root: scanned.root.path, rootDevice: scanned.root.identity?.device, partial: scanned.partial))
        if let resolvedChains, resolvedChains.checkouts == checkouts {
            context.chains = resolvedChains.chains
        } else {
            context = context.resolved()
            resolvedChains = (checkouts, context.chains)
        }
        return context
    }

    /// The row's facts, kept for the scan.
    func facts(_ path: String) -> DiskPathFacts {
        if let known = factsCache[path] { return known }
        let read = DiskPathFacts.read(path)
        factsCache[path] = read
        return read
    }

    /// The known checkout `path` is in — by path or by what the folder is
    /// (a link's spelling, a case typed otherwise) —; nil outside one, and
    /// inside a repository Overterm doesn't know (refused).
    func knownCheckout(_ path: String, in context: DiskReclaimContext) -> String? {
        if case .checkout(let checkout) = DiskReclaimCheck.place(of: path, facts: facts(path), in: context) { return checkout }
        return nil
    }

    func reclaimItem(_ item: DiskItemRow) -> DiskReclaimItem {
        DiskReclaimItem(
            path: item.path, identity: item.identity, unreadWhole: item.unread || item.unreadable || item.notReadable > 0, diskClass: item.diskClass,
            ruled: item.ruled, comesBack: item.comesBack, size: item.size, scanned: scanned?.date)
    }

    /// Why Move to Trash isn't offered for `item` (the never-list, D-8;
    /// inside a checkout its class, 6.4, and what runs in it, 6.8); nil: it
    /// is asked. The facts are a few `lstat`s, kept for the scan.
    package func trashRefusal(_ item: DiskItemRow) -> String? {
        if let why = standingRefusal(item) { return why }
        guard let context = trashContext(), knownCheckout(item.path, in: context) != nil else { return nil }
        if !liveAsked.contains(item.path), liveFacts[item.path] == nil {
            // A row the selection didn't read (a right-click): read now.
            let id = item.id
            DispatchQueue.main.async { [weak self] in self?.readLive([id]) }
        }
        guard let live = liveFacts[item.path] else { return Self.readingLive(item.name) }
        return DiskReclaimCheck.liveRefusal(reclaimItem(item), live: live)
    }

    /// The never-list and, inside a checkout, the class and a repository
    /// between it and the checkout — what doesn't change while it runs.
    package func standingRefusal(_ item: DiskItemRow) -> String? {
        guard let context = trashContext() else { return Self.notForThisRow }
        if item.otherVolume { return "“\(item.name)” is another volume: not read, never moved." }
        if let why = DiskReclaimCheck.refusal(reclaimItem(item), facts: facts(item.path), context: context) { return why }
        guard let checkout = knownCheckout(item.path, in: context) else { return nil }
        let nested = DiskClassify.nestedRepository(item.path, checkout: checkout) { folder in
            let key = folder + "/.git"
            let known = self.factsCache[key] ?? DiskPathFacts(identity: DiskIdentity.read(key))
            self.factsCache[key] = known
            return known.identity != nil
        }
        if let nested { return "“\(item.name)” is inside “\((nested as NSString).lastPathComponent)”, another repository: its own git decides what is in it." }
        return nil
    }

    package nonisolated static func readingLive(_ name: String) -> String { "Reading what runs in “\(name)”…" }

    /// A Folders item to the Trash, asked with its path, what it is and
    /// its size — its name typed from 1 GB (D-8); the never-list and its
    /// identity read again at the button; the scan follows without
    /// scanning again.
    package func trash(_ item: DiskItemRow) {
        guard let context = trashContext(), trashRefusal(item) == nil else { return }
        // A scan older than ten minutes is read again before anything is
        // asked (design 6.1, row 1): the question says what is there now.
        if let scanned, Date().timeIntervalSince(scanned.date) > Self.stale {
            readAgainThenTrash(item)
            return
        }
        // A checkout's folder: the review's question, one row (6.8).
        if knownCheckout(item.path, in: context) != nil, let row = reviewRow(item) {
            return review([row], tables: tickTablesNow())
        }
        let size = item.size
        let reclaim = reclaimItem(item)
        actions.trash(
            DiskTrashRequest(
                title: "Move “\(item.name)” to the Trash?", items: [reclaim], total: reclaim.unreadWhole ? nil : size, what: DiskReclaimCheck.notRecognised,
                typedName: DiskReclaimCheck.typedName(for: reclaim, size: size, context: context), context: context),
            { [weak self] moved in
                guard let self, let scanned = self.scanned else { return }
                for path in moved { scanned.root.remove(path, size: size) }
                self.census.changed(scanned.root.path)
                self.selection = []
                self.factsCache = [:]
                self.revision += 1
                if !moved.isEmpty { self.said = "“\(item.name)” moved to the Trash — \(DiskBytes.text(size)) once the Trash is emptied." }
            })
    }

    /// The scan read again, then `item` as it is now asked about — its
    /// folder shown again; gone, said so.
    private func readAgainThenTrash(_ item: DiskItemRow) {
        let shown = folder
        let path = item.path
        let name = item.name
        afterScan = { [weak self] in
            guard let self, let scanned = self.scanned else { return }
            if let shown, scanned.root.folder(at: shown) != nil { self.folder = shown }
            guard let now = self.items().first(where: { $0.path == path && $0.kind == item.kind }) else {
                self.said = "“\(name)” is no longer there: the folder was read again."
                return
            }
            self.trash(now)
        }
        scan(fresh: true)
        said = "Reading this folder again first: its scan is older than 10 minutes."
    }

    /// A key while the list has the keyboard (`DiskKey`): whether it meant
    /// something; anything else goes on to the list.
    @discardableResult
    package func press(_ characters: String) -> Bool {
        guard let pressed = DiskKey.press(characters, sheetShowing: cheatSheet) else { return false }
        keySaid = nil
        switch pressed {
        case .closeSheet: cheatSheet = false
        case .section(let section): self.section = section
        case .help: cheatSheet = true
        case .filter: focusFilter += 1
        case .key(.command): openCommand()
        case .key(let key):
            switch press(key) {
            case .success: return true
            case .failure(let refusal):
                guard let why = refusal.why else { return false }
                return refuse(why)
            }
        }
        return true
    }

    /// ⌥o: Reveal in Finder.
    package func pressOption(_ characters: String) -> Bool {
        guard !cheatSheet, characters == "o" else { return false }
        guard let verb = verb("⌥o") else { return refuse(selection.isEmpty ? Self.nothingSelected : Self.notForThisRow) }
        if case .failure(let refusal) = perform(verb), let why = refusal.why { return refuse(why) }
        return true
    }

    /// A key that can't act: said, as its greyed verb says it (rule 6).
    @discardableResult
    package func refuse(_ why: String) -> Bool {
        keySaid = why
        actions.beep()
        return true
    }

    private func say(_ why: String) {
        keySaid = why
    }

    /// A key: done, or why not (nil: the list takes it).
    package func press(_ key: DiskKey) -> Result<Void, Refusal> {
        switch key {
        case .open:
            if section == .checkouts, let id = selection.first, selection.count == 1, id.hasPrefix("group:") {
                toggleFold(id)
                return .success(())
            }
            guard let verb = verb(key.key) else { return .failure(Refusal(why: section == .volume ? Self.volumeHasNoRows : Self.openWhat)) }
            return perform(verb)
        case .up:
            if section == .folders { return up() ? .success(()) : .failure(Refusal(why: nil)) }
            if section == .checkouts, let id = selection.first, let group = groupOf(id) {
                if !folded.contains(group) { toggleFold(group) }
                selection = [group]
                return .success(())
            }
            return .failure(Refusal(why: nil))
        case .trash where section == .folders && !ticked.isEmpty:
            reviewTicked()
            return .success(())
        case .trash where section == .tools && selection.count > 1:
            // ⌫ on several tools: Clean Selected, as `c` — one question.
            guard let verb = verb(DiskKey.clean.key) else { return .failure(Refusal(why: Self.notForKey(key, in: section))) }
            return perform(verb)
        case .tick:
            if let why = tick() { return .failure(Refusal(why: why)) }
            return .success(())
        case .treemap:
            if let why = toggleTreemap() { return .failure(Refusal(why: why)) }
            return .success(())
        case .trash, .clean, .reveal, .goTo:
            guard let verb = verb(key.key) else {
                return .failure(Refusal(why: selection.isEmpty ? Self.nothingSelected : Self.notForKey(key, in: section)))
            }
            return perform(verb)
        case .measure:
            // What Grew's lines are two readings, not things to measure: `r`
            // reads all of it again, whatever is selected.
            if selection.isEmpty || section == .grew {
                measureSection()
                return .success(())
            }
            guard let verb = verb(key.key) else { return .failure(Refusal(why: Self.notForKey(key, in: section))) }
            return perform(verb)
        case .group:
            guard section == .checkouts else { return .failure(Refusal(why: "G groups Checkouts (1)")) }
            grouping = grouping.next
            said = "Checkouts " + grouping.title.lowercased()
            return .success(())
        case .narrower:
            if let why = narrower() { return .failure(Refusal(why: why)) }
            return .success(())
        case .wider:
            if let why = wider() { return .failure(Refusal(why: why)) }
            return .success(())
        case .sortSize, .sortFrees, .sortName, .sortUsed:
            return sortBy(key)
        case .earlier, .later:
            guard section == .grew else { return .failure(Refusal(why: Self.checkpointKeys)) }
            if let why = stepCheckpoint(later: key == .later) { return .failure(Refusal(why: why)) }
            return .success(())
        case .checkouts, .tools, .folders, .volume, .agents, .grew, .filter, .command, .help:
            return .success(())
        }
    }

    /// S F N U: Checkouts by each; Tools and Folders by size and name.
    private func sortBy(_ key: DiskKey) -> Result<Void, Refusal> {
        let column: String =
            switch key {
            case .sortFrees: "frees"
            case .sortName: "name"
            case .sortUsed: "used"
            default: "size"
            }
        switch section {
        case .checkouts:
            checkoutSort = checkoutSort.column == column ? checkoutSort.clicked(column) : ResourceSort(column: column, ascending: column == "name")
        case .tools, .folders:
            guard column == "size" || column == "name" || (column == "frees" && section == .folders) else {
                return .failure(Refusal(why: "\(key.key) sorts Checkouts (1): here S and N sort"))
            }
            let current = sort ?? ResourceSort(column: "size", ascending: false)
            sort = current.column == column ? current.clicked(column) : ResourceSort(column: column, ascending: column == "name")
        case .volume:
            return .failure(Refusal(why: Self.volumeHasNoRows))
        case .agents:
            guard column == "size" || column == "name" else { return .failure(Refusal(why: "\(key.key) sorts Checkouts (1): here S and N sort")) }
            let current = sort ?? ResourceSort(column: "size", ascending: false)
            sort = current.column == column ? current.clicked(column) : ResourceSort(column: column, ascending: column == "name")
        case .grew:
            guard column == "size" || column == "name" else { return .failure(Refusal(why: "\(key.key) sorts Checkouts (1): here S and N sort")) }
            grewSort = grewSort.column == column ? grewSort.clicked(column) : ResourceSort(column: column, ascending: column == "name")
        }
        return .success(())
    }

    /// `r` with nothing selected: the section read again.
    package func measureSection() {
        switch section {
        case .checkouts:
            for path in wantedCheckouts { census.refresh(path, as: .checkout(top: path)) }
            refreshKnown()
        case .tools: measure()
        case .folders: if root != nil { scan() }
        case .volume: readVolume()
        case .agents: measureAgents()
        case .grew: measureGrew()
        }
    }

    /// Why a key does nothing; nil: it isn't taken.
    package struct Refusal: Error {
        package var why: String?
    }

    private func verb(_ key: String) -> ResourceVerb? {
        verbs(for: selection).first { $0.key == key }
    }

    private func perform(_ verb: ResourceVerb) -> Result<Void, Refusal> {
        if let why = verb.unavailable { return .failure(Refusal(why: why)) }
        verb.perform()
        return .success(())
    }

    package nonisolated static let openWhat = "↩ opens a folder or a checkout: select one in Checkouts or Folders"
    package nonisolated static let notForThisRow = "Not for this row"
    package nonisolated static let nothingSelected = "Select a row first"
    package nonisolated static let volumeHasNoRows = "Volume has no rows: its figures are read when it shows"

    /// What a key says on a row it doesn't act on.
    package nonisolated static func notForKey(_ key: DiskKey, in section: Section) -> String {
        switch key {
        case .clean: "c cleans a tool's cache: select one in Tools (2)"
        case .goTo: "g goes to a checkout's tab: select one in Checkouts (1)"
        case .trash: "⌫ moves a folder to the Trash, or removes a worktree: not for this row"
        default: "\(key.key) is not for this row"
        }
    }

    // MARK: The command bar

    package static let commandSections: [ResourceCommandBar.Section] = Section.allCases.map {
        ResourceCommandBar.Section(name: $0.rawValue, title: $0.title, aliases: $0 == .tools ? ["caches"] : $0 == .folders ? ["big", "bigfiles"] : [])
    }

    /// `:`: the bar over the page.
    package func openCommand() {
        cheatSheet = false
        command = ResourceCommandBar(sections: Self.commandSections)
    }

    /// Esc: closed, the list has the keyboard again.
    package func closeCommand() {
        command = nil
        focusList += 1
    }

    /// ↩: the section and the filter the bar says; when it names no
    /// section, why, the bar left open.
    package func runCommand() {
        guard var bar = command else { return }
        guard let said = bar.command() else {
            command = bar
            return
        }
        let section = said.section.flatMap { name in Section.allCases.first { $0.rawValue == name } } ?? self.section
        self.section = section
        if let filter = said.filter { setFilter(filter, for: section) }
        closeCommand()
    }

    /// ⌘C: the selected rows, a line each — names, sizes, paths.
    package func lines(for ids: Set<String>) -> [String] {
        rows(filter: "").filter { ids.contains($0.id) }.map { row in
            switch row {
            case .checkout(let checkout):
                "\(checkout.name)\t\(checkout.figures.map { DiskBytes.text($0.size) } ?? "")\t\(checkout.checkout?.path ?? checkout.path)"
            case .cache(let cache): "\(cache.entry.name)\t\(cache.sizeText)\t\(cache.entry.clean.said(home: home))"
            case .item(let item): "\(item.path)\t\(item.sizeText)"
            case .change(let change): "\(change.path)\t\(DiskBytes.delta(change.delta))"
            case .grew(let line): "\(line.name)\t\(line.delta.map { DiskBytes.delta($0) } ?? "not listed then")\t\(DiskBytes.text(line.now))"
            }
        }
    }

    /// ⌘K's verbs of the selection.
    package func selectedVerbs() -> ResourceSelection? {
        if selection.count > 1, section == .tools {
            return ResourceSelection(subject: "\(selection.count) selected tools", verbs: selectionVerbs(selection))
        }
        guard let id = selection.first, let row = row(id) else { return nil }
        let verbs = verbs(for: [id])
        guard !verbs.isEmpty else { return nil }
        let subject =
            switch row {
            case .checkout(let checkout): checkout.name
            case .cache(let cache): cache.entry.name
            case .item(let item): item.name
            case .change(let change): change.path
            case .grew(let line): line.name
            }
        return ResourceSelection(subject: subject, verbs: verbs)
    }

    /// The page closed (its × in the strip, the window): what it read let go.
    package func close() {
        visible = false
        cheatSheet = false
        command = nil
    }
}

/// An owner the census holds a want by.
package final class DiskOwner {
    package init() {}
}
