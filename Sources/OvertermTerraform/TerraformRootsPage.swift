import Combine
import Foundation

/// The Terraform page (TF-N9, analysis 6.1 and stage 3): every open
/// checkout's roots in one list — class, workspace, backend, the last
/// plan's and drift check's age, the applies going, the state worktrees
/// share — with the panel's verbs. The panel says one checkout; with an
/// agent in every worktree, "which apply is going where, which plans are
/// stale" had one answer per worktree. The checkouts are those the open
/// windows' tabs are in, never a walk of the disk; each is read as the
/// panel reads one (one bounded listing, the root files), only while the
/// page is on screen. Pure here; the reads are `TerraformRootsPageModel`'s.
package enum TerraformRootsPage {
    /// The most checkouts one read covers: the windows' first.
    package static let maxCheckouts = 16

    /// One open checkout, as read.
    package struct Checkout: Equatable, Sendable {
        package var url: URL
        package var name: String
        package var roots: [TerraformRootCard]
        /// Its listing hit the cap: roots past it unlisted.
        package var capped = false
        /// Not a repository Overterm can list.
        package var unlisted = false

        package init(url: URL, name: String? = nil, roots: [TerraformRootCard], capped: Bool = false, unlisted: Bool = false) {
            self.url = url
            self.name = name ?? url.lastPathComponent
            self.roots = roots
            self.capped = capped
            self.unlisted = unlisted
        }
    }

    /// What this session's runs say of a root: its last plan, its last
    /// drift check, an apply going.
    package struct RunFacts: Equatable, Sendable {
        package var text: String
        /// Stale (a plan) or found something (drift): said in the warning colour.
        package var warns = false
        package var why: String?

        package init(text: String, warns: Bool = false, why: String? = nil) {
            self.text = text
            self.warns = warns
            self.why = why
        }
    }

    /// Where the runs are looked up: the registry's, in the app; the tests' own.
    package struct Runs {
        package var plan: (URL, TerraformRootCard) -> RunFacts?
        package var drift: (URL, TerraformRootCard) -> RunFacts?
        package var apply: (URL, TerraformRootCard) -> RunFacts?

        package init(
            plan: @escaping (URL, TerraformRootCard) -> RunFacts? = { _, _ in nil }, drift: @escaping (URL, TerraformRootCard) -> RunFacts? = { _, _ in nil },
            apply: @escaping (URL, TerraformRootCard) -> RunFacts? = { _, _ in nil }
        ) {
            self.plan = plan
            self.drift = drift
            self.apply = apply
        }
    }

    /// A row's id: the checkout's path and the root's, never ambiguous.
    package static func id(checkout: URL, root: String) -> String { checkout.standardizedFileURL.path + "\u{0}" + root }

    /// Every root of every checkout, in the checkouts' order, each with
    /// the other checkouts whose root has its state identity (an apply in
    /// one changes what the other deploys).
    package static func rows(_ checkouts: [Checkout], runs: Runs) -> [TerraformRootsPageRow] {
        let shared = sharedState(checkouts)
        var rows: [TerraformRootsPageRow] = []
        for checkout in checkouts {
            for card in checkout.roots {
                let id = id(checkout: checkout.url, root: card.path)
                rows.append(
                    TerraformRootsPageRow(
                        id: id, checkout: checkout.url, checkoutName: checkout.name, card: card, sharedWith: shared[id] ?? [],
                        plan: runs.plan(checkout.url, card), drift: runs.drift(checkout.url, card), apply: runs.apply(checkout.url, card)))
            }
        }
        return rows
    }

    /// By row id, the other checkouts (by name, in the checkouts' order)
    /// whose root reads and writes the same state. A local backend's
    /// identity is its folder's file: two worktrees' never match.
    package static func sharedState(_ checkouts: [Checkout]) -> [String: [String]] {
        var holders: [TerraformStateIdentity: [(checkout: Int, id: String, name: String)]] = [:]
        for (index, checkout) in checkouts.enumerated() {
            for card in checkout.roots {
                guard let identity = card.identity else { continue }
                holders[identity, default: []].append((index, id(checkout: checkout.url, root: card.path), checkout.name))
            }
        }
        var shared: [String: [String]] = [:]
        for (_, list) in holders where Set(list.map(\.checkout)).count > 1 {
            for holder in list {
                var names: [String] = []
                for other in list.sorted(by: { $0.checkout < $1.checkout }) where other.checkout != holder.checkout && !names.contains(other.name) {
                    names.append(other.name)
                }
                shared[holder.id] = names
            }
        }
        return shared
    }

    /// The header's sentence: "3 checkouts · 7 roots · 2 production · 1
    /// apply going · 1 stale plan".
    package static func summary(checkouts: [Checkout], rows: [TerraformRootsPageRow]) -> String {
        var parts = [count(checkouts.count, "checkout"), count(rows.count, "root")]
        let production = rows.filter { $0.card.isProduction }.count
        if production > 0 { parts.append("\(production) production") }
        let applying = rows.filter { $0.apply != nil }.count
        if applying > 0 { parts.append(count(applying, "apply", plural: "applies") + " going") }
        let stale = rows.filter { $0.plan?.warns == true }.count
        if stale > 0 { parts.append(count(stale, "stale plan")) }
        let shared = rows.filter { !$0.sharedWith.isEmpty }.count
        if shared > 0 { parts.append(count(shared, "root") + " sharing state") }
        return parts.joined(separator: " · ")
    }

    private static func count(_ n: Int, _ word: String, plural: String? = nil) -> String {
        "\(n) " + (n == 1 ? word : plural ?? word + "s")
    }

    /// The rows a filter keeps: every word in the checkout, root, class,
    /// workspace or backend — `prod` keeps production roots and `envs/prod`.
    package static func filtered(_ rows: [TerraformRootsPageRow], by text: String) -> [TerraformRootsPageRow] {
        let words = text.lowercased().split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return rows }
        return rows.filter { row in
            let haystack = [row.checkoutName, row.card.name, row.card.path, row.card.rootClass.title, row.card.workspace, row.card.backendSummary]
                .joined(separator: " ").lowercased()
            return words.allSatisfy { haystack.contains($0) }
        }
    }

    /// The order a column's title asks; none keeps the checkouts' order,
    /// each checkout's roots as the panel lists them.
    package static func sorted(_ rows: [TerraformRootsPageRow], by sort: ResourceSort?) -> [TerraformRootsPageRow] {
        guard let sort else { return rows }
        switch sort.column {
        case "class": return sort.sorted(rows) { $0.card.rootClass }
        case "apply": return sort.sorted(rows) { $0.apply == nil ? 1 : 0 }
        case "plan": return sort.sorted(rows) { $0.plan.map { $0.warns ? 0 : 1 } ?? 2 }
        default: return sort.sorted(rows) { $0.cell(sort.column) }
        }
    }

    /// The columns, the panel's words.
    package static let columns: [ResourceColumn] = [
        ResourceColumn(id: "checkout", title: "Checkout", width: 140, minWidth: 70),
        ResourceColumn(id: "root", title: "Root", width: 150, minWidth: 70),
        ResourceColumn(id: "class", title: "Class", width: 84, minWidth: 60, help: "Production, remote or local, as the panel decides it"),
        ResourceColumn(id: "workspace", title: "Workspace", width: 90, minWidth: 50),
        ResourceColumn(id: "backend", title: "Backend", width: 190, minWidth: 70),
        ResourceColumn(id: "plan", title: "Last Plan", width: 150, minWidth: 70, help: "This session's last plan of the root here, its age; stale in orange"),
        ResourceColumn(id: "drift", title: "Drift", width: 150, minWidth: 60, help: "This session's last Check Drift of the root here"),
        ResourceColumn(id: "apply", title: "Apply", width: 110, minWidth: 50, help: "An apply going on the root here"),
        ResourceColumn(id: "shared", title: "Shares State With", width: 150, minWidth: 60, help: "Other open checkouts whose same root reads and writes this state"),
    ]
}

