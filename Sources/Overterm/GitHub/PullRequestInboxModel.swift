import AppKit
import Combine
import Foundation

extension PullRequestInboxRow: ResourceTableRow {
    package var height: CGFloat { 26 }
}

/// What the inbox's verbs do, as the window wires them.
@MainActor
package struct PullRequestInboxActions {
    /// In the Pull Request pane of the window whose tab is in `checkout`.
    package var openInPane: (PullRequestInboxRow, URL) -> Void = { _, _ in }
    /// As a review tab (⇧⌘R's pull request) in `checkout`.
    package var review: (PullRequestInboxRow, URL) -> Void = { _, _ in }
    /// Check Out in a New Worktree…, asked first, from `checkout`'s repository.
    package var checkOut: (PullRequestInboxRow, URL) -> Void = { _, _ in }
    /// github.com in the default browser.
    package var openOnGitHub: (URL) -> Void = { url in NSWorkspace.shared.open(url) }
    package var copy: (String) -> Void = { text in
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    package init() {}
}

/// The cross-repository pull request inbox, one for the app: whatever
/// window shows the page, one answer (`PullRequestInbox`). It reads only
/// while a window shows the page — on showing, if the last answer is over
/// a minute old, then every two minutes while it stays shown — and never
/// while no window does. One `gh api graphql` call a read, every row in
/// it. The open checkouts' repositories (their `git remote -v`, local,
/// kept by folder) say which rows open in a window and, scoped to them,
/// what is asked. "Last looked" is kept by pull request id and
/// `updatedAt` only, in Overterm's support folder (`PullRequestInboxSeen`).
@MainActor
package final class PullRequestInboxModel: ObservableObject {
    package static let shared = PullRequestInboxModel()

    package enum Phase: Equatable {
        case idle, loading, loaded
        case failed(String)
    }

    /// The answer stands this long when the page shows again.
    package static let maxAge: TimeInterval = 60
    /// While shown, asked again this often.
    package static let interval: TimeInterval = 120

    @Published package private(set) var phase: Phase = .idle
    @Published package private(set) var rows: [PullRequestInboxRow] = []
    @Published package private(set) var viewer: String?
    @Published package private(set) var truncated: [PullRequestInbox.Reason] = []
    @Published package private(set) var scope: PullRequestInbox.Scope = .all
    /// Why nothing was asked (a scope with nothing in it).
    @Published package private(set) var nothingToAsk: String?
    @Published package private(set) var seen: PullRequestInboxSeen
    @Published package private(set) var readAt: Date?
    @Published package var selection: Set<String> = []
    @Published package var sort: ResourceSort?
    @Published package var filter = ""

    /// gh's answers asked for: the tests' and the scenario's count.
    package private(set) var calls = 0

    package var actions = PullRequestInboxActions()
    /// The open windows' checkouts, the window that asks first.
    package var openCheckouts: () -> [URL] = { [] }

    /// Who shows it now (windows, by identity): visible while any does.
    private var shownBy: Set<ObjectIdentifier> = []
    package var visible: Bool { !shownBy.isEmpty }

    private let run: @MainActor ([String]) async throws -> Data
    private let remotes: @MainActor (URL) async -> [String]
    private let seenFile: URL?
    private var task: Task<Void, Never>?
    private var timer: Timer?
    /// By standardized checkout folder: its GitHub repositories (`owner/name`).
    private var repositoriesByCheckout: [String: [String]] = [:]

    package init(
        run: (@MainActor ([String]) async throws -> Data)? = nil, remotes: (@MainActor (URL) async -> [String])? = nil,
        seenFile: URL? = AppEnvironment.pullRequestInboxFile
    ) {
        self.run = run ?? { arguments in try await GitHub.run(arguments, in: FileManager.default.temporaryDirectory, timeout: 30) }
        self.remotes = remotes ?? { checkout in await Self.gitHubRepositories(of: checkout) }
        self.seenFile = seenFile
        seen = PullRequestInboxSeen.decoded(seenFile.flatMap { try? Data(contentsOf: $0) })
    }

    // MARK: Showing

    /// A window began or stopped showing the page.
    package func setShown(_ shown: Bool, by owner: ObjectIdentifier) {
        let was = visible
        if shown { shownBy.insert(owner) } else { shownBy.remove(owner) }
        guard visible != was else { return }
        if visible {
            readIfStale()
            timer = Timer.scheduledTimer(withTimeInterval: Self.interval, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.refresh() }
            }
        } else {
            timer?.invalidate()
            timer = nil
        }
    }

    package func readIfStale(now: Date = Date()) {
        guard visible else { return }
        if let readAt, now.timeIntervalSince(readAt) < Self.maxAge, phase == .loaded { return }
        refresh()
    }

    /// Asks gh now — only while shown; hidden, nothing is read.
    package func refresh() {
        guard visible else { return }
        task?.cancel()
        task = Task { [weak self] in await self?.read() }
    }

    /// The read going, if any, done (tests, scenarios).
    package func settled() async { await task?.value }

    /// The read itself, awaited (tests).
    package func read() async {
        guard visible else { return }
        phase = .loading
        let checkouts = openCheckouts()
        var repositories: [String] = []
        for checkout in checkouts {
            let key = checkout.standardizedFileURL.path
            if repositoriesByCheckout[key] == nil { repositoriesByCheckout[key] = await remotes(checkout) }
            for name in repositoriesByCheckout[key] ?? [] where !repositories.contains(where: { $0.caseInsensitiveCompare(name) == .orderedSame }) {
                repositories.append(name)
            }
        }
        guard !Task.isCancelled else { return }
        let settings = Settings.shared
        let scope = PullRequestInbox.Scope.from(
            setting: settings.string("general.prInboxScope"), organizations: settings.value("general.prInboxOrgs")?.list ?? [], checkouts: repositories)
        self.scope = scope
        guard let arguments = PullRequestInbox.arguments(scope: scope) else {
            nothingToAsk = scope.nothingToAsk
            rows = []
            truncated = []
            readAt = Date()
            phase = .loaded
            return
        }
        nothingToAsk = nil
        calls += 1
        do {
            let answer = try PullRequestInbox.parse(try await run(arguments))
            guard !Task.isCancelled else { return }
            rows = answer.rows
            viewer = answer.viewer
            truncated = answer.truncated
            readAt = Date()
            phase = .loaded
            selection.formIntersection(Set(rows.map(\.id)))
        } catch is CancellationError {
            return
        } catch {
            guard !Task.isCancelled else { return }
            phase = .failed(error.localizedDescription)
        }
    }

    /// Every window has let it go: nothing kept going.
    package func close(by owner: ObjectIdentifier) { setShown(false, by: owner) }

    // MARK: Rows

    package func isUnread(_ row: PullRequestInboxRow) -> Bool { seen.isUnread(row) }

    package var unreadCount: Int { rows.filter(isUnread).count }

    /// The list now: filtered, in the column's order or the inbox's own.
    package func shownRows() -> [PullRequestInboxRow] {
        let words = filter.lowercased().split(whereSeparator: \.isWhitespace).map(String.init)
        let kept =
            words.isEmpty
            ? rows
            : rows.filter { row in
                let haystack = [row.repository, "#\(row.number)", row.title, row.author, row.why, row.standing].joined(separator: " ").lowercased()
                return words.allSatisfy { haystack.contains($0) }
            }
        guard let sort else { return kept }
        switch sort.column {
        case "updated": return sort.sorted(kept) { $0.updated }
        case "number": return sort.sorted(kept) { $0.number }
        case "unread": return sort.sorted(kept) { self.isUnread($0) ? 0 : 1 }
        default: return sort.sorted(kept) { $0.cell(sort.column) }
        }
    }

    /// Looked at: unread no more until it changes again.
    package func markRead(_ ids: Set<String>) {
        let looked = rows.filter { ids.contains($0.id) }
        guard !looked.isEmpty else { return }
        seen.look(at: looked)
        save()
    }

    package func markAllRead() { markRead(Set(rows.map(\.id))) }

    private func save() {
        guard let seenFile, let data = seen.encoded() else { return }
        try? FileManager.default.createDirectory(at: seenFile.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: seenFile, options: .atomic)
    }

    // MARK: Checkouts

    /// An open checkout of `repository` (`owner/name`), as last read.
    package func checkout(of repository: String) -> URL? {
        let open = openCheckouts()
        for checkout in open {
            let names = repositoriesByCheckout[checkout.standardizedFileURL.path] ?? []
            if names.contains(where: { $0.caseInsensitiveCompare(repository) == .orderedSame }) { return checkout }
        }
        return nil
    }

    /// A checkout's GitHub repositories: every remote on github.com, its
    /// URL read without credentials (`GitRemoteURL`). Local git, never gh.
    package static func gitHubRepositories(of checkout: URL) async -> [String] {
        guard let output = try? await Git.run(["remote", "-v"], in: checkout, timeout: 10) else { return [] }
        return repositories(fromRemotes: output)
    }

    /// `git remote -v`'s lines → `owner/name`s on github.com, each once. Pure.
    package static func repositories(fromRemotes output: String) -> [String] {
        var names: [String] = []
        for line in output.split(separator: "\n") {
            let fields = line.split(whereSeparator: { $0 == "\t" || $0 == " " })
            guard fields.count >= 2, let remote = GitRemoteURL(String(fields[1])), remote.host == "github.com",
                PullRequestInbox.isRepository(remote.path),
                !names.contains(where: { $0.caseInsensitiveCompare(remote.path) == .orderedSame })
            else { continue }
            names.append(remote.path)
        }
        return names
    }

    // MARK: Verbs

    /// A row's verbs: opened where its checkout is open, else on GitHub.
    package func verbs(for ids: Set<String>) -> [ResourceVerb] {
        let picked = rows.filter { ids.contains($0.id) }
        guard let row = picked.first else { return [] }
        let actions = actions
        guard picked.count == 1 else {
            return [ResourceVerb(title: "Mark as Read", symbol: "envelope.open", key: "m") { [weak self] in self?.markRead(ids) }]
        }
        var verbs: [ResourceVerb] = []
        let checkout = checkout(of: row.repository)
        if let checkout {
            verbs.append(
                ResourceVerb(title: "Open in Pull Request Pane", label: "Open", symbol: "arrow.triangle.pull", place: .button, key: "↩") { [weak self] in
                    self?.markRead([row.id])
                    actions.openInPane(row, checkout)
                })
            verbs.append(
                ResourceVerb(title: "Open in Review Tab", label: "Review", symbol: "doc.text.magnifyingglass", place: .button, key: "r") { [weak self] in
                    self?.markRead([row.id])
                    actions.review(row, checkout)
                })
        }
        verbs.append(
            ResourceVerb(
                title: "Open on GitHub", label: "GitHub", symbol: "safari", place: checkout == nil ? .button : .more, key: checkout == nil ? "↩" : "o",
                unavailable: row.url == nil ? "GitHub gave no link" : nil
            ) { [weak self] in
                guard let url = row.url else { return }
                self?.markRead([row.id])
                actions.openOnGitHub(url)
            })
        verbs.append(
            ResourceVerb(
                title: "Check Out in a New Worktree…", label: "Check Out", symbol: "arrow.down.to.line", key: "c",
                unavailable: checkout == nil ? "No open checkout of \(row.repository)" : row.branch.isEmpty ? "GitHub gave no branch" : nil
            ) {
                if let checkout { actions.checkOut(row, checkout) }
            })
        verbs.append(ResourceVerb(title: "Mark as Read", symbol: "envelope.open", key: "m", group: 1) { [weak self] in self?.markRead([row.id]) })
        if let url = row.url {
            verbs.append(ResourceVerb(title: "Copy Link", symbol: "link", group: 1) { actions.copy(url.absoluteString) })
        }
        return verbs
    }

    /// A key on the list: the selected row's verb.
    package func press(_ characters: String) -> Bool {
        let key = characters == "\r" ? "↩" : characters
        if key == "R" {
            refresh()
            return true
        }
        guard let verb = verbs(for: selection).first(where: { $0.key == key }), verb.unavailable == nil else { return false }
        verb.perform()
        return true
    }

    /// The header's sentence: "3 to review · 2 yours, 1 failing CI, 1 ready to merge · 4 unread".
    package func summary() -> String {
        var parts: [String] = []
        let review = rows.filter { $0.reasons.contains(.reviewRequested) }.count
        parts.append("\(review) to review")
        let mine = rows.filter { $0.reasons.contains(.authored) }
        var yours = "\(mine.count) yours"
        let failing = mine.filter { $0.ci == .failing }.count
        let ready = mine.filter { $0.standing == "Ready to merge" }.count
        let blocked = mine.filter(\.isBlocked).count
        if failing > 0 { yours += ", \(failing) failing CI" }
        if blocked > failing { yours += ", \(blocked) blocked" }
        if ready > 0 { yours += ", \(ready) ready to merge" }
        parts.append(yours)
        let other = rows.count - rows.filter { $0.reasons.contains(.reviewRequested) || $0.reasons.contains(.authored) }.count
        if other > 0 { parts.append("\(other) mentioned or assigned") }
        let unread = unreadCount
        if unread > 0 { parts.append("\(unread) unread") }
        return parts.joined(separator: " · ")
    }
}

