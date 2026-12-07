import Foundation

/// A result as a chart (DB-N7): a time, number or category column along
/// the bottom, numeric columns as series — or one numeric column split
/// into series by a text column's values. Only the rows fetched are
/// drawn; nothing is asked of the database. Pure.
package struct ResultChart: Equatable, Sendable {
    package enum Axis: Equatable, Sendable { case time, number, category }
    package enum Mark: String, CaseIterable, Identifiable, Sendable {
        case line, bar
        package var id: String { rawValue }
        package var title: String { self == .line ? "Line" : "Bar" }
    }

    /// A column's place along the bottom.
    package enum XValue: Equatable, Hashable, Sendable {
        case time(Date)
        case number(Double)
        case category(String)
    }

    package struct Point: Equatable, Sendable {
        package var x: XValue
        package var value: Double
        package var series: String
    }

    /// The columns read: which can be the bottom, which are values, which split.
    package struct Columns: Equatable, Sendable {
        package var time: [Int] = []
        package var numeric: [Int] = []
        package var text: [Int] = []
    }

    package var x: Int
    package var axis: Axis
    package var values: [Int]
    package var split: Int?
    package var mark: Mark
    package var points: [Point]
    /// The series' names, in the order they first come.
    package var series: [String]
    /// Rows left out: no x, or no number where one was wanted.
    package var skipped = 0
    /// Points past `pointCap` not drawn.
    package var cut = 0

    /// The most series drawn, and points.
    package static let seriesCap = 12
    package static let pointCap = 5_000

    // MARK: Reading the columns

    /// Dates as databases write them: ISO 8601 with or without a zone and
    /// fractions, `2024-01-02 03:04:05[.123][+00]`, a day alone.
    package struct DateReader {
        private let iso = ISO8601DateFormatter()
        private let isoFraction: ISO8601DateFormatter = {
            let formatter = ISO8601DateFormatter()
            formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            return formatter
        }()
        private let formatters: [DateFormatter] = [
            "yyyy-MM-dd HH:mm:ss.SSSSSSXXXXX", "yyyy-MM-dd HH:mm:ss.SSSXXXXX", "yyyy-MM-dd HH:mm:ssXXXXX", "yyyy-MM-dd HH:mm:ss.SSSSSSX", "yyyy-MM-dd HH:mm:ssX",
            "yyyy-MM-dd HH:mm:ss.SSSSSS", "yyyy-MM-dd HH:mm:ss.SSS", "yyyy-MM-dd HH:mm:ss", "yyyy-MM-dd'T'HH:mm:ss.SSS", "yyyy-MM-dd'T'HH:mm:ss",
            "yyyy-MM-dd HH:mm", "yyyy-MM-dd", "yyyy-MM",
        ].map { format in
            let formatter = DateFormatter()
            formatter.locale = Locale(identifier: "en_US_POSIX")
            formatter.timeZone = TimeZone(identifier: "UTC")
            formatter.dateFormat = format
            return formatter
        }

        package init() {}

        package func date(_ text: String) -> Date? {
            let text = text.trimmingCharacters(in: .whitespaces)
            // A date starts with a year and a dash: a plain number never reads as one.
            guard text.count >= 7, text.prefix(4).allSatisfy(\.isNumber), text.dropFirst(4).first == "-" else { return nil }
            if let date = iso.date(from: text) ?? isoFraction.date(from: text) { return date }
            for formatter in formatters {
                if let date = formatter.date(from: text) { return date }
            }
            return nil
        }
    }

    package static func number(_ text: String) -> Double? {
        let text = text.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty, text.range(of: #"^[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?$"#, options: .regularExpression) != nil else { return nil }
        return Double(text)
    }

    /// Each column's kind, from its values (and its type where the database said one).
    package static func columns(of result: QueryResult) -> Columns {
        let reader = DateReader()
        var columns = Columns()
        let sample = result.rows.prefix(200)
        for index in result.columns.indices {
            let values = sample.compactMap { $0[safe: index] ?? nil }.filter { !$0.isEmpty }
            guard !values.isEmpty else { continue }
            if values.allSatisfy({ number($0) != nil }) {
                columns.numeric.append(index)
            } else if values.allSatisfy({ reader.date($0) != nil }) {
                columns.time.append(index)
            } else {
                columns.text.append(index)
            }
        }
        return columns
    }

    /// Whether a result can be drawn: something along the bottom and a number to draw.
    package static func chartable(_ result: QueryResult) -> Bool {
        guard result.hasRows, result.rows.count >= 1, result.payload == nil else { return false }
        return defaultChart(result) != nil
    }

    /// The chart a result starts as: its first time column (else its first
    /// text one, else its first number) along the bottom, the other numbers as series.
    package static func defaultChart(_ result: QueryResult) -> ResultChart? {
        let columns = columns(of: result)
        let x = columns.time.first ?? columns.text.first ?? (columns.numeric.count >= 2 ? columns.numeric.first : nil)
        guard let x else { return nil }
        let values = columns.numeric.filter { $0 != x }
        guard !values.isEmpty else { return nil }
        return make(result, x: x, values: Array(values.prefix(seriesCap)), split: nil, mark: nil, columns: columns)
    }

    /// The chart for the columns picked. `mark` nil: lines over time or numbers, bars over categories.
    package static func make(_ result: QueryResult, x: Int, values: [Int], split: Int?, mark: Mark?, columns known: Columns? = nil) -> ResultChart? {
        let columns = known ?? self.columns(of: result)
        let values = values.filter { $0 != x && $0 != split && columns.numeric.contains($0) }
        guard result.columns.indices.contains(x), !values.isEmpty else { return nil }
        let axis: Axis = columns.time.contains(x) ? .time : columns.numeric.contains(x) ? .number : .category
        let reader = DateReader()
        var points: [Point] = []
        var series: [String] = []
        var skipped = 0
        var cut = 0
        // A split draws one value column, a series a value of the split column.
        let drawn = split == nil ? values : [values[0]]
        for row in result.rows {
            guard let raw = row[safe: x] ?? nil else {
                skipped += 1
                continue
            }
            let place: XValue
            switch axis {
            case .time:
                guard let date = reader.date(raw) else {
                    skipped += 1
                    continue
                }
                place = .time(date)
            case .number:
                guard let value = number(raw) else {
                    skipped += 1
                    continue
                }
                place = .number(value)
            case .category: place = .category(raw)
            }
            for column in drawn {
                guard let text = row[safe: column] ?? nil, let value = number(text) else { continue }
                let name = split.map { (row[safe: $0] ?? nil) ?? "NULL" } ?? result.columns[column]
                if !series.contains(name) {
                    guard series.count < seriesCap else { continue }
                    series.append(name)
                }
                guard points.count < pointCap else {
                    cut += 1
                    continue
                }
                points.append(Point(x: place, value: value, series: name))
            }
        }
        // Lines read left to right: their points in order along the bottom.
        if axis != .category {
            points.sort { a, b in
                switch (a.x, b.x) {
                case (.time(let l), .time(let r)): l < r
                case (.number(let l), .number(let r)): l < r
                default: false
                }
            }
        }
        return ResultChart(
            x: x, axis: axis, values: values, split: split, mark: mark ?? (axis == .category ? .bar : .line), points: points, series: series, skipped: skipped,
            cut: cut)
    }

    /// What the chart's caption says beside the picks.
    package var note: String? {
        var parts: [String] = []
        if skipped > 0 { parts.append("\(skipped) row\(skipped == 1 ? "" : "s") with nothing to place left out") }
        if cut > 0 { parts.append("the first \(Self.pointCap) points drawn") }
        if series.count >= Self.seriesCap { parts.append("the first \(Self.seriesCap) series") }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}
