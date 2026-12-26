import Combine
import Foundation

/// A database found running beside the saved ones — a container's, as its
/// list says it; nothing of it inspected or connected to. `id` is where it
/// was found by whoever found it (a container's id).
package struct FoundDatabase: Equatable, Identifiable, Sendable {
    package enum State: Equatable, Sendable {
        case running, stopped, paused, restarting
        /// It runs, and no port of its reaches this Mac; `port`: the one
        /// it listens on beside others that are published.
        case notPublished(Int?)

        package var word: String {
            switch self {
            case .running: "running"
            case .stopped: "stopped"
            case .paused: "paused"
            case .restarting: "restarting"
            case .notPublished(nil): "port not published"
            case .notPublished(let port?): "port \(port) not published"
            }
        }
    }

    package let id: String
    /// The name its connection would take.
    package let name: String
    package let kind: DatabaseKind
    /// The kind as it is called: MinIO by its own name.
    package let title: String
    package let state: State
    /// Where its compose project's files are; empty for one of no project.
    package let folders: [String]
    /// Its address as published — host, port, tunnel; no user or database,
    /// which only its inspect says. Nil while it can't be reached.
    package let address: DatabaseConnection?
    /// What a connection made of it remembers.
    package let origin: DatabaseOrigin?

    package init(
        id: String, name: String, kind: DatabaseKind, title: String, state: State, folders: [String] = [], address: DatabaseConnection? = nil,
        origin: DatabaseOrigin? = nil
    ) {
        self.id = id
        self.name = name
        self.kind = kind
        self.title = title
        self.state = state
        self.folders = folders
        self.address = address
        self.origin = origin
    }

    package var detail: String { "\(title) · \(state.word)" }
    /// The row's in the panel's tree.
    package var key: String { "found-\(id)" }
}

/// The panel's Found Here: which of the databases found it lists, and in
/// what order. Pure.
package enum DatabaseDiscovery {
    package static let sectionTitle = "Found Here"

    /// The checkout's own stacks' first, then the rest; running ones
    /// before the others, by name. One whose server is a connection's
    /// already is left out: that row stands for it. `known`: the panel's
    /// connections; `opened`: those connected to without being saved, by `id`.
    package static func listed(_ found: [FoundDatabase], known: [DatabaseConnection], opened: Set<String> = [], checkout: String?) -> [FoundDatabase] {
        let shown = found.filter { one in !opened.contains(one.id) && !known.contains { stands($0, for: one, among: found) } }
        func rank(_ one: FoundDatabase) -> Int { (isHere(one, checkout: checkout) ? 0 : 2) + (one.state == .running ? 0 : 1) }
        return shown.sorted { a, b in
            rank(a) == rank(b) ? a.name.localizedStandardCompare(b.name) == .orderedAscending : rank(a) < rank(b)
        }
    }

    /// Whether a connection is the one of `found`: by where it came from,
    /// whatever it is called now — one from elsewhere never is. Without
    /// that, by its address while it has one — unless the connection is named after another found here:
    /// two projects' databases take turns on one port. One that isn't
    /// reachable now has only its name and kind to know it by.
    static func stands(_ connection: DatabaseConnection, for found: FoundDatabase, among all: [FoundDatabase]) -> Bool {
        guard connection.kind == found.kind else { return false }
        if connection.origin?.isSame(as: found.origin) == true { return true }
        if connection.isFromElsewhere(than: found.origin) { return false }
        if connection.name == found.name { return true }
        guard let address = found.address, connection.isSameServer(as: address) else { return false }
        return !all.contains { $0.id != found.id && $0.kind == connection.kind && $0.name == connection.name }
    }

    /// Whether its compose project's files are in the checkout.
    package static func isHere(_ found: FoundDatabase, checkout: String?) -> Bool {
        guard let checkout, checkout.count > 1 else { return false }
        return found.folders.contains { $0 == checkout || $0.hasPrefix(checkout + "/") }
    }
}

extension DatabaseModel {
    /// Who finds databases (Docker's feature, at install, as the other
    /// hooks are): tells the list now and at each change, until what it
    /// returns is cancelled.
    package typealias Discovery = @MainActor (_ tell: @escaping @MainActor ([FoundDatabase]) -> Void) -> AnyCancellable
    package nonisolated(unsafe) static var discoveryStorage: Discovery?

    /// Finding goes on only while a window shows the panel and the setting
    /// is on: hidden or off, nothing is asked for and nothing is listed.
    func updateDiscovery() {
        guard panelVisible, discovers(), let discovery = discovery ?? Self.discoveryStorage else {
            discovering = nil
            if !found.isEmpty { found = [] }
            return
        }
        guard discovering == nil else { return }
        discovering = discovery { [weak self] list in
            guard let self, self.found != list else { return }
            self.found = list
        }
    }

    /// The settings changed: who finds them is asked again.
    package func restartDiscovery() {
        discovering = nil
        updateDiscovery()
    }

    /// Found Here's rows, by the panel's checkout and connections; the
    /// filter's when the list has one.
    package func listedFound() -> [FoundDatabase] { listedFound(for: checkout) }

    package func listedFound(for checkout: String?) -> [FoundDatabase] {
        guard !found.isEmpty else { return [] }
        let all = DatabaseDiscovery.listed(
            found, known: panelSections(for: checkout).flatMap(\.connections), opened: Set(unsavedOrigins.values), checkout: checkout.map(checkoutKey))
        return hasConnections ? all.filter { matches($0.name) || matches($0.title) } : all
    }

    /// Whether the panel lists any connection, saved or not: without one
    /// it is the empty panel, which has no filter.
    package var hasConnections: Bool { !store.connections.isEmpty || !unsaved.isEmpty }
}