extension PullRequestInboxRow {
    /// A column's text.
    package func cell(_ column: String) -> String {
        switch column {
        case "repository": repository
        case "number": "#\(number)"
        case "title": title
        case "author": author
        case "why": why
        case "standing": standing
        case "review": reviewSaid
        case "ci": ci.said
        case "mergeable": mergeableSaid
        case "updated": updatedAt
        default: ""
        }
    }
}

extension PullRequestInbox {
    /// The page's columns.
    package static let columns: [ResourceColumn] = [
        ResourceColumn(id: "unread", title: "", width: 22, minWidth: 22, help: "Changed since you last looked"),
        ResourceColumn(id: "repository", title: "Repository", width: 160, minWidth: 80),
        ResourceColumn(id: "number", title: "#", width: 56, minWidth: 40),
        ResourceColumn(id: "title", title: "Title", width: 300, minWidth: 100),
        ResourceColumn(id: "author", title: "Author", width: 110, minWidth: 60),
        ResourceColumn(id: "why", title: "Why", width: 130, minWidth: 60, help: "Review requested (of you or a team of yours), yours, mentioned or assigned"),
        ResourceColumn(id: "standing", title: "Stands", width: 130, minWidth: 60, help: "Draft, conflicts, CI failing, changes requested, blocked or ready to merge"),
        ResourceColumn(id: "review", title: "Review", width: 120, minWidth: 60),
        ResourceColumn(id: "ci", title: "CI", width: 70, minWidth: 40),
        ResourceColumn(id: "mergeable", title: "Mergeable", width: 80, minWidth: 50),
        ResourceColumn(id: "updated", title: "Updated", width: 90, minWidth: 50),
    ]
}
