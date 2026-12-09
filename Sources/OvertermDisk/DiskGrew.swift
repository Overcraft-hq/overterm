import Foundation

// MARK: - What Grew (docs/design/disk/analysis.md, 6.10, stage 5)

/// The census's aggregate at a moment: bytes per checkout and class, per
/// tool, per agent, and what was Elsewhere — nothing below a class, so no
/// folder's name inside a checkout and no path outside one is kept. A
/// checkout is identified by its path (a checkout Overterm knows) and said
/// by its name. Taken from readings the page already made, never a walk
/// of its own.
package struct DiskCheckpoint: Codable, Equatable, Sendable {
    /// A checkout's bytes by class, from one whole reading.
    package struct Checkout: Codable, Equatable, Sendable {
        package var path: String
        /// "repository · branch", as the list says it.
        package var name: String
        /// By `DiskGrowth.classes`' keys: build, dependencies, cache, source, other.
        package var classes: [String: Int64]
        package var total: Int64

        package init(path: String, name: String, classes: [String: Int64], total: Int64) {
            self.path = path
            self.name = name
            self.classes = classes
            self.total = total
        }
    }

    /// A tool's or an agent's bytes, by its row's id.
    package struct Part: Codable, Equatable, Sendable {
        package var id: String
        package var name: String
        package var bytes: Int64

        package init(id: String, name: String, bytes: Int64) {
            self.id = id
            self.name = name
            self.bytes = bytes
        }
    }

    package var date: Date
    package var checkouts: [Checkout]
    /// Nil: Tools wasn't measured whole for it.
    package var tools: [Part]?
    /// Nil: Agents wasn't measured whole for it.
    package var agents: [Part]?
    /// The volume's used space less everything listed; nil: not every
    /// part was read.
    package var elsewhere: Int64?

    package init(date: Date, checkouts: [Checkout] = [], tools: [Part]? = nil, agents: [Part]? = nil, elsewhere: Int64? = nil) {
        self.date = date
        self.checkouts = checkouts
        self.tools = tools
        self.agents = agents
        self.elsewhere = elsewhere
    }

    package var isEmpty: Bool { checkouts.isEmpty && tools == nil && agents == nil && elsewhere == nil }

    /// The same figures, whenever taken.
    package func sameFigures(as other: DiskCheckpoint) -> Bool {
        var mine = self
        mine.date = other.date
        return mine == other
    }

    /// `newer` laid over this one: its parts where it has them, this one's
    /// where it doesn't (a checkout it didn't read, Tools it didn't
    /// measure), its date.
    package func merged(with newer: DiskCheckpoint) -> DiskCheckpoint {
        var out = newer
        let read = Set(newer.checkouts.map(\.path))
        out.checkouts = newer.checkouts + checkouts.filter { !read.contains($0.path) }
        out.tools = newer.tools ?? tools
        out.agents = newer.agents ?? agents
        out.elsewhere = newer.elsewhere ?? elsewhere
        return out
    }
}

