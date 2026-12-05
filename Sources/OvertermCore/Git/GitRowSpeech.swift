import Foundation

/// What a git row says to VoiceOver (GIT-U15): Overgit's, the changes
/// pane's, the Pull Request pane's and the review's. Each row is one
/// element with a button's trait; these are its words — the name first,
/// then what its marks and icons only show. Pure.
package enum GitRowSpeech {
    /// What a file's letter means.
    package static func kind(_ kind: ChangedFile.Kind) -> String {
        switch kind {
        case .modified: "modified"
        case .added: "added"
        case .deleted: "deleted"
        case .renamed: "renamed"
        case .untracked: "untracked"
        case .conflicted: "conflicted"
        case .typeChanged: "type changed"
        }
    }

    /// The stage box's state, as a checkbox's value is said.
    package static func stage(_ state: ChangedFile.StageState) -> String {
        switch state {
        case .none: "not staged"
        case .partial: "partly staged"
        case .full: "staged"
        }
    }

    /// Lines added and removed, in words: "3 lines added, 1 removed".
    package static func counts(added: Int?, removed: Int?) -> String? {
        guard let added, let removed else { return nil }
        let lines = added == 1 ? "line" : "lines"
        return "\(added) \(lines) added, \(removed) removed"
    }

    /// A changed file: its name, what happened to it, its folder, renamed
    /// from where, its counts.
    package static func file(_ file: ChangedFile) -> String {
        let name = (file.path as NSString).lastPathComponent
        let folder = (file.path as NSString).deletingLastPathComponent
        var parts = [name, kind(file.kind)]
        if !folder.isEmpty { parts.append("in \(folder)") }
        if file.kind == .renamed, let original = file.originalPath { parts.append("from \(original)") }
        if let counts = counts(added: file.added, removed: file.removed) { parts.append(counts) }
        return parts.joined(separator: ", ")
    }

    /// A conflicted file and what each side did.
    package static func conflict(_ file: ChangedFile, detail: String) -> String {
        let name = (file.path as NSString).lastPathComponent
        let folder = (file.path as NSString).deletingLastPathComponent
        var parts = [name, "conflicted"]
        if !folder.isEmpty { parts.append("in \(folder)") }
        if !detail.isEmpty { parts.append(detail) }
        return parts.joined(separator: ", ")
    }

    /// A branch row, or the folder a `/` makes.
    package static func branch(_ node: BranchNode, isCurrent: Bool, isOpen: Bool) -> String {
        guard let branch = node.branch else {
            let count = node.count == 1 ? "1 branch" : "\(node.count) branches"
            return "\(node.name), folder of \(count), \(isOpen ? "open" : "closed")"
        }
        var parts = [node.name]
        if isCurrent { parts.append("checked out") }
        if branch.isRemote { parts.append("remote branch") }
        if branch.ahead > 0 { parts.append("\(branch.ahead) ahead") }
        if branch.behind > 0 { parts.append("\(branch.behind) behind") }
        if branch.isGone { parts.append("its upstream is gone") }
        return parts.joined(separator: ", ")
    }

    /// CI in words, as the glyph beside it shows it.
    package static func checks(_ overall: CheckSummary.Overall) -> String? {
        switch overall {
        case .passing: "checks passing"
        case .failing: "checks failing"
        case .pending: "checks running"
        case .none: nil
        }
    }

    /// One check's state, as its glyph shows it.
    package static func check(_ state: Check.State) -> String {
        switch state {
        case .success: "passed"
        case .failure: "failed"
        case .pending: "running"
        case .skipped: "skipped"
        }
    }

    package static func state(_ state: PullRequestSummary.State) -> String {
        switch state {
        case .open: "open"
        case .draft: "draft"
        case .merged: "merged"
        case .closed: "closed"
        }
    }

    /// A pull request row: number, title, branch, its state unless open,
    /// this checkout's, the marks beside it (their tooltips), CI.
    package static func pullRequest(_ pr: PullRequestSummary, isCurrent: Bool, marks: [String]) -> String {
        var parts = ["Pull request \(pr.number), \(pr.title)", "branch \(pr.branch)"]
        if pr.state != .open { parts.append(state(pr.state)) }
        if isCurrent { parts.append("this checkout's") }
        parts += marks.map { $0.prefix(1).lowercased() + $0.dropFirst() }
        if let checks = checks(pr.checks.overall) { parts.append(checks) }
        return parts.joined(separator: ", ")
    }

    /// A stash row.
    package static func stash(_ stash: Stash) -> String {
        "\(stash.subject), \(stash.ref), \(stash.relative)"
    }

    /// A check row in the Pull Request pane.
    package static func checkRow(_ check: Check) -> String {
        [check.name, check.workflow, self.check(check.state)].compactMap { $0 }.joined(separator: ", ")
    }
}
