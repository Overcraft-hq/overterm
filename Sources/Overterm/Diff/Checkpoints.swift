import Combine
import CryptoKit
import Foundation

/// Per-turn checkpoints of a checkout (ERA-N2, decision D-20 (c)): a bare
/// repository of Overterm's for each checkout, under the support folder's
/// `Checkpoints/` — never in the user's repository. Its objects borrow the
/// user's (`objects/info/alternates`), so a file git already has is never
/// copied; it keeps an index of its own, so the user's index and stash
/// list are never touched, and the checkout is its work tree only for the
/// length of a call (`GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE` passed to
/// `Git.run`). Nothing here is ever pushed: the store has no remote.
///
/// What a checkpoint holds is the working tree's bytes as they are —
/// untracked files too, what the checkout's `.gitignore`s, its
/// `info/exclude` and the user's `core.excludesFile` leave out left out —
/// read with no filter, no line-ending change and no config of the user's
/// but that excludes file (`info/attributes` unsets them), so a Restore
/// writes back exactly what was there.
///
/// The trial on a synthetic checkout of 40,013 tracked files (544 MB, 327
/// MB of `.git`, 20,000 ignored files beside): the first checkpoint read
/// every file in 2.6 s; after that 0.13–0.14 s each, an agent's turn of a
/// dozen files included; the store was 3.5 MB after four — its index —, the
/// user's `.git` unchanged (docs/architecture.md, Checkpoints).
@MainActor
package final class Checkpoints {
    package static let shared = Checkpoints(base: AppEnvironment.supportDirectory.appendingPathComponent("Checkpoints", isDirectory: true))

    /// Where the stores are: one folder a checkout.
    package let base: URL
    /// Newest kept a checkout.
    package var keep = 50
    /// Older than this, let go of (but the newest).
    package var maxAge: TimeInterval = 7 * 24 * 3600
    package var maxFiles = CheckpointCap.maxFiles
    package var maxBytes = CheckpointCap.maxBytes

    /// The checkout (its top folder) whose checkpoints changed.
    package let changed = PassthroughSubject<URL, Never>()
    /// The last checkpoint not taken a checkout, by its top folder's path,
    /// and why: the changes pane says it. Gone once one is taken.
    package private(set) var skipped: [String: String] = [:]

    /// One call at a time a store: a checkpoint, a Since read and a Restore
    /// all write its index.
    private var lanes: [String: Task<Void, Never>] = [:]

    package init(base: URL) {
        self.base = base
    }

    /// How a checkpoint went.
    package enum Outcome: Equatable, Sendable {
        case taken(Checkpoint)
        /// The tree is the newest checkpoint's: none new.
        case unchanged(Checkpoint)
        /// Not taken, and why (a cap, git busy).
        case skipped(String)
        case failed(String)
    }

    // MARK: Taking one

    /// Takes a checkpoint of the checkout `folder` is in.
    @discardableResult
    package func take(at folder: URL, reason: Checkpoint.Reason, agent: String?) async -> Outcome {
        guard let place = await CheckpointPlace.locate(folder, base: base) else { return .failed("Not a git checkout") }
        let (maxFiles, maxBytes, keep, maxAge) = (self.maxFiles, self.maxBytes, self.keep, self.maxAge)
        let outcome = await serial(place) {
            await place.take(reason: reason, agent: agent, maxFiles: maxFiles, maxBytes: maxBytes, keep: keep, maxAge: maxAge)
        }
        switch outcome {
        case .taken:
            skipped[place.worktree.path] = nil
            changed.send(place.worktree)
        case .unchanged:
            skipped[place.worktree.path] = nil
        case .skipped(let why), .failed(let why):
            skipped[place.worktree.path] = why
            changed.send(place.worktree)
        }
        return outcome
    }

    /// The checkout's checkpoints, newest first.
    package func list(at folder: URL) async -> [Checkpoint] {
        guard let place = await CheckpointPlace.locate(folder, base: base, create: false) else { return [] }
        return await serial(place) { await place.list() }
    }

    /// Why the last checkpoint of the checkout at `top` wasn't taken.
    package func skipReason(at top: URL) -> String? { skipped[top.path] }

    // MARK: Since

    /// What "Since Checkpoint" shows: the checkout's checkpoints, the one
    /// `pick` chooses from them and the tree the checkout is now, and what
    /// changed since it — the checkout as it is now made a tree in the
    /// store, against the checkpoint's; untracked files counted.
    package struct Reading: Equatable, Sendable {
        package var checkpoints: [Checkpoint]
        package var picked: Checkpoint?
        /// The tree the checkout is now.
        package var now: String?
        package var files: [ChangedFile]
        /// Of `files`, those a Restore leaves (`CheckpointPlace.ignored`).
        package var left: Set<String> = []
    }

    package func read(at folder: URL, pick: @escaping @Sendable ([Checkpoint], String) -> Checkpoint?) async -> Result<Reading, CheckpointError> {
        guard let place = await CheckpointPlace.locate(folder, base: base, create: false) else {
            return .success(Reading(checkpoints: [], picked: nil, now: nil, files: []))
        }
        let (maxFiles, maxBytes) = (self.maxFiles, self.maxBytes)
        return await serial(place) {
            let checkpoints = await place.list()
            guard !checkpoints.isEmpty else { return .success(Reading(checkpoints: [], picked: nil, now: nil, files: [])) }
            switch await place.snapshot(maxFiles: maxFiles, maxBytes: maxBytes) {
            case .failure(let error): return .failure(error)
            case .success(let now):
                let picked = pick(checkpoints, now)
                guard let picked else { return .success(Reading(checkpoints: checkpoints, picked: nil, now: now, files: [])) }
                let files = await place.changes(from: picked.tree, to: now)
                let made = files.filter { $0.kind == .added || $0.kind == .untracked }.map(\.path)
                let left = (try? await place.ignored(made, by: picked.tree)) ?? []
                return .success(Reading(checkpoints: checkpoints, picked: picked, now: now, files: files, left: left))
            }
        }
    }

    /// One file's diff between two of the store's trees.
    package func diff(of file: ChangedFile, from tree: String, to now: String, at folder: URL) async -> String {
        guard let place = await CheckpointPlace.locate(folder, base: base, create: false) else { return "" }
        let paths = file.kind == .renamed ? [file.originalPath ?? file.path, file.path] : [file.path]
        return (try? await place.git([Git.literalPathspecs, "diff", "--no-color", "--default-prefix", "-M", tree, now, "--"] + paths)) ?? ""
    }

    // MARK: Restore

    /// Puts the checkout back as it was at `checkpoint`: first a checkpoint
    /// of how it is now (a Restore is undone by restoring that), then each
    /// file that differs written back from the checkpoint and each made
    /// since removed. The user's index, HEAD and stash list are left alone:
    /// git status then shows what the Restore changed.
    package func restore(_ checkpoint: Checkpoint, at folder: URL, agent: String? = nil) async -> Result<CheckpointRestorePlan, CheckpointError> {
        switch await take(at: folder, reason: .beforeRestore, agent: agent) {
        case .skipped(let why), .failed(let why):
            return .failure(.init("Not restored: the checkout as it is now couldn't be kept first — \(why)"))
        case .taken, .unchanged: break
        }
        guard let place = await CheckpointPlace.locate(folder, base: base, create: false) else { return .failure(.init("No checkpoints here")) }
        let result = await serial(place) { await place.restore(checkpoint) }
        changed.send(place.worktree)
        return result
    }

    // MARK: Cleaning up

    /// Removes the stores of checkouts that are gone (a worktree removed):
    /// at launch, and after the window removes a worktree. And has the
    /// others give back what an earlier version kept (`cutParents`).
    package func pruneGone() {
        let base = self.base
        Task.detached(priority: .utility) {
            CheckpointPlace.removeGone(in: base)
            await CheckpointPlace.cutParents(in: base)
        }
    }

    /// One call at a time for `place`'s store, in the order asked.
    private func serial<T: Sendable>(_ place: CheckpointPlace, _ work: @escaping @Sendable () async -> T) async -> T {
        let previous = lanes[place.store.path]
        let task = Task<T, Never> {
            await previous?.value
            return await work()
        }
        lanes[place.store.path] = Task { _ = await task.value }
        return await task.value
    }
}