/// One root of one open checkout, as the page's list draws it.
package struct TerraformRootsPageRow: ResourceTableRow, Identifiable, Sendable {
    package var id: String
    package var checkout: URL
    package var checkoutName: String
    package var card: TerraformRootCard
    package var sharedWith: [String]
    package var plan: TerraformRootsPage.RunFacts?
    package var drift: TerraformRootsPage.RunFacts?
    package var apply: TerraformRootsPage.RunFacts?

    package var height: CGFloat { 26 }

    /// A column's text.
    package func cell(_ column: String) -> String {
        switch column {
        case "checkout": checkoutName
        case "root": card.name
        case "class": card.rootClass.title
        case "workspace": card.workspace
        case "backend": card.backendSummary
        case "plan": plan?.text ?? "—"
        case "drift": drift?.text ?? "—"
        case "apply": apply?.text ?? ""
        case "shared": sharedWith.joined(separator: ", ")
        default: ""
        }
    }

    /// What VoiceOver and the scenarios read.
    package var said: String {
        var parts = [checkoutName, card.name, card.rootClass.title, "workspace " + card.workspace, card.backendSummary]
        if let plan { parts.append("last plan " + plan.text) }
        if let drift { parts.append(drift.text) }
        if let apply { parts.append(apply.text) }
        if !sharedWith.isEmpty { parts.append("shares state with " + sharedWith.joined(separator: ", ")) }
        return parts.joined(separator: ", ")
    }
}

