import Foundation

/// A value in Obsidian Bases' language: what a property, a file field, a
/// literal or a function gives. Dates keep whether they carry a time;
/// durations keep months apart from seconds, as a calendar adds them;
/// links keep the file they resolve to, if any. Pure.
package indirect enum BaseValue: Equatable, Sendable {
    case null
    case bool(Bool)
    case number(Double)
    case string(String)
    case date(Date, time: Bool)
    case duration(months: Int, seconds: Double)
    case list([BaseValue])
    /// Keys in their order.
    case object([String], [String: BaseValue])
    /// `path`: the vault file it means, nil when none (a note not written yet).
    case link(path: String?, target: String, display: String?)
    /// A file of the vault, by its path from the root.
    case file(String)
    case regex(pattern: String, flags: String)

    package var isTruthy: Bool {
        switch self {
        case .null: false
        case .bool(let b): b
        case .number(let n): n != 0 && !n.isNaN
        case .string(let s): !s.isEmpty
        case .list(let l): !l.isEmpty
        case .object(let keys, _): !keys.isEmpty
        case .date, .duration, .link, .file, .regex: true
        }
    }

    package var isEmpty: Bool {
        switch self {
        case .null: true
        case .string(let s): s.isEmpty
        case .list(let l): l.isEmpty
        case .object(let keys, _): keys.isEmpty
        default: false
        }
    }

    package var typeName: String {
        switch self {
        case .null: "null"
        case .bool: "boolean"
        case .number: "number"
        case .string: "string"
        case .date: "date"
        case .duration: "duration"
        case .list: "list"
        case .object: "object"
        case .link: "link"
        case .file: "file"
        case .regex: "regexp"
        }
    }

    // MARK: Shown

    private static let dateOnly: DateFormatter = formatter("yyyy-MM-dd")
    private static let dateTime: DateFormatter = formatter("yyyy-MM-dd HH:mm")

    private static func formatter(_ format: String) -> DateFormatter {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = format
        formatter.isLenient = false
        return formatter
    }

    /// How a cell shows it.
    package var display: String {
        switch self {
        case .null: return ""
        case .bool(let b): return b ? "true" : "false"
        case .number(let n): return Self.number(n)
        case .string(let s): return s
        case .date(let date, let time): return (time ? Self.dateTime : Self.dateOnly).string(from: date)
        case .duration(let months, let seconds): return Self.duration(months: months, seconds: seconds)
        case .list(let items): return items.map(\.display).joined(separator: ", ")
        case .object(let keys, let values): return keys.map { "\($0): \(values[$0]?.display ?? "")" }.joined(separator: ", ")
        case .link(let path, let target, let display):
            if let display, !display.isEmpty { return display }
            if let path { return ((path as NSString).lastPathComponent as NSString).deletingPathExtension }
            return target
        case .file(let path): return (path as NSString).lastPathComponent
        case .regex(let pattern, let flags): return "/\(pattern)/\(flags)"
        }
    }

    package static func number(_ n: Double) -> String {
        if n.isNaN { return "NaN" }
        if n == n.rounded(), abs(n) < 1e15 { return String(Int(n)) }
        var text = String(format: "%.10g", n)
        if text.contains("e") { text = String(n) }
        return text
    }

    private static func duration(months: Int, seconds: Double) -> String {
        var parts: [String] = []
        if months != 0 { parts.append(months % 12 == 0 ? "\(months / 12)y" : "\(months)M") }
        var rest = seconds
        let sign = rest < 0 ? "-" : ""
        rest = abs(rest)
        for (unit, size) in [("d", 86_400.0), ("h", 3_600.0), ("m", 60.0)] where rest >= size {
            parts.append("\(sign)\(Int(rest / size))\(unit)")
            rest = rest.truncatingRemainder(dividingBy: size)
        }
        if rest > 0 || parts.isEmpty { parts.append("\(sign)\(number(rest))s") }
        return parts.joined(separator: " ")
    }

    // MARK: Read from text

    private static let dateFormats: [(String, Bool)] = [
        ("yyyy-MM-dd'T'HH:mm:ss.SSS", true), ("yyyy-MM-dd'T'HH:mm:ss", true), ("yyyy-MM-dd'T'HH:mm", true),
        ("yyyy-MM-dd HH:mm:ss", true), ("yyyy-MM-dd HH:mm", true), ("yyyy-MM-dd", false),
    ]
    private static let dateFormatters: [(DateFormatter, Bool)] = dateFormats.map { (formatter($0.0), $0.1) }

    /// `2025-01-02`, `2025-01-02T10:30`, `2025-01-02 10:30:00` — a property
    /// Obsidian types as a date or a date & time. Nil for anything else.
    package static func date(_ text: String) -> BaseValue? {
        let text = text.trimmingCharacters(in: .whitespaces)
        guard text.count >= 10, text.count <= 23, text.first?.isNumber == true else { return nil }
        let scalars = Array(text.utf8)
        guard scalars[4] == UInt8(ascii: "-"), scalars[7] == UInt8(ascii: "-") else { return nil }
        for (formatter, time) in dateFormatters {
            if let date = formatter.date(from: text) { return .date(date, time: time) }
        }
        return nil
    }

    /// `"1 day"`, `"2h"`, `"1M 4h"`: the units the docs list — y, M, w, d,
    /// h, m, s and their words. Nil when the text isn't one.
    package static func duration(_ text: String) -> BaseValue? {
        let units: [String: (months: Int, seconds: Double)] = [
            "y": (12, 0), "year": (12, 0), "years": (12, 0),
            "M": (1, 0), "month": (1, 0), "months": (1, 0),
            "w": (0, 604_800), "week": (0, 604_800), "weeks": (0, 604_800),
            "d": (0, 86_400), "day": (0, 86_400), "days": (0, 86_400),
            "h": (0, 3_600), "hour": (0, 3_600), "hours": (0, 3_600),
            "m": (0, 60), "minute": (0, 60), "minutes": (0, 60),
            "s": (0, 1), "second": (0, 1), "seconds": (0, 1),
        ]
        let chars = Array(text)
        var i = 0
        var months = 0
        var seconds = 0.0
        var any = false
        func skip() { while i < chars.count, chars[i].isWhitespace || chars[i] == "," { i += 1 } }
        skip()
        while i < chars.count {
            var sign = 1.0
            if chars[i] == "-" || chars[i] == "+" {
                sign = chars[i] == "-" ? -1 : 1
                i += 1
            }
            var digits = ""
            while i < chars.count, chars[i].isNumber || chars[i] == "." {
                digits.append(chars[i])
                i += 1
            }
            // Bounded: a thousand millennia is past any note's date, and Int() would trap.
            guard let amount = Double(digits), amount <= 1_000_000 else { return nil }
            while i < chars.count, chars[i] == " " { i += 1 }
            var unit = ""
            while i < chars.count, chars[i].isLetter {
                unit.append(chars[i])
                i += 1
            }
            // "M" is months, "m" minutes; the words in any case.
            guard let size = units[unit] ?? (unit.count > 1 ? units[unit.lowercased()] : nil) else { return nil }
            if size.months != 0 {
                guard amount == amount.rounded() else { return nil }
                months += Int(sign * amount) * size.months
            }
            seconds += sign * amount * size.seconds
            any = true
            skip()
        }
        return any ? .duration(months: months, seconds: seconds) : nil
    }
}
