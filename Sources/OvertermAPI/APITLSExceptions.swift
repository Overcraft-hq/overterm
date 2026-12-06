import Foundation

/// The hosts whose TLS certificates aren't checked, a collection's own —
/// a local HTTPS server with a self-signed certificate, say — while every
/// other request is checked as Settings ▸ API Client says. Kept in
/// Overterm's own folder (`AppEnvironment.supportDirectory`, an isolated
/// run's own), never in the collection's files: whether to trust a server
/// is this Mac's call, not the repository's.
///
/// The file is the truth, not this object: every read looks at it again
/// (parsed only when it changed), and every change reads it before writing.
/// Each window and each agent's workspace asks, so an exception taken off
/// in one is off in all of them — an agent's `api_send` too — at once,
/// and one window never writes back another's stale map.
@MainActor
package final class APITLSExceptions {
    /// The app's — every workspace's unless a test hands its own.
    package static let shared = APITLSExceptions()

    package let file: URL
    /// Collection root's path → its hosts, lowercased, as last read.
    private var hosts: [String: Set<String>] = [:]
    /// What the file was when `hosts` was read from it.
    private var readStamp: Stamp?

    private struct Stamp: Equatable {
        let inode: Int?
        let modified: Date?
        let size: Int?
    }

    package nonisolated static var defaultFile: URL {
        AppEnvironment.supportDirectory.appendingPathComponent("API/RelaxedTLS.json")
    }

    package init(file: URL = APITLSExceptions.defaultFile) {
        self.file = file
    }

    private static func key(_ collection: URL) -> String { collection.standardizedFileURL.path }

    /// Reads the file again when it isn't the one read last: an atomic
    /// write is a new file, so its inode tells even two writes in a tick.
    private func refresh() {
        let attributes = try? FileManager.default.attributesOfItem(atPath: file.path)
        let stamp = Stamp(
            inode: (attributes?[.systemFileNumber] as? NSNumber)?.intValue, modified: attributes?[.modificationDate] as? Date,
            size: (attributes?[.size] as? NSNumber)?.intValue)
        guard stamp != readStamp else { return }
        readStamp = stamp
        let stored = (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([String: [String]].self, from: $0) } ?? [:]
        hosts = stored.mapValues { Set($0) }
    }

    /// The hosts not checked for `collection`.
    package func relaxed(in collection: URL?) -> Set<String> {
        guard let collection else { return [] }
        refresh()
        return hosts[Self.key(collection)] ?? []
    }

    package func isRelaxed(_ host: String, in collection: URL?) -> Bool {
        relaxed(in: collection).contains(host.lowercased())
    }

    package func set(_ relaxed: Bool, host: String, in collection: URL) throws {
        let host = host.lowercased()
        guard !host.isEmpty else { return }
        // Whatever another window wrote since: changed, not overwritten.
        refresh()
        var set = hosts[Self.key(collection)] ?? []
        if relaxed { set.insert(host) } else { set.remove(host) }
        hosts[Self.key(collection)] = set.isEmpty ? nil : set
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(hosts.mapValues { $0.sorted() }).write(to: file, options: .atomic)
        // Read back as written, next time.
        readStamp = nil
    }
}
