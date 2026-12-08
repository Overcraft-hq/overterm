import Foundation

/// One snippet of a repository's own file (EDIT-N6), as the file says it.
package struct RepoSnippet: Equatable, Sendable {
    package var name: String
    /// The command, with the same `{{name}}` placeholders as the global
    /// snippets (and `{{file}}`, `{{line}}`, `{{selection}}` for Run…).
    package var command: String
    package var description: String?
    /// What it is listed under; nil, under none.
    package var group: String?

    package init(name: String, command: String, description: String? = nil, group: String? = nil) {
        self.name = name
        self.command = command
        self.description = description?.nilIfBlank
        self.group = group?.nilIfBlank
    }
}

/// A repository's snippets (EDIT-N6): `.overterm/snippets.json` at the
/// checkout's root, committed and shared by the team. Strict JSON, one
/// object:
///
///     {
///       "snippets": [
///         { "name": "Test one file", "command": "swift test --filter {{test}}",
///           "description": "Runs a single test case", "group": "Tests" }
///       ]
///     }
///
/// `name` and `command` are required; `description` and `group` are not;
/// any other key is ignored. The order is the file's. Pure, but for
/// `read` and `add`, which touch that one file and nothing else.
package enum RepoSnippetFile {
    /// Where the file is, relative to the checkout's root.
    package static let folderName = ".overterm"
    package static let fileName = "snippets.json"
    package static let relativePath = "\(folderName)/\(fileName)"
    /// Larger than this is not read: a list of commands is never this big.
    package static let maxBytes = 256 * 1024

    package static func url(in root: URL) -> URL {
        root.appendingPathComponent(folderName, isDirectory: true).appendingPathComponent(fileName)
    }

    /// What reading the file gave.
    package struct Contents: Equatable, Sendable {
        package var snippets: [RepoSnippet]
        /// Entries left out, each said in a sentence ("Snippet 3 has no
        /// command: left out."). The rest are listed.
        package var skipped: [String]

        package init(snippets: [RepoSnippet] = [], skipped: [String] = []) {
            self.snippets = snippets
            self.skipped = skipped
        }
    }

    /// Why the file can't be listed: its JSON's error, at a line and a
    /// column when the parser gave a place.
    package struct Problem: Error, Equatable, Sendable {
        package var message: String
        package var line: Int?
        package var column: Int?

        package init(message: String, line: Int? = nil, column: Int? = nil) {
            self.message = message
            self.line = line
            self.column = column
        }

        /// "Line 3, column 19: Badly formed object."
        package var text: String {
            guard let line else { return message }
            return "Line \(line)\(column.map { ", column \($0)" } ?? ""): \(message)"
        }
    }

    // MARK: Reading

    /// The file's snippets, or why it can't be listed. A blank file is an
    /// empty list; an entry that isn't a snippet is left out and said.
    package static func parse(_ data: Data) -> Result<Contents, Problem> {
        let text = String(decoding: data, as: UTF8.self)
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return .success(Contents()) }
        let value: Any
        do {
            value = try JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
        } catch {
            return .failure(problem(from: error as NSError, in: data))
        }
        guard let object = value as? [String: Any] else {
            return .failure(Problem(message: "The file must hold one object: { \"snippets\": [ … ] }."))
        }
        guard let list = object["snippets"] else { return .success(Contents()) }
        guard let entries = list as? [Any] else {
            return .failure(Problem(message: "\"snippets\" must be a list: [ … ]."))
        }
        var contents = Contents()
        for (index, entry) in entries.enumerated() {
            let number = index + 1
            guard let fields = entry as? [String: Any] else {
                contents.skipped.append("Snippet \(number) isn't an object: left out.")
                continue
            }
            guard let name = (fields["name"] as? String)?.nilIfBlank else {
                contents.skipped.append("Snippet \(number) has no name: left out.")
                continue
            }
            guard let command = (fields["command"] as? String)?.nilIfBlank else {
                contents.skipped.append("Snippet \(number) (“\(name)”) has no command: left out.")
                continue
            }
            contents.snippets.append(
                RepoSnippet(name: name, command: command, description: fields["description"] as? String, group: fields["group"] as? String))
        }
        return .success(contents)
    }

    /// The parser's error, its byte offset turned into a 1-based line and
    /// column (in characters), its own "around line …" left out.
    static func problem(from error: NSError, in data: Data) -> Problem {
        var message = (error.userInfo[NSDebugDescriptionErrorKey] as? String) ?? error.localizedDescription
        if let range = message.range(of: #"\s*around line \d+, column \d+"#, options: .regularExpression) {
            message.removeSubrange(range)
        }
        message = message.trimmingCharacters(in: .whitespaces)
        if !message.hasSuffix(".") { message += "." }
        guard let offset = error.userInfo["NSJSONSerializationErrorIndex"] as? Int, offset >= 0 else { return Problem(message: message) }
        let (line, column) = place(ofByte: min(offset, data.count), in: data)
        return Problem(message: message, line: line, column: column)
    }

    /// The 1-based line and column of a byte offset. Pure.
    package static func place(ofByte offset: Int, in data: Data) -> (line: Int, column: Int) {
        let before = data.prefix(offset)
        let line = before.reduce(1) { $1 == UInt8(ascii: "\n") ? $0 + 1 : $0 }
        let lineStart = before.lastIndex(of: UInt8(ascii: "\n")).map { $0 + 1 } ?? before.startIndex
        let column = String(decoding: before[lineStart...], as: UTF8.self).count + 1
        return (line, column)
    }

    /// The snippets in the file's order, under their groups: those with no
    /// group first, then each group where it first appears. Pure.
    package static func grouped(_ snippets: [RepoSnippet]) -> [(group: String?, snippets: [RepoSnippet])] {
        grouped(snippets, by: \.group)
    }

    /// The same rule over anything that has a group.
    package static func grouped<T>(_ items: [T], by group: (T) -> String?) -> [(group: String?, snippets: [T])] {
        var order: [String?] = []
        var members: [String?: [T]] = [:]
        for item in items {
            let key = group(item)
            if members[key] == nil { order.append(key) }
            members[key, default: []].append(item)
        }
        if let none = order.firstIndex(where: { $0 == nil }), none > 0 { order.insert(order.remove(at: none), at: 0) }
        return order.map { ($0, members[$0] ?? []) }
    }

    /// What the file at `root` holds, as `read` found it.
    package enum Read: Equatable, Sendable {
        case missing
        case contents(Contents)
        case broken(Problem)
        /// There, but not read: a link, not a plain file, too large.
        case refused(String)
    }

    /// The file's bytes: nil when there is none. Opened without following a
    /// link, and never past `maxBytes`. Throws a sentence when it is there
    /// but won't be read.
    package static func bytes(in root: URL) throws(Problem) -> Data? {
        let folder = root.appendingPathComponent(folderName, isDirectory: true)
        var folderInfo = stat()
        if lstat(folder.path, &folderInfo) != 0 { return nil }
        guard (folderInfo.st_mode & S_IFMT) == S_IFDIR else {
            throw Problem(message: "\(folderName) is a link or not a folder: it isn't read.")
        }
        let fd = open(url(in: root).path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
        guard fd >= 0 else {
            if errno == ENOENT { return nil }
            if errno == ELOOP { throw Problem(message: "\(relativePath) is a link: it isn't read.") }
            throw Problem(message: "\(relativePath) can't be read (\(String(cString: strerror(errno)))).")
        }
        defer { close(fd) }
        var info = stat()
        guard fstat(fd, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG else {
            throw Problem(message: "\(relativePath) isn't a plain file: it isn't read.")
        }
        guard info.st_size <= maxBytes else {
            throw Problem(message: "\(relativePath) is larger than \(maxBytes / 1024) KB: it isn't read.")
        }
        var data = Data(count: Int(info.st_size))
        let count = data.withUnsafeMutableBytes { buffer in buffer.baseAddress.map { Darwin.read(fd, $0, buffer.count) } ?? 0 }
        guard count >= 0 else { throw Problem(message: "\(relativePath) can't be read.") }
        return data.prefix(count)
    }

    /// The checkout's file, read once.
    package static func read(in root: URL) -> Read {
        do {
            guard let data = try bytes(in: root) else { return .missing }
            switch parse(data) {
            case .success(let contents): return .contents(contents)
            case .failure(let problem): return .broken(problem)
            }
        } catch {
            return .refused(error.message)
        }
    }

    // MARK: Writing

    /// `snippet` added at the end of the file's list, every other byte of
    /// `text` kept: the team's indentation, key order and entries stay as
    /// they were, so the commit's diff is the new entry alone. A blank text
    /// is a new file. Nil when `text` isn't a file `parse` reads, or the
    /// result wouldn't read back as the same list plus this one. Pure.
    package static func adding(_ snippet: RepoSnippet, to text: String) -> String? {
        let newline = text.contains("\r\n") ? "\r\n" : "\n"
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return newFile([snippet]) }
        guard case .success(let before) = parse(Data(text.utf8)) else { return nil }
        let bytes = Array(text.utf8)
        var scan = JSONScan(bytes: bytes)
        let start = scan.skipSpace(0)
        guard start < bytes.count, bytes[start] == UInt8(ascii: "{"), let objectEnd = scan.matching(start) else { return nil }
        // The members: where "snippets" is, and the first member's indent.
        var list: (key: Int, open: Int)?
        var firstMember: Int?
        var at = scan.skipSpace(start + 1)
        while at < objectEnd, bytes[at] == UInt8(ascii: "\"") {
            firstMember = firstMember ?? at
            guard let keyEnd = scan.stringEnd(at) else { return nil }
            let key = (try? JSONSerialization.jsonObject(with: Data(bytes[at..<keyEnd]), options: .fragmentsAllowed)) as? String
            let colon = scan.skipSpace(keyEnd)
            guard colon < objectEnd, bytes[colon] == UInt8(ascii: ":") else { return nil }
            let value = scan.skipSpace(colon + 1)
            guard let valueEnd = scan.valueEnd(value) else { return nil }
            if key == "snippets" { list = (at, value) }
            at = scan.skipSpace(valueEnd)
            if at < objectEnd, bytes[at] == UInt8(ascii: ",") { at = scan.skipSpace(at + 1) }
        }
        var result: [UInt8]
        if let list {
            guard bytes[list.open] == UInt8(ascii: "["), let close = scan.matching(list.open) else { return nil }
            let keyIndent = indent(ofLineAt: list.key, in: bytes)
            let last = lastContent(before: close, in: bytes)
            if last == list.open {
                // An empty list: the entry on lines of its own.
                let itemIndent = keyIndent + unit(keyIndent)
                let inserted = newline + entry(snippet, indent: itemIndent, newline: newline) + newline + keyIndent
                result = Array(bytes[..<(list.open + 1)]) + Array(inserted.utf8) + Array(bytes[close...])
            } else {
                let first = scan.skipSpace(list.open + 1)
                let itemIndent =
                    bytes[(list.open + 1)..<first].contains(UInt8(ascii: "\n"))
                    ? indent(ofLineAt: first, in: bytes) : keyIndent + unit(keyIndent)
                let inserted = "," + newline + entry(snippet, indent: itemIndent, newline: newline)
                result = Array(bytes[...last]) + Array(inserted.utf8) + Array(bytes[(last + 1)...])
            }
        } else {
            // No list yet: a "snippets" member, last in the object.
            let memberIndent = firstMember.map { indent(ofLineAt: $0, in: bytes) }.flatMap { $0.isEmpty ? nil : $0 } ?? "  "
            let member =
                memberIndent + "\"snippets\": [" + newline + entry(snippet, indent: memberIndent + unit(memberIndent), newline: newline)
                + newline + memberIndent + "]"
            let last = lastContent(before: objectEnd, in: bytes)
            if last == start {
                result = Array(bytes[...start]) + Array((newline + member + newline).utf8) + Array(bytes[objectEnd...])
            } else {
                result = Array(bytes[...last]) + Array(("," + newline + member).utf8) + Array(bytes[(last + 1)...])
            }
        }
        let written = String(decoding: result, as: UTF8.self)
        // Read back: the same list, and this one last.
        guard case .success(let after) = parse(Data(written.utf8)), after.snippets == before.snippets + [snippet] else { return nil }
        return written
    }

    /// A new file holding `snippets`, keys in a fixed order: name,
    /// command, description, group.
    package static func newFile(_ snippets: [RepoSnippet]) -> String {
        let entries = snippets.map { entry($0, indent: "    ", newline: "\n") }.joined(separator: ",\n")
        return "{\n  \"snippets\": [\n" + entries + "\n  ]\n}\n"
    }

    private static func entry(_ snippet: RepoSnippet, indent: String, newline: String) -> String {
        let inner = indent + unit(indent)
        var fields = [("name", snippet.name), ("command", snippet.command)]
        if let description = snippet.description { fields.append(("description", description)) }
        if let group = snippet.group { fields.append(("group", group)) }
        let lines = fields.map { inner + quoted($0.0) + ": " + quoted($0.1) }.joined(separator: "," + newline)
        return indent + "{" + newline + lines + newline + indent + "}"
    }

    private static func quoted(_ string: String) -> String {
        let data = (try? JSONSerialization.data(withJSONObject: string, options: [.fragmentsAllowed, .withoutEscapingSlashes])) ?? Data()
        return String(decoding: data, as: UTF8.self)
    }

    /// One more level after `indent`: a tab where the file indents with tabs.
    private static func unit(_ indent: String) -> String { indent.contains("\t") ? "\t" : "  " }

    private static func indent(ofLineAt index: Int, in bytes: [UInt8]) -> String {
        var start = index
        while start > 0, bytes[start - 1] != UInt8(ascii: "\n") { start -= 1 }
        var end = start
        while end < bytes.count, bytes[end] == UInt8(ascii: " ") || bytes[end] == UInt8(ascii: "\t") { end += 1 }
        return String(decoding: bytes[start..<end], as: UTF8.self)
    }

    private static func lastContent(before index: Int, in bytes: [UInt8]) -> Int {
        var at = index - 1
        while at > 0, JSONScan.isSpace(bytes[at]) { at -= 1 }
        return at
    }

    /// Why `add` wrote nothing.
    package enum WriteError: Error, Equatable {
        /// The file doesn't read as JSON: fixed by hand first.
        case broken(Problem)
        /// The folder or the file isn't one Overterm writes: a link, not a
        /// plain file, outside the checkout, too large.
        case refused(String)
        /// The same name and command are there already.
        case alreadyThere
        case failed(String)

        package var sentence: String {
            switch self {
            case .broken(let problem): "\(relativePath) doesn't read as JSON — \(problem.text) Fix it first; nothing was written."
            case .refused(let why): "\(why) Nothing was written."
            case .alreadyThere: "A snippet of that name and command is in \(relativePath) already."
            case .failed(let why): "\(relativePath) couldn't be written: \(why)"
            }
        }
    }

    /// Adds `snippet` to the checkout's file, which is made — and its
    /// folder — when there is none. Only that one file is ever written: the
    /// folder and the file must be a plain folder and a plain file inside
    /// `root` (never a link), and the new text goes to a temporary file
    /// beside it, renamed over it. Only after the person was asked.
    package static func add(_ snippet: RepoSnippet, in root: URL) -> Result<Void, WriteError> {
        let folder = root.appendingPathComponent(folderName, isDirectory: true)
        let target = url(in: root)
        let existing: Data?
        do {
            existing = try bytes(in: root)
        } catch {
            return .failure(.refused(error.message))
        }
        let text = existing.map { String(decoding: $0, as: UTF8.self) } ?? ""
        if let existing {
            switch parse(existing) {
            case .failure(let problem): return .failure(.broken(problem))
            case .success(let contents):
                if contents.snippets.contains(where: { $0.name == snippet.name && $0.command == snippet.command }) {
                    return .failure(.alreadyThere)
                }
            }
        }
        guard let written = adding(snippet, to: text) else {
            return .failure(.refused("\(relativePath) isn't laid out as one object with a \"snippets\" list."))
        }
        var info = stat()
        if lstat(folder.path, &info) != 0 {
            guard mkdir(folder.path, 0o755) == 0 else { return .failure(.failed(String(cString: strerror(errno)))) }
        } else if (info.st_mode & S_IFMT) != S_IFDIR {
            return .failure(.refused("\(folderName) is a link or not a folder."))
        }
        // The folder is the checkout's own, not one a link elsewhere names.
        let realRoot = URL(fileURLWithPath: root.path).resolvingSymlinksInPath().standardizedFileURL.path
        let realFolder = URL(fileURLWithPath: folder.path).resolvingSymlinksInPath().standardizedFileURL.path
        guard realFolder == realRoot + "/" + folderName else { return .failure(.refused("\(folderName) isn't inside the checkout.")) }
        var mode: mode_t = 0o644
        if existing != nil, lstat(target.path, &info) == 0 { mode = info.st_mode & 0o777 }
        let temporary = folder.appendingPathComponent(".\(fileName).\(getpid()).\(UInt32.random(in: 0...UInt32.max)).tmp")
        let fd = open(temporary.path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, mode)
        guard fd >= 0 else { return .failure(.failed(String(cString: strerror(errno)))) }
        let payload = Array(written.utf8)
        let count = payload.withUnsafeBytes { Darwin.write(fd, $0.baseAddress, $0.count) }
        fchmod(fd, mode)
        let synced = fsync(fd) == 0
        close(fd)
        guard count == payload.count, synced else {
            unlink(temporary.path)
            return .failure(.failed("the new text couldn't be written."))
        }
        guard rename(temporary.path, target.path) == 0 else {
            let why = String(cString: strerror(errno))
            unlink(temporary.path)
            return .failure(.failed(why))
        }
        return .success(())
    }
}

