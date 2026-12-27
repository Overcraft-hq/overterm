import Foundation

/// Filter by This Value and Exclude This Value: a cell as a condition on
/// its column, its value written so the engine compares it with what the
/// column holds. The grid shows every value as text, and for some types
/// that text isn't the value (a BLOB's size, a time cut to milliseconds):
/// those are refused — a filter that silently finds nothing is worse. Pure.
package enum CellCondition {
    /// `"note" = 'first'`, `"note" IS NULL` — or its opposite. An excluded
    /// value leaves the rows with no value in, unless the column can't be
    /// NULL: `<>` alone would drop them too.
    package static func make(
        column: String, value: String?, type: String, excluding: Bool, nullable: Bool = true, dialect: SQLDialect
    ) -> Result<String, BrowseRefusal> {
        let name = dialect.columnReference(column)
        guard let value else { return .success(name + (excluding ? " IS NOT NULL" : " IS NULL")) }
        guard let (side, literal) = comparison(name, value: value, type: type, dialect: dialect) else {
            return .failure(.said("“\(column)”\(type.isEmpty ? "" : " (\(said(type)))") isn't compared by the text shown here: write its condition in the filter."))
        }
        guard excluding else { return .success("\(side) = \(literal)") }
        return .success(nullable ? "(\(side) <> \(literal) OR \(name) IS NULL)" : "\(side) <> \(literal)")
    }

    /// A type as the engine's people call it: MySQL's wire names lose their prefix.
    private static func said(_ type: String) -> String { type.replacingOccurrences(of: "MYSQL_TYPE_", with: "") }

    /// The column's side and the value's; nil where the text isn't the value.
    private static func comparison(_ name: String, value: String, type: String, dialect: SQLDialect) -> (String, String)? {
        // Bytes that weren't text.
        guard !value.contains("\u{FFFD}"), !value.contains("\0") else { return nil }
        let written = type
        let type = type.uppercased().trimmingCharacters(in: .whitespaces)
        let literal = dialect.literal(value)
        func isAny(_ types: String...) -> Bool { types.contains { type == $0 || type.hasPrefix($0 + "(") } }
        let isNumber = value.range(of: #"^-?(0|[1-9][0-9]*)(\.[0-9]+)?$"#, options: .regularExpression) != nil
        switch dialect.engine {
        case .postgres, .redshift:
            // Redshift takes a backslash as an escape, PostgreSQL as itself.
            if dialect.engine == .redshift, value.unicodeScalars.contains("\\") || isAny("SUPER", "GEOMETRY", "GEOGRAPHY", "HLLSKETCH", "VARBYTE") { return nil }
            // Types with no `=`: compared as they are written.
            if isAny("JSON", "XML") { return ("CAST(\(name) AS text)", literal) }
            // Read off the wire as bytes, or an array whose elements' quotes aren't psql's.
            let bytes = [
                "INET", "CIDR", "INTERVAL", "MACADDR", "MACADDR8", "TIME", "TIMETZ", "BIT", "VARBIT", "MONEY", "TSVECTOR", "TSQUERY", "POINT", "LINE",
                "LSEG", "PATH", "POLYGON", "BOX", "CIRCLE",
            ]
            if bytes.contains(type) || type.hasSuffix("[]") || type.hasSuffix("_ARRAY") || type.hasSuffix("RANGE") || type.hasPrefix("_") { return nil }
            if value.hasPrefix("\\x"), !isAny("BYTEA", "TEXT", "VARCHAR", "BPCHAR", "NAME", "CHAR") { return nil }
            return (name, literal)
        case .mysql, .mariadb:
            if isAny("MYSQL_TYPE_GEOMETRY", "MYSQL_TYPE_BIT") { return nil }
            // A JSON value is no string, and a FLOAT is nearer its text than the number it is read as.
            if isAny("MYSQL_TYPE_JSON", "MYSQL_TYPE_FLOAT") { return ("CAST(\(name) AS CHAR)", literal) }
            let numbers = ["TINY", "SHORT", "LONG", "LONGLONG", "INT24", "DOUBLE", "DECIMAL", "NEWDECIMAL"].map { "MYSQL_TYPE_" + $0 }
            return (name, isNumber && numbers.contains(type) ? value : literal)
        case .sqlite:
            // A BLOB is shown as its size.
            if value.range(of: #"^<[0-9]+ bytes>$"#, options: .regularExpression) != nil { return nil }
            let isWhole = value.range(of: #"^-?(0|[1-9][0-9]{0,17})$"#, options: .regularExpression) != nil
            if type.contains("INT") || type.contains("REAL") || type.contains("FLOA") || type.contains("DOUB") {
                // A fraction is shown to 15 digits: compared as it is shown.
                return isWhole ? (name, value) : ("CAST(\(name) AS TEXT)", literal)
            }
            if type.contains("CHAR") || type.contains("CLOB") || type.contains("TEXT") { return (name, literal) }
            // No type, or one that keeps what it was given: 5 and '5' are two values there, shown alike.
            if type.isEmpty || type.contains("BLOB") || type == "ANY" { return ("CAST(\(name) AS TEXT)", literal) }
            return isWhole ? (name, value) : ("CAST(\(name) AS TEXT)", literal)
        case .oracle:
            if OracleOps.unwritable.contains(where: { type == $0 || type.hasPrefix($0 + " ") }) { return nil }
            switch type {
            case "NUMBER": return isNumber ? (name, value) : nil
            // The formats the driver writes them in, whatever the session's are.
            case "DATE": return (name, "TO_DATE(\(literal), 'YYYY-MM-DD HH24:MI:SS')")
            case "TIMESTAMP": return (name, "TO_TIMESTAMP(\(literal), 'YYYY-MM-DD HH24:MI:SS.FF')")
            case "RAW": return (name, "HEXTORAW(\(literal))")
            case "BOOLEAN": return ["TRUE", "FALSE"].contains(value) ? (name, value) : nil
            case "VARCHAR2", "NVARCHAR2", "CHAR", "NCHAR": return (name, literal)
            default: return nil
            }
        case .clickhouse:
            return ClickHouseOps.isUnwritable(written) ? nil : (name, literal)
        case .bigquery:
            // A TIMESTAMP is shown to the millisecond, and holds microseconds.
            if type.hasPrefix("ARRAY<") || ["RECORD", "STRUCT", "JSON", "GEOGRAPHY", "RANGE", "TIMESTAMP", ""].contains(type) { return nil }
            if type == "BYTES" { return (name, "FROM_BASE64(\(literal))") }
            let casts = ["INTEGER": "INT64", "FLOAT": "FLOAT64", "BOOLEAN": "BOOL"]
            return (name, BigQueryOps.cast(literal, to: casts[type] ?? type))
        case .duckdb:
            if DuckDBOps.isNested(type) || isAny("BLOB", "BIT", "GEOMETRY", "ARRAY", "") { return nil }
            return (name, literal)
        }
    }
}
