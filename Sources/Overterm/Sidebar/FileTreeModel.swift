import Foundation

package struct FileEntry: Hashable {
    package let url: URL
    /// A symbolic link's is its target's: `ln -s ../shared shared` is a
    /// folder that opens, not a file.
    package let isDirectory: Bool
    /// A symbolic link's target as it was written; nil for anything else.
    package var linkTarget: String? = nil
    /// A link whose target isn't there.
    package var isBrokenLink = false
    /// Stored, not derived: URL.lastPathComponent is slow enough that
    /// sorting a 1000-entry folder (twice per comparison) took ~90 ms on
    /// the main thread.
    package let name: String

    package init(url: URL, isDirectory: Bool) {
        self.url = url
        self.isDirectory = isDirectory
        name = url.lastPathComponent
    }
}

/// One visible line of the tree: the outline flattened, so the view is a
/// plain list and expanding a folder is an array splice, not a view rebuild.
package struct FileRow: Identifiable, Hashable {
    package let entry: FileEntry
    package let depth: Int
    package let isExpanded: Bool
    /// Matched by .gitignore — shown dimmed, not hidden.
    package let isIgnored: Bool
    package var id: URL { entry.url }

    /// What VoiceOver says of the row (EDIT-U1): its name, a folder open or
    /// closed, what git says of it, a link's target, ignored. Pure.
    package func accessibilityLabel(mark: FileMark?) -> String {
        var parts = [entry.name]
        if entry.isDirectory { parts.append(isExpanded ? "folder, expanded" : "folder, collapsed") }
        if let mark {
            if entry.isDirectory {
                parts.append("has changes")
            } else {
                switch mark {
                case .modified: parts.append("modified")
                case .added: parts.append("added")
                case .untracked: parts.append("untracked")
                case .conflicted: parts.append("conflicted")
                }
            }
        }
        if let target = entry.linkTarget { parts.append("link to \(target)" + (entry.isBrokenLink ? ", missing" : "")) }
        if isIgnored { parts.append("ignored") }
        return parts.joined(separator: ", ")
    }
}

