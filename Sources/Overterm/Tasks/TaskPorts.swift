import Foundation

/// A repository's port block setting (ACT-N1, D-8 (b)): off by default;
/// when on, New Task reserves `size` ports for each new checkout and its
/// panes get `PORT` — the block's first — and each variable named here,
/// the next ones in order. Kept with the rest of the repository's setup in
/// Overterm's support folder (D-7 (a)), never in the repository.
package struct TaskPorts: Codable, Equatable, Sendable {
    package var enabled = false
    /// How many ports a checkout's block holds.
    package var size = TaskPorts.defaultSize
    /// Variables beyond `PORT`, each given the next port of the block.
    package var variables: [String] = []

    package static let defaultSize = 10
    package static let sizes = 2...100

    package init(enabled: Bool = false, size: Int = TaskPorts.defaultSize, variables: [String] = []) {
        self.enabled = enabled
        self.size = size
        self.variables = variables
    }

    private enum CodingKeys: String, CodingKey { case enabled, size, variables }

    package init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try container.decodeIfPresent(Bool.self, forKey: .enabled) ?? false
        size = try container.decodeIfPresent(Int.self, forKey: .size) ?? Self.defaultSize
        variables = try container.decodeIfPresent([String].self, forKey: .variables) ?? []
    }

    /// The sheet's field: names by commas, spaces or new lines, each once,
    /// in order; `PORT` itself left out, as it is always given. Pure.
    package static func variables(_ field: String) -> [String] {
        var seen: Set<String> = []
        var names: [String] = []
        for part in field.split(whereSeparator: { $0 == "," || $0 == " " || $0.isNewline }) {
            let name = String(part)
            guard name != "PORT", seen.insert(name).inserted else { continue }
            names.append(name)
        }
        return names
    }

    /// Whether `name` is a variable a shell takes: letters, digits and
    /// `_`, not starting with a digit; never one of Overterm's own. Pure.
    package static func isVariableName(_ name: String) -> Bool {
        guard let first = name.unicodeScalars.first, !name.hasPrefix("OVERTERM_") else { return false }
        func letter(_ c: Unicode.Scalar) -> Bool { (c >= "A" && c <= "Z") || (c >= "a" && c <= "z") || c == "_" }
        return letter(first) && name.unicodeScalars.allSatisfy { letter($0) || ($0 >= "0" && $0 <= "9") }
    }

    /// Why the setting can't be kept as it is, or nil. Pure.
    package var problem: String? {
        guard enabled else { return nil }
        guard Self.sizes.contains(size) else { return "A port block holds \(Self.sizes.lowerBound) to \(Self.sizes.upperBound) ports." }
        if let bad = variables.first(where: { !Self.isVariableName($0) }) { return "“\(bad)” isn’t a variable name a shell takes." }
        if variables.count >= size { return "\(variables.count + 1) variables need a block of at least \(variables.count + 1) ports." }
        return nil
    }
}

/// One checkout's reserved block: its ports from `start`, and what its
/// panes are given.
package struct TaskPortBlock: Codable, Equatable, Sendable, Identifiable {
    /// The checkout's folder, standardized.
    package var worktree: String
    /// Its repository's main checkout, standardized.
    package var repo: String
    /// What it is called where it is shown: its branch, else its folder's name.
    package var name: String
    package var start: Int
    package var size: Int
    package var variables: [String]

    package init(worktree: String, repo: String, name: String, start: Int, size: Int, variables: [String] = []) {
        self.worktree = worktree
        self.repo = repo
        self.name = name
        self.start = start
        self.size = size
        self.variables = variables
    }

    package var id: String { worktree }
    package var end: Int { start + size - 1 }
    package var range: ClosedRange<Int> { start...end }
    package var span: String { "\(start)–\(end)" }

    /// The variable carrying the whole block, for a tool that wants more.
    package static let rangeVariable = "OVERTERM_PORT_RANGE"

    /// What its panes' shells start with: `PORT` the first port, each named
    /// variable the next, and the whole block. Pure.
    package var environment: [String: String] {
        var environment = ["PORT": String(start), Self.rangeVariable: "\(start)-\(end)"]
        for (offset, name) in variables.enumerated() where offset + 1 < size {
            environment[name] = String(start + offset + 1)
        }
        return environment
    }

    /// The variable `port` is given as, nil for one of the block's spares.
    package func variable(for port: Int) -> String? {
        guard range.contains(port) else { return nil }
        if port == start { return "PORT" }
        let index = port - start - 1
        return variables.indices.contains(index) ? variables[index] : nil
    }

    /// Whether `directory` is in the checkout.
    package func contains(directory: String) -> Bool {
        let folder = URL(fileURLWithPath: directory).standardizedFileURL.path
        return folder == worktree || folder.hasPrefix(worktree + "/")
    }
}

