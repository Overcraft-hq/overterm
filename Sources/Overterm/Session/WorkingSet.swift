import Foundation

/// What a checkout is worked with (FLOW-N5, a first slice): its browser
/// pages, its API collection's environment, a database connection, its
/// compose project — remembered on a press, put back by one palette
/// action. Kept in Overterm's folder (`AppEnvironment.workingSetsFile`),
/// by the checkout's real path; never in the checkout.
package struct WorkingSet: Codable, Equatable, Sendable {
    /// At most this many pages are kept.
    package static let maxPages = 8

    package var checkout: String
    /// The pages' addresses cut to their scheme, host, port and first path
    /// segment — a token in an address is never written to disk.
    package var pages: [String] = []
    package var apiEnvironment: String?
    package var database: UUID?
    package var databaseName: String?
    package var composeProject: String?
    package var saved: Date

    package init(
        checkout: String, pages: [URL] = [], apiEnvironment: String? = nil, database: UUID? = nil, databaseName: String? = nil, composeProject: String? = nil,
        saved: Date = Date()
    ) {
        self.checkout = checkout
        var seen = Set<String>()
        self.pages = Array(pages.compactMap(Self.kept).filter { seen.insert($0).inserted }.prefix(Self.maxPages))
        self.apiEnvironment = apiEnvironment
        self.database = database
        self.databaseName = databaseName
        self.composeProject = composeProject
        self.saved = saved
    }

    /// An address as it is kept: http(s) only, its scheme, host, port and
    /// first path segment — `http://localhost:3000/orders/42?token=…` is
    /// kept as `http://localhost:3000/orders`: an id, a token or a name
    /// further down the path is never written to disk. Pure.
    package static func kept(_ url: URL) -> String? {
        guard let given = URLComponents(url: url, resolvingAgainstBaseURL: false), let scheme = given.scheme?.lowercased(),
            ["http", "https"].contains(scheme), let host = given.percentEncodedHost, !host.isEmpty
        else { return nil }
        var parts = URLComponents()
        parts.scheme = scheme
        parts.percentEncodedHost = host
        parts.port = given.port
        if let first = given.percentEncodedPath.split(separator: "/", omittingEmptySubsequences: true).first {
            parts.percentEncodedPath = "/" + first
        }
        return parts.string
    }

    /// The connection to show among `connections`: the one kept by its id;
    /// by name only for a set kept without one — another connection that
    /// took the name of a removed one is never shown in its place. Pure.
    package func databaseConnection(among connections: [(id: UUID, name: String)]) -> UUID? {
        if let database { return connections.first { $0.id == database }?.id }
        guard let databaseName else { return nil }
        return connections.first { $0.name == databaseName }?.id
    }

    package var isEmpty: Bool { pages.isEmpty && apiEnvironment == nil && database == nil && composeProject == nil }

    /// What it puts back, a line each — the sheet's words.
    package var lines: [String] {
        var out: [String] = []
        if !pages.isEmpty { out.append("Browser: " + pages.joined(separator: ", ")) }
        if let apiEnvironment { out.append("API environment: \(apiEnvironment)") }
        if let databaseName { out.append("Database: \(databaseName)") }
        if let composeProject { out.append("Compose project: \(composeProject), shown on the Docker page") }
        return out
    }

    /// A local address's port moved where the checkout's stack runs on
    /// ports of its own (`from` → `to`): `http://localhost:8080/v1` →
    /// `http://localhost:18080/v1`. Nil when it isn't local or its port
    /// didn't move. Pure.
    package static func followed(_ value: String, moves: [Int: Int]) -> String? {
        let local: Set<String> = ["localhost", "127.0.0.1", "0.0.0.0", "::1"]
        guard var parts = URLComponents(string: value.trimmingCharacters(in: .whitespaces)), let host = parts.host?.lowercased(),
            local.contains(host.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))), let port = parts.port, let to = moves[port], to != port
        else { return nil }
        parts.port = to
        return parts.string
    }
}

/// The working sets, one a checkout. One for the app.
@MainActor
package final class WorkingSetStore {
    package static let shared = WorkingSetStore(url: AppEnvironment.workingSetsFile)

    package let url: URL
    private var table: [String: WorkingSet]?

    package init(url: URL) {
        self.url = url
    }

    /// The key a checkout is kept by: its real path.
    package nonisolated static func key(_ checkout: URL) -> String { checkout.resolvingSymlinksInPath().standardizedFileURL.path }

    private func load() -> [String: WorkingSet] {
        if let table { return table }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let read = (try? Data(contentsOf: url)).flatMap { try? decoder.decode([String: WorkingSet].self, from: $0) } ?? [:]
        table = read
        return read
    }

    package func workingSet(for checkout: URL) -> WorkingSet? { load()[Self.key(checkout)] }

    /// Kept, over the one before; written at once, readable by the user only.
    package func remember(_ set: WorkingSet, for checkout: URL) {
        var all = load()
        all[Self.key(checkout)] = set
        table = all
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(all) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        Self.writePrivately(data, to: url)
    }

    /// `data` in `url`, 0600 before a byte is in it: a new file beside it,
    /// made 0600, written, then renamed over it — never readable by others,
    /// not even for a moment, and never half written.
    @discardableResult
    package nonisolated static func writePrivately(_ data: Data, to url: URL) -> Bool {
        let temporary = url.deletingLastPathComponent().appendingPathComponent(".\(url.lastPathComponent).\(UUID().uuidString)")
        let fd = open(temporary.path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { return false }
        var ok = fchmod(fd, 0o600) == 0
        if ok {
            ok = data.withUnsafeBytes { bytes in
                var offset = 0
                while offset < bytes.count {
                    let written = write(fd, bytes.baseAddress! + offset, bytes.count - offset)
                    if written <= 0 { return false }
                    offset += written
                }
                return true
            }
        }
        ok = ok && fsync(fd) == 0
        close(fd)
        guard ok, rename(temporary.path, url.path) == 0 else {
            unlink(temporary.path)
            return false
        }
        return true
    }
}
