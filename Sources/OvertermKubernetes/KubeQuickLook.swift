import Foundation

/// Space on a list's row (K8S-N10; docs/design/kubernetes/analysis.md,
/// Section 7): a card over the list with what the row is in a glance — its
/// cells, why it fails as its object says it, a pod's last log lines and
/// the newest events — without opening the detail. Its words, from what
/// the reads answered. Pure.
///
/// What it reads is what the detail reads, and no more: a pod's or a
/// Deployment's object (one GET — never a Secret's, rule 9), its events
/// (the detail's request), a pod's log once, bounded in lines and bytes.
/// Nothing is followed, nothing is kept once the card closes.
package enum KubeQuickLook {
    /// A pod's last lines, asked of the API (`tailLines`).
    package static let logLines = 15
    /// What the log's read may bring at most (`limitBytes`), and how much of its end is taken apart.
    package static let logReadBytes = 64 << 10
    package static let logKeepBytes = 16 << 10
    /// A shown line, at most (characters): the card is a glance.
    package static let maxLine = 400
    /// The newest events shown.
    package static let maxEvents = 5
    /// Why it fails, at most this many lines.
    package static let maxReasons = 6
    /// Arrows held: the card follows the selection after this pause, not at every row passed.
    package static let followDelay: Duration = .milliseconds(150)

    /// One of the row's cells: `Status CrashLoopBackOff`.
    package struct Fact: Equatable, Sendable, Identifiable {
        package var name: String
        package var value: String
        package var id: String { name }
    }

    /// A line of the card: a reason, a log line, an event.
    package struct Line: Equatable, Sendable, Identifiable {
        package var text: String
        /// Said in the failure's colour: a warning event, an error line, a failing container.
        package var bad = false
        package var id: Int
    }

    /// Which container's log, and whether its last terminated instance's.
    package struct LogTarget: Equatable, Sendable {
        package var container: String
        package var previous: Bool
    }

    /// A part of the card as its read stands.
    package enum Part<Value: Equatable & Sendable>: Equatable, Sendable {
        /// Not read for this kind (a ConfigMap has no log).
        case none
        case loading
        case loaded(Value)
        /// Why there is nothing: the read failed, or there is nothing to read.
        case said(String)

        package var value: Value? {
            if case .loaded(let value) = self { return value }
            return nil
        }
    }

    // MARK: The row

    /// The row's cells as the list shows them (`kubectl get`'s, not
    /// `-o wide`'s), the name left out: it is the card's title.
    package static func facts(_ row: KubeRow, columns: [KubeColumn]) -> [Fact] {
        let name = KubeColumn.nameIndex(in: columns)
        return columns.enumerated().compactMap { index, column in
            guard index != name, column.priority == 0, index < row.cells.count else { return nil }
            let text = row.cells[index].text.trimmingCharacters(in: .whitespaces)
            return text.isEmpty ? nil : Fact(name: column.name, value: short(text, 80))
        }
    }

    /// Whether the card reads the object: a pod's or a Deployment's, whose
    /// trouble `KubeTrouble` knows. Never a Secret's (rule 9).
    package static func readsObject(_ ref: KubeObjectRef) -> Bool {
        guard !ref.isSecret else { return false }
        return ref.isPod || (ref.kind.group == "apps" && ref.kind.resource == "deployments")
    }

    // MARK: Why

    /// Why it fails, from its object: the trouble first, then each
    /// container that isn't running ready — waiting and why, how it last
    /// ended and what the exit code means — then a condition that holds it
    /// (not scheduled, a stuck rollout). Empty for one that runs.
    package static func reasons(_ object: [String: Any]) -> [Line] {
        var lines: [(String, Bool)] = []
        let trouble = KubeTrouble.of(object: object)
        if let trouble {
            lines.append((trouble.reason + (trouble.container.map { " — container \($0)" } ?? ""), true))
        }
        let status = KubeAgentText.map(object["status"])
        for (item, role) in KubeAgentText.list(status["initContainerStatuses"]).map({ ($0, "init ") })
            + KubeAgentText.list(status["containerStatuses"]).map({ ($0, "") })
        {
            let name = role + (KubeAgentText.string(item["name"]) ?? "?")
            let state = KubeAgentText.map(item["state"])
            let restarts = KubeRollout.int(item["restartCount"]) ?? 0
            if let waiting = state["waiting"] as? [String: Any] {
                let reason = KubeAgentText.string(waiting["reason"]) ?? "waiting"
                lines.append(("\(name): waiting — \(reason)" + (KubeAgentText.string(waiting["message"]).map { ": \($0)" } ?? ""), true))
            } else if let terminated = state["terminated"] as? [String: Any] {
                let code = KubeRollout.int(terminated["exitCode"]) ?? 0
                guard code != 0 || KubeAgentText.string(terminated["reason"]) == "OOMKilled" else { continue }
                lines.append(("\(name): " + ended(terminated), true))
            } else if state["running"] != nil, (item["ready"] as? Bool) == false, role.isEmpty {
                lines.append(("\(name): running, not ready", false))
            }
            if restarts > 0, let last = KubeAgentText.map(item["lastState"])["terminated"] as? [String: Any] {
                lines.append(("\(name): restarted \(restarts)×, last " + ended(last), true))
            }
        }
        for condition in KubeAgentText.list(status["conditions"]) where KubeAgentText.string(condition["status"]) == "False" {
            let type = KubeAgentText.string(condition["type"]) ?? "?"
            // A pod's Ready and ContainersReady are its containers', said above.
            guard ["PodScheduled", "Progressing", "Available"].contains(type) else { continue }
            let reason = KubeAgentText.string(condition["reason"]).map { " (\($0))" } ?? ""
            let message = KubeAgentText.string(condition["message"]).map { ": \($0)" } ?? ""
            lines.append(("\(type) false\(reason)\(message)", true))
        }
        if let failure = KubeAgentText.list(status["conditions"]).first(where: {
            KubeAgentText.string($0["type"]) == "ReplicaFailure" && KubeAgentText.string($0["status"]) == "True"
        }) {
            lines.append(("ReplicaFailure: " + (KubeAgentText.string(failure["message"]) ?? KubeAgentText.string(failure["reason"]) ?? "?"), true))
        }
        if trouble == nil, lines.isEmpty, let reason = KubeAgentText.string(status["reason"]) {
            lines.append((reason + (KubeAgentText.string(status["message"]).map { ": \($0)" } ?? ""), true))
        }
        var seen = Set<String>()
        let unique = lines.filter { seen.insert($0.0).inserted }
        return unique.prefix(maxReasons).enumerated().map { Line(text: short($1.0, maxLine), bad: $1.1, id: $0) }
    }

    /// `Error, exit 1 (a general error: …)`, as the card says how a container ended.
    package static func ended(_ terminated: [String: Any]) -> String {
        let reason = KubeAgentText.string(terminated["reason"]) ?? "terminated"
        var said = reason
        if let code = KubeRollout.int(terminated["exitCode"]) {
            said += ", exit \(code)"
            if let meaning = KubeAgentText.exitMeaning(code, reason: reason) { said += " (\(meaning))" }
        }
        if let message = KubeAgentText.string(terminated["message"]) { said += ": \(message)" }
        return said
    }

    // MARK: The log

    /// Whose log the card shows: the troubled container's, its last
    /// terminated instance's when it restarted (`KubeAgentText.logTargets`,
    /// Ask Why's choice); else the first container's own. Nil, with why,
    /// when none has a log yet — every container waiting to be made.
    package static func logTarget(_ pod: [String: Any]) -> (target: LogTarget?, why: String?) {
        if let first = KubeAgentText.logTargets(pod, trouble: KubeTrouble.of(pod: pod)).first {
            return (LogTarget(container: first.container, previous: first.previous), nil)
        }
        let status = KubeAgentText.map(pod["status"])
        let statuses = KubeAgentText.list(status["containerStatuses"])
        if let started = statuses.first(where: {
            let state = KubeAgentText.map($0["state"])
            return state["running"] != nil || state["terminated"] != nil
        }), let name = KubeAgentText.string(started["name"]) {
            return (LogTarget(container: name, previous: false), nil)
        }
        if let waiting = statuses.first, let name = KubeAgentText.string(waiting["name"]) {
            let reason = KubeAgentText.string(KubeAgentText.map(KubeAgentText.map(waiting["state"])["waiting"])["reason"])
            return (nil, "No log yet: \(name) is waiting" + (reason.map { " (\($0))" } ?? "") + ".")
        }
        // Not scheduled, or its statuses not reported yet.
        return (nil, "No log yet: no container has started.")
    }

    /// The request: its last lines, bounded in bytes, read once.
    package static func logQuery(_ target: LogTarget) -> KubeLogQuery {
        KubeLogQuery(container: target.container, previous: target.previous, tailLines: logLines, limitBytes: logReadBytes)
    }

    /// The log's lines as the card shows them, newest last: an error's (by
    /// its level, or stderr unlevelled) marked.
    package static func logLines(_ lines: [LogLine]) -> [Line] {
        lines.suffix(logLines).enumerated().map { index, line in
            let bad = line.level.map { $0 >= .error } ?? false
            return Line(text: short(line.message, maxLine), bad: bad, id: index)
        }
    }

    /// The log's heading: `web's last lines` or `web's previous instance`.
    package static func logTitle(_ target: LogTarget) -> String {
        target.previous ? "\(target.container), before its last restart" : "\(target.container), last lines"
    }

    // MARK: Events

    /// The newest events, a warning marked: `Warning BackOff ×12, 2m ago: …`.
    package static func events(_ events: [KubeEvent], now: Date) -> [Line] {
        events.prefix(maxEvents).enumerated().map { index, event in
            var text = "\(event.reason)"
            if event.count > 1 { text += " ×\(event.count)" }
            if let last = event.last { text += ", \(KubeAge.format(max(0, now.timeIntervalSince(last)))) ago" }
            return Line(text: short(text + ": " + event.message, maxLine), bad: event.isWarning, id: index)
        }
    }

    /// On one line, bounded.
    package static func short(_ text: String, _ limit: Int) -> String {
        let flat = text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: " ")
        return flat.count > limit ? String(flat.prefix(limit)) + " …" : flat
    }
}