/// The checkpoints kept: one file in `AppEnvironment.diskScansDirectory`,
/// 90 days, at most one an hour — the newest of each day once older than
/// two days —, each bounded. Pure but `load`, `save` and `forget`, which
/// read and write that one file, on Disk's history queue.
package enum DiskCheckpoints {
    package static let fileName = "checkpoints.json"
    package static let keepDays: TimeInterval = 90 * 86_400
    /// At most one an hour: a newer reading within it replaces the last.
    package static let every: TimeInterval = 3600
    /// Hourly for this long, then the newest of each day.
    package static let hourlyFor: TimeInterval = 2 * 86_400
    /// The most kept: 48 hourly and 88 daily fit.
    package static let maxCount = 150
    /// A checkpoint's bound: the largest checkouts and tools kept.
    package static let maxCheckouts = 200
    package static let maxParts = 100

    package static func file(in directory: URL) -> URL { directory.appendingPathComponent(fileName) }

    package static func load(from file: URL) -> [DiskCheckpoint] {
        guard let data = try? Data(contentsOf: file) else { return [] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return ((try? decoder.decode([DiskCheckpoint].self, from: data)) ?? []).sorted { $0.date < $1.date }
    }

    package static func save(_ checkpoints: [DiskCheckpoint], to file: URL) {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        guard let data = try? encoder.encode(checkpoints) else { return }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: file, options: .atomic)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }

    /// `disk.history` off: the kept file goes; the session's stay in memory.
    package static func forget(_ file: URL) {
        guard FileManager.default.fileExists(atPath: file.path) else { return }
        try? FileManager.default.removeItem(at: file)
    }

    /// `checkpoint` added: replacing the last when that is under an hour
    /// old (merged, so a part this one didn't read is kept), never when
    /// nothing changed; then pruned. Nil: nothing to write.
    package static func adding(_ checkpoint: DiskCheckpoint, to list: [DiskCheckpoint]) -> [DiskCheckpoint]? {
        guard !checkpoint.isEmpty else { return nil }
        let bounded = bounded(checkpoint)
        var list = list.sorted { $0.date < $1.date }
        if let last = list.last, bounded.date.timeIntervalSince(last.date) < every {
            let merged = last.merged(with: bounded)
            if merged.sameFigures(as: last) { return nil }
            list[list.count - 1] = merged
        } else {
            list.append(bounded)
        }
        return pruned(list, now: bounded.date)
    }

    /// 90 days; hourly for two days, then the newest of each day; at most
    /// `maxCount`, the oldest going first.
    package static func pruned(_ list: [DiskCheckpoint], now: Date) -> [DiskCheckpoint] {
        let kept = list.filter { now.timeIntervalSince($0.date) <= keepDays }.sorted { $0.date < $1.date }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone.current
        var out: [DiskCheckpoint] = []
        var days: Set<DateComponents> = []
        for checkpoint in kept.reversed() {
            if now.timeIntervalSince(checkpoint.date) <= hourlyFor {
                out.append(checkpoint)
                continue
            }
            let day = calendar.dateComponents([.year, .month, .day], from: checkpoint.date)
            if days.insert(day).inserted { out.append(checkpoint) }
        }
        return Array(out.prefix(maxCount).reversed())
    }

    /// The largest checkouts and parts kept, the rest left out.
    package static func bounded(_ checkpoint: DiskCheckpoint) -> DiskCheckpoint {
        var out = checkpoint
        if out.checkouts.count > maxCheckouts { out.checkouts = Array(out.checkouts.sorted { $0.total > $1.total }.prefix(maxCheckouts)) }
        if let tools = out.tools, tools.count > maxParts { out.tools = Array(tools.sorted { $0.bytes > $1.bytes }.prefix(maxParts)) }
        if let agents = out.agents, agents.count > maxParts { out.agents = Array(agents.sorted { $0.bytes > $1.bytes }.prefix(maxParts)) }
        return out
    }

    /// The checkpoint compared with: the newest a day old or more when
    /// there is one, else the oldest (as Folders' history chooses).
    package static func baseline(in list: [DiskCheckpoint], now: Date) -> DiskCheckpoint? {
        let earlier = list.filter { $0.date <= now }
        return earlier.last { now.timeIntervalSince($0.date) >= DiskHistory.baselineAge } ?? earlier.first
    }
}

/// A line of What Grew: one checkout's class, a tool, an agent, or
/// Elsewhere — two readings of the same thing, never a cause.
package struct DiskGrowthRow: Identifiable, Equatable, Sendable {
    package enum Kind: String, Equatable, Sendable { case checkout, tool, agent, elsewhere }

    package var id: String
    package var kind: Kind
    /// "app · main — Build output", "Docker build cache", "Elsewhere".
    package var name: String
    /// The class's key for a checkout's line.
    package var diskClass: String?
    /// The checkout's path, or the tool's row id.
    package var target: String?
    /// Nil: not listed at the checkpoint.
    package var before: Int64?
    package var now: Int64

    package var delta: Int64? { before.map { now - $0 } }

    package init(id: String, kind: Kind, name: String, diskClass: String? = nil, target: String? = nil, before: Int64?, now: Int64) {
        self.id = id
        self.kind = kind
        self.name = name
        self.diskClass = diskClass
        self.target = target
        self.before = before
        self.now = now
    }
}

