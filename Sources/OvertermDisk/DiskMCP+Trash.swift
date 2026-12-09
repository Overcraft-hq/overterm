import Foundation

/// `disk_trash` (docs/design/disk/analysis.md, stage 6; D-12's
/// alternative): an agent asks for folders of its own checkout to go to
/// the Trash — never a permanent delete. Only rows Disk listed inside the
/// calling pane's checkout, of Build output or Dependencies by a rule,
/// through exactly the checks a person's Move to Trash reads: the
/// never-list, the class, a repository between it and the checkout, the
/// scan's age (10 minutes), its identity, the names a person would type —
/// an agent types none, so such a row is refused — and what runs in it,
/// mounts it or writes its checkout. What is left is asked of the person
/// through `AgentToolGate` (Allow, Allow for This Session, Always Allow,
/// Deny; `MCPAsker` names the tab and agent), naming the folders and what
/// they free; at most one question a pane a minute. At the button each
/// row is read again by `DiskReclaim.run`, as a person's press is.
package enum DiskAgentTrash {
    /// Folders in one call, at most.
    package static let limit = 10
    /// One question a pane this often, at most (8.3: never a loop of asks).
    package static let askEvery: TimeInterval = 60

    /// Why `relative` isn't asked about; nil: it is. Pure: what was read
    /// is handed in. `item`: the row as Disk's reading of `checkout` lists
    /// it (nil: not listed); `nested`: a repository between it and the
    /// checkout; `typed`: the name a person's Move to Trash would ask typed.
    package static func refusal(
        _ item: DiskReclaimItem?, relative: String, facts: DiskPathFacts, context: DiskReclaimContext, checkout: String, nested: String? = nil,
        live: DiskLiveFacts?, typed: String? = nil, now: Date = Date()
    ) -> String? {
        guard let item else {
            return "“\(relative)” isn't a folder Disk listed in your checkout: disk_checkout says what it lists."
        }
        if let scanned = item.scanned, now.timeIntervalSince(scanned) > DiskReclaimCheck.stale {
            return "Disk's reading of your checkout is older than 10 minutes: call disk_checkout, then ask again."
        }
        if let why = DiskReclaimCheck.refusal(item, facts: facts, context: context) { return why }
        guard case .checkout(let found) = DiskReclaimCheck.place(of: item.path, facts: facts, in: context),
            DiskReclaimCheck.standard(found) == DiskReclaimCheck.standard(checkout)
        else {
            return "“\(relative)” is not in your own checkout (another worktree or repository): only your checkout's folders are yours to ask about."
        }
        if let nested {
            return "“\(relative)” is inside “\((nested as NSString).lastPathComponent)”, another repository: its own git decides what is in it."
        }
        if let listed = item.identity, listed != facts.identity {
            return "“\(relative)” changed since Disk listed it: call disk_checkout, then ask again."
        }
        if typed != nil { return typedRefusal(relative) }
        return DiskReclaimCheck.liveRefusal(item, live: live)
    }

    /// A folder's class as the page's Folders says it (6.4): a rule's or
    /// State's own (`ruled`); else a classed folder's above it, as a part of
    /// it (not ruled); else Source where git tracks something in it, Not
    /// recognised where git was read; nil: not classed.
    package static func classOf(_ path: String, checkout: String, classes: DiskClassify.Classes) -> (DiskClass?, ruled: Bool) {
        if let own = classes.byPath[path] { return (own, true) }
        let top = DiskReclaimCheck.components(DiskReclaimCheck.standard(checkout)).count
        var at = (path as NSString).deletingLastPathComponent
        var steps = 0
        while steps < 64, DiskReclaimCheck.components(at).count > top {
            if let above = classes.byPath[at] { return (above, false) }
            at = (at as NSString).deletingLastPathComponent
            steps += 1
        }
        guard classes.gitRead else { return (nil, false) }
        return (classes.tracked.contains(path) ? .source : .notRecognised, false)
    }

    /// A folder a person's Move to Trash would ask its name typed for.
    package static func typedRefusal(_ relative: String) -> String {
        "Overterm asks the person to type a name before “\(relative)” goes (dependencies in a checkout with a tab open, or a production checkout): ask them to move it on the Disk page."
    }

    /// The question's lines: each folder with its class, what brings it
    /// back, its size and Frees; the union's Frees; the Trash said.
    package static func detail(checkout: String, rows: [DiskReviewRow], frees: Int64?) -> String {
        var lines = ["In your checkout “\(shown((checkout as NSString).lastPathComponent))”:"]
        for row in rows {
            let relative = shown(relativePath(row.item.path, in: checkout))
            var line = "• \(relative)/ — " + DiskReview.comesBack(row.item) + " " + (row.item.size.map(DiskBytes.text) ?? "size not known")
            if let frees = row.frees { line += ", frees about \(DiskBytes.text(frees))" }
            lines.append(line)
        }
        lines.append("")
        lines.append(DiskReview.totals(rows, frees: frees) + ".")
        lines.append("They go to the Trash — nothing is freed until it is emptied, and they can be dragged back out until then. Each is checked again just before it moves.")
        if rows.contains(where: { $0.item.diskClass == .dependencies }) { lines.append("Dependencies come back only with the network.") }
        return lines.joined(separator: "\n")
    }

    /// What the agent reads after: what moved, what was refused and why.
    package static func answer(checkout: String, home: String, moved: [(relative: String, size: Int64?)], refused: [(relative: String, why: String)]) -> String {
        var lines: [String] = []
        if moved.isEmpty {
            lines.append("Nothing was moved to the Trash.")
        } else {
            lines.append("Moved to the Trash (the person can drag them back until it is emptied; nothing is freed until then):")
            for row in moved { lines.append("• \(shown(row.relative))/" + (row.size.map { " — \(DiskBytes.text($0))" } ?? "")) }
        }
        if !refused.isEmpty {
            lines.append("Not moved:")
            for row in refused { lines.append("• \(shown(row.relative))/: \(shown(mask(row.why, checkout: checkout, home: home)))") }
        }
        lines.append("Nothing was deleted permanently; only the person deletes on the Disk page.")
        return DiskAgentText.scrub(lines.joined(separator: "\n"))
    }

    /// A reason as an agent may read it: the checkout's own path made
    /// relative, the home `~`.
    package static func mask(_ text: String, checkout: String, home: String) -> String {
        var text = text
        for prefix in Set([checkout, DiskReclaimCheck.standard(checkout)]).sorted(by: { $0.count > $1.count }) where !prefix.isEmpty {
            text = text.replacingOccurrences(of: prefix + "/", with: "").replacingOccurrences(of: prefix, with: ".")
        }
        if !home.isEmpty { text = text.replacingOccurrences(of: home, with: "~") }
        return text
    }

    /// Whether `name` holds what could make a line of the question say
    /// something it doesn't: a control character (a newline, a tab, C0,
    /// C1), a format one (bidi overrides and isolates, zero-width), a line
    /// or paragraph separator.
    package static func hasControls(_ name: String) -> Bool {
        name.unicodeScalars.contains { scalar in
            switch scalar.properties.generalCategory {
            case .control, .format, .lineSeparator, .paragraphSeparator: true
            default: false
            }
        }
    }

    /// `name` as the question and the answer show it: every such
    /// character written as `\u{…}`, never acted on.
    package static func shown(_ name: String) -> String {
        guard hasControls(name) else { return name }
        return name.unicodeScalars.map { scalar in
            switch scalar.properties.generalCategory {
            case .control, .format, .lineSeparator, .paragraphSeparator: "\\u{" + String(scalar.value, radix: 16, uppercase: true) + "}"
            default: String(scalar)
            }
        }.joined()
    }

    /// `path` relative to `checkout`, else its name.
    package static func relativePath(_ path: String, in checkout: String) -> String {
        let top = DiskReclaimCheck.standard(checkout)
        let path = DiskReclaimCheck.standard(path)
        return path.hasPrefix(top + "/") ? String(path.dropFirst(top.count + 1)) : (path as NSString).lastPathComponent
    }
}

