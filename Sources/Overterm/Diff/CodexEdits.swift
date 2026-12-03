import Foundation

/// Codex's edits and their reasons, from its rollout files
/// (`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`) — the changes pane's
/// reader of them (GIT-G6), self-contained: the usage meter reads the same
/// files for other lines (`CodexUsageSource`, a module above).
///
/// Checked against openai/codex's own source (codex-rs `protocol`,
/// `history`, `rollout/src/policy.rs`, `apply-patch`): a line is
/// `{"timestamp","type","payload"}`; `session_meta` carries the session's
/// `id` and `cwd`, `turn_context` the turn's `cwd`. An edit is the
/// `apply_patch` tool — a freeform `custom_tool_call` whose `input` is the
/// patch text (`*** Begin Patch` … `*** Add File: `/`*** Update File: `/
/// `*** Delete File: `/`*** Move to: `), or, in older rollouts, the patch
/// handed to the shell tool (`["apply_patch", patch]`) — paired with its
/// output by `call_id`; only an output saying "Success. Updated the
/// following files:" (or a `patch_apply_end` with `success`) changed
/// anything. Paths are as written in the patch, relative to the turn's
/// folder (or the call's `workdir`).
///
/// The reason is the nearest assistant `message` (`output_text`) since the
/// last prompt typed — else that prompt (a user `message`, or the
/// `user_message` event); never reasoning, and never what Codex writes as
/// the user itself (`<environment_context>`, AGENTS.md…). What a rollout
/// doesn't record: the patch's line numbers (its hunks are found by
/// context, so By Reason gives a Codex edit's file whole unless a
/// `patch_apply_end` — legacy history mode only — carries the unified
/// diff), and a session title.
package enum CodexEdits {
    package static let tool = "apply_patch"

    /// One rollout, a line at a time, oldest first.
    package struct Parser: Sendable {
        package private(set) var session: String
        /// The session's folder, from `session_meta`; nil until read.
        package private(set) var cwd: String?
        private var turnCwd: String?
        private var edits: [AgentEdit] = []
        /// Edits waiting for their output, by call_id.
        private var pending: [String: [AgentEdit]] = [:]
        private var said: String?
        private var asked: String?

        package init(session: String) {
            self.session = session
        }

        package mutating func consume(_ line: Data) {
            line.withUnsafeBytes { consume($0) }
        }

        package mutating func consume(_ line: UnsafeRawBufferPointer) {
            guard wanted(line), let base = line.baseAddress else { return }
            let data = Data(bytesNoCopy: UnsafeMutableRawPointer(mutating: base), count: line.count, deallocator: .none)
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
            let time = ClaudeEdits.date(object["timestamp"])
            guard let type = object["type"] as? String else { return }
            guard let payload = object["payload"] as? [String: Any] else {
                // The oldest rollouts wrote response items bare.
                response(object, at: time)
                return
            }
            switch type {
            case "session_meta":
                if let id = payload["id"] as? String, !id.isEmpty { session = id }
                if let cwd = payload["cwd"] as? String, !cwd.isEmpty { self.cwd = cwd }
            case "turn_context":
                if let cwd = payload["cwd"] as? String, !cwd.isEmpty { turnCwd = cwd }
            case "response_item": response(payload, at: time)
            case "event_msg": event(payload, at: time)
            default: break
            }
        }

        /// The edits so far that have a reason, in order.
        package func result() -> [AgentEdit] { edits.filter { $0.reason != nil } }

        private func wanted(_ line: UnsafeRawBufferPointer) -> Bool {
            if Needle.any.contains(where: { AppendedLines.find($0, in: line) != nil }) { return true }
            // An output: only an edit's is wanted (a command's may be megabytes).
            guard !pending.isEmpty else { return false }
            var at = AppendedLines.find(Needle.callID, in: line)
            while let found = at {
                let from = found + Needle.callID.count
                if let id = AppendedLines.string(at: from, in: line), pending[id] != nil { return true }
                at = AppendedLines.find(Needle.callID, in: line, from: from)
            }
            return false
        }

        private mutating func response(_ item: [String: Any], at time: Date?) {
            switch item["type"] as? String {
            case "message":
                let text = (item["content"] as? [[String: Any]] ?? []).compactMap { part -> String? in
                    let type = part["type"] as? String
                    return type == "output_text" || type == "input_text" || type == "text" ? part["text"] as? String : nil
                }
                .joined(separator: "\n")
                switch item["role"] as? String {
                case "assistant":
                    if let text = ClaudeEdits.clean(text) { said = text }
                case "user":
                    if let text = CodexEdits.typed(text) { prompt(text) }
                default: break
                }
            case "custom_tool_call", "function_call":
                guard let id = item["call_id"] as? String else { return }
                let name = item["name"] as? String ?? ""
                let raw = (item["input"] as? String) ?? (item["arguments"] as? String) ?? ""
                guard let call = CodexEdits.patchCall(name: name, input: raw) else { return }
                begin(id, patch: call.patch, workdir: call.workdir, at: time)
            case "local_shell_call":
                guard let id = item["call_id"] as? String, let action = item["action"] as? [String: Any],
                    let command = action["command"] as? [String], let patch = CodexEdits.patch(inCommand: command)
                else { return }
                begin(id, patch: patch, workdir: action["working_directory"] as? String, at: time)
            case "custom_tool_call_output", "function_call_output":
                guard let id = item["call_id"] as? String, pending[id] != nil else { return }
                settle(id, success: CodexEdits.succeeded(CodexEdits.outputText(item["output"])), at: time, diffs: [:])
            default: break
            }
        }

        private mutating func event(_ event: [String: Any], at time: Date?) {
            switch event["type"] as? String {
            case "user_message":
                if let text = CodexEdits.typed(event["message"] as? String ?? "") { prompt(text) }
            case "agent_message":
                if let text = ClaudeEdits.clean(event["message"] as? String) { said = text }
            case "patch_apply_end":
                guard let id = event["call_id"] as? String, pending[id] != nil else { return }
                var diffs: [String: String] = [:]
                for (path, change) in event["changes"] as? [String: Any] ?? [:] {
                    if let diff = (change as? [String: Any])?["unified_diff"] as? String { diffs[path] = diff }
                }
                settle(id, success: event["success"] as? Bool == true, at: time, diffs: diffs)
            default: break
            }
        }

        /// A prompt typed: a new turn. Codex records it twice (the message
        /// and the event), one after the other.
        private mutating func prompt(_ text: String) {
            if asked == text && said == nil { return }
            asked = text
            said = nil
        }

        private mutating func begin(_ id: String, patch: String, workdir: String?, at time: Date?) {
            let base = folder(workdir)
            let reason =
                said.map { AgentEdit.Reason(text: $0, source: .said, agent: .codex) }
                ?? asked.map { AgentEdit.Reason(text: $0, source: .asked, agent: .codex) }
            pending[id] = CodexEdits.files(inPatch: patch).map { file in
                AgentEdit(
                    path: CodexEdits.absolute(file.path, in: base), tool: CodexEdits.tool, time: time, session: session, hunks: [],
                    created: file.created, reason: reason)
            }
        }

        private mutating func settle(_ id: String, success: Bool, at time: Date?, diffs: [String: String]) {
            guard let made = pending.removeValue(forKey: id), success else { return }
            for edit in made {
                let diff = diffs[edit.path] ?? diffs.first { CodexEdits.absolute($0.key, in: folder(nil)) == edit.path }?.value
                edits.append(
                    AgentEdit(
                        path: edit.path, tool: edit.tool, time: time ?? edit.time, session: session,
                        hunks: diff.map(CodexEdits.hunks(unifiedDiff:)) ?? [], created: edit.created, reason: edit.reason))
            }
        }

        private func folder(_ workdir: String?) -> String? {
            let base = turnCwd ?? cwd
            guard let workdir, !workdir.isEmpty else { return base }
            return CodexEdits.absolute(workdir, in: base)
        }
    }

    // MARK: Pieces (pure)

    /// What Codex writes as the user without anyone typing it.
    private static let injected = ["<environment_context>", "<user_instructions>", "<INSTRUCTIONS>", "# AGENTS.md", "<user_shell_command>", "<turn_aborted>"]

    /// A user message's text as a prompt, or nil when Codex wrote it.
    package static func typed(_ text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if injected.contains(where: trimmed.hasPrefix) { return nil }
        return ClaudeEdits.clean(trimmed)
    }

    /// The patch a tool call applies, and its folder: `apply_patch`'s own
    /// input, or one handed to a shell tool.
    package static func patchCall(name: String, input: String) -> (patch: String, workdir: String?)? {
        if name == tool, input.contains("*** Begin Patch") {
            // The freeform tool's input is the patch; an old function form wrapped it as {"input": …}.
            if let object = json(input), let patch = object["input"] as? String { return (patch, object["workdir"] as? String) }
            return (input, nil)
        }
        guard input.contains("*** Begin Patch"), input.contains("apply_patch") || input.contains("applypatch"), let arguments = json(input)
        else { return nil }
        let workdir = arguments["workdir"] as? String
        if let command = arguments["command"] as? [String], let patch = patch(inCommand: command) {
            return (patch, moved(workdir, by: command.first { $0.contains("*** Begin Patch") } ?? ""))
        }
        for key in ["command", "cmd"] {
            if let line = arguments[key] as? String, let patch = between(line) { return (patch, moved(workdir, by: line)) }
        }
        return nil
    }

    /// The folder a shell script's `cd <dir> &&` before `apply_patch` moved
    /// to, against `workdir` (relative ones are resolved later against the
    /// turn's folder); `workdir` when it has none.
    package static func moved(_ workdir: String?, by script: String) -> String? {
        guard let call = script.range(of: "apply_patch") else { return workdir }
        let before = String(script[..<call.lowerBound])
        guard let regex = try? NSRegularExpression(pattern: #"(?:^|[;&|]\s*)cd\s+("[^"]+"|'[^']+'|[^\s;&|]+)\s*&&"#),
            let match = regex.matches(in: before, range: NSRange(before.startIndex..., in: before)).last,
            let range = Range(match.range(at: 1), in: before)
        else { return workdir }
        var folder = String(before[range])
        if folder.count > 1, let first = folder.first, (first == "\"" || first == "'"), folder.last == first { folder = String(folder.dropFirst().dropLast()) }
        if folder.hasPrefix("/") { return folder }
        guard let workdir, !workdir.isEmpty else { return folder }
        return (workdir as NSString).appendingPathComponent(folder)
    }

    /// `["apply_patch", patch]`, or a shell's `-lc "apply_patch <<'EOF' …"`.
    package static func patch(inCommand command: [String]) -> String? {
        if let first = command.first, first == tool || first == "applypatch", command.count > 1 { return command[1] }
        guard command.joined(separator: " ").contains("apply_patch") else { return nil }
        return command.lazy.compactMap(between).first
    }

    private static func between(_ text: String) -> String? {
        guard let start = text.range(of: "*** Begin Patch") else { return nil }
        let end = text.range(of: "*** End Patch", range: start.upperBound..<text.endIndex)?.upperBound ?? text.endIndex
        return String(text[start.lowerBound..<end])
    }

    /// The files a patch touches, in order: a move's both ends.
    package static func files(inPatch patch: String) -> [(path: String, created: Bool)] {
        var files: [(path: String, created: Bool)] = []
        for line in patch.split(omittingEmptySubsequences: true, whereSeparator: \.isNewline) {
            for (marker, created) in [("*** Add File: ", true), ("*** Update File: ", false), ("*** Delete File: ", false), ("*** Move to: ", true)]
            where line.hasPrefix(marker) {
                let path = line.dropFirst(marker.count).trimmingCharacters(in: .whitespaces)
                if !path.isEmpty { files.append((path, created)) }
            }
        }
        return files
    }

    /// `path` against `base` when relative, standardized.
    package static func absolute(_ path: String, in base: String?) -> String {
        if path.hasPrefix("/") { return (path as NSString).standardizingPath }
        guard let base else { return path }
        return ((base as NSString).appendingPathComponent(path) as NSString).standardizingPath
    }

    /// An output's text: a plain string, content items, or an older
    /// `{"output": …, "metadata": …}` (as a string or an object).
    package static func outputText(_ output: Any?) -> String {
        if let text = output as? String {
            if let object = json(text), let inner = object["output"] as? String { return inner }
            return text
        }
        if let object = output as? [String: Any] {
            return (object["output"] as? String) ?? (object["content"] as? String) ?? outputText(object["content"])
        }
        if let parts = output as? [[String: Any]] { return parts.compactMap { $0["text"] as? String }.joined(separator: "\n") }
        return ""
    }

    /// apply_patch's own summary, only on success.
    package static func succeeded(_ output: String) -> Bool { output.contains("Success. Updated the following files") }

    /// `@@ -a,b +c,d @@` headers of a unified diff.
    package static func hunks(unifiedDiff: String) -> [AgentEdit.Hunk] {
        unifiedDiff.split(whereSeparator: \.isNewline).compactMap { line in
            guard line.hasPrefix("@@ -") else { return nil }
            let parts = line.split(separator: " ")
            guard parts.count >= 3 else { return nil }
            func range(_ part: Substring) -> (Int, Int)? {
                let numbers = part.dropFirst().split(separator: ",")
                guard let start = numbers.first.flatMap({ Int($0) }) else { return nil }
                return (start, numbers.count > 1 ? Int(numbers[1]) ?? 1 : 1)
            }
            guard let old = range(parts[1]), let new = range(parts[2]) else { return nil }
            return AgentEdit.Hunk(oldStart: old.0, oldLines: old.1, newStart: new.0, newLines: new.1)
        }
    }

    private static func json(_ text: String) -> [String: Any]? {
        guard text.hasPrefix("{") else { return nil }
        return (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any]
    }

    /// serde_json writes compact JSON, a quote in a string escaped: these
    /// only ever match structure (or the patch's own words).
    private enum Needle {
        static let callID = Array(#""call_id":""#.utf8)
        static let any = [
            #""type":"session_meta""#, #""type":"turn_context""#, #""type":"message""#, #""type":"user_message""#,
            #""type":"agent_message""#, "*** Begin Patch",
        ]
        .map { Array($0.utf8) }
    }
}

/// Reads Codex's rollouts for edits, incrementally (a rollout only grows):
/// those whose session started in the checkout. Blocking — call it off the
/// main thread.
package final class CodexEditsReader: AgentEditsSource, @unchecked Sendable {
    package let agent = Agent.codex
    private let lock = NSLock()
    private var progress = RecentlyUsed<URL, (offset: UInt64, parser: CodexEdits.Parser)>(capacity: 120)
    /// Where the rollouts are; asked at every read.
    private let sessions: @Sendable () -> URL

    package init(sessions: @escaping @Sendable () -> URL = { AppEnvironment.codexSessionsDirectory }) {
        self.sessions = sessions
    }

    package func edits(in directories: [String], exactly: [String] = [], since: Date, limit: Int = 60) -> [AgentEdit] {
        lock.lock()
        defer { lock.unlock() }
        let below = directories.map(ClaudeEdits.canonical)
        let only = exactly.map(ClaudeEdits.canonical)
        // Which checkout a rollout is is its first line's: only this one's
        // are read whole, and `limit` counts only them.
        let mine = Self.rollouts(since: since, in: sessions()).lazy.filter { file in
            guard let cwd = self.folder(of: file).map(ClaudeEdits.canonical) else { return false }
            return below.contains { cwd == $0 || cwd.hasPrefix($0 == "/" ? "/" : $0 + "/") } || only.contains(cwd)
        }
        var edits: [AgentEdit] = []
        for file in mine.prefix(limit) { edits += read(file).result() }
        return edits
    }

    /// A rollout's folder, from its `session_meta` — the first line, read
    /// once a file (up to 4 MB: it carries the base instructions).
    private var folders = RecentlyUsed<URL, String>(capacity: 2_000)

    private func folder(of file: URL) -> String? {
        if let known = folders[file] { return known }
        guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        var head = Data()
        while head.count < 4 << 20, !head.contains(0x0A) {
            let chunk = autoreleasepool { handle.readData(ofLength: 256 << 10) }
            if chunk.isEmpty { break }
            head.append(chunk)
        }
        guard let end = head.firstIndex(of: 0x0A) else { return nil }
        var parser = CodexEdits.Parser(session: "")
        parser.consume(Data(head[head.startIndex..<end]))
        guard let cwd = parser.cwd else { return nil }
        folders[file] = cwd
        return cwd
    }

    /// The rollouts written since `since`, newest first.
    package static func rollouts(since: Date, in directory: URL) -> [URL] {
        guard
            let walk = FileManager.default.enumerator(
                at: directory, includingPropertiesForKeys: [.contentModificationDateKey], options: [.skipsHiddenFiles])
        else { return [] }
        var found: [(file: URL, at: Date)] = []
        for case let file as URL in walk where file.pathExtension == "jsonl" {
            let at = (try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            if at >= since { found.append((file, at)) }
        }
        return found.sorted { $0.at > $1.at }.map(\.file)
    }

    private func read(_ file: URL) -> CodexEdits.Parser {
        let fresh = (offset: UInt64(0), parser: CodexEdits.Parser(session: file.deletingPathExtension().lastPathComponent))
        var state = progress[file] ?? fresh
        var parser = state.parser
        var offset = AppendedLines.read(file, from: state.offset) { parser.consume($0) }
        if offset == nil {  // rewritten: start over
            parser = fresh.parser
            offset = AppendedLines.read(file, from: 0) { parser.consume($0) }
        }
        state = (offset ?? 0, parser)
        progress[file] = state
        return parser
    }
}
