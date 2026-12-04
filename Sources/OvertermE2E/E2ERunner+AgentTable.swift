#if E2E
import AppKit

/// AGT-N7: Settings ▸ Agents' table — a row an agent, made from the launch
/// code: the line Overterm types with Settings' arguments, the bridge, how
/// it says it waits, the Inbox and Terraform's guard. Drawn text is read
/// through this process's own accessibility tree, nothing pressed.
extension E2ERunner {
    func agentTableChecks() async {
        let settings = Settings.shared
        settings.set(Agent.claude.argumentsKey, .string("--model opus"))
        defer { settings.set(Agent.claude.argumentsKey, nil) }
        app.settingsPage.show(.agents)
        check("Agents' page shows", app.settingsPage.section == .agents && app.settingsView?.isHidden == false)
        let rows = AgentCapabilities.all()
        check("a row for every agent", rows.map(\.agent) == Agent.allCases, "\(rows.map(\.agent))")
        let claude = rows.first { $0.agent == .claude }
        check(
            "Claude Code's line is the one a launch types, your arguments in it",
            claude?.launchLine == settings.launch(for: .claude).line(Agent.claude.command) && claude?.launchLine.contains("--model opus") == true,
            claude?.launchLine ?? "")
        check("pi gets no bridge, and its guard isn't possible", rows.first { $0.agent == .pi }.map { !$0.bridge && $0.terraform == .notPossible } == true)
        check("Codex's guard isn't possible either", rows.first { $0.agent == .codex }?.terraform == .notPossible)
        guard let view = app.settingsView else { return check("the settings view", false) }
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        check(
            "each agent's row is drawn",
            await eventually(5) { Agent.allCases.allSatisfy { Self.accessibilityPress("settings.agentTable.\($0.rawValue)", in: view, press: false) } })
        check(
            "…with its launch line and the guard in words",
            await eventually(5) {
                let texts = Self.accessibilityElementTexts(view).joined(separator: "\n")
                return texts.contains("--model opus") && texts.contains("Not possible") && texts.contains("Guarded, unverified")
            })
    }
}
#endif
