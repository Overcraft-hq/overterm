import Foundation

/// An island kept by name (TERM-N2): its tabs, each one's panes as they
/// were split, every pane's folder relative to the checkout it was saved
/// from, its agent or its startup command, and its Kubernetes pin by name.
/// Opened again in any checkout — File ▸ Open Layout…, ⌘K, New Task — as a
/// new island. Kept in Overterm's support folder (`SavedLayouts`), never in
/// a repository. Pure.
package struct SavedLayout: Codable, Equatable, Sendable, Identifiable {
    package var name: String
    /// The island's colour (`TabColor`'s raw value).
    package var color: String?
    package var tabs: [Tab]

    package var id: String { name }

    package init(name: String, color: String? = nil, tabs: [Tab]) {
        self.name = name
        self.color = color
        self.tabs = tabs
    }

    package struct Tab: Codable, Equatable, Sendable {
        package var title: String?
        package var color: String?
        package var panes: Pane
        /// Which pane, in reading order, has the keyboard.
        package var focusedPane: Int?

        package init(title: String? = nil, color: String? = nil, panes: Pane, focusedPane: Int? = nil) {
            self.title = title
            self.color = color
            self.panes = panes
            self.focusedPane = focusedPane
        }
    }

    /// A tab's split tree, `SessionState.PaneLayout`'s shape.
    package indirect enum Pane: Codable, Equatable, Sendable {
        case pane(Leaf)
        case split(axis: String, ratio: Double, first: Pane, second: Pane)

        package init<Item: AnyObject>(_ tree: SplitTree<Item>, leaf: (Item) -> Leaf) {
            switch tree {
            case .leaf(let item): self = .pane(leaf(item))
            case .split(let axis, let ratio, let first, let second):
                self = .split(axis: axis.rawValue, ratio: ratio, first: Pane(first, leaf: leaf), second: Pane(second, leaf: leaf))
            }
        }

        /// Every pane, in reading order.
        package var leaves: [Leaf] {
            switch self {
            case .pane(let leaf): [leaf]
            case .split(_, _, let first, let second): first.leaves + second.leaves
            }
        }

        /// The tree again, `make` building each pane in reading order. An
        /// unknown axis falls back to side by side.
        package func tree<Item: AnyObject>(_ make: (Leaf) -> Item) -> SplitTree<Item> {
            switch self {
            case .pane(let leaf): return .leaf(make(leaf))
            case .split(let axis, let ratio, let first, let second):
                return .split(
                    axis: SplitTree<Item>.Axis(rawValue: axis) ?? .horizontal, ratio: min(max(ratio, 0.05), 0.95), first: first.tree(make),
                    second: second.tree(make))
            }
        }

        /// The same tree with each pane changed (the save sheet's commands).
        package func mapLeaves(_ change: (Int, Leaf) -> Leaf) -> Pane {
            var index = 0
            func walk(_ pane: Pane) -> Pane {
                switch pane {
                case .pane(let leaf):
                    defer { index += 1 }
                    return .pane(change(index, leaf))
                case .split(let axis, let ratio, let first, let second):
                    let a = walk(first)
                    return .split(axis: axis, ratio: ratio, first: a, second: walk(second))
                }
            }
            return walk(self)
        }
    }

    package struct Leaf: Codable, Equatable, Sendable {
        /// Relative to the checkout ("" its root); a folder outside it
        /// absolute, as it was.
        package var folder: String
        package var agent: Agent?
        /// Typed as the pane's shell starts — run, unless the pane is
        /// pinned to a production context (then Return is the person's).
        /// Ignored for an agent's pane: the agent is what starts there.
        package var command: String?
        /// The Kubernetes context the pane was pinned to, by name, and its
        /// namespace: looked up again in the kubeconfigs when opened.
        package var kubeContext: String?
        package var kubeNamespace: String?
        /// Its agent was in its own sandbox (`AgentSandbox`): started so
        /// again, the profile made anew for the checkout it opens in. Nil
        /// in layouts saved before it.
        package var isolation: AgentIsolation?

        package init(
            folder: String = "", agent: Agent? = nil, command: String? = nil, kubeContext: String? = nil, kubeNamespace: String? = nil,
            isolation: AgentIsolation? = nil
        ) {
            self.folder = folder
            self.agent = agent
            self.command = command.flatMap { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : $0 }
            self.kubeContext = kubeContext
            self.kubeNamespace = kubeNamespace
            self.isolation = agent == nil ? nil : isolation
        }
    }

    /// The layout's name trimmed; nil when there is none.
    package static func cleanName(_ name: String) -> String? {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    /// A pane's folder as saved: relative to `checkout` when inside it
    /// ("" its root), else absolute; no folder at all, the checkout's root.
    package static func folder(_ path: String?, relativeTo checkout: String) -> String {
        guard let path, !path.isEmpty else { return "" }
        let root = (checkout as NSString).standardizingPath
        let standard = (path as NSString).standardizingPath
        if standard == root { return "" }
        let prefix = root.hasSuffix("/") ? root : root + "/"
        return standard.hasPrefix(prefix) ? String(standard.dropFirst(prefix.count)) : standard
    }

    /// Where a saved folder is in `checkout`: an absolute one as it is, a
    /// relative one under the checkout — never above it (a `..` is
    /// refused) — and `exists` false for either sends the pane to the
    /// checkout's root.
    package static func resolve(_ folder: String, in checkout: String, exists: (String) -> Bool) -> String {
        let root = (checkout as NSString).standardizingPath
        let candidate: String
        if folder.hasPrefix("/") {
            candidate = (folder as NSString).standardizingPath
        } else {
            let parts = folder.split(separator: "/")
            guard !parts.contains("..") else { return root }
            candidate = folder.isEmpty ? root : (root as NSString).appendingPathComponent(folder)
        }
        return exists(candidate) ? candidate : root
    }

    /// What a pane types as its shell starts: the agent's command, run; else
    /// its startup command, run — or, on a production pin (or a pin that
    /// couldn't be made again), typed and left for the person's Return.
    package static func startInput(agentCommand: String?, command: String?, holdReturn: Bool) -> String? {
        if let agentCommand { return agentCommand + "\n" }
        guard let command = command?.trimmingCharacters(in: .whitespacesAndNewlines), !command.isEmpty else { return nil }
        // One line: a pasted second line would run on its own whatever the pin.
        let line = command.replacingOccurrences(of: "\n", with: " ")
        return holdReturn ? line : line + "\n"
    }

    /// The menu's and ⌘K's line: "3 tabs, 5 panes · 2 agents".
    package var summary: String {
        let panes = tabs.reduce(0) { $0 + $1.panes.leaves.count }
        let agents = tabs.reduce(0) { $0 + $1.panes.leaves.filter { $0.agent != nil }.count }
        var parts = ["\(tabs.count) tab\(tabs.count == 1 ? "" : "s")"]
        if panes > tabs.count { parts[0] += ", \(panes) panes" }
        if agents > 0 { parts.append("\(agents) agent\(agents == 1 ? "" : "s")") }
        return parts.joined(separator: " · ")
    }
}

/// The saved layouts, one file in the support folder
/// (`AppEnvironment.layoutsFile`), ordered by name. A file that can't be
/// read is set aside, never written over (`UnreadableFile`).
package enum SavedLayouts {
    package static func load(from url: URL = AppEnvironment.layoutsFile) -> [SavedLayout] {
        guard let data = try? Data(contentsOf: url) else { return [] }
        guard let layouts = try? JSONDecoder().decode([SavedLayout].self, from: data) else {
            UnreadableFile.setAside(url)
            return []
        }
        return layouts.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Kept under its name: one of that name already there is replaced.
    package static func save(_ layout: SavedLayout, to url: URL = AppEnvironment.layoutsFile) throws {
        var layouts = load(from: url).filter { $0.name != layout.name }
        layouts.append(layout)
        try write(layouts, to: url)
    }

    package static func remove(named name: String, from url: URL = AppEnvironment.layoutsFile) throws {
        try write(load(from: url).filter { $0.name != name }, to: url)
    }

    private static func write(_ layouts: [SavedLayout], to url: URL) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(layouts.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending })
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        // Startup commands are the person's own lines: readable by them alone.
        try data.write(to: url, options: .atomic)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }
}
