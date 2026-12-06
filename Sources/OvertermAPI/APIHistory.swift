import Foundation

/// One response a request got, kept for the session (API-G3): what the
/// summary line says of it, its headers and its body as the pane showed
/// it, cut at `APIHistory.bodyLimit`. In memory only — nothing of it is
/// written anywhere, and it is gone when Overterm quits.
package struct APIHistoryEntry: Identifiable, Equatable, Sendable {
    package let id: UUID
    package let sent: Date
    package let environmentName: String?
    package let method: String?
    package let status: Int?
    package let statusText: String
    package let duration: Double?
    package let size: Int?
    package let error: String?
    package let passed: Int
    package let tests: Int
    package let headers: [APIResponse.Header]
    package let body: String
    /// The body was longer than `bodyLimit`.
    package let cut: Bool

    package init(_ result: APIExecution.Result, sent: Date = Date(), id: UUID = UUID()) {
        self.id = id
        self.sent = sent
        environmentName = result.environmentName
        method = result.plan?.method
        status = result.response?.status
        statusText = result.response?.statusText ?? ""
        duration = result.response?.duration
        size = result.response?.size
        error = result.error
        passed = result.passed
        tests = result.tests.count
        headers = result.response?.headers ?? []
        let shown = result.response?.display ?? ""
        cut = shown.count > APIHistory.bodyLimit
        body = cut ? String(shown.prefix(APIHistory.bodyLimit)) : shown
    }

    /// The menu's line: status (or the error), time taken, when.
    package var title: String {
        let time = APIHistory.time(sent)
        guard let status else { return "\(time) — \(error ?? "No response")" }
        let took = duration.map { " · " + APIResponse.formatDuration($0) } ?? ""
        let checks = tests > 0 ? " · \(passed)/\(tests) passed" : ""
        return "\(time) — \(status) \(statusText)\(took)\(checks)"
    }

    /// What two responses are compared by: the status, the headers, then
    /// the body.
    package var comparable: String {
        var lines = [status.map { "\($0) \(statusText)" } ?? "Error: \(error ?? "no response")"]
        lines += headers.map { "\($0.name): \($0.value)" }
        lines.append("")
        lines.append(body + (cut ? "\n… cut at \(APIHistory.bodyLimit) characters" : ""))
        return lines.joined(separator: "\n")
    }
}

/// A request's responses this session, newest first (API-G3). Pure.
package enum APIHistory {
    /// How many responses a request keeps.
    package static let perRequest = 20
    /// How much of a body each keeps, in characters.
    package static let bodyLimit = 200_000

    /// A response's time, as the menu and the diff's headers say it.
    package static func time(_ date: Date) -> String { date.formatted(date: .omitted, time: .standard) }

    /// `list` with `entry` in front, the oldest past `perRequest` dropped.
    package static func adding(_ entry: APIHistoryEntry, to list: [APIHistoryEntry]) -> [APIHistoryEntry] {
        Array(([entry] + list).prefix(perRequest))
    }

    /// The difference from `older` to `newer`, as the changes pane writes
    /// one; empty text when they are the same.
    package static func difference(from older: APIHistoryEntry, to newer: APIHistoryEntry) -> (text: String, added: Int, removed: Int) {
        LineDiff.unified(
            before: older.comparable, after: newer.comparable, from: "response at " + time(older.sent),
            to: "response at " + time(newer.sent))
    }
}
