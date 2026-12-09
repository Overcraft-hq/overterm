import Foundation

/// Disk's MCP tools (docs/design/disk/analysis.md, 8.2–8.5, D-12, D-13),
/// beside Activity's on the same server (BrowserBridge), turned on by
/// `disk.agentAccess` — a security setting, held when edited outside the
/// page. An agent whose build failed asks how much room is left and what in
/// its own checkout a build or an install brings back, and gets words.
///
/// **Reads, and one write asked (D-12, stage 6).** The three reads remove
/// nothing; `disk_trash` (`DiskMCP+Trash`) moves Build output or
/// Dependencies of the pane's own checkout to the Trash through Move to
/// Trash's checks, asked of the person every time no grant covers it
/// (`AgentToolGate`) — never a permanent delete, never a clean.
///
/// **Where.** Every call is tied to its pane (the bridge's path, which only
/// that pane's token opens) and the checkout its tab works in (`scene`,
/// which the window answers); a pane no window has gets nothing.
///
/// **What.** Text from `DiskAgentText` (pure): paths relative to the
/// checkout, the checkout by its folder's name, of the repository's other
/// worktrees only names and totals — never a folder's content, an absolute
/// path, another repository, a tool's cache or an agent's transcripts.
/// Sizes come from the census: a kept reading under a minute old, else one
/// read of that checkout waited for up to 10 s, else what is known and
/// "still measuring".
@MainActor
package enum DiskMCP {
    package static let names = ["disk_free", "disk_checkout", "disk_worktrees", "disk_trash"]
    /// The ones that only read.
    package static let reads = ["disk_free", "disk_checkout", "disk_worktrees"]

    /// Whether `name` is one of Disk's: routed by prefix.
    package static func handles(_ name: String) -> Bool { name.hasPrefix("disk_") }

    /// What a call is answered with: the pane's checkout, its tab's disk
    /// note, and the checkouts every window knows.
    package struct Scene: Sendable {
        /// The tab's checkout, real path; nil: the tab isn't in one.
        package var checkout: String?
        /// "disk full — 180 MB available", when a command here failed for want of space.
        package var tabNote: String?
        /// Every checkout every window knows (Checkouts' list).
        package var known: [DiskKnownCheckout]

        package init(checkout: String?, tabNote: String?, known: [DiskKnownCheckout]) {
            self.checkout = checkout
            self.tabNote = tabNote
            self.known = known
        }
    }

    /// The pane's scene — the window answers; nil for a pane no window
    /// has, and in tests that set none.
    package static var scene: ((String) async -> Scene?)?

    /// The census the answers read: the app's; a test's own.
    package static var census: DiskCensus = .shared
    /// How long a call waits for a walk.
    package static var wait: TimeInterval = 10
    /// How long an agent's want of a checkout is held after its call, so a
    /// walk that outlasts the wait finishes for the next call.
    package static var holdWant: TimeInterval = 120
    /// The owners the census holds agents' wants by, by checkout.
    private static var owners: [String: DiskOwner] = [:]

    package static let instructions =
        "Disk use (Overterm's Disk): when a build, an install or a write fails with \"No space left on device\" (ENOSPC, errno 28), ask disk_free for the room left on your checkout's volume, then disk_checkout for what in your own checkout takes it — by class, each folder with what brings it back (a build, an install) — and disk_worktrees for your repository's worktrees by size. Never delete to make room on your own: disk_trash asks the person to move your checkout's build output to the Trash, through Disk's checks; or tell the person what is big and how it comes back, and they free it on the Disk page. Don't retry a failing build in a loop while the disk is full."

    package static let tools: [[String: Any]] = [
        tool(
            "disk_free",
            "How much room the volume your checkout is on has: available, total, about how much is purgeable, whether it is under the low-space line, and whether a command in your tab failed for want of space.",
            [:]),
        tool(
            "disk_checkout",
            "What takes space in your own checkout, by class — Build output (a build makes it again), Dependencies (an install downloads them again), Cache, Source and git, Other — each folder largest first, paths relative to your checkout, with what removing it frees. Read only.",
            [
                "path": ["type": "string", "description": "A folder inside your checkout, relative to it: only what is inside it."],
                "limit": ["type": "integer", "description": "At most this many folders, up to 100 (20 by default)."],
            ]),
        tool(
            "disk_worktrees",
            "Your repository's worktrees by name: size, what removing each frees, when it was last used, merged or not, whether a tab is open in it. Names and totals only — no folder of another checkout.",
            [:]),
        trashTool,
    ]

    private static func tool(_ name: String, _ description: String, _ properties: [String: Any]) -> [String: Any] {
        ["name": name, "description": description, "inputSchema": ["type": "object", "properties": properties, "required": [String]()] as [String: Any]]
    }

    // MARK: Calls

    package static func call(_ name: String, _ arguments: [String: Any], pane: String?) async throws -> [String: Any] {
        guard names.contains(name) else {
            throw BrowserMCP.ToolError(message: "Unknown tool: \(name). Disk's tools read, and disk_trash asks to move build output to the Trash.")
        }
        var scope: String?
        var limit = DiskAgentText.defaultFolders
        if name == "disk_checkout" {
            if let raw = arguments["path"] {
                guard let text = raw as? String, let relative = DiskAgentText.relative(text) else {
                    throw BrowserMCP.ToolError(message: "path is a folder inside your checkout, relative to it — never .., ~ or a folder outside it.")
                }
                scope = relative.isEmpty ? nil : relative
            }
            if let raw = arguments["limit"] {
                guard let number = raw as? Int, (1...DiskAgentText.maxFolders).contains(number) else {
                    throw BrowserMCP.ToolError(message: "limit is a whole number from 1 to \(DiskAgentText.maxFolders).")
                }
                limit = number
            }
        }
        guard let pane, let scene = await scene?(pane) else {
            return BrowserMCP.errorResult("The disk_ tools answer for the pane you run in, and this call came from none Overterm knows (a pane closed since).")
        }
        switch name {
        case "disk_free":
            let reading = DiskSpaceGuard.shared.reading(for: scene.checkout)
            return BrowserMCP.textResult(
                DiskAgentText.free(volume: reading?.name, space: reading?.space, thresholdGB: Settings.shared.diskLowSpaceGB, tabNote: scene.tabNote))
        case "disk_checkout":
            guard let checkout = scene.checkout else { return BrowserMCP.errorResult(notInCheckout) }
            return BrowserMCP.textResult(await checkoutText(checkout, scope: scope, limit: limit))
        case "disk_trash":
            guard let checkout = scene.checkout else { return BrowserMCP.errorResult(notInCheckout) }
            return try await trash(arguments, pane: pane, checkout: checkout)
        default:
            guard let checkout = scene.checkout else { return BrowserMCP.errorResult(notInCheckout) }
            return BrowserMCP.textResult(await worktreesText(checkout, known: scene.known))
        }
    }

    static let notInCheckout = "Your tab isn't in a checkout Overterm knows: disk_free still says the volume's room."

    /// The reading of `checkout`: kept and under a minute old, else one
    /// walk waited for up to `wait` seconds — held wanted a while after,
    /// so a long walk finishes for the next call.
    static func reading(of checkout: String) async -> (reading: DiskCensus.Reading?, measuring: Bool) {
        // As the census keys it: the root and the checkout's top one spelling.
        let checkout = DiskCensus.standard(checkout)
        let census = census
        let owner = owners[checkout] ?? DiskOwner()
        owners[checkout] = owner
        census.want(checkout, as: .checkout(top: checkout), owner: owner)
        let fresh = await withCheckedContinuation { (continuation: CheckedContinuation<DiskCensus.Reading?, Never>) in
            census.await(checkout, as: .checkout(top: checkout), within: wait) { continuation.resume(returning: $0) }
        }
        let hold = holdWant
        DispatchQueue.main.asyncAfter(deadline: .now() + hold) {
            MainActor.assumeIsolated {
                guard owners[checkout] === owner else { return }
                census.unwant(owner, root: checkout)
                owners[checkout] = nil
            }
        }
        if let fresh { return (fresh, false) }
        return (census.reading(of: checkout), true)
    }

    private static func checkoutText(_ checkout: String, scope: String?, limit: Int) async -> String {
        let name = (checkout as NSString).lastPathComponent
        let (reading, measuring) = await reading(of: checkout)
        guard let reading else { return DiskAgentText.checkout(nil, name: name) }
        return DiskAgentText.checkout(Self.checkout(reading, name: name), name: name, scope: scope, limit: limit, measuring: measuring)
    }

    /// A reading as the text takes it: the ruled folders (outermost of
    /// each class), Other's largest, Source's total. Read on the main
    /// actor, which owns the tree; bounded by the rules' candidates.
    package static func checkout(_ reading: DiskCensus.Reading, name: String, now: Date = Date()) -> DiskAgentText.Checkout {
        let root = reading.result.root
        let rootPath = root.path
        let known = reading.result.freesKnown
        func relative(_ path: String) -> String? {
            guard path.hasPrefix(rootPath + "/") else { return nil }
            return String(path.dropFirst(rootPath.count + 1))
        }
        let offered: Set<DiskClass> = [.build, .dependencies, .cache]
        var folders: [DiskAgentText.Folder] = []
        for (path, diskClass) in reading.classes.byPath where offered.contains(diskClass) {
            guard let rel = relative(path) else { continue }
            // Outermost only: a classed folder inside another is counted there.
            let parts = rel.split(separator: "/")
            var nested = false
            for count in stride(from: parts.count - 1, through: 1, by: -1) {
                let above = rootPath + "/" + parts.prefix(count).joined(separator: "/")
                if let outer = reading.classes.byPath[above], offered.contains(outer) || outer == .state {
                    nested = true
                    break
                }
            }
            guard !nested, let folder = root.folder(at: path) else { continue }
            folders.append(DiskAgentText.Folder(relative: rel, diskClass: diskClass, bytes: folder.size, frees: known ? folder.frees : nil))
        }
        let report = reading.report
        for rel in report?.rows.first(where: { $0.diskClass == .notRecognised })?.folders ?? [] {
            guard let folder = root.folder(at: rootPath + "/" + rel) else { continue }
            folders.append(DiskAgentText.Folder(relative: rel, diskClass: .notRecognised, bytes: folder.size, frees: known ? folder.frees : nil))
        }
        return DiskAgentText.Checkout(
            name: name, size: report?.total ?? root.size, frees: report?.frees ?? (known ? root.frees : nil), partial: reading.result.partial,
            source: report?.bytes(of: .source) ?? 0, other: report?.bytes(of: .notRecognised) ?? 0, folders: folders,
            age: now.timeIntervalSince(reading.at))
    }

    /// The repository's worktrees: each with its kept reading, or one read
    /// waited for (the first 8 unread), else "not measured yet".
    private static func worktreesText(_ checkout: String, known: [DiskKnownCheckout]) async -> String {
        let mine = known.first { DiskCensus.standard($0.path) == DiskCensus.standard(checkout) }
        let repository = mine?.repository ?? checkout
        let rows = known.filter { DiskCensus.standard($0.repository) == DiskCensus.standard(repository) }
        guard !rows.isEmpty else { return DiskAgentText.worktrees(repository: (repository as NSString).lastPathComponent, []) }
        var figures: [String: DiskCensus.Reading] = [:]
        var unread: [String] = []
        for row in rows {
            if let kept = census.reading(of: DiskCensus.standard(row.path)) { figures[row.path] = kept } else { unread.append(row.path) }
        }
        for path in unread.prefix(8).map(DiskCensus.standard) {
            let read = await withCheckedContinuation { (continuation: CheckedContinuation<DiskCensus.Reading?, Never>) in
                census.await(path, as: .checkout(top: path), within: wait) { continuation.resume(returning: $0) }
            }
            if let read, let row = rows.first(where: { DiskCensus.standard($0.path) == path }) { figures[row.path] = read }
        }
        let worktrees = rows.map { row -> DiskAgentText.Worktree in
            let reading = figures[row.path]
            // A worktree inside another (`.worktrees/`) is the other's too:
            // its own reading says it alone.
            return DiskAgentText.Worktree(
                name: row.name, isMain: row.isMain, isYours: DiskCensus.standard(row.path) == DiskCensus.standard(checkout),
                size: reading.map { $0.report?.total ?? $0.result.root.size }, frees: reading.flatMap { $0.report?.frees },
                partial: reading?.result.partial ?? false,
                used: reading.flatMap { $0.result.root.newest > 0 ? Date(timeIntervalSince1970: $0.result.root.newest) : nil }, merged: row.merged,
                tabOpen: !row.tabs.isEmpty, agent: row.agent)
        }
        return DiskAgentText.worktrees(repository: (repository as NSString).lastPathComponent, worktrees)
    }

    /// An error's text for an agent: masked, one line, capped.
    package static func scrubbed(_ text: String) -> String {
        String(DiskAgentText.scrub(text).replacingOccurrences(of: "\n", with: " ").prefix(400))
    }

    /// The tests' wants, given back.
    package static func resetForTesting() {
        for (checkout, owner) in owners { census.unwant(owner, root: checkout) }
        owners = [:]
        lastAsked = [:]
        changedPanes = []
    }
}
