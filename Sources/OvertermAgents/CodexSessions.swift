import Foundation

/// Codex's conversations for the Sessions panel (AGT-N5): its rollouts
/// (`CodexSessionActivity`'s folder — `~/.codex/sessions/YYYY/MM/DD`, an
/// isolated run's own), those run in the panel's folders, newest first.
/// The id `codex resume` takes is the rollout's — the UUID ending its name.
package enum CodexSessions {
    /// How far back the day folders are looked at, and how many rollouts.
    package static let days = 60
    package static let scanned = 400
    /// Each rollout's end read for its last prompt.
    package static let tail = 128 * 1024

    /// The newest `limit` sessions run in `directories` or below them.
    /// Blocking: off the main thread.
    package static func list(
        in directories: [String], limit: Int = 60, root: URL = AppEnvironment.codexSessionsDirectory
    ) -> [AgentSession] {
        let roots = directories.map { URL(fileURLWithPath: $0).standardizedFileURL.path }
        guard !roots.isEmpty else { return [] }
        var sessions: [AgentSession] = []
        for file in CodexSessionActivity.rollouts(in: root, days: days, limit: scanned) where sessions.count < limit {
            guard let id = id(of: file), let cwd = CodexSessionActivity.cwd(of: file) else { continue }
            let path = URL(fileURLWithPath: cwd).standardizedFileURL.path
            guard roots.contains(where: { path == $0 || path.hasPrefix($0 + "/") }) else { continue }
            guard let activity = CodexSessionActivity.read(file, tail: tail), let prompt = activity.lastPrompt else { continue }
            let updated = activity.updated ?? .distantPast
            sessions.append(AgentSession(agent: .codex, id: id, directory: path, updated: updated, title: nil, lastPrompt: prompt, file: file))
        }
        return sessions
    }

    /// `rollout-2025-01-02T03-04-05-<uuid>.jsonl`'s UUID; nil for any
    /// other name.
    package static func id(of file: URL) -> String? {
        let name = file.deletingPathExtension().lastPathComponent
        guard name.hasPrefix("rollout-"), name.count > 36 else { return nil }
        let id = String(name.suffix(36))
        return isValidID(id) ? id : nil
    }

    /// A UUID: what is typed into a shell after `codex resume`.
    package static func isValidID(_ id: String) -> Bool {
        UUID(uuidString: id) != nil
    }
}
