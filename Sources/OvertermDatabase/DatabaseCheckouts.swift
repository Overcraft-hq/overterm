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
    /// `/private/tmp` and `/tmp` one key, whether or not the folder is
    /// there to resolve (Foundation drops `/private` only from a path it
    /// resolved).
    package static func key(_ checkout: String) -> String {
        var path = URL(fileURLWithPath: checkout).resolvingSymlinksInPath().standardizedFileURL.path
        for short in ["/tmp", "/var", "/etc"] where path == "/private" + short || path.hasPrefix("/private" + short + "/") {
            path.removeFirst("/private".count)
        }
        return path
    }

    /// Whether a connection reaches this Mac: what a compose stack's moved
    /// port is for. No port said: its kind's.
    package static func isLocal(_ connection: DatabaseConnection) -> Bool {
        guard connection.kind.usesServer, !connection.usesTunnel, (connection.port ?? connection.kind.defaultPort) != nil else { return false }
        return ["localhost", "127.0.0.1", "::1", "[::1]", "0.0.0.0", "host.docker.internal"].contains(connection.host.lowercased())
    }

    /// The same connection on the checkout's moved port; nil when its port
    /// didn't move, it is production, or it isn't bound to a checkout of the
    /// same repository (`repository`: its worktrees' keys) — another
    /// project's database on the same port is no stack of this one's. The
    /// copy keeps its class (Automatic or Not production — never Production,
    /// which isn't derived), no secret columns for agents, no
    /// tunnel: its password is the saved one's, lent only when asked
    /// (`reuseQuestion`).
    package static func derived(
        _ connection: DatabaseConnection, checkout: String, moves: [DatabasePortMove], repository: Set<String>, bindings: [UUID: [String]]
    ) -> DatabaseConnection? {
        guard !connection.isProduction, isLocal(connection), let port = connection.port ?? connection.kind.defaultPort,
            let move = moves.first(where: { $0.from == port }), move.to != port,
            bindings[connection.id]?.contains(where: { repository.contains($0) }) == true
        else { return nil }
        var copy = connection
        copy.id = derivedID(connection.id, checkout: checkout)
        copy.port = move.to
        copy.name = "\(connection.name) (\(URL(fileURLWithPath: checkout).lastPathComponent))"
        copy.derivedFrom = connection.id
        copy.agentSeesSecrets = false
        copy.sshEnabled = false
        copy.sshHost = ""
        copy.sshUser = ""
        copy.sshKeyFile = ""
        return copy
    }

    /// Asked before a derived connection first connects with the password
    /// of the saved one it came from: another server may listen on the
    /// moved port. Pure.
    @MainActor package static func reuseQuestion(_ connection: DatabaseConnection, from saved: String) -> WriteConfirmation {
        let port = (connection.port ?? connection.kind.defaultPort).map { ":\($0)" } ?? ""
        return WriteConfirmation(
            title: "Send “\(saved)”'s password to \(connection.host)\(port)?",
            scope: "\(connection.kind.title) · \(connection.name)",
            detail:
                "“\(connection.name)” is “\(saved)” on the port this checkout's compose stack moved it to. Whatever listens on \(connection.host)\(port) gets the saved password — asked once a session of Overterm.",
            button: "Connect")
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
    package static func here(
        _ connections: [DatabaseConnection], checkout: String?, bindings: [UUID: [String]], moves: [DatabasePortMove], repository: Set<String> = []
    ) -> [DatabaseConnection] {
        guard let checkout else { return [] }
        let key = key(checkout)
        let bound = connections.filter { bindings[$0.id]?.contains(key) == true }
        let derived = connections.compactMap { connection -> DatabaseConnection? in
            guard bindings[connection.id]?.contains(key) != true else { return nil }
            return Self.derived(connection, checkout: key, moves: moves, repository: repository, bindings: bindings)
        }
        return bound + derived
    }

    /// The panel's sections: the checkout's own first, then the groups of the rest.
    package static func sections(
        _ connections: [DatabaseConnection], checkout: String?, bindings: [UUID: [String]], moves: [DatabasePortMove], repository: Set<String> = []
    ) -> [DatabaseConnectionGroups.Section] {
        let here = here(connections, checkout: checkout, bindings: bindings, moves: moves, repository: repository)
        let rest = connections.filter { connection in !here.contains { $0.id == connection.id } }
        return (here.isEmpty ? [] : [DatabaseConnectionGroups.Section(title: sectionTitle, connections: here)]) + DatabaseConnectionGroups.sections(rest)
    }

    /// An agent's connections: its pane's checkout's first, then the rest.
    package static func forAgent(
        _ connections: [DatabaseConnection], checkout: String?, bindings: [UUID: [String]], moves: [DatabasePortMove], repository: Set<String> = []
    ) -> [DatabaseConnection] {
        let here = here(connections, checkout: checkout, bindings: bindings, moves: moves, repository: repository)
        return here + connections.filter { connection in !here.contains { $0.id == connection.id } }
    }

    /// The connection an agent's call that names none goes to: the one of
    /// its checkout's bound to it, else the only one — never one derived for
    /// a moved port, which is named or not used. Nil: it must name one.
    package static func agentDefault(_ candidates: [DatabaseConnection], here: [DatabaseConnection]) -> DatabaseConnection? {
        let saved = candidates.filter { $0.derivedFrom == nil }
        let ours = saved.filter { candidate in here.contains { $0.id == candidate.id } }
        if ours.count == 1 { return ours[0] }
        if candidates.count == 1, saved.count == 1 { return saved[0] }
        return nil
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
        return Self.portMovesStorage?(checkoutKey(checkout)) ?? []
    }

    /// `DatabaseCheckouts.key`, kept: it asks the disk, and the panel asks
    /// at every draw.
    package func checkoutKey(_ checkout: String) -> String {
        if let known = checkoutKeys[checkout] { return known }
        let key = DatabaseCheckouts.key(checkout)
        if checkoutKeys.count > 500 { checkoutKeys.removeAll() }
        checkoutKeys[checkout] = key
        return key
    }

    /// The keys of the worktrees of `checkout`'s repository, as the
    /// windows' worktree lists say (`BranchNotes`); the checkout alone when
    /// no list names it.
    package func repository(of checkout: String?) -> Set<String> {
        guard let checkout else { return [] }
        let repos = BranchNotes.shared.repos
        guard let name = BranchNotes.shared.repo(of: URL(fileURLWithPath: checkout)) else { return [checkoutKey(checkout)] }
        return Set(repos.filter { $0.value == name }.keys.map(checkoutKey)).union([checkoutKey(checkout)])
    }

    /// Bind a connection to a checkout, or let it go — kept in the support folder.
    package func bind(_ connection: DatabaseConnection, to checkout: String, _ bound: Bool) {
        let key = checkoutKey(checkout)
        var list = bindings[connection.id] ?? []
        list.removeAll { $0 == key }
        if bound { list.append(key) }
        bindings[connection.id] = list.isEmpty ? nil : list
        DatabaseCheckouts.write(bindings)
    }

    package func isBound(_ connection: DatabaseConnection, to checkout: String?) -> Bool {
        guard let checkout else { return false }
        return bindings[connection.id]?.contains(checkoutKey(checkout)) == true
    }

    /// The panel's sections for the window's checkout.
    package func panelSections() -> [DatabaseConnectionGroups.Section] {
        let key = checkout.map(checkoutKey)
        let sections = DatabaseCheckouts.sections(
            store.connections, checkout: key, bindings: bindings, moves: moves(for: key), repository: repository(of: key))
        if let key { remember(sections.flatMap(\.connections), checkout: key) }
        return sections
    }

    /// The checkout's own connections, derived ones remembered.
    package func here(for checkout: String?) -> [DatabaseConnection] {
        let key = checkout.map(checkoutKey)
        let here = DatabaseCheckouts.here(store.connections, checkout: key, bindings: bindings, moves: moves(for: key), repository: repository(of: key))
        if let key { remember(here, checkout: key) }
        return here
    }

    /// Which checkout each derived connection seen was derived for: found
    /// again by its own checkout, whichever window is in front now.
    private func remember(_ connections: [DatabaseConnection], checkout: String) {
        for connection in connections where connection.derivedFrom != nil { derivedCheckouts[connection.id] = checkout }
    }

    /// A connection saved, or one derived for a checkout, by id — derived
    /// again from the saved one as it is now, for its own checkout.
    package func anyConnection(_ id: UUID) -> DatabaseConnection? {
        if let saved = store.connection(id) { return saved }
        if let checkout = derivedCheckouts[id], let found = here(for: checkout).first(where: { $0.id == id }) { return found }
        return panelSections().lazy.flatMap(\.connections).first { $0.id == id }
    }
}
