import Foundation

/// The verbs of several selected rows (docs/design/activity/analysis.md,
/// 6.10, The sheet): Stop…, Force Quit…, Suspend… — one sheet listing each,
/// every row read again as it opens and at its button — and Keep for the
/// Left Behind rows among them. What can't be done greyed with why.
extension ActivityPageModel {
    /// The processes `ids` name: process rows, and in Listening each port's
    /// holder — once each, in the list's order, never an ended row.
    package func selectedProcesses(_ ids: Set<String>) -> [ActivityProcessRow] {
        var holders: Set<ActivityProcessID> = []
        for port in content.ports where ids.contains(port.id) && port.kind != .folded {
            if let holder = port.holder { holders.insert(holder) }
        }
        var seen: Set<ActivityProcessID> = []
        return content.processes.filter { row in
            guard !row.ended, ids.contains(row.id) || holders.contains(row.identity) else { return false }
            return seen.insert(row.identity).inserted
        }
    }

    /// Stop…, Force Quit…, Suspend… and Keep over `ids`' processes.
    package func selectionVerbs(for ids: Set<String>) -> [ResourceVerb] {
        let rows = selectedProcesses(ids)
        let none = rows.isEmpty ? Self.selectionNamesNoProcess : nil
        var verbs: [ResourceVerb] = []
        let keys: [ActivitySelectionVerb: String] = [.stop: ActivityKey.stop.key, .forceQuit: ActivityKey.forceQuit.key, .suspend: ActivityKey.suspend.key]
        let symbols: [ActivitySelectionVerb: String] = [.stop: "stop.circle", .forceQuit: "bolt.circle", .suspend: "pause.rectangle"]
        for verb in ActivitySelectionVerb.allCases {
            verbs.append(
                ResourceVerb(
                    title: verb.title(rows.count), symbol: symbols[verb] ?? "circle", place: verb == .stop ? .remove : .more, key: keys[verb],
                    unavailable: none, perform: { [weak self] in self?.actions.actOnSelection(verb, rows) }))
        }
        let keepable = Self.keepable(rows)
        let leftBehind = rows.contains { $0.owner?.place == .leftBehind }
        verbs.append(
            ResourceVerb(
                title: keepable.isEmpty ? "Keep" : "Keep \(keepable.count == 1 ? "1 Process" : "\(keepable.count) Processes")", symbol: "pin",
                unavailable: keepable.isEmpty ? (leftBehind ? "Kept: they are yours to keep running" : Self.keepIsLeftBehinds) : nil,
                perform: { [weak self] in
                    guard let self else { return }
                    for row in keepable { self.actions.keep(row.identity) }
                    self.refreshVerbs()
                }))
        return verbs
    }

    /// The Left Behind rows not kept yet among `rows`: what Keep keeps.
    /// Pure.
    package nonisolated static func keepable(_ rows: [ActivityProcessRow]) -> [ActivityProcessRow] {
        rows.filter { $0.owner?.place == .leftBehind && $0.owner?.kept != true }
    }

    package nonisolated static let selectionNamesNoProcess = "The rows selected name no process of yours to act on"
    package nonisolated static let keepIsLeftBehinds = "Keep is for Left Behind rows: none is selected"

    /// `k`, `K`, `p` over several rows: the selection's verb with that key —
    /// done, or its greyed reason said; the other keys act on one row.
    package func pressSelectionKey(_ key: ActivityKey) -> Bool {
        guard let verb = selectionVerbs(for: selection).first(where: { $0.key == key.key }) else { return refuse(Self.severalSelected) }
        if let why = verb.unavailable { return refuse(why) }
        verb.perform()
        return true
    }
}
