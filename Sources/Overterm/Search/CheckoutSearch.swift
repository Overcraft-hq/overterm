import Foundation

/// A line in a file that matched a content search.
package struct ContentMatch: Hashable, Sendable {
    package let path: String
    package let line: Int
    package let text: String

    package init(path: String, line: Int, text: String) {
        self.path = path
        self.line = line
        self.text = text
    }
}

/// Searches a checkout: file names (fuzzy) and file contents (git grep).
/// Both respect .gitignore — node_modules and build output never show up —
/// and include untracked files.
package enum CheckoutSearch {
    /// Tracked plus untracked-but-not-ignored files, relative to `root`.
    package static func files(in root: URL) async -> [String] {
        if case .files(let files) = await listing(in: root) { return files }
        return []
    }

    /// What git said of a checkout's files (EDIT-U6): the files — none in
    /// an empty checkout —, not a checkout, or git failed otherwise (a
    /// timeout, a broken repository).
    package enum Listing: Equatable, Sendable {
        case files([String])
        case notACheckout
        case failed
    }

    /// `files`', telling a folder that is no checkout from a git that
    /// failed in one.
    package static func listing(in root: URL) async -> Listing {
        do {
            let output = try await Git.run(["ls-files", "-z", "--cached", "--others", "--exclude-standard"], in: root)
            return .files(Array(Set(output.split(separator: "\0").map(String.init))).sorted())
        } catch {
            // Git's "not a git repository", as the changes pane tells it.
            return DiffModel.isNotARepository(error) ? .notACheckout : .failed
        }
    }

    /// How far ⌘F reads a checkout: All a few of each, the Files scope
    /// wider, as the Notes scope reads its vault (EDIT-U5).
    package struct Limits: Equatable, Sendable {
        /// File names ranked.
        package let names: Int
        /// Lines a file.
        package let perFile: Int
        /// Lines in all.
        package let lines: Int
        /// git grep's output before it is stopped.
        package let output: Int

        package init(names: Int, perFile: Int, lines: Int, output: Int) {
            self.names = names
            self.perFile = perFile
            self.lines = lines
            self.output = output
        }

        package static let all = Limits(names: 12, perFile: 3, lines: 50, output: CheckoutSearch.grepOutputLimit)
        package static let wide = Limits(names: 100, perFile: 10, lines: 300, output: 4 * CheckoutSearch.grepOutputLimit)
    }

    /// What a search kept, and whether there was more than that.
    package struct Found<Item: Equatable & Sendable>: Equatable, Sendable {
        package let items: [Item]
        /// Cut at a limit: more matched than `items` (EDIT-U5).
        package let cut: Bool
        /// The search itself failed: `items` is empty for that, not
        /// because nothing matched.
        package let failed: Bool
        /// git refused the pattern — a regular expression it can't read —
        /// in its words (EDIT-G5); `failed` is set too.
        package let refused: String?

        package init(_ items: [Item], cut: Bool, failed: Bool = false, refused: String? = nil) {
            self.items = items
            self.cut = cut
            self.failed = failed
            self.refused = refused
        }

        package static var failure: Found { Found([], cut: false, failed: true) }

        package static var nothing: Found { Found([], cut: false) }
    }

    /// Best name matches for `query`: the file name counts more than the
    /// folders above it.
    package static func rank(_ files: [String], query: String, limit: Int = 12, recent: [String] = []) -> [String] {
        ranked(files, query: query, limit: limit, recent: recent).items
    }

    /// `rank`'s, saying whether more names matched than `limit`. Equal
    /// scores go by `recent` (most recent first, EDIT-N3), then by the
    /// files' own order. Pure.
    package static func ranked(_ files: [String], query: String, limit: Int, recent: [String] = []) -> Found<String> {
        guard !query.isEmpty else { return .nothing }
        var recency: [String: Int] = [:]
        for (index, path) in recent.enumerated() where recency[path] == nil { recency[path] = index }
        let scored =
            files
            .enumerated()
            .compactMap { offset, path -> (path: String, score: Int, recency: Int, offset: Int)? in
                let name = (path as NSString).lastPathComponent
                let byName = FuzzyMatch.score(query, in: name).map { $0 + 1_000_000 }
                let byPath = FuzzyMatch.score(query, in: path)
                guard let best = [byName, byPath].compactMap({ $0 }).max() else { return nil }
                return (path, best, recency[path] ?? Int.max, offset)
            }
            .sorted { a, b in
                if a.score != b.score { return a.score > b.score }
                if a.recency != b.recency { return a.recency < b.recency }
                return a.offset < b.offset
            }
        return Found(scored.prefix(limit).map(\.path), cut: scored.count > limit)
    }

    /// How a content search reads its query (EDIT-G5): literal and
    /// case-insensitive unless switched — Match Case, Whole Word, Regular
    /// Expression (git grep's extended ones, `-E`).
    package struct Options: Equatable, Sendable {
        package var matchCase: Bool
        package var wholeWord: Bool
        package var regex: Bool

        package init(matchCase: Bool = false, wholeWord: Bool = false, regex: Bool = false) {
            self.matchCase = matchCase
            self.wholeWord = wholeWord
            self.regex = regex
        }
    }

    /// git grep's arguments for `query`: -z, NUL between path, line and
    /// text, so any file name survives; -F or -E; -i unless Match Case; -w
    /// for Whole Word; a line more a file than kept, to tell it was cut.
    /// The query after -e, never read as an option. Pure.
    package static func grepArguments(_ query: String, options: Options = Options(), perFile: Int) -> [String] {
        var arguments = ["grep", "-z", "-n", "-I", options.regex ? "-E" : "-F"]
        if !options.matchCase { arguments.append("-i") }
        if options.wholeWord { arguments.append("-w") }
        return arguments + ["--no-color", "--untracked", "--max-count=\(perFile + 1)", "-e", query]
    }

    /// What git said of a regular expression it couldn't read — `fatal:
    /// -e option, 'a(': parentheses not balanced`, the pattern's origin
    /// first: `-e option` for one passed with `-e`, as ours is, `command
    /// line` for one without — as the line under the chips; nil when its
    /// error was something else. Pure.
    package static func regexRefusal(stderr: String) -> String? {
        let origins = ["fatal: -e option,", "fatal: command line,"]
        guard let line = stderr.split(separator: "\n").first(where: { line in origins.contains { line.hasPrefix($0) } }) else { return nil }
        guard let quote = line.range(of: "': ", options: .backwards) else { return "Not a regular expression git can read" }
        let reason = line[quote.upperBound...].trimmingCharacters(in: .whitespaces)
        return reason.isEmpty ? "Not a regular expression git can read" : "Not a regular expression git can read: \(reason)"
    }

    /// Lines containing `query` (literal, case-insensitive), a few per file.
    /// git grep has no overall limit: a two-letter query in a big repo
    /// printed a few lines of nearly every file (~0.8 s, megabytes) to show
    /// 50. Past this much output it is stopped.
    package static let grepOutputLimit = 256 * 1024

    package static func grep(_ query: String, in root: URL, perFile: Int = 3, limit: Int = 50) async -> [ContentMatch] {
        await search(query, in: root, limits: Limits(names: 0, perFile: perFile, lines: limit, output: grepOutputLimit)).items
    }

    /// `grep`'s, saying whether it was cut: git is asked for a line more a
    /// file than is kept, so a file with more says so; else the overall
    /// limit, or git's output stopped.
    package static func search(_ query: String, in root: URL, limits: Limits, options: Options = Options()) async -> Found<ContentMatch> {
        guard query.count >= 2 else { return .nothing }
        // Exit 1 means no matches, any other exit a failure. Cancelling the
        // task stops git.
        var output: String
        do {
            output = try await Git.run(
                grepArguments(query, options: options, perFile: limits.perFile), in: root, success: [0, 1], outputLimit: limits.output)
        } catch is CancellationError {
            return .nothing
        } catch let error as GitError where options.regex {
            return Found([], cut: false, failed: true, refused: regexRefusal(stderr: error.stderr))
        } catch {
            return .failure
        }
        // Stopped mid-line: the last record may be cut.
        let stopped = output.utf8.count >= limits.output
        if stopped, let end = output.lastIndex(of: "\n") { output = String(output[...end]) }
        return collect(parse(grep: output), perFile: limits.perFile, limit: limits.lines, stopped: stopped)
    }

    /// At most `perFile` lines a file and `limit` in all, in git's order;
    /// cut when a file had more, more were left over, or git was stopped.
    /// Pure.
    package static func collect(_ matches: [ContentMatch], perFile: Int, limit: Int, stopped: Bool) -> Found<ContentMatch> {
        var kept: [ContentMatch] = []
        var perPath: [String: Int] = [:]
        var cut = stopped
        for match in matches {
            let count = perPath[match.path, default: 0] + 1
            perPath[match.path] = count
            guard count <= perFile else {
                cut = true
                continue
            }
            guard kept.count < limit else {
                cut = true
                break
            }
            kept.append(match)
        }
        return Found(kept, cut: cut)
    }

    /// `git grep -z -n` output: path NUL line NUL text NEWLINE.
    package static func parse(grep output: String) -> [ContentMatch] {
        // Split on each \n as a scalar: a file with Windows' line endings has
        // \r\n, one Character, which a split on "\n" never meets — every
        // line of it was joined into the first match's text.
        output.unicodeScalars.split(separator: "\n").compactMap { scalars in
            let record = String(String.UnicodeScalarView(scalars))
            let parts = record.split(separator: "\0", maxSplits: 2, omittingEmptySubsequences: false)
            guard parts.count == 3, let line = Int(parts[1]) else { return nil }
            var text = parts[2]
            while text.hasSuffix("\r") { text = text.dropLast() }
            return ContentMatch(path: String(parts[0]), line: line, text: text.trimmingCharacters(in: .whitespaces))
        }
    }
}

