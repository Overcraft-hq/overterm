import Foundation

/// Move to Trash by rule (docs/design/disk/analysis.md, stage 3; 6.6–6.8):
/// a checkout's Build output and Dependencies, a folder a rule names, one
/// at a time (⌫) or ticked (`x`) and reviewed together — every row with its
/// checkout, class, Size and Frees, the total's Frees over their union.
/// What runs in a row, mounts it or writes its checkout's state is read for
/// the selection (`actions.live`) and greys the verb with the names; the
/// window reads it all again at the question and at the press, and
/// `DiskReclaim` the class, git and the identity. Not recognised rows are
/// never ticked: they go one at a time.
extension DiskPageModel {
    /// The selection's folders inside a checkout: what runs in them, read
    /// off the main thread by the window, the verbs greyed until it is.
    func readLive(_ ids: Set<String>? = nil) {
        guard section == .folders, let context = trashContext() else { return }
        var paths: [String: String] = [:]
        for row in items() where (ids ?? selection).contains(row.id) && row.kind == .folder && !liveAsked.contains(row.path) {
            guard let checkout = knownCheckout(row.path, in: context), standingRefusal(row) == nil else { continue }
            paths[row.path] = checkout
        }
        guard !paths.isEmpty else { return }
        liveAsked.formUnion(paths.keys)
        actions.live(paths) { [weak self] facts in
            guard let self else { return }
            for path in paths.keys {
                self.liveAsked.remove(path)
                // Absent from the answer: not read — refused, said so.
                self.liveFacts[path] = facts[path] ?? DiskLiveFacts(processes: nil)
            }
            self.revision += 1
        }
    }

    /// What runs in the selection read again (Measure Again's for it; a
    /// scenario's after it stopped what ran there).
    package func readLiveAgain() {
        for row in items() where selection.contains(row.id) { liveFacts[row.path] = nil }
        readLive()
    }

    /// The row as the review lists it; nil when the scan doesn't hold it.
    func reviewRow(_ item: DiskItemRow) -> DiskReviewRow? {
        guard let scanned, let context = trashContext() else { return nil }
        return DiskReviewRow(
            item: reclaimItem(item), checkout: knownCheckout(item.path, in: context), scanRoot: scanned.root.path, files: item.files,
            frees: item.frees, scanned: scanned.date)
    }

    /// The scan shown's shared table, where its Frees is known.
    func tickTablesNow() -> [String: DiskSharedTable] {
        guard let scanned, scanned.freesKnown else { return [:] }
        return [scanned.root.path: scanned.shared]
    }

    /// Is `path` ticked.
    package func isTicked(_ path: String) -> Bool { ticked.contains { $0.item.path == path } }

    /// `x`: the selected folders ticked for the review, or unticked. Only
    /// what Move to Trash would take alone, and inside a checkout — a Not
    /// recognised row goes one at a time. Nil: done; else why not.
    @discardableResult
    package func tick(_ ids: Set<String>? = nil) -> String? {
        guard section == .folders else { return "x ticks a checkout's build output or dependencies in Folders (3)" }
        let rows = items().filter { (ids ?? selection).contains($0.id) }
        guard !rows.isEmpty else { return Self.nothingSelected }
        guard let context = trashContext() else { return Self.notForThisRow }
        var why: String?
        for row in rows {
            if isTicked(row.path) {
                ticked.removeAll { $0.item.path == row.path }
                continue
            }
            if let refused = standingRefusal(row) {
                why = refused
                continue
            }
            guard knownCheckout(row.path, in: context) != nil else {
                why = "Only a checkout's build output and dependencies are ticked: “\(row.name)” goes alone — ⌫"
                continue
            }
            if let holder = ticked.first(where: { DiskReclaimCheck.isInside(row.path, $0.item.path) }) {
                why = "“\(row.name)” is inside “\(holder.item.name)”, ticked already"
                continue
            }
            guard let review = reviewRow(row) else { continue }
            // A folder holding ticked ones takes their place.
            ticked.removeAll { DiskReclaimCheck.isInside($0.item.path, row.path) }
            ticked.append(review)
            for (root, table) in tickTablesNow() { tickTables[root] = table }
        }
        if let why { return why }
        said = nil
        return nil
    }

    /// "3 ticked · 2.1 GB · frees about 1.9 GB — ⌫ reviews them".
    package var tickedSummary: String? {
        guard !ticked.isEmpty else { return nil }
        let frees = DiskReview.frees(ticked, tables: tickTables)
        let size = DiskReview.size(ticked).map(DiskBytes.text) ?? "size not all read"
        return "\(ticked.count) ticked · \(size)" + (frees.map { " · frees about \(DiskBytes.text($0))" } ?? "") + " — ⌫ reviews them, x unticks"
    }

    /// Every tick taken off.
    package func untickAll() {
        ticked = []
        tickTables = [:]
        said = nil
    }

    /// ⌫ with ticked rows: the review sheet.
    package func reviewTicked() {
        guard !ticked.isEmpty else { return }
        review(ticked, tables: tickTables)
    }

    /// The review's question (6.8): every row with its checkout, class,
    /// Size and Frees, the union's total; the window takes out what is
    /// refused now — said, already left out —, asks, then reads it all
    /// again at the press.
    func review(_ rows: [DiskReviewRow], tables: [String: DiskSharedTable]) {
        let rows = DiskReview.outermost(rows)
        guard !rows.isEmpty, let context = reviewContext(rows) else { return }
        let title = rows.count == 1 ? "Move “\(rows[0].item.name)” to the Trash?" : "Move \(rows.count) folders to the Trash?"
        let request = DiskTrashRequest(
            title: title, items: rows.map(\.item), total: DiskReview.size(rows), what: "", context: context, review: rows, tables: tables)
        actions.trash(request) { [weak self] moved in self?.moved(moved, rows: rows) }
    }

