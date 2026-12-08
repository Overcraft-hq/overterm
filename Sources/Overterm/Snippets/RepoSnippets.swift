import Foundation

/// The selected tab's repository's snippets (EDIT-N6): its
/// `.overterm/snippets.json`, read while the Snippets panel shows it —
/// and followed there, the checkout watched for that one file — or once,
/// when ⌘K or Run… asks. A tab in no checkout has none. Overterm writes the
/// file only when the person says so (`RepoSnippetFile.add`, asked first);
/// an agent has no tool for it.
@MainActor
package final class RepoSnippets: ObservableObject {
    /// What the panel shows of the file.
    package enum State: Equatable {
        /// No checkout, or not read yet.
        case none
        case missing
        case loaded(RepoSnippetFile.Contents)
        /// Its JSON doesn't read: said, with the line and column.
        case broken(RepoSnippetFile.Problem)
        /// There but not read: a link, too large.
        case refused(String)
    }

    /// The checkout's root; nil when the selected tab is in none.
    @Published package private(set) var root: URL?
    /// What the label says: the repository's name.
    @Published package private(set) var label: String?
    @Published package private(set) var state: State = .none
    /// The panel shows the list: read, and followed.
    package private(set) var visible = false
    private var watcher: DirectoryWatcher?
    private var watchedRoot: URL?

    package init() {}

    /// The selected tab's checkout, and the name to label it with.
    package func follow(root: URL?, label: String? = nil) {
        let root = root?.standardizedFileURL
        let label = root.map { label ?? $0.lastPathComponent }
        if self.label != label { self.label = label }
        guard root != self.root else { return }
        self.root = root
        if state != .none { state = .none }
        update()
    }

    /// The panel on screen, or not: while it is, the file is followed.
    package func setVisible(_ visible: Bool) {
        guard visible != self.visible else { return }
        self.visible = visible
        update()
    }

    private func update() {
        guard visible, let root else {
            watcher = nil
            watchedRoot = nil
            return
        }
        reload()
        guard watchedRoot != root else { return }
        // The checkout's folder events: `.overterm/` made, or the file in
        // it written. Anything else in the checkout is left alone.
        // FSEvents says the real path (`/private/var/…`), which
        // `resolvingSymlinksInPath` takes `/private` back off: realpath's.
        let real = Self.realPath(root.path)
        let folder = real + "/" + RepoSnippetFile.folderName
        watchedRoot = root
        watcher = DirectoryWatcher(root: root, latency: 0.2) { [weak self] paths in
            let relevant = paths.contains { path in
                let trimmed = path.hasSuffix("/") ? String(path.dropLast()) : path
                return trimmed == real || trimmed == folder || trimmed.hasPrefix(folder + "/")
            }
            if relevant { self?.reload() }
        }
    }

    private nonisolated static func realPath(_ path: String) -> String {
        guard let resolved = realpath(path, nil) else { return path }
        defer { free(resolved) }
        return String(cString: resolved)
    }

    /// Reads the file again (on screen: what the watcher does).
    package func reload() {
        guard let root else {
            if state != .none { state = .none }
            return
        }
        let read: State =
            switch RepoSnippetFile.read(in: root) {
            case .missing: .missing
            case .contents(let contents): .loaded(contents)
            case .broken(let problem): .broken(problem)
            case .refused(let why): .refused(why)
            }
        if read != state { state = read }
    }

    /// The snippets now — read once when the panel isn't following them.
    package func current() -> [Snippet] {
        if !visible { reload() }
        return snippets
    }

    /// The file's snippets as the panel and ⌘K use them, in its order.
    package var snippets: [Snippet] {
        guard let root, case .loaded(let contents) = state else { return [] }
        return Self.snippets(contents.snippets, root: root)
    }

    /// Each as a `Snippet`, its id the same for the same entry of the same
    /// checkout — so the keyboard's place survives a reread. Pure.
    package nonisolated static func snippets(_ entries: [RepoSnippet], root: URL) -> [Snippet] {
        entries.enumerated().map { index, entry in
            Snippet(id: stableID(root.path, index, entry.name, entry.command), name: entry.name, command: entry.command)
        }
    }

    /// What the panel lists, the filter applied: under their groups, those
    /// with none first, each group where it first appears in the file.
    package func groups(filter: String) -> [(group: String?, snippets: [Snippet])] {
        guard let root, case .loaded(let contents) = state else { return [] }
        let pairs = zip(contents.snippets, Self.snippets(contents.snippets, root: root)).map { $0 }
        let kept = Set(SnippetStore.matching(pairs.map(\.1), filter: filter).map(\.id))
        return RepoSnippetFile.grouped(pairs.filter { kept.contains($0.1.id) }, by: \.0.group).map { ($0.group, $0.snippets.map(\.1)) }
    }

    /// The entry a converted snippet came from, for its description and group.
    package func entry(for snippet: Snippet) -> RepoSnippet? {
        guard let root, case .loaded(let contents) = state else { return nil }
        let ids = Self.snippets(contents.snippets, root: root).map(\.id)
        return ids.firstIndex(of: snippet.id).map { contents.snippets[$0] }
    }

    /// Whether `snippet` is one of the file's.
    package func contains(_ snippet: Snippet) -> Bool { entry(for: snippet) != nil }

    /// Where the file is, when there is a checkout.
    package var fileURL: URL? { root.map(RepoSnippetFile.url(in:)) }

    private nonisolated static func stableID(_ parts: Any...) -> UUID {
        // FNV-1a, twice over, into 16 bytes: stable across launches.
        var a: UInt64 = 0xcbf2_9ce4_8422_2325
        var b: UInt64 = 0x8422_2325_cbf2_9ce4
        for byte in parts.map { "\($0)" }.joined(separator: "\u{1F}").utf8 {
            a = (a ^ UInt64(byte)) &* 0x100_0000_01b3
            b = (b ^ UInt64(byte)) &* 0x100_0000_01b3 &+ 1
        }
        var bytes = [UInt8](repeating: 0, count: 16)
        for i in 0..<8 {
            bytes[i] = UInt8(truncatingIfNeeded: a >> (8 * UInt64(i)))
            bytes[8 + i] = UInt8(truncatingIfNeeded: b >> (8 * UInt64(i)))
        }
        return UUID(
            uuid: (
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9], bytes[10], bytes[11],
                bytes[12], bytes[13], bytes[14], bytes[15]
            ))
    }

    // MARK: Writing, asked

    /// The question before `snippet` is written into the checkout's file:
    /// it is the repository's, committed and shared, and the file — or its
    /// folder — is made when there is none.
    package static func question(
        for snippet: RepoSnippet, repository: String, fileExists: Bool, moving: Bool
    ) -> WriteConfirmation {
        var detail =
            "It is added at the end of \(RepoSnippetFile.relativePath) in \(repository) — a file in the repository: committed, it is shared with everyone who clones it. The rest of the file is kept as it is."
        if !fileExists { detail += " The file isn't there yet: \(RepoSnippetFile.relativePath) is made." }
        if moving { detail += " Once it is written, it leaves your own snippets." }
        detail += "\n\n" + snippet.command
        return WriteConfirmation(
            title: "\(moving ? "Move" : "Save") “\(snippet.name)” to \(repository)’s snippets?", detail: detail,
            button: moving ? "Move to Repository" : "Save to Repository")
    }

    /// Asks, then writes `snippet` into the checkout's file and reads it
    /// again. `asked` false: the person said no. Else `failure` is why
    /// nothing was written — a file that won't take it is said without
    /// asking — or nil: written.
    package func add(
        _ snippet: RepoSnippet, moving: Bool = false, asking ask: @MainActor (WriteConfirmation) async -> Bool
    ) async -> (asked: Bool, failure: RepoSnippetFile.WriteError?) {
        guard let root, let label else { return (false, .refused("The selected tab is in no checkout.")) }
        // A file that won't take it is said before anything is asked.
        switch RepoSnippetFile.read(in: root) {
        case .broken(let problem): return (true, .broken(problem))
        case .refused(let why): return (true, .refused(why))
        case .contents(let contents) where contents.snippets.contains(where: { $0.name == snippet.name && $0.command == snippet.command }):
            return (true, .alreadyThere)
        default: break
        }
        let exists = FileManager.default.fileExists(atPath: RepoSnippetFile.url(in: root).path)
        guard await ask(Self.question(for: snippet, repository: label, fileExists: exists, moving: moving)) else { return (false, nil) }
        // The checkout may have changed while the question was up: written
        // where it was asked about.
        let result = RepoSnippetFile.add(snippet, in: root)
        if self.root == root { reload() }
        switch result {
        case .success: return (true, nil)
        case .failure(let error): return (true, error)
        }
    }
}
