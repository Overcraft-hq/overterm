import Combine
import Foundation

/// The right slot's Terraform tab (analysis 6.1, 6.3): the run shown —
/// its progress and log while it runs, then the plan as data — with the
/// filter and chips, the rows open, and what the cause chains need: the
/// root's files' lines and the branch's added lines. One per window.
///
/// The rows and their chains are kept here, built again only when the
/// plan, the filter, the chips or the sources change — never in a view's
/// body: a 2,000-resource plan's rows built on every redraw, under rows
/// that each observed the whole pane, was every visible row drawn again
/// for a keystroke in the filter.
@MainActor
package final class TerraformPlanPaneModel: ObservableObject {
    package init(scans: TerraformScanResults = .shared) {
        self.scans = scans
        // A Lint started or ended: its findings joined again (TF-N2).
        scanning = scans.$generation.dropFirst().sink { [weak self] _ in
            DispatchQueue.main.async { self?.relint() }
        }
    }

    private let scans: TerraformScanResults
    private var scanning: AnyCancellable?
    /// The shown plan's root's last Lint (TF-N2), and its findings joined
    /// to the plan's resources — by the address a scanner names, or by the
    /// line inside a resource's block.
    @Published package private(set) var lint: TerraformScan?
    @Published package private(set) var lintJoined = TerraformScanJoin.Joined()
    /// Whether that Lint is still going: what greys the plan view's Lint.
    @Published package private(set) var lintGoing = false
    /// Every row of the plan, whatever the filter and chips: what a
    /// finding's row is found among.
    private var allRows: [TerraformPlanRow] = []

    @Published package private(set) var run: TerraformPlanRun?
    /// The apply shown (6.4): its plan's, in place of the plan — or one
    /// followed again after a crash, with no plan of this session's.
    @Published package private(set) var apply: TerraformApplyRun?
    /// A root's state shown in the plan's place (2.4, stage 2c): until a
    /// plan or an apply is shown again. One that gives way while still
    /// going is stopped (`TerraformStateRead.stop`): nothing reads on for
    /// a view nobody has.
    @Published package private(set) var state: TerraformStateRead? {
        didSet { if let oldValue, oldValue !== state { oldValue.stop() } }
    }
    /// A root's `terraform test` shown in the plan's place (2.9, stage
    /// 2d): until a plan, an apply or the state is shown again.
    @Published package private(set) var test: TerraformTestRun?
    /// A root's `terraform query` shown in the plan's place (TF-N5):
    /// until a plan, an apply, the state or a test is shown again.
    @Published package private(set) var query: TerraformQueryRun?
    /// The session's Runs in the slot (TF-N3), over whatever it showed:
    /// until a run is shown again.
    @Published package private(set) var showsRuns = false
    @Published package var filter = "" { didSet { if filter != oldValue { regroup() } } }
    @Published package var chips: Set<TerraformPlanRows.Chip> = [] { didSet { if chips != oldValue { regroup() } } }
    /// How the rows are grouped (TF-G9): kept across plans, a choice of the list's.
    @Published package var grouping: TerraformPlanRows.Grouping = .section { didSet { if grouping != oldValue { regroup() } } }
    @Published package var expanded: Set<String> = []
    /// The row the keys act on (Section 7), by id.
    @Published package var selected: String?
    /// The changes pane's added lines by file, relative to the checkout:
    /// what is uncommitted and untracked, beside the run's own reading of
    /// the branch (`TerraformPlanRun.changedLines`).
    @Published package var changedLines: [String: Set<Int>] = [:] { didSet { if changedLines != oldValue { recause() } } }
    /// Where the root's variables and locals come from, read once a plan lands.
    @Published package private(set) var sources = TerraformCauseChain.Sources()
    /// The rows as the filter and chips leave them, in their groups' order.
    @Published package private(set) var rows: [TerraformPlanRow] = []
    /// The rows under their headers (`grouping`); one headless group by section.
    @Published package private(set) var groups: [TerraformPlanRows.Group] = []
    /// Each risky row's chain, by row id.
    @Published package private(set) var chains: [String: [TerraformCauseChain.Link]] = [:]
    /// Every risky change's chain over the whole plan, by address: what
    /// the filter's `line:` words and the changes pane's marks read (TF-G2).
    @Published package private(set) var causesByAddress: [String: [TerraformCauseChain.Link]] = [:]
    /// The other way (TF-G2): each line this branch changed that a chain
    /// ends at, by file and line, and the rows it leads to — the changes
    /// pane marks its hunks with them.
    @Published package private(set) var causedByLine: [String: [Int: [TerraformCauseChain.Caused]]] = [:]
    /// Asks the view for the filter field's focus (`/`).
    @Published package private(set) var filterFocus = 0
    /// Asks the list's key view for the keyboard: a row was pressed.
    @Published package private(set) var keyboard = 0
    /// The plan the shown one is set beside (TF-N1), and what differs:
    /// made off the main thread from the two masked models, memory only.
    @Published package private(set) var compared: TerraformPlanRun?
    @Published package private(set) var comparison: TerraformPlanDiff?
    private var watching: AnyCancellable?
    private var reading: Task<Void, Never>?
    private var comparing: Task<Void, Never>?
    /// The checkout's other roots that read this root's state (TF-N4),
    /// read once a plan lands: nil until then.
    @Published package private(set) var readers: (names: [String], capped: Bool)? {
        didSet { usedByCache = [:] }
    }
    private var readingRoots: Task<Void, Never>?
    /// The plan's deletes taken with a create for a rename (TF-N6), by
    /// both addresses; and the deletes a `removed` block could keep in
    /// the cloud, by address. Suggestions only: written on a press.
    @Published package private(set) var renames: [String: TerraformMovedBlocks.Pairing] = [:]
    @Published package private(set) var removable: [String: String] = [:]
    private var usedByCache: [String: TerraformUsedBy.Answer] = [:]

    package func show(_ run: TerraformPlanRun) {
        if showsRuns { showsRuns = false }
        if state != nil { state = nil }
        if test != nil { test = nil }
        if query != nil { query = nil }
        if apply !== run.apply { apply = run.apply }
        guard run !== self.run else { return }
        self.run = run
        compare(with: nil)
        readingRoots?.cancel()
        readers = nil
        filter = ""
        chips = []
        expanded = []
        selected = nil
        sources = TerraformCauseChain.Sources()
        rebuild()
        relint()
        // The run's phase moving on: the rows, and the sources once it planned.
        watching = run.$phase
            .removeDuplicates()
            .sink { [weak self, weak run] phase in
                guard let self, let run, phase == .planned || phase == .noChanges else { return }
                DispatchQueue.main.async {
                    guard self.run === run else { return }
                    self.rebuild()
                    self.readSources(of: run)
                    self.readReaders(of: run)
                }
            }
    }

    /// An apply in the slot: its plan's view becomes its progress.
    package func showApply(_ apply: TerraformApplyRun) {
        if showsRuns { showsRuns = false }
        state = nil
        test = nil
        query = nil
        self.apply = apply
        if let planRun = apply.planRun, planRun !== run { show(planRun) }
    }

    /// A root's state in the slot, over whatever plan it had.
    package func showState(_ read: TerraformStateRead) {
        if showsRuns { showsRuns = false }
        test = nil
        query = nil
        state = read
    }

    /// A test run in the slot, over whatever it had (2d).
    package func showTest(_ run: TerraformTestRun) {
        if showsRuns { showsRuns = false }
        state = nil
        query = nil
        test = run
    }

    /// A query in the slot, over whatever it had (TF-N5).
    package func showQuery(_ run: TerraformQueryRun) {
        if showsRuns { showsRuns = false }
        state = nil
        test = nil
        query = run
    }

    /// The slot closed: the state read shown stops if it is still going
    /// (it stays shown, to be read again).
    package func stopState() { state?.stop() }

    /// Runs (TF-N3): the session's runs in the slot.
    package func showRuns() { showsRuns = true }

    /// A row of Runs opened (↩): the plan, drift check, init, apply or test
    /// it names, while the session still holds it; false when it doesn't.
    @discardableResult
    package func open(_ row: TerraformRunRow, registry: TerraformRunRegistry = .shared, tests: TerraformTestResults = .shared) -> Bool {
        switch row.kind {
        case .plan, .destroyPlan, .drift, .initialize:
            guard let run = registry.run(id: row.id) else { return false }
            show(run)
        case .apply:
            guard let apply = registry.applies.first(where: { $0.id == row.id }) else { return false }
            showApply(apply)
        case .test:
            guard let test = tests.runs.first(where: { $0.id == row.id }) else { return false }
            showTest(test)
        case .unlock, .paneWrite:
            return false
        }
        return true
    }

    package func clear() {
        showsRuns = false
        state = nil
        test = nil
        query = nil
        run = nil
        apply = nil
        rows = []
        groups = []
        chains = [:]
        causesByAddress = [:]
        causedByLine = [:]
        selected = nil
        watching = nil
        reading?.cancel()
        relint()
    }

    // MARK: Lint (TF-N2)

    /// The shown plan's root's last Lint joined again: a scan started or
    /// ended, the plan or its sources changed.
    package func relint() {
        guard let run else {
            if lint != nil { lint = nil }
            if lintGoing { lintGoing = false }
            if lintJoined != TerraformScanJoin.Joined() { lintJoined = TerraformScanJoin.Joined() }
            return
        }
        let scan = scans.latest(checkout: run.checkout, root: run.card.path)
        if scan !== lint { lint = scan }
        if (scan?.isGoing ?? false) != lintGoing { lintGoing = scan?.isGoing ?? false }
        let joined = scan.map { TerraformScanJoin.join($0.findings, blocks: sources.blocks, ends: sources.blockEnds) } ?? TerraformScanJoin.Joined()
        if joined != lintJoined { lintJoined = joined }
    }

    /// A row's findings: its resource's, by its address without the index.
    package func findings(_ row: TerraformPlanRow) -> [TerraformFinding] {
        lintJoined.byAddress[TerraformScanJoin.bare(row.address)] ?? []
    }

    /// The plan's rows a finding belongs to, by their addresses — among
    /// all of them, whatever the filter shows.
    package func rows(of finding: TerraformFinding) -> [TerraformPlanRow] {
        guard let addresses = lintJoined.byFinding[finding.id] else { return [] }
        let wanted = Set(addresses)
        return allRows.filter { wanted.contains(TerraformScanJoin.bare($0.address)) }
    }

    /// A finding's row pressed: the filter and chips cleared, the first of
    /// its rows — the one its link names — selected and open.
    package func showRow(of finding: TerraformFinding) {
        guard let first = rows(of: finding).first else { return }
        if !filter.isEmpty { filter = "" }
        if !chips.isEmpty { chips = [] }
        guard let row = rows.first(where: { $0.address == first.address }) else { return }
        selected = row.id
        expanded.insert(row.id)
    }

    /// The shown plan's rows for ⌃⌘E (TF-G3): every row, whatever the
    /// filter and chips, a data source row only when it names one — at
    /// most `limit`, the plan's order.
    package func switcherRows(limit: Int = 2_000) -> [TerraformPlanRow] {
        Array(allRows.lazy.filter { $0.section != .reads || $0.count == 1 }.prefix(limit))
    }

    /// A row picked in ⌃⌘E (TF-G3): selected, and so scrolled to; the
    /// filter and chips cleared first when they hide it. False: the
    /// shown plan has no such row.
    @discardableResult
    package func select(row id: String) -> Bool {
        if !rows.contains(where: { $0.id == id }) {
            if !filter.isEmpty { filter = "" }
            if !chips.isEmpty { chips = [] }
        }
        guard rows.contains(where: { $0.id == id }) else { return false }
        if selected != id { selected = id }
        takeKeyboard()
        return true
    }

    /// What "changed in this branch" reads: the branch's lines since the
    /// merge base, and what the changes pane has uncommitted.
    package var effectiveChangedLines: [String: Set<Int>] { TerraformChangedLines.merged(run?.changedLines ?? [:], changedLines) }

    /// A row's cause chain (3.1): replace and delete rows.
    package func causes(_ row: TerraformPlanRow) -> [TerraformCauseChain.Link] { chains[row.id] ?? [] }

    /// The causes by address, said: Copy summary's, over the whole plan.
    package func causeTexts() -> [String: String] {
        guard let plan = run?.plan else { return [:] }
        return TerraformCauseChain.texts(plan: plan, sources: sources, changed: effectiveChangedLines)
    }

    /// The rows the lines `lines` of `file` lead to (TF-G2): the filter
    /// set to that `line:` word — seen and cleared as any filter is —, the
    /// chips off, the first row selected.
    package func showRows(causedBy file: String, lines: ClosedRange<Int>) {
        chips = []
        filter = TerraformCauseChain.LineQuery.word(file: file, lines: lines)
        selected = rows.first?.id
    }

    /// The block of `address` in the root's files: "Open block" (`o`).
    package func block(of address: String) -> TerraformCauseChain.Location? {
        let bare = address.replacingOccurrences(of: #"\[[^\]]*\]"#, with: "", options: .regularExpression)
        return sources.blocks[bare]
    }

    /// Sets the shown plan beside `other` — an older plan of its root and
    /// workspace, here or in another worktree — or stops comparing (nil).
    package func compare(with other: TerraformPlanRun?) {
        comparing?.cancel()
        comparing = nil
        compared = other
        comparison = nil
        guard let other, let older = other.plan, let newer = run?.plan else { return }
        let earlierFirst = other.started <= (run?.started ?? .distantFuture)
        comparing = Task { [weak self] in
            let diff = await Task.detached(priority: .userInitiated) {
                earlierFirst ? TerraformPlanDiff.between(older, newer) : TerraformPlanDiff.between(newer, older)
            }.value
            guard let self, !Task.isCancelled, self.compared === other else { return }
            self.comparison = diff
        }
    }

    /// The two plans' names as the diff says them: `main 14:02 → feature 14:20`.
    package func comparedNames() -> (older: String, newer: String)? {
        guard let other = compared, let run else { return nil }
        let pair = other.started <= run.started ? (other, run) : (run, other)
        return (Self.name(pair.0), Self.name(pair.1))
    }

    package static func name(_ run: TerraformPlanRun) -> String {
        let time = run.started.formatted(date: .omitted, time: .shortened)
        return "\(run.checkout.lastPathComponent) \(time)" + (run.commit.map { " @ \($0.prefix(7))" } ?? "")
    }

    package func toggle(_ row: TerraformPlanRow) {
        selected = row.id
        if expanded.contains(row.id) { expanded.remove(row.id) } else { expanded.insert(row.id) }
    }

    package func toggle(_ chip: TerraformPlanRows.Chip) {
        if chips.contains(chip) { chips.remove(chip) } else { chips.insert(chip) }
    }

    package func takeKeyboard() { keyboard += 1 }

    package var selectedRow: TerraformPlanRow? { selected.flatMap { id in rows.first { $0.id == id } } }

    /// The selection moved by `step` rows, kept inside the list.
    package func move(_ step: Int) {
        guard !rows.isEmpty else { return }
        let index = selected.flatMap { id in rows.firstIndex { $0.id == id } }
        let next = index.map { min(max($0 + step, 0), rows.count - 1) } ?? (step > 0 ? 0 : rows.count - 1)
        selected = rows[next].id
    }

    // MARK: Keys

    /// A key on the plan's list (Section 7): ↑ ↓ move, ↩ the detail, `o`
    /// open the block, `a` Ask Why, `/` the filter, `G` the next grouping,
    /// ⌫ discard the plan; ⌘C copies the address (`copyAddress`). False:
    /// not the plan's.
    package enum Key: Equatable, Sendable {
        case up, down, detail, open, askWhy, filter, group, discard, escape, apply, stop
    }

    /// A key down as the list reads it: arrows, Return and Delete by
    /// their codes, letters by what is typed. Pure.
    package nonisolated static func key(keyCode: UInt16, characters: String?) -> Key? {
        switch keyCode {
        case 126: return .up
        case 125: return .down
        case 36, 76: return .detail
        case 51, 117: return .discard
        case 53: return .escape
        default: break
        }
        switch characters {
        case "o": return .open
        case "a": return .askWhy
        case "/": return .filter
        case "G": return .group
        case "A": return .apply
        case ".": return .stop
        case "j": return .down
        case "k": return .up
        default: return nil
        }
    }

    package func press(_ key: Key, actions: TerraformPlanActions) -> Bool {
        if key == .stop, let apply, apply.isGoing {
            actions.stopApply(apply)
            return true
        }
        // A failed apply shown: Ask Why is about it, not its plan.
        if key == .askWhy, let apply, case .failed = apply.phase {
            actions.askWhyApply(apply)
            return true
        }
        guard let run else { return false }
        switch key {
        case .up: move(-1)
        case .down: move(1)
        case .escape:
            guard selected != nil else { return false }
            selected = nil
        case .detail:
            guard let row = selectedRow else { return false }
            toggle(row)
        case .open:
            guard let row = selectedRow, let location = block(of: row.address) else { return false }
            actions.open(run.checkout.appendingPathComponent(location.file), location.line)
        case .askWhy:
            guard case .failed = run.phase else { return false }
            actions.askWhy(run)
        case .filter:
            filterFocus += 1
        case .group:
            let all = TerraformPlanRows.Grouping.allCases
            grouping = all[((all.firstIndex(of: grouping) ?? 0) + 1) % all.count]
        case .discard:
            guard !run.isGoing, apply?.isGoing != true else { return false }
            actions.discard(run)
        case .apply:
            guard run.kind == .plan, run.record != nil, apply == nil else { return false }
            actions.apply(run)
        case .stop:
            guard let apply, apply.isGoing else { return false }
            actions.stopApply(apply)
        }
        return true
    }

    /// ⌘C on the list: the selected row's address.
    package func copyAddress() -> String? { selectedRow?.address }

    // MARK: Rows and chains

    /// The plan shown changed: its chains, then its rows.
    private func rebuild() {
        allRows = run?.plan.map { TerraformPlanRows.groups($0, filter: "", chips: [], grouping: .section).flatMap(\.rows) } ?? []
        computeCauses()
        computeRenames()
        regroup()
    }

    private func computeRenames() {
        guard let plan = run?.plan else {
            if !renames.isEmpty { renames = [:] }
            if !removable.isEmpty { removable = [:] }
            return
        }
        let pairs = TerraformMovedBlocks.pairs(plan)
        var renames: [String: TerraformMovedBlocks.Pairing] = [:]
        for pair in pairs {
            renames[pair.from] = pair
            renames[pair.to] = pair
        }
        if renames != self.renames { self.renames = renames }
        let removable = TerraformMovedBlocks.removable(plan, paired: pairs)
        if removable != self.removable { self.removable = removable }
    }

    /// A row's rename, when it is one side of a pairing (one resource, not ×N).
    package func rename(_ row: TerraformPlanRow) -> TerraformMovedBlocks.Pairing? {
        guard row.count == 1, row.section == .risky || row.section == .changes else { return nil }
        return renames[row.address]
    }

    /// Where Write a moved Block puts it: nil when the new block isn't
    /// found among the root's files (or its module's, through init).
    package func movedInsertion(_ row: TerraformPlanRow) -> TerraformMovedBlocks.Insertion? {
        rename(row).flatMap { TerraformMovedBlocks.movedInsertion($0, blocks: sources.blocks) }
    }

    /// Where Keep in the Cloud's `removed` block goes: a delete row whose block is gone.
    package func removedInsertion(_ row: TerraformPlanRow) -> TerraformMovedBlocks.Insertion? {
        guard row.count == 1, row.section == .risky, let run, let bare = removable[row.address] else { return nil }
        return TerraformMovedBlocks.removedInsertion(bare, root: run.card.path, blocks: sources.blocks)
    }

    /// The filter, the chips or the grouping changed: the rows again, the
    /// chains kept.
    private func regroup() {
        guard let plan = run?.plan else {
            if !rows.isEmpty { rows = [] }
            if !groups.isEmpty { groups = [] }
            if !chains.isEmpty { chains = [:] }
            return
        }
        var groups = TerraformPlanRows.groups(plan, filter: filter, chips: chips, grouping: grouping)
        let lines = TerraformPlanRows.Query(filter).lines
        if !lines.isEmpty {
            let causes = causesByAddress
            groups = groups.compactMap { group in
                var group = group
                group.rows = group.rows.filter { row in
                    row.members.contains { change in
                        guard let links = causes[change.address] else { return false }
                        return lines.allSatisfy { $0.matches(links) }
                    }
                }
                return group.rows.isEmpty ? nil : group
            }
        }
        self.groups = groups
        rows = groups.count == 1 ? groups[0].rows : groups.flatMap(\.rows)
        if let selected, !rows.contains(where: { $0.id == selected }) { self.selected = nil }
        rowChains()
    }

    /// The sources or the changed lines moved: the chains again, and the
    /// rows too when a `line:` word picks them by their chains.
    private func recause() {
        computeCauses()
        if TerraformPlanRows.Query(filter).lines.isEmpty { rowChains() } else { regroup() }
    }

    private func computeCauses() {
        guard let plan = run?.plan else {
            if !causesByAddress.isEmpty { causesByAddress = [:] }
            if !causedByLine.isEmpty { causedByLine = [:] }
            return
        }
        let causes = TerraformCauseChain.chains(plan: plan, sources: sources, changed: effectiveChangedLines)
        if causes != causesByAddress { causesByAddress = causes }
        let byLine = TerraformCauseChain.causedByChangedLines(plan: plan, chains: causes)
        if byLine != causedByLine { causedByLine = byLine }
    }

    private func rowChains() {
        var chains: [String: [TerraformCauseChain.Link]] = [:]
        for row in rows where row.section == .risky {
            guard let change = row.first, let links = causesByAddress[change.address] else { continue }
            chains[row.id] = links
        }
        if chains != self.chains { self.chains = chains }
    }

    /// The checkout's roots, listed as the panel lists them, for those whose
    /// `terraform_remote_state` reads this root's state (TF-N4): once a plan lands.
    private func readReaders(of run: TerraformPlanRun) {
        readingRoots?.cancel()
        readingRoots = Task { [weak self] in
            guard let read = await TerraformMCP.read(run.checkout) else { return }
            let roots = read.roots.map(TerraformUsedBy.Root.init(card:))
            let mine = TerraformUsedBy.Root(card: run.card)
            let names = await TerraformPanelModel.blocking { TerraformUsedBy.readers(of: mine, among: roots) }
            guard let self, !Task.isCancelled, self.run === run else { return }
            self.readers = (names, read.capped)
        }
    }

    /// What uses a risky row's resource (TF-N4): the plan's configuration,
    /// a state read of the last 15 minutes if one is at hand (never a read
    /// for this), the roots reading this state. Kept per address until the
    /// plan, the readers or the state read change.
    package func usedBy(_ row: TerraformPlanRow) -> TerraformUsedBy.Answer? {
        guard row.section == .risky, let run, let plan = run.plan else { return nil }
        let read = Self.recentState(of: run)
        let key = row.address + "\u{0}" + (read.map { "\($0.finished?.timeIntervalSince1970 ?? 0)" } ?? "")
        if let kept = usedByCache[key] { return kept }
        let answer = TerraformUsedBy.answer(
            row.address, plan: plan, state: read?.state, stateAge: read?.finished.map { "read " + TerraformPlanPaneModel.age(since: $0) },
            readers: readers?.names ?? [], readersCapped: readers?.capped ?? false)
        usedByCache[key] = answer
        return answer
    }

    /// The person's state read of `run`'s root and workspace in the last 15 minutes.
    package static func recentState(of run: TerraformPlanRun, now: Date = Date()) -> TerraformStateRead? {
        guard let read = TerraformStateReads.shared.latest(checkout: run.checkout, root: run.card.path, reader: .person), read.state != nil,
            read.card.workspace == run.workspace, let finished = read.finished, now.timeIntervalSince(finished) <= TerraformStateReads.agentMaxAge
        else { return nil }
        return read
    }

    package static func age(since date: Date, now: Date = Date()) -> String {
        let minutes = Int(max(0, now.timeIntervalSince(date)) / 60)
        return minutes < 1 ? "just now" : "\(minutes) min ago"
    }

    /// The root's `.tf` files and the var files the run loaded, read off
    /// the main thread, bounded (`TerraformConfigIndex`'s budget).
    private func readSources(of run: TerraformPlanRun) {
        let folder = run.card.folder
        let prefix = run.card.path.isEmpty ? "" : run.card.path + "/"
        let varFiles = run.autoVarFiles + run.varFiles
        reading?.cancel()
        reading = Task { [weak self] in
            let sources = await TerraformPanelModel.blocking { () -> TerraformCauseChain.Sources in
                Self.sources(folder: folder, prefix: prefix, varFiles: varFiles)
            }
            guard let self, !Task.isCancelled, self.run === run else { return }
            self.sources = sources
            self.recause()
            self.relint()
        }
    }

    /// The most module calls whose blocks are read for "Open block".
    package nonisolated static let maxModules = 64

    package nonisolated static func sources(folder: URL, prefix: String, varFiles: [String]) -> TerraformCauseChain.Sources {
        var budget = TerraformConfigIndex.byteLimit
        let config = moduleFiles(folder, prefix: prefix, budget: &budget)
        var vars: [(path: String, text: String)] = []
        for name in varFiles where TerraformCommands.isVarFile(name) {
            guard let data = TerraformRootFacts.smallFile(folder.appendingPathComponent(name), limit: 1 << 20) else { continue }
            vars.append((prefix + name, String(decoding: data, as: UTF8.self)))
        }
        var sources = TerraformCauseChain.Sources.make(config: config, varFiles: vars)
        // A module's own resources (2.2, "Open block"): through init's
        // `modules.json`, each call's folder — inside the checkout only
        // (a local `./modules/…`, or what init put under `.terraform`).
        // The checkout: the root's folder, up as many folders as its path has.
        var checkout = folder.standardizedFileURL
        for _ in prefix.split(separator: "/") { checkout.deleteLastPathComponent() }
        let base = checkout.standardizedFileURL.path
        guard let manifest = TerraformRootFacts.smallFile(folder.appendingPathComponent(".terraform/modules/modules.json"), limit: 4 << 20) else { return sources }
        for entry in TerraformModulesManifest.entries(from: manifest).prefix(maxModules) {
            let dir = (entry.dir.hasPrefix("/") ? URL(fileURLWithPath: entry.dir) : folder.appendingPathComponent(entry.dir)).standardizedFileURL
            guard dir.path.hasPrefix(base + "/") else { continue }
            let relative = String(dir.path.dropFirst(base.count + 1)) + "/"
            let made = TerraformCauseChain.Sources.make(config: moduleFiles(dir, prefix: relative, budget: &budget), varFiles: [])
            let module = TerraformModulesManifest.addressPrefix(entry.key)
            for (address, location) in made.blocks where sources.blocks[module + "." + address] == nil {
                sources.blocks[module + "." + address] = location
                sources.blockEnds[module + "." + address] = made.blockEnds[address]
            }
        }
        return sources
    }

    /// A folder's `.tf` files, within `budget` bytes in all.
    nonisolated private static func moduleFiles(_ folder: URL, prefix: String, budget: inout Int) -> [(path: String, text: String)] {
        let names = ((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []).sorted()
        var config: [(path: String, text: String)] = []
        for name in names.prefix(TerraformConfigIndex.fileLimit) where TerraformConfigIndex.isModuleFile(folder.appendingPathComponent(name)) {
            guard let data = TerraformRootFacts.smallFile(folder.appendingPathComponent(name), limit: TerraformConfigIndex.fileByteLimit),
                data.count <= budget
            else { continue }
            budget -= data.count
            config.append((prefix + name, String(decoding: data, as: UTF8.self)))
        }
        return config
    }

    /// The added lines of the diff's files: what "changed in this branch" reads.
    package static func addedLines(_ diffs: [String: DiffModel.FileDiff]) -> [String: Set<Int>] {
        var lines: [String: Set<Int>] = [:]
        for (path, diff) in diffs where TerraformRootGuess.isTerraformName((path as NSString).lastPathComponent) {
            let added = diff.lines.compactMap { $0.kind == .added ? $0.newNumber : nil }
            if !added.isEmpty { lines[path] = Set(added) }
        }
        return lines
    }
}

extension TerraformUsedBy.Root {
    /// A root card as `TerraformUsedBy.readers` sees it.
    package init(card: TerraformRootCard) {
        self.init(
            name: card.path.isEmpty ? "." : card.path, folder: card.folder.standardizedFileURL.path, backend: card.facts.backend,
            remoteStates: card.facts.config.remoteStates)
    }
}
