import Foundation

/// The hosts whose TLS certificates aren't checked, a collection's own —
/// a local HTTPS server with a self-signed certificate, say — while every
/// other request is checked as Settings ▸ API Client says. Kept in
/// Overterm's own folder (`AppEnvironment.supportDirectory`, an isolated
/// run's own), never in the collection's files: whether to trust a server
/// is this Mac's call, not the repository's.
@MainActor
package final class APITLSExceptions {
    package let file: URL
    /// Collection root's path → its hosts, lowercased.
    private var hosts: [String: Set<String>]

    package nonisolated static var defaultFile: URL {
        AppEnvironment.supportDirectory.appendingPathComponent("API/RelaxedTLS.json")
    }

    package init(file: URL = APITLSExceptions.defaultFile) {
        self.file = file
        let stored = (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([String: [String]].self, from: $0) } ?? [:]
        hosts = stored.mapValues { Set($0) }
    }

    private static func key(_ collection: URL) -> String { collection.standardizedFileURL.path }

    /// The hosts not checked for `collection`.
    package func relaxed(in collection: URL?) -> Set<String> {
        guard let collection else { return [] }
        return hosts[Self.key(collection)] ?? []
    }

    package func isRelaxed(_ host: String, in collection: URL?) -> Bool {
        relaxed(in: collection).contains(host.lowercased())
    }

    package func set(_ relaxed: Bool, host: String, in collection: URL) throws {
        let host = host.lowercased()
        guard !host.isEmpty else { return }
        var set = hosts[Self.key(collection)] ?? []
        if relaxed { set.insert(host) } else { set.remove(host) }
        hosts[Self.key(collection)] = set.isEmpty ? nil : set
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(hosts.mapValues { $0.sorted() }).write(to: file, options: .atomic)
    }
}
