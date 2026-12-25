import AppKit

/// How a log line looks: its time dim, its level in its colour, a JSON
/// line's fields after its message. Pure but for the colours.
@MainActor
package enum LogStyle {
    package static let font = NSFont.monospacedSystemFont(ofSize: 11.5, weight: .regular)

    package static func color(_ level: LogLine.Level?) -> NSColor? {
        switch level {
        case .fatal, .error: TabStatusStyle.failedNS
        case .warning: TabStatusStyle.waitingNS
        case .debug, .trace: nil
        default: nil
        }
    }

    /// A source's colour in merged logs (a service's): the same one each
    /// time, told apart from its neighbours.
    package static func sourceColor(_ source: String) -> NSColor {
        let palette: [NSColor] = [.systemTeal, .systemPurple, .systemOrange, .systemPink, .systemIndigo, .systemGreen, .systemYellow, .systemBlue]
        let sum = source.unicodeScalars.reduce(0) { ($0 &* 31 &+ Int($1.value)) & 0x7fff_ffff }
        return palette[sum % palette.count]
    }

    /// `2026-10-27T10:00:00.123456789Z` → `10:00:00.123`, local time.
    package static func time(_ stamp: String) -> String {
        guard let split = split(stamp) else { return slowTime(stamp) }
        if let minutes, minutes.key == split.minute, minutes.zone == TimeZone.current.identifier { return minutes.shown + split.rest }
        // The minute read once as the others are; its seconds are the
        // stamp's own (no zone now is off by less than a minute).
        let whole = slowTime(split.minute.prefix + ":00" + split.minute.zone)
        guard whole.hasSuffix(":00.000") else { return slowTime(stamp) }
        let shown = String(whole.dropLast(7))
        minutes = (split.minute, TimeZone.current.identifier, shown)
        return shown + split.rest
    }

    /// The last minute shown: a log's lines come thousands to one.
    private static var minutes: (key: Minute, zone: String, shown: String)?

    private struct Minute: Equatable {
        var prefix: String
        var zone: String
    }

    /// `2026-10-27T10:00:07.12Z`: its minute and zone, and `:07.120`. Nil
    /// for any other shape. A date formatter made for each line took most
    /// of the time a log's drawing did.
    private static func split(_ stamp: String) -> (minute: Minute, rest: String)? {
        let bytes = Array(stamp.utf8)
        func digits(_ range: Range<Int>) -> Bool { bytes[range].allSatisfy { (48...57).contains($0) } }
        guard bytes.count >= 20, digits(0..<4), bytes[4] == 0x2D, digits(5..<7), bytes[7] == 0x2D, digits(8..<10), bytes[10] == 0x54, digits(11..<13),
            bytes[13] == 0x3A, digits(14..<16), bytes[16] == 0x3A, digits(17..<19)
        else { return nil }
        var end = 19
        var fraction: [UInt8] = []
        if bytes[19] == 0x2E {
            end = 20
            while end < bytes.count, (48...57).contains(bytes[end]) {
                if fraction.count < 3 { fraction.append(bytes[end]) }
                end += 1
            }
            guard end > 20 else { return nil }
        }
        while fraction.count < 3 { fraction.append(48) }
        guard end < bytes.count else { return nil }
        let zone = String(decoding: bytes[end...], as: UTF8.self)
        return (Minute(prefix: String(decoding: bytes[..<16], as: UTF8.self), zone: zone), String(decoding: bytes[16..<19] + [0x2E] + fraction, as: UTF8.self))
    }

    private static func slowTime(_ stamp: String) -> String {
        let trimmed = stamp.replacingOccurrences(of: #"(\.\d{3})\d+"#, with: "$1", options: .regularExpression)
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        guard let date = formatter.date(from: trimmed) ?? ISO8601DateFormatter().date(from: stamp) else { return stamp }
        return timeFormatter.string(from: date)
    }

    private static let timeFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm:ss.SSS"
        return formatter
    }()

    /// A search's match, marked rather than picked out.
    package static let highlight = NSColor.systemYellow.withAlphaComponent(0.38)

    /// The most of a line drawn: one of a megabyte takes the text's layout
    /// seconds. Save As and the filter have all of it.
    package static let drawnLimit = 10_000

    package static func cut(_ text: String) -> String {
        let length = text.utf16.count
        guard length > drawnLimit else { return text }
        let kept = text.prefix(drawnLimit)
        return length - kept.utf16.count > 0 ? kept + "… (\(length - kept.utf16.count) more characters)" : text
    }

    package static func line(_ line: LogLine, text: NSColor, dim: NSColor, timestamps: Bool, highlight: NSRegularExpression? = nil) -> NSAttributedString {
        let out = NSMutableAttributedString()
        func add(_ string: String, _ color: NSColor) {
            out.append(NSAttributedString(string: string, attributes: [.font: font, .foregroundColor: color]))
        }
        if timestamps, let stamp = line.timestamp { add(time(stamp) + "  ", dim) }
        if let source = line.source { add(source + " | ", sourceColor(source)) }
        let levelColor = color(line.level)
        let body = line.stream == .stderr && levelColor == nil ? text.withAlphaComponent(0.85) : text
        add(cut(line.message), levelColor ?? (line.level == .debug || line.level == .trace ? dim : body))
        if !line.fields.isEmpty { add("  " + cut(line.fields.map { "\($0.0)=\($0.1)" }.joined(separator: " ")), dim) }
        if let highlight {
            for match in highlight.matches(in: out.string, range: NSRange(location: 0, length: out.length)) where match.range.length > 0 {
                out.addAttribute(.backgroundColor, value: Self.highlight, range: match.range)
            }
        }
        return out
    }
}
