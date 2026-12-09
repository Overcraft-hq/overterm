import AppKit
import Combine
import Foundation

/// A row of the Disk section's list: a cache, an item of the folder Big
/// Files shows, or a folder that grew.
package enum DiskListRow: ResourceTableRow, Sendable {
    case cache(DiskCacheRow)
    case item(DiskItemRow)
    case change(DiskChange)

    package var id: String {
        switch self {
        case .cache(let row): "cache:" + row.id
        case .item(let row): row.id
        case .change(let row): "change:" + row.path
        }
    }

    package var height: CGFloat { 24 }

    package var accessibilityLabel: String {
        switch self {
        case .cache(let row): "\(row.entry.name), \(row.sizeText)"
        case .item(let row): "\(row.name), \(DiskBytes.text(row.size))"
        case .change(let row): "\(row.path), \(DiskBytes.delta(row.delta))"
        }
    }
}

/// An item of the folder Big Files shows: a folder, a file, or what is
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

    package init(title: String, items: [DiskReclaimItem], total: Int64?, what: String, typedName: String? = nil, context: DiskReclaimContext) {
        self.title = title
        self.items = items
        self.total = total
        self.what = what
        self.typedName = typedName
        self.context = context
    }
}

/// What the Disk section asks of the window: each change asked first
/// (`WriteConfirmation`), done there.
package struct ActivityDiskActions {
    /// Move these to the Trash, asked with each path, what it is and what
    /// they hold together; then `DiskReclaim` — read again, identity
    /// compared, gated —; `done` with the ones that went.
    package var trash: @MainActor (_ request: DiskTrashRequest, _ done: @escaping @MainActor ([String]) -> Void) -> Void = { _, _ in }
    /// A cache's own command (or its dry run), asked with the command,
    /// then typed into a new tab and left for Return (D-7); `typed` once it is.
    package var type: @MainActor (_ entry: DiskCacheEntry, _ command: String, _ dryRun: Bool, _ frees: String?, _ typed: @escaping @MainActor () -> Void) -> Void = {
        _, _, _, _, _ in
    }
    /// The checkouts Overterm knows: the window's tabs' and their worktrees'.
    package var checkouts: @MainActor () -> [String] = { [] }
    /// The selected tab's checkout: Big Files' folder until another is chosen (D-3).
    package var selectedCheckout: @MainActor () -> String? = { nil }
    /// Docker's Clean Up, on the Docker page.
    package var dockerCleanUp: @MainActor () -> Void = {}
    /// Docker's sizes wanted while Caches shows (the engine's `/system/df`).
    package var wantDocker: @MainActor (Bool) -> Void = { _ in }
    /// Docker is on in Settings.
    package var dockerEnabled: @MainActor () -> Bool = { false }
    package var reveal: @MainActor (String) -> Void = { path in NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)]) }
    /// A folder for Big Files, picked by the person.
    package var chooseFolder: @MainActor (_ then: @escaping @MainActor (String) -> Void) -> Void = { _ in }
    package var copy: @MainActor (String) -> Void = { text in
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    package init() {}
}

