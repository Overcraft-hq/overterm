import Foundation

/// Older in Loki (K8S-N7): a pod's or a workload's log from before what the
/// kubelet keeps, asked of the Loki connection a context names in Context
/// Settings (`kubernetes.contexts`' `loki`) — the LogQL shown before it is
/// run, the lines put in front of the Logs tab's, marked as Loki's. A trace
/// id in a line opens in the Tempo connection the context names
/// (`tempo`), as its waterfall. Pure.
package enum KubeLokiLogs {
    /// How far back from the oldest line shown one press reads.
    package static let window: TimeInterval = 6 * 3600
    /// The most lines one press puts in front.
    package static let limit = 500
    /// What a Loki line says it came from, in the feed's source.
    package static let sourceName = "loki"

    /// What one press runs: shown first, whole.
    package struct Plan: Equatable, Sendable {
        package var connection: String
        package var query: String
        package var start: Date
        package var end: Date
        package var limit: Int

        /// The sheet's words.
        package func said(now: Date = Date()) -> String {
            let hours = Int((end.timeIntervalSince(start) / 3600).rounded())
            let ending = abs(now.timeIntervalSince(end)) < 60 ? "now" : "the oldest line shown (\(KubeLokiLogs.stamp(end)))"
            return "Runs this LogQL on the Loki connection “\(connection)”, over the \(hours) hours before \(ending), \(limit) lines at most:\n\n\(query)"
        }
    }

    /// `{namespace="shop", pod="web-1", container="app"}`; several pods
    /// one regular expression, each name escaped (the labels promtail and
    /// Grafana's Kubernetes monitoring chart give a pod's stream).
    package static func selector(namespace: String, pods: [String], container: String?) -> String {
        var matchers = ["namespace=\(quoted(namespace))"]
        let names = Array(Set(pods)).sorted()
        if names.count == 1, let pod = names.first {
            matchers.append("pod=\(quoted(pod))")
        } else if !names.isEmpty {
            let alternatives = names.map { NSRegularExpression.escapedPattern(for: $0) }.joined(separator: "|")
            matchers.append("pod=~\(quoted("^(" + alternatives + ")$"))")
        }
        if let container, !container.isEmpty { matchers.append("container=\(quoted(container))") }
        return "{" + matchers.joined(separator: ", ") + "}"
    }

    /// A LogQL string literal: backslashes and quotes escaped.
    package static func quoted(_ value: String) -> String {
        "\"" + value.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "\"", with: "\\\"", options: .literal) + "\""
    }

    /// The plan for the lines before `oldest` (the first one shown; none:
    /// now). Nil without pods.
    package static func plan(connection: String, namespace: String, pods: [String], container: String?, oldest: Date?, now: Date = Date()) -> Plan? {
        guard !pods.isEmpty else { return nil }
        let end = min(oldest ?? now, now)
        return Plan(
            connection: connection, query: selector(namespace: namespace, pods: pods, container: container), start: end.addingTimeInterval(-window),
            end: end, limit: limit)
    }

    /// A feed line's time: its RFC 3339 timestamp.
    package static func time(of line: LogLine) -> Date? {
        guard let stamp = line.timestamp else { return nil }
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = formatter.date(from: stamp) { return date }
        formatter.formatOptions = [.withInternetDateTime]
        return formatter.date(from: stamp)
    }

    /// Loki's lines as the feed's, oldest first, only those before `end`
    /// (what the tab already has is never put in twice), each marked as
    /// Loki's — with its pod where several are merged.
    package static func lines(_ loki: [LokiLine], before end: Date, merged: Bool) -> [LogLine] {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return loki.filter { $0.time < end }.sorted { ($0.nanos, $0.index) < ($1.nanos, $1.index) }.map { line in
            var parsed = LogLine.parse(
                line.line, stream: .stdout, timestamps: false, source: merged ? "\(sourceName) · \(line.labels["pod"] ?? "?")" : sourceName)
            parsed.timestamp = formatter.string(from: line.time)
            return parsed
        }
    }

    /// The trace ids lines carry (`traceID=…`, `"trace_id":"…"`), first seen first.
    package static func traceIDs(in text: String) -> [String] {
        var seen: [String] = []
        for line in text.split(whereSeparator: \.isNewline) {
            if let id = LokiLine.traceID(inLine: String(line)), !seen.contains(id) { seen.append(id) }
        }
        return seen
    }

    /// The connection a setting names, of the kind wanted; nil, unset or
    /// not among the saved ones.
    package static func connection(named name: String?, kind: DatabaseKind, in connections: [DatabaseConnection]) -> DatabaseConnection? {
        guard let name = name?.trimmingCharacters(in: .whitespaces), !name.isEmpty else { return nil }
        return connections.first { $0.kind == kind && $0.name == name }
    }

    static func stamp(_ date: Date) -> String {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime]
        return formatter.string(from: date)
    }
}
