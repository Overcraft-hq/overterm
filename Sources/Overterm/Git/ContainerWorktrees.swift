import Foundation

/// The worktrees an agent's container works in (docs/architecture.md,
/// Agent containers), so Overterm's own git there runs with the options
/// both sides need (`options`). Filled from the containers' records
/// (`AgentContainerStore`, Docker's) at launch and as a container is made
/// or removed; nothing else decides it. Paths are real paths (symlinks
/// resolved, /var as /private/var), as `realPath` gives them.
package final class ContainerWorktrees: @unchecked Sendable {
    package static let shared = ContainerWorktrees()

    package init() {}

    private let lock = NSLock()
    private var paths: Set<String> = []

    /// The options git takes before its command in a worktree that has a
    /// container (docs/design/sandbox/container-spikes.md, Spike 2):
    ///
    /// - `core.checkStat=minimal`, `core.trustctime=false`: VirtioFS says
    ///   another inode on each side, so with the defaults each side's
    ///   `git status` rewrote the whole index after the other's. The
    ///   image's gitconfig sets the same two.
    /// - `core.fsmonitor=false`, `core.hooksPath=/dev/null`: a second layer
    ///   under the read-only `config` and `hooks/` (analysis Section 6) —
    ///   what the agent could make the host run. `-c` reaches the gits a
    ///   command starts too (`GIT_CONFIG_PARAMETERS`): a submodule's.
    package static let options = [
        "-c", "core.checkStat=minimal", "-c", "core.trustctime=false", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null",
    ]

    /// The options for git run in `directory`: `options` when it is one of
    /// `worktrees` or inside one, else none. Pure.
    package static func options(for directory: String, among worktrees: Set<String>) -> [String] {
        covers(directory, worktrees) ? options : []
    }

    /// Whether `directory` is one of `worktrees` or inside one — by whole
    /// path components, so `/r/wt-a` never covers `/r/wt-ab`. Pure.
    package static func covers(_ directory: String, _ worktrees: Set<String>) -> Bool {
        guard !worktrees.isEmpty else { return false }
        let trimmed = directory.count > 1 && directory.hasSuffix("/") ? String(directory.dropLast()) : directory
        if worktrees.contains(trimmed) { return true }
        return worktrees.contains { trimmed.hasPrefix($0.hasSuffix("/") ? $0 : $0 + "/") }
    }

    package func register(_ worktree: String) { lock.withLock { _ = paths.insert(Self.normal(worktree)) } }

    package func unregister(_ worktree: String) { lock.withLock { _ = paths.remove(Self.normal(worktree)) } }

    /// Exactly these, for the records read at launch.
    package func replace(with worktrees: [String]) { lock.withLock { paths = Set(worktrees.map(Self.normal)) } }

    package var all: Set<String> { lock.withLock { paths } }

    /// The options for a git run in `directory` (`Git.runBlocking`). No
    /// file system call unless a container is recorded at all.
    package func options(for directory: URL) -> [String] {
        let known = all
        guard !known.isEmpty else { return [] }
        let path = directory.standardizedFileURL.path
        if Self.covers(path, known) { return Self.options }
        return Self.options(for: Self.real(path), among: known)
    }

    private static func normal(_ path: String) -> String {
        let real = real(path)
        return real.count > 1 && real.hasSuffix("/") ? String(real.dropLast()) : real
    }

    private static func real(_ path: String) -> String {
        guard let resolved = realpath(path, nil) else { return path }
        defer { free(resolved) }
        return String(cString: resolved)
    }
}
