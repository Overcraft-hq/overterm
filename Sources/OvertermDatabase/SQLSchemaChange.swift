import Foundation

/// What a statement changes of the catalog the panel and completion read
/// — the schemas, a schema's tables, their columns and structures — so
/// that only that is dropped and read again after it ran. Read
/// from `SQLText.tokens`: a keyword in a comment or a string is none.
/// Pure.
package struct SQLSchemaChange: Equatable, Sendable {
    /// One part of the catalog a statement touched. A nil schema is the
    /// name written unqualified: the session's own schema, or wherever the
    /// catalog already lists that table.
    package enum Target: Hashable, Sendable {
        /// A table, view or sequence: its schema's tables and columns, and its structure.
        case table(schema: String?, name: String)
        /// Every table of a schema — an index dropped by its own name, a type altered.
        case schema(String?)
    }

    /// Nothing can be said of what changed: everything read is dropped.
    package var everything = false
    /// The list of schemas itself (a schema or database made, dropped or attached).
    package var schemaList = false
    package var targets: Set<Target> = []

    package init(everything: Bool = false, schemaList: Bool = false, targets: Set<Target> = []) {
        self.everything = everything
        self.schemaList = schemaList
        self.targets = targets
    }

    package static let none = SQLSchemaChange()
    package static let all = SQLSchemaChange(everything: true)

    package var isNone: Bool { !everything && !schemaList && targets.isEmpty }

    package mutating func formUnion(_ other: SQLSchemaChange) {
        everything = everything || other.everything
        schemaList = schemaList || other.schemaList
        targets.formUnion(other.targets)
    }

    /// What the statements change together.
    package static func of(_ statements: [String], engine: SQLDialect.Engine) -> SQLSchemaChange {
        statements.reduce(into: .none) { $0.formUnion(of($1, engine: engine)) }
    }

    /// What the statement changes, in the engine's SQL.
    package static func of(_ statement: String, engine: SQLDialect.Engine) -> SQLSchemaChange {
        var reader = Reader(tokens: SQLText.tokens(in: statement), engine: engine)
        return reader.change()
    }

    // MARK: Reading

    /// Statements that change no catalog: reads, rows written, a session's settings.
    static let leavesCatalog: Set<String> = [
        "SELECT", "WITH", "SHOW", "DESCRIBE", "DESC", "EXPLAIN", "VALUES", "TABLE", "PRAGMA", "INSERT", "UPDATE", "DELETE", "MERGE",
        "UPSERT", "REPLACE", "SET", "RESET", "USE", "COMMIT", "END", "SAVEPOINT", "RELEASE", "START", "GRANT", "REVOKE", "LOCK",
        "UNLOCK", "ANALYZE", "ANALYSE", "VACUUM", "REINDEX", "CLUSTER", "CHECKPOINT", "OPTIMIZE", "LISTEN", "NOTIFY", "UNLISTEN",
        "PREPARE", "DEALLOCATE", "DISCARD", "FETCH", "MOVE", "CLOSE", "DECLARE", "LOAD", "INSTALL", "FORCE", "SYSTEM", "KILL",
        "CHECK", "FLUSH", "HANDLER", "HELP", "REFRESH", "SUMMARIZE", "EXPORT", "COPY", "PUT", "GET", "REMOVE", "LIST", "SECURITY",
        "XA", "CACHE", "PIVOT", "UNPIVOT", "FROM",
    ]

    /// Words between CREATE (or DROP, ALTER) and what it makes.
    static let modifiers: Set<String> = [
        "OR", "REPLACE", "TEMP", "TEMPORARY", "UNLOGGED", "GLOBAL", "LOCAL", "EXTERNAL", "UNIQUE", "BITMAP", "MATERIALIZED",
        "RECURSIVE", "EDITIONABLE", "NONEDITIONABLE", "EDITIONING", "FORCE", "NOFORCE", "NO", "PRIVATE", "SHARED", "TRANSIENT",
        "VIRTUAL", "PERSISTENT", "FOREIGN", "LIVE", "WINDOW", "SNAPSHOT", "ONLINE", "OFFLINE", "IGNORE", "SQL", "SECURITY",
        "DEFINER", "INVOKER", "ALGORITHM", "UNDEFINED", "MERGE", "TEMPTABLE", "SECURE", "CONSTRAINT", "SHARDED", "DUPLICATED",
        "IMMUTABLE", "BLOCKCHAIN", "JSON", "RELATIONAL", "DUALITY", "PUBLIC",
    ]

    /// What a CREATE, ALTER or DROP may name whose change no catalog read here shows.
    static let notInCatalog: Set<String> = [
        "FUNCTION", "FUNCTIONS", "PROCEDURE", "ROLE", "GROUP", "POLICY", "RULE", "AGGREGATE", "OPERATOR", "PUBLICATION",
        "SUBSCRIPTION", "SERVER", "STATISTICS", "CAST", "COLLATION", "CONVERSION", "LANGUAGE", "EVENT", "MACRO", "SECRET",
        "PACKAGE", "SYNONYM", "QUOTA", "PROFILE", "SETTINGS", "ROW", "SESSION", "SYSTEM", "DEFAULT", "TABLESPACE", "DIRECTORY",
        "LIBRARY", "JAVA", "CONTEXT", "TRIGGER", "ACCESS", "TEXT", "TRANSFORM", "LOGFILE", "RESOURCE", "SPATIAL", "NAMED",
        "MASKING", "AUDIT", "OUTLINE", "DIMENSION", "EDITION", "FLASHBACK", "LOCKDOWN", "PLUGGABLE", "MODEL", "SAMPLE", "WORKLOAD",
        "CAPABILITY", "RESTORE", "CATALOG", "REPLICATION",
    ]

    private struct Reader {
        var tokens: [SQLText.Token]
        var engine: SQLDialect.Engine
        var at = 0

        init(tokens: [SQLText.Token], engine: SQLDialect.Engine) {
            self.tokens = tokens
            self.engine = engine
        }

        var keyword: String? { at < tokens.count ? tokens[at].keyword : nil }

        mutating func next() { at += 1 }

        /// Passes over the word when it stands here.
        @discardableResult
        mutating func skip(_ word: String) -> Bool {
            guard keyword == word else { return false }
            next()
            return true
        }

        mutating func skipIfExists() {
            if keyword == "IF" {
                next()
                skip("NOT")
                skip("EXISTS")
            }
        }

        /// A dotted name — `a`, `s.a`, `db.s.a`, BigQuery's `` `p.d.t` `` —
        /// as its parts; nil where no name stands.
        mutating func name() -> [String]? {
            var parts: [String] = []
            while at < tokens.count {
                guard let part = tokens[at].name else { break }
                if engine == .bigquery, case .quoted = tokens[at] {
                    parts += part.split(separator: ".").map(String.init)
                } else {
                    parts.append(part)
                }
                next()
                guard at < tokens.count, tokens[at] == .symbol(".") else { break }
                next()
            }
            return parts.isEmpty ? nil : parts
        }

        /// Names separated by commas.
        mutating func names() -> [[String]] {
            var found: [[String]] = []
            while let one = name() {
                found.append(one)
                guard at < tokens.count, tokens[at] == .symbol(",") else { break }
                next()
            }
            return found
        }

        static func table(_ parts: [String]) -> Target {
            .table(schema: parts.count > 1 ? parts[parts.count - 2] : nil, name: parts[parts.count - 1])
        }

        static func schema(of parts: [String]) -> String? { parts.count > 1 ? parts[parts.count - 2] : nil }

        /// Whether a word stands anywhere after here, outside parentheses.
        func find(_ word: String, from start: Int? = nil) -> Int? {
            var depth = 0
            for index in (start ?? at)..<tokens.count {
                switch tokens[index] {
                case .symbol("("): depth += 1
                case .symbol(")"): depth -= 1
                default: if depth == 0, tokens[index].keyword == word { return index }
                }
            }
            return nil
        }

        mutating func change() -> SQLSchemaChange {
            guard let verb = keyword else { return .none }
            next()
            switch verb {
            case "CREATE", "ALTER", "DROP", "UNDROP":
                while let word = keyword, SQLSchemaChange.modifiers.contains(word) { next() }
                if verb == "ALTER", keyword == "SESSION" || keyword == "SYSTEM" { return .none }
                return object(verb: verb)
            case "TRUNCATE":
                skip("TABLE")
                skipIfExists()
                skip("ONLY")
                let found = names()
                return found.isEmpty ? .all : SQLSchemaChange(targets: Set(found.map(Self.table)))
            case "RENAME":
                if keyword == "DATABASE" || keyword == "SCHEMA" {
                    next()
                    return schemas(names: renamed())
                }
                skip("TABLE")
                skip("TABLES")
                skip("DICTIONARY")
                let pairs = renamed()
                return pairs.isEmpty ? .all : SQLSchemaChange(targets: Set(pairs.map(Self.table)))
            case "EXCHANGE":
                next()  // TABLES, DICTIONARIES
                var found: [[String]] = []
                while let one = name() {
                    found.append(one)
                    guard keyword == "AND" else { break }
                    next()
                }
                return found.isEmpty ? .all : SQLSchemaChange(targets: Set(found.map(Self.table)))
            case "COMMENT":
                guard skip("ON") else { return .none }
                return comment()
            case "ATTACH", "DETACH":
                if engine == .clickhouse { return object(verb: verb) }
                // SQLite's and DuckDB's: another database file, a schema of its own.
                return SQLSchemaChange(schemaList: true)
            case "FLASHBACK":
                guard engine == .oracle, skip("TABLE") else { return .none }
                let found = names()
                return found.isEmpty ? .all : SQLSchemaChange(targets: Set(found.map(Self.table)))
            case "PURGE":
                return .none
            case "IMPORT":
                return .all
            case "SELECT":
                return selectInto()
            case "COPY":
                // DuckDB's COPY FROM DATABASE copies a whole database's tables.
                return engine == .duckdb && keyword == "FROM" && at + 1 < tokens.count && tokens[at + 1].keyword == "DATABASE" ? .all : .none
            case "BEGIN", "DECLARE":
                // Oracle's PL/SQL block can run any DDL (EXECUTE IMMEDIATE); elsewhere a transaction begins.
                return engine == .oracle ? .all : .none
            case "DO", "CALL", "EXEC", "EXECUTE":
                // A block or a procedure: what it changes can't be read here.
                return .all
            case "ROLLBACK", "ABORT":
                // DDL in a transaction undone: these engines' DDL is transactional.
                return [.postgres, .redshift, .sqlite, .duckdb].contains(engine) ? .all : .none
            default:
                return SQLSchemaChange.leavesCatalog.contains(verb) ? .none : .all
            }
        }

        /// `a TO b, c TO d` — both sides of each.
        mutating func renamed() -> [[String]] {
            var found: [[String]] = []
            while let from = name() {
                found.append(from)
                if keyword == "TO" || keyword == "AS" {
                    next()
                    if let to = name() { found.append(to) }
                }
                guard at < tokens.count, tokens[at] == .symbol(",") else { break }
                next()
            }
            return found
        }

        func schemas(names: [[String]]) -> SQLSchemaChange {
            SQLSchemaChange(schemaList: true, targets: Set(names.compactMap(\.last).map { Target.schema($0) }))
        }

        /// After CREATE, ALTER or DROP and their modifiers: what they make or change.
        mutating func object(verb: String) -> SQLSchemaChange {
            guard let object = keyword else { return .all }
            next()
            switch object {
            case "TABLE", "VIEW", "SEQUENCE", "DICTIONARY", "TABLES":
                skipIfExists()
                skip("ONLY")
                let found = verb == "DROP" || verb == "DETACH" ? names() : name().map { [$0] } ?? []
                guard !found.isEmpty else { return .all }
                var change = SQLSchemaChange(targets: Set(found.map(Self.table)))
                // ALTER TABLE a RENAME [TO|AS] b — never RENAME [COLUMN] x TO y.
                if verb == "ALTER", let rename = find("RENAME") {
                    at = rename + 1
                    let named = skip("TO") || skip("AS")
                    if named || !["COLUMN", "CONSTRAINT", "INDEX", "KEY"].contains(keyword ?? ""), var to = name(), named || keyword != "TO" {
                        if to.count == 1, let schema = Self.schema(of: found[0]) { to.insert(schema, at: 0) }
                        change.targets.insert(Self.table(to))
                    }
                }
                if verb == "ALTER", let set = find("SET"), set + 2 < tokens.count, tokens[set + 1].keyword == "SCHEMA",
                    let schema = tokens[set + 2].name
                {
                    change.targets.insert(.schema(schema))
                }
                return change
            case "INDEX", "KEY":
                skip("CONCURRENTLY")
                skipIfExists()
                if verb == "CREATE" {
                    // [name] ON [ONLY] table
                    guard let on = find("ON") else { return .all }
                    at = on + 1
                    skip("ONLY")
                    guard let table = name() else { return .all }
                    return SQLSchemaChange(targets: [Self.table(table)])
                }
                let indexes = names()
                if keyword == "ON" {
                    next()
                    if let table = name() { return SQLSchemaChange(targets: [Self.table(table)]) }
                }
                guard !indexes.isEmpty else { return .all }
                // An index by its own name: whichever table of its schema had it.
                return SQLSchemaChange(targets: Set(indexes.map { Target.schema(Self.schema(of: $0)) }))
            case "SCHEMA", "DATABASE", "NAMESPACE":
                if object == "DATABASE", engine == .postgres || engine == .redshift || engine == .oracle {
                    // Another database: not one of this connection's schemas.
                    return .none
                }
                skipIfExists()
                guard let named = name() else { return SQLSchemaChange(schemaList: true) }
                return SQLSchemaChange(schemaList: true, targets: [.schema(named.last)])
            case "USER":
                // An Oracle user is a schema; elsewhere a login.
                return engine == .oracle ? SQLSchemaChange(schemaList: true) : .none
            case "TYPE", "DOMAIN", "ENUM":
                skipIfExists()
                return SQLSchemaChange(targets: [.schema(name().flatMap(Self.schema))])
            default:
                // Anything else may be what the catalog lists: all of it read again.
                return SQLSchemaChange.notInCatalog.contains(object) ? .none : .all
            }
        }

        /// COMMENT ON TABLE x, ON COLUMN x.c, ON VIEW, ON SCHEMA s.
        mutating func comment() -> SQLSchemaChange {
            while let word = keyword, SQLSchemaChange.modifiers.contains(word) { next() }
            guard let object = keyword else { return .none }
            next()
            switch object {
            case "TABLE", "VIEW", "SEQUENCE":
                return name().map { SQLSchemaChange(targets: [Self.table($0)]) } ?? .all
            case "COLUMN":
                guard let parts = name(), parts.count > 1 else { return .all }
                return SQLSchemaChange(targets: [Self.table(Array(parts.dropLast()))])
            case "SCHEMA":
                return name().map { SQLSchemaChange(targets: [.schema($0.last)]) } ?? .all
            default:
                return .none
            }
        }

        /// PostgreSQL's `SELECT … INTO [TEMP] [TABLE] name FROM …` makes a table;
        /// elsewhere SELECT INTO fills variables or a file.
        mutating func selectInto() -> SQLSchemaChange {
            guard engine == .postgres || engine == .redshift, let into = find("INTO", from: at) else { return .none }
            at = into + 1
            while let word = keyword, ["TEMP", "TEMPORARY", "UNLOGGED", "TABLE"].contains(word) { next() }
            guard let table = name() else { return .all }
            return SQLSchemaChange(targets: [Self.table(table)])
        }
    }
}

extension DatabaseKind {
    /// The SQL whose statements `SQLSchemaChange` reads; nil for the rest,
    /// whose writes drop the whole catalog read.
    package var schemaChangeEngine: SQLDialect.Engine? { SQLParameters.dialect(self)?.engine }
}
