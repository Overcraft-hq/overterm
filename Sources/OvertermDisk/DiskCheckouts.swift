import Foundation

/// A checkout Overterm knows (docs/design/disk/analysis.md, 6.5, Checkouts):
/// every window's tabs' checkouts and every worktree their repositories
/// list — nothing found by walking. What the window says of it; its sizes
/// are the census's.
package struct DiskKnownCheckout: Equatable, Sendable, Identifiable {
    /// Its real path, standardized.
    package var path: String
    /// Its repository's main worktree: what groups it.
    package var repository: String
    package var branch: String?
    package var isMain: Bool
    /// The titles of the tabs in it, every window's.
    package var tabs: [String] = []
    /// The tab groups those tabs are in.
    package var tabGroups: [String] = []
    /// Why its branch counts as merged (Clean Up Merged's reasons); nil: not.
    package var merged: String?
    /// The agent that made it or works in it: "Claude".
    package var agent: String?
    /// Something works in one of its tabs now.
    package var running = false
    /// A window holds it as a removable worktree (Remove Worktree…).
    package var removable = false

    package var id: String { path }

    package init(
        path: String, repository: String, branch: String? = nil, isMain: Bool, tabs: [String] = [], tabGroups: [String] = [], merged: String? = nil,
        agent: String? = nil, running: Bool = false, removable: Bool = false
    ) {
        self.path = path
        self.repository = repository
        self.branch = branch
        self.isMain = isMain
        self.tabs = tabs
        self.tabGroups = tabGroups
        self.merged = merged
        self.agent = agent
        self.running = running
        self.removable = removable
    }

    /// Its name in the list: the branch, else the folder's.
    package var name: String { branch ?? (path as NSString).lastPathComponent }

    /// The repository's name: its main worktree's folder.
    package var repositoryName: String { (repository as NSString).lastPathComponent }

    /// The agent a path says made it: Claude Code's `.claude/worktrees/…`.
    package static func agent(byPath path: String) -> String? {
        path.contains("/.claude/worktrees/") ? "Claude" : nil
    }
}

/// A checkout's figures from the census's reading: its own, another known
/// checkout inside it left out (`DiskClassReport`'s `excluding`).
package struct DiskCheckoutFigures: Equatable, Sendable {
    package var size: Int64
    /// What removing it frees; nil: not known (partial, a table cut, a
    /// checkout inside it).
    package var frees: Int64?
    package var partial: Bool
    package var build: Int64
    package var dependencies: Int64
    package var cache: Int64
    package var source: Int64
    package var other: Int64
    package var files: Int
    /// The newest modification under it.
    package var used: Date?
    /// The reading is older than what changed since.
    package var stale = false
    /// Known checkouts inside it, counted on their own rows.
    package var nested = 0
    /// With them: its reading whole — Size and Frees of the union of it
    /// and the checkouts inside it (`covers`), for its repository's row.
    package var wholeSize: Int64?
    package var wholeFrees: Int64?
    package var covers: Set<String> = []
    /// Not this launch's reading: the one kept from an earlier launch, read
    /// then (`DiskKept`), shown until the census reads it again.
    package var kept: Date?

    package init(
        size: Int64, frees: Int64?, partial: Bool, build: Int64 = 0, dependencies: Int64 = 0, cache: Int64 = 0, source: Int64 = 0, other: Int64 = 0,
        files: Int = 0, used: Date? = nil, stale: Bool = false, nested: Int = 0
    ) {
        self.size = size
        self.frees = frees
        self.partial = partial
        self.build = build
        self.dependencies = dependencies
        self.cache = cache
        self.source = source
        self.other = other
        self.files = files
        self.used = used
        self.stale = stale
        self.nested = nested
    }

    /// From a reading's report, `excluding` the known checkouts inside it.
    package init(_ result: DiskScanResult, report: DiskClassReport, files: Int, stale: Bool, nested: Int) {
        self.init(
            size: report.total, frees: report.frees, partial: report.partial, build: report.bytes(of: .build), dependencies: report.bytes(of: .dependencies),
            cache: report.bytes(of: .cache), source: report.bytes(of: .source), other: report.bytes(of: .notRecognised), files: files,
            used: result.root.newest > 0 ? Date(timeIntervalSince1970: result.root.newest) : nil, stale: stale, nested: nested)
    }

    /// Shared: what of its size removing it doesn't give back.
    package var shared: Int64? { frees.map { max(0, size - $0) } }

    /// Build output, dependencies and caches: what comes back by itself.
    package var regenerable: Int64 { build + dependencies + cache }

    /// The classes it holds, by `class:`'s names.
    package var classes: Set<String> {
        var names: Set<String> = []
        if build > 0 { names.insert(DiskClass.build.rawValue) }
        if dependencies > 0 { names.insert(DiskClass.dependencies.rawValue) }
        if cache > 0 { names.insert(DiskClass.cache.rawValue) }
        if source > 0 { names.insert(DiskClass.source.rawValue) }
        if other > 0 { names.insert(DiskClass.notRecognised.rawValue) }
        return names
    }
}

