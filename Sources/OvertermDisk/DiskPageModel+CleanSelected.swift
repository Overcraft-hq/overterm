import Foundation

/// Several of Tools' rows at once (a right-click on the selection, `c`,
/// ⌫, `r`, ⌥o, ⌘K): Clean Selected on one question (`DiskCleanPlan`,
/// `WriteConfirmation`), Reveal in Finder, Copy Command, Clean Up on the
/// Docker Page… and Measure Selected Again — each greyed with why where it
/// fits none of them. `ResourceTable`'s menu asks for the selection's
/// verbs when the row pressed is in it, else for that row's alone.
extension DiskPageModel {
    /// The selected Tools rows, in the list's order.
    package func selectedCaches(_ ids: Set<String>) -> [DiskCacheRow] {
        rows(filter: "").compactMap { row in
            guard ids.contains(row.id), case .cache(let cache) = row else { return nil }
            return cache
        }
    }

    /// The plan for `rows`: a feature's Trash row its source says may not
    /// go now skipped, with why.
    package func cleanPlan(_ rows: [DiskCacheRow]) -> DiskCleanPlan {
        var refused: [String: String] = [:]
        for row in rows {
            guard case .trash = row.entry.clean, let why = Self.sourceBusy(row.id)?() else { continue }
            refused[row.id] = why
        }
        return DiskCleanPlan.make(rows, refused: refused)
    }

    /// The verbs of several Tools rows: one list, the menu's, the keys' and ⌘K's.
    func selectionVerbs(_ ids: Set<String>) -> [ResourceVerb] {
        let rows = selectedCaches(ids)
        let plan = cleanPlan(rows)
        var verbs: [ResourceVerb] = []
        verbs.append(
            ResourceVerb(
                title: plan.menuTitle, symbol: "trash", place: .remove, key: DiskKey.clean.key, unavailable: plan.unavailable, group: 0,
                perform: { [weak self] in self?.cleanSelected(ids) }))
        let paths = rows.compactMap { $0.entry.paths.first }
        verbs.append(
            ResourceVerb(
                title: "Reveal in Finder", symbol: "magnifyingglass", place: .button, key: "⌥o", unavailable: paths.isEmpty ? Self.noFolderSelected : nil, group: 0,
                perform: { [weak self] in self?.actions.revealPaths(paths) }))
        let commands = DiskCleanPlan.commands(rows)
        verbs.append(
            ResourceVerb(
                title: (commands?.contains("\n") ?? false) ? "Copy Commands" : "Copy Command", symbol: "doc.on.doc",
                unavailable: commands == nil ? Self.noCommandSelected : nil, group: 1,
                perform: { [weak self] in if let commands { self?.actions.copy(commands) } }))
        let docker = rows.contains { $0.entry.clean == .docker }
        verbs.append(
            ResourceVerb(
                title: "Clean Up on the Docker Page…", symbol: "shippingbox", unavailable: docker ? nil : Self.noDockerSelected, group: 1,
                perform: { [weak self] in self?.actions.dockerCleanUp() }))
        let measurable = rows.filter(Self.isMeasurable)
        verbs.append(
            ResourceVerb(
                title: "Measure Selected Again", symbol: "arrow.clockwise", key: DiskKey.measure.key,
                unavailable: measurable.isEmpty ? Self.nothingToMeasure : measurable.allSatisfy { $0.state == .measuring } ? "Still measuring" : nil, group: 1,
                perform: { [weak self] in self?.measureAgain(ids) }))
        return verbs
    }

    package nonisolated static let noFolderSelected = "None of these has a folder"
    package nonisolated static let noCommandSelected = "None of these is cleaned by a command"
    package nonisolated static let noDockerSelected = "None of these is Docker's"
    package nonisolated static let nothingToMeasure = "None of these is measured here: Docker's engine says its sizes"

    nonisolated static func isMeasurable(_ row: DiskCacheRow) -> Bool {
        switch row.entry.clean {
        case .docker, .look: false
        default: true
        }
    }

    /// Clean Selected: one question for every selected row — each as its
    /// own Clean would take it —, then the commands typed into one new tab
    /// and left for Return, the folders to the Trash (measured again as
    /// they go), Docker's left to its page. The selection stays.
    package func cleanSelected(_ ids: Set<String>) {
        let rows = selectedCaches(ids)
        let plan = cleanPlan(rows)
        guard plan.acts else {
            if let why = plan.unavailable { refuse(why) }
            return
        }
        var request: DiskTrashRequest?
        if !plan.moved.isEmpty {
            let checks = plan.moved.compactMap { Self.sourceBusy($0.id) }
            var stillRefused: (@MainActor @Sendable () -> String?)?
            if !checks.isEmpty {
                stillRefused = { @MainActor @Sendable in
                    for check in checks { if let why = check() { return why } }
                    return nil
                }
            }
            request = DiskTrashRequest(
                title: plan.title, items: plan.moved.flatMap { $0.paths.map { DiskReclaimItem(path: $0) } }, total: plan.trashTotal, what: "",
                context: DiskReclaimContext(home: home, checkouts: actions.checkouts(), source: .catalog), stillRefused: stillRefused)
        }
        let typedSaid = plan.typedSaid
        actions.cleanSelected(
            plan, request,
            { [weak self] in
                guard let self else { return }
                self.markTyped(plan)
                if let typedSaid { self.said = typedSaid }
            },
            { [weak self] moved in
                guard let self else { return }
                let gone = Set(moved)
                let cleaned = plan.moved.filter { $0.paths.contains(where: gone.contains) }.map(\.id)
                self.measureAgain(Set(cleaned.map { "cache:" + $0 }))
                let words = "\(moved.count) item\(moved.count == 1 ? "" : "s") moved to the Trash — the space comes back once it is emptied."
                self.said = [typedSaid, words].compactMap { $0 }.joined(separator: " ")
            })
    }

    /// Measure Selected Again: each row measured again; a feature's rows
    /// mean every row read again, once.
    package func measureAgain(_ ids: Set<String>) {
        let rows = selectedCaches(ids).filter(Self.isMeasurable).filter { $0.state != .measuring }
        guard !rows.isEmpty else { return }
        if rows.contains(where: { $0.id.hasPrefix("source:") }) { return measure() }
        for row in rows { remeasure(row.id) }
    }
}
