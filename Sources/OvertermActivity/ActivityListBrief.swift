import Foundation

/// Ask an Agent About This List (ACT-N9): the list as the page shows it —
/// its section, its filter, the rows it matched (or the ones selected) —
/// as a summary: the busiest by CPU and by memory, what listens, Left
/// Behind's count and the rows' chips. The list crosses checkouts, so it
/// carries only what any agent may read of another checkout's process
/// (8.4, `ActivityBrief.outside`): names, pids, usage and ports — never a
/// command, a folder, a tab's title or a branch. Every word through
/// `Secrets` (`ActivityText`), the home folder as `~`. Pure.
package enum ActivityListBrief {
    /// The rows named in each top list.
    package static let topLimit = 10
    /// The listeners named.
    package static let portLimit = 30
    /// The chips named.
    package static let chipLimit = 20

    /// `processes`: the rows shown or selected, never a dimmed ancestor;
    /// `ports`: Listening's rows, or the shown processes' listeners.
    package static func make(
        section: ActivityPageModel.Section, filter: String, processes: [ActivityProcessRow], ports: [ActivityPortRow], leftBehind: Int, selected: Bool,
        now: Date, home: String = ActivityText.home
    ) -> ActivityBrief {
        let filter = filter.trimmingCharacters(in: .whitespaces)
        var subject = "Activity's \(section.title) list"
        if selected { subject = "the rows selected in " + subject }
        if !filter.isEmpty { subject += ", filtered by “\(ActivityText.forAgents(filter, home: home))”" }
        let message =
            section == .listening
            ? "Which of these listeners should be running, and is any of them reachable where it shouldn't be?"
            : "What stands out in this list — anything stuck, too busy or left over that I should stop?"

        var lines: [String] = []
        let counted = section == .listening ? "\(ports.count) listener\(ports.count == 1 ? "" : "s")" : "\(processes.count) process\(processes.count == 1 ? "" : "es")"
        lines.append("The \(subject), as Overterm shows it now: \(counted).")
        lines.append("It crosses checkouts: each process is given by name, pid and usage only — never its command, folder, tab or branch.")
        if section != .listening {
            let byCPU = processes.filter { $0.cpu != nil }.sorted { ($0.cpu ?? 0) > ($1.cpu ?? 0) }.prefix(topLimit)
            if !byCPU.isEmpty {
                lines.append("")
                lines.append("Busiest by CPU (a rate over the last few seconds):")
                lines += byCPU.map { "  \(name($0, home: home)) — \(ActivityRows.percent($0.cpu ?? 0))%" + memory($0) }
            }
            let byMemory = processes.filter { $0.memory != nil }.sorted { ($0.memory ?? 0) > ($1.memory ?? 0) }.prefix(topLimit)
            if !byMemory.isEmpty {
                lines.append("")
                lines.append("Largest by memory:")
                lines += byMemory.map { "  \(name($0, home: home))" + memory($0) }
            }
        }
        if leftBehind > 0 {
            lines.append("")
            lines.append("Left Behind: \(leftBehind) process\(leftBehind == 1 ? "" : "es") closed tabs or ended agent runs left running.")
        }

        var parts: [AskAgentModel.Part] = []
        let listeners = ports.filter { $0.kind == .listener }
        if !listeners.isEmpty {
            var shown = listeners.prefix(portLimit).map { port in
                var line = "  :\(port.port) \(port.proto.uppercased()) — \(port.reach), \(ActivityText.forAgents(port.process, home: home))"
                if let holder = port.holder { line += " (pid \(holder.pid))" }
                if port.isExposed { line += " — reachable from the network" }
                if !port.collisions.isEmpty { line += " — collides with another holder" }
                return line
            }
            if listeners.count > portLimit { shown.append("  and \(listeners.count - portLimit) more") }
            parts.append(AskAgentModel.Part(title: "What listens", text: "Listening:\n" + shown.joined(separator: "\n")))
        }
        var chips: [String] = []
        for row in processes {
            for chip in row.chips { chips.append("  \(name(row, home: home)): \(chip.text(now: now))") }
        }
        if !chips.isEmpty {
            if chips.count > chipLimit { chips = Array(chips.prefix(chipLimit)) + ["  and \(chips.count - chipLimit) more"] }
            parts.append(AskAgentModel.Part(title: "What Overterm noticed", text: "Overterm's own notes on these rows:\n" + chips.joined(separator: "\n")))
        }
        let text = ActivityText.display(lines.joined(separator: "\n"))
        let masked = parts.map { AskAgentModel.Part(title: $0.title, text: ActivityText.display($0.text)) }
        return ActivityBrief(message: message, subject: subject, text: text, parts: masked, outsideText: text, outsideParts: masked)
    }

    /// "“acme-server” (pid 4242)".
    private static func name(_ row: ActivityProcessRow, home: String) -> String {
        "“\(ActivityText.forAgents(row.name, home: home))” (pid \(row.identity.pid))"
    }

    private static func memory(_ row: ActivityProcessRow) -> String {
        row.memory.map { ", \(ActivityRows.bytes($0))" } ?? ""
    }
}
