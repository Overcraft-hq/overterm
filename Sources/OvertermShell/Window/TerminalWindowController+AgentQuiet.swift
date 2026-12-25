import AppKit

/// When a tab's agent last wrote its own log — Claude Code's transcript,
/// Codex's rollout —, as last looked at (a stat, never a read).
package struct AgentQuietLog: Sendable {
    package var readAt: Date
    package var modified: Date?
}

// MARK: A quiet agent (AGT-N8, AgentQuiet)

extension TerminalWindowController {
    /// How long is long: `notifications.quietMinutes`, 0 for never.
    package var quietAfter: TimeInterval {
        if let quietAfterOverride { return quietAfterOverride }
        return (Settings.shared.number("notifications.quietMinutes") ?? Double(AgentQuiet.defaultMinutes)) * 60
    }

    /// Every screen-check round (`agentScreenRound`): each tab judged from
    /// what is already known — its panes' new lines, the screen the check
    /// read anyway, its agent's log's last write — never a read of its own
    /// but a stat of that log, at most every `AgentScreenCheck.agentRecheck`.
    /// A tab in front of you isn't quiet: you see it.
    package func checkQuietAgents(now: Date = Date()) {
        let after = quietAfter
        var live: Set<UUID> = []
        var stale: [(id: UUID, agents: [Agent], folders: [String])] = []
        for tab in store.tabs {
            live.insert(tab.id)
            let panes = tab.terminals.map { agentScreenPanes[$0.processTag] ?? AgentScreenPane() }
            var agents: [Agent] = []
            for agent in [tab.agent] + panes.map(\.agent) + tab.paneResumes.values.map({ Optional($0.agent) }) {
                if let agent, !agents.contains(agent) { agents.append(agent) }
            }
            let working = tab.activity.isWorking || panes.contains(where: \.workingOnScreen)
            let waitingSince = tab.activity.mark == .waiting ? tab.activity.waitingSince : nil
            var quiet: AgentQuiet?
            if after > 0, !isVisible(tab), !agents.isEmpty || working {
                let log = agentQuietLogs[tab.id]
                var changes: [Date] = tab.terminals.map { blocks(of: $0).linesChangedAt }
                changes += panes.compactMap(\.screenChangedAt)
                if let modified = log?.modified { changes.append(modified) }
                quiet = AgentQuiet.judge(
                    working: working, workingSince: tab.activity.workingSince, waitingSince: waitingSince,
                    lastChange: changes.max(), now: now, after: after)
                // Its log looked at again while it works with nothing new on screen.
                let logged = agents.filter { $0 == .claude || $0 == .codex }
                if working, waitingSince == nil, !logged.isEmpty,
                    now.timeIntervalSince(log?.readAt ?? .distantPast) >= AgentScreenCheck.agentRecheck
                {
                    agentQuietLogs[tab.id] = AgentQuietLog(readAt: now, modified: log?.modified)
                    let folders = [tab.agentDirectory, tab.workingDirectory].compactMap { $0 }
                    stale.append((tab.id, logged, folders))
                }
            }
            if tab.quiet != quiet { tab.quiet = quiet }
            if let quiet {
                tellQuiet(quiet, on: tab, now: now)
            } else if agentQuietTold[tab.id] != nil {
                agentQuietTold[tab.id] = nil
            }
        }
        agentQuietLogs = agentQuietLogs.filter { live.contains($0.key) }
        agentQuietTold = agentQuietTold.filter { live.contains($0.key) }
        guard !stale.isEmpty else { return }
        let asked = stale
        Task.detached(priority: .utility) { [weak self] in
            let read = asked.map { item in (item.id, Self.lastLogWrite(agents: item.agents, folders: item.folders)) }
            await MainActor.run {
                guard let self else { return }
                for (id, modified) in read where self.agentQuietLogs[id] != nil {
                    self.agentQuietLogs[id]?.modified = modified
                }
            }
        }
    }

    /// Told once a spell, only when `notifications.quiet` is on (off by
    /// default) and nobody is looking.
    private func tellQuiet(_ quiet: AgentQuiet, on tab: Tab, now: Date) {
        guard agentQuietTold[tab.id] != quiet.since else { return }
        agentQuietTold[tab.id] = quiet.since
        guard !tab.isMuted, Settings.shared.bool("notifications.quiet") else { return }
        let note = quiet.text(agent: tab.agent?.name, now: now)
        let name = store.group(of: tab)?.name ?? "Ungrouped"
        guard focus.shouldNotify(tab: tab, groupName: name, note: note, mark: .waiting) else { return }
        AttentionNotifier.notify(tab: tab, note: note, mark: .waiting)
    }

    /// When the newest log of `agents` in `folders` was last written: a
    /// stat of Claude Code's newest transcript of the folder, of the newest
    /// Codex rollout of the last two days that runs there. Blocking.
    package nonisolated static func lastLogWrite(agents: [Agent], folders: [String]) -> Date? {
        var dates: [Date] = []
        func modified(_ url: URL) -> Date? {
            (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate
        }
        if agents.contains(.claude) {
            for folder in folders {
                if let file = ClaudeUsageReader.latestSession(for: folder), let date = modified(file) { dates.append(date) }
            }
        }
        if agents.contains(.codex) {
            let wanted = Set(folders.map { URL(fileURLWithPath: $0).standardizedFileURL.path })
            for file in CodexSessionActivity.rollouts(in: AppEnvironment.codexSessionsDirectory, days: 2, limit: 20) {
                guard let cwd = CodexSessionActivity.cwd(of: file), wanted.contains(URL(fileURLWithPath: cwd).standardizedFileURL.path)
                else { continue }
                if let date = modified(file) { dates.append(date) }
                break
            }
        }
        return dates.max()
    }
}