/// What grew between a checkpoint and now. Pure.
package enum DiskGrowth {
    /// A checkout's classes as a checkpoint keys them, with their words.
    package static let classes: [(key: String, title: String)] = [
        ("build", "Build output"), ("dependencies", "Dependencies"), ("cache", "Cache"), ("source", "Source and git"), ("other", "Other"),
    ]

    package static func title(ofClass key: String) -> String { classes.first { $0.key == key }?.title ?? key }

    /// Smaller moves are noise, as Folders' Change says.
    package static var threshold: Int64 { DiskHistory.threshold }

    /// Every line that moved by `threshold` or more between `then` and
    /// `now`, largest growth first, then what shrank; then what `now`
    /// lists that `then` didn't (its size, no change said). A checkout or
    /// a part `now` doesn't list is left out: not listed is not removed.
    package static func rows(now: DiskCheckpoint, since then: DiskCheckpoint) -> [DiskGrowthRow] {
        var moved: [DiskGrowthRow] = []
        var unlisted: [DiskGrowthRow] = []
        let before = Dictionary(then.checkouts.map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
        for checkout in now.checkouts {
            guard let old = before[checkout.path] else {
                if checkout.total >= threshold {
                    unlisted.append(
                        DiskGrowthRow(id: "grew:checkout:" + checkout.path, kind: .checkout, name: checkout.name, target: checkout.path, before: nil, now: checkout.total))
                }
                continue
            }
            for (key, title) in classes {
                let was = old.classes[key] ?? 0
                let is_ = checkout.classes[key] ?? 0
                guard abs(is_ - was) >= threshold else { continue }
                moved.append(
                    DiskGrowthRow(
                        id: "grew:checkout:\(key):" + checkout.path, kind: .checkout, name: checkout.name + " — " + title, diskClass: key, target: checkout.path,
                        before: was, now: is_))
            }
        }
        func parts(_ kind: DiskGrowthRow.Kind, _ now: [DiskCheckpoint.Part]?, _ then: [DiskCheckpoint.Part]?) {
            guard let now, let then else { return }
            let before = Dictionary(then.map { ($0.id, $0.bytes) }, uniquingKeysWith: { first, _ in first })
            for part in now {
                guard let was = before[part.id] else {
                    if part.bytes >= threshold {
                        unlisted.append(DiskGrowthRow(id: "grew:\(kind.rawValue):" + part.id, kind: kind, name: part.name, target: part.id, before: nil, now: part.bytes))
                    }
                    continue
                }
                guard abs(part.bytes - was) >= threshold else { continue }
                moved.append(DiskGrowthRow(id: "grew:\(kind.rawValue):" + part.id, kind: kind, name: part.name, target: part.id, before: was, now: part.bytes))
            }
        }
        parts(.tool, now.tools, then.tools)
        parts(.agent, now.agents, then.agents)
        if let is_ = now.elsewhere, let was = then.elsewhere, abs(is_ - was) >= threshold {
            moved.append(DiskGrowthRow(id: "grew:elsewhere", kind: .elsewhere, name: "Elsewhere — not read", before: was, now: is_))
        }
        return moved.sorted { ($0.delta ?? 0, $1.id) > ($1.delta ?? 0, $0.id) } + unlisted.sorted { $0.now > $1.now }
    }

    /// "since yesterday", "since today 09:12", "since Dec 1".
    package static func since(_ date: Date, now: Date) -> String {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone.current
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = calendar.timeZone
        formatter.dateFormat = "HH:mm"
        let time = formatter.string(from: date)
        if calendar.isDate(date, inSameDayAs: now) { return "since today " + time }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) { return "since yesterday" }
        return "since " + date.formatted(.dateTime.locale(Locale(identifier: "en_US")).month(.abbreviated).day())
    }

    /// The section's one sentence: the class that grew most across the
    /// checkouts — "+9.1 GB of build output since yesterday" —, else the
    /// line that grew most, else that nothing moved.
    package static func summary(_ rows: [DiskGrowthRow], since date: Date, now: Date) -> String {
        let when = since(date, now: now)
        var byClass: [String: Int64] = [:]
        for row in rows where row.kind == .checkout {
            guard let key = row.diskClass, let delta = row.delta else { continue }
            byClass[key, default: 0] += delta
        }
        let grownClass = byClass.filter { $0.value >= threshold }.max { ($0.value, $1.key) < ($1.value, $0.key) }
        let grownLine = rows.filter { ($0.delta ?? 0) >= threshold && $0.kind != .checkout }.max { ($0.delta ?? 0) < ($1.delta ?? 0) }
        if let grownClass, grownClass.value >= (grownLine?.delta ?? 0) {
            return "\(DiskBytes.delta(grownClass.value)) of \(title(ofClass: grownClass.key).lowercased()) \(when)"
        }
        if let grownLine, let delta = grownLine.delta { return "\(grownLine.name) \(DiskBytes.delta(delta)) \(when)" }
        if rows.contains(where: { $0.delta != nil }) { return "Nothing grew by \(DiskBytes.text(threshold)) or more \(when) — some shrank" }
        return "Nothing grew or shrank by \(DiskBytes.text(threshold)) or more \(when)"
    }
}
