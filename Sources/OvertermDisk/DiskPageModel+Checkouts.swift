import Foundation

/// Checkouts (docs/design/disk/analysis.md, 6.5, Signalbox's Projects):
/// every checkout Overterm knows, wanted of the census only while the
/// section shows, each read as the checkout it is — classed — and a
/// checkout inside another (a worktree under `.worktrees/`) left out of
/// the outer one's figures, counted on its own row. Nothing removes here
/// but Remove Worktree…, the window's own removal.
extension DiskPageModel {
    /// The known checkouts asked of the windows again, then wanted — each
    /// path as the census keys it (`DiskCensus.standard`: a real path
    /// under /private/var is said without /private), so a row, its
    /// reading and the scope's checkout compare equal.
    func refreshKnown() {
        actions.knownCheckouts { [weak self] listed in
            guard let self, self.isShown, self.section == .checkouts || self.section == .grew else { return }
            let known = listed.map { checkout in
                var checkout = checkout
                checkout.path = DiskCensus.standard(checkout.path)
                checkout.repository = DiskCensus.standard(checkout.repository)
                return checkout
            }
            self.knownRead = true
            if self.known != known { self.known = known }
            self.wantCheckouts()
        }
    }

    /// The checkouts in scope — What Grew's, every one: it is the Mac's —,
    /// each wanted of the census; the rest given back.
    func wantCheckouts() {
        guard isShown, section == .checkouts || section == .grew else { return unwantCheckouts() }
        let paths = Set((section == .grew ? known : inScope).map(\.path))
        for path in wantedCheckouts.subtracting(paths) { census.unwant(checkoutsOwner, root: path) }
        for path in paths.subtracting(wantedCheckouts) { census.want(path, as: .checkout(top: path), owner: checkoutsOwner) }
        wantedCheckouts = paths
        readingsChanged(census.readings)
        // Before this launch's reading, the last launch's, said with its age.
        readKept()
        showKept()
    }

    /// Hidden, or another section: nothing of Checkouts is wanted.
    func unwantCheckouts() {
        guard !wantedCheckouts.isEmpty else { return }
        census.unwant(checkoutsOwner)
        wantedCheckouts = []
    }

    /// The known checkouts the scope keeps: all at the Mac's, else the one.
    var inScope: [DiskKnownCheckout] {
        guard scope != .mac else { return known }
        guard let path = scopeCheckout else { return [] }
        return known.filter { $0.path == path }
    }

    /// The census published: figures for what changed, made off the main
    /// thread where a checkout holds another (its report made again
    /// without it). `readings`: the emitted value.
    func readingsChanged(_ readings: [String: DiskCensus.Reading]) {
        guard !wantedCheckouts.isEmpty else { return }
        let all = known.map(\.path)
        for path in wantedCheckouts {
            guard let reading = readings[path], let report = reading.report else { continue }
            let nested = all.filter { $0 != path && DiskPaths.isInside($0, path) }.sorted()
            if let made = figuresMade[path], made.at == reading.at, made.nested == nested, figures[path]?.stale == reading.stale { continue }
            figuresMade[path] = (reading.at, nested)
            guard !nested.isEmpty else {
                var made = DiskCheckoutFigures(reading.result, report: report, files: reading.result.root.fileCount, stale: reading.stale, nested: 0)
                made.wholeSize = report.total
                made.wholeFrees = report.frees
                figures[path] = made
                continue
            }
            let result = reading.result
            let classes = reading.classes
            let stale = reading.stale
            let at = reading.at
            let model = self
            DiskQueues.measure.async { @Sendable in
                let tracked = classes.tracked
                let own = DiskClassReport(result, classes: classes.byPath, tracksInside: { tracked.contains($0) }, excluding: Set(nested))
                let files = result.root.fileCount - nested.compactMap { result.root.folder(at: $0)?.fileCount }.reduce(0, +)
                var made = DiskCheckoutFigures(result, report: own, files: files, stale: stale, nested: nested.count)
                made.wholeSize = report.total
                made.wholeFrees = report.frees
                made.covers = Set(nested)
                DispatchQueue.main.async { @Sendable in
                    MainActor.assumeIsolated {
                        guard model.figuresMade[path]?.at == at else { return }
                        model.figures[path] = made
                    }
                }
            }
        }
    }

    /// Checkouts' rows as shown: grouped, filtered and sorted (`DiskCheckouts`).
    func checkoutRows(filter: DiskFilter) -> [DiskCheckoutRow] {
        DiskCheckouts.rows(
            inScope, figures: figures, reading: readingCheckouts, grouping: scope == .mac ? grouping : .flat, folded: folded, filter: filter, sort: checkoutSort)
    }

    /// ↩ on a group, ← → too: folded or unfolded.
    func toggleFold(_ id: String) {
        if folded.contains(id) { folded.remove(id) } else { folded.insert(id) }
    }

