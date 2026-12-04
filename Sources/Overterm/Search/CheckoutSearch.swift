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

        package init(_ items: [Item], cut: Bool, failed: Bool = false) {
            self.items = items
            self.cut = cut
            self.failed = failed
        }

        package static var failure: Found { Found([], cut: false, failed: true) }

        package static var nothing: Found { Found([], cut: false) }
    }

    /// Best name matches for `query`: the file name counts more than the
    /// folders above it.
    package static func rank(_ files: [String], query: String, limit: Int = 12) -> [String] {
        ranked(files, query: query, limit: limit).items
    }

    /// `rank`'s, saying whether more names matched than `limit`. Pure.
    package static func ranked(_ files: [String], query: String, limit: Int) -> Found<String> {
        guard !query.isEmpty else { return .nothing }
        let scored =
            files
            .compactMap { path -> (String, Int)? in
                let name = (path as NSString).lastPathComponent
                let byName = FuzzyMatch.score(query, in: name).map { $0 + 1_000_000 }
                let byPath = FuzzyMatch.score(query, in: path)
                guard let best = [byName, byPath].compactMap({ $0 }).max() else { return nil }
                return (path, best)
            }
            .sorted { $0.1 > $1.1 }
        return Found(scored.prefix(limit).map(\.0), cut: scored.count > limit)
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
    package static func search(_ query: String, in root: URL, limits: Limits) async -> Found<ContentMatch> {
        guard query.count >= 2 else { return .nothing }
        // -z: NUL between path, line and text, so any file name survives;
        // exit 1 means no matches, any other exit a failure. Cancelling the
        // task stops git.
        var output: String
        do {
            output = try await Git.run(
                ["grep", "-z", "-n", "-I", "-F", "-i", "--no-color", "--untracked", "--max-count=\(limits.perFile + 1)", "-e", query],
                in: root, success: [0, 1], outputLimit: limits.output)
        } catch is CancellationError {
            return .nothing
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
        output.split(separator: "\n").compactMap { record in
            let parts = record.split(separator: "\0", maxSplits: 2, omittingEmptySubsequences: false)
            guard parts.count == 3, let line = Int(parts[1]) else { return nil }
            return ContentMatch(path: String(parts[0]), line: line, text: parts[2].trimmingCharacters(in: .whitespaces))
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

    /// The picker's rows for this query: ranked by `CheckoutSearch.rank`;
    /// with no name yet, the first files in order.
    package func ranked(_ files: [String], limit: Int = 50) -> [String] {
        name.isEmpty ? Array(files.prefix(limit)) : CheckoutSearch.rank(files, query: name, limit: limit)
    }
}
