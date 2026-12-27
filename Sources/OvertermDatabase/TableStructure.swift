import Foundation

/// A table's keys, defaults, indexes and definition (DB-G4): read only
/// when the table opens in the panel, Copy DDL asks, or an agent's
/// `db_schema` names it — PostgreSQL, MySQL, MariaDB and SQLite, each
/// from its own catalog through plain reads, values as text. The queries
/// and the reading of their answers are pure; `DatabaseSession.loadStructure` runs them.
package struct TableStructure: Equatable, Sendable {
    /// What a column is besides its name and type.
    package struct Column: Equatable, Sendable {
        package var primary = false
        package var unique = false
        /// `table(column)` it points at, when a foreign key.
        package var references: String?
        package var defaultValue: String?

        package init(primary: Bool = false, unique: Bool = false, references: String? = nil, defaultValue: String? = nil) {
            self.primary = primary
            self.unique = unique
            self.references = references
            self.defaultValue = defaultValue
        }

        /// The tree's words beside its type: `PK`, `UNIQUE`, `FK → t(c)`.
        package var marks: String? {
            var parts: [String] = []
            if primary { parts.append("PK") }
            if unique, !primary { parts.append("UNIQUE") }
            if let references { parts.append("FK → \(references)") }
            return parts.isEmpty ? nil : parts.joined(separator: " · ")
        }
    }

    package struct Index: Equatable, Sendable {
        package var name: String
        package var columns: String
        package var unique = false
        package var primary = false

        package init(name: String, columns: String, unique: Bool = false, primary: Bool = false) {
            self.name = name
            self.columns = columns
            self.unique = unique
            self.primary = primary
        }
    }

    package var columns: [String: Column] = [:]
    package var indexes: [Index] = []
    package var ddl: String?
    /// What the server said when a read failed.
    package var failure: String?

    package init(columns: [String: Column] = [:], indexes: [Index] = [], ddl: String? = nil, failure: String? = nil) {
        self.columns = columns
        self.indexes = indexes
        self.ddl = ddl
        self.failure = failure
    }

    package static let kinds: Set<DatabaseKind> = [.postgres, .mysql, .mariadb, .sqlite]

    // MARK: The queries

    /// The reads that say it, in order; nil where the kind has none here.
    package static func queries(kind: DatabaseKind, schema: String, table: String, isView: Bool) -> [String]? {
        switch kind {
        case .postgres:
            let relation = DatabaseDrivers.literal(pgIdentifier(schema) + "." + pgIdentifier(table))
            let columns = """
                SELECT a.attname::text, format_type(a.atttypid, a.atttypmod)::text, a.attnotnull::text, pg_get_expr(d.adbin, d.adrelid)::text \
                FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
                WHERE a.attrelid = \(relation)::regclass AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum
                """
            let constraints = """
                SELECT conname::text, contype::text, pg_get_constraintdef(oid)::text FROM pg_constraint \
                WHERE conrelid = \(relation)::regclass ORDER BY contype, conname
                """
            let indexes = """
                SELECT indexname::text, indexdef::text FROM pg_indexes \
                WHERE schemaname = \(DatabaseDrivers.literal(schema)) AND tablename = \(DatabaseDrivers.literal(table)) ORDER BY indexname
                """
            let view = "SELECT pg_get_viewdef(\(relation)::regclass, true)::text"
            return [columns, constraints, indexes] + (isView ? [view] : [])
        case .mysql, .mariadb:
            let place = "TABLE_SCHEMA = \(mysqlLiteral(schema)) AND TABLE_NAME = \(mysqlLiteral(table))"
            return [
                "SELECT COLUMN_NAME, COLUMN_KEY, COLUMN_DEFAULT, EXTRA FROM information_schema.COLUMNS WHERE \(place) ORDER BY ORDINAL_POSITION",
                "SELECT COLUMN_NAME, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME FROM information_schema.KEY_COLUMN_USAGE WHERE \(place) AND REFERENCED_TABLE_NAME IS NOT NULL ORDER BY CONSTRAINT_NAME, ORDINAL_POSITION",
                "SELECT INDEX_NAME, NON_UNIQUE, GROUP_CONCAT(COLUMN_NAME ORDER BY SEQ_IN_INDEX SEPARATOR ', ') FROM information_schema.STATISTICS WHERE \(place) GROUP BY INDEX_NAME, NON_UNIQUE ORDER BY INDEX_NAME",
                "SHOW CREATE TABLE \(mysqlIdentifier(schema)).\(mysqlIdentifier(table))",
            ]
        case .sqlite:
            let s = DatabaseDrivers.literal(schema)
            let t = DatabaseDrivers.literal(table)
            return [
                "SELECT name, type, \"notnull\", dflt_value, pk FROM pragma_table_info(\(t), \(s))",
                "SELECT \"from\", \"table\", \"to\" FROM pragma_foreign_key_list(\(t), \(s)) ORDER BY id, seq",
                """
                SELECT il.name, il."unique", il.origin, group_concat(ii.name, ', ') FROM pragma_index_list(\(t), \(s)) AS il \
                JOIN pragma_index_info(il.name, \(s)) AS ii GROUP BY il.name, il."unique", il.origin ORDER BY il.name
                """,
                "SELECT sql FROM \(pgIdentifier(schema)).sqlite_master WHERE tbl_name = \(t) AND sql IS NOT NULL ORDER BY type DESC, name",
            ]
        default:
            return nil
        }
    }

    package static func pgIdentifier(_ name: String) -> String { "\"" + name.replacingOccurrences(of: "\"", with: "\"\"", options: .literal) + "\"" }
    package static func mysqlIdentifier(_ name: String) -> String { "`" + name.replacingOccurrences(of: "`", with: "``", options: .literal) + "`" }
    /// MySQL reads a backslash in a string as an escape: doubled, with the quote.
    package static func mysqlLiteral(_ text: String) -> String {
        "'" + text.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "'", with: "''", options: .literal) + "'"
    }

    // MARK: Reading the answers

    /// The answers to `queries`, in their order, read. Pure.
    package static func parse(kind: DatabaseKind, schema: String, table: String, isView: Bool, results: [QueryResult]) -> TableStructure {
        switch kind {
        case .postgres: return postgres(schema: schema, table: table, isView: isView, results)
        case .mysql, .mariadb: return mysql(results)
        case .sqlite: return sqlite(results)
        default: return TableStructure()
        }
    }

    private static func cell(_ row: [String?], _ index: Int) -> String? { row[safe: index] ?? nil }

    private static func postgres(schema: String, table: String, isView: Bool, _ results: [QueryResult]) -> TableStructure {
        var structure = TableStructure()
        let columnRows = results[safe: 0]?.rows ?? []
        for row in columnRows {
            guard let name = cell(row, 0) else { continue }
            structure.columns[name] = Column(defaultValue: cell(row, 3))
        }
        var constraintNames: Set<String> = []
        var constraintLines: [String] = []
        for row in results[safe: 1]?.rows ?? [] {
            guard let name = cell(row, 0), let type = cell(row, 1), let definition = cell(row, 2) else { continue }
            constraintNames.insert(name)
            constraintLines.append("CONSTRAINT \(pgIdentifier(name)) \(definition)")
            let named = columnList(in: definition)
            switch type {
            case "p": for column in named { structure.columns[column, default: Column()].primary = true }
            case "u": for column in named { structure.columns[column, default: Column()].unique = true }
            case "f":
                let target = definition.range(of: "REFERENCES ").map { String(definition[$0.upperBound...]) }
                    .map { $0.components(separatedBy: " ON ").first ?? $0 }?.trimmingCharacters(in: .whitespaces)
                for column in named { structure.columns[column, default: Column()].references = target }
            default: break
            }
        }
        var extraIndexes: [String] = []
        for row in results[safe: 2]?.rows ?? [] {
            guard let name = cell(row, 0), let definition = cell(row, 1) else { continue }
            let unique = definition.uppercased().hasPrefix("CREATE UNIQUE")
            let primary = constraintNames.contains(name) && results[safe: 1]?.rows.contains { cell($0, 0) == name && cell($0, 1) == "p" } == true
            structure.indexes.append(Index(name: name, columns: columnList(in: definition).joined(separator: ", "), unique: unique, primary: primary))
            if !constraintNames.contains(name) { extraIndexes.append(definition + ";") }
        }
        let qualified = pgIdentifier(schema) + "." + pgIdentifier(table)
        if isView, let body = results[safe: 3]?.rows.first.flatMap({ cell($0, 0) }) {
            structure.ddl = "CREATE VIEW \(qualified) AS\n\(body.trimmingCharacters(in: .whitespacesAndNewlines))"
            return structure
        }
        guard !columnRows.isEmpty else { return structure }
        var lines = columnRows.compactMap { row -> String? in
            guard let name = cell(row, 0), let type = cell(row, 1) else { return nil }
            var line = "    \(pgIdentifier(name)) \(type)"
            if cell(row, 2) == "true" { line += " NOT NULL" }
            if let value = cell(row, 3) { line += " DEFAULT \(value)" }
            return line
        }
        lines += constraintLines.map { "    " + $0 }
        structure.ddl =
            "-- Built from the catalog: PostgreSQL keeps no CREATE TABLE of its own.\nCREATE TABLE \(qualified) (\n" + lines.joined(separator: ",\n") + "\n);"
            + (extraIndexes.isEmpty ? "" : "\n\n" + extraIndexes.joined(separator: "\n"))
        return structure
    }

    private static func mysql(_ results: [QueryResult]) -> TableStructure {
        var structure = TableStructure()
        for row in results[safe: 0]?.rows ?? [] {
            guard let name = cell(row, 0) else { continue }
            let key = cell(row, 1) ?? ""
            var defaultValue = cell(row, 2)
            // An AUTO_INCREMENT's or a generated column's value is said as its EXTRA.
            if defaultValue == nil, let extra = cell(row, 3), !extra.isEmpty { defaultValue = extra }
            structure.columns[name] = Column(primary: key == "PRI", unique: key == "UNI", defaultValue: defaultValue)
        }
        for row in results[safe: 1]?.rows ?? [] {
            guard let name = cell(row, 0), let table = cell(row, 1) else { continue }
            structure.columns[name, default: Column()].references = "\(table)(\(cell(row, 2) ?? ""))"
        }
        for row in results[safe: 2]?.rows ?? [] {
            guard let name = cell(row, 0) else { continue }
            structure.indexes.append(Index(name: name, columns: cell(row, 2) ?? "", unique: cell(row, 1) == "0", primary: name == "PRIMARY"))
        }
        // SHOW CREATE TABLE's second column: Create Table, or Create View.
        structure.ddl = results[safe: 3]?.rows.first.flatMap { cell($0, 1) }.map { $0 + ";" }
        return structure
    }

    private static func sqlite(_ results: [QueryResult]) -> TableStructure {
        var structure = TableStructure()
        for row in results[safe: 0]?.rows ?? [] {
            guard let name = cell(row, 0) else { continue }
            structure.columns[name] = Column(primary: (Int(cell(row, 4) ?? "0") ?? 0) > 0, defaultValue: cell(row, 3))
        }
        for row in results[safe: 1]?.rows ?? [] {
            guard let name = cell(row, 0), let table = cell(row, 1) else { continue }
            // `to` is NULL when it points at the other table's primary key.
            structure.columns[name, default: Column()].references = "\(table)(\(cell(row, 2) ?? "its primary key"))"
        }
        for row in results[safe: 2]?.rows ?? [] {
            guard let name = cell(row, 0) else { continue }
            let unique = cell(row, 1) == "1"
            let columns = cell(row, 3) ?? ""
            structure.indexes.append(Index(name: name, columns: columns, unique: unique, primary: cell(row, 2) == "pk"))
            if unique, !columns.contains(",") { structure.columns[columns, default: Column()].unique = true }
        }
        let statements = (results[safe: 3]?.rows ?? []).compactMap { cell($0, 0) }
        structure.ddl = statements.isEmpty ? nil : statements.map { $0 + ";" }.joined(separator: "\n\n")
        return structure
    }

    /// The names in a definition's first parentheses: `PRIMARY KEY (a, "b c")`
    /// → `a`, `b c`; an index's `USING btree (lower(email))` keeps the expression.
    package static func columnList(in definition: String) -> [String] {
        guard let open = definition.firstIndex(of: "(") else { return [] }
        var depth = 0
        var end = definition.endIndex
        for index in definition[open...].indices {
            if definition[index] == "(" { depth += 1 }
            if definition[index] == ")" {
                depth -= 1
                if depth == 0 {
                    end = index
                    break
                }
            }
        }
        guard end != definition.endIndex else { return [] }
        let inside = definition[definition.index(after: open)..<end]
        return inside.split(separator: ",").map { part in
            var name = part.trimmingCharacters(in: .whitespaces)
            if name.hasPrefix("\""), name.hasSuffix("\""), name.count >= 2 {
                name = String(name.dropFirst().dropLast()).replacingOccurrences(of: "\"\"", with: "\"")
            }
            return name
        }
    }

    /// As an agent's `db_schema` says it, a line a column then the indexes.
    package func agentText(columns catalog: [CatalogColumn]) -> String {
        var lines = catalog.map { column -> String in
            var line = "- \(column.name) \(column.type)"
            if !column.nullable { line += " NOT NULL" }
            if let facts = columns[column.name] {
                if let marks = facts.marks { line += " [\(marks)]" }
                if let value = facts.defaultValue { line += " DEFAULT \(value)" }
            }
            return line
        }
        if !indexes.isEmpty {
            lines.append("Indexes:")
            lines += indexes.map { "- \($0.name) (\($0.columns))\($0.primary ? " primary" : $0.unique ? " unique" : "")" }
        }
        return lines.joined(separator: "\n")
    }
}
