import Foundation

/// Two connections' schemas side by side (DB-N3, a first part): the tables
/// one has and the other hasn't, and for a table both have, its columns
/// added, removed or changed (type, NULL), its indexes and foreign keys.
/// Read from the catalog both already read — no statement of the user's
/// runs; on PostgreSQL, MySQL, MariaDB and SQLite with keys and indexes,
/// columns alone elsewhere. Copy as migration SQL comes later. Pure but
/// for `read`.
package enum SchemaCompare {
    /// One schema as read: its tables by name.
    package struct Snapshot: Equatable, Sendable {
        package var label: String
        package var tables: [String: Table] = [:]
        /// Tables whose keys weren't read (past `structureCap`, or a failed read).
        package var unread: Int = 0

        package init(label: String, tables: [String: Table] = [:], unread: Int = 0) {
            self.label = label
            self.tables = tables
            self.unread = unread
        }

        /// Why the side couldn't be read: then it is compared with nothing.
        package var failure: String?
    }

    package struct Table: Equatable, Sendable {
        /// By column name: its type and whether it may be NULL.
        package var columns: [String: Column] = [:]
        package var order: [String] = []
        /// By index name: its columns and whether unique; nil when not read.
        package var indexes: [String: String]?
        /// By column: what its foreign key points at; nil when not read.
        package var references: [String: String]?

        package init(columns: [String: Column] = [:], order: [String] = [], indexes: [String: String]? = nil, references: [String: String]? = nil) {
            self.columns = columns
            self.order = order
            self.indexes = indexes
            self.references = references
        }
    }

    package struct Column: Equatable, Sendable {
        package var type: String
        package var nullable: Bool

        package init(type: String, nullable: Bool) {
            self.type = type
            self.nullable = nullable
        }

        package var said: String { type + (nullable ? "" : " NOT NULL") }
    }

    /// One line of the comparison: what, and how it is on each side (nil: not there).
    package struct Change: Equatable, Sendable, Identifiable {
        package enum Kind: String, Sendable { case column = "Column", index = "Index", key = "Foreign key" }
        package var kind: Kind
        package var name: String
        package var left: String?
        package var right: String?
        package var id: String { "\(kind.rawValue)/\(name)" }
    }

    package struct TableDiff: Equatable, Sendable, Identifiable {
        package var table: String
        package var changes: [Change]
        package var id: String { table }
    }

    package struct Diff: Equatable, Sendable {
        package var onlyLeft: [String] = []
        package var onlyRight: [String] = []
        package var changed: [TableDiff] = []
        package var same = 0

        package var isEmpty: Bool { onlyLeft.isEmpty && onlyRight.isEmpty && changed.isEmpty }
    }

    /// Types as the two engines may spell one: `int4`/`integer`, case and spaces.
    package static func normalized(_ type: String) -> String {
        let lower = type.lowercased().replacingOccurrences(of: " ", with: "")
        let aliases = [
            "integer": "int4", "int": "int4", "bigint": "int8", "smallint": "int2", "charactervarying": "varchar", "character": "bpchar", "boolean": "bool",
            "doubleprecision": "float8", "real": "float4", "timestampwithouttimezone": "timestamp", "timestampwithtimezone": "timestamptz",
        ]
        if let open = lower.firstIndex(of: "(") {
            let base = String(lower[..<open])
            return (aliases[base] ?? base) + lower[open...]
        }
        return aliases[lower] ?? lower
    }

    package static func compare(_ left: Snapshot, _ right: Snapshot) -> Diff {
        var diff = Diff()
        let names = Set(left.tables.keys).union(right.tables.keys).sorted { $0.localizedStandardCompare($1) == .orderedAscending }
        for name in names {
            guard let a = left.tables[name] else {
                diff.onlyRight.append(name)
                continue
            }
            guard let b = right.tables[name] else {
                diff.onlyLeft.append(name)
                continue
            }
            var changes: [Change] = []
            for column in a.order + b.order.filter({ a.columns[$0] == nil }) {
                let l = a.columns[column]
                let r = b.columns[column]
                if l.map({ normalized($0.type) }) != r.map({ normalized($0.type) }) || l?.nullable != r?.nullable {
                    changes.append(Change(kind: .column, name: column, left: l?.said, right: r?.said))
                }
            }
            if let li = a.indexes, let ri = b.indexes {
                for index in Set(li.keys).union(ri.keys).sorted() where li[index] != ri[index] {
                    changes.append(Change(kind: .index, name: index, left: li[index], right: ri[index]))
                }
            }
            if let lk = a.references, let rk = b.references {
                for column in Set(lk.keys).union(rk.keys).sorted() where lk[column] != rk[column] {
                    changes.append(Change(kind: .key, name: column, left: lk[column], right: rk[column]))
                }
            }
            if changes.isEmpty { diff.same += 1 } else { diff.changed.append(TableDiff(table: name, changes: changes)) }
        }
        return diff
    }

    /// The most tables whose keys and indexes are read on each side.
    package static let structureCap = 200

    /// A connection's schema as the comparison reads it: its tables and
    /// columns, then each table's structure where the kind says one.
    @MainActor
    package static func read(_ session: DatabaseSession, schema: String? = nil) async -> Snapshot {
        if !session.isOpen { await session.open(byPerson: true) }
        let connection = session.connection
        func unread(_ words: String) -> Snapshot {
            var snapshot = Snapshot(label: connection.name)
            snapshot.failure = "“\(connection.name)” wasn't read: \(words)"
            return snapshot
        }
        if case .failed(let words) = session.state { return unread(words) }
        guard let schema = schema ?? session.schema else {
            return session.gaps[.schemas].map { unread($0.said) } ?? Snapshot(label: connection.name)
        }
        await session.loadSchema(schema)
        if let gap = session.gaps[.tables(schema)] ?? session.gaps[.columns(schema)] { return unread(gap.said) }
        var snapshot = Snapshot(label: "\(connection.name) · \(schema)")
        let tables = (session.tables[schema] ?? []).filter { !$0.isView }
        for (index, table) in tables.enumerated() {
            let columns = session.columns(of: table.name, in: schema)
            var entry = Table(
                columns: Dictionary(columns.map { ($0.name, Column(type: $0.type, nullable: $0.nullable)) }, uniquingKeysWith: { first, _ in first }),
                order: columns.map(\.name))
            if TableStructure.kinds.contains(connection.kind) {
                if index < structureCap, let structure = await session.loadStructure(table.name, in: schema), structure.failure == nil {
                    entry.indexes = Dictionary(
                        structure.indexes.map { ($0.name, "(\($0.columns))" + ($0.primary ? " primary" : $0.unique ? " unique" : "")) },
                        uniquingKeysWith: { first, _ in first })
                    entry.references = structure.columns.compactMapValues(\.references)
                } else {
                    snapshot.unread += 1
                }
            }
            snapshot.tables[table.name] = entry
        }
        return snapshot
    }

    /// The comparison as text: what Copy gives, and an agent could read.
    package static func text(_ diff: Diff, left: String, right: String) -> String {
        var lines = ["Schema comparison: \(left) → \(right)"]
        if diff.isEmpty { lines.append("No differences in \(diff.same) table\(diff.same == 1 ? "" : "s").") }
        if !diff.onlyLeft.isEmpty { lines.append("Only in \(left): " + diff.onlyLeft.joined(separator: ", ")) }
        if !diff.onlyRight.isEmpty { lines.append("Only in \(right): " + diff.onlyRight.joined(separator: ", ")) }
        for table in diff.changed {
            lines.append("")
            lines.append("\(table.table):")
            for change in table.changes {
                lines.append("  \(change.kind.rawValue) \(change.name): \(change.left ?? "—") → \(change.right ?? "—")")
            }
        }
        return lines.joined(separator: "\n")
    }
}
