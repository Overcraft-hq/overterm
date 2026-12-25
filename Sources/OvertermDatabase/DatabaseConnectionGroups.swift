import Foundation

/// The panel's connections in groups (DB-G13): a group named in the
/// connection's form, else Production for one marked so — the first
/// grouping there is —, else none. Ungrouped first, then each group
/// where its first connection stands; within one, the store's order,
/// which Move Up and Move Down change. Pure.
package enum DatabaseConnectionGroups {
    package static let production = "Production"

    package struct Section: Identifiable, Equatable {
        /// nil: the connections in no group, listed without a header.
        package var title: String?
        package var connections: [DatabaseConnection]
        package var id: String { title ?? "" }
    }

    package static func title(of connection: DatabaseConnection) -> String? {
        let named = connection.group.trimmingCharacters(in: .whitespaces)
        if !named.isEmpty { return named }
        return connection.isProduction ? production : nil
    }

    package static func sections(_ connections: [DatabaseConnection]) -> [Section] {
        var sections: [Section] = [Section(title: nil, connections: [])]
        for connection in connections {
            let title = title(of: connection)
            if let at = sections.firstIndex(where: { $0.title == title }) {
                sections[at].connections.append(connection)
            } else {
                sections.append(Section(title: title, connections: [connection]))
            }
        }
        return sections.filter { !$0.connections.isEmpty }
    }

    /// The connections in the order the panel shows them, a collapsed
    /// group's left out — what the keyboard walks.
    package static func shown(_ connections: [DatabaseConnection], collapsed: Set<String>) -> [DatabaseConnection] {
        shown(sections(connections), collapsed: collapsed)
    }

    package static func shown(_ sections: [Section], collapsed: Set<String>) -> [DatabaseConnection] {
        sections.flatMap { section in section.title.map(collapsed.contains) == true ? [] : section.connections }
    }

    /// The sections with only the connections `shows` keeps, empty ones left out.
    package static func filtered(_ sections: [Section], by shows: (DatabaseConnection) -> Bool) -> [Section] {
        sections.compactMap { section in
            let kept = section.connections.filter(shows)
            return kept.isEmpty ? nil : Section(title: section.title, connections: kept)
        }
    }

    /// One line of the panel's list: a group's header, or a connection.
    package enum Row: Identifiable, Equatable {
        /// `production`: the Production group's, over connections marked so —
        /// a group the person only named that isn't.
        case header(String, count: Int, production: Bool)
        case connection(DatabaseConnection)

        package var id: String {
            switch self {
            case .header(let title, _, _): "group-" + title
            case .connection(let connection): connection.id.uuidString
            }
        }
    }

    /// The panel's list, top to bottom: each group's header, then its
    /// connections unless it is folded.
    package static func rows(_ sections: [Section], collapsed: Set<String>, shows: (DatabaseConnection) -> Bool) -> [Row] {
        filtered(sections, by: shows).flatMap { section -> [Row] in
            let connections = section.connections.map(Row.connection)
            guard let title = section.title else { return connections }
            let header = Row.header(
                title, count: connections.count, production: title == production && section.connections.contains(where: \.isProduction))
            return [header] + (collapsed.contains(title) ? [] : connections)
        }
    }

    /// Where `connection` goes in `connections` moved one place up (-1) or
    /// down (+1) among its own group's; nil when it can't move. Pure.
    package static func moved(_ connection: DatabaseConnection, by step: Int, in connections: [DatabaseConnection]) -> [DatabaseConnection]? {
        guard let from = connections.firstIndex(where: { $0.id == connection.id }) else { return nil }
        let title = title(of: connection)
        var index = from + step
        while connections.indices.contains(index) {
            if self.title(of: connections[index]) == title {
                var result = connections
                result.swapAt(from, index)
                return result
            }
            index += step
        }
        return nil
    }
}

/// Connections from pasted URLs (DB-G13): `postgres://`, `mysql://`,
/// `mariadb://`, `redshift://`, `clickhouse://` and their `jdbc:` forms,
/// as the form reads one (`ServerURL`), separated by lines, spaces or
/// commas. Plain text only — another client's files aren't read. A
/// password in a URL goes to the keychain with its connection. Pure.
package enum DatabaseURLImport {
    package struct Parsed: Equatable {
        package var connection: DatabaseConnection
        package var password: String?
    }

    package static func parse(_ text: String, existing: [String] = []) -> (connections: [Parsed], skipped: [String]) {
        var taken = Set(existing)
        var parsed: [Parsed] = []
        var skipped: [String] = []
        let words = text.split { $0.isWhitespace || $0 == "," }.map(String.init).filter { !$0.isEmpty }
        for word in words {
            guard let url = ServerURL(word) else {
                skipped.append(word.contains("@") ? "a line that isn't a URL Overterm reads" : word)
                continue
            }
            var name = url.database.isEmpty ? url.host : "\(url.database) on \(url.host)"
            if taken.contains(name) {
                var number = 2
                while taken.contains("\(name) \(number)") { number += 1 }
                name = "\(name) \(number)"
            }
            taken.insert(name)
            var connection = DatabaseConnection(name: name, kind: url.kind)
            connection.host = url.host
            connection.port = url.port ?? url.kind.defaultPort
            connection.user = url.user
            connection.database = url.database
            if let mode = url.sslMode { connection.sslMode = mode }
            parsed.append(Parsed(connection: connection, password: url.password))
        }
        return (parsed, skipped)
    }
}
