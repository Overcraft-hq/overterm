import Foundation

/// A result's way along its foreign keys (DB-N4): a cell of a column that
/// points at another table opens the row it points at — Go to Referenced
/// Row —, and a row opens, for each table whose key points at it, the rows
/// that do — Rows Referencing This. Each a read in a result tab of its
/// own, the value written as a literal of the connection's SQL. For a
/// result that is one table's rows (`EditableQuery`), on PostgreSQL,
/// MySQL, MariaDB and SQLite, from the catalog (`TableStructure`). Pure but
/// for `read`.
package struct ResultRelations: Equatable, Sendable {
    /// A table and the column a value is looked for in.
    package struct Target: Equatable, Sendable {
        package var schema: String?
        package var table: String
        /// nil: the table's primary key (SQLite says a foreign key's `to` that way).
        package var column: String?

        package init(schema: String?, table: String, column: String?) {
            self.schema = schema
            self.table = table
            self.column = column
        }
    }

    /// A table whose foreign key points at this result's table.
    package struct Child: Equatable, Sendable {
        package var schema: String?
        package var table: String
        /// Its column that holds the key.
        package var column: String
        /// The column of this result's table it points at.
        package var referenced: String

        package init(schema: String?, table: String, column: String, referenced: String) {
            self.schema = schema
            self.table = table
            self.column = column
            self.referenced = referenced
        }

        package var title: String { "\(table).\(column)" }
    }

    /// By the result's column name: where its value points.
    package var parents: [String: Target] = [:]
    package var children: [Child] = []
    package var dialect: SQLDialect

    package init(parents: [String: Target] = [:], children: [Child] = [], dialect: SQLDialect) {
        self.parents = parents
        self.children = children
        self.dialect = dialect
    }

    package var isEmpty: Bool { parents.isEmpty && children.isEmpty }

    /// The kinds whose catalog says their foreign keys.
    package static var kinds: Set<DatabaseKind> { TableStructure.kinds }

    // MARK: Statements

    /// A cell's value as SQL: always a string literal — the engines compare
    /// it with a number or a uuid column as that type. A cell's text is its
    /// value: "NULL" is the string, only a nil value is NULL (no row), and
    /// `1 OR 1=1` stays one quoted word.
    package func literal(_ value: String) -> String { dialect.literal(value) }

    private func qualified(_ schema: String?, _ table: String) -> String {
        dialect.qualified(TableName(schema: schema, name: table))
    }

    /// The row a cell's value points at; nil for NULL, or a column that points nowhere known.
    package func referencedRow(column: String, value: String?, primaryKey: String? = nil) -> String? {
        guard let value, let target = parents[column], let key = target.column ?? primaryKey else { return nil }
        return "SELECT * FROM \(qualified(target.schema, target.table)) WHERE \(dialect.identifier(key)) = \(literal(value)) LIMIT 1"
    }

    /// The rows of a child table pointing at a row, by the value of the column they point at.
    package func referencingRows(_ child: Child, value: String?, limit: Int = 100) -> String? {
        guard let value else { return nil }
        return "SELECT * FROM \(qualified(child.schema, child.table)) WHERE \(dialect.identifier(child.column)) = \(literal(value)) LIMIT \(limit)"
    }

    // MARK: Reading the catalog

    /// `table(col)`, `schema.table(col)`, `"Odd Name"(id)` — what
    /// `TableStructure.Column.references` holds; nil for a key over several columns.
    package static func target(_ references: String) -> Target? {
        guard let open = references.lastIndex(of: "("), references.hasSuffix(")") else { return nil }
        let name = references[..<open].trimmingCharacters(in: .whitespaces)
        let inside = String(references[open...])
        let columns = TableStructure.columnList(in: inside)
        guard columns.count == 1, !name.isEmpty else { return nil }
        let parts = splitQualified(name)
        guard let table = parts.last else { return nil }
        let column = columns[0] == "its primary key" ? nil : columns[0]
        return Target(schema: parts.count > 1 ? parts[parts.count - 2] : nil, table: table, column: column)
    }

    /// `a."b.c"` → `a`, `b.c`: dots outside quotes part the name.
    private static func splitQualified(_ name: String) -> [String] {
        var parts: [String] = []
        var current = ""
        var quote: Character?
        for character in name {
            if let open = quote {
                if character == open { quote = nil } else { current.append(character) }
            } else if character == "\"" || character == "`" {
                quote = character
            } else if character == "." {
                parts.append(current)
                current = ""
            } else {
                current.append(character)
            }
        }
        parts.append(current)
        return parts.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    /// The statement that lists the tables pointing at one; nil where the kind has none.
    package static func childrenQuery(kind: DatabaseKind, schema: String, table: String) -> String? {
        switch kind {
        case .postgres:
            let relation = DatabaseDrivers.literal(TableStructure.pgIdentifier(schema) + "." + TableStructure.pgIdentifier(table))
            return """
                SELECT cn.nspname::text, cl.relname::text, a.attname::text, af.attname::text FROM pg_constraint c \
                JOIN pg_class cl ON cl.oid = c.conrelid JOIN pg_namespace cn ON cn.oid = cl.relnamespace \
                JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = c.conkey[1] \
                JOIN pg_attribute af ON af.attrelid = c.confrelid AND af.attnum = c.confkey[1] \
                WHERE c.contype = 'f' AND c.confrelid = \(relation)::regclass AND array_length(c.conkey, 1) = 1 ORDER BY 2, 3
                """
        case .mysql, .mariadb:
            return """
                SELECT TABLE_SCHEMA, TABLE_NAME, COLUMN_NAME, REFERENCED_COLUMN_NAME FROM information_schema.KEY_COLUMN_USAGE \
                WHERE REFERENCED_TABLE_SCHEMA = \(TableStructure.mysqlLiteral(schema)) AND REFERENCED_TABLE_NAME = \(TableStructure.mysqlLiteral(table)) ORDER BY TABLE_NAME, COLUMN_NAME
                """
        case .sqlite:
            let s = DatabaseDrivers.literal(schema)
            return """
                SELECT NULL, m.name, f."from", f."to" FROM \(TableStructure.pgIdentifier(schema)).sqlite_master AS m \
                JOIN pragma_foreign_key_list(m.name, \(s)) AS f WHERE m.type = 'table' AND f."table" = \(DatabaseDrivers.literal(table)) COLLATE NOCASE ORDER BY m.name
                """
        default:
            return nil
        }
    }

    /// The children query's answer: schema, table, column, the column it points at (nil: the primary key).
    package static func children(_ result: QueryResult, primaryKey: String?) -> [Child] {
        result.rows.compactMap { row in
            guard let table = row[safe: 1] ?? nil, let column = row[safe: 2] ?? nil, let referenced = (row[safe: 3] ?? nil) ?? primaryKey else { return nil }
            return Child(schema: row[safe: 0] ?? nil, table: table, column: column, referenced: referenced)
        }
    }

    /// A result's relations: its table's parents among its columns, and the
    /// tables pointing at it — plain reads on its session, kept out of the
    /// history; nil when the result isn't one table's or the kind says no keys.
    @MainActor
    package static func read(sql: String, columns: [String], session: DatabaseSession) async -> ResultRelations? {
        let kind = session.connection.kind
        guard kinds.contains(kind), let dialect = SQLParameters.dialect(kind), case .success(let query) = EditableQuery.parse(sql),
            let schema = query.table.schema ?? session.schema
        else { return nil }
        guard let structure = await session.loadStructure(query.table.name, in: schema), structure.failure == nil else { return nil }
        var relations = ResultRelations(dialect: dialect)
        for column in columns {
            guard let references = structure.columns[column]?.references, var target = Self.target(references) else { continue }
            // MySQL's and SQLite's say no schema: the same one.
            if target.schema == nil, kind != .postgres { target.schema = kind == .sqlite ? nil : schema }
            // SQLite's key to "its primary key": that table's, read.
            if target.column == nil, let parent = await session.loadStructure(target.table, in: target.schema ?? schema) {
                let keys = parent.columns.filter(\.value.primary).map(\.key)
                guard keys.count == 1 else { continue }
                target.column = keys[0]
            }
            relations.parents[column] = target
        }
        let primary = structure.columns.filter(\.value.primary).map(\.key)
        if let childrenSQL = childrenQuery(kind: kind, schema: schema, table: query.table.name) {
            var answer: Result<QueryResult, Error>?
            await session.run([childrenSQL], limit: 500) { _, outcome in answer = outcome }
            if case .success(let result)? = answer {
                relations.children = children(result, primaryKey: primary.count == 1 ? primary[0] : nil).filter { columns.contains($0.referenced) }
            }
        }
        return relations
    }
}
