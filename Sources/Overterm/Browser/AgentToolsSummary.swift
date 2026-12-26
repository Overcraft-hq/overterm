import Foundation

/// What agents may reach through Overterm's MCP server, every feature's
/// switch in one place (P09, MCP-U3) — Settings ▸ Agents shows it, read
/// only; each switch is changed in its own section. Pure over `value`.
package enum AgentToolsSummary {
    package struct Row: Equatable, Identifiable {
        package let feature: String
        /// "on", "off", "reads only", "reads; asks to write"…
        package let state: String
        /// The section the switch lives in.
        package let section: String
        package var id: String { feature }
    }

    /// Every setting the rows read: what agents are given, which an agent
    /// already running doesn't see change (MCP-U4, `MCPToolListings`).
    package static let keys: Set<String> = [
        "browser.agentControl", "browser.simulatorAgentAccess", "api.agentControl", "api.agentProduction", "notes.agentAccess", "notes.agentWrites", "database.agentAccess", "database.agentWrites",
        "docker.agentAccess", "docker.agentWrites", "kubernetes.agentAccess", "kubernetes.agentWrites", "activity.agentAccess", "activity.agentWrites", "terraform.agentAccess", "disk.agentAccess",
        "agents.gitAccess", "agents.coordination", "agents.openInFront", AgentTaskProposal.settingKey,
    ]

    /// The row `task_start` is under, which an agent without it isn't told of.
    package static let proposals = "Proposing a task"

    /// `value(key)`: the setting in effect (`Settings.value`).
    package static func rows(_ value: (String) -> SettingValue?) -> [Row] {
        func on(_ key: String) -> Bool { value(key)?.bool ?? false }
        func access(_ read: String, _ writes: String? = nil, writesSay: String = "asks to write") -> String {
            guard on(read) else { return "off" }
            guard let writes else { return "on" }
            return on(writes) ? "reads; \(writesSay), each asked" : "reads only"
        }
        let contexts = value("kubernetes.agentWrites")?.list ?? []
        let kubernetes: String =
            !on("kubernetes.agentAccess")
            ? "off" : contexts.isEmpty ? "reads only" : "reads; asks to change \(contexts.joined(separator: ", ")), each asked"
        return [
            Row(feature: "Browser", state: on("browser.agentControl") ? "on" : "off", section: "Browser"),
            Row(feature: "iOS Simulator", state: on("browser.simulatorAgentAccess") ? "on" : "off", section: "Browser"),
            Row(
                feature: "API client",
                state: !on("api.agentControl")
                    ? "off" : on("api.agentProduction") ? "reads; asks to send the rest, production too, each asked" : "reads; asks to send the rest, never production",
                section: "API Client"),
            Row(feature: "Notes", state: on("notes.agentAccess") && on("notes.agentWrites") ? "reads; asks to add notes, each asked" : access("notes.agentAccess"), section: "Notes"),
            Row(feature: "Database", state: access("database.agentAccess", "database.agentWrites"), section: "Database"),
            Row(feature: "Docker", state: access("docker.agentAccess", "docker.agentWrites", writesSay: "asks to act"), section: "Docker"),
            Row(feature: "Kubernetes", state: kubernetes, section: "Kubernetes"),
            Row(feature: "Activity", state: access("activity.agentAccess", "activity.agentWrites", writesSay: "asks to stop its own processes"), section: "Activity"),
            Row(feature: "Terraform", state: access("terraform.agentAccess"), section: "Terraform"),
            Row(feature: "Disk", state: on("disk.agentAccess") ? "reads only" : "off", section: "Disk"),
            Row(feature: "Git and GitHub", state: access("agents.gitAccess"), section: "Agents"),
            Row(feature: "Status and questions", state: on("agents.coordination") ? "on" : "off", section: "Agents"),
            Row(feature: "Opening files and reviews for you", state: on("agents.openInFront") ? "on, never the keyboard" : "off", section: "Agents"),
            Row(feature: proposals, state: on(AgentTaskProposal.settingKey) ? "on, you press Create" : "off", section: "Agents"),
        ]
    }
}