/// Activity ▸ Disk (Signalbox's disk manager, Overterm's way): what takes
/// space and what can go — the caches with their size and what cleans
/// them, and Big Files, a folder ranked by size, compared with an earlier
/// scan. It reads nothing while it isn't shown: the caches are measured
/// when it shows, Big Files scans when asked, and both stop when it hides.
/// Every walk is off the main thread and bounded. Nothing is cleaned or
/// moved but by a verb, asked first; files go to the Trash.
@MainActor
package final class ActivityDiskModel: ObservableObject {
    package enum Part: String, CaseIterable, Identifiable, Sendable {
        case caches, bigFiles

        package var id: String { rawValue }

        package var title: String {
            switch self {
            case .caches: "Caches"
            case .bigFiles: "Big Files"
            }
        }
    }

    @Published package var part: Part = .caches {
        didSet {
            guard part != oldValue else { return }
            AppEnvironment.defaults.set(part.rawValue, forKey: Self.partKey)
            selection = []
            said = nil
            updateReading()
        }
    }
    @Published package private(set) var caches: [DiskCacheRow] = []
    /// When the caches were last measured: again when shown after 10 min.
    /// Published: the tests wait on it, not on time.
    @Published package private(set) var measuredAt: Date?
    /// Big Files' scan going: files and bytes seen so far.
    @Published package private(set) var scanning: (files: Int, bytes: Int64)?
    @Published package private(set) var scanned: DiskScanResult?
    /// The folder Big Files shows, under the scan's.
    @Published package private(set) var folder: String?
    /// What grew or shrank since the scan compared with; nil without one.
    @Published package private(set) var changes: [DiskChange]?
    @Published package private(set) var baseline: DiskSnapshot?
    @Published package var showsChanges = false {
        didSet { if showsChanges != oldValue { selection = [] } }
    }
    /// The folder Big Files scans: the selected tab's checkout until the
    /// person picks another (D-3) — never the home unasked; nil: none yet.
    @Published package private(set) var root: String?
    /// The person chose `root` (Choose Folder…, Scan Home…): it stays.
    package private(set) var rootChosen = false
    /// Downloads' row was pressed: listed from now on (D-9).
    @Published package private(set) var downloadsLooked = false
    @Published package var selection: Set<String> = []
    @Published package var sort: ResourceSort? = ResourceSort(column: "size", ascending: false)
    /// What a verb or a scan said last, under the list.
    @Published package private(set) var said: String?
    /// The tree changed in place (a Move to Trash): the rows again.
    @Published package private(set) var revision = 0

    package var actions = ActivityDiskActions()
    /// It shows: the page's Disk section, on screen.
    package var visible = false {
        didSet { if visible != oldValue { updateReading() } }
    }

    private var measuring = DiskCancel()
    private var scanCancel = DiskCancel()
    /// Scans of a folder outside every known checkout, by root: compared
    /// in memory for the session, never written (D-14).
    private var sessionHistory: [String: [DiskSnapshot]] = [:]
    /// What the never-list reads of a row, kept for the scan shown.
    private var factsCache: [String: DiskPathFacts] = [:]
    /// Each walk calls this from where it runs, saying whether that is one
    /// of Disk's GCD queues (`DiskQueues`) — the tests' check that no walk
    /// holds a Swift-concurrency thread.
    package var walkStarted: (@Sendable (Bool) -> Void)?
    /// Big Files' bounds (a test's own, smaller).
    package var scanLimits = DiskScanner.Limits()
    /// The census Big Files reads through: the app's, a test's own.
    package var census: DiskCensus = .shared {
        didSet { followCensus() }
    }
    /// The root the census is walking for Big Files.
    private var scanningRoot: String?
    private var censusProgress: AnyCancellable?
    /// What runs once the next scan is shown (a Move to Trash read again first).
    private var afterScan: (@MainActor () -> Void)?
    private var wantsDocker = false
    /// Docker's sizes as the engine said them last, by row id.
    private var dockerSizes: [String: Int64]?

    package nonisolated static let partKey = "activity.disk.part"
    /// A measurement older than this is made again when Caches shows.
    package nonisolated static let stale: TimeInterval = 600
    /// Each cache's walk: at most this long.
    package nonisolated static let measureSeconds: TimeInterval = 60
    /// Caches measured at once: disk-bound, more is slower.
    package nonisolated static let measureWidth = 4

    package init() {
        if let raw = AppEnvironment.defaults.string(forKey: Self.partKey), let saved = Part(rawValue: raw) { part = saved }
        followCensus()
    }

    /// Big Files' progress, as the census walks its root.
    private func followCensus() {
        censusProgress = census.$progress.sink { [weak self] progress in
            // @Published emits before it changes: the emitted value.
            guard let self, self.scanning != nil, let root = self.scanningRoot, let seen = progress[root] else { return }
            self.scanning = (seen.files, seen.bytes)
        }
    }

    private var home: String { AppEnvironment.diskHome.path }

    /// Shown: Caches measured (again when stale, or when a hide stopped a
    /// measurement), Docker's sizes wanted; Big Files' folder the selected
    /// tab's checkout unless the person chose one — nothing scanned
    /// unasked. Hidden: every walk and scan stopped, Docker let go.
    private func updateReading() {
        let docker = visible && part == .caches && actions.dockerEnabled()
        if docker != wantsDocker {
            wantsDocker = docker
            actions.wantDocker(docker)
        }
        guard visible else {
            measuring.cancel()
            if scanning != nil { stopScan() }
            return
        }
        if part == .caches, measuredAt.map({ Date().timeIntervalSince($0) > Self.stale }) ?? true || caches.contains(where: { $0.state == .measuring }) {
            measure()
        }
        if part == .bigFiles { followSelectedCheckout() }
    }

    /// Big Files' folder: the selected tab's checkout, until one is chosen.
    package func followSelectedCheckout() {
        guard !rootChosen, scanning == nil else { return }
        let checkout = actions.selectedCheckout().map { ($0 as NSString).standardizingPath }
        guard checkout != root else { return }
        root = checkout
        scanned = nil
        folder = nil
        changes = nil
        baseline = nil
        factsCache = [:]
    }

    // MARK: Caches

    /// Every cache listed, then each measured as its walk ends — four at
    /// a time, on Disk's GCD queues. `measuredAt` is set when the last one
    /// is in: a hide before then leaves it unset, so the next show measures.
    package func measure() {
        measuring.cancel()
        let cancel = DiskCancel()
        measuring = cancel
        let home = AppEnvironment.diskHome
        let docker = actions.dockerEnabled()
        let downloads = downloadsLooked
        let checkouts = actions.checkouts()
        let observe = walkStarted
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
            group.wait()
            DispatchQueue.main.async { @Sendable in MainActor.assumeIsolated { model.finishedMeasuring(cancel: cancel) } }
        }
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
        // The census's: every window's Caches share one measurement.
        let size = DiskCensus.sized(entry.paths, key: entry.id, seconds: measureSeconds, fresh: fresh, isCancelled: { cancel?.isCancelled ?? false })
        return DiskCacheRow(entry: entry, bytes: size?.bytes ?? 0, partial: size?.partial ?? false, state: .measured, unreadable: size?.unreadable ?? 0)
    }

    private func listed(_ entries: [DiskCacheEntry], cancel: DiskCancel) {
        guard !cancel.isCancelled else { return }
        caches = entries.map { entry in
            if entry.clean == .docker { return dockerRow(entry) }
            // What was measured stays until its new size comes.
            if let old = caches.first(where: { $0.id == entry.id }), old.state == .measured { return DiskCacheRow(entry: entry, bytes: old.bytes, partial: old.partial, state: .measuring) }
            return DiskCacheRow(entry: entry)
        }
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
            actions.trash(
                DiskTrashRequest(
                    title: "Move “\(row.entry.name)” to the Trash?", items: paths.map { DiskReclaimItem(path: $0) }, total: row.partial || row.unreadable > 0 ? nil : row.bytes,
                    what: row.entry.note, context: context),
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

    /// One cache measured again.
    package func remeasure(_ id: String) {
        guard let at = caches.firstIndex(where: { $0.id == id }) else { return }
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
            Task { @MainActor in model.took(row, cancel: cancel) }
        }
    }

    // MARK: Big Files

    /// Big Files' folder scanned, bounded — by the census (`DiskCensus`),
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
        if let walkStarted { census.walkStarted = walkStarted }
        let kind = scanKind(root)
        // Another folder: the one before is no longer Big Files' to want.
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
        let onDisk = actions.checkouts().contains { DiskReclaimCheck.isInside(root, DiskReclaimCheck.standard($0)) }
        let kept = sessionHistory[root] ?? []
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
            Task { @MainActor in
                if !onDisk { model.sessionHistory[root] = snapshots }
                model.scanned(result, baseline: baseline, changes: changes, cancel: cancel)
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

    /// Another folder for Big Files, picked by the person, then scanned.
    package func chooseFolder() {
        actions.chooseFolder({ [weak self] path in self?.scanFolder(path) })
    }

    /// The home scanned, as the person asked (D-3): the folders macOS
    /// protects passed over and named — choosing one scans it.
    package func scanHome() { scanFolder(home) }

    /// What Scan Home… says beside it: what macOS will and won't be asked.
    package nonisolated static let scanHomeHelp =
        "Ranks your home folder by size. Desktop, Documents, Downloads, iCloud Drive and the apps' own data are passed over and named — macOS asks before Overterm reads one of them, so choose one with Choose Folder… to scan it."

    /// `path` scanned, the person's choice: it stays Big Files' folder.
    package func scanFolder(_ path: String) {
        rootChosen = true
        root = (path as NSString).standardizingPath
        scanned = nil
        folder = nil
        changes = nil
        baseline = nil
        scan()
    }

    /// Big Files at `path` (Tab Info's Show in Disk): the census's reading
    /// of it shown if it is under a minute old, else read; it stays Big
    /// Files' folder.
    package func show(_ path: String) {
        part = .bigFiles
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
        while let folder = at {
            out.insert((folder.parent == nil ? DiskBytes.tilde(folder.path, home: home) : folder.name, folder.path), at: 0)
            at = folder.parent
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

    // MARK: Rows

    /// The rows shown: the part's, filtered by name and sorted.
    package func rows(filter: String) -> [DiskListRow] {
        let words = filter.trimmingCharacters(in: .whitespaces).lowercased()
        func matches(_ text: String) -> Bool { words.isEmpty || text.lowercased().contains(words) }
        switch part {
        case .caches:
            let shown = caches.filter { matches($0.entry.name) || matches($0.entry.clean.said(home: home)) }
            return Self.sorted(shown, by: sort, name: { $0.entry.name }, size: { $0.bytes ?? -1 }).map(DiskListRow.cache)
        case .bigFiles where showsChanges:
            let shown = (changes ?? []).filter { matches($0.path) }
            return Self.sorted(shown, by: sort, name: { $0.path }, size: { $0.size }, change: { $0.delta }).map(DiskListRow.change)
        case .bigFiles:
            let shown = items().filter { $0.kind == .smaller || $0.kind == .notRead || matches($0.name) }
            let last = shown.filter { $0.kind == .smaller || $0.kind == .notRead }
            return (Self.sorted(shown.filter { $0.kind != .smaller && $0.kind != .notRead }, by: sort, name: { $0.name }, size: { $0.size }, change: { $0.delta ?? 0 }) + last)
                .map(DiskListRow.item)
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

    /// The folder shown's items: its folders, its files, the rest as one.
    private func items() -> [DiskItemRow] {
        guard let shown = shownFolder else { return [] }
        let total = max(shown.size, 1)
        var rows: [DiskItemRow] = []
        for child in shown.children {
            let delta = child.otherVolume ? nil : Self.change(of: child.size, at: relative(child.path), since: baseline)
            rows.append(
                DiskItemRow(
                    id: "item:" + child.path, name: child.name, path: child.path, kind: .folder, size: child.size, share: Double(child.size) / Double(total), delta: delta,
                    unreadable: child.unreadable, unread: child.unread, notReadable: child.unreadableBelow, otherVolume: child.otherVolume, identity: child.identity,
                    diskClass: child.diskClass ?? classOf(child), frees: freesKnown ? child.frees : nil))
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

    /// The columns of the part shown.
    package var columns: [ResourceColumn] {
        switch part {
        case .caches:
            [
                ResourceColumn(id: "name", title: "Cache", width: 220, minWidth: 120),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70),
                ResourceColumn(id: "clean", title: "What Clean Does", width: 320, minWidth: 120, sortable: false, help: "Exactly what runs, or what goes to the Trash — asked first"),
                ResourceColumn(id: "note", title: "Note", width: 280, minWidth: 80, sortable: false),
            ]
        case .bigFiles where showsChanges:
            [
                ResourceColumn(id: "path", title: "Folder", width: 420, minWidth: 160),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70),
                ResourceColumn(id: "change", title: "Change", width: 120, minWidth: 70),
            ]
        case .bigFiles:
            [
                ResourceColumn(id: "name", title: "Name", width: 320, minWidth: 140),
                ResourceColumn(id: "size", title: "Size", width: 110, minWidth: 70),
                ResourceColumn(id: "frees", title: "Frees", width: 110, minWidth: 60, help: "What moving it to the Trash would give back once emptied, where links or clones outside keep part"),
                ResourceColumn(id: "class", title: "Class", width: 120, minWidth: 60, help: "What it is, by rule, inside a checkout: Build output, Dependencies, Cache, Source"),
                ResourceColumn(id: "share", title: "Of Folder", width: 120, minWidth: 60, sortable: false),
                ResourceColumn(id: "change", title: "Change", width: 110, minWidth: 70, help: "Since the scan compared with"),
            ]
        }
    }

    /// The empty list's one sentence.
    package var emptySentence: String {
        switch part {
        case .caches: return caches.isEmpty ? "No cache Overterm knows is on this Mac." : "Nothing matches."
        case .bigFiles where showsChanges:
            guard changes != nil else { return "No earlier scan of this folder to compare with: the next scan will say what grew." }
            return "Nothing grew or shrank by 100 MB or more since \(baseline.map { Self.day($0.date) } ?? "the last scan")."
        case .bigFiles:
            if scanning != nil { return "Scanning…" }
            guard let root else { return "This tab isn't in a checkout: choose a folder to rank what takes space in it, or scan your home folder." }
            return scanned == nil ? "Scan \(DiskBytes.tilde(root, home: home)) to rank what takes space." : "Nothing here."
        }
    }

    package nonisolated static func day(_ date: Date) -> String {
        date.formatted(.dateTime.locale(Locale(identifier: "en_US")).month(.abbreviated).day().hour().minute())
    }

    // MARK: Verbs and keys

    private func row(_ id: String) -> DiskListRow? { rows(filter: "").first { $0.id == id } }

    /// The verbs of `ids`' rows: one list, the right-click menu's and ⌘K's.
    package func verbs(for ids: Set<String>) -> [ResourceVerb] {
        guard ids.count == 1, let id = ids.first, let row = row(id) else { return [] }
        switch row {
        case .cache(let cache): return cacheVerbs(cache)
        case .item(let item): return itemVerbs(item)
        case .change(let change):
            guard let root = scanned?.root.path else { return [] }
            let path = (root as NSString).appendingPathComponent(change.path)
            return [
                ResourceVerb(title: "Show in Big Files", symbol: "folder", place: .button, key: ActivityKey.showDetail.key, group: 0, perform: { [weak self] in self?.open(path) }),
                ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", key: ActivityKey.reveal.key, group: 0, perform: { [weak self] in self?.actions.reveal(path) }),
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
        verbs.append(ResourceVerb(title: title, symbol: "trash", place: .remove, key: ActivityKey.stop.key, unavailable: unavailable, group: 0, perform: { [weak self] in self?.clean(id) }))
        if let path = cache.entry.paths.first {
            verbs.append(
                ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", place: .button, key: ActivityKey.reveal.key, group: 0, perform: { [weak self] in self?.actions.reveal(path) }))
        }
        if case .command(let command) = cache.entry.clean {
            verbs.append(ResourceVerb(title: "Copy Command", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(command) }))
        }
        if cache.entry.clean != .docker, !Self.isLook(cache.entry.clean) {
            verbs.append(
                ResourceVerb(
                    title: "Measure Again", symbol: "arrow.clockwise", unavailable: cache.state == .measuring ? "Still measuring" : nil, group: 1, perform: { [weak self] in self?.remeasure(id) }))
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
            verbs.append(ResourceVerb(title: "Open", symbol: "folder", place: .button, key: ActivityKey.showDetail.key, group: 0, perform: { [weak self] in self?.open(path) }))
        }
        verbs.append(ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", place: .button, key: ActivityKey.reveal.key, group: 0, perform: { [weak self] in self?.actions.reveal(path) }))
        verbs.append(ResourceVerb(title: "Copy Path", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(path) }))
        verbs.append(
            ResourceVerb(
                title: "Move to Trash…", symbol: "trash", place: .remove, key: ActivityKey.stop.key, unavailable: trashRefusal(item), group: 2,
                perform: { [weak self] in self?.trash(item) }))
        return verbs
    }

    /// Where a Move to Trash of a Big Files row comes from.
    private func trashContext() -> DiskReclaimContext? {
        guard let scanned else { return nil }
        return DiskReclaimContext(
            home: home, checkouts: actions.checkouts(),
            source: .folders(root: scanned.root.path, rootDevice: scanned.root.identity?.device, partial: scanned.partial))
    }

    private func reclaimItem(_ item: DiskItemRow) -> DiskReclaimItem {
        DiskReclaimItem(path: item.path, identity: item.identity, unreadWhole: item.unread || item.unreadable || item.notReadable > 0)
    }

    /// Why Move to Trash isn't offered for `item` (the never-list, D-8);
    /// nil: it is asked. The facts are a few `lstat`s, kept for the scan.
    package func trashRefusal(_ item: DiskItemRow) -> String? {
        guard let context = trashContext() else { return Self.notForThisRow }
        if item.otherVolume { return "“\(item.name)” is another volume: not read, never moved." }
        let facts = factsCache[item.path] ?? DiskPathFacts.read(item.path)
        factsCache[item.path] = facts
        return DiskReclaimCheck.refusal(reclaimItem(item), facts: facts, context: context)
    }

    /// A Big Files item to the Trash, asked with its path, what it is and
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

    /// A key while the list has the keyboard: done, or why not (nil: it
    /// isn't the Disk section's, the list takes it).
    package func press(_ key: ActivityKey) -> Result<Void, Refusal> {
        switch key {
        case .showDetail:
            guard let verb = verb(key.key) else { return .failure(Refusal(why: Self.openWhat)) }
            return perform(verb)
        case .closeDetail:
            return up() ? .success(()) : .failure(Refusal(why: nil))
        case .reveal, .stop:
            guard let verb = verb(key.key) else { return .failure(Refusal(why: selection.isEmpty ? ActivityPageModel.nothingSelected : Self.notForThisRow)) }
            return perform(verb)
        default:
            return .failure(Refusal(why: Self.notInDisk(key)))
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

    package nonisolated static let openWhat = "↩ opens a folder: select one in Big Files"
    package nonisolated static let notForThisRow = "Not for this row"

    package nonisolated static func notInDisk(_ key: ActivityKey) -> String {
        "\(key.key) is for processes: Disk takes ↩, Esc, r and k (⌫)"
    }

    /// ⌘C: the selected rows, a line each — names, sizes, paths.
    package func lines(for ids: Set<String>) -> [String] {
        rows(filter: "").filter { ids.contains($0.id) }.map { row in
            switch row {
            case .cache(let cache): "\(cache.entry.name)\t\(cache.sizeText)\t\(cache.entry.clean.said(home: home))"
            case .item(let item): "\(item.path)\t\(item.sizeText)"
            case .change(let change): "\(change.path)\t\(DiskBytes.delta(change.delta))"
            }
        }
    }

    /// ⌘K's verbs of the selection.
    package func selectedVerbs() -> ResourceSelection? {
        guard let id = selection.first, let row = row(id) else { return nil }
        let verbs = verbs(for: [id])
        guard !verbs.isEmpty else { return nil }
        let subject =
            switch row {
            case .cache(let cache): cache.entry.name
            case .item(let item): item.name
            case .change(let change): change.path
            }
        return ResourceSelection(subject: subject, verbs: verbs)
    }
}