extension DiskMCP {
    /// What `disk_trash` asks of the window: its checks' facts, read there.
    package struct TrashHost {
        /// Every checkout Overterm knows (the never-list's).
        package var checkouts: @MainActor () -> [String]
        /// What runs in each folder, mounts it or writes its checkout (6.8,
        /// checks 3–5), by folder → its checkout; absent: not read, refused.
        package var live: @MainActor (_ paths: [String: String]) async -> [String: DiskLiveFacts]
        /// The checkouts with a tab open, and of some, those production (the typed names).
        package var tabsOpen: @MainActor () -> Set<String>
        package var production: @MainActor (_ checkouts: Set<String>) -> Set<String>

        package init(
            checkouts: @escaping @MainActor () -> [String], live: @escaping @MainActor ([String: String]) async -> [String: DiskLiveFacts],
            tabsOpen: @escaping @MainActor () -> Set<String>, production: @escaping @MainActor (Set<String>) -> Set<String>
        ) {
            self.checkouts = checkouts
            self.live = live
            self.tabsOpen = tabsOpen
            self.production = production
        }
    }

    /// The window's, set once for the app; nil in tests that set none.
    package static var trashHost: TrashHost?
    /// When each pane's agent was last asked (`DiskAgentTrash.askEvery`).
    package static var lastAsked: [String: Date] = [:]
    /// The panes whose call saw a folder change while it moved: refused for
    /// the session, whatever was allowed — no second try at a swap.
    package static var changedPanes: Set<String> = []
    /// The tests' and scenarios' gate: the app's.
    package static var gate: AgentToolGate { AgentToolGate.shared }

