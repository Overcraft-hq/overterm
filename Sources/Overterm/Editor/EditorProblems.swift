import Foundation

/// Every open file's problems as one list (EDIT-N9): the diagnostics the
/// editor already holds for its open buffers — a language server's,
/// `terraform validate`'s, a Kubernetes manifest's fields, a Dockerfile's
/// check — grouped by file, the files with errors first, each file's
/// errors before its warnings. Open buffers only: a file nobody opened has
/// no problems here, and nothing is read from disk for it. Pure.
package enum EditorProblems {
    /// The most rows a list holds; past it the least severe are left out, and said.
    package static let rowCap = 500

    /// One problem of one open file.
    package struct Problem: Equatable {
        /// Which of the files given it belongs to (`File.id`).
        package let file: Int
        /// The file's path as shown: under the checkout, else whole.
        package let path: String
        /// 1-based.
        package let line: Int
        package let column: Int
        package let severity: EditorDiagnostic.Severity
        package let message: String
        /// Who said it: the server's name, "terraform", "kubernetes".
        package let source: String?
        /// Its offset in the file's text, to go to.
        package let location: Int

        package init(
            file: Int, path: String, line: Int, column: Int, severity: EditorDiagnostic.Severity, message: String, source: String?, location: Int = 0
        ) {
            self.file = file
            self.path = path
            self.line = line
            self.column = column
            self.severity = severity
            self.message = message
            self.source = source
            self.location = location
        }

        /// `Sources/main.swift:12:5`.
        package var place: String { "\(path):\(line):\(column)" }
    }

    /// An open file and what the editor holds for it.
    package struct File: Equatable {
        package let id: Int
        package let path: String
        package let problems: [Problem]

        package init(id: Int, path: String, problems: [Problem]) {
            self.id = id
            self.path = path
            self.problems = problems
        }
    }

    /// A file's rows; `errors` and `warnings` count the rows listed.
    package struct Group: Equatable {
        package let file: Int
        package let path: String
        package let problems: [Problem]

        package var errors: Int { problems.count { $0.severity == .error } }
        package var warnings: Int { problems.count { $0.severity == .warning } }
    }

    package struct List: Equatable {
        package var groups: [Group] = []
        /// Problems the cap left out — the least severe.
        package var omitted = 0

        package var problems: [Problem] { groups.flatMap(\.problems) }
        package var count: Int { groups.reduce(0) { $0 + $1.problems.count } }
        package var errors: Int { groups.reduce(0) { $0 + $1.errors } }
        package var warnings: Int { groups.reduce(0) { $0 + $1.warnings } }
        package var isEmpty: Bool { groups.isEmpty }
    }

    /// A row of the list as drawn: a file's title, then its problems.
    package enum Row: Equatable {
        case file(Group)
        case problem(Problem)
    }

    /// The files' problems grouped: files with errors, then those with
    /// warnings, then the rest, by path within each; a file's problems
    /// worst first, then by line and column. At most `cap` rows — the
    /// least severe go first, counted in `omitted`.
    package static func list(_ files: [File], cap: Int = rowCap) -> List {
        var all = files.flatMap(\.problems)
        let total = all.count
        if total > cap {
            // Stable: among equals the files' own order decides who stays.
            all = Array(
                all.enumerated().sorted { ($0.element.severity.rawValue, $0.offset) < ($1.element.severity.rawValue, $1.offset) }.prefix(max(0, cap))
                    .map(\.element))
        }
        var byFile: [Int: [Problem]] = [:]
        for problem in all { byFile[problem.file, default: []].append(problem) }
        let groups = files.compactMap { file -> Group? in
            guard let problems = byFile[file.id], !problems.isEmpty else { return nil }
            return Group(file: file.id, path: file.path, problems: problems.sorted(by: before))
        }
        .sorted { (worst($0), $0.path, $0.file) < (worst($1), $1.path, $1.file) }
        return List(groups: groups, omitted: max(0, total - cap))
    }

    private static func before(_ a: Problem, _ b: Problem) -> Bool {
        (a.severity.rawValue, a.line, a.column, a.message) < (b.severity.rawValue, b.line, b.column, b.message)
    }

    private static func worst(_ group: Group) -> Int { group.problems.map(\.severity.rawValue).min() ?? Int.max }

    /// The rows every word of `query` is found in — a problem's severity,
    /// its `path:line:column`, its message or its source; a file with none
    /// left is left out. Pure.
    package static func matching(_ list: List, query: String) -> List {
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return list }
        let groups = list.groups.compactMap { group -> Group? in
            let kept = group.problems.filter { problem in
                let text = "\(severityName(problem.severity)) \(problem.place) \(problem.message) \(problem.source ?? "")"
                return words.allSatisfy { text.localizedCaseInsensitiveContains($0) }
            }
            return kept.isEmpty ? nil : Group(file: group.file, path: group.path, problems: kept)
        }
        return List(groups: groups, omitted: list.omitted)
    }

    package static func rows(_ list: List) -> [Row] {
        list.groups.flatMap { group in [Row.file(group)] + group.problems.map(Row.problem) }
    }

    /// "2 errors, 1 warning", "3 problems" where neither.
    package static func counts(errors: Int, warnings: Int, total: Int) -> String {
        var parts: [String] = []
        if errors > 0 { parts.append("\(errors) \(errors == 1 ? "error" : "errors")") }
        if warnings > 0 { parts.append("\(warnings) \(warnings == 1 ? "warning" : "warnings")") }
        let others = total - errors - warnings
        if others > 0 { parts.append("\(others) \(others == 1 ? "note" : "notes")") }
        return parts.isEmpty ? "no problems" : parts.joined(separator: ", ")
    }

    package static func counts(_ group: Group) -> String {
        counts(errors: group.errors, warnings: group.warnings, total: group.problems.count)
    }

    package static func severityName(_ severity: EditorDiagnostic.Severity) -> String {
        switch severity {
        case .error: "error"
        case .warning: "warning"
        case .info: "info"
        case .hint: "hint"
        }
    }

    /// A path under `root` as its relative path, else as it is.
    package static func shownPath(_ path: String, root: String?) -> String {
        guard let root, !root.isEmpty, root != "/" else { return path }
        let base = root.hasSuffix("/") ? root : root + "/"
        return path.hasPrefix(base) ? String(path.dropFirst(base.count)) : path
    }
}

