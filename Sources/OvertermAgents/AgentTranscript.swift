import Foundation

/// One turn of a conversation as the transcript view shows it (AGT-N5).
package struct TranscriptEntry: Equatable, Identifiable, Sendable {
    package enum Role: String, Sendable {
        /// What you typed.
        case you
        /// What the agent said.
        case agent
        /// A tool it called: one line ("Bash: make test").
        case tool
    }

    package let id: Int
    package let role: Role
    package let text: String

    package init(id: Int, role: Role, text: String) {
        self.id = id
        self.role = role
        self.text = text
    }
}

/// A conversation, read only, for the transcript view (AGT-N5): Claude
/// Code's transcript, Codex's rollout. Only the end of the file is read
/// (`tailBytes`), at most `limit` entries kept, each cut at `maxCharacters`
/// — transcripts reach gigabytes. What you typed, what it said and the
/// tools it called; never a tool's output, a file it read, nor its
/// thinking. Pure but for `read`.
package struct AgentTranscript: Equatable, Sendable {
    package var entries: [TranscriptEntry]
    /// Older turns were left out (the file was longer than what was read,
    /// or there were more than `limit`).
    package var truncated: Bool

    package init(entries: [TranscriptEntry], truncated: Bool) {
        self.entries = entries
        self.truncated = truncated
    }

    package static let tailBytes = 4 << 20
    package static let limit = 400
    package static let maxCharacters = 6_000

    /// `file` read from its end, as `agent` writes it; nil when it can't be
    /// read or is no agent's this reads. Blocking: off the main thread.
    package static func read(_ file: URL, agent: Agent, tail: Int = tailBytes) -> AgentTranscript? {
        guard agent == .claude || agent == .codex, let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        let size = (try? handle.seekToEnd()) ?? 0
        let start = size > UInt64(tail) ? size - UInt64(tail) : 0
        try? handle.seek(toOffset: start)
        guard let data = try? handle.readToEnd() else { return nil }
        var lines = data.split(separator: 0x0A).map { Data($0) }
        if start > 0, !lines.isEmpty { lines.removeFirst() }
        var transcript = agent == .claude ? claude(lines: lines) : codex(lines: lines)
        if start > 0 { transcript.truncated = true }
        return transcript
    }

    /// Claude Code's lines, oldest first: `user` lines whose content is
    /// text (not a tool's result coming back, not its own `isMeta` notes),
    /// `assistant` lines' text and `tool_use` parts.
    package static func claude(lines: [Data]) -> AgentTranscript {
        var builder = Builder()
        for data in lines {
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let type = object["type"] as? String,
                let message = object["message"] as? [String: Any]
            else { continue }
            switch type {
            case "user":
                guard object["isMeta"] as? Bool != true else { continue }
                if let text = message["content"] as? String {
                    builder.add(.you, text)
                } else if let parts = message["content"] as? [[String: Any]] {
                    for part in parts where part["type"] as? String == "text" {
                        builder.add(.you, part["text"] as? String)
                    }
                }
            case "assistant":
                for part in message["content"] as? [[String: Any]] ?? [] {
                    switch part["type"] as? String {
                    case "text": builder.add(.agent, part["text"] as? String)
                    case "tool_use": builder.add(.tool, ClaudeActivity.describe(tool: part))
                    default: break
                    }
                }
            default:
                break
            }
        }
        return builder.transcript
    }

    /// Codex's rollout lines, oldest first: `event_msg`'s `user_message`
    /// and `agent_message`, and the tools of `response_item`.
    package static func codex(lines: [Data]) -> AgentTranscript {
        var builder = Builder()
        for data in lines {
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let type = object["type"] as? String,
                let payload = object["payload"] as? [String: Any]
            else { continue }
            switch (type, payload["type"] as? String) {
            case ("event_msg", "user_message"): builder.add(.you, payload["message"] as? String)
            case ("event_msg", "agent_message"): builder.add(.agent, payload["message"] as? String)
            case ("response_item", "function_call"), ("response_item", "custom_tool_call"), ("response_item", "local_shell_call"):
                builder.add(.tool, CodexSessionActivity.describe(tool: payload))
            default:
                break
            }
        }
        return builder.transcript
    }

    private struct Builder {
        var entries: [TranscriptEntry] = []
        var dropped = false
        var next = 0

        mutating func add(_ role: TranscriptEntry.Role, _ text: String?) {
            guard var text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return }
            if text.count > AgentTranscript.maxCharacters { text = String(text.prefix(AgentTranscript.maxCharacters)) + "…" }
            entries.append(TranscriptEntry(id: next, role: role, text: text))
            next += 1
            if entries.count > AgentTranscript.limit {
                entries.removeFirst(entries.count - AgentTranscript.limit)
                dropped = true
            }
        }

        var transcript: AgentTranscript { AgentTranscript(entries: entries, truncated: dropped) }
    }
}

/// The Sessions panel's filter (AGT-N5): every word of `query` in the
/// session's title, last prompt, folder or agent's name, case and accents
/// aside. An empty query keeps everything. Pure.
package enum AgentSessionFilter {
    package static func matches(_ session: AgentSession, _ query: String) -> Bool {
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return true }
        let haystack = [session.title, session.lastPrompt, session.directory, session.agent.name].compactMap { $0 }.joined(separator: "\n")
        return words.allSatisfy { haystack.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
    }
}