/// What the page's verbs do, as the window wires them: the panel's, on a
/// root of any open checkout.
@MainActor
package struct TerraformRootsPageActions {
    package var plan: (TerraformRootCard, URL) -> Void = { _, _ in }
    package var checkDrift: (TerraformRootCard, URL) -> Void = { _, _ in }
    package var initialize: (TerraformRootCard, URL) -> Void = { _, _ in }
    package var showState: (TerraformRootCard, URL) -> Void = { _, _ in }
    package var openTerminal: (TerraformRootCard) -> Void = { _ in }
    /// The checkout's tab selected, the rail on its Terraform panel at the root.
    package var showInPanel: (TerraformRootCard, URL) -> Void = { _, _ in }
    package var showPlan: (TerraformPlanRun) -> Void = { _ in }
    package var showApply: (TerraformApplyRun) -> Void = { _ in }
    package var copy: (String) -> Void = { _ in }

    package init() {}
}

/// The page's model, one a window: reads the open checkouts only while the
/// page is on screen in a window that shows (the sidebar's rule, CLAUDE.md);
/// hidden, nothing is read and a change waits for the next show. The runs'
/// columns come from `TerraformRunRegistry`, in memory — never a read.
@MainActor
package final class TerraformRootsPageModel: ObservableObject {
    package init() {}

    /// The open windows' checkouts, the window's own first (`TerminalWindowController`).
    package var openCheckouts: () -> [URL] = { [] }
    package var actions = TerraformRootsPageActions()

    /// On screen: the page shown, its window visible.
    @Published package var visible = false {
        didSet {
            guard visible != oldValue else { return }
            if visible {
                follow()
                readIfStale()
            } else {
                following = nil
            }
        }
    }

    @Published package private(set) var checkouts: [TerraformRootsPage.Checkout] = []
    @Published package private(set) var reading = false
    /// More checkouts open than one read covers.
    @Published package private(set) var cappedCheckouts = 0
    @Published package var selection: Set<String> = []
    @Published package var sort: ResourceSort?
    @Published package var filter = ""

    /// Checkouts listed: a scenario checks it doesn't move while hidden.
    package private(set) var reads = 0
    private var stale = true
    private var readFor: [String] = []
    private var task: Task<Void, Never>?
    private var following: AnyCancellable?

    /// The list now, from what was read and the runs held.
    package func rows(now: Date = Date()) -> [TerraformRootsPageRow] {
        let all = TerraformRootsPage.rows(checkouts, runs: Self.registryRuns(.shared, now: now))
        return TerraformRootsPage.sorted(TerraformRootsPage.filtered(all, by: filter), by: sort)
    }

    /// The registry's runs, as the panel's cards say them.
    package static func registryRuns(_ registry: TerraformRunRegistry, now: Date) -> TerraformRootsPage.Runs {
        TerraformRootsPage.Runs(
            plan: { checkout, card in
                guard let run = registry.latest(checkout: checkout, root: card.path) else { return nil }
                if run.isGoing { return .init(text: "planning…") }
                guard let plan = run.plan else { return .init(text: Self.ended(run.phase) + " · " + run.age(now: now), warns: true) }
                let stale = run.staleReason(registry, now: now)
                return .init(text: plan.counts.bar + " · " + run.age(now: now), warns: stale != nil, why: stale ?? plan.counts.sentence)
            },
            drift: { checkout, card in
                guard let run = registry.latest(checkout: checkout, root: card.path, drift: true) else { return nil }
                let line = run.driftLine(registry, now: now)
                return .init(text: line.text, warns: line.drifted || line.stale)
            },
            apply: { checkout, card in
                let path = checkout.standardizedFileURL.path
                guard let apply = registry.applies.last(where: { $0.isGoing && $0.marker.root == card.path && $0.marker.checkout == path }) else { return nil }
                return .init(text: "applying since " + TerraformPlanRun.clock(apply.started), warns: true)
            })
    }

    private static func ended(_ phase: TerraformPlanRun.Phase) -> String {
        switch phase {
        case .failed: "failed"
        case .refused: "refused"
        case .stopped: "stopped"
        case .tooLarge: "too large"
        default: "no plan"
        }
    }

    /// The run of a row: its last plan, its apply going.
    package func lastPlan(_ row: TerraformRootsPageRow) -> TerraformPlanRun? {
        TerraformRunRegistry.shared.latest(checkout: row.checkout, root: row.card.path)
    }

    package func goingApply(_ row: TerraformRootsPageRow) -> TerraformApplyRun? {
        let path = row.checkout.standardizedFileURL.path
        return TerraformRunRegistry.shared.applies.last { $0.isGoing && $0.marker.root == row.card.path && $0.marker.checkout == path }
    }

    /// The windows' tabs moved: read again when the set of checkouts did.
    package func checkoutsChanged() {
        guard visible else {
            stale = true
            return
        }
        if Self.keys(openCheckouts()) != readFor { read() }
    }

    /// A root file may have changed somewhere: read again on the next show.
    package func markStale() {
        stale = true
        if visible { read() }
    }

    /// Refresh: read now, shown.
    package func refresh() {
        guard visible else { return }
        read()
    }

    private func readIfStale() {
        if stale || Self.keys(openCheckouts()) != readFor { read() }
    }

    /// The registry's runs redraw the page while it shows, never read files.
    private func follow() {
        following = TerraformRunRegistry.shared.objectWillChange
            .sink { [weak self] _ in DispatchQueue.main.async { self?.objectWillChange.send() } }
    }

    private static func keys(_ urls: [URL]) -> [String] {
        var seen: Set<String> = []
        return urls.map { $0.standardizedFileURL.path }.filter { seen.insert($0).inserted }
    }

    private func read() {
        let keys = Self.keys(openCheckouts())
        let urls = keys.prefix(TerraformRootsPage.maxCheckouts).map { URL(fileURLWithPath: $0, isDirectory: true) }
        stale = false
        readFor = keys
        cappedCheckouts = max(0, keys.count - TerraformRootsPage.maxCheckouts)
        task?.cancel()
        reading = true
        let settings = TerraformClassSettings.current
        let identities = TerraformRootStore.shared.productionIdentities
        let shell = AppEnvironment.guardsTerraform ? [:] : (ShellEnvironment.known() ?? [:])
        // What was read before stays on screen until its checkout is read again.
        let kept = Dictionary(checkouts.map { ($0.url.standardizedFileURL.path, $0) }, uniquingKeysWith: { a, _ in a })
        checkouts = urls.compactMap { kept[$0.standardizedFileURL.path] }
        task = Task { [weak self] in
            var read: [TerraformRootsPage.Checkout] = []
            for url in urls {
                guard !Task.isCancelled else { return }
                let checkout: TerraformRootsPage.Checkout
                if let listing = await TerraformRootScan.list(url) {
                    let assembled = await TerraformPanelModel.blocking {
                        TerraformPanelModel.assemble(
                            checkout: url, listing: listing, worktrees: [], settings: settings, identities: identities, awsProfile: shell["AWS_PROFILE"],
                            changed: [])
                    }
                    checkout = TerraformRootsPage.Checkout(url: url, roots: assembled.roots, capped: listing.capped)
                    TerraformCheckouts.shared.record(url, hasRoots: !assembled.roots.isEmpty)
                    TerraformAgentGuards.shared.record(url, roots: assembled.roots, complete: !listing.capped, settings: settings, identities: identities)
                    TerraformRootStore.shared.rememberProduction(assembled.roots.flatMap(\.rememberedIdentities))
                } else {
                    checkout = TerraformRootsPage.Checkout(url: url, roots: [], unlisted: true)
                    TerraformCheckouts.shared.record(url, hasRoots: false)
                }
                guard let self, !Task.isCancelled else { return }
                self.reads += 1
                read.append(checkout)
                // Each as it lands, the rest as they were.
                let done = Set(read.map { $0.url.standardizedFileURL.path })
                self.checkouts = read + urls.dropFirst(read.count).compactMap { kept[$0.standardizedFileURL.path] }.filter { !done.contains($0.url.standardizedFileURL.path) }
            }
            guard let self, !Task.isCancelled else { return }
            self.checkouts = read
            self.reading = false
        }
    }

    /// The page closed (its ✕) or its window is going: nothing kept going.
    package func close() {
        task?.cancel()
        reading = false
        visible = false
        stale = true
    }

    // MARK: Verbs

    /// A row's verbs: the panel's, on the root of its own checkout.
    package func verbs(for ids: Set<String>) -> [ResourceVerb] {
        let rows = rows().filter { ids.contains($0.id) }
        guard rows.count == 1, let row = rows.first else { return [] }
        let card = row.card
        let checkout = row.checkout
        let actions = actions
        var verbs: [ResourceVerb] = [
            ResourceVerb(title: "Show in Panel", label: "Panel", symbol: "sidebar.left", place: .button, key: "↩") { actions.showInPanel(card, checkout) },
            ResourceVerb(title: "Plan", symbol: "list.bullet.rectangle", place: .button, key: "p") { actions.plan(card, checkout) },
            ResourceVerb(title: "Check Drift", label: "Drift", symbol: "arrow.triangle.2.circlepath", place: .button, key: "d") {
                actions.checkDrift(card, checkout)
            },
            ResourceVerb(title: "Init…", symbol: "arrow.down.circle", key: "i") { actions.initialize(card, checkout) },
            ResourceVerb(title: "State", symbol: "tablecells", key: "s") { actions.showState(card, checkout) },
            ResourceVerb(title: "Terminal in This Root", label: "Terminal", symbol: "terminal", key: "t") { actions.openTerminal(card) },
        ]
        if let run = lastPlan(row), run.plan != nil || run.isGoing {
            verbs.append(ResourceVerb(title: "Show Last Plan", symbol: "doc.text.magnifyingglass", group: 1) { actions.showPlan(run) })
        }
        if let apply = goingApply(row) {
            verbs.append(ResourceVerb(title: "Show Apply", symbol: "play.circle", group: 1) { actions.showApply(apply) })
        }
        verbs.append(ResourceVerb(title: "Copy Root's Folder", symbol: "doc.on.doc", group: 2) { actions.copy(card.folder.path) })
        return verbs
    }

    /// A key on the list: the selected root's verb.
    package func press(_ characters: String) -> Bool {
        let verbs = verbs(for: selection)
        guard !verbs.isEmpty else { return false }
        let key = characters == "\r" ? "↩" : characters
        guard let verb = verbs.first(where: { $0.key == key }) else { return false }
        verb.perform()
        return true
    }
}