/// Just enough of a JSON scanner to find a value's end in text `parse`
/// has already read: strings skipped with their escapes, brackets matched.
private struct JSONScan {
    let bytes: [UInt8]

    static func isSpace(_ byte: UInt8) -> Bool {
        byte == UInt8(ascii: " ") || byte == UInt8(ascii: "\n") || byte == UInt8(ascii: "\r") || byte == UInt8(ascii: "\t")
    }

    func skipSpace(_ index: Int) -> Int {
        var at = index
        while at < bytes.count, Self.isSpace(bytes[at]) { at += 1 }
        return at
    }

    /// Past a string's closing quote; `index` at its opening one.
    func stringEnd(_ index: Int) -> Int? {
        var at = index + 1
        while at < bytes.count {
            if bytes[at] == UInt8(ascii: "\\") {
                at += 2
                continue
            }
            if bytes[at] == UInt8(ascii: "\"") { return at + 1 }
            at += 1
        }
        return nil
    }

    /// The bracket closing the one at `index`.
    func matching(_ index: Int) -> Int? {
        var depth = 0
        var at = index
        while at < bytes.count {
            switch bytes[at] {
            case UInt8(ascii: "\""):
                guard let end = stringEnd(at) else { return nil }
                at = end
                continue
            case UInt8(ascii: "{"), UInt8(ascii: "["): depth += 1
            case UInt8(ascii: "}"), UInt8(ascii: "]"):
                depth -= 1
                if depth == 0 { return at }
            default: break
            }
            at += 1
        }
        return nil
    }

    /// Past the value starting at `index`.
    func valueEnd(_ index: Int) -> Int? {
        guard index < bytes.count else { return nil }
        switch bytes[index] {
        case UInt8(ascii: "\""): return stringEnd(index)
        case UInt8(ascii: "{"), UInt8(ascii: "["): return matching(index).map { $0 + 1 }
        default:
            var at = index
            while at < bytes.count, !Self.isSpace(bytes[at]), ![UInt8(ascii: ","), UInt8(ascii: "}"), UInt8(ascii: "]")].contains(bytes[at]) {
                at += 1
            }
            return at
        }
    }
}

extension String {
    fileprivate var nilIfBlank: String? {
        let trimmed = trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : self
    }
}
