import Foundation

/// A place in a checkout's code, as a note names it (NOTE-N6):
/// `Sources/App/Main.swift:42`, `src/a.ts:10-20`, `README.md` — a path
/// relative to the checkout, with a line, a column or a range of lines.
/// Recognised in a note's text, resolved against a checkout — never
/// outside it — and written by the editor's Copy Link for Notes. Pure but
/// for `resolve`, which asks the disk whether the file is there.
package struct NoteCodeReference: Equatable, Hashable, Sendable {
    package var path: String
    /// 1-based, as editors and compilers say them.
    package var line: Int?
    package var column: Int?
    /// The range's last line (`:10-20`).
    package var endLine: Int?

    package init(path: String, line: Int? = nil, column: Int? = nil, endLine: Int? = nil) {
        self.path = path
        self.line = line
        self.column = column
        self.endLine = endLine
    }

    /// How a note writes it: `path:line`, `path:line-end`, `path:line:column`.
    package var text: String {
        var text = path
        if let line {
            text += ":\(line)"
            if let endLine, endLine > line {
                text += "-\(endLine)"
            } else if let column {
                text += ":\(column)"
            }
        }
        return text
    }

    /// A word of a note read as a reference: a path with an extension and
    /// either a folder or a line — `notes.md` alone is prose, `e.g.` is not
    /// a file — no URL, no `..`, no home or absolute path.
    package static func parse(_ word: String) -> NoteCodeReference? {
        var word = word.trimmingCharacters(in: .whitespaces)
        // Quoted or in code — the reference is inside — and a sentence's
        // end isn't the reference's: `a.swift:4`, both ways round.
        let wrapping = CharacterSet(charactersIn: "`'\"()[]<>{}*")
        var previous = ""
        while previous != word {
            previous = word
            word = word.trimmingCharacters(in: wrapping)
            while let last = word.last, ".,;!?".contains(last) { word.removeLast() }
        }
        if word.hasPrefix("./") { word.removeFirst(2) }
        guard !word.isEmpty, word.count <= 400, !word.contains("://"), !word.hasPrefix("/"), !word.hasPrefix("~") else { return nil }
        var parts = word.split(separator: ":", omittingEmptySubsequences: false).map(String.init)
        let path = parts.removeFirst()
        var reference = NoteCodeReference(path: path)
        if let first = parts.first {
            let range = first.split(separator: "-", omittingEmptySubsequences: false)
            guard let line = Int(range[0]), line > 0, range.count <= 2 else { return nil }
            reference.line = line
            if range.count == 2 {
                guard let end = Int(range[1]), end >= line else { return nil }
                reference.endLine = end
            }
            if parts.count >= 2 {
                guard parts.count == 2, reference.endLine == nil, let column = Int(parts[1]), column > 0 else { return nil }
                reference.column = column
            }
        }
        let components = path.split(separator: "/", omittingEmptySubsequences: false)
        guard components.allSatisfy({ !$0.isEmpty && $0 != ".." && $0 != "." }) else { return nil }
        guard components.allSatisfy({ $0.allSatisfy(isPathCharacter) }) else { return nil }
        // An extension: letters or digits after the last dot of the name, not the whole name.
        let name = components.last ?? ""
        guard let dot = name.lastIndex(of: "."), dot != name.startIndex else { return nil }
        let ext = name[name.index(after: dot)...]
        guard !ext.isEmpty, ext.count <= 12, ext.allSatisfy({ $0.isLetter || $0.isNumber }), ext.contains(where: \.isLetter) else { return nil }
        guard components.count > 1 || reference.line != nil else { return nil }
        return reference
    }

    private static func isPathCharacter(_ character: Character) -> Bool {
        character.isLetter || character.isNumber || "_-.@+".contains(character)
    }

    /// The reference the UTF-16 `offset` of `line` is in: the run of
    /// non-blank characters around it, read by `parse`.
    package static func at(_ offset: Int, in line: String) -> NoteCodeReference? {
        let text = line as NSString
        guard offset >= 0, offset < text.length else { return nil }
        let blanks = CharacterSet.whitespacesAndNewlines
        func isBlank(_ index: Int) -> Bool {
            guard let scalar = Unicode.Scalar(text.character(at: index)) else { return false }
            return blanks.contains(scalar)
        }
        guard !isBlank(offset) else { return nil }
        var start = offset
        while start > 0, !isBlank(start - 1) { start -= 1 }
        var end = offset
        while end < text.length, !isBlank(end) { end += 1 }
        var word = text.substring(with: NSRange(location: start, length: end - start))
        // A Markdown link's text or target: the reference is whichever part holds it.
        if word.contains("](") { word = word.components(separatedBy: "](").last ?? word }
        return parse(word)
    }

    /// The file it names in `root`, when it is there and inside — a
    /// symbolic link leading out of the checkout is not followed out.
    package func resolve(in root: URL) -> URL? {
        let base = root.standardizedFileURL.resolvingSymlinksInPath()
        let url = base.appendingPathComponent(path).standardizedFileURL
        let real = url.resolvingSymlinksInPath()
        guard real.path.hasPrefix(base.path + "/") else { return nil }
        var isFolder: ObjCBool = false
        guard FileManager.default.fileExists(atPath: real.path, isDirectory: &isFolder), !isFolder.boolValue else { return nil }
        return url
    }

    /// The checkout a note's references are read against: its `checkout:`
    /// property (a branch note's, `~` expanded) when that is one of the
    /// app's own checkouts, `known` — the windows' worktrees. A note is
    /// anyone's text (synced, an agent's): its property never makes a
    /// folder elsewhere on the Mac readable through a hover. Pure.
    package static func checkout(fromProperty value: String?, known: [URL]) -> URL? {
        guard let value = value?.trimmingCharacters(in: .whitespaces), !value.isEmpty else { return nil }
        let path = (value as NSString).expandingTildeInPath
        guard path.hasPrefix("/") else { return nil }
        func key(_ url: URL) -> String {
            let path = url.standardizedFileURL.path
            return path.count > 1 && path.hasSuffix("/") ? String(path.dropLast()) : path
        }
        let wanted = key(URL(fileURLWithPath: path, isDirectory: true))
        return known.first { key($0) == wanted }
    }

    /// A file's text for a hover's glance — nil unless it is a regular
    /// file (no pipe, socket or device), here rather than an iCloud
    /// placeholder, at most `limit` bytes and UTF-8. Blocking: read it off
    /// the main thread.
    package static func glanceText(_ url: URL, limit: Int = 2_000_000) -> String? {
        let keys: Set<URLResourceKey> = [.isRegularFileKey, .fileSizeKey, .isUbiquitousItemKey, .ubiquitousItemDownloadingStatusKey]
        guard let values = try? url.resourceValues(forKeys: keys), values.isRegularFile == true, let size = values.fileSize, size <= limit else {
            return nil
        }
        if values.isUbiquitousItem == true, values.ubiquitousItemDownloadingStatus != .current { return nil }
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        guard let data = try? handle.read(upToCount: limit), data.count <= limit else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// Copy Link for Notes: `file`'s place relative to `root` (a file
    /// outside it keeps its full path), the selection's lines — one line,
    /// or a range — in backticks, as a note's code is written.
    package static func link(file: URL, root: URL?, lines: ClosedRange<Int>?) -> String {
        let path = relativePath(of: file, in: root) ?? (file.path as NSString).abbreviatingWithTildeInPath
        let reference = NoteCodeReference(path: path, line: lines?.lowerBound, endLine: lines.flatMap { $0.count > 1 ? $0.upperBound : nil })
        return "`" + reference.text + "`"
    }

    /// `file`'s path under `root`, or nil when it isn't under it.
    package static func relativePath(of file: URL, in root: URL?) -> String? {
        guard let root else { return nil }
        let base = root.standardizedFileURL.resolvingSymlinksInPath().path
        let path = file.standardizedFileURL.resolvingSymlinksInPath().path
        guard path.hasPrefix(base + "/") else { return nil }
        return String(path.dropFirst(base.count + 1))
    }

    /// Lines `around` the reference's line of `text`, numbered — a hover's
    /// glimpse of the code; the file's first lines without a line.
    package static func excerpt(of text: String, line: Int?, endLine: Int? = nil, around: Int = 3, limit: Int = 14) -> String {
        let lines = text.components(separatedBy: "\n")
        guard !lines.isEmpty else { return "" }
        let first: Int
        let last: Int
        if let line {
            let target = min(max(line, 1), lines.count)
            first = max(1, target - around)
            last = min(lines.count, max(endLine ?? target, target) + around, first + limit - 1)
        } else {
            first = 1
            last = min(lines.count, limit)
        }
        let width = String(last).count
        return (first...last).map { number in
            let shown = String(number)
            let pad = String(repeating: " ", count: max(0, width - shown.count))
            let text = lines[number - 1]
            return pad + shown + "  " + (text.count > 200 ? String(text.prefix(200)) + "…" : text)
        }.joined(separator: "\n")
    }
}
