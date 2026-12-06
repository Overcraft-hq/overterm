import Foundation

/// One event of a `text/event-stream` response (API-G11): its `event:`
/// name, its `data:` lines joined by newlines, its `id:`, and when it came,
/// in milliseconds after the request left.
package struct APIStreamEvent: Equatable, Sendable, Identifiable {
    /// Its place in the stream, from 0.
    package var id: Int
    package var name: String?
    package var data: String
    package var eventID: String?
    package var at: Double

    package init(id: Int, name: String? = nil, data: String, eventID: String? = nil, at: Double) {
        self.id = id
        self.name = name
        self.data = data
        self.eventID = eventID
        self.at = at
    }
}

/// Reads an event stream line by line, as the HTML standard's parser does:
/// `field: value` (one space after the colon taken off), `:` a comment,
/// a `data` field per line joined by newlines, an empty line ending the
/// event — one with no data is no event. Pure.
package struct APIEventParser: Sendable {
    private var name: String?
    private var data: [String] = []
    private var eventID: String?
    private var count = 0

    package init() {}

    /// Takes one line (its newline, and a carriage return before it, off);
    /// the event it ends, if it ends one.
    package mutating func feed(_ line: String, at time: Double) -> APIStreamEvent? {
        if line.isEmpty { return dispatch(at: time) }
        if line.hasPrefix(":") { return nil }
        let field: Substring
        var value: Substring
        if let colon = line.firstIndex(of: ":") {
            field = line[..<colon]
            value = line[line.index(after: colon)...]
            if value.hasPrefix(" ") { value = value.dropFirst() }
        } else {
            field = Substring(line)
            value = ""
        }
        switch field {
        case "event": name = String(value)
        case "data": data.append(String(value))
        case "id": eventID = String(value)
        default: break
        }
        return nil
    }

    /// What is left when the stream ends without its last empty line.
    package mutating func finish(at time: Double) -> APIStreamEvent? { dispatch(at: time) }

    private mutating func dispatch(at time: Double) -> APIStreamEvent? {
        defer {
            name = nil
            data = []
        }
        guard !data.isEmpty else { return nil }
        let event = APIStreamEvent(id: count, name: name.flatMap { $0.isEmpty ? nil : $0 }, data: data.joined(separator: "\n"), eventID: eventID, at: time)
        count += 1
        return event
    }

    /// Every event of a whole body, each timed 0 — a body read back, not
    /// one that came as a stream.
    package static func events(in text: String) -> [APIStreamEvent] {
        var parser = APIEventParser()
        var events: [APIStreamEvent] = []
        for line in lines(of: text) {
            if let event = parser.feed(line, at: 0) { events.append(event) }
        }
        if let event = parser.finish(at: 0) { events.append(event) }
        return events
    }

    /// A body's lines as the standard ends them: CRLF, LF or CR. Read by
    /// scalar — Swift's `Character` holds "\r\n" as one, which a split on
    /// "\n" never meets.
    static func lines(of text: String) -> [String] {
        var lines: [String] = []
        var line = String.UnicodeScalarView()
        var afterCR = false
        for scalar in text.unicodeScalars {
            if afterCR {
                afterCR = false
                if scalar == "\n" { continue }
            }
            switch scalar {
            case "\r":
                lines.append(String(line))
                line = String.UnicodeScalarView()
                afterCR = true
            case "\n":
                lines.append(String(line))
                line = String.UnicodeScalarView()
            default:
                line.append(scalar)
            }
        }
        lines.append(String(line))
        return lines
    }

    /// Whether a response's type is an event stream.
    package static func isEventStream(_ contentType: String) -> Bool {
        contentType.lowercased().contains("text/event-stream")
    }
}
