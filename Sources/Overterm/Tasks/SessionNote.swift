import Foundation

/// An agent session's result as a note of the vault (NOTE-N3): the task,
/// the branch, its commits and changed files against its base, and what
/// the session cost — gathered on the person's command from what Overterm
/// already reads (the task's record, git, the agent's own log), written to
/// `Sessions/<repo>/<branch> <date>.md` and linked from the branch's note.
/// Nothing of it leaves the Mac. Pure: the paths, the note's text and the
/// link line; reading and writing are the window's, through `NoteFiles`.
package enum SessionNote {
    /// What a note says at most: a long branch's whole history is git's.
    package static let fileLimit = 200
    package static let commitLimit = 100
    /// The command's name, wherever it is offered.
    package static let commandTitle = "Save Session to Note"

    package struct File: Equatable, Sendable {
        package var path: String
        /// Nil for a binary file, as `--numstat` says `-`.
        package var added: Int?
        package var removed: Int?
        /// Untracked: not in git yet.
        package var isNew = false

        package init(path: String, added: Int? = nil, removed: Int? = nil, isNew: Bool = false) {
            self.path = path
            self.added = added
            self.removed = removed
            self.isNew = isNew
        }
    }

    package struct Commit: Equatable, Sendable {
        package var sha: String
        package var subject: String

        package init(sha: String, subject: String) {
            self.sha = sha
            self.subject = subject
        }
    }

    /// What the session cost, as the agent's own log says it.
    package enum Cost: Equatable, Sendable {
        /// Dollars at list prices where the model has a price.
        case read(dollars: Double?, tokens: Int, model: String?, started: Date?, last: Date?)
        /// The agent writes a log Overterm reads, but none was found here.
        case notFound(Agent)
        /// An agent whose log Overterm doesn't read.
        case notRead(Agent)
    }

    package struct Facts: Equatable, Sendable {
        package var repo: String
        package var branch: String
        package var checkout: String
        package var task = ""
        package var agent: Agent?
        package var session: String?
        /// What the commits and files are counted against (`origin/main`).
        package var base: String?
        package var commits: [Commit] = []
        package var files: [File] = []
        package var pullRequest: TaskRecord.PullRequestRef?
        package var cost: Cost?
        package var saved: Date

        package init(
            repo: String, branch: String, checkout: String, task: String = "", agent: Agent? = nil, session: String? = nil, base: String? = nil,
            commits: [Commit] = [], files: [File] = [], pullRequest: TaskRecord.PullRequestRef? = nil, cost: Cost? = nil, saved: Date
        ) {
            self.repo = repo
            self.branch = branch
            self.checkout = checkout
            self.task = task
            self.agent = agent
            self.session = session
            self.base = base
            self.commits = commits
            self.files = files
            self.pullRequest = pullRequest
            self.cost = cost
            self.saved = saved
        }

        /// The task's first line, else the branch.
        package var title: String {
            let first = task.split(whereSeparator: \.isNewline).first.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
            return first.isEmpty ? branch : String(first.prefix(80))
        }
    }

    // MARK: Paths

    /// `Sessions/<repo>/<branch> <yyyy-MM-dd HHmm>.md`, numbered past the
    /// names `exists` says are taken: a note is never written over.
    package static func path(repo: String, branch: String, date: Date, timeZone: TimeZone = .current, exists: (String) -> Bool = { _ in false }) -> String {
        let folder = (BranchNotes.path(repo: repo, branch: branch) as NSString).deletingLastPathComponent
            .replacingOccurrences(of: "Branches/", with: "Sessions/", options: .anchored)
        let name = (BranchNotes.path(repo: repo, branch: branch) as NSString).lastPathComponent
        let stem = "\((name as NSString).deletingPathExtension) \(stamp(date, "yyyy-MM-dd HHmm", timeZone))"
        var candidate = "\(folder)/\(stem).md"
        var number = 2
        while exists(candidate), number < 1_000 {
            candidate = "\(folder)/\(stem) \(number).md"
            number += 1
        }
        return candidate
    }

    /// A vault path as a wikilink's target: no `.md`.
    package static func linkTarget(_ path: String) -> String { path.lowercased().hasSuffix(".md") ? String(path.dropLast(3)) : path }

    // MARK: The note

    package static func text(_ facts: Facts, timeZone: TimeZone = .current) -> String {
        var lines = [
            "---",
            "repo: \(yaml(facts.repo))",
            "branch: \(yaml(facts.branch))",
            "checkout: \(yaml((facts.checkout as NSString).abbreviatingWithTildeInPath))",
        ]
        if let agent = facts.agent { lines.append("agent: \(yaml(agent.productName))") }
        if let session = facts.session { lines.append("session: \(yaml(session))") }
        lines += ["saved: \(stamp(facts.saved, "yyyy-MM-dd HH:mm", timeZone))", "tags: [session]", "---", "# \(facts.title)", ""]

        var where_ = "Branch [[\(linkTarget(BranchNotes.path(repo: facts.repo, branch: facts.branch)))|\(alias(facts.branch))]]"
        if let base = facts.base { where_ += " from `\(code(base))`" }
        if let pr = facts.pullRequest { where_ += " · pull request #\(pr.number) (\(pr.state.rawValue))" }
        lines += [where_, ""]

        lines += ["## Task", ""]
        let task = facts.task.trimmingCharacters(in: .whitespacesAndNewlines)
        if task.isEmpty {
            lines.append("_No task text was kept for this worktree._")
        } else {
            lines += task.components(separatedBy: "\n").map { "> \($0)" }
        }
        lines.append("")

        lines += ["## Commits", ""]
        if facts.commits.isEmpty {
            lines.append(facts.base.map { "_None since `\(code($0))`._" } ?? "_No base to count commits against._")
        } else {
            for commit in facts.commits.prefix(commitLimit) { lines.append("- `\(code(commit.sha))` \(inline(commit.subject))") }
            if facts.commits.count > commitLimit { lines.append("- … and \(facts.commits.count - commitLimit) more") }
        }
        lines.append("")

        lines += ["## Changed files", ""]
        if facts.files.isEmpty {
            lines.append("_No file changed._")
        } else {
            lines.append(filesSummary(facts.files, base: facts.base))
            lines.append("")
            for file in facts.files.prefix(fileLimit) { lines.append("- `\(code(file.path))` \(counts(file))") }
            if facts.files.count > fileLimit { lines.append("- … and \(facts.files.count - fileLimit) more") }
        }
        lines.append("")

        lines += ["## Cost", "", costLine(facts.cost), ""]
        return lines.joined(separator: "\n")
    }

    /// "3 files · +12 −4 against `origin/main`, uncommitted changes included".
    package static func filesSummary(_ files: [File], base: String?) -> String {
        let added = files.compactMap(\.added).reduce(0, +)
        let removed = files.compactMap(\.removed).reduce(0, +)
        let count = files.count == 1 ? "1 file" : "\(files.count) files"
        let against = base.map { " against `\(code($0))`" } ?? " against HEAD"
        return "\(count) · +\(added) −\(removed)\(against), uncommitted changes included"
    }

    private static func counts(_ file: File) -> String {
        if file.isNew { return "(new, not committed)" }
        guard let added = file.added, let removed = file.removed else { return "(binary)" }
        return "+\(added) −\(removed)"
    }

    /// The Cost section's sentence: the money always said as an estimate.
    package static func costLine(_ cost: Cost?) -> String {
        switch cost {
        case nil: return "_No agent was found in this tab._"
        case .notRead(let agent): return "_\(agent.productName)'s usage isn't read: Overterm reads only Claude Code's and Codex's own logs._"
        case .notFound(let agent): return "_No \(agent.productName) session log was found for this folder._"
        case .read(let dollars, let tokens, let model, let started, let last):
            var parts: [String] = []
            if let dollars { parts.append("≈ " + String(format: "$%.2f", dollars) + " at list prices") }
            parts.append("\(TokenCount.text(tokens)) tokens")
            if let model { parts.append("`\(code(model))`") }
            if let started, let last, last > started { parts.append(duration(last.timeIntervalSince(started))) }
            return parts.joined(separator: " · ") + "\n\n_An estimate from the agent's own log, not your bill._"
        }
    }

    /// "42 min", "2 h 5 min".
    package static func duration(_ seconds: TimeInterval) -> String {
        let minutes = Int(seconds / 60)
        if minutes < 1 { return "under a minute" }
        if minutes < 60 { return "\(minutes) min" }
        return minutes % 60 == 0 ? "\(minutes / 60) h" : "\(minutes / 60) h \(minutes % 60) min"
    }

    // MARK: The branch note's link

    /// The line the branch note gets: "- [[…|2026-12-05 14:30]] — Claude Code · 2 commits · 3 files".
    package static func linkLine(path: String, facts: Facts, timeZone: TimeZone = .current) -> String {
        var line = "- [[\(linkTarget(path))|\(stamp(facts.saved, "yyyy-MM-dd HH:mm", timeZone))]]"
        var parts: [String] = []
        if let agent = facts.agent { parts.append(agent.productName) }
        parts.append(facts.commits.count == 1 ? "1 commit" : "\(facts.commits.count) commits")
        parts.append(facts.files.count == 1 ? "1 file" : "\(facts.files.count) files")
        line += " — " + parts.joined(separator: " · ")
        return line
    }

    /// `line` at the end of the note's `## Sessions` section, the section
    /// made at the end when it has none. Everything else kept as it is.
    package static func linking(_ line: String, into text: String) -> String {
        var lines = text.components(separatedBy: "\n")
        var inFence = false
        var section: Int?
        var end: Int?
        for (index, raw) in lines.enumerated() {
            let trimmed = raw.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") { inFence.toggle() }
            guard !inFence, trimmed.hasPrefix("#") else { continue }
            let level = trimmed.prefix { $0 == "#" }.count
            guard level <= 6, trimmed.dropFirst(level).first == " " else { continue }
            if section == nil {
                if level == 2, trimmed.dropFirst(3).trimmingCharacters(in: .whitespaces).lowercased() == "sessions" { section = index }
            } else if level <= 2 {
                end = index
                break
            }
        }
        guard let section else {
            let body = text.isEmpty || text.hasSuffix("\n") ? text : text + "\n"
            let gap = body.isEmpty || body.hasSuffix("\n\n") ? "" : "\n"
            return body + gap + "## Sessions\n\n" + line + "\n"
        }
        // After the section's last non-blank line.
        var at = (end ?? lines.count) - 1
        while at > section, lines[at].trimmingCharacters(in: .whitespaces).isEmpty { at -= 1 }
        if at == section {
            lines.insert(contentsOf: ["", line], at: at + 1)
        } else {
            lines.insert(line, at: at + 1)
        }
        if end == nil, lines.last != "" { lines.append("") }
        return lines.joined(separator: "\n")
    }

    // MARK: Reading git's answers

    /// `git log --format=%h%x09%s`'s lines.
    package static func commits(log: String) -> [Commit] {
        log.split(separator: "\n").compactMap { line in
            let parts = line.split(separator: "\t", maxSplits: 1, omittingEmptySubsequences: false)
            guard let sha = parts.first, !sha.isEmpty else { return nil }
            return Commit(sha: String(sha), subject: parts.count > 1 ? String(parts[1]) : "")
        }
    }

    /// `git diff --numstat -z <base>` and `git ls-files --others
    /// --exclude-standard -z`: every changed path once, sorted.
    package static func files(numstatZ: String, untrackedZ: String) -> [File] {
        var files = GitStatus.parse(numstatZ: numstatZ).map { File(path: $0.key, added: $0.value.added, removed: $0.value.removed) }
        let known = Set(files.map(\.path))
        for path in untrackedZ.split(separator: "\0").map(String.init) where !path.isEmpty && !known.contains(path) {
            files.append(File(path: path, isNew: true))
        }
        return files.sorted { $0.path.localizedStandardCompare($1.path) == .orderedAscending }
    }

    // MARK: Text

    private static func stamp(_ date: Date, _ format: String, _ timeZone: TimeZone) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = timeZone
        formatter.dateFormat = format
        return formatter.string(from: date)
    }

    /// Inside backticks: a backtick can't be.
    private static func code(_ text: String) -> String { text.replacingOccurrences(of: "`", with: "'", options: .literal) }

    /// One line of Markdown: no line breaks.
    private static func inline(_ text: String) -> String {
        text.replacingOccurrences(of: "\r", with: " ").replacingOccurrences(of: "\n", with: " ")
    }

    /// A wikilink's alias: no `|` or `]]`.
    private static func alias(_ text: String) -> String {
        text.replacingOccurrences(of: "|", with: "-", options: .literal).replacingOccurrences(of: "]", with: ")").replacingOccurrences(of: "[", with: "(")
    }

    /// A YAML scalar: quoted when it could be read as something else.
    private static func yaml(_ text: String) -> String {
        let plain =
            text.range(of: "^[A-Za-z0-9_./~ -]+$", options: .regularExpression) != nil && !text.hasPrefix(" ") && !text.hasSuffix(" ")
            && !text.hasPrefix("-")
        if plain { return text }
        return "\"" + text.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "\"", with: "\\\"", options: .literal) + "\""
    }
}