/// `G` on Checkouts (6.5).
package enum DiskCheckoutGrouping: String, CaseIterable, Sendable {
    case repository, diskClass, tabGroup, flat

    package var title: String {
        switch self {
        case .repository: "By repository"
        case .diskClass: "By class"
        case .tabGroup: "By tab group"
        case .flat: "Flat"
        }
    }

    package var next: DiskCheckoutGrouping {
        let all = Self.allCases
        return all[(all.firstIndex(of: self)! + 1) % all.count]
    }
}

/// A row of Checkouts: a group's, or a checkout's.
package struct DiskCheckoutRow: Equatable, Sendable {
    package enum Kind: Equatable, Sendable { case group, checkout }

    package var id: String
    package var kind: Kind
    package var name: String
    /// The checkout's path; a group's: its key.
    package var path: String
    package var checkout: DiskKnownCheckout?
    /// Nil: not read yet.
    package var figures: DiskCheckoutFigures?
    /// Being read now.
    package var reading = false
    /// A group's members, and whether it is folded.
    package var count = 0
    package var folded = false
    /// A group's words beside its name: "Build output — 61 GB in 9 checkouts".
    package var summary: String?

    package init(
        id: String, kind: Kind, name: String, path: String, checkout: DiskKnownCheckout? = nil, figures: DiskCheckoutFigures? = nil, reading: Bool = false,
        count: Int = 0, folded: Bool = false, summary: String? = nil
    ) {
        self.id = id
        self.kind = kind
        self.name = name
        self.path = path
        self.checkout = checkout
        self.figures = figures
        self.reading = reading
        self.count = count
        self.folded = folded
        self.summary = summary
    }

    /// The Where column (6.5): its tab's title, "merged", "no tab", the
    /// agent's name; the dot when something runs is drawn beside it.
    package var whereText: String {
        guard let checkout else { return "" }
        var parts: [String] = []
        if let tab = checkout.tabs.first { parts.append("“\(tab)”" + (checkout.tabs.count > 1 ? " +\(checkout.tabs.count - 1)" : "")) } else { parts.append("no tab") }
        if checkout.merged != nil { parts.append("merged") }
        if let agent = checkout.agent { parts.append("agent: \(agent)") }
        return parts.joined(separator: " · ")
    }
}