    package static let trashTool: [String: Any] = [
        "name": "disk_trash",
        "description":
            "Ask the person to move folders of your own checkout to the Trash — Build output Disk recognised by a rule (disk_checkout lists them); Dependencies only when no tab is open in the checkout and it isn't production, which is rare (with your own tab open, the person moves them on the Disk page). Never a permanent delete. Each folder goes through Disk's checks: nothing running in it, no repository, not State or source, a reading under 10 minutes old. The person is asked every time unless they allowed it; the answer says what moved and what was refused, and why.",
        "inputSchema": [
            "type": "object",
            "properties": [
                "paths": [
                    "type": "array", "items": ["type": "string"], "description": "Folders relative to your checkout, as disk_checkout names them (\"target\", \"web/.next\"); at most 10.",
                ] as [String: Any]
            ],
            "required": ["paths"],
        ] as [String: Any],
    ]

    /// `disk_trash` from `pane`: the rows read and checked, asked, moved.
    static func trash(_ arguments: [String: Any], pane: String, checkout given: String) async throws -> [String: Any] {
        guard let raw = arguments["paths"] as? [Any], !raw.isEmpty, raw.count <= DiskAgentTrash.limit else {
            throw BrowserMCP.ToolError(message: "paths is a list of 1 to \(DiskAgentTrash.limit) folders relative to your checkout.")
        }
        var relatives: [String] = []
        for each in raw {
            guard let text = each as? String, let relative = DiskAgentText.relative(text), !relative.isEmpty else {
                throw BrowserMCP.ToolError(message: "Each path is a folder inside your checkout, relative to it — never .., ~, the checkout itself or a folder outside it.")
            }
            if DiskAgentTrash.hasControls(relative) {
                throw BrowserMCP.ToolError(
                    message: "“\(DiskAgentTrash.shown(relative))” has a control or direction character in its name: Overterm doesn't ask about such a folder. Nothing was moved.")
            }
            if !relatives.contains(relative) { relatives.append(relative) }
        }
        guard let host = trashHost else { return BrowserMCP.errorResult("Moving folders to the Trash isn't available here.") }
        if changedPanes.contains(pane) {
            return BrowserMCP.errorResult(
                "A folder changed while an earlier disk_trash of yours moved it — a folder above it was swapped — so Overterm takes no more of these from this pane this session. Tell the person what you want moved; they can do it on the Disk page. Nothing was moved."
            )
        }
        let checkout = DiskCensus.standard(given)
        let home = AppEnvironment.diskHome.path
        let (found, _) = await reading(of: checkout)
        guard let reading = found else {
            return BrowserMCP.errorResult("Disk hasn't measured your checkout yet: ask again in a moment. Nothing was moved.")
        }
        let root = reading.result.root
        let context = DiskReclaimContext(
            home: home, checkouts: host.checkouts(), source: .folders(root: checkout, rootDevice: root.identity?.device, partial: reading.result.partial)
        ).resolved()
        var rows: [DiskReviewRow] = []
        var refused: [(relative: String, why: String)] = []
        var candidates: [(relative: String, row: DiskReviewRow, facts: DiskPathFacts)] = []
        for relative in relatives {
            let path = checkout + "/" + relative
            let folder = root.folder(at: path)
            let (diskClass, ruled) = DiskAgentTrash.classOf(path, checkout: checkout, classes: reading.classes)
            let item = folder.map { folder in
                DiskReclaimItem(
                    path: path, identity: folder.identity, unreadWhole: folder.unread || folder.unreadable || folder.unreadableBelow > 0, diskClass: diskClass,
                    ruled: ruled, comesBack: reading.classes.comesBack[path], size: folder.size, scanned: reading.at)
            }
            let facts = DiskPathFacts.read(path)
            let nested = DiskClassify.nestedRepository(path, checkout: checkout) { DiskIdentity.read(($0 as NSString).appendingPathComponent(".git")) != nil }
            // Live facts are read below, once, for the rows that pass the rest.
            if let why = DiskAgentTrash.refusal(item, relative: relative, facts: facts, context: context, checkout: checkout, nested: nested, live: .quiet) {
                refused.append((relative, why))
                continue
            }
            guard let item, let folder else { continue }
            let row = DiskReviewRow(
                item: item, checkout: checkout, scanRoot: checkout, files: folder.fileCount, frees: reading.result.freesKnown ? folder.frees : nil, scanned: reading.at)
            candidates.append((relative, row, facts))
        }
        let typedWhere = (tabs: host.tabsOpen(), production: host.production([checkout]))
        let live = await host.live(Dictionary(uniqueKeysWithValues: candidates.map { ($0.row.item.path, checkout) }))
        for candidate in candidates {
            let typed = DiskReclaimCheck.typedName([candidate.row.item], context: context, tabsOpen: typedWhere.tabs, production: typedWhere.production)
            if let why = DiskAgentTrash.refusal(
                candidate.row.item, relative: candidate.relative, facts: candidate.facts, context: context, checkout: checkout, live: live[candidate.row.item.path],
                typed: typed)
            {
                refused.append((candidate.relative, why))
            } else {
                rows.append(candidate.row)
            }
        }
        rows = DiskReview.outermost(rows)
        guard !rows.isEmpty else {
            return BrowserMCP.errorResult(DiskAgentTrash.answer(checkout: checkout, home: home, moved: [], refused: refused))
        }
        // One question a pane a minute: an agent never asks in a loop.
        let settings = Settings.shared
        if gate.wouldAsk("disk_trash", pane: pane, settings: settings), let last = lastAsked[pane], Date().timeIntervalSince(last) < DiskAgentTrash.askEvery {
            return BrowserMCP.errorResult(
                "You asked to move folders to the Trash less than a minute ago: Overterm asks the person at most once a minute. Tell the person what you want moved instead. Nothing was moved.")
        }
        let frees = reading.result.freesKnown ? DiskReview.frees(rows, tables: [checkout: reading.result.shared]) : nil
        let detail = DiskAgentTrash.detail(checkout: checkout, rows: rows, frees: frees)
        if gate.wouldAsk("disk_trash", pane: pane, settings: settings) { lastAsked[pane] = Date() }
        try await gate.check("disk_trash", arguments: arguments, pane: pane, settings: settings, detail: detail)
        // Each row read again at the press, as a person's: what runs first, then the rest on Disk's queue.
        var moved: [(relative: String, size: Int64?)] = []
        for row in rows {
            let item = row.item
            let relative = DiskAgentTrash.relativePath(item.path, in: checkout)
            // A tab opened or a production root since the question: a person types its name now.
            if DiskReclaimCheck.typedName([item], context: context, tabsOpen: host.tabsOpen(), production: host.production([checkout])) != nil {
                refused.append((relative, DiskAgentTrash.typedRefusal(relative)))
                continue
            }
            let live = await host.live([item.path: checkout])
            let read = Date()
            let outcome: DiskReclaim.Outcome = await withCheckedContinuation { continuation in
                DiskQueues.walk.async { @Sendable in continuation.resume(returning: DiskReclaim.run([item], context: context, live: live, liveRead: read)) }
            }
            if outcome.moved.contains(item.path) {
                moved.append((relative, item.size))
                if root.remove(item.path, size: item.size ?? 0) { census.changed(checkout) }
                census.markStale(item.path)
            }
            for skipped in outcome.skipped { refused.append((relative, skipped.why)) }
            if outcome.changedWhileMoving {
                changedPanes.insert(pane)
                for rest in rows.drop(while: { $0.item.path != item.path }).dropFirst() {
                    refused.append((DiskAgentTrash.relativePath(rest.item.path, in: checkout), "Not moved: the call stopped when a folder changed while it moved."))
                }
                break
            }
        }
        let text = DiskAgentTrash.answer(checkout: checkout, home: home, moved: moved, refused: refused)
        return moved.isEmpty ? BrowserMCP.errorResult(text) : BrowserMCP.textResult(text)
    }
}
