import Foundation

/// One review: what a branch, some commits or a pull request changed, a
/// file at a time — the list read at once, each file's diff when it is
/// looked at (and the next one ahead of that), so a review of hundreds of
/// files opens as fast as one of three.
///
/// git's sources are read with git; a pull request with `gh pr diff`, the
/// whole patch at once (GitHub's own cut), so it needs nothing of the
/// branch here.
@MainActor
package final class ReviewModel: ObservableObject, Identifiable {
    package enum Phase: Equatable {
        case loading, loaded
        case failed(String)
    }

    package enum Layout: String {
        case split, unified
    }

    /// Lines of one file's diff shown at most: a review is for reading, so
    /// more than the changes pane's — still a bound for a generated file.
    package static let maxLines = 20_000
    package static let layoutKey = "reviewLayout"

    package let id = UUID()
    package let root: URL
    package let source: ReviewSource
    /// The roots it touches and their plans (Terraform, stage 2f).
    /// Terraform's section of the review (`ReviewModel.terraform`), made when first asked.
    package var terraformStorage: AnyObject?
    /// The Runner's run of the requests this review changes (API-N9), for
    /// Post Results: only that run's results are posted as this review's.
    @Published package var apiRun: UUID?
    /// The run's collection's secret values as the run started — what the
    /// posted results are masked with, beside those its scripts set since.
    package var apiRunSecrets: [String] = []
    /// The checkout's HEAD as that run started, and whether the
    /// collection's files differed from it (nil: git couldn't say) — a
    /// pull request's results are only a run of its head commit's code.
    package var apiRunHead: String?
    package var apiRunChanged: Bool?

    @Published package private(set) var phase: Phase = .loading
    /// `?`'s sheet of the page's keys (`ReviewKey`): any key closes it.
    @Published package var showsKeys = false
    /// In the order the list shows them: by folder, then name.
    @Published package private(set) var files: [ChangedFile] = [] {
        didSet { listRows = ReviewListRow.rows(files) }
    }
    /// The list's rows: folders over their files, laid out once per change.
    package private(set) var listRows: [ReviewListRow] = []
    /// The file list's filter (GIT-U11): words of the path, `is:unviewed`,
    /// `is:viewed` — `ReviewFileFilter`. This review's alone.
    @Published package var fileQuery = ""
    /// `/`: the filter field is asked for the keyboard — taken by the field
    /// once drawn, then cleared.
    @Published package var wantsFilterFocus = false
    /// The file list's width, its divider dragged — kept for every review after.
    @Published package var listWidth: CGFloat {
        didSet { defaults.set(Double(listWidth), forKey: Self.listWidthKey) }
    }
    package static let listWidthKey = "reviewListWidth"
    package static let listWidthDefault: CGFloat = 290
    package static let listWidthRange: ClosedRange<CGFloat> = 180...640
    @Published package private(set) var diffs: [String: DiffModel.FileDiff] = [:]
    /// Each file's diff side by side, laid out once.
    package private(set) var rows: [String: [SplitDiff.Row]] = [:]
    /// A file's diff that couldn't be read, and why.
    @Published package private(set) var failures: [String: String] = [:]
    @Published package private(set) var selected: String?
    /// Marked as read — this review's alone, as GitHub's "Viewed".
    @Published package private(set) var viewed: Set<String> = []
    @Published package var layout: Layout {
        didSet { defaults.set(layout.rawValue, forKey: Self.layoutKey) }
    }
    /// Side by side: how much of the width the old side takes — its
    /// divider dragged, kept for every review after.
    @Published package var splitFraction: CGFloat {
        didSet { defaults.set(Double(splitFraction), forKey: Self.splitKey) }
    }
    package static let splitKey = "reviewSplitFraction"
    package static let splitRange: ClosedRange<CGFloat> = 0.15...0.85
    /// The pull request, for the header (title, author, branches, checks).
    @Published package private(set) var pullRequest: PullRequestDetail?
    /// The change (`n`/`p`) to bring into view: its first line's id. The
    /// view scrolls when it changes.
    @Published package private(set) var scrollTarget: Int?
    /// Lines picked in the shown file (GIT-U10): a number clicked, ⇧-clicked.
    @Published package private(set) var lineSelection: ReviewLineSelection?
    /// Notes on picked lines, every file's, in the order written (GIT-N2):
    /// sent to the checkout's agent as one brief.
    @Published package private(set) var notes: [ReviewNote] = []
    /// The note being written for the picked lines.
    @Published package var draft = ""
    /// A pull request's review threads (GIT-G3), drawn at their lines.
    @Published package private(set) var threads: [ReviewThread] = []
    /// Comments on picked lines not sent yet: they go together, with a
    /// decision, as one review (`ReviewComments.request`).
    @Published package private(set) var drafts: [ReviewDraftComment] = []
    /// Why the last pick couldn't be a comment on GitHub.
    @Published package private(set) var draftProblem: String?
    /// Each file's threads by the diff line they are drawn under.
    package private(set) var placedThreads: [String: [Int: [ReviewThread]]] = [:]

    /// Each file's patch, for a pull request: `gh pr diff` gives them all.
    private var patches: [String: String] = [:]
    private var loading: Set<String> = []
    private let defaults: UserDefaults
    /// The commit `.commits` is compared with: `from`'s first parent.
    private var commitsBase: String?

    package init(root: URL, source: ReviewSource, defaults: UserDefaults = AppEnvironment.defaults) {
        self.root = root
        self.source = source
        self.defaults = defaults
        layout = Layout(rawValue: defaults.string(forKey: Self.layoutKey) ?? "") ?? .split
        let fraction = defaults.double(forKey: Self.splitKey)
        splitFraction = fraction == 0 ? 0.5 : min(max(CGFloat(fraction), Self.splitRange.lowerBound), Self.splitRange.upperBound)
        let width = defaults.double(forKey: Self.listWidthKey)
        listWidth = width == 0 ? Self.listWidthDefault : Self.clampedListWidth(CGFloat(width))
    }

    package var title: String {
        if let pullRequest { return "#\(pullRequest.summary.number) \(pullRequest.summary.title)" }
        return source.title
    }

    package var added: Int { files.reduce(0) { $0 + ($1.added ?? 0) } }
    package var removed: Int { files.reduce(0) { $0 + ($1.removed ?? 0) } }
    package var selectedFile: ChangedFile? { files.first { $0.path == selected } }

    package static func clampedListWidth(_ width: CGFloat) -> CGFloat {
        min(max(width.rounded(), listWidthRange.lowerBound), listWidthRange.upperBound)
    }

    package var fileFilter: ReviewFileFilter { ReviewFileFilter(fileQuery) }
    /// The files the list shows: all of them, or those the filter keeps.
    package var shownFiles: [ChangedFile] { fileFilter.files(files, viewed: viewed) }
    /// The list's rows as shown: laid out again only while a filter is set.
    package var shownListRows: [ReviewListRow] {
        let filter = fileFilter
        return filter.isEmpty ? listRows : ReviewListRow.rows(filter.files(files, viewed: viewed))
    }

    // MARK: Loading

    /// Reads the list again (the Reload button too): every diff is read
    /// afresh; what was picked and viewed stays where it still applies.
    package func load() async {
        phase = .loading
        // The lines picked are the old diff's; notes keep their own.
        lineSelection = nil
        diffs = [:]
        rows = [:]
        failures = [:]
        patches = [:]
        do {
            var list: [ChangedFile]
            switch source {
            case .pullRequest(let number):
                let text = String(decoding: try await GitHub.run(["pr", "diff", "\(number)", "--color=never"], in: root, timeout: 120), as: UTF8.self)
                await loadThreads(number)
                let split = ReviewPatch.split(text)
                patches = Dictionary(split.map { ($0.file.path, $0.patch) }, uniquingKeysWith: { first, _ in first })
                list = split.map(\.file)
                // The header's: not worth failing the review for.
                if let data = try? await GitHub.run(["pr", "view", "\(number)", "--json", PullRequestDetail.viewFields], in: root) {
                    pullRequest = try? PullRequestDetail.parse(data)
                }
            case .branch, .uncommitted:
                let base = try await workingTreeBase()
                list = try await changedFiles(against: [base])
                let untracked = try await Git.run(["ls-files", "--others", "--exclude-standard", "-z"], in: root)
                for path in untracked.split(separator: "\0").map(String.init) where !list.contains(where: { $0.path == path }) {
                    list.append(ChangedFile(path: path, originalPath: nil, kind: .untracked, isStaged: false, hasUnstaged: true))
                }
            case .range(let base, let head):
                list = try await changedFiles(against: ["\(base)...\(head)"])
            case .paths(let base, let head, let paths):
                list = try await changedFiles(against: ["\(base)..\(head)"], paths: paths)
            case .commits(let from, let to):
                let parent = try? await Git.run(["rev-parse", "--verify", "--quiet", "\(from)^1"], in: root)
                let base = parent.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.flatMap { $0.isEmpty ? nil : $0 } ?? DiffModel.emptyTree
                commitsBase = base
                list = try await changedFiles(against: [base, to])
            }
            files = Self.ordered(list)
            viewed.formIntersection(files.map(\.path))
            phase = .loaded
            if let selected, files.contains(where: { $0.path == selected }) {
                select(selected)
            } else if let first = files.first {
                select(first.path)
            } else {
                selected = nil
            }
        } catch let error as GitError {
            phase = .failed(error.stderr.split(separator: "\n").first.map(String.init) ?? "git couldn’t read it.")
        } catch {
            phase = .failed(error.localizedDescription)
        }
    }

    /// What the working tree is compared with: the branch's merge base, or
    /// HEAD for what isn't committed — the empty tree before a first commit.
    private func workingTreeBase() async throws -> String {
        switch source {
        case .branch(let mergeBase, _, _): return mergeBase
        default:
            let head = try? await Git.run(["rev-parse", "--verify", "--quiet", "HEAD"], in: root)
            let sha = head?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return sha.isEmpty ? DiffModel.emptyTree : sha
        }
    }

    /// `git diff --name-status` with `--numstat`'s counts — under `paths`
    /// only when given, each a literal path (`--literal-pathspecs`).
    private func changedFiles(against revisions: [String], paths: [String] = []) async throws -> [ChangedFile] {
        let literal = paths.isEmpty ? [] : [Git.literalPathspecs]
        var list = GitStatus.parse(
            nameStatusZ: try await Git.run(literal + ["diff", "--name-status", "-z", "-M"] + revisions + ["--"] + paths, in: root))
        let numbers = GitStatus.parse(numstatZ: try await Git.run(literal + ["diff", "--numstat", "-z", "-M"] + revisions + ["--"] + paths, in: root))
        for index in list.indices {
            list[index].added = numbers[list[index].path]?.added
            list[index].removed = numbers[list[index].path]?.removed
        }
        return list
    }

    /// By folder, then by name: a folder's files together, as the list groups them.
    package nonisolated static func ordered(_ files: [ChangedFile]) -> [ChangedFile] {
        files.sorted {
            let a = ($0.path as NSString).deletingLastPathComponent
            let b = ($1.path as NSString).deletingLastPathComponent
            if a != b { return a.localizedStandardCompare(b) == .orderedAscending }
            return $0.path.localizedStandardCompare($1.path) == .orderedAscending
        }
    }

    /// The file's diff, read once.
    private func loadDiff(_ path: String) async {
        guard diffs[path] == nil, !loading.contains(path), let file = files.first(where: { $0.path == path }) else { return }
        loading.insert(path)
        defer { loading.remove(path) }
        let text: String
        do {
            text = try await patch(for: file)
        } catch let error as GitError {
            failures[path] = error.stderr.split(separator: "\n").first.map(String.init) ?? "git couldn’t read it."
            return
        } catch {
            failures[path] = error.localizedDescription
            return
        }
        let parsed = await DiffModel.fileDiff(parsing: text, path: path, limit: Self.maxLines)
        rows[path] = SplitDiff.rows(parsed.lines)
        placedThreads[path] = ReviewComments.placed(threads, path: path, lines: parsed.lines)
        diffs[path] = parsed
        // An untracked file has no numstat: count its lines now.
        if let index = files.firstIndex(where: { $0.path == path }), files[index].added == nil, file.kind == .untracked {
            files[index].added = parsed.lines.filter { $0.kind == .added }.count
            files[index].removed = 0
        }
    }

    private func patch(for file: ChangedFile) async throws -> String {
        let paths = [file.kind == .renamed ? file.originalPath : nil, file.path].compactMap { $0 }
        let limit = 16 << 20
        switch source {
        case .pullRequest:
            return patches[file.path] ?? ""
        case .branch, .uncommitted:
            if file.kind == .untracked {
                return try await Git.run(
                    ["diff", "--no-color", "--no-index", "--", "/dev/null", file.path], in: root, success: [0, 1], outputLimit: limit)
            }
            return try await Git.run(["diff", "--no-color", "-M", try await workingTreeBase(), "--"] + paths, in: root, outputLimit: limit)
        case .range(let base, let head):
            return try await Git.run(["diff", "--no-color", "-M", "\(base)...\(head)", "--"] + paths, in: root, outputLimit: limit)
        case .commits(_, let to):
            return try await Git.run(["diff", "--no-color", "-M", commitsBase ?? DiffModel.emptyTree, to, "--"] + paths, in: root, outputLimit: limit)
        case .paths(let base, let head, _):
            return try await Git.run(
                [Git.literalPathspecs, "diff", "--no-color", "-M", "\(base)..\(head)", "--"] + paths, in: root, outputLimit: limit)
        }
    }

    // MARK: Reading it

    package func select(_ path: String) {
        guard files.contains(where: { $0.path == path }) else { return }
        if selected != path { lineSelection = nil }
        selected = path
        scrollTarget = nil
        Task {
            await loadDiff(path)
            // The next one, so moving on doesn't wait.
            if let next = neighbour(of: path, by: 1) { await loadDiff(next) }
        }
    }

    /// Among the files shown: a filter keeps `j`/`k` to what the list has.
    private func neighbour(of path: String, by step: Int) -> String? {
        let shown = shownFiles
        guard let index = shown.firstIndex(where: { $0.path == path }) else { return nil }
        let next = index + step
        return shown.indices.contains(next) ? shown[next].path : nil
    }

    /// `j`/`k`: the next or previous file of those shown; the first shown
    /// when the one picked is filtered out.
    package func selectFile(by step: Int) {
        let shown = shownFiles
        guard let selected, shown.contains(where: { $0.path == selected }) else {
            if let first = shown.first { select(first.path) }
            return
        }
        if let next = neighbour(of: selected, by: step) { select(next) }
    }

    /// `v`: viewed, or not; marking one moves on to the next not viewed, as
    /// GitHub folds it away.
    package func toggleViewed(_ path: String? = nil) {
        guard let path = path ?? selected else { return }
        if viewed.contains(path) {
            viewed.remove(path)
            return
        }
        viewed.insert(path)
        guard path == selected, let index = files.firstIndex(where: { $0.path == path }) else { return }
        let after = files[(index + 1)...] + files[..<index]
        let filter = fileFilter
        if let next = after.first(where: { !viewed.contains($0.path) && filter.matches($0, viewed: viewed) }) { select(next.path) }
    }

    /// Where each change in the shown file starts: a run of added or removed
    /// lines, by its first line's id.
    package var changes: [Int] {
        guard let selected, let diff = diffs[selected] else { return [] }
        var starts: [Int] = []
        var inChange = false
        for line in diff.lines {
            let changed = line.kind == .added || line.kind == .removed
            if changed, !inChange { starts.append(line.id) }
            inChange = changed
        }
        return starts
    }

    /// `n`/`p`: the next or previous change in the file; past the last, the
    /// next file's first.
    package func moveToChange(by step: Int) {
        let starts = changes
        let current = scrollTarget.flatMap { starts.firstIndex(of: $0) }
        let next = current.map { $0 + step } ?? (step > 0 ? 0 : starts.count - 1)
        if starts.indices.contains(next) {
            scrollTarget = starts[next]
        } else if step > 0, current != nil || starts.isEmpty {
            selectFile(by: 1)
        }
    }

    // MARK: Lines picked, notes

    /// A click on a line's number in the shown file; ⇧ stretches the pick.
    package func pickLine(_ id: Int, extending: Bool) {
        guard let selected else { return }
        lineSelection = ReviewLineSelection.picking(id, in: selected, extending: extending, from: lineSelection)
        draftProblem = nil
    }

    package func clearLineSelection() {
        lineSelection = nil
        draft = ""
        draftProblem = nil
    }

    /// The picked lines, in the diff's order.
    package var selectedLines: [DiffLine] {
        guard let lineSelection, let diff = diffs[lineSelection.path] else { return [] }
        return diff.lines.filter { lineSelection.range.contains($0.id) }
    }

    /// What Copy (⌘C) puts on the pasteboard; nil with nothing picked.
    package var copyText: String? {
        let text = ReviewNotes.copyText(selectedLines)
        return text.isEmpty ? nil : text
    }

    /// The draft as a note on the picked lines; the pick and the draft
    /// cleared for the next. False when nothing is picked or said.
    @discardableResult
    package func addNote() -> Bool {
        guard let lineSelection else { return false }
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        let note = ReviewNote(path: lineSelection.path, lines: selectedLines, text: text)
        guard !text.isEmpty, !note.lines.isEmpty else { return false }
        notes.append(note)
        clearLineSelection()
        return true
    }

    package func removeNote(_ id: UUID) { notes.removeAll { $0.id == id } }
    package func clearNotes() { notes = [] }

    /// Every note as the one brief an agent gets.
    package var notesBrief: String { ReviewNotes.brief(notes, reviewing: title) }

    // MARK: A pull request's review (GIT-G3)

    /// Whether comments on lines can go to GitHub: a pull request's review.
    package var pullRequestNumber: Int? {
        if case .pullRequest(let number) = source { number } else { nil }
    }

    /// The threads read again (after a review was posted too); not worth
    /// failing the review for.
    package func loadThreads(_ number: Int? = nil) async {
        guard let number = number ?? pullRequestNumber,
            let data = try? await GitHub.run(["api", "repos/{owner}/{repo}/pulls/\(number)/comments", "--paginate"], in: root),
            let read = try? ReviewThread.parse(data)
        else { return }
        threads = read
        placedThreads = diffs.mapValues { _ in [:] }
        for (path, diff) in diffs { placedThreads[path] = ReviewComments.placed(read, path: path, lines: diff.lines) }
    }

    /// The draft as a comment on the picked lines, kept for the review —
    /// or why GitHub wouldn't take it there.
    @discardableResult
    package func addDraftComment() -> Bool {
        draftProblem = nil
        guard pullRequestNumber != nil, let lineSelection else { return false }
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return false }
        switch ReviewComments.anchor(selectedLines) {
        case .failure(let refusal):
            draftProblem = refusal.message
            return false
        case .success(let anchor):
            drafts.append(ReviewDraftComment(path: lineSelection.path, anchor: anchor, body: text))
            clearLineSelection()
            return true
        }
    }

    package func removeDraftComment(_ id: UUID) { drafts.removeAll { $0.id == id } }
    /// Posted: they are GitHub's now.
    package func clearDraftComments() { drafts = [] }
}