/// What Go to File (⌘P) was asked: a name to rank, and the line (and
/// column) after a colon — `main.swift:12`, `main.swift:12:4`. Pure.
package struct GoToFileQuery: Equatable {
    package let name: String
    package let line: Int?
    package let column: Int?

    package init(name: String, line: Int? = nil, column: Int? = nil) {
        self.name = name
        self.line = line
        self.column = column
    }

    package init(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        var parts = trimmed.split(separator: ":", omittingEmptySubsequences: false).map(String.init)
        var numbers: [Int] = []
        // Up to two numbers off the end, line then column; a colon in a
        // name (rare, but legal) stays in it.
        while parts.count > 1, numbers.count < 2, let last = parts.last {
            if last.isEmpty, numbers.isEmpty {
                // `name:` while the line is being typed.
                parts.removeLast()
                continue
            }
            guard let number = Int(last.trimmingCharacters(in: .whitespaces)), number >= 0 else { break }
            numbers.insert(number, at: 0)
            parts.removeLast()
        }
        name = parts.joined(separator: ":").trimmingCharacters(in: .whitespaces)
        line = numbers.first.map { max(1, $0) }
        column = numbers.count > 1 ? max(1, numbers[1]) : nil
    }

    /// The picker's rows for this query: ranked by `CheckoutSearch.rank`,
    /// equal scores by `recent`; with no name yet, the files used last
    /// (`recent`, most recent first — EDIT-N3), then the rest in order.
    package func ranked(_ files: [String], recent: [String] = [], limit: Int = 50) -> [String] {
        guard name.isEmpty else { return CheckoutSearch.rank(files, query: name, limit: limit, recent: recent) }
        var rows = Array(recent.prefix(limit))
        var seen = Set(rows)
        for file in files where rows.count < limit && seen.insert(file).inserted { rows.append(file) }
        return rows
    }
}
