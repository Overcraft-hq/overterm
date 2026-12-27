import Foundation

/// A result's rows as text to copy or save: TSV (what a spreadsheet takes
/// from the pasteboard), CSV, JSON, a Markdown table, INSERT statements.
/// Pure.
package enum ResultExport {
    package enum Format: String, CaseIterable, Identifiable {
        case tsv, csv, json, markdown, insert
        package var id: String { rawValue }

        package var title: String {
            switch self {
            case .tsv: "Tab-Separated"
            case .csv: "CSV"
            case .json: "JSON"
            case .markdown: "Markdown Table"
            case .insert: "INSERT Statements"
            }
        }

        package var fileExtension: String {
            switch self {
            case .tsv: "tsv"
            case .csv: "csv"
            case .json: "json"
            case .markdown: "md"
            case .insert: "sql"
            }
        }
    }

    /// How INSERT statements write a connection's names and values
    /// (DB-U8): its own quoting, and each column's type deciding a number
    /// — never the value's look ("007" is text in a text column).
    package struct InsertStyle {
        package var identifier: (String) -> String
        package var literal: (String) -> String
        /// Each column's type as the database names it; "" when unknown.
        package var types: [String]

        package init(identifier: @escaping (String) -> String, literal: @escaping (String) -> String, types: [String]) {
            self.identifier = identifier
            self.literal = literal
            self.types = types
        }

        /// A table's name, each part quoted: `"shop"."orders"`.
        package func table(_ name: String) -> String {
            name.split(separator: ".").map { identifier(String($0)) }.joined(separator: ".")
        }

        package func value(_ value: String?, column: Int) -> String {
            guard let value else { return "NULL" }
            let type = column < types.count ? types[column] : ""
            if ResultExport.isNumeric(type), Double(value) != nil { return value }
            return literal(value)
        }
    }

    /// A column type that holds a number, as the engines name theirs:
    /// int4, BIGINT, Int64, UInt8, NUMERIC(10,2), Decimal(18, 4), FLOAT64,
    /// double precision, REAL. Pure.
    package static func isNumeric(_ type: String) -> Bool {
        var name = type.lowercased().trimmingCharacters(in: .whitespaces)
        // ClickHouse's wrappers: Nullable(Int32), LowCardinality(…).
        for wrapper in ["nullable(", "lowcardinality("] where name.hasPrefix(wrapper) && name.hasSuffix(")") {
            name = String(name.dropFirst(wrapper.count).dropLast())
        }
        if let paren = name.firstIndex(of: "(") { name = String(name[..<paren]).trimmingCharacters(in: .whitespaces) }
        if name.hasSuffix(" unsigned") { name = String(name.dropLast(" unsigned".count)) }
        let numeric: Set<String> = [
            "int", "integer", "int2", "int4", "int8", "smallint", "bigint", "tinyint", "mediumint", "serial", "bigserial", "smallserial",
            "decimal", "numeric", "number", "real", "float", "float4", "float8", "double", "double precision", "money",
            "int16", "int32", "int64", "int128", "int256", "uint8", "uint16", "uint32", "uint64", "uint128", "uint256",
            "float32", "float64", "decimal32", "decimal64", "decimal128", "decimal256", "bignumeric", "hugeint", "ubigint", "uinteger", "usmallint",
            "utinyint",
        ]
        return numeric.contains(name)
    }

    /// Names an object can hold together: a join's second `id` is `id_2`,
    /// or the next number no column has. Pure.
    static func distinct(_ names: [String]) -> [String] {
        var used = Set(names)
        var seen: Set<String> = []
        return names.map { name in
            if seen.insert(name).inserted { return name }
            var number = 2
            while used.contains("\(name)_\(number)") { number += 1 }
            used.insert("\(name)_\(number)")
            return "\(name)_\(number)"
        }
    }

    package static func text(
        _ format: Format, columns: [String], rows: [[String?]], table: String = "table_name", header: Bool = true, insert style: InsertStyle? = nil
    ) -> String {
        switch format {
        case .tsv:
            // Any line break is one space: a `\r` alone starts a row in a spreadsheet too.
            func field(_ value: String?) -> String {
                guard let value, value.utf8.contains(where: { "\t\n\r".utf8.contains($0) }) else { return value ?? "" }
                return String(value.map { $0 == "\t" || $0.isNewline ? " " : $0 })
            }
            let lines = rows.map { $0.map(field) }
            return ((header ? [columns] : []) + lines).map { $0.joined(separator: "\t") }.joined(separator: "\n")
        case .csv:
            func field(_ value: String?) -> String {
                guard let value else { return "" }
                // By byte: a `\r\n` is one Character, equal to neither.
                guard value.utf8.contains(where: { ",\"\n\r".utf8.contains($0) }) else { return value }
                return "\"" + value.replacingOccurrences(of: "\"", with: "\"\"", options: .literal) + "\""
            }
            return ((header ? [columns.map(field)] : []) + rows.map { $0.map(field) }).map { $0.joined(separator: ",") }.joined(separator: "\n")
                + "\n"
        case .json:
            let keys = distinct(columns)
            let objects = rows.map { row in
                Dictionary(uniqueKeysWithValues: zip(keys, row).map { ($0, $1.map { $0 as Any } ?? NSNull()) })
            }
            let data = try? JSONSerialization.data(withJSONObject: objects, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
            return data.map { String(decoding: $0, as: UTF8.self) } ?? "[]"
        case .markdown:
            // Any line break is a space: a `\r` alone ends a row here too.
            func cell(_ value: String?) -> String {
                String((value ?? "NULL").map { $0.isNewline ? " " : $0 }).replacingOccurrences(of: "|", with: "\\|", options: .literal)
            }
            var lines = ["| " + columns.map(cell).joined(separator: " | ") + " |", "|" + columns.map { _ in " --- |" }.joined()]
            lines += rows.map { "| " + $0.map(cell).joined(separator: " | ") + " |" }
            return lines.joined(separator: "\n")
        case .insert:
            if let style {
                let names = columns.map(style.identifier).joined(separator: ", ")
                let into = style.table(table)
                return rows.map { row in
                    "INSERT INTO \(into) (\(names)) VALUES (\(row.enumerated().map { style.value($1, column: $0) }.joined(separator: ", ")));"
                }.joined(separator: "\n")
            }
            func literal(_ value: String?) -> String {
                guard let value else { return "NULL" }
                return isPlainNumber(value) ? value : "'" + value.replacingOccurrences(of: "'", with: "''", options: .literal) + "'"
            }
            let into = plainName(table)
            // A column with no name gets a number, one that no other has.
            var used = Set(columns)
            let names = columns.enumerated().map { index, name in
                guard name.isEmpty else { return plainName(name) }
                var number = index + 1
                while !used.insert(String(number)).inserted { number += 1 }
                return plainName(String(number))
            }
            .joined(separator: ", ")
            return rows.map { "INSERT INTO \(into) (\(names)) VALUES (\($0.map(literal).joined(separator: ", ")));" }.joined(separator: "\n")
        }
    }

    /// A name as SQL takes it where no connection says how: a file's header
    /// row holds anything, and what is copied goes into a console — nothing
    /// in a name may be read as more than the name. A line break is one of
    /// its characters, as in a spreadsheet's heading of two lines.
    static func plainName(_ text: String) -> String {
        func isLetter(_ scalar: Unicode.Scalar) -> Bool { scalar == "_" || scalar.isASCII && scalar.properties.isAlphabetic }
        let scalars = text.unicodeScalars
        if let first = scalars.first, isLetter(first), scalars.allSatisfy({ isLetter($0) || ("0"..."9").contains($0) }) { return text }
        let odd = CharacterSet.controlCharacters.subtracting(.newlines).subtracting(CharacterSet(charactersIn: "\t"))
        let name = String(String.UnicodeScalarView(scalars.map { odd.contains($0) ? " " : $0 }))
        return "\"" + name.replacingOccurrences(of: "\"", with: "\"\"", options: .literal) + "\""
    }

    /// Whether a value of no known type goes without quotes: digits as SQL
    /// writes them. A leading zero would be lost, and `nan` or `0x10` read
    /// as something else.
    static func isPlainNumber(_ value: String) -> Bool {
        func isDigit(_ byte: UInt8?) -> Bool { byte.map { (0x30...0x39).contains($0) } ?? false }
        let digits = value.hasPrefix("-") ? value.dropFirst() : value[...]
        guard isDigit(digits.utf8.first), isDigit(digits.utf8.last), !digits.lowercased().hasPrefix("0x"), Double(value) != nil else { return false }
        return !digits.hasPrefix("0") || digits == "0" || digits.hasPrefix("0.")
    }

    /// Rows sorted by a column: numbers as numbers, NULLs last.
    package static func sorted(_ rows: [[String?]], by column: Int, ascending: Bool) -> [[String?]] {
        sortedIndexes(rows, by: column, ascending: ascending).map { rows[$0] }
    }

    /// The rows' indexes in that order — the grid keeps where each row came
    /// from, so an edit lands on the row it was made on.
    package static func sortedIndexes(_ rows: [[String?]], by column: Int, ascending: Bool) -> [Int] {
        rows.indices.sorted { i, j in
            let a = rows[i]
            let b = rows[j]
            let x = column < a.count ? a[column] : nil
            let y = column < b.count ? b[column] : nil
            switch (x, y) {
            case (nil, nil): return false
            case (nil, _): return false
            case (_, nil): return true
            case (let x?, let y?):
                if let p = Double(x), let q = Double(y) { return ascending ? p < q : p > q }
                let order = x.localizedStandardCompare(y)
                return ascending ? order == .orderedAscending : order == .orderedDescending
            }
        }
    }
}