/// Where blocks come from, and how a free one is found. Pure but for
/// `listening`, which reads the census's latest snapshot.
package enum TaskPortAllocation {
    /// Above the ports frameworks pick by default (3000, 5173, 8080…) and
    /// below macOS's ephemeral range (49152–65535), so a block is never
    /// handed out as some connection's local port.
    package static let range = 42000...48999

    /// The lowest block of `size` ports in `within` that overlaps no
    /// reserved block and holds no busy port; nil when none is left.
    package static func allocate(
        size: Int, reserved: [ClosedRange<Int>], within: ClosedRange<Int> = range, isBusy: (Int) -> Bool = { _ in false }
    ) -> ClosedRange<Int>? {
        guard size > 0 else { return nil }
        let sorted = reserved.sorted { $0.lowerBound < $1.lowerBound }
        var start = within.lowerBound
        // Each pass moves `start` past something, so this ends.
        while start + size - 1 <= within.upperBound {
            let block = start...(start + size - 1)
            if let clash = sorted.first(where: { $0.overlaps(block) }) {
                start = clash.upperBound + 1
                continue
            }
            if let busy = block.last(where: isBusy) {
                start = busy + 1
                continue
            }
            return block
        }
        return nil
    }

    /// The TCP ports the census's latest snapshot has the user's
    /// processes listening on: what a new block steers around. Never a scan
    /// of its own (one census per tick); whatever binds later is
    /// Activity's to say.
    @MainActor
    package static func listening(in snapshot: ActivitySnapshot? = ActivityMonitor.shared.snapshot) -> Set<Int> {
        guard let snapshot else { return [] }
        var ports: Set<Int> = []
        for facts in snapshot.facts.values {
            for record in facts.sockets?.records ?? [] where record.isListening { ports.insert(Int(record.localPort)) }
        }
        return ports
    }

    /// A line naming the blocks, for Activity's Listening and Tab Info:
    /// "Reserved by New Task: 42000–42009 feat/login, …". Nil for none. Pure.
    package static func summary(_ blocks: [TaskPortBlock]) -> String? {
        guard !blocks.isEmpty else { return nil }
        let listed = blocks.sorted { $0.start < $1.start }.map { "\($0.span) \($0.name)" }
        return "Port blocks reserved by New Task: " + listed.joined(separator: ", ") + "."
    }
}

/// The blocks reserved, one a checkout, in `AppEnvironment.taskPortsFile`
/// (0600): read once, written at each change. A block whose checkout is
/// gone is dropped the next time one is reserved, or when its task is
/// archived.
@MainActor
package final class TaskPortReservations: ObservableObject {
    package static let shared = TaskPortReservations()

    @Published package private(set) var blocks: [TaskPortBlock]
    private let file: URL

    package init(file: URL = AppEnvironment.taskPortsFile) {
        self.file = file
        let data = try? Data(contentsOf: file)
        blocks = data.flatMap { try? JSONDecoder().decode([TaskPortBlock].self, from: $0) } ?? []
    }

    /// A block for `worktree`, by `ports`; the one it has, if it has one.
    /// Nil when the setting is off or no block is free. `isBusy` is asked
    /// of each candidate port (a listener now).
    @discardableResult
    package func reserve(
        worktree: URL, repo: URL, name: String, ports: TaskPorts, isBusy: (Int) -> Bool = { _ in false },
        exists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }
    ) -> TaskPortBlock? {
        guard ports.enabled, ports.problem == nil else { return nil }
        let key = worktree.standardizedFileURL.path
        if let held = blocks.first(where: { $0.worktree == key }) { return held }
        var kept = blocks.filter { exists($0.worktree) }
        guard let range = TaskPortAllocation.allocate(size: ports.size, reserved: kept.map(\.range), isBusy: isBusy) else {
            if kept != blocks { save(kept) }
            return nil
        }
        let block = TaskPortBlock(
            worktree: key, repo: repo.standardizedFileURL.path, name: name, start: range.lowerBound, size: ports.size, variables: ports.variables)
        kept.append(block)
        save(kept)
        return block
    }

    /// `worktree`'s block given back.
    package func release(worktree: URL) {
        let key = worktree.standardizedFileURL.path
        guard blocks.contains(where: { $0.worktree == key }) else { return }
        save(blocks.filter { $0.worktree != key })
    }

    /// The blocks whose checkouts are gone given back.
    package func pruneGone(exists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }) {
        let kept = blocks.filter { exists($0.worktree) }
        if kept != blocks { save(kept) }
    }

    /// The block of the checkout `directory` is in.
    package func block(containing directory: String) -> TaskPortBlock? {
        blocks.first { $0.contains(directory: directory) }
    }

    /// What a pane started in `directory` is given; empty outside every block.
    package func environment(forDirectory directory: String) -> [String: String] {
        block(containing: directory)?.environment ?? [:]
    }

    private func save(_ list: [TaskPortBlock]) {
        blocks = list
        do {
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
            try encoder.encode(list).write(to: file, options: .atomic)
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
        } catch {
            // Kept in memory: the panes of this run still get their blocks.
        }
    }
}
