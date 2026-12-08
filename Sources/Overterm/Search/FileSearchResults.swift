import Foundation

/// ⌘F's results kept open in the right slot (EDIT-N8): one search over a
/// checkout, or every worktree of its repository, grouped by worktree and
/// file, each line with the lines around it. The pure half: what is
/// searched, how far, and how the answers are put together.
package enum FileSearchResults {
    /// Where a search looks: this checkout, or every worktree of its
    /// repository.
    package enum Scope: String, CaseIterable, Identifiable, Sendable {
        case checkout, worktrees

        package var id: String { rawValue }
        package var title: String {
            switch self {
            case .checkout: "This Checkout"
            case .worktrees: "All Worktrees"
            }
        }
    }

    /// One folder searched: a checkout, named by its branch.
    package struct Root: Equatable, Hashable, Sendable {
        package let url: URL
        /// Its branch, else what the worktree list calls it.
        package let label: String

        package init(url: URL, label: String) {
            self.url = url
            self.label = label
        }
    }

    /// How far a search reads: lines a file, and lines and files in all —
    /// the worktrees together. git's output is stopped past `output` a
    /// worktree.
    package struct Limits: Equatable, Sendable {
        package let perFile: Int
        package let lines: Int
        package let files: Int
        package let output: Int

        package init(perFile: Int, lines: Int, files: Int, output: Int) {
            self.perFile = perFile
            self.lines = lines
            self.files = files
            self.output = output
        }

        package static let standard = Limits(perFile: 50, lines: 2000, files: 500, output: 2 * 1024 * 1024)

        /// What one worktree's git grep is asked for: no more lines than
        /// the whole search keeps.
        package var checkout: CheckoutSearch.Limits {
            CheckoutSearch.Limits(names: 0, perFile: perFile, lines: lines, output: output)
        }
    }

    /// The lines a match is shown between: `before` and `after` it, in order.
    package struct Context: Equatable, Sendable {
        package let before: [String]
        package let after: [String]

        package init(before: [String] = [], after: [String] = []) {
            self.before = before
            self.after = after
        }

        package static let none = Context()
    }

    /// One matching line, with its context.
    package struct Line: Equatable, Identifiable, Sendable {
        package let line: Int
        package let text: String
        package var context: Context

        package init(line: Int, text: String, context: Context = .none) {
            self.line = line
            self.text = text
            self.context = context
        }

        package var id: Int { line }
    }

    /// A file's matching lines.
    package struct File: Equatable, Identifiable, Sendable {
        package let path: String
        package var lines: [Line]

        package init(path: String, lines: [Line]) {
            self.path = path
            self.lines = lines
        }

        package var id: String { path }
    }

    /// A worktree's files.
    package struct Group: Equatable, Identifiable, Sendable {
        package let root: Root
        package var files: [File]

        package init(root: Root, files: [File]) {
            self.root = root
            self.files = files
        }

        package var id: String { root.url.path }
        package var lineCount: Int { files.reduce(0) { $0 + $1.lines.count } }
    }

    /// What one worktree's search said.
    package struct Answer: Equatable, Sendable {
        package let root: Root
        package let found: CheckoutSearch.Found<ContentMatch>

        package init(root: Root, found: CheckoutSearch.Found<ContentMatch>) {
            self.root = root
            self.found = found
        }
    }

    /// The search put together.
    package struct Merged: Equatable, Sendable {
        package var groups: [Group]
        /// Cut at a limit: more matched than is shown.
        package var cut: Bool
        /// The worktrees whose search failed (git did), by label.
        package var failed: [String]
        /// git refused the regular expression, in its words.
        package var refused: String?

        package init(groups: [Group] = [], cut: Bool = false, failed: [String] = [], refused: String? = nil) {
            self.groups = groups
            self.cut = cut
            self.failed = failed
            self.refused = refused
        }

        package var lineCount: Int { groups.reduce(0) { $0 + $1.lineCount } }
        package var fileCount: Int { groups.reduce(0) { $0 + $1.files.count } }
    }

    /// A worktree's matches by file, the files in git's order. Pure.
    package static func files(_ matches: [ContentMatch]) -> [File] {
        var order: [String] = []
        var byPath: [String: [Line]] = [:]
        for match in matches {
            if byPath[match.path] == nil { order.append(match.path) }
            byPath[match.path, default: []].append(Line(line: match.line, text: match.text))
        }
        return order.map { File(path: $0, lines: byPath[$0] ?? []) }
    }

    /// The worktrees' answers as groups, in the order they were searched
    /// (the checkout the search came from first): at most `limits.lines`
    /// lines and `limits.files` files in all, cut when any answer was or
    /// more were left over. A worktree with nothing found has no group.
    /// Pure.
    package static func merge(_ answers: [Answer], limits: Limits) -> Merged {
        var merged = Merged()
        var lines = 0
        var files = 0
        for answer in answers {
            if answer.found.failed {
                if let refused = answer.found.refused {
                    merged.refused = merged.refused ?? refused
                } else {
                    merged.failed.append(answer.root.label)
                }
                continue
            }
            if answer.found.cut { merged.cut = true }
            var kept: [File] = []
            for var file in Self.files(answer.found.items) {
                guard files < limits.files, lines < limits.lines else {
                    merged.cut = true
                    break
                }
                let room = limits.lines - lines
                if file.lines.count > room {
                    file.lines = Array(file.lines.prefix(room))
                    merged.cut = true
                }
                lines += file.lines.count
                files += 1
                kept.append(file)
            }
            if !kept.isEmpty { merged.groups.append(Group(root: answer.root, files: kept)) }
        }
        return merged
    }

    /// The lines around each of `lines` (1-based) in `text`: `around`
    /// before and after, never past the file's ends, trimmed as the match
    /// is. Pure.
    package static func context(of lines: [Int], in text: String, around: Int) -> [Int: Context] {
        guard around > 0, !lines.isEmpty else { return [:] }
        let all = text.split(separator: "\n", omittingEmptySubsequences: false)
        func line(_ number: Int) -> String {
            String(all[number - 1]).trimmingCharacters(in: .whitespaces)
        }
        var contexts: [Int: Context] = [:]
        for number in lines where number >= 1 && number <= all.count {
            let before = max(1, number - around)..<number
            let after = (number + 1)..<min(all.count + 1, number + 1 + around)
            contexts[number] = Context(before: before.map(line), after: after.isEmpty ? [] : after.map(line))
        }
        return contexts
    }

    /// The lines of context a match is shown with.
    package static let contextLines = 1

    /// The largest file whose context is read: a bigger one shows its
    /// lines alone.
    package static let contextFileLimit = 1024 * 1024

    /// The merged groups with each line's context read from its file —
    /// off the main thread; a file that can't be read, or is too big,
    /// keeps its lines bare. Stops when its task is cancelled.
    package static func withContext(_ groups: [Group], around: Int = contextLines) -> [Group] {
        var groups = groups
        for g in groups.indices {
            for f in groups[g].files.indices {
                if Task.isCancelled { return groups }
                let url = groups[g].root.url.appendingPathComponent(groups[g].files[f].path)
                guard let size = (try? FileManager.default.attributesOfItem(atPath: url.path))?[.size] as? Int, size <= contextFileLimit,
                    let data = FileManager.default.contents(atPath: url.path), let text = String(data: data, encoding: .utf8)
                else { continue }
                let contexts = context(of: groups[g].files[f].lines.map(\.line), in: text, around: around)
                for l in groups[g].files[f].lines.indices {
                    groups[g].files[f].lines[l].context = contexts[groups[g].files[f].lines[l].line] ?? .none
                }
            }
        }
        return groups
    }

    /// The roots a search reads: the checkout alone, or every worktree of
    /// its repository (`worktrees`, as `WorktreeModel` lists them) with the
    /// checkout first — bare and pruned ones left out, and the checkout
    /// alone when the list doesn't hold it (another repository's). Pure.
    package static func roots(scope: Scope, checkout: URL, worktrees: [Worktree]) -> [Root] {
        let own = Worktree.containing(checkout.path, in: worktrees)
        let label = { (url: URL) -> String in own?.displayName ?? url.lastPathComponent }
        let first = Root(url: own?.path ?? checkout, label: label(checkout))
        guard scope == .worktrees, own != nil else { return [first] }
        let others = worktrees.filter { !$0.isBare && !$0.isPrunable && $0.path.standardizedFileURL != first.url.standardizedFileURL }
        return [first] + others.map { Root(url: $0.path, label: $0.displayName) }
    }

    /// The line under the header: what was found, how far, or why nothing
    /// shows. Pure.
    package static func summary(_ merged: Merged, query: String, searching: Bool, worktrees: Int, limits: Limits) -> String {
        if query.count < 2 { return "Type at least two characters" }
        if searching { return "Searching…" }
        if let refused = merged.refused { return refused }
        var parts: [String] = []
        let lines = merged.lineCount
        let files = merged.fileCount
        if lines == 0 {
            parts.append(merged.failed.isEmpty ? "No lines match" : "Nothing found")
        } else {
            parts.append("\(lines) \(lines == 1 ? "line" : "lines") in \(files) \(files == 1 ? "file" : "files")")
            if worktrees > 1 { parts.append("\(merged.groups.count) of \(worktrees) worktrees") }
        }
        if merged.cut { parts.append("only the first matches are shown (up to \(limits.perFile) a file, \(limits.lines) in all) — refine the search") }
        if !merged.failed.isEmpty { parts.append("couldn't search \(merged.failed.joined(separator: ", ")) (git failed)") }
        return parts.joined(separator: " · ")
    }
}
