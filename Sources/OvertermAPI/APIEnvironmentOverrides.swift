import Foundation

/// An environment's variables given another value in one checkout
/// (API-N5): several worktrees of a repository each run their server on a
/// port of its own, while the committed environment says one `baseUrl`.
/// Kept in Overterm's own folder (`AppEnvironment.apiOverridesFile`), by
/// the collection's folder — a worktree's own — and the environment's
/// name; never written into a `.bru` (CLAUDE.md: the collection's files
/// are Bruno's). A secret isn't overridden here: its value is the
/// keychain's, kept by the same folder already. One for the app.
@MainActor
package final class APIEnvironmentOverrides {
    package static let shared = APIEnvironmentOverrides(url: AppEnvironment.apiOverridesFile)

    /// The file: collection folder → environment → variable → value.
    private typealias Table = [String: [String: [String: String]]]

    package let url: URL
    private var table: Table?

    package init(url: URL) {
        self.url = url
    }

    /// The key a collection is kept by: its folder, links resolved.
    package nonisolated static func key(_ collection: URL) -> String { collection.resolvingSymlinksInPath().standardizedFileURL.path }

    private func load() -> Table {
        if let table { return table }
        let read = (try? Data(contentsOf: url)).flatMap { try? JSONDecoder().decode(Table.self, from: $0) } ?? [:]
        table = read
        return read
    }

    /// The values `environment` has in this checkout's `collection`, by name.
    package func values(collection: URL, environment: String) -> [String: String] {
        load()[Self.key(collection)]?[environment] ?? [:]
    }

    /// `name` given `value` here; nil takes the override away, the file's
    /// value back. Written at once.
    package func set(_ value: String?, name: String, environment: String, collection: URL) {
        var all = load()
        let key = Self.key(collection)
        var variables = all[key]?[environment] ?? [:]
        guard variables[name] != value else { return }
        variables[name] = value
        var environments = all[key] ?? [:]
        environments[environment] = variables.isEmpty ? nil : variables
        all[key] = environments.isEmpty ? nil : environments
        table = all
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(all) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: url, options: .atomic)
    }
}
