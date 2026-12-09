import Foundation

// MARK: - A kept scan across launches (docs/design/disk/analysis.md, stage 6)

/// Checkouts' last whole readings, kept so the page shows them at the next
/// launch — each said with its age — until the census reads that checkout
/// again. What is kept is what a checkpoint keeps (6.10, D-14): bytes by
/// checkout and class, the checkout by its path, the reading's date —
/// never a folder's name below a class, no file count, no modification
/// time. A kept figure is never a checkpoint's, never What Grew's "now",
/// never anything an agent reads: those want a reading of this launch.
package struct DiskKeptReading: Codable, Equatable, Sendable {
    package var path: String
    /// When the census read it.
    package var date: Date
    package var size: Int64
    package var frees: Int64?
    package var build: Int64
    package var dependencies: Int64
    package var cache: Int64
    package var source: Int64
    package var other: Int64
    /// Known checkouts inside it, counted on their own rows, by path; and
    /// its reading whole with them.
    package var covers: [String]
    package var wholeSize: Int64?
    package var wholeFrees: Int64?

    package init(path: String, date: Date, figures: DiskCheckoutFigures) {
        self.path = path
        self.date = date
        size = figures.size
        frees = figures.frees
        build = figures.build
        dependencies = figures.dependencies
        cache = figures.cache
        source = figures.source
        other = figures.other
        covers = figures.covers.sorted()
        wholeSize = figures.wholeSize
        wholeFrees = figures.wholeFrees
    }

    /// As a row's figures: marked kept, with its date.
    package var figures: DiskCheckoutFigures {
        var figures = DiskCheckoutFigures(
            size: size, frees: frees, partial: false, build: build, dependencies: dependencies, cache: cache, source: source, other: other, nested: covers.count)
        figures.covers = Set(covers)
        figures.wholeSize = wholeSize
        figures.wholeFrees = wholeFrees
        figures.kept = date
        return figures
    }
}

/// The kept readings: one file in `AppEnvironment.diskScansDirectory`,
/// 0600, while `disk.keptReadings` is on. Pure but `load`, `save` and
/// `forget`, which read and write that one file, on Disk's history queue.
package enum DiskKept {
    package static let fileName = "readings.json"
    /// A reading older than this isn't shown, and goes.
    package static let keepDays: TimeInterval = 30 * 86_400
    /// The most checkouts kept: the newest readings.
    package static let maxCheckouts = 200

    package static func file(in directory: URL) -> URL { directory.appendingPathComponent(fileName) }

    package static func load(from file: URL, now: Date = Date()) -> [DiskKeptReading] {
        guard let data = try? Data(contentsOf: file) else { return [] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return pruned((try? decoder.decode([DiskKeptReading].self, from: data)) ?? [], now: now)
    }

    package static func save(_ readings: [DiskKeptReading], to file: URL) {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        guard let data = try? encoder.encode(readings) else { return }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: file, options: .atomic)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }

    /// `disk.keptReadings` off: the file goes.
    package static func forget(_ file: URL) {
        guard FileManager.default.fileExists(atPath: file.path) else { return }
        try? FileManager.default.removeItem(at: file)
    }

    /// What a page read whole this launch, as kept readings: a partial,
    /// stale or kept figure is not one.
    package static func readings(_ figures: [String: DiskCheckoutFigures], at: [String: Date]) -> [DiskKeptReading] {
        figures.compactMap { path, figures in
            guard !figures.partial, !figures.stale, figures.kept == nil, let date = at[path] else { return nil }
            return DiskKeptReading(path: path, date: date, figures: figures)
        }
    }

    /// `newer` laid over `list` by path; nil when nothing changed.
    package static func merging(_ newer: [DiskKeptReading], into list: [DiskKeptReading], now: Date) -> [DiskKeptReading]? {
        guard !newer.isEmpty else { return nil }
        var byPath = Dictionary(list.map { ($0.path, $0) }, uniquingKeysWith: { a, b in a.date > b.date ? a : b })
        var changed = false
        for reading in newer where byPath[reading.path].map({ $0.date < reading.date && $0 != reading }) ?? true {
            byPath[reading.path] = reading
            changed = true
        }
        guard changed else { return nil }
        return pruned(Array(byPath.values), now: now)
    }

    /// 30 days, at most `maxCheckouts`, the newest kept; by path.
    package static func pruned(_ list: [DiskKeptReading], now: Date) -> [DiskKeptReading] {
        let fresh = list.filter { now.timeIntervalSince($0.date) <= keepDays && $0.date <= now.addingTimeInterval(60) }
        return Array(fresh.sorted { $0.date > $1.date }.prefix(maxCheckouts)).sorted { $0.path < $1.path }
    }
}