/// Ask an Agent to Fix These… (EDIT-N9): the problems as an agent reads them
/// — `path:line:column: severity: message (source)`, a paragraph a file —
/// the errors and warnings only where there are any, at most `cap`, every
/// line through `Secrets` (a server quotes the text it complains about,
/// and that text may be a token). Shown in the Ask Agent sheet before
/// anything is sent. Pure.
package struct EditorProblemsBrief: Equatable {
    /// The most problems a brief lists; the rest are counted.
    package static let cap = 50
    /// The most of one message: a server's can run to a page.
    package static let messageLimit = 400

    package let text: String
    package let subject: String
    package let message: String

    /// Nil with nothing to fix.
    package init?(_ list: EditorProblems.List, cap: Int = EditorProblemsBrief.cap) {
        let all = list.problems
        guard !all.isEmpty else { return nil }
        // What to fix is the errors and warnings; hints alone only when that is all there is.
        let serious = all.filter { $0.severity <= .warning }
        let chosen = serious.isEmpty ? all : serious
        // The worst first when not all fit, whichever file they are in.
        let kept = Array(
            chosen.enumerated().sorted { ($0.element.severity.rawValue, $0.offset) < ($1.element.severity.rawValue, $1.offset) }.prefix(max(1, cap))
        ).sorted { $0.offset < $1.offset }.map(\.element)
        var paragraphs: [[String]] = []
        var files: [Int] = []
        for problem in kept {
            if files.last != problem.file {
                files.append(problem.file)
                paragraphs.append([])
            }
            paragraphs[paragraphs.count - 1].append(Self.line(problem))
        }
        let errors = kept.count { $0.severity == .error }
        let warnings = kept.count { $0.severity == .warning }
        let counted = EditorProblems.counts(errors: errors, warnings: warnings, total: kept.count)
        let fileCount = Set(files).count
        let inFiles = fileCount == 1 ? "1 open file" : "\(fileCount) open files"
        var out = "Problems the editor shows — \(counted) in \(inFiles):\n\n"
        out += paragraphs.map { $0.joined(separator: "\n") }.joined(separator: "\n\n")
        var notes: [String] = []
        let unlisted = chosen.count - kept.count + (serious.isEmpty ? list.omitted : 0)
        if unlisted > 0 { notes.append("\(unlisted) more not listed: the worst \(kept.count) are.") }
        let lesser = all.count - chosen.count + (serious.isEmpty ? 0 : list.omitted)
        if lesser > 0 { notes.append("\(lesser) \(lesser == 1 ? "hint or note" : "hints and notes") left out.") }
        if !notes.isEmpty { out += "\n\n" + notes.joined(separator: " ") }
        text = out
        subject = "\(counted) in \(inFiles)"
        message = kept.count == 1 ? "Fix this problem." : "Fix these problems."
    }

    /// `Sources/main.swift:12:5: error: cannot find 'b' in scope (sourcekit-lsp)`.
    package static func line(_ problem: EditorProblems.Problem) -> String {
        let words = problem.message.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        var message = words.joined(separator: " ")
        if message.count > messageLimit { message = String(message.prefix(messageLimit)) + "…" }
        let source = problem.source.flatMap { $0.isEmpty ? nil : " (\($0))" } ?? ""
        return scrub("\(problem.place): \(EditorProblems.severityName(problem.severity)): \(message)\(source)")
    }

    /// Every URL's password, then what looks like a credential.
    package static func scrub(_ text: String) -> String {
        Secrets.scrubCredentials(Secrets.maskURLs(in: text))
    }
}
