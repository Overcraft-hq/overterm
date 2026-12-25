import Combine
import CryptoKit
import Foundation

/// A compose stack's port, moved for a checkout (`ComposePortStore`): what
/// the stack's file says, and where it listens for this checkout.
package struct DatabasePortMove: Equatable, Hashable, Sendable {
    package var from: Int
    package var to: Int
    /// The stack's service it is of: a derived connection's address is looked up there.
    package var origin: DatabaseOrigin?

    package init(from: Int, to: Int, origin: DatabaseOrigin? = nil) {
        self.from = from
        self.to = to
        self.origin = origin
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
    /// copy has no secret columns for agents and no tunnel: its password is the saved one's, lent only when asked
    /// (`reuseQuestion`).
    package static func derived(
        _ connection: DatabaseConnection, checkout: String, moves: [DatabasePortMove], repository: Set<String>, bindings: [UUID: [String]],
        byOrigin: Bool = false
    ) -> DatabaseConnection? {
        guard !connection.isProduction, isLocal(connection), let port = connection.port ?? connection.kind.defaultPort,
            let move = moves.first(where: { $0.from == port && isSameService($0.origin, connection.origin) }),
            move.to != port,
            bindings[connection.id]?.contains(where: { repository.contains($0) }) == true
                || (byOrigin && home(of: connection, among: repository) != nil)
        else { return nil }
        var copy = copied(connection, checkout: checkout)
        copy.port = move.to
        copy.origin = connection.origin?.place == nil ? nil : move.origin
        return copy
    }

    /// Nothing known of either's service says they differ.
    private static func isSameService(_ one: DatabaseOrigin?, _ other: DatabaseOrigin?) -> Bool {
        guard let one = one?.stack?.service, let other = other?.stack?.service else { return true }
        return one == other
    }

    /// The same connection in the checkout's own stack: the same service of
    /// a compose project at the same place in it, found running or stopped.
    /// Its address is looked up by that stack's origin, so nothing here
    /// moves with its port. Nil for a production one, as above.
    package static func derived(_ connection: DatabaseConnection, checkout: String, repository: Set<String>, found: [FoundDatabase]) -> DatabaseConnection? {
        guard !connection.isProduction, isLocal(connection), let stack = connection.origin?.stack, let home = home(of: connection, among: repository),
            home != checkout
        else { return nil }
        let folder = checkout + stack.folder.dropFirst(home.count)
        guard
            let own = found.first(where: { one in
                one.kind == connection.kind && one.origin?.stack.map { $0.service == stack.service && $0.folder == folder } == true
            })
        else { return nil }
        var copy = copied(connection, checkout: checkout)
        copy.origin = own.origin
        return copy
    }

    /// The checkout of the repository a connection's compose project is in:
    /// the innermost, a worktree kept inside another being its own. Nil for
    /// one of no project here.
    package static func home(of connection: DatabaseConnection, among repository: Set<String>) -> String? {
        guard let folder = connection.origin?.stack?.folder else { return nil }
        return repository.filter { $0.count > 1 && (folder == $0 || folder.hasPrefix($0 + "/")) }.max { $0.count < $1.count }
    }

    /// Whether a connection is a checkout's: bound to it — or, bound to
    /// none, made from a compose project whose folder is in it.
    package static func isHere(_ connection: DatabaseConnection, checkout: String, bindings: [UUID: [String]], repository: Set<String>, byOrigin: Bool = true) -> Bool {
        if let bound = bindings[connection.id], !bound.isEmpty { return bound.contains(checkout) }
        return byOrigin && home(of: connection, among: repository.union([checkout])) == checkout
    }

    private static func copied(_ connection: DatabaseConnection, checkout: String) -> DatabaseConnection {
        var copy = connection
        copy.id = derivedID(connection.id, checkout: checkout)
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
        let what = connection.origin == nil ? "on the port this checkout's compose stack moved it to" : "in this checkout's own compose stack (\(connection.origin?.said ?? ""))"
        return WriteConfirmation(
            title: "Send “\(saved)”'s password to \(connection.host)\(port)?",
            scope: "\(connection.kind.title) · \(connection.name)",
            detail:
                "“\(connection.name)” is “\(saved)” \(what). Whatever listens on \(connection.host)\(port) gets the saved password — asked once a session of Overterm.",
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
    /// derived for its moved ports — in the store's order. `found`: the
    /// databases found, for the panel, which goes by where a connection
    /// came from too; nil, bindings alone — what an agent is told.
    package static func here(
        _ connections: [DatabaseConnection], checkout: String?, bindings: [UUID: [String]], moves: [DatabasePortMove], repository: Set<String> = [],
        found: [FoundDatabase]? = nil
    ) -> [DatabaseConnection] {
        guard let checkout else { return [] }
        let key = key(checkout)
        let byOrigin = found != nil
        let own = connections.filter { isHere($0, checkout: key, bindings: bindings, repository: repository, byOrigin: byOrigin) }
        let derived = connections.compactMap { connection -> DatabaseConnection? in
            guard !own.contains(where: { $0.id == connection.id }) else { return nil }
            // The moved port's first: the copy an agent is told of too.
            guard
                let copy = Self.derived(connection, checkout: key, moves: moves, repository: repository, bindings: bindings, byOrigin: byOrigin)
                    ?? found.flatMap({ Self.derived(connection, checkout: key, repository: repository, found: $0) })
            else { return nil }
            // That stack's own connection is saved already: no copy of another's.
            return found != nil && own.contains { $0.kind == copy.kind && $0.origin?.isSame(as: copy.origin) == true } ? nil : copy
        }
        return own + derived
    }

    /// The panel's sections: the checkout's own first, then the groups of the rest.
    package static func sections(
        _ connections: [DatabaseConnection], checkout: String?, bindings: [UUID: [String]], moves: [DatabasePortMove], repository: Set<String> = [],
        found: [FoundDatabase] = []
    ) -> [DatabaseConnectionGroups.Section] {
        let here = here(connections, checkout: checkout, bindings: bindings, moves: moves, repository: repository, found: found)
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

    /// `Database/bindings.json` in the support folder: connection id →
    /// checkouts (`DatabaseKeptFile`, `DatabaseModel.bindingsFile`).
    package static var file: URL {
        AppEnvironment.supportDirectory.appendingPathComponent("Database", isDirectory: true).appendingPathComponent("bindings.json")
    }
}

extension DatabaseModel {
    /// The front window's checkout's compose stacks' moved ports, set by
    /// Docker's feature at install (`ComposePortStore`), as the other hooks are.
    package nonisolated(unsafe) static var portMovesStorage: (@MainActor (String) -> [DatabasePortMove])?

    /// Told when a stack's ports move (`ComposePortStore`), set with the hook above.
    package nonisolated(unsafe) static var portMovesChangedStorage: (@MainActor () -> AnyPublisher<Void, Never>)?

    /// This Checkout is of the windows' worktrees and their stacks' ports
    /// too: drawn again as either changes, while a window shows the panel.
    func updateFollowing() {
        following.removeAll()
        guard panelVisible else { return }
        let worktrees = BranchNotes.shared.$repos.removeDuplicates().map { _ in () }.eraseToAnyPublisher()
        // @Published fires before the value lands: drawn once it has.
        (Self.portMovesChangedStorage.map { worktrees.merge(with: $0()).eraseToAnyPublisher() } ?? worktrees)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] in MainActor.assumeIsolated { self?.objectWillChange.send() } }
            .store(in: &following)
    }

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
        // Of one repository, not of two whose main checkouts' folders share a name.
        let mains = BranchNotes.shared.mains
        let path = TaskRecord.worktree(containing: TaskRecord.key(URL(fileURLWithPath: checkout)), among: Array(repos.keys))
        let main = path.flatMap { mains[$0] }
        return Set(repos.filter { $0.value == name && mains[$0.key] == main }.keys.map(checkoutKey)).union([checkoutKey(checkout)])
    }

    /// Bind a connection to a checkout, or let it go — kept in the support folder.
    package func bind(_ connection: DatabaseConnection, to checkout: String, _ bound: Bool) {
        let key = checkoutKey(checkout)
        var list = bindings[connection.id] ?? []
        list.removeAll { $0 == key }
        if bound { list.append(key) }
        bindings[connection.id] = list.isEmpty ? nil : list
        bindingsFile.write(bindings)
    }

    package func isBound(_ connection: DatabaseConnection, to checkout: String?) -> Bool {
        guard let checkout else { return false }
        return bindings[connection.id]?.contains(checkoutKey(checkout)) == true
    }

    /// The panel's sections for the window's checkout, this run's unsaved ones last.
    package func panelSections() -> [DatabaseConnectionGroups.Section] { panelSections(for: checkout) }

    package func panelSections(for checkout: String?) -> [DatabaseConnectionGroups.Section] {
        let key = checkout.map(checkoutKey)
        let sections = DatabaseCheckouts.sections(
            store.connections, checkout: key, bindings: bindings, moves: moves(for: key), repository: repository(of: key), found: found)
        if let key { remember(sections.flatMap(\.connections), checkout: key) }
        return unsaved.isEmpty ? sections : sections + [DatabaseConnectionGroups.Section(title: Self.unsavedTitle, connections: unsaved)]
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
        for connection in connections {
            guard connection.derivedFrom != nil else { continue }
            derivedCheckouts[connection.id] = checkout
            derivedStacks[connection.id] =
                found.first { $0.kind == connection.kind && $0.origin?.isSame(as: connection.origin) == true }
                ?? derivedStacks[connection.id].flatMap { $0.origin?.isSame(as: connection.origin) == true ? $0 : nil }
        }
    }

    /// A checkout's connection by where it came from, or its binding.
    package func isHere(_ connection: DatabaseConnection, checkout: String?) -> Bool {
        guard let key = checkout.map(checkoutKey) else { return false }
        return DatabaseCheckouts.isHere(connection, checkout: key, bindings: bindings, repository: repository(of: key))
    }

    /// A connection saved, or one derived for a checkout, by id — derived
    /// again from the saved one as it is now, for its own checkout.
    package func anyConnection(_ id: UUID) -> DatabaseConnection? {
        if let saved = store.connection(id) ?? unsaved.first(where: { $0.id == id }) { return saved }
        if let checkout = derivedCheckouts[id] {
            if let found = here(for: checkout).first(where: { $0.id == id }) { return found }
            // Of a stack found while the panel showed: nothing is found now that it doesn't.
            if let stack = derivedStacks[id] {
                let repository = repository(of: checkout)
                for saved in store.connections where DatabaseCheckouts.derivedID(saved.id, checkout: checkout) == id {
                    if let own = DatabaseCheckouts.derived(saved, checkout: checkout, repository: repository, found: [stack]) { return own }
                }
            }
        }
        return panelSections().lazy.flatMap(\.connections).first { $0.id == id }
    }
}