/// Checkouts' rows from what is known and what the census read (6.5).
/// Pure.
package enum DiskCheckouts {
    /// A checkout with no tab and no change in this many days is idle:
    /// said, never acted on (Signalbox's rule, as a filter).
    package static let idleDays = 30

    /// What `is:` and the rest read of a checkout.
    package static func subject(_ checkout: DiskKnownCheckout, _ figures: DiskCheckoutFigures?, now: Date) -> DiskFilter.Subject {
        var flags: Set<String> = []
        if isIdle(checkout, figures, now: now) { flags.insert("idle") }
        if checkout.merged != nil { flags.insert("merged") }
        if checkout.running { flags.insert("running") }
        if let figures {
            if let shared = figures.shared, shared > max(figures.size / 20, 0), shared > 0 { flags.insert("shared") }
            if figures.regenerable > 0 { flags.insert("regenerable") }
            if figures.stale { flags.insert("stale") }
            if figures.partial { flags.insert("partial") }
        }
        return DiskFilter.Subject(
            name: checkout.name + " " + checkout.repositoryName, path: checkout.path, flags: flags, classes: figures?.classes ?? [], size: figures?.size)
    }

    /// No tab, and nothing under it changed in `idleDays`.
    package static func isIdle(_ checkout: DiskKnownCheckout, _ figures: DiskCheckoutFigures?, now: Date) -> Bool {
        guard checkout.tabs.isEmpty, let used = figures?.used else { return false }
        return now.timeIntervalSince(used) > Double(idleDays) * 86_400
    }

    /// The key a sort reads; nil sorts last either way.
    static func key(_ row: DiskCheckoutRow, _ column: String) -> Double? {
        switch column {
        case "frees": row.figures.map { Double($0.frees ?? $0.size) }
        case "build": row.figures.map { Double($0.build) }
        case "deps": row.figures.map { Double($0.dependencies) }
        case "used": row.figures?.used?.timeIntervalSince1970
        case "files": row.figures.map { Double($0.files) }
        default: row.figures.map { Double($0.size) }
        }
    }

    static func sorted(_ rows: [DiskCheckoutRow], by sort: ResourceSort) -> [DiskCheckoutRow] {
        switch sort.column {
        case "name", "where", "path": sort.sorted(rows) { $0.name.lowercased() }
        default: sort.sorted(rows) { key($0, sort.column) }
        }
    }

    /// The rows: grouped by `grouping` (each group's own row, then its
    /// members unless folded), filtered and sorted. `figures` by path.
    package static func rows(
        _ known: [DiskKnownCheckout], figures: [String: DiskCheckoutFigures], reading: Set<String>, grouping: DiskCheckoutGrouping, folded: Set<String>,
        filter: DiskFilter, sort: ResourceSort, now: Date = Date()
    ) -> [DiskCheckoutRow] {
        let shown = known.filter { filter.matches(subject($0, figures[$0.path], now: now)) }
        func row(_ checkout: DiskKnownCheckout, id: String? = nil) -> DiskCheckoutRow {
            DiskCheckoutRow(
                id: id ?? "checkout:" + checkout.path, kind: .checkout, name: checkout.name, path: checkout.path, checkout: checkout,
                figures: figures[checkout.path], reading: reading.contains(checkout.path))
        }
        guard grouping != .flat else { return sorted(shown.map { row($0) }, by: sort) }
        var groups: [(key: String, name: String, members: [DiskCheckoutRow], summary: String?)] = []
        switch grouping {
        case .repository:
            let byRepository = Dictionary(grouping: shown, by: \.repository)
            for (repository, members) in byRepository {
                groups.append((repository, (repository as NSString).lastPathComponent, members.map { row($0) }, nil))
            }
        case .diskClass:
            let classes: [(DiskClass, KeyPath<DiskCheckoutFigures, Int64>)] = [
                (.build, \.build), (.dependencies, \.dependencies), (.cache, \.cache), (.source, \.source), (.notRecognised, \.other),
            ]
            for (diskClass, bytes) in classes {
                let members = shown.filter { (figures[$0.path]?[keyPath: bytes] ?? 0) > 0 }
                guard !members.isEmpty else { continue }
                let total = members.reduce(Int64(0)) { $0 + (figures[$1.path]?[keyPath: bytes] ?? 0) }
                let title = diskClass == .notRecognised ? "Other" : diskClass == .source ? "Source and git" : diskClass.title
                let summary = "\(title) — \(DiskBytes.text(total)) in \(members.count) checkout\(members.count == 1 ? "" : "s")"
                groups.append(("class:" + diskClass.rawValue, title, members.map { row($0, id: "class:\(diskClass.rawValue):" + $0.path) }, summary))
            }
        case .tabGroup:
            var byGroup: [String: [DiskKnownCheckout]] = [:]
            for checkout in shown {
                let names = checkout.tabGroups.isEmpty ? [""] : checkout.tabGroups
                for name in Set(names) { byGroup[name, default: []].append(checkout) }
            }
            for (name, members) in byGroup {
                let key = "tabGroup:" + name
                groups.append((key, name.isEmpty ? "In no tab group" : name, members.map { row($0, id: key + ":" + $0.path) }, nil))
            }
        case .flat: break
        }
        var headers: [(DiskCheckoutRow, [DiskCheckoutRow])] = groups.map { group in
            let members = sorted(group.members, by: sort)
            var header = DiskCheckoutRow(
                id: "group:" + group.key, kind: .group, name: group.name, path: group.key, figures: Self.together(members.map(\.path), figures: figures),
                reading: members.contains(where: \.reading), count: members.count, folded: folded.contains("group:" + group.key), summary: group.summary)
            if grouping == .diskClass { header.figures = nil }
            return (header, members)
        }
        // Groups by the same key as their members, largest first by default;
        // by name when the sort is by name.
        headers = headers.sorted { a, b in
            if sort.column == "name" { return sort.ascending ? a.0.name.lowercased() < b.0.name.lowercased() : a.0.name.lowercased() > b.0.name.lowercased() }
            let x = a.0.figures.map { Double($0.frees ?? $0.size) } ?? a.1.compactMap { key($0, sort.column) }.max() ?? -1
            let y = b.0.figures.map { Double($0.frees ?? $0.size) } ?? b.1.compactMap { key($0, sort.column) }.max() ?? -1
            return x == y ? a.0.name < b.0.name : (sort.ascending ? x < y : x > y)
        }
        return ResourceGrouping.rows(headers, collapsed: folded, id: { $0.0.id }, header: { $0.0 }, members: { $0.1 })
    }

    /// A repository's figures over its checkouts: sizes added (each
    /// checkout's own, the ones inside another left out of it); Frees only
    /// where one reading covers them all — the main checkout holding its
    /// worktrees — else not said: Frees of a union is never a sum of
    /// Frees (CLAUDE.md, one disk census).
    static func together(_ paths: [String], figures: [String: DiskCheckoutFigures]) -> DiskCheckoutFigures? {
        let read = paths.compactMap { figures[$0] }
        guard !read.isEmpty else { return nil }
        var total = DiskCheckoutFigures(size: 0, frees: nil, partial: read.count < paths.count || read.contains(where: \.partial))
        for figure in read {
            total.size += figure.size
            total.build += figure.build
            total.dependencies += figure.dependencies
            total.cache += figure.cache
            total.source += figure.source
            total.other += figure.other
            total.files += figure.files
            total.used = [total.used, figure.used].compactMap { $0 }.max()
            total.stale = total.stale || figure.stale
            total.kept = [total.kept, figure.kept].compactMap { $0 }.min()
        }
        if read.count == 1, paths.count == 1 { total.frees = read[0].frees }
        // One reading holds every other: its whole tree is the union.
        for (path, figure) in zip(paths, paths.map { figures[$0] }) {
            guard let figure, let whole = figure.wholeSize, Set(paths).subtracting([path]).isSubset(of: figure.covers) else { continue }
            total.size = whole
            total.frees = total.partial ? nil : figure.wholeFrees
        }
        return total
    }
}
