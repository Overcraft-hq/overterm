import Foundation

/// A result looked into (DB-G6): its fetched rows searched, the selected
/// rows counted and their numbers summed, one row's values read whole.
/// Pure; the grid and the console's status bar use it.
package enum ResultSearch {
    /// The rows any of whose cells holds every word of `text`, case
    /// ignored — all of them for no text. Only the rows fetched: the
    /// database isn't asked.
    /// `columns`: those shown, a hidden one not searched; nil for all.
    package static func matching(_ rows: [[String?]], _ text: String, columns: [Int]? = nil) -> [Int] {
        let words = text.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return Array(rows.indices) }
        return rows.indices.filter { index in
            let cells = columns.map { $0.map { rows[index][safe: $0] ?? nil } } ?? rows[index]
            return words.allSatisfy { word in cells.contains { $0?.localizedCaseInsensitiveContains(word) == true } }
        }
    }
}

/// The grid's selection: its rows' values, and the column last clicked.
package struct ResultSelection: Equatable, Sendable {
    package var columns: [String]
    package var rows: [[String?]]
    package var column: Int?
    /// The first selected row's cells as they stand: NULL, a new row's
    /// default (nil) and a field removed are three things.
    package var record: [CellValue?] = []
    /// Its place on screen, from 0; nil with none selected.
    package var place: Int?

    package init(columns: [String], rows: [[String?]], column: Int?, record: [CellValue?] = [], place: Int? = nil) {
        self.columns = columns
        self.rows = rows
        self.column = column
        self.record = record
        self.place = place
    }

    /// The status bar's words: how many rows, and — when the clicked
    /// column's values in them are all numbers — their sum and mean,
    /// NULLs left out. Nil with nothing selected.
    package var summary: String? {
        guard !rows.isEmpty else { return nil }
        var parts = ["\(rows.count) row\(rows.count == 1 ? "" : "s") selected"]
        if rows.count > 1, let column, let name = columns[safe: column] {
            let values = rows.compactMap { $0[safe: column] ?? nil }.map { $0.trimmingCharacters(in: .whitespaces) }
            let numbers = values.compactMap(Double.init)
            if !numbers.isEmpty, numbers.count == values.count {
                let sum = numbers.reduce(0, +)
                parts.append("\(name): Σ \(Self.number(sum)) · mean \(Self.number(sum / Double(numbers.count)))")
            }
        }
        return parts.joined(separator: " · ")
    }

    /// A number as the status bar says it: whole without a point, else
    /// four places at most; never the locale's separators.
    package static func number(_ value: Double) -> String {
        if value == value.rounded(), abs(value) < 1e15 { return String(Int64(value)) }
        var text = String(format: "%.4f", locale: Locale(identifier: "en_US_POSIX"), value)
        while text.hasSuffix("0") { text.removeLast() }
        if text.hasSuffix(".") { text.removeLast() }
        return text
    }
}

/// One value as the inspector shows it: a JSON object or array laid out,
/// keys sorted; anything else as it is.
package enum ValueInspector {
    package static func pretty(_ value: String) -> String {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let first = trimmed.first, first == "{" || first == "[", let data = trimmed.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: data),
            let laid = try? JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]),
            let text = String(data: laid, encoding: .utf8)
        else { return value }
        return text
    }

    /// Whether it is laid out as JSON.
    package static func isJSON(_ value: String) -> Bool { pretty(value) != value }
}
