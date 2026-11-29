import Foundation

/// The conflicts a stopped merge, rebase, cherry-pick or revert left
/// (GIT-U5): read with each refresh, only while a path is or was in
/// conflict — one `rev-parse` a checkout for its git directory, then files
/// git wrote and the conflicted files' markers, off the main thread.
extension DiffModel {
    struct ConflictRead: Sendable {
        var operation: GitInProgress?
        var listed: [String] = []
        var markers: [String: ConflictMarkers.Count] = [:]
    }

    /// Nil: nothing is in conflict and nothing was.
    func readConflicts(in root: URL, files: [ChangedFile], head: String?) async -> ConflictRead? {
        let unmerged = files.filter { $0.kind == .conflicted }
        let seen = conflictsSeen[root].flatMap { $0.head == head ? $0.paths : nil } ?? []
        guard !unmerged.isEmpty || !seen.isEmpty else { return nil }
        var gitDirectory = gitDirectories[root]
        if gitDirectory == nil, let answer = try? await Git.run(["rev-parse", "--absolute-git-dir"], in: root) {
            let path = answer.trimmingCharacters(in: .whitespacesAndNewlines)
            if !path.isEmpty {
                gitDirectory = URL(fileURLWithPath: path)
                gitDirectories[root] = gitDirectory
            }
        }
        let withMarkers = unmerged.filter { MergeConflict($0)?.hasMarkers ?? true }.map(\.path)
        return await Task.detached(priority: .userInitiated) {
            var read = ConflictRead()
            if let gitDirectory {
                read.operation = GitInProgress.read(gitDir: gitDirectory)
                if read.operation != nil,
                    let text = try? String(contentsOf: gitDirectory.appendingPathComponent("MERGE_MSG"), encoding: .utf8)
                {
                    read.listed = MergeConflictList.parse(mergeMessage: text)
                }
            }
            for path in withMarkers {
                let url = root.appendingPathComponent(path)
                guard let size = (try? FileManager.default.attributesOfItem(atPath: url.path))?[.size] as? Int,
                    size <= ConflictMarkers.maxBytes,
                    let data = FileManager.default.contents(atPath: url.path)
                else { continue }
                read.markers[path] = ConflictMarkers.count(in: String(decoding: data, as: UTF8.self))
            }
            return read
        }.value
    }

    /// The read into the group's state. With no operation under way and
    /// nothing conflicted, what was seen is forgotten: it continued, or was
    /// aborted.
    func apply(_ read: ConflictRead?, in root: URL, head: String?) {
        let unmerged = files.filter { $0.kind == .conflicted }
        guard let read, read.operation != nil || !unmerged.isEmpty else {
            conflictsSeen[root] = nil
            if conflicts != nil { conflicts = nil }
            return
        }
        var seen = conflictsSeen[root].flatMap { $0.head == head ? $0.paths : nil } ?? []
        seen.formUnion(unmerged.map(\.path))
        seen.formUnion(read.listed)
        conflictsSeen[root] = (head, seen)
        let progress = ConflictProgress(operation: read.operation, unresolved: unmerged, known: seen, markers: read.markers)
        let next: ConflictProgress? = progress.isEmpty ? nil : progress
        if conflicts != next { conflicts = next }
    }

    /// A conflicted file resolved with one side's version: checked out
    /// and staged, or removed where that side has none.
    @discardableResult
    package func take(_ side: MergeConflict.Side, of file: ChangedFile) async -> Bool {
        guard let root, let conflict = MergeConflict(file) else { return false }
        defer { Task { await refresh() } }
        do {
            for arguments in conflict.arguments(taking: side, path: file.path) {
                _ = try await Git.run(arguments, in: root)
            }
            actionError = nil
            return true
        } catch {
            actionError = error.localizedDescription
            return false
        }
    }

    /// Marked resolved: the file as it is, staged — `git add`, which is
    /// what git asks for (`git rm` for one deleted from the tree).
    @discardableResult
    package func markResolved(_ file: ChangedFile) async -> Bool {
        guard let root else { return false }
        let exists = FileManager.default.fileExists(atPath: root.appendingPathComponent(file.path).path)
        return await perform(exists ? ["add", "--", file.path] : ["rm", "--quiet", "--", file.path])
    }

    /// The conflicts' markers in a file as last read: where the editor opens it.
    package func firstConflictLine(of path: String) -> Int? { conflicts?.markers[path]?.firstLine }
}
