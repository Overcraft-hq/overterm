import Foundation

/// An agent tab gone quiet (AGT-N8): working, by what it says, yet nothing
/// new from it for a while — or waiting for you for a long time. The tab
/// strip marks it (a moon beside the name); a notification is optional and
/// off by default (`notifications.quiet`).
///
/// "Nothing new" is the newest of what is already known without reading
/// anything more:
/// - new lines in a pane (`PaneBlocks.linesChangedAt`, the scrollbar's
///   total growing);
/// - for an agent that sends no signal, its screen as the screen check
///   already reads it (`AgentScreenCheck`, at most every 3 s, only a tab
///   not in front): its letters compared from one read to the next
///   (`digest`), so a ticking timer or a spinner is no change;
/// - Claude Code's transcript and Codex's rollout: when the file was last
///   written (a stat, at most every `AgentScreenCheck.agentRecheck`).
/// No screen is read for this that the screen check wouldn't read anyway.
/// Pure.
package struct AgentQuiet: Equatable, Sendable {
    package enum Kind: Equatable, Sendable {
        /// Working, by its progress or its screen, with nothing new.
        case stalled
        /// Waiting for you (its tab's mark) all this time.
        case waiting
    }

    package var kind: Kind
    /// Since when: the last change seen, or when it began to wait.
    package var since: Date

    package init(kind: Kind, since: Date) {
        self.kind = kind
        self.since = since
    }

    /// `notifications.quietMinutes`' default.
    package static let defaultMinutes = 10

    /// Whether a tab is quiet now. `working`: its agent says it works (the
    /// progress it sends, or its screen's interrupt hint); `workingSince`:
    /// since when; `waitingSince`: its waiting mark's; `lastChange`: the
    /// newest change seen in any of its panes; `after`: how long is long
    /// (0 or less: never).
    package static func judge(
        working: Bool, workingSince: Date?, waitingSince: Date?, lastChange: Date?, now: Date, after: TimeInterval
    ) -> AgentQuiet? {
        guard after > 0 else { return nil }
        if let waitingSince {
            return now.timeIntervalSince(waitingSince) >= after ? AgentQuiet(kind: .waiting, since: waitingSince) : nil
        }
        guard working else { return nil }
        let since = [workingSince, lastChange].compactMap { $0 }.max()
        guard let since, now.timeIntervalSince(since) >= after else { return nil }
        return AgentQuiet(kind: .stalled, since: since)
    }

    /// What the tab's tooltip and the notification say.
    package func text(agent: String?, now: Date) -> String {
        let span = Self.duration(now.timeIntervalSince(since))
        switch kind {
        case .stalled: return "\(agent ?? "The agent") seems to be working, but nothing new for \(span)"
        case .waiting: return "Waiting for you for \(span)"
        }
    }

    /// "12 min", "1 h 5 min", "2 h".
    package static func duration(_ seconds: TimeInterval) -> String {
        let minutes = max(1, Int(seconds / 60))
        guard minutes >= 60 else { return "\(minutes) min" }
        let hours = minutes / 60
        let rest = minutes % 60
        return rest == 0 ? "\(hours) h" : "\(hours) h \(rest) min"
    }

    // MARK: A screen, compared

    /// The screen's last lines looked at — the same window the screen check
    /// reads a question in.
    package static let window = AgentScreenCheck.window

    /// What an agent shows while it works, in its last lines: Claude Code's
    /// and Codex's "esc to interrupt", Gemini CLI's "esc to cancel",
    /// opencode's "esc interrupt".
    package static func workingOnScreen(_ text: String) -> Bool {
        let lines = text.components(separatedBy: "\n").suffix(window)
        return lines.contains { line in
            let lower = line.lowercased()
            return lower.contains("esc to interrupt") || lower.contains("esc to cancel") || lower.contains("esc interrupt")
        }
    }

    /// A screen as compared from one read to the next: its letters only, so
    /// a timer counting, a token count or a spinner turning is no change.
    package static func digest(_ text: String) -> Int {
        var hasher = Hasher()
        for line in text.components(separatedBy: "\n").suffix(window) {
            for scalar in line.unicodeScalars where CharacterSet.letters.contains(scalar) {
                hasher.combine(scalar.value)
            }
            hasher.combine(0)
        }
        return hasher.finalize()
    }
}
