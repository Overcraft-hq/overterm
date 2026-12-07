import Foundation

/// A response kept as a request's baseline (API-N1): what the endpoint
/// answered before a change, for the answers after it to be compared
/// with — the status, the content type and the headers asked for, and the
/// body, the fields named in `ignored` (ids, timestamps) left out of the
/// comparison. In memory, for the session, as the history it is taken
/// from (API-G3); nothing of it is written anywhere.
package struct APIBaseline: Equatable, Sendable {
    package var entry: APIHistoryEntry
    /// JSON fields left out of the comparison: `id` anywhere, `user.id` at
    /// the end of a path, `*` any one key — arrays' indices aren't part of
    /// a path (`items.id` is every item's id).
    package var ignored: [String]
    /// Headers compared besides Content-Type, by name.
    package var headers: [String]

    package init(_ entry: APIHistoryEntry, ignored: [String] = [], headers: [String] = []) {
        self.entry = entry
        self.ignored = ignored
        self.headers = headers
    }

    /// What a field list typed reads as: names split at commas, spaces
    /// and new lines, each once.
    package static func fields(_ text: String) -> [String] {
        var seen: Set<String> = []
        return text.split { $0 == "," || $0.isWhitespace }.map(String.init).filter { seen.insert($0).inserted }
    }

    /// `entry` as it is compared: the status (or the error), the content
    /// type and the headers asked for — credentials masked —, then the
    /// body; JSON with its keys sorted and every ignored field's value
    /// `‹ignored›`.
    package static func comparable(_ entry: APIHistoryEntry, ignored: [String], headers: [String]) -> String {
        var lines = [entry.status.map { "\($0) \(entry.statusText)" } ?? "Error: \(entry.error ?? "no response")"]
        let wanted = Set((["content-type"] + headers).map { $0.lowercased() })
        for header in entry.headers where wanted.contains(header.name.lowercased()) {
            lines.append("\(header.name.lowercased()): \(masked(header.name, header.value))")
        }
        lines.append("")
        lines.append(body(entry.body, ignored: ignored) + (entry.cut ? "\n… cut at \(APIHistory.bodyLimit) characters" : ""))
        return lines.joined(separator: "\n")
    }

    /// A body as compared: JSON normalized with the ignored fields blanked,
    /// anything else as it came.
    package static func body(_ text: String, ignored: [String]) -> String {
        guard let data = text.data(using: .utf8), let json = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) else {
            return text
        }
        let patterns = ignored.map { $0.split(separator: ".").map(String.init) }.filter { !$0.isEmpty }
        let blanked = blank(json, path: [], patterns: patterns)
        // What JSONSerialization read, it writes: never an object it would refuse.
        guard let out = try? JSONSerialization.data(withJSONObject: blanked, options: [.prettyPrinted, .sortedKeys, .fragmentsAllowed, .withoutEscapingSlashes])
        else { return text }
        return String(decoding: out, as: UTF8.self)
    }

    package static let ignoredMark = "‹ignored›"

    /// A header's value as compared: a credential's masked, as agents read
    /// it (`APIMCP.maskedHeader`'s rule).
    package static func masked(_ name: String, _ value: String) -> String {
        Secrets.isSecret(name) || ["cookie", "set-cookie", "proxy-authorization"].contains(name.lowercased()) ? Secrets.mask(value) : value
    }

    private static func blank(_ value: Any, path: [String], patterns: [[String]]) -> Any {
        if let object = value as? [String: Any] {
            var out: [String: Any] = [:]
            for (key, item) in object {
                let here = path + [key]
                out[key] = patterns.contains { matches($0, here) } ? ignoredMark : blank(item, path: here, patterns: patterns)
            }
            return out
        }
        if let array = value as? [Any] { return array.map { blank($0, path: path, patterns: patterns) } }
        return value
    }

    /// Whether `path` ends with `pattern`, `*` standing for any one key.
    package static func matches(_ pattern: [String], _ path: [String]) -> Bool {
        guard pattern.count <= path.count else { return false }
        return zip(pattern, path.suffix(pattern.count)).allSatisfy { $0 == "*" || $0 == $1 }
    }

    /// The difference from the baseline to `latest`, as the changes pane
    /// writes one; empty text when they are the same, ignored fields aside.
    package func difference(to latest: APIHistoryEntry) -> (text: String, added: Int, removed: Int) {
        LineDiff.unified(
            before: Self.comparable(entry, ignored: ignored, headers: headers), after: Self.comparable(latest, ignored: ignored, headers: headers),
            from: "baseline at " + APIHistory.time(entry.sent), to: "response at " + APIHistory.time(latest.sent))
    }

    /// Whether `latest` answers as the baseline did, ignored fields aside.
    package func matches(_ latest: APIHistoryEntry) -> Bool { difference(to: latest).text.isEmpty }

    /// What the comparison leaves out, said under it.
    package var note: String {
        var parts: [String] = []
        if !ignored.isEmpty { parts.append("Ignoring " + ignored.joined(separator: ", ")) }
        parts.append("headers compared: " + (["Content-Type"] + headers).joined(separator: ", "))
        return parts.joined(separator: " · ")
    }
}

/// A run compared with its requests' baselines (API-N1, the Runner's
/// Compare with Baselines). Pure.
package enum APIRunComparison {
    package struct Line: Equatable {
        package enum Verdict: Equatable { case same, differs(added: Int, removed: Int), noBaseline, notRun }
        package let name: String
        package let method: String
        package let verdict: Verdict
    }

    package static func compare(_ entries: [APIRunner.Entry], baselines: [URL: APIBaseline]) -> [Line] {
        entries.map { entry in
            let verdict: Line.Verdict
            if let result = entry.result {
                if let baseline = baselines[APIWorkspace.key(entry.url)] {
                    let difference = baseline.difference(to: APIHistoryEntry(result))
                    verdict = difference.text.isEmpty ? .same : .differs(added: difference.added, removed: difference.removed)
                } else {
                    verdict = .noBaseline
                }
            } else {
                verdict = .notRun
            }
            return Line(name: entry.name, method: entry.method, verdict: verdict)
        }
    }

    /// The lines as text: a count, then each request.
    package static func text(_ lines: [Line], title: String) -> String {
        let same = lines.filter { $0.verdict == .same }.count
        let differ = lines.filter { if case .differs = $0.verdict { true } else { false } }.count
        let none = lines.filter { $0.verdict == .noBaseline }.count
        var out = ["\(title) against its baselines: \(same) the same, \(differ) different, \(none) without a baseline."]
        for line in lines {
            let said: String =
                switch line.verdict {
                case .same: "= the same"
                case .differs(let added, let removed): "≠ +\(added) −\(removed) lines"
                case .noBaseline: "· no baseline"
                case .notRun: "· not run"
                }
            out.append("\(said) — \(line.method.uppercased()) \(line.name)")
        }
        return out.joined(separator: "\n")
    }
}
