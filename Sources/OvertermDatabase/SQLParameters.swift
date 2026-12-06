import Foundation

/// A console's `:name` placeholders (DB-G7): found outside strings and
/// comments (`SQLText.placeholders`), their values asked once a run and
/// remembered by the console, and each written as a value in the
/// connection's own SQL — a number as it is, NULL, else a string literal,
/// so a value never ends the statement it is in. Pure.
package enum SQLParameters {
    /// The dialect values are written in; nil where the console isn't SQL.
    package static func dialect(_ kind: DatabaseKind) -> SQLDialect? {
        switch kind {
        case .postgres: .postgres
        case .redshift: .redshift
        case .mysql: .mysql
        case .mariadb: .mariadb
        case .sqlite: .sqlite
        case .oracle: .oracle
        case .clickhouse: .clickhouse
        case .bigquery: .bigquery
        case .duckdb: .duckdb
        default: nil
        }
    }

    /// The names the statements ask for, each once, in order.
    package static func names(in statements: [String], kind: DatabaseKind) -> [String] {
        guard dialect(kind) != nil else { return [] }
        var names: [String] = []
        for statement in statements {
            for placeholder in SQLText.placeholders(in: statement) where !names.contains(placeholder.name) { names.append(placeholder.name) }
        }
        return names
    }

    /// A typed value as SQL: `NULL` (any case) is NULL, a plain number is a
    /// number, anything else a string literal in the dialect's quoting.
    package static func value(_ typed: String, dialect: SQLDialect) -> String {
        let text = typed.trimmingCharacters(in: .whitespaces)
        if text.uppercased() == "NULL" { return "NULL" }
        if text.range(of: #"^-?(0|[1-9][0-9]*)(\.[0-9]+)?$"#, options: .regularExpression) != nil { return text }
        return dialect.literal(typed)
    }

    /// The statements with their placeholders replaced by `values`; nil when
    /// one has no value.
    package static func filled(_ statements: [String], values: [String: String], kind: DatabaseKind) -> [String]? {
        guard let dialect = dialect(kind) else { return statements }
        guard names(in: statements, kind: kind).allSatisfy({ values[$0] != nil }) else { return nil }
        return statements.map { statement in
            SQLText.replacingPlaceholders(in: statement) { name in values[name].map { value($0, dialect: dialect) } }
        }
    }
}
