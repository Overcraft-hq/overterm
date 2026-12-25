import Foundation

/// A part of the catalog, read on its own.
package enum CatalogPart: Hashable, Sendable {
    case schemas
    case tables(String)
    case columns(String)
}

/// Why a part of a catalog isn't there: what the server said, or that the
/// read was stopped — which is no error.
package struct CatalogGap: Equatable, Sendable {
    /// The server's words, their secrets masked; nil: the read was cancelled.
    package let words: String?

    package init(words: String?) { self.words = words }

    package var said: String { words ?? "the read was stopped." }
}

/// The catalog's reads. One that throws is kept as a gap beside the schema
/// it is of, never as an empty list: "No tables" is said only when the
/// server said so, and the next asker reads again.
extension DatabaseSession {
    /// An error as it may be shown: the server's words, a password, a
    /// URL's userinfo and token shapes masked.
    package nonisolated static func said(_ error: Error) -> String { DatabaseAgentBrief.masked(error.localizedDescription) }

    /// Whether an error only says that nobody waits any more.
    package nonisolated static func isCancelled(_ error: Error) -> Bool {
        error is CancellationError || (error as? URLError)?.code == .cancelled || Task.isCancelled
    }

    private func isCurrent(_ driver: any DatabaseDriver) -> Bool { self.driver.map { $0 === driver } ?? false }

    /// What a failed read leaves: nil when the session was closed or
    /// opened again under it. A connection that went is marked lost, as a
    /// statement's is, so Reconnect — not a dead driver — answers Retry.
    func gap(for error: Error, from driver: any DatabaseDriver) async -> CatalogGap? {
        guard isCurrent(driver) else { return nil }
        if Self.isCancelled(error) { return CatalogGap(words: nil) }
        let words = Self.said(error)
        if Self.isConnectionLost(error) { await markLost(error) }
        return CatalogGap(words: words)
    }

    /// One read of the driver's catalog; nil leaves its gap, if it has one.
    private func readCatalog<Read: Sendable>(
        _ part: CatalogPart, from driver: any DatabaseDriver, _ read: @Sendable (any DatabaseDriver) async throws -> Read
    ) async -> Read? {
        catalogReads += 1
        do {
            let found = try await read(driver)
            guard isCurrent(driver) else { return nil }
            if gaps[part] != nil { gaps[part] = nil }
            return found
        } catch {
            if let gap = await gap(for: error, from: driver) { gaps[part] = gap }
            return nil
        }
    }

    /// The schema list, read now. One that fails keeps the list as it was.
    func readSchemas() async {
        guard let driver else { return }
        guard let read = await readCatalog(.schemas, from: driver, { try await $0.schemas() }) else {
            schemasStale = true
            return
        }
        schemas = read
        schemasStale = false
        schema = schema ?? Self.startingSchema(connection, schemas: schemas)
    }

    /// A part read once for everybody who asks while it is: the read is
    /// nobody's own, so no asker's cancelling stops it.
    private func load(_ part: CatalogPart, _ read: @escaping @MainActor (any DatabaseDriver) async -> Void) async {
        if let going = loads[part] { return await going.value }
        guard let driver else { return }
        let load = Task { await read(driver) }
        loads[part] = load
        await load.value
        if loads[part] == load { loads[part] = nil }
    }

    package func loadTables(_ schema: String) async {
        guard tables[schema] == nil else { return }
        await load(.tables(schema)) { [self] driver in
            // A change that lands while this reads makes what it read old: read again.
            for _ in 0..<3 {
                let generation = catalogGeneration
                guard let read = await readCatalog(.tables(schema), from: driver, { try await $0.tables(in: schema) }) else { return }
                if generation == catalogGeneration {
                    tables[schema] = read
                    return
                }
            }
        }
    }

    /// Every column of a schema, once: the tree's and completion's.
    package func loadColumns(_ schema: String) async {
        guard columns[schema] == nil else { return }
        await load(.columns(schema)) { [self] driver in
            for _ in 0..<3 {
                let generation = catalogGeneration
                guard let read = await readCatalog(.columns(schema), from: driver, { try await $0.columns(in: schema) }) else { return }
                if generation == catalogGeneration {
                    columns[schema] = read
                    return
                }
            }
        }
    }

    /// A schema's tables, then — only once they are read — their columns.
    package func loadSchema(_ schema: String) async {
        await loadTables(schema)
        if tables[schema] != nil { await loadColumns(schema) }
    }

    /// Whether a read of the schema failed: completion asks no more of it
    /// at every key — Retry, its row opened again or a reconnect does.
    package func failed(_ schema: String) -> Bool {
        gaps[.tables(schema)]?.words != nil || gaps[.columns(schema)]?.words != nil
    }

    /// Whether the schema's reads have answered, one way or the other.
    package func settled(_ schema: String) -> Bool { failed(schema) || (tables[schema] != nil && columns[schema] != nil) }
}
