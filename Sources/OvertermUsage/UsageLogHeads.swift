import Foundation

/// What a log says about itself at its start — the folder its agent ran
/// in, and for Codex the model — read once a file (AGT-N3). A log's head
/// is never rewritten, so what it said is kept by path.
package enum UsageLogHeads {
    private static let cwdKey = UsageBytes.key(#""cwd":""#)
    private static let lock = NSLock()
    nonisolated(unsafe) private static var folders = RecentlyUsed<URL, String>(capacity: 2000)
    /// How much of the start is read: Claude Code names its `cwd` on its
    /// first lines, Codex in its `session_meta`.
    package static let headBytes = 256 << 10

    /// The folder `file`'s agent ran in, from the first `"cwd":"…"` in its
    /// head; nil when the head names none. Blocking; call off the main
    /// thread.
    package static func folder(of file: URL) -> String? {
        if let known = lock.withLock({ folders[file] }) { return known.isEmpty ? nil : known }
        guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        let head = autoreleasepool { handle.readData(ofLength: headBytes) }
        let found = head.withUnsafeBytes { raw -> String? in
            guard let base = raw.baseAddress else { return nil }
            return UsageBytes.string(after: cwdKey, in: UnsafeRawBufferPointer(start: base, count: raw.count))
        }
        let folder = found.map(unescaped).flatMap { $0.hasPrefix("/") ? $0 : nil }
        // A head that named nothing yet may name it once written further:
        // only an answer is kept.
        if let folder { lock.withLock { folders[file] = folder } }
        return folder
    }

    /// JSON's escapes a path may carry (`\/`, `\\`, `\"`).
    package static func unescaped(_ text: String) -> String {
        guard text.contains("\\") else { return text }
        var out = ""
        var escaping = false
        for character in text {
            if escaping {
                out.append(character)
                escaping = false
            } else if character == "\\" {
                escaping = true
            } else {
                out.append(character)
            }
        }
        return out
    }

    /// The Claude Code session a transcript belongs to: its file's name,
    /// or — for a subagent's, under `<session>/subagents/` — the session
    /// that started it.
    package static func claudeSession(of file: URL) -> String {
        let parent = file.deletingLastPathComponent()
        if parent.lastPathComponent == "subagents" { return parent.deletingLastPathComponent().lastPathComponent }
        return file.deletingPathExtension().lastPathComponent
    }

    /// A Codex rollout's session: the id at the end of its name
    /// (`rollout-2026-11-28T10-00-00-<uuid>.jsonl`).
    package static func codexSession(of file: URL) -> String {
        let name = file.deletingPathExtension().lastPathComponent
        return name.count > 36 ? String(name.suffix(36)) : name
    }
}
