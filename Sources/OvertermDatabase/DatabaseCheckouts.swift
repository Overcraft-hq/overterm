import CryptoKit
import Foundation

/// A compose stack's port, moved for a checkout (`ComposePortStore`): what
/// the stack's file says, and where it listens for this checkout.
package struct DatabasePortMove: Equatable, Hashable, Sendable {
    package var from: Int
    package var to: Int

    package init(from: Int, to: Int) {
        self.from = from
        self.to = to
    }
}

/// Connections bound to a checkout (DB-N5): the binding kept in Overterm's
/// support folder, never the repository; the panel lists a checkout's
/// own first, and an agent's `db_connections` its pane's checkout's. A
/// local connection whose port this checkout's compose stack moved is
/// derived for it — the same settings and secrets, the stack's own port —
/// never saved. Pure but for the file.
package enum DatabaseCheckouts {
    /// The panel's section of the window's checkout.
    package static let sectionTitle = "This Checkout"

    /// A checkout as it is kept: its real path, standardized.
    package static func key(_ checkout: String) -> String {
        URL(fileURLWithPath: checkout).resolvingSymlinksInPath().standardizedFileURL.path
    }

    /// Whether a connection reaches this Mac: what a compose stack's moved port is for.
    package static func isLocal(_ connection: DatabaseConnection) -> Bool {
        guard connection.kind.usesServer, !connection.usesTunnel, connection.port != nil else { return false }
        return ["localhost", "127.0.0.1", "::1", "[::1]", "0.0.0.0", "host.docker.internal"].contains(connection.host.lowercased())
    }

    /// The same connection on the checkout's moved port; nil when its port didn't move.
    package static func derived(_ connection: DatabaseConnection, checkout: String, moves: [DatabasePortMove]) -> DatabaseConnection? {
        guard isLocal(connection), let port = connection.port, let move = moves.first(where: { $0.from == port }), move.to != port else { return nil }
        var copy = connection
        copy.id = derivedID(connection.id, checkout: checkout)
        copy.port = move.to
        copy.name = "\(connection.name) (\(URL(fileURLWithPath: checkout).lastPathComponent))"
        copy.derivedFrom = connection.id
        return copy
    }

    /// A derived connection's id, the same every time: its session, its
    /// tree's folders and its console are found again.
    package static func derivedID(_ id: UUID, checkout: String) -> UUID {
        let digest = Array(Insecure.MD5.hash(data: Data("\(id.uuidString)|\(key(checkout))".utf8)))
        return UUID(
            uuid: (
                digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6] & 0x0F | 0x30, digest[7], digest[8] & 0x3F | 0x80, digest[9],
                digest[10], digest[11], digest[12], digest[13], digest[14], digest[15]
            ))
    }

    /// The checkout's own connections — those bound to it, then those
    /// derived for its moved ports — in the store's order.
    package static func here(_ connections: [DatabaseConnection], checkout: String?, bindings: [UUID: [String]], moves: [DatabasePortMove]) -> [DatabaseConnection] {
        guard let checkout else { return [] }
        let key = key(checkout)
        let bound = connections.filter { bindings[$0.id]?.contains(key) == true }
        let derived = connections.compactMap { connection -> DatabaseConnection? in
            guard bindings[connection.id]?.contains(key) != true else { return nil }
            return Self.derived(connection, checkout: key, moves: moves)
        }
        return bound + derived
    }

    /// The panel's sections: the checkout's own first, then the groups of the rest.
    package static func sections(
        _ connections: [DatabaseConnection], checkout: String?, bindings: [UUID: [String]], moves: [DatabasePortMove]
    ) -> [DatabaseConnectionGroups.Section] {
        let here = here(connections, checkout: checkout, bindings: bindings, moves: moves)
        let rest = connections.filter { connection in !here.contains { $0.id == connection.id } }
        return (here.isEmpty ? [] : [DatabaseConnectionGroups.Section(title: sectionTitle, connections: here)]) + DatabaseConnectionGroups.sections(rest)
    }

    /// An agent's connections: its pane's checkout's first, then the rest.
    package static func forAgent(_ connections: [DatabaseConnection], checkout: String?, bindings: [UUID: [String]], moves: [DatabasePortMove]) -> [DatabaseConnection] {
        let here = here(connections, checkout: checkout, bindings: bindings, moves: moves)
        return here + connections.filter { connection in !here.contains { $0.id == connection.id } }
    }

    // MARK: The file

    /// `Database/bindings.json` in the support folder: connection id → checkouts.
    package static var file: URL {
        AppEnvironment.supportDirectory.appendingPathComponent("Database", isDirectory: true).appendingPathComponent("bindings.json")
    }

    package static func load(from file: URL = file) -> [UUID: [String]] {
        guard let data = try? Data(contentsOf: file), let map = try? JSONDecoder().decode([String: [String]].self, from: data) else { return [:] }
        return Dictionary(uniqueKeysWithValues: map.compactMap { key, value in UUID(uuidString: key).map { ($0, value) } })
    }

    package static func write(_ bindings: [UUID: [String]], to file: URL = file) {
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let map = Dictionary(uniqueKeysWithValues: bindings.filter { !$0.value.isEmpty }.map { ($0.key.uuidString, $0.value) })
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .prettyPrinted]
        guard let data = try? encoder.encode(map) else { return }
        try? data.write(to: file, options: .atomic)
    }
}

extension DatabaseModel {
    /// The front window's checkout's compose stacks' moved ports, set by
    /// Docker's feature at install (`ComposePortStore`), as the other hooks are.
    package nonisolated(unsafe) static var portMovesStorage: (@MainActor (String) -> [DatabasePortMove])?

    package func moves(for checkout: String?) -> [DatabasePortMove] {
        guard let checkout else { return [] }
        return Self.portMovesStorage?(DatabaseCheckouts.key(checkout)) ?? []
    }

    /// Bind a connection to a checkout, or let it go — kept in the support folder.
    package func bind(_ connection: DatabaseConnection, to checkout: String, _ bound: Bool) {
        let key = DatabaseCheckouts.key(checkout)
        var list = bindings[connection.id] ?? []
        list.removeAll { $0 == key }
        if bound { list.append(key) }
        bindings[connection.id] = list.isEmpty ? nil : list
        DatabaseCheckouts.write(bindings)
    }

    package func isBound(_ connection: DatabaseConnection, to checkout: String?) -> Bool {
        guard let checkout else { return false }
        return bindings[connection.id]?.contains(DatabaseCheckouts.key(checkout)) == true
    }

    /// The panel's sections for the window's checkout.
    package func panelSections() -> [DatabaseConnectionGroups.Section] {
        DatabaseCheckouts.sections(store.connections, checkout: checkout, bindings: bindings, moves: moves(for: checkout))
    }

    /// A connection saved, or one derived for a checkout, by id.
    package func anyConnection(_ id: UUID) -> DatabaseConnection? {
        store.connection(id) ?? panelSections().lazy.flatMap(\.connections).first { $0.id == id }
    }
}