    /// ← → on a row (`ResourceTable.fold`): a group folded or unfolded.
    package func fold(_ id: String, open: Bool) -> Bool {
        guard section == .checkouts else { return section == .folders && treemapStep(from: id, right: open) }
        let group = id.hasPrefix("group:") ? id : groupOf(id)
        guard let group else { return false }
        if open, folded.contains(group) {
            folded.remove(group)
            return true
        }
        if !open, !folded.contains(group) {
            folded.insert(group)
            selection = [group]
            return true
        }
        return false
    }

    /// The group a checkout's row is under, by the rows shown.
    func groupOf(_ id: String) -> String? {
        var group: String?
        for row in checkoutRows(filter: DiskFilter(filter(.checkouts))) {
            if row.kind == .group { group = row.id }
            if row.id == id { return row.kind == .group ? nil : group }
        }
        return nil
    }

    /// A checkout's verbs (6.7): Open in Folders, Show in Files, Reveal,
    /// Go to Tab, Copy Path, Measure Again, Remove Worktree… — the window's
    /// own removal, greyed with why where it won't go.
    func checkoutVerbs(_ row: DiskCheckoutRow) -> [ResourceVerb] {
        guard row.kind == .checkout, let checkout = row.checkout else {
            let id = row.id
            return [
                ResourceVerb(
                    title: row.folded ? "Unfold" : "Fold", symbol: "chevron.down", place: .button, key: DiskKey.open.key, group: 0,
                    perform: { [weak self] in self?.toggleFold(id) })
            ]
        }
        let path = checkout.path
        return [
            ResourceVerb(title: "Open in Folders", symbol: "folder", place: .button, key: DiskKey.open.key, group: 0, perform: { [weak self] in self?.show(path) }),
            ResourceVerb(
                title: "Go to Tab", symbol: "arrow.right.square", place: .button, key: DiskKey.goTo.key,
                unavailable: checkout.tabs.isEmpty ? "No tab is in “\(checkout.name)”" : nil, group: 0,
                perform: { [weak self] in
                    guard let self, !self.actions.goToTab(path) else { return }
                    self.refuse("No tab is in “\(checkout.name)” now")
                }),
            ResourceVerb(title: "Show in Files", symbol: "sidebar.left", key: DiskKey.reveal.key, group: 0, perform: { [weak self] in self?.actions.showInFiles(path) }),
            ResourceVerb(title: "Reveal in Finder", symbol: "magnifyingglass", key: "⌥o", group: 0, perform: { [weak self] in self?.actions.reveal(path) }),
            ResourceVerb(title: "Copy Path", symbol: "doc.on.doc", group: 1, perform: { [weak self] in self?.actions.copy(path) }),
            ResourceVerb(
                title: "Measure Again", symbol: "arrow.clockwise", key: DiskKey.measure.key, unavailable: row.reading ? "Still reading" : nil, group: 1,
                perform: { [weak self] in self?.census.refresh(path, as: .checkout(top: path)) }),
            ResourceVerb(
                title: "Remove Worktree…", symbol: "trash", place: .remove, key: DiskKey.trash.key, unavailable: Self.removeRefusal(checkout), group: 2,
                perform: { [weak self] in self?.actions.removeWorktree(path) }),
        ]
    }

    /// Why Remove Worktree… isn't offered: the window's own removal
    /// refuses the same, and says so there too. Pure.
    package nonisolated static func removeRefusal(_ checkout: DiskKnownCheckout) -> String? {
        if checkout.isMain { return "“\(checkout.name)” is its repository's main checkout: Remove Worktree… is for its worktrees" }
        if !checkout.tabs.isEmpty { return "Close its tab\(checkout.tabs.count == 1 ? "" : "s") first: \(checkout.tabs.count) open in “\(checkout.name)”" }
        if !checkout.removable { return "No window shows “\(checkout.repositoryName)”: remove it from a window of that repository" }
        return nil
    }
}

/// Where Show in Disk goes (6.12): a tab's checkout at the Tab rung, a
/// checkout at its own, a folder in Folders, a tool's row, the volume.
package enum DiskLink: Equatable, Sendable {
    /// A tab, by its checkout (nil: the tab isn't in one).
    case tab(checkout: String?)
    case checkout(String)
    case folder(String)
    /// A Tools row by its id (`DiskCaches`' or `source:<feature>:<row>`).
    case tool(String)
    case volume
}

extension DiskPageModel {
    /// The page at `link`: its section, scope and selection.
    package func show(_ link: DiskLink) {
        keySaid = nil
        switch link {
        case .tab(let checkout):
            scope(to: checkout, followingTab: true)
            section = .checkouts
            if let checkout { selection = ["checkout:" + DiskCensus.standard(checkout)] }
        case .checkout(let path):
            let path = DiskCensus.standard(path)
            scope(to: path, followingTab: false)
            section = .checkouts
            selection = ["checkout:" + path]
        case .folder(let path):
            show(path)
        case .tool(let id):
            section = .tools
            selection = ["cache:" + id]
        case .volume:
            section = .volume
        }
    }
}
