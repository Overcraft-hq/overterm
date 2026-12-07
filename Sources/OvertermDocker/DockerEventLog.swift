import Foundation

/// What the engine said happened to its containers, kept as it came
/// (DOCK-G10): the events the model already listens to — started,
/// stopped, died, killed, health changed, out of memory, renamed — for a
/// container's and a project's Events tab, newest first. Memory only,
/// the last `capacity`; forgotten when the engine changes. An event's
/// attributes are its labels and more: only its name, compose project
/// and service, exit code, signal and health are kept, never the rest.
@MainActor
package final class DockerEventLog: ObservableObject {
    package struct Entry: Identifiable, Equatable, Sendable {
        package let id: Int
        package let time: Date
        /// The container's ID.
        package let container: String
        package let name: String?
        package let project: String?
        package let service: String?
        /// `start`, `die`, `health_status`…
        package let verb: String
        /// What it says in words: "Died — exit 137".
        package let summary: String
    }

    package static let capacity = 1000

    /// Oldest first.
    @Published package private(set) var entries: [Entry] = []
    private var next = 0

    package init() {}

    package func add(_ event: DockerEvent, at now: Date = Date()) {
        guard let entry = Self.entry(event, id: next, now: now) else { return }
        next += 1
        entries.append(entry)
        if entries.count > Self.capacity { entries.removeFirst(entries.count - Self.capacity) }
    }

    package func clear() {
        if !entries.isEmpty { entries = [] }
    }

    /// A container's, newest first.
    package func of(container id: String) -> [Entry] { entries.filter { $0.container == id }.reversed() }

    /// A compose project's containers', newest first.
    package func of(project name: String) -> [Entry] { entries.filter { $0.project == name }.reversed() }

    // MARK: Pure

    /// A container's event as an entry; nil for anything else.
    package nonisolated static func entry(_ event: DockerEvent, id: Int, now: Date) -> Entry? {
        guard event.Type == "container" else { return nil }
        let attributes = event.Actor.Attributes ?? [:]
        var time = now
        if let nano = event.timeNano {
            time = Date(timeIntervalSince1970: Double(nano) / 1_000_000_000)
        } else if let seconds = event.time {
            time = Date(timeIntervalSince1970: Double(seconds))
        }
        return Entry(
            id: id, time: time, container: event.Actor.ID, name: attributes["name"], project: attributes["com.docker.compose.project"],
            service: attributes["com.docker.compose.service"], verb: event.verb, summary: summary(event))
    }

    /// The event in words, from the allow-listed attributes alone.
    package nonisolated static func summary(_ event: DockerEvent) -> String {
        let attributes = event.Actor.Attributes ?? [:]
        switch event.verb {
        case "create": return "Created"
        case "start": return "Started"
        case "restart": return "Restarted"
        case "stop": return "Stopped"
        case "pause": return "Paused"
        case "unpause": return "Unpaused"
        case "destroy": return "Removed"
        case "update": return "Settings changed"
        case "oom": return "Ran out of memory"
        case "die": return "Died" + (attributes["exitCode"].map { " — exit \($0)" } ?? "")
        case "kill": return "Sent a signal" + (attributes["signal"].map { " — \($0)" } ?? "")
        case "rename": return "Renamed" + (attributes["oldName"].map { " from \($0.hasPrefix("/") ? String($0.dropFirst()) : $0)" } ?? "")
        case "health_status":
            let status = event.Action.split(separator: ":", maxSplits: 1).dropFirst().first.map { $0.trimmingCharacters(in: .whitespaces) }
            return "Health: " + (status ?? "changed")
        default: return event.verb.prefix(1).uppercased() + event.verb.dropFirst()
        }
    }
}