package struct CheckpointError: Error, Equatable, Sendable {
    package let message: String
    package init(_ message: String) { self.message = message }
}

extension Result where Failure == CheckpointError {
    fileprivate var value: Success? { if case .success(let value) = self { value } else { nil } }
}

/// A checkout and its store, as git names them; every git call of a
/// checkpoint goes through `git`.
package struct CheckpointPlace: Sendable {
    /// The checkout's top folder.
    package let worktree: URL
    /// Its own git folder (a linked worktree's `.git/worktrees/<name>`).
    package let gitDir: URL
    /// The repository's (`--git-common-dir`): its objects and info/exclude.
    package let commonDir: URL
    package let store: URL
    /// The user's `core.excludesFile`, if set: the one thing of their
    /// config a checkpoint reads.
    package let excludesFile: String?

    /// The marker naming the checkout a store is for.
    package static let worktreeFile = "overterm-worktree"

    /// The store's folder name for a checkout: its name, and a hash of its
    /// whole path. Pure.
    package static func storeName(for worktree: URL) -> String {
        let digest = SHA256.hash(data: Data(worktree.standardizedFileURL.path.utf8)).map { String(format: "%02x", $0) }.joined()
        let name = worktree.lastPathComponent.unicodeScalars.map { CharacterSet.alphanumerics.contains($0) || "-_.".unicodeScalars.contains($0) ? String($0) : "-" }
            .joined()
        return "\(name.prefix(40))-\(digest.prefix(16)).git"
    }

    /// Where `folder`'s checkout is, and its store — made when `create`.
    package static func locate(_ folder: URL, base: URL, create: Bool = true) async -> CheckpointPlace? {
        guard let output = try? await Git.run(["rev-parse", "--show-toplevel", "--absolute-git-dir", "--git-common-dir"], in: folder) else { return nil }
        let lines = output.split(separator: "\n").map(String.init)
        guard lines.count == 3 else { return nil }
        let worktree = URL(fileURLWithPath: lines[0], isDirectory: true)
        let common = lines[2].hasPrefix("/") ? URL(fileURLWithPath: lines[2]) : folder.appendingPathComponent(lines[2])
        let excludes = (try? await Git.run(["config", "--path", "--get", "core.excludesFile"], in: worktree, success: [0, 1]))?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let place = CheckpointPlace(
            worktree: worktree, gitDir: URL(fileURLWithPath: lines[1]), commonDir: common.standardizedFileURL,
            store: base.appendingPathComponent(storeName(for: worktree), isDirectory: true), excludesFile: excludes?.isEmpty == false ? excludes : nil)
        if !create { return FileManager.default.fileExists(atPath: place.store.appendingPathComponent("HEAD").path) ? place : nil }
        do { try await place.prepare() } catch { return nil }
        return place
    }

    /// The environment every call runs in: the store as the repository,
    /// the checkout as its work tree, the store's own index, and none of
    /// the user's or the system's config.
    package var environment: [String: String] {
        [
            "GIT_DIR": store.path, "GIT_WORK_TREE": worktree.path, "GIT_INDEX_FILE": store.appendingPathComponent("overterm-index").path,
            "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null",
        ]
    }

    package func git(_ arguments: [String], environment extra: [String: String] = [:], success: Set<Int32> = [0]) async throws -> String {
        var options = ["-c", "core.quotePath=false"]
        if let excludesFile { options += ["-c", "core.excludesFile=\(excludesFile)"] }
        return try await Git.run(
            options + arguments, in: worktree, success: success, environment: environment.merging(extra) { _, new in new })
    }

    /// Makes the store if it isn't there, and lays again what it borrows
    /// from the repository: its objects, its info/exclude.
    func prepare() async throws {
        let files = FileManager.default
        if !files.fileExists(atPath: store.appendingPathComponent("HEAD").path) {
            try files.createDirectory(at: store.deletingLastPathComponent(), withIntermediateDirectories: true)
            _ = try await Git.run(
                ["init", "-q", "--bare", "--template=", store.path], in: store.deletingLastPathComponent(),
                environment: ["GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null"])
            for (key, value) in [("gc.auto", "0"), ("core.logAllRefUpdates", "false"), ("core.fsmonitor", "false")] {
                _ = try await Git.run(["config", key, value], in: store, environment: ["GIT_DIR": store.path, "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null"])
            }
        }
        let info = store.appendingPathComponent("info", isDirectory: true)
        let alternates = store.appendingPathComponent("objects/info", isDirectory: true)
        try files.createDirectory(at: info, withIntermediateDirectories: true)
        try files.createDirectory(at: alternates, withIntermediateDirectories: true)
        try write(commonDir.appendingPathComponent("objects").path + "\n", to: alternates.appendingPathComponent("alternates"))
        // The bytes as they are: no filter (LFS), no line endings changed.
        try write("* -text -filter -ident -working-tree-encoding\n", to: info.appendingPathComponent("attributes"))
        let exclude = (try? String(contentsOf: commonDir.appendingPathComponent("info/exclude"), encoding: .utf8)) ?? ""
        try write(exclude, to: info.appendingPathComponent("exclude"))
        try write(worktree.path + "\n", to: store.appendingPathComponent(Self.worktreeFile))
    }

    private func write(_ text: String, to url: URL) throws {
        if (try? String(contentsOf: url, encoding: .utf8)) == text { return }
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    /// The user's own git is running here: a lock of theirs is held.
    package var userGitBusy: Bool {
        ["index.lock", "HEAD.lock"].contains { FileManager.default.fileExists(atPath: gitDir.appendingPathComponent($0).path) }
    }

    /// The checkout as a tree in the store, within the caps.
    func snapshot(maxFiles: Int, maxBytes: Int64) async -> Result<String, CheckpointError> {
        if userGitBusy { return .failure(.init("Not taken: git is busy in this checkout")) }
        do {
            // What will be read: files new or changed since the store's
            // index last saw them, each sized, before reading any.
            let listed = try await git(["ls-files", "-z", "-m", "-o", "--exclude-standard"])
            let paths = listed.split(separator: "\0").map(String.init)
            var bytes: Int64 = 0
            var info = stat()
            for path in Set(paths) where lstat(worktree.appendingPathComponent(path).path, &info) == 0 && (info.st_mode & S_IFMT) == S_IFREG {
                bytes += Int64(info.st_size)
            }
            if let refusal = CheckpointCap.refusal(count: Set(paths).count, bytes: bytes, maxFiles: maxFiles, maxBytes: maxBytes) {
                return .failure(.init(refusal))
            }
            _ = try await git(["add", "-A", "--ignore-errors"], success: [0, 1])
            return .success(try await git(["write-tree"]).trimmingCharacters(in: .whitespacesAndNewlines))
        } catch {
            return .failure(.init(error.localizedDescription))
        }
    }

    func list() async -> [Checkpoint] {
        let output = (try? await git(["for-each-ref", "--format=\(Checkpoint.refFormat)", "refs/checkpoints/"])) ?? ""
        return Checkpoint.parse(refs: output)
    }

    func take(reason: Checkpoint.Reason, agent: String?, maxFiles: Int, maxBytes: Int64, keep: Int, maxAge: TimeInterval) async -> Checkpoints.Outcome {
        let tree: String
        switch await snapshot(maxFiles: maxFiles, maxBytes: maxBytes) {
        case .failure(let error): return error.message.hasPrefix("Not taken") ? .skipped(error.message) : .failed(error.message)
        case .success(let made): tree = made
        }
        let existing = await list()
        if let newest = existing.first, newest.tree == tree { return .unchanged(newest) }
        let turn = (existing.first?.turn ?? 0) + (reason == .turnEnded ? 1 : 0)
        let sequence = (existing.first?.sequence ?? 0) + 1
        do {
            let message = Checkpoint.message(reason: reason, turn: turn, agent: agent)
            let identity = [
                "GIT_AUTHOR_NAME": "Overterm", "GIT_AUTHOR_EMAIL": "checkpoints@overterm.invalid", "GIT_COMMITTER_NAME": "Overterm",
                "GIT_COMMITTER_EMAIL": "checkpoints@overterm.invalid",
            ]
            // Without a parent: one that names the checkpoint before it keeps that
            // one, and all before it, when their refs go — nothing was ever pruned.
            let commit = try await git(["commit-tree", tree, "-m", message], environment: identity)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            _ = try await git(["update-ref", Checkpoint.ref(sequence), commit])
            let expired = Checkpoint.expired(await list(), keep: keep, maxAge: maxAge)
            for old in expired { _ = try? await git(["update-ref", "-d", Checkpoint.ref(old.sequence)]) }
            // What only those reached, written over an hour ago, goes; the
            // store's index keeps the tree it holds.
            if !expired.isEmpty { _ = try? await git(["prune", "--expire=1.hour.ago"]) }
            let taken = Checkpoint.parse(refs: (try? await git(["for-each-ref", "--format=\(Checkpoint.refFormat)", Checkpoint.ref(sequence)])) ?? "")
            return taken.first.map { .taken($0) } ?? .failed("The checkpoint wasn't kept")
        } catch {
            return .failed(error.localizedDescription)
        }
    }

    /// The files that differ from `tree` to `now`, counted, as the changes
    /// pane lists them.
    func changes(from tree: String, to now: String) async -> [ChangedFile] {
        let names = (try? await git(["diff-tree", "-r", "-z", "--name-status", "-M", tree, now])) ?? ""
        let numstat = (try? await git(["diff-tree", "-r", "-z", "--numstat", "-M", tree, now])) ?? ""
        let counts = GitStatus.parse(numstatZ: numstat)
        return GitStatus.parse(nameStatusZ: names).map { file in
            var file = file
            file.added = counts[file.path]?.added ?? nil
            file.removed = counts[file.path]?.removed ?? nil
            return file
        }
    }

    func restore(_ checkpoint: Checkpoint) async -> Result<CheckpointRestorePlan, CheckpointError> {
        do {
            let now = try await git(["write-tree"]).trimmingCharacters(in: .whitespacesAndNewlines)
            var plan = CheckpointRestorePlan(nameStatusZ: try await git(["diff-tree", "-r", "-z", "--name-status", "--no-renames", now, checkpoint.tree]))
            // Not made since: out of sight then, by the ignore files of then.
            plan.leave(try await ignored(plan.remove, by: checkpoint.tree))
            // The checkpoint's files are written from an index of their own;
            // the store's keeps the tree saved before the Restore.
            let scratch = ["GIT_INDEX_FILE": store.appendingPathComponent("restore-index").path]
            defer { try? FileManager.default.removeItem(at: store.appendingPathComponent("restore-index")) }
            // A file made since, where the checkpoint has a folder, is out
            // of the way first.
            for path in plan.remove { try removeFile(path) }
            if !plan.write.isEmpty {
                _ = try await git(["read-tree", checkpoint.tree], environment: scratch)
                for chunk in Self.chunks(plan.write) {
                    for path in chunk { try clearWay(for: path) }
                    _ = try await git(["checkout-index", "-f", "--"] + chunk, environment: scratch)
                }
            }
            return .success(plan)
        } catch let error as CheckpointError {
            return .failure(error)
        } catch {
            return .failure(.init(error.localizedDescription))
        }
    }

    /// Of `paths`, those that the checkpoint's own `.gitignore`s leave out:
    /// a file in the checkout now and not in the checkpoint needn't have been
    /// made since — an ignored `.env` comes into view when an agent takes its
    /// line out of `.gitignore`. Asked of git, in a folder that holds only
    /// those `.gitignore`s; the repository's `info/exclude` and the user's
    /// excludes file count as they do for a checkpoint.
    func ignored(_ paths: [String], by tree: String) async throws -> Set<String> {
        guard !paths.isEmpty else { return [] }
        let rules = store.appendingPathComponent("restore-rules", isDirectory: true)
        let index = store.appendingPathComponent("rules-index")
        let asked = store.appendingPathComponent("rules-asked")
        let files = FileManager.default
        defer {
            for made in [rules, index, asked] { try? files.removeItem(at: made) }
        }
        try? files.removeItem(at: rules)
        try files.createDirectory(at: rules, withIntermediateDirectories: true)
        let there = ["GIT_WORK_TREE": rules.path, "GIT_INDEX_FILE": index.path]
        let surroundings = environment.merging(there) { _, new in new }
        let excludes = excludesFile.map { ["-c", "core.excludesFile=\($0)"] } ?? []
        func ask(_ arguments: [String]) async throws -> String {
            try await Git.run(excludes + arguments, in: rules, environment: surroundings)
        }
        let names = try await ask(["ls-tree", "-r", "-z", "--name-only", "--full-tree", tree]).split(separator: "\0").map(String.init)
        let written = names.filter { $0 == ".gitignore" || $0.hasSuffix("/.gitignore") }
        _ = try await ask(["read-tree", tree])
        for chunk in Self.chunks(written) { _ = try await ask(["checkout-index", "-f", "--"] + chunk) }
        // It says names as they are only for names it reads: from a file, by a shell.
        try Data(paths.joined(separator: "\0").utf8).write(to: asked)
        // 1: none of them is.
        let found = try await Git.run(
            URL(fileURLWithPath: "/bin/sh"),
            ["-c", "file=$1; shift; exec \"$@\" < \"$file\"", "sh", asked.path, Git.executable.path] + excludes
                + ["check-ignore", "--no-index", "-z", "--stdin"], in: rules, success: [0, 1], environment: surroundings)
        return Set(found.split(separator: "\0").map(String.init))
    }

    private static func chunks(_ paths: [String]) -> [[String]] {
        stride(from: 0, to: paths.count, by: 1000).map { Array(paths[$0..<min($0 + 1000, paths.count)]) }
    }

    /// Removes a file made since the checkpoint, and the folders it leaves
    /// empty, never above the checkout.
    private func removeFile(_ path: String) throws {
        let url = worktree.appendingPathComponent(path)
        guard url.standardizedFileURL.path.hasPrefix(worktree.standardizedFileURL.path + "/") else { return }
        var info = stat()
        guard lstat(url.path, &info) == 0, (info.st_mode & S_IFMT) != S_IFDIR else { return }
        try FileManager.default.removeItem(at: url)
        var folder = url.deletingLastPathComponent().standardizedFileURL
        let top = worktree.standardizedFileURL
        // Bounded, and stopping at the checkout (CLAUDE.md: never walk up past "/").
        for _ in 0..<64 {
            guard folder.pathComponents.count > top.pathComponents.count, folder.pathComponents.count > 1,
                (try? FileManager.default.contentsOfDirectory(atPath: folder.path))?.isEmpty == true
            else { break }
            try? FileManager.default.removeItem(at: folder)
            folder = folder.deletingLastPathComponent().standardizedFileURL
        }
    }

    /// A folder where the checkpoint has a file is left alone — what is
    /// ignored in it was never in a checkpoint — and the Restore stops,
    /// said; the checkpoint taken before it undoes what was done.
    private func clearWay(for path: String) throws {
        var info = stat()
        guard lstat(worktree.appendingPathComponent(path).path, &info) == 0, (info.st_mode & S_IFMT) == S_IFDIR else { return }
        throw CheckpointError("Stopped: \(path) is a folder now — restore “Before Restore” to undo what was written")
    }

    /// Until 2.0.5 each checkpoint named the one before as its parent, and
    /// so kept it. `shallow` is git's own list of commits whose parents it
    /// doesn't follow: with those checkpoints in it, a prune frees all that
    /// was let go of. Nothing in a store without one; git takes a line out
    /// when its checkpoint goes.
    nonisolated static func cutParents(in base: URL, olderThan age: String = "1.hour.ago") async {
        let stores = (try? FileManager.default.contentsOfDirectory(at: base, includingPropertiesForKeys: nil)) ?? []
        for store in stores where store.pathExtension == "git" {
            // Its index named too: a prune keeps what that has.
            let environment = [
                "GIT_DIR": store.path, "GIT_INDEX_FILE": store.appendingPathComponent("overterm-index").path, "GIT_CONFIG_NOSYSTEM": "1",
                "GIT_CONFIG_GLOBAL": "/dev/null",
            ]
            let listed = try? await Git.run(
                ["for-each-ref", "--format=%(objectname) %(parent)", "refs/checkpoints/"], in: store, environment: environment)
            let children = (listed ?? "").split(separator: "\n").map { $0.split(separator: " ") }.filter { $0.count > 1 }.map { String($0[0]) }
            guard !children.isEmpty else { continue }
            let list = children.joined(separator: "\n") + "\n"
            guard (try? list.write(to: store.appendingPathComponent("shallow"), atomically: true, encoding: .utf8)) != nil else { continue }
            _ = try? await Git.run(["prune", "--expire=\(age)"], in: store, environment: environment)
        }
    }

    /// Stores whose checkout is gone. Off the main thread.
    nonisolated static func removeGone(in base: URL) {
        let files = FileManager.default
        guard let stores = try? files.contentsOfDirectory(at: base, includingPropertiesForKeys: nil) else { return }
        for store in stores where store.pathExtension == "git" {
            guard let named = try? String(contentsOf: store.appendingPathComponent(worktreeFile), encoding: .utf8) else { continue }
            let path = named.trimmingCharacters(in: .newlines)
            // One on a disk that isn't connected is there again with it.
            guard !path.isEmpty, GoneFolder.isGone(path) else { continue }
            try? files.removeItem(at: store)
        }
    }
}
