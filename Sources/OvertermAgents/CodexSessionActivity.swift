import Foundation

/// What a Codex session is doing, for the overview's card (AGT-U4): the
/// last prompt, its last words, or the tool it called since — read off the
/// end of its rollout, as `ClaudeActivity` reads a Claude transcript.
///
/// The rollout is `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` (or
/// `$CODEX_HOME`'s; an isolated run's own, `AppEnvironment`), a JSON object
/// a line: `{"timestamp", "type", "payload"}`. Its first line is the
/// `session_meta`, whose payload carries the `cwd` the session runs in —
/// how a card's folder finds its rollout. What a card shows is in:
///
/// - `event_msg` lines, `payload.type` `user_message` (`message`: what
///   you typed) and `agent_message` (`message`: what it said);
/// - `response_item` lines, `payload.type` `function_call` (`name`,
///   `arguments` a JSON string: `{"command": [...]}` or `{"cmd": "..."}`),
///   `custom_tool_call` (`name`, `input`: `apply_patch`'s patch) and
///   `local_shell_call` (`action.command`).
///
/// The format is Codex's (codex-rs `RolloutItem`, `EventMsg`,
/// `ResponseItem`); a line this reader doesn't know is passed over. Only
/// this card reads it here — the changes pane's "why" is another reader.
package struct CodexSessionActivity: Equatable, Sendable {
    /// What you last asked.
    package var lastPrompt: String?
    /// The last thing it said.
    package var lastReply: String?
    /// The tool call it made after its last words and your last prompt:
    /// what it is doing now ("shell: make test").
    package var currentTool: String?
    /// Where the session runs (its `session_meta`'s or `turn_context`'s cwd).
    package var cwd: String?
    package var updated: Date?

    /// Whether anything was read worth a card's line.
    package var isEmpty: Bool { lastPrompt == nil && lastReply == nil && currentTool == nil }

    /// How much of a rollout's end is read: the latest turn is there.
    package static let tailSize = 512 * 1024

    // MARK: Finding the session

    /// The newest rollout whose session runs in `directory`, read: among
    /// the rollouts of the newest `days` day folders, newest first, at most
    /// `limit` looked at. Nil when none runs there. Blocking: off the main
    /// thread.
    package static func latest(
        for directory: String, in root: URL = AppEnvironment.codexSessionsDirectory, days: Int = 7, limit: Int = 60
    ) -> CodexSessionActivity? {
        let wanted = Set([normalized(directory), normalized(URL(fileURLWithPath: directory).resolvingSymlinksInPath().path)])
        for file in rollouts(in: root, days: days, limit: limit) {
            guard let cwd = cwd(of: file), wanted.contains(normalized(cwd)) || wanted.contains(normalized(URL(fileURLWithPath: cwd).resolvingSymlinksInPath().path))
            else { continue }
            guard var activity = read(file) else { continue }
            activity.cwd = activity.cwd ?? cwd
            return activity
        }
        return nil
    }

    private static func normalized(_ path: String) -> String {
        URL(fileURLWithPath: path).standardizedFileURL.path
    }

    /// The rollouts of the newest `days` day folders (`YYYY/MM/DD`),
    /// newest modified first — never a walk of the whole tree, which holds
    /// every session ever.
    package static func rollouts(in root: URL, days: Int = 7, limit: Int = 60) -> [URL] {
        let manager = FileManager.default
        func children(_ url: URL) -> [URL] {
            ((try? manager.contentsOfDirectory(at: url, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles])) ?? [])
                .sorted { $0.lastPathComponent > $1.lastPathComponent }
        }
        var dayFolders: [URL] = []
        guard days > 0 else { return [] }
        outer: for year in children(root) where year.hasDirectoryPath || isDirectory(year) {
            for month in children(year) where isDirectory(month) {
                for day in children(month) where isDirectory(day) {
                    dayFolders.append(day)
                    if dayFolders.count >= days { break outer }
                }
            }
        }
        var found: [(file: URL, at: Date)] = []
        for day in dayFolders {
            let files = (try? manager.contentsOfDirectory(at: day, includingPropertiesForKeys: [.contentModificationDateKey], options: [.skipsHiddenFiles])) ?? []
            for file in files where file.pathExtension == "jsonl" {
                let at = (try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
                found.append((file, at))
            }
        }
        return found.sorted { $0.at > $1.at }.prefix(limit).map(\.file)
    }

    private static func isDirectory(_ url: URL) -> Bool {
        var directory: ObjCBool = false
        return FileManager.default.fileExists(atPath: url.path, isDirectory: &directory) && directory.boolValue
    }

    /// A rollout's first line never changes once written: its cwd is kept
    /// by path, so a refresh every 2 s reads each file's head once.
    private static let cwds = CwdCache()

    private final class CwdCache: @unchecked Sendable {
        private let lock = NSLock()
        private var known: [String: String] = [:]
        func value(_ path: String) -> String? { lock.withLock { known[path] } }
        func set(_ path: String, _ cwd: String) {
            lock.withLock {
                if known.count > 2_000 { known.removeAll() }
                known[path] = cwd
            }
        }
    }

    /// The cwd its `session_meta` (the first line) names. The line carries
    /// the session's instructions too, so up to 1 MB of it is read.
    package static func cwd(of file: URL) -> String? {
        if let known = cwds.value(file.path) { return known }
        guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        var head = Data()
        while head.count < 1024 * 1024, head.firstIndex(of: 0x0A) == nil {
            guard let chunk = try? handle.read(upToCount: 64 * 1024), !chunk.isEmpty else { break }
            head.append(chunk)
        }
        let line = head.firstIndex(of: 0x0A).map { head[head.startIndex..<$0] } ?? head[...]
        guard let cwd = sessionCwd(Data(line)) else { return nil }
        cwds.set(file.path, cwd)
        return cwd
    }

    /// A `session_meta` line's `payload.cwd`; nil for any other line.
    package static func sessionCwd(_ line: Data) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: line) as? [String: Any], object["type"] as? String == "session_meta",
            let payload = object["payload"] as? [String: Any], let cwd = payload["cwd"] as? String, !cwd.isEmpty
        else { return nil }
        return cwd
    }

    // MARK: Reading one

    package static func read(_ file: URL, tail: Int = tailSize) -> CodexSessionActivity? {
        guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        let size = (try? handle.seekToEnd()) ?? 0
        let start = size > UInt64(tail) ? size - UInt64(tail) : 0
        try? handle.seek(toOffset: start)
        guard let data = try? handle.readToEnd() else { return nil }
        var lines = data.split(separator: 0x0A)
        // Mid-line when the tail starts inside the file.
        if start > 0, !lines.isEmpty { lines.removeFirst() }
        var activity = parse(lines: lines.map { Data($0) })
        activity.updated = (try? file.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate
        return activity
    }

    /// Lines oldest first; the newest of each kind wins. A tool counts as
    /// what it does now only when nothing it said, and nothing you asked,
    /// came after it. Pure.
    package static func parse(lines: [Data]) -> CodexSessionActivity {
        var activity = CodexSessionActivity()
        var settled = false  // words or a prompt seen after any tool
        for data in lines.reversed() {
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let type = object["type"] as? String,
                let payload = object["payload"] as? [String: Any]
            else { continue }
            let kind = payload["type"] as? String
            switch (type, kind) {
            case ("session_meta", _), ("turn_context", _):
                if activity.cwd == nil, let cwd = payload["cwd"] as? String, !cwd.isEmpty { activity.cwd = cwd }
            case ("event_msg", "user_message"):
                if activity.lastPrompt == nil, let text = nonEmpty(payload["message"]) { activity.lastPrompt = text }
                settled = true
            case ("event_msg", "agent_message"):
                if activity.lastReply == nil, let text = nonEmpty(payload["message"]) { activity.lastReply = text }
                settled = true
            case ("response_item", "message") where payload["role"] as? String == "assistant":
                // The same words as the `agent_message`, in older rollouts the only copy.
                if activity.lastReply == nil, let text = outputText(payload["content"]) { activity.lastReply = text }
                settled = true
            case ("response_item", "function_call"), ("response_item", "custom_tool_call"), ("response_item", "local_shell_call"):
                if !settled, activity.currentTool == nil { activity.currentTool = describe(tool: payload) }
            default:
                break
            }
            if activity.lastPrompt != nil, activity.lastReply != nil, activity.cwd != nil { break }
        }
        return activity
    }

    private static func nonEmpty(_ value: Any?) -> String? {
        guard let text = value as? String, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return text
    }

    private static func outputText(_ content: Any?) -> String? {
        guard let parts = content as? [[String: Any]] else { return nil }
        let text = parts.compactMap { $0["type"] as? String == "output_text" ? $0["text"] as? String : nil }.joined(separator: "\n")
        return nonEmpty(text)
    }

    /// "shell: make test", "apply_patch: Sources/App.swift", or the name.
    package static func describe(tool payload: [String: Any]) -> String {
        let kind = payload["type"] as? String
        if kind == "local_shell_call" {
            let command = ((payload["action"] as? [String: Any])?["command"] as? [String]).map(commandLine)
            return command.map { "shell: \(firstLine($0))" } ?? "shell"
        }
        let name = payload["name"] as? String ?? "tool"
        if kind == "custom_tool_call" {
            let input = payload["input"] as? String ?? ""
            // apply_patch's input is a patch: the files it touches say what it does.
            for line in input.split(separator: "\n") {
                for marker in ["*** Update File: ", "*** Add File: ", "*** Delete File: "] where line.hasPrefix(marker) {
                    return "\(name): \(line.dropFirst(marker.count))"
                }
            }
            return input.isEmpty ? name : "\(name): \(firstLine(input))"
        }
        guard let arguments = (payload["arguments"] as? String)?.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: arguments) as? [String: Any]
        else { return name }
        let detail =
            (object["command"] as? [String]).map(commandLine) ?? (object["command"] as? String) ?? (object["cmd"] as? String)
            ?? (object["path"] as? String) ?? (object["query"] as? String)
        return detail.map { "\(name): \(firstLine($0))" } ?? name
    }

    /// `["bash", "-lc", "make test"]` is "make test"; anything else, its words.
    private static func commandLine(_ argv: [String]) -> String {
        if argv.count == 3, ["bash", "zsh", "sh"].contains((argv[0] as NSString).lastPathComponent), ["-lc", "-c"].contains(argv[1]) {
            return argv[2]
        }
        return argv.joined(separator: " ")
    }

    private static func firstLine(_ text: String) -> String {
        text.split(separator: "\n").first.map(String.init) ?? text
    }
}

/// The last lines an agent's pane shows (AGT-U4): what the overview's card
/// of an agent whose session Overterm doesn't read says it is doing. A
/// TUI's frame — box borders, rules, block shading — is taken off, and a
/// line with nothing but that is no line. Pure.
package enum AgentScreenLines {
    package static func last(_ text: String, count: Int = 4, width: Int = 160) -> [String] {
        var kept: [String] = []
        for raw in text.split(separator: "\n", omittingEmptySubsequences: false) {
            let line = raw.trimmingCharacters(in: frame)
            guard line.unicodeScalars.contains(where: { CharacterSet.alphanumerics.contains($0) }) else { continue }
            kept.append(line.count > width ? String(line.prefix(width - 1)) + "…" : line)
        }
        return Array(kept.suffix(count))
    }

    /// Whitespace, box drawing (U+2500–U+257F) and block elements (U+2580–U+259F).
    private static let frame: CharacterSet = {
        var set = CharacterSet.whitespacesAndNewlines
        set.insert(charactersIn: Unicode.Scalar(0x2500)!...Unicode.Scalar(0x259F)!)
        return set
    }()
}
