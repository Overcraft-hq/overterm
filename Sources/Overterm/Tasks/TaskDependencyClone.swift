import Darwin
import Foundation

/// New Task's Clone Dependencies (docs/design/disk/analysis.md, stage 6;
/// 12's "the real cure"): once `git worktree add` has made the worktree,
/// the source checkout's dependency folders — `node_modules`, `.venv`,
/// `Pods`… — cloned into it on APFS, so a worktree costs nothing for them
/// until they change. Only a folder git ignores in the source, that a
/// rule (`DiskRules`, read as `DiskClassify.classNow` reads it at a
/// press) names Dependencies, that git ignores in the new worktree too,
/// that the worktree hasn't got, on the same volume, which can clone.
/// Never a copy: a file the clone couldn't clone stops it, and what it
/// made goes. Blocking: on a GCD thread, git through `Git.runBlocking`.
package enum TaskDependencyClone {
    /// What it did, said once it is done.
    package struct Report: Equatable, Sendable {
        /// Paths relative to the checkout.
        package var cloned: [String] = []
        /// The path and why it wasn't cloned.
        package var refused: [Refusal] = []

        package struct Refusal: Equatable, Sendable {
            package var path: String
            package var why: String

            package init(path: String, why: String) {
                self.path = path
                self.why = why
            }
        }

        package init(cloned: [String] = [], refused: [Refusal] = []) {
            self.cloned = cloned
            self.refused = refused
        }
    }

    /// At most this many folders a task.
    package static let maxFolders = 40

    /// What git and the volume say, injectable for the tests.
    package struct World: Sendable {
        /// The folders git ignores in `checkout`, whole, relative — `git
        /// ls-files -o -i --exclude-standard --directory`; nil: git failed.
        package var ignoredFolders: @Sendable (_ checkout: String) -> [String]?
        /// Git's answers for classing a folder (`DiskClassify.Git`).
        package var git: DiskClassify.Git
        /// The volume a path is on and whether it clones; nil: unreadable.
        package var volume: @Sendable (_ path: String) -> Volume?

        package init(
            ignoredFolders: @escaping @Sendable (String) -> [String]?, git: DiskClassify.Git, volume: @escaping @Sendable (String) -> Volume?
        ) {
            self.ignoredFolders = ignoredFolders
            self.git = git
            self.volume = volume
        }

        package static let live = World(
            ignoredFolders: { checkout in
                guard
                    let out = try? Git.runBlocking(
                        Git.executable, ["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory", "--no-empty-directory"],
                        in: URL(fileURLWithPath: checkout), success: [0], timeout: 20, outputLimit: 4_000_000)
                else { return nil }
                return out.split(separator: "\0").map { $0.hasSuffix("/") ? String($0.dropLast()) : String($0) }
            },
            git: .live,
            volume: { path in TaskDependencyClone.volume(of: path) })
    }

    /// A volume, as the decision needs it.
    package struct Volume: Equatable, Sendable {
        package var device: dev_t
        package var clones: Bool

        package init(device: dev_t, clones: Bool) {
            self.device = device
            self.clones = clones
        }
    }

    /// The folders a rule names Dependencies among what git ignores: by
    /// name first — the rules' names, never inside another candidate —,
    /// at most `maxFolders`. Pure.
    package static func candidates(_ ignored: [String]) -> [String] {
        let names = Set(DiskRules.rules.filter { $0.diskClass == .dependencies }.map(\.name))
        var out: [String] = []
        for path in ignored.sorted() {
            let parts = path.split(separator: "/").map(String.init)
            guard let last = parts.last, names.contains(last) else { continue }
            guard !parts.contains(where: { $0 == ".." || $0 == "." || $0 == ".git" || DiskRules.isState($0) }) else { continue }
            guard !out.contains(where: { path.hasPrefix($0 + "/") }) else { continue }
            out.append(path)
            if out.count >= maxFolders { break }
        }
        return out
    }

    /// Why one folder can't be cloned, or nil: the checks in order, from
    /// what was read. Pure.
    package static func refusal(
        ignoredInWorktree: Bool, targetExists: Bool, parentInside: Bool, sourceVolume: Volume?, targetVolume: Volume?
    ) -> String? {
        if !ignoredInWorktree { return "git doesn't ignore it in the new worktree" }
        if targetExists { return "the new worktree already has it — left as it is" }
        if !parentInside { return "its folder isn't in the new worktree" }
        guard let sourceVolume, let targetVolume else { return "its volume couldn't be read" }
        if sourceVolume.device != targetVolume.device { return "the new worktree is on another volume: a clone can't cross volumes, and nothing is copied" }
        if !targetVolume.clones { return "the volume can't clone (not APFS): nothing is copied" }
        return nil
    }

    /// The source's dependency folders cloned into `worktree`.
    package static func clone(from source: URL, into worktree: URL, world: World = .live) -> Report {
        var report = Report()
        guard let sourceRoot = TaskSetupCopy.resolved(source), let worktreeRoot = TaskSetupCopy.resolved(worktree) else { return report }
        guard let ignored = world.ignoredFolders(sourceRoot) else { return report }
        let found = candidates(ignored)
        guard !found.isEmpty else { return report }
        // Asked as folders (a trailing `/`): the worktree hasn't got them, and
        // `node_modules/` in a .gitignore matches only a folder.
        let ignoredThere = Set((world.git.ignored(worktreeRoot, found.map { $0 + "/" }) ?? []).map { $0.hasSuffix("/") ? String($0.dropLast()) : $0 })
        for relative in found {
            let from = (sourceRoot as NSString).appendingPathComponent(relative)
            // A rule's, read now as a press reads it; anything else isn't
            // this feature's and isn't mentioned.
            guard isFolder(from), DiskClassify.classNow(from, checkout: sourceRoot, git: world.git).diskClass == .dependencies else { continue }
            let to = (worktreeRoot as NSString).appendingPathComponent(relative)
            let parent = (to as NSString).deletingLastPathComponent
            var exists = stat()
            let targetExists = lstat(to, &exists) == 0
            let parentReal = TaskSetupCopy.resolved(URL(fileURLWithPath: parent))
            let parentInside = parentReal.map { $0 == worktreeRoot || $0.hasPrefix(worktreeRoot + "/") } ?? false
            if let why = refusal(
                ignoredInWorktree: ignoredThere.contains(relative), targetExists: targetExists, parentInside: parentInside,
                sourceVolume: world.volume(from), targetVolume: parentInside ? world.volume(parent) : nil)
            {
                report.refused.append(.init(path: relative, why: why))
                continue
            }
            if let why = cloneFolder(from, to: to) {
                report.refused.append(.init(path: relative, why: why))
            } else {
                report.cloned.append(relative)
            }
        }
        return report
    }

    /// A real folder, not a link to one.
    private static func isFolder(_ path: String) -> Bool {
        var info = stat()
        return lstat(path, &info) == 0 && (info.st_mode & S_IFMT) == S_IFDIR
    }

    /// `path`'s volume: its device, and whether it says it clones.
    package static func volume(of path: String) -> Volume? {
        var info = stat()
        guard stat(path, &info) == 0 else { return nil }
        let clones = (try? URL(fileURLWithPath: path).resourceValues(forKeys: [.volumeSupportsFileCloningKey]).volumeSupportsFileCloning) ?? nil
        return Volume(device: info.st_dev, clones: clones ?? false)
    }

    /// Whether every file was cloned, as copyfile's callback heard it.
    private final class Watch: @unchecked Sendable {
        var copied: String?
    }

    /// `from` cloned to `to`, beside it under a name of its own first and
    /// renamed into place only whole — never over anything (`RENAME_EXCL`).
    /// A file copyfile would have copied stops it, and what it made goes.
    /// Nil: cloned; else why not.
    package static func cloneFolder(_ from: String, to: String) -> String? {
        let parent = (to as NSString).deletingLastPathComponent
        let name = (to as NSString).lastPathComponent
        let staging = (parent as NSString).appendingPathComponent(".\(name).overterm-clone-\(getpid())-\(UInt32.random(in: 0...UInt32.max))")
        var none = stat()
        guard lstat(staging, &none) != 0 else { return "a folder of the same name is in the way" }
        let watch = Watch()
        let state = copyfile_state_alloc()
        defer { copyfile_state_free(state) }
        let callback: copyfile_callback_t = { what, stage, state, source, _, context in
            guard what == COPYFILE_RECURSE_FILE, stage == COPYFILE_FINISH, let context else { return COPYFILE_CONTINUE }
            var cloned = false
            copyfile_state_get(state, UInt32(COPYFILE_STATE_WAS_CLONED), &cloned)
            guard !cloned else { return COPYFILE_CONTINUE }
            Unmanaged<Watch>.fromOpaque(context).takeUnretainedValue().copied = source.map { String(cString: $0) } ?? "a file"
            return COPYFILE_QUIT
        }
        copyfile_state_set(state, UInt32(COPYFILE_STATE_STATUS_CB), unsafeBitCast(callback, to: UnsafeRawPointer.self))
        let context = Unmanaged.passRetained(watch)
        defer { context.release() }
        copyfile_state_set(state, UInt32(COPYFILE_STATE_STATUS_CTX), context.toOpaque())
        let flags = copyfile_flags_t(COPYFILE_CLONE | COPYFILE_RECURSIVE | COPYFILE_NOFOLLOW)
        let result = copyfile(from, staging, state, flags)
        let failed = result != 0 || watch.copied != nil
        // The folder it made, whole or not, must exist before it can be named.
        var made = stat()
        let stagingMade = lstat(staging, &made) == 0
        if failed || !stagingMade {
            if stagingMade { discard(staging) }
            return watch.copied != nil ? "a file couldn't be cloned, and nothing is copied" : "the clone failed: \(String(cString: strerror(errno)))"
        }
        guard renamex_np(staging, to, UInt32(RENAME_EXCL)) == 0 else {
            let why = errno == EEXIST ? "the new worktree already has it — left as it is" : "it couldn't be put in place: \(String(cString: strerror(errno)))"
            discard(staging)
            return why
        }
        return nil
    }

    /// The staging folder this call made and named — only a name of its
    /// own, beside the target in the new worktree — taken away again.
    private static func discard(_ staging: String) {
        guard (staging as NSString).lastPathComponent.contains(".overterm-clone-") else { return }
        try? FileManager.default.removeItem(atPath: staging)
    }
}
