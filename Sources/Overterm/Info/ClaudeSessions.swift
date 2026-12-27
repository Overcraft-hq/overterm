import Foundation

/// A Claude Code conversation that can be picked back up: one transcript
/// in ~/.claude/projects, and what its end says.
package struct ClaudeSession: Identifiable, Equatable {
    /// The session id — the transcript's file name, what --resume takes.
    package let id: String
    package let file: URL
    /// Where it was started; resuming must start there.
    package let directory: String
    package let updated: Date
    package let activity: ClaudeActivity

    /// A session id is what Claude Code names its transcripts: a UUID.
    /// Anything else is not typed into a shell — nor what begins with a
    /// dash: after `--resume`, Claude Code would take it for a flag (`-c`
    /// goes on with the last conversation).
    package static func isValidID(_ id: String) -> Bool {
        !id.isEmpty && !id.hasPrefix("-") && id.allSatisfy { $0.isHexDigit || $0 == "-" }
    }
}

package enum ClaudeSessions {
    /// A session list reads only this much of each transcript's end — and
    /// more, up to `longestTail`, only where that says neither what was
    /// asked nor a title: one tool's answer can be longer.
    package static let tail = 128 * 1024
    package static let longestTail = 8 * 1024 * 1024
    /// And of its beginning, where it was started.
    package static let heads = [64 * 1024, 1024 * 1024]

    /// The newest `limit` sessions run in `directories` or below them,
    /// newest first. Claude's project folders flatten paths (every
    /// non-alphanumeric is "-"), so a folder is a candidate by prefix and
    /// kept only if its transcript's cwd really is inside a directory.
    package static func list(in directories: [String], limit: Int = 60, projects: URL = ClaudeUsageReader.projectsDirectory) -> [ClaudeSession] {
        let roots = directories.map { URL(fileURLWithPath: $0).standardizedFileURL.path }
        var sessions: [ClaudeSession] = []
        for candidate in transcripts(in: roots.map { ClaudeUsageReader.projectFolder(for: $0) }, projects: projects) {
            guard sessions.count < limit, let activity = end(of: candidate.file) else { continue }
            // A transcript with nothing typed in it isn't a conversation to go back to.
            guard activity.lastPrompt != nil || activity.title != nil, let cwd = started(candidate.file) ?? activity.cwd else { continue }
            let path = URL(fileURLWithPath: cwd).standardizedFileURL.path
            guard roots.contains(where: { path == $0 || path.hasPrefix($0 + "/") }) else { continue }
            let id = candidate.file.deletingPathExtension().lastPathComponent
            guard ClaudeSession.isValidID(id) else { continue }
            sessions.append(ClaudeSession(id: id, file: candidate.file, directory: path, updated: candidate.updated, activity: activity))
        }
        return sessions
    }

    /// What the end of `file` says of the conversation.
    private static func end(of file: URL) -> ClaudeActivity? {
        var tail = Self.tail
        let size = (try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        while true {
            guard let activity = ClaudeActivity.read(file, tail: tail) else { return nil }
            if activity.lastPrompt != nil || activity.title != nil || tail >= min(size, longestTail) { return activity }
            tail *= 8
        }
    }

    /// Where the conversation in `file` was started, from its beginning.
    /// The agent goes into other folders as it works, and its later lines
    /// say those — but `--resume` looks for the conversation only under the
    /// folder it began in, which its project folder is named after.
    package static func started(_ file: URL) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        let project = file.deletingLastPathComponent().lastPathComponent
        for length in heads {
            guard (try? handle.seek(toOffset: 0)) != nil, let head = try? handle.read(upToCount: length) else { return nil }
            for line in head.split(separator: 0x0A) {
                // The last one, cut, isn't JSON.
                guard let object = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any], let cwd = object["cwd"] as? String else { continue }
                if ClaudeUsageReader.projectFolder(for: cwd) == project { return cwd }
            }
            if head.count < length { return nil }
        }
        return nil
    }

    /// The transcripts in Claude's project folders named `folders` (see
    /// `ClaudeUsageReader.projectFolder`) and — `below` — in those of the
    /// folders under them, newest first. By name only: a look-alike
    /// (`repo-other` for `repo`) is a candidate too.
    package static func transcripts(
        in folders: [String], below: Bool = true, projects: URL = ClaudeUsageReader.projectsDirectory
    ) -> [(file: URL, updated: Date)] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: projects.path)) ?? []
        var candidates: [(file: URL, updated: Date)] = []
        for name in names where folders.contains(where: { name == $0 || (below && name.hasPrefix($0 + "-")) }) {
            let dir = projects.appendingPathComponent(name)
            let files =
                (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
            for file in files where file.pathExtension == "jsonl" {
                let updated = (try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
                candidates.append((file, updated))
            }
        }
        return candidates.sorted { $0.updated > $1.updated }
    }
}