/// The file tree for one root directory. Folders are listed lazily, when
/// first expanded, and cached; a watcher on the root drops the cached
/// listing of any folder that changes, so the tree stays live.
@MainActor
package final class FileTreeModel: ObservableObject {
    package init() {}

    @Published package private(set) var root: URL?
    @Published package private(set) var rows: [FileRow] = []
    @Published package var selection: URL?
    /// What git says of the rows, from the window's `DiffModel` (`setChanges`).
    @Published package private(set) var marks = FileTreeMarks.empty
    /// The header's "Changed only": the changed files under their folders.
    @Published package var changedOnly = false

    private var expanded: Set<URL> = []
    private var listings: [URL: [FileEntry]] = [:]
    /// Each listed folder by its real path — what FSEvents reports — so an
    /// event is one lookup. Matching by standardizing URLs cost a stat per
    /// event per listing: a tab in ~ ran the app at 35-40% CPU while
    /// ~/Library churned.
    private var listedByRealPath: [String: URL] = [:]
    /// Expanded folders per root, so hopping between tabs in different repos
    /// comes back to the tree as you left it.
    private var expandedByRoot: [URL: Set<URL>] = [:]
    private var watcher: DirectoryWatcher?
    /// Entries git ignores, filled in per folder as it is listed.
    private var ignored: Set<URL> = []
    /// Folders whose entries have been (or are being) asked about.
    private var ignoreChecked: Set<URL> = []
    /// Each listed folder's .gitignore as it was when listed (nil: none).
    private var gitignoreDates: [URL: Date?] = [:]
    /// What an invalidated folder held, until it is listed again: listed the
    /// same — FSEvents rescans folders nothing changed in, the root with
    /// MustScanSubDirs whenever it dropped events — git isn't asked again.
    /// A main thread fallen behind (a napped app) got a hundred such rescans
    /// in 8 s; each re-asked git and redrew every row, which slowed it more.
    private var replaced: [URL: Listed] = [:]
    private struct Listed: Equatable {
        let entries: [FileEntry]
        let gitignore: Date?

        package init(entries: [FileEntry], gitignore: Date?) {
            self.entries = entries
            self.gitignore = gitignore
        }
    }
    /// `check-ignore` runs started — what the tests count.
    package private(set) var ignoreChecks = 0

    /// Noise that is never what you are looking for in a tree.
    private static let hiddenNames: Set<String> = [".git", ".DS_Store"]

    package func setRoot(_ url: URL?) {
        guard url != root else { return }
        if let root { expandedByRoot[root] = expanded }
        root = url
        expanded = url.flatMap { expandedByRoot[$0] } ?? []
        listings = [:]
        listedByRealPath = [:]
        ignored = []
        ignoreChecked = []
        gitignoreDates = [:]
        replaced = [:]
        selection = nil
        rebuild()
        watcher?.stop()
        watcher = url.flatMap { DirectoryWatcher(root: $0) { [weak self] in self?.invalidate(paths: $0) } }
    }

    /// Forgets the cached listings of `directories` and rebuilds, if any of
    /// them was listed. Changes under .git (constant while git works) and in
    /// folders never opened cost nothing.
    package func invalidate(_ directories: [URL]) {
        invalidate(paths: directories.map(\.path))
    }

    /// The watcher's form: FSEvents paths, possibly with a trailing slash.
    /// Only a listed folder costs more than a dictionary lookup — .git and
    /// its insides are never listed, so they drop out here too.
    package func invalidate(paths: [String]) {
        let stale = Set(
            paths.compactMap { path -> URL? in
                if let dir = listedByRealPath[path] { return dir }
                // /var and /tmp are /private/var and /private/tmp — no stat needed.
                return path.hasPrefix("/var/") || path.hasPrefix("/tmp/") ? listedByRealPath["/private" + path] : nil
            })
        guard !stale.isEmpty else { return }
        for dir in stale {
            if let entries = listings[dir] { replaced[dir] = Listed(entries: entries, gitignore: gitignoreDates[dir] ?? nil) }
            listings[dir] = nil
            listedByRealPath = listedByRealPath.filter { $0.value != dir }
        }
        // A deleted folder that was expanded would otherwise stay "open".
        expanded = expanded.filter { FileManager.default.fileExists(atPath: $0.path) }
        rebuild()
    }

    package func toggle(_ row: FileRow) {
        guard row.entry.isDirectory else { return }
        if expanded.contains(row.entry.url) {
            expanded.remove(row.entry.url)
        } else {
            expanded.insert(row.entry.url)
        }
        rebuild()
    }

    // MARK: Git's marks (EDIT-G6)

    /// The checkout's changes as `DiffModel` has them — no git call here.
    /// Only for the tree's own checkout: another one's paths mean nothing.
    package func setChanges(_ changed: [ChangedFile], root changesRoot: URL?) {
        let same = changesRoot.map { $0.standardizedFileURL.path } == root?.standardizedFileURL.path
        let new = same ? FileTreeMarks(root: changesRoot, changed: changed) : .empty
        if new != marks { marks = new }
    }

    /// "Changed only"'s rows: every changed file, its folders open.
    package var changedRows: [FileRow] {
        guard let root else { return [] }
        return marks.changedRows().map { row in
            let url = root.appendingPathComponent(row.path, isDirectory: row.isDirectory)
            return FileRow(entry: FileEntry(url: url, isDirectory: row.isDirectory), depth: row.depth, isExpanded: row.isDirectory, isIgnored: false)
        }
    }

    /// The rows on screen: the tree, or the changed ones.
    package var visibleRows: [FileRow] { changedOnly ? changedRows : rows }

    // MARK: Following the editor (EDIT-U2)

    /// The deepest a reveal opens: past this a path is not a checkout's.
    package static let revealDepth = 64

    /// Opens the folders down to `url` and selects its row (the view
    /// scrolls to the selection). Walked down from the root by the
    /// listings' own entries, so it never walks up and stops at the path's
    /// end. False when `url` isn't under the tree's root.
    @discardableResult
    package func reveal(_ url: URL) -> Bool {
        guard let root, let relative = FileTreeMarks.relative(url.standardizedFileURL.path, to: root.standardizedFileURL.path) else { return false }
        let components = relative.split(separator: "/").map(String.init)
        guard !components.isEmpty, components.count <= Self.revealDepth else { return false }
        if changedOnly, marks.files[relative] == nil { changedOnly = false }
        var dir = root
        var target: URL?
        for (index, name) in components.enumerated() {
            guard let entry = listing(of: dir).first(where: { $0.name == name }) else { break }
            if index == components.count - 1 {
                target = entry.url
            } else {
                guard entry.isDirectory else { break }
                expanded.insert(entry.url)
                dir = entry.url
            }
        }
        rebuild()
        guard let target else { return false }
        if changedOnly {
            selection = changedRows.first { $0.entry.url.standardizedFileURL.path == target.standardizedFileURL.path }?.id ?? target
        } else if selection != target {
            selection = target
        }
        return true
    }

    // MARK: The keyboard (A11Y-U2)

    /// The selected row, if it is on screen.
    package var selectedRow: FileRow? { visibleRows.first { $0.id == selection } }

    /// Gives the sidebar the keyboard — the window's (EDIT-U1).
    package var takeKeyboard: () -> Void = {}

    /// A click on a row: picked, and the keyboard to the tree, as a click
    /// on an Overgit row does — so the arrows go on from there.
    package func clicked(_ row: FileRow) {
        selection = row.id
        takeKeyboard()
    }

    /// ↓/↑ (j/k): the next or previous row — the first when none is picked.
    package func moveSelection(by step: Int) {
        guard !visibleRows.isEmpty else { return }
        guard let at = visibleRows.firstIndex(where: { $0.id == selection }) else {
            selection = (step > 0 ? visibleRows.first : visibleRows.last)?.id
            return
        }
        selection = visibleRows[min(max(at + step, 0), visibleRows.count - 1)].id
    }

    /// →: a closed folder opened; an open one's first child picked.
    package func expandSelection() {
        guard let row = selectedRow, row.entry.isDirectory else { return }
        if !row.isExpanded { return toggle(row) }
        if let at = visibleRows.firstIndex(of: row), at + 1 < visibleRows.count, visibleRows[at + 1].depth > row.depth { selection = visibleRows[at + 1].id }
    }

    /// ←: an open folder closed; anything else's parent folder picked.
    package func collapseSelection() {
        guard let row = selectedRow else { return }
        if row.entry.isDirectory, row.isExpanded, !changedOnly { return toggle(row) }
        guard let at = visibleRows.firstIndex(of: row) else { return }
        if let parent = visibleRows[..<at].last(where: { $0.depth < row.depth }) { selection = parent.id }
    }

    package func collapseAll() {
        expanded = []
        rebuild()
    }

    /// Re-reads every listed folder (keeping what is expanded).
    package func reload() {
        listings = [:]
        listedByRealPath = [:]
        ignoreChecked = []
        gitignoreDates = [:]
        replaced = [:]
        rebuild()
    }

    private func rebuild() {
        guard let root else {
            rows = []
            return
        }
        var result: [FileRow] = []
        func walk(_ dir: URL, depth: Int) {
            for entry in listing(of: dir) {
                let open = entry.isDirectory && expanded.contains(entry.url)
                result.append(FileRow(entry: entry, depth: depth, isExpanded: open, isIgnored: ignored.contains(entry.url)))
                if open { walk(entry.url, depth: depth + 1) }
            }
        }
        walk(root, depth: 0)
        // Unchanged, nothing is redrawn.
        if result != rows { rows = result }
    }

    private func listing(of dir: URL) -> [FileEntry] {
        if let cached = listings[dir] { return cached }
        let keys: [URLResourceKey] = [.isDirectoryKey, .isSymbolicLinkKey]
        // A linked folder is read at its target — Foundation won't list a
        // link as the folder it is ("Not a directory") — its entries named
        // under the link, as they were opened.
        let urls = ((try? FileManager.default.contentsOfDirectory(at: dir.resolvingSymlinksInPath(), includingPropertiesForKeys: keys)) ?? [])
            .map { dir.appendingPathComponent($0.lastPathComponent) }
        let entries =
            urls
            .filter { !Self.hiddenNames.contains($0.lastPathComponent) }
            .map(Self.entry)
            .sorted {
                // Folders first, then a case-insensitive, number-aware name order.
                if $0.isDirectory != $1.isDirectory { return $0.isDirectory }
                return $0.name.localizedStandardCompare($1.name) == .orderedAscending
            }
        listings[dir] = entries
        let gitignore = Self.modified(dir.appendingPathComponent(".gitignore"))
        gitignoreDates[dir] = gitignore
        if replaced.removeValue(forKey: dir) != Listed(entries: entries, gitignore: gitignore) { ignoreChecked.remove(dir) }
        // Under the path as given too (a caller may name it that way), and
        // each with a trailing slash, as FSEvents often reports folders: an
        // event is then a plain lookup, no string trimmed.
        for path in Set([Self.realPath(dir), dir.path]) {
            listedByRealPath[path] = dir
            listedByRealPath[path + "/"] = dir
        }
        checkIgnored(entries, in: dir)
        return entries
    }

    /// An entry as the tree shows it: a symbolic link by what it points to
    /// — its resource values describe the link itself, so a linked folder
    /// listed as a file that wouldn't open — with its target said.
    package nonisolated static func entry(_ url: URL) -> FileEntry {
        let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
        guard values?.isSymbolicLink == true else { return FileEntry(url: url, isDirectory: values?.isDirectory ?? false) }
        var info = stat()
        let exists = stat(url.path, &info) == 0
        var entry = FileEntry(url: url, isDirectory: exists && (info.st_mode & S_IFMT) == S_IFDIR)
        entry.linkTarget = try? FileManager.default.destinationOfSymbolicLink(atPath: url.path)
        entry.isBrokenLink = !exists
        return entry
    }

    /// The path FSEvents reports for `dir`: symlinks resolved, /var as
    /// /private/var (URL.resolvingSymlinksInPath drops that /private).
    package nonisolated static func realPath(_ dir: URL) -> String {
        guard let resolved = realpath(dir.path, nil) else { return dir.path }
        defer { free(resolved) }
        return String(cString: resolved)
    }

    /// A file's modification date, nil when there is none.
    package nonisolated static func modified(_ file: URL) -> Date? {
        var info = stat()
        guard stat(file.path, &info) == 0 else { return nil }
        return Date(timeIntervalSince1970: TimeInterval(info.st_mtimespec.tv_sec) + TimeInterval(info.st_mtimespec.tv_nsec) / 1_000_000_000)
    }

    /// Paths per `check-ignore`, well under Git.maxArguments.
    package static let ignoreBatch = 1000

    /// Asks git which of a folder's entries are ignored — one
    /// `check-ignore` per folder listing — then redraws. Outside a
    /// repository git fails and nothing is dimmed.
    private func checkIgnored(_ entries: [FileEntry], in dir: URL) {
        guard let root, !entries.isEmpty, !ignoreChecked.contains(dir) else { return }
        ignoreChecked.insert(dir)
        ignoreChecks += 1
        let paths = entries.map(\.url.path)
        Task { [weak self] in
            // Exit 1 means "none of these are ignored". Paths come back as
            // given, one per line (-z needs --stdin); quotePath off keeps
            // non-ASCII names unescaped. In batches: a folder of 13 000
            // entries (a temporary folder) as one argument list crashed the
            // app — Git.maxArguments.
            var hits: [URL] = []
            for start in stride(from: 0, to: paths.count, by: Self.ignoreBatch) {
                let batch = Array(paths[start..<min(start + Self.ignoreBatch, paths.count)])
                guard
                    let output = try? await Git.run(
                        ["-c", "core.quotePath=false", "check-ignore", "--"] + batch, in: root, success: [0, 1])
                else { return }
                hits += output.split(separator: "\n").map { URL(fileURLWithPath: String($0)) }
            }
            guard let self, self.root == root else { return }
            let before = self.ignored.count
            self.ignored.formUnion(hits)
            if self.ignored.count != before { self.rebuild() }
        }
    }

    /// The directory a tree should show for a shell's cwd: the enclosing git
    /// checkout's top level (a worktree's `.git` is a file, which counts), or
    /// the cwd itself outside of one. Home is never promoted to a root — a
    /// dotfiles repo in ~ would otherwise capture every tab.
    package nonisolated static func treeRoot(for cwd: String) -> URL {
        let start = URL(fileURLWithPath: cwd).standardizedFileURL
        let home = FileManager.default.homeDirectoryForCurrentUser.standardizedFileURL
        var dir = start
        while dir.path != "/" && dir != home {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent(".git").path) { return dir }
            dir = dir.deletingLastPathComponent()
        }
        return start
    }
}