    /// One context for rows of several scans: their roots' common folder,
    /// the device when they share one. Nil: none.
    func reviewContext(_ rows: [DiskReviewRow]) -> DiskReclaimContext? {
        let roots = Array(Set(rows.map(\.scanRoot)))
        guard !roots.isEmpty else { return nil }
        let root = roots.count == 1 ? roots[0] : DiskSizes.common(roots)
        let devices = Set(roots.compactMap { DiskIdentity.read($0)?.device })
        return DiskReclaimContext(
            home: home, checkouts: actions.checkouts(), source: .folders(root: root, rootDevice: devices.count == 1 ? devices.first : nil, partial: false))
    }

    /// What went: taken out of every tree that listed it — no scan —, its
    /// readings marked stale, the ticks that went taken off.
    func moved(_ moved: [String], rows: [DiskReviewRow], permanently: Bool = false) {
        guard !moved.isEmpty else { return }
        var bytes: Int64 = 0
        for path in moved {
            let size = rows.first { $0.item.path == path }?.item.size ?? 0
            bytes += size
            if let scanned, scanned.root.remove(path, size: size) { census.changed(scanned.root.path) }
            if let covering = census.reading(covering: path), covering.reading.result.root.remove(path, size: size) { census.changed(covering.reading.root) }
            census.markStale(path)
            liveFacts[path] = nil
        }
        ticked.removeAll { moved.contains($0.item.path) }
        if ticked.isEmpty { tickTables = [:] }
        selection = []
        factsCache = [:]
        resolvedChains = nil
        revision += 1
        let what = moved.count == 1 ? "“\((moved[0] as NSString).lastPathComponent)”" : "\(moved.count) folders"
        said =
            permanently
            ? "\(what) deleted permanently — about \(DiskBytes.text(bytes)) freed."
            : "\(what) moved to the Trash — \(DiskBytes.text(bytes)) in the Trash until it is emptied."
    }

    /// The verbs stage 3 adds to a Folders row: Tick for Review (`x`), and
    /// Review Ticked… while any are — on a checkout's rows only.
    func reclaimVerbs(_ item: DiskItemRow) -> [ResourceVerb] {
        // Only inside a checkout: a row outside goes alone (6.8), so no tick.
        guard item.kind == .folder || item.kind == .file, let context = trashContext(), knownCheckout(item.path, in: context) != nil else {
            return []
        }
        var verbs: [ResourceVerb] = []
        let id = item.id
        if isTicked(item.path) {
            verbs.append(ResourceVerb(title: "Untick", symbol: "checkmark.circle", key: DiskKey.tick.key, group: 2, perform: { [weak self] in self?.tick([id]) }))
        } else {
            let why = standingRefusal(item)
            verbs.append(
                ResourceVerb(title: "Tick for Review", symbol: "checkmark.circle", key: DiskKey.tick.key, unavailable: why, group: 2, perform: { [weak self] in self?.tick([id]) }))
        }
        verbs.append(
            ResourceVerb(
                title: Self.deleteTitle, symbol: "trash.slash", unavailable: deleteRefusal(item), group: 2,
                perform: { [weak self] in self?.deletePermanently(item) }))
        if !ticked.isEmpty {
            verbs.append(
                ResourceVerb(title: "Review \(ticked.count) Ticked…", symbol: "trash", group: 2, perform: { [weak self] in self?.reviewTicked() }))
            verbs.append(ResourceVerb(title: "Untick All", symbol: "xmark.circle", group: 2, perform: { [weak self] in self?.untickAll() }))
        }
        return verbs
    }

    // MARK: A permanent delete (stage 6)

    package nonisolated static let deleteTitle = "Delete Permanently…"

    /// Why Delete Permanently isn't offered for `item`: whatever refuses
    /// Move to Trash, then anything but a checkout's Build output by a
    /// rule (`DiskDeleteCheck`); nil: it is asked.
    package func deleteRefusal(_ item: DiskItemRow) -> String? {
        if let why = trashRefusal(item) { return why }
        guard let context = trashContext() else { return Self.notForThisRow }
        return DiskDeleteCheck.refusal(reclaimItem(item), facts: facts(item.path), context: context)
    }

    /// One checkout's Build output, deleted permanently — asked by the
    /// window on its own question (the name typed), read again there and
    /// at the button; one folder at a time, never ticked rows.
    package func deletePermanently(_ item: DiskItemRow) {
        if let why = deleteRefusal(item) {
            refuse(why)
            return
        }
        if let scanned, Date().timeIntervalSince(scanned.date) > Self.stale {
            refuse("The scan is older than 10 minutes: Measure Again (r) before deleting anything.")
            return
        }
        guard let row = reviewRow(item), let context = reviewContext([row]) else { return }
        let request = DiskTrashRequest(
            title: "Delete “\(item.name)” permanently?", items: [row.item], total: row.item.size, what: "", context: context, review: [row], tables: tickTablesNow())
        actions.delete(request) { [weak self] deletion in self?.deleted(deletion, row: row) }
    }

    /// What a delete did: a folder gone leaves the trees as a Trash does;
    /// one stopped partway marks its reading stale — read again when next
    /// wanted — and says what is left.
    func deleted(_ deletion: DiskReclaim.Deletion, row: DiskReviewRow) {
        for partial in deletion.partial {
            census.markStale(partial.path)
            liveFacts[partial.path] = nil
            said = "“\((partial.path as NSString).lastPathComponent)” was partly deleted — it stopped at \(partial.stoppedAt). Measure Again to see what is left."
        }
        guard !deletion.deleted.isEmpty else { return }
        moved(deletion.deleted, rows: [row], permanently: true)
    }
}
