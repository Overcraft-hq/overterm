import Foundation

/// The trace or request id a response carries (API-N7): W3C's
/// `traceparent`, AWS X-Ray's `X-Amzn-Trace-Id`, Zipkin's B3, Jaeger's
/// `uber-trace-id`, or a plain `X-Request-Id` — for a chip that opens the
/// trace in Tempo or searches the logs for it. Pure.
package enum APITraceIDs {
    package struct Found: Equatable, Sendable, Identifiable {
        /// The header it came in, as the server spelled it.
        package let header: String
        /// What to search logs for: the header's id as written — each once,
        /// so it is the chip's identity too.
        package let id: String
        /// The trace's id as Tempo reads it — 16 or 32 hex digits —; nil for
        /// an id that is no trace's (a request id).
        package let traceID: String?

        package init(header: String, id: String, traceID: String?) {
            self.header = header
            self.id = id
            self.traceID = traceID
        }
    }

    /// The ids in `headers`, traces first, each once.
    package static func find(_ headers: [APIResponse.Header]) -> [Found] {
        var found: [Found] = []
        for header in headers {
            let value = header.value.trimmingCharacters(in: .whitespaces)
            guard !value.isEmpty, let made = read(header.name.lowercased(), value, spelled: header.name) else { continue }
            if !found.contains(where: { $0.id == made.id }) { found.append(made) }
        }
        return found.filter { $0.traceID != nil } + found.filter { $0.traceID == nil }
    }

    private static func read(_ name: String, _ value: String, spelled: String) -> Found? {
        switch name {
        case "traceparent":
            // version-traceid-parentid-flags
            let parts = value.split(separator: "-").map(String.init)
            guard parts.count >= 4, isHex(parts[1], count: 32), parts[1] != String(repeating: "0", count: 32) else { return nil }
            return Found(header: spelled, id: parts[1].lowercased(), traceID: parts[1].lowercased())
        case "x-amzn-trace-id":
            // Root=1-5759e988-bd862e3fe1be46a994272793;Parent=…;Sampled=1
            let fields = value.split(separator: ";").map { $0.trimmingCharacters(in: .whitespaces) }
            guard let root = fields.first(where: { $0.lowercased().hasPrefix("root=") })?.dropFirst(5) else { return nil }
            let parts = root.split(separator: "-").map(String.init)
            let hex = parts.count == 3 ? (parts[1] + parts[2]).lowercased() : ""
            return Found(header: spelled, id: String(root), traceID: isHex(hex, count: 32) ? hex : nil)
        case "x-b3-traceid":
            guard isHex(value, count: 16) || isHex(value, count: 32) else { return nil }
            return Found(header: spelled, id: value.lowercased(), traceID: value.lowercased())
        case "b3":
            // traceid-spanid[-sampled[-parent]]
            guard let first = value.split(separator: "-").first.map(String.init), isHex(first, count: 16) || isHex(first, count: 32) else { return nil }
            return Found(header: spelled, id: first.lowercased(), traceID: first.lowercased())
        case "uber-trace-id":
            // traceid:spanid:parentid:flags — the trace id may be shorter, zero-padded here.
            guard let first = value.split(separator: ":").first.map(String.init), (1...32).contains(first.count), first.allSatisfy(\.isHexDigit)
            else { return nil }
            let padded = String(repeating: "0", count: first.count <= 16 ? 16 - first.count : 32 - first.count) + first.lowercased()
            return Found(header: spelled, id: first.lowercased(), traceID: padded)
        case "x-request-id", "x-correlation-id", "request-id", "x-trace-id", "x-cloud-trace-context":
            let id = String(value.prefix { $0 != "/" && $0 != ";" && $0 != "," }).trimmingCharacters(in: .whitespaces)
            guard (4...128).contains(id.count), id.allSatisfy({ $0.isLetter || $0.isNumber || "-_.:".contains($0) }) else { return nil }
            let trace = isHex(id, count: 32) || isHex(id, count: 16) ? id.lowercased() : nil
            return Found(header: spelled, id: id, traceID: trace)
        default:
            return nil
        }
    }

    private static func isHex(_ text: String, count: Int) -> Bool { text.count == count && text.allSatisfy(\.isHexDigit) }

    /// A Loki query for the lines that name `id`: every stream that has a
    /// `job` — the label most scrapes set —, filtered by the id as text.
    package static func lokiQuery(_ id: String) -> String {
        let quoted = id.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "\"", with: "\\\"", options: .literal)
        return "{job=~\".+\"} |= \"\(quoted)\""
    }

    /// The chip's words: the id, cut to its first 8 characters.
    package static func short(_ id: String) -> String { id.count > 10 ? String(id.prefix(8)) + "…" : id }
}

/// What a response's trace chip asks the window (API-N7): Tempo's and
/// Loki's connections are the database client's. Nil without a window.
package struct APITraceActions {
    package var hasTempo: () -> Bool
    package var hasLoki: () -> Bool
    /// The trace in the first Tempo connection's console.
    package var openTrace: (String) -> Void
    /// The id searched for in the first Loki connection's console.
    package var searchLogs: (String) -> Void

    package init(
        hasTempo: @escaping () -> Bool, hasLoki: @escaping () -> Bool, openTrace: @escaping (String) -> Void, searchLogs: @escaping (String) -> Void
    ) {
        self.hasTempo = hasTempo
        self.hasLoki = hasLoki
        self.openTrace = openTrace
        self.searchLogs = searchLogs
    }
}
