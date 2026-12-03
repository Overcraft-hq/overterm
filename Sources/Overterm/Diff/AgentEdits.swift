import Foundation

/// A file edit an agent made, read from its session's own files, and why it
/// made it — Claude Code's transcripts (`ClaudeEdits`), Codex's rollouts
/// (`CodexEdits`). What the changes pane's why strip and By Reason show.
package struct AgentEdit: Equatable, Sendable {
    package struct Reason: Equatable, Hashable, Sendable {
        package enum Source: Equatable, Hashable, Sendable {
            /// What the agent said last before the edit, in the same turn.
            case said
            /// It said nothing: the prompt that started the turn.
            case asked
            /// Neither: the session's title.
            case title
        }

        package let text: String
        package let source: Source
        /// Whose session it was read from: what the strip calls it.
        package var agent: Agent = .claude
    }

    /// One hunk of the edit's patch.
    package struct Hunk: Equatable, Sendable {
        package let oldStart: Int
        package let oldLines: Int
        package let newStart: Int
        package let newLines: Int
    }

    /// Absolute, as the tool was given it (a relative one resolved against
    /// the session's folder).
    package let path: String
    /// Claude Code's Edit, Write, MultiEdit or NotebookEdit; Codex's apply_patch.
    package let tool: String
    /// When its result came back: the file changed then.
    package let time: Date?
    /// The session it was made in; a subagent's edits belong to its session.
    package let session: String
    /// The patch, when the session keeps it with line numbers: a Claude
    /// session's does, a subagent's doesn't; a Codex patch has none.
    package let hunks: [Hunk]
    /// A Write (an Add File) that created the file.
    package let created: Bool
    package var reason: Reason?
}

/// One agent's sessions, read for their edits: what the changes pane asks
/// for why each file changed (GIT-G6). Blocking — called off the main
/// thread. Sessions of the agents without a reader aren't read, and the
/// pane says so (`Agent.editsAreRead`).
package protocol AgentEditsSource: AnyObject, Sendable {
    var agent: Agent { get }
    /// Edits in the sessions started in `directories` or below them —
    /// `exactly`: in those alone — written since `since`; the newest
    /// `limit` sessions.
    func edits(in directories: [String], exactly: [String], since: Date, limit: Int) -> [AgentEdit]
}

extension Agent {
    /// Whether the changes pane reads this agent's sessions for why a file
    /// changed (D-24: Claude Code and Codex; the others' sessions aren't
    /// read, said plainly).
    package var editsAreRead: Bool {
        switch self {
        case .claude, .codex: true
        case .opencode, .pi, .gemini: false
        }
    }
}

/// A session file read as it grows: only whole lines, from where the last
/// read stopped, in chunks — memory stays flat however big the file.
package enum AppendedLines {
    package static let chunkSize = 8 << 20
    /// A line longer than this is skipped, never held whole: a record
    /// without its newline would otherwise keep every chunk.
    package static let maxLine = 64 << 20

    /// Feeds each whole line after `offset` to `consume`; the new offset,
    /// or nil when the file shrank (rewritten: start over from 0).
    package static func read(_ file: URL, from offset: UInt64, consume: (UnsafeRawBufferPointer) -> Void) -> UInt64? {
        guard let handle = try? FileHandle(forReadingFrom: file) else { return offset }
        defer { try? handle.close() }
        let size = (try? handle.seekToEnd()) ?? 0
        if size < offset { return nil }
        guard size > offset else { return offset }
        var offset = offset
        try? handle.seek(toOffset: offset)
        var carry = Data()
        // Inside a line past `maxLine`: dropped up to its newline.
        var skipping = false
        while true {
            let chunk = autoreleasepool { handle.readData(ofLength: chunkSize) }
            if chunk.isEmpty { break }
            var data = carry
            data.append(chunk)
            // Only whole lines: the last one may still be being written.
            guard let lastNewline = data.lastIndex(of: 0x0A) else {
                if data.count > maxLine {
                    skipping = true
                    offset += UInt64(data.count)
                    carry = Data()
                } else {
                    carry = data
                }
                continue
            }
            if skipping, let first = data.firstIndex(of: 0x0A) {
                skipping = false
                offset += UInt64(data.distance(from: data.startIndex, to: first) + 1)
                data = Data(data[data.index(after: first)...])
                guard let last = data.lastIndex(of: 0x0A) else {
                    carry = data
                    continue
                }
                let complete = data[data.startIndex...last]
                Self.split(complete, consume)
                offset += UInt64(complete.count)
                carry = Data(data[data.index(after: last)...])
                continue
            }
            let complete = data[data.startIndex...lastNewline]
            split(complete, consume)
            offset += UInt64(complete.count)
            carry = Data(data[data.index(after: lastNewline)...])
        }
        return offset
    }

    private static func split(_ complete: Data, _ consume: (UnsafeRawBufferPointer) -> Void) {
        complete.withUnsafeBytes { (raw: UnsafeRawBufferPointer) in
            guard let base = raw.baseAddress else { return }
            var start = 0
            while start < raw.count {
                let rest = base + start
                let length = memchr(rest, 0x0A, raw.count - start).map { UnsafeRawPointer($0) - rest } ?? (raw.count - start)
                if length > 0 { consume(UnsafeRawBufferPointer(start: rest, count: length)) }
                start += length + 1
            }
        }
    }

    /// Where `needle` is in `line`, from `from`.
    package static func find(_ needle: [UInt8], in line: UnsafeRawBufferPointer, from: Int = 0) -> Int? {
        guard let base = line.baseAddress, from <= line.count, line.count - from >= needle.count else { return nil }
        return needle.withUnsafeBytes { n in
            memmem(base + from, line.count - from, n.baseAddress, needle.count).map { UnsafeRawPointer($0) - base }
        }
    }

    /// The characters from `from` up to the next quote.
    package static func string(at from: Int, in line: UnsafeRawBufferPointer) -> String? {
        var to = from
        while to < line.count, line[to] != UInt8(ascii: "\"") { to += 1 }
        guard to < line.count else { return nil }
        return String(decoding: UnsafeRawBufferPointer(rebasing: line[from..<to]), as: UTF8.self)
    }
}
