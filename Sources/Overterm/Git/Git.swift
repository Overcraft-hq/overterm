import Foundation

package struct GitError: LocalizedError {
    package let arguments: [String]
    package let status: Int32
    package let stderr: String

    package init(arguments: [String], status: Int32, stderr: String) {
        self.arguments = arguments
        self.status = status
        self.stderr = stderr
    }

    package var errorDescription: String? {
        let message = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
        return message.isEmpty ? "git \(arguments.joined(separator: " ")) exited with \(status)" : message
    }
}

/// Runs git (and other command-line tools). Each call blocks a libdispatch thread, never a Swift
/// concurrency one: blocking the cooperative pool with many waits starves
/// the whole app (signalbox froze exactly that way).
package enum Git {
    /// Git's global option that makes every pathspec a plain name.
    package static let literalPathspecs = "--literal-pathspecs"

    /// /usr/bin/git is the Xcode shim; a GUI app's PATH has no Homebrew.
    package static let executable = URL(fileURLWithPath: "/usr/bin/git")

    /// How long a call may take before it is killed. A read that hangs — a
    /// fetch on a dead network, gh waiting on an API — would otherwise hold
    /// its thread, and what waits on it, forever.
    package static let defaultTimeout: TimeInterval = 120

    /// Processes running at once. Each blocks a thread for its whole life;
    /// without a cap, a burst of refreshes (many tabs, many worktrees) used
    /// up libdispatch's threads.
    package static let maxConcurrent = 16

    private static let queue: OperationQueue = {
        let queue = OperationQueue()
        queue.name = "Git"
        queue.maxConcurrentOperationCount = maxConcurrent
        queue.qualityOfService = .userInitiated
        return queue
    }()

    /// - Parameter success: exit codes that are not failures. `git diff
    ///   --no-index` exits 1 when the files differ, which is the point.
    /// - Parameter timeout: nil for what may rightly take long — a commit
    ///   runs the repository's hooks.
    /// - Parameter outputLimit: bytes of stdout wanted at most. Past it the
    ///   process is stopped and what came so far is returned, whatever its
    ///   exit — a search that needs 50 matches needn't read a whole repo.
    ///
    /// Cancelling the calling task stops the process (a search superseded
    /// by the next keystroke) and throws CancellationError.
    package static func run(
        _ arguments: [String], in directory: URL, success: Set<Int32> = [0], timeout: TimeInterval? = defaultTimeout,
        outputLimit: Int? = nil, environment extra: [String: String] = [:]
    ) async throws -> String {
        try await run(executable, arguments, in: directory, success: success, timeout: timeout, outputLimit: outputLimit, environment: extra)
    }

    /// Any tool, the same way: a GCD thread, output read as it comes, no prompts.
    /// - Parameter stderr: what stderr says, as it comes (a long tool's
    ///   progress), on FileHandle's queue; all of it is still kept for
    ///   the error.
    package static func run(
        _ tool: URL, _ arguments: [String], in directory: URL, success: Set<Int32> = [0],
        timeout: TimeInterval? = defaultTimeout, outputLimit: Int? = nil, stderr: (@Sendable (Data) -> Void)? = nil,
        environment extra: [String: String] = [:]
    ) async throws -> String {
        let running = RunningProcess()
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                enqueue(
                    tool, arguments, in: directory, success: success, timeout: timeout, outputLimit: outputLimit, stderr: stderr, extra: extra,
                    running: running, continuation)
            }
        } onCancel: {
            running.cancel()
        }
    }

    /// The operation is a plain `@Sendable () -> Void`, spelled out: left to
    /// inference, the block given to `addOperation` was typed `@MainActor`
    /// (its mangled name says so), and running it on the Git queue failed
    /// the main-actor check. Swift's lenient mode had let that pass; once
    /// WebKit was loaded (the browser), the check was enforced and every git
    /// call killed the app (dispatch_assert_queue — CLAUDE.md).
    private nonisolated static func enqueue(
        _ tool: URL, _ arguments: [String], in directory: URL, success: Set<Int32>, timeout: TimeInterval?, outputLimit: Int?,
        stderr: (@Sendable (Data) -> Void)?, extra: [String: String], running: RunningProcess, _ continuation: CheckedContinuation<String, Error>
    ) {
        let work: @Sendable () -> Void = {
            continuation.resume(
                with: Result {
                    try runBlocking(
                        tool, arguments, in: directory, success: success, timeout: timeout, outputLimit: outputLimit, stderr: stderr,
                        environment: extra, running: running)
                })
        }
        queue.addOperation(work)
    }

    /// Foundation raises an Objective-C exception — the app dies — launching
    /// a process with more arguments than this; a caller batching paths
    /// stays under it (FileTreeModel.checkIgnored).
    package static let maxArguments = 4000

    /// What says which repository git works in, rather than the folder it
    /// runs in (`git rev-parse --local-env-vars`). Every call names its
    /// folder, so none of these is ever ours: an app started from a git
    /// hook or `git bisect run` inherits the parent's `GIT_DIR`, and a
    /// scenario's `git init`/`commit` for its own scratch repository then
    /// ran against that one — it set `core.bare = true` in Overterm's own
    /// `.git/config`.
    package static let repositoryVariables: Set<String> = [
        "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_CONFIG", "GIT_CONFIG_PARAMETERS", "GIT_CONFIG_COUNT", "GIT_OBJECT_DIRECTORY",
        "GIT_DIR", "GIT_WORK_TREE", "GIT_IMPLICIT_WORK_TREE", "GIT_GRAFT_FILE", "GIT_INDEX_FILE", "GIT_NO_REPLACE_OBJECTS",
        "GIT_REPLACE_REF_BASE", "GIT_PREFIX", "GIT_SHALLOW_FILE", "GIT_COMMON_DIR",
        // Older gits (CI's) list it too.
        "GIT_INTERNAL_SUPER_PREFIX",
        // Not a repository's: they make a path given here mean something else.
        "GIT_LITERAL_PATHSPECS", "GIT_GLOB_PATHSPECS", "GIT_NOGLOB_PATHSPECS", "GIT_ICASE_PATHSPECS",
    ]

    /// A git child's environment: the app's, without `repositoryVariables`,
    /// and never blocking on a credential or editor prompt nobody can see.
    package static func environment(from inherited: [String: String]) -> [String: String] {
        var environment = inherited.filter { !repositoryVariables.contains($0.key) }
        environment["GIT_TERMINAL_PROMPT"] = "0"
        environment["GIT_OPTIONAL_LOCKS"] = "0"
        // Which run it is, and that it is a helper (D-15).
        return OvertermRun.current.marking(environment, helper: .git)
    }

    package static func runBlocking(
        _ tool: URL, _ arguments: [String], in directory: URL, success: Set<Int32>, timeout: TimeInterval?,
        outputLimit: Int? = nil, stderr: (@Sendable (Data) -> Void)? = nil, environment extra: [String: String] = [:],
        running: RunningProcess = RunningProcess()
    ) throws -> String {
        guard arguments.count <= maxArguments else {
            throw GitError(arguments: Array(arguments.prefix(4)), status: -1, stderr: "too many arguments (\(arguments.count))")
        }
        let process = Process()
        process.executableURL = tool
        // In a worktree an agent's container works in, git takes the options
        // both sides need (`ContainerWorktrees.options`).
        process.arguments = tool == executable ? ContainerWorktrees.shared.options(for: directory) + arguments : arguments
        process.currentDirectoryURL = directory
        var inherited = environment(from: ProcessInfo.processInfo.environment)
        if AppEnvironment.guardsGit { inherited.merge(["GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1"]) { _, ours in ours } }
        // `extra` last: a rebase's own sequence editor (GIT-G13) over anything inherited.
        process.environment = inherited.merging(extra) { _, new in new }
        let out = Pipe()
        let err = Pipe()
        process.standardOutput = out
        process.standardError = err
        process.standardInput = FileHandle.nullDevice
        // Both pipes are read as data arrives, not by a thread blocked on
        // each: a full pipe would block git, and the old stderr drain waited
        // for a pool thread that a burst of calls had all taken.
        let outReader = PipeReader(out, limit: outputLimit) { [weak process] in
            if process?.isRunning == true { process?.terminate() }
        }
        let errReader = PipeReader(err, onData: stderr)
        let exited = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in exited.signal() }
        guard try running.start(process) else { throw CancellationError() }

        var timedOut = false
        if exited.wait(timeout: timeout.map { .now() + $0 } ?? .distantFuture) == .timedOut {
            timedOut = true
            process.terminate()
            if exited.wait(timeout: .now() + 2) == .timedOut {
                kill(process.processIdentifier, SIGKILL)
                exited.wait()
            }
        }
        // A child it left behind (ssh under fetch) can hold the pipes open
        // past its exit; don't wait for that.
        let grace = DispatchTime.now() + 2
        outReader.finish(waitingUntil: grace)
        errReader.finish(waitingUntil: grace)

        if running.isCancelled { throw CancellationError() }
        if outReader.reachedLimit { return String(decoding: outReader.data, as: UTF8.self) }
        if timedOut {
            throw GitError(arguments: arguments, status: -1, stderr: "\(tool.lastPathComponent) timed out after \(Int(timeout ?? 0)) s")
        }
        guard success.contains(process.terminationStatus) else {
            throw GitError(arguments: arguments, status: process.terminationStatus, stderr: String(decoding: errReader.data, as: UTF8.self))
        }
        return String(decoding: outReader.data, as: UTF8.self)
    }
}

/// The process a `Git.run` call is running, so cancelling the task can
/// stop it — whether that comes before it starts, or after.
package final class RunningProcess: @unchecked Sendable {
    package init() {}

    private let lock = NSLock()
    private var process: Process?
    private var cancelled = false
    package var isCancelled: Bool { lock.withLock { cancelled } }

    /// Launches `process` unless the call was cancelled first.
    package func start(_ process: Process) throws -> Bool {
        try lock.withLock {
            guard !cancelled else { return false }
            try process.run()
            self.process = process
            return true
        }
    }

    package func cancel() {
        lock.withLock {
            cancelled = true
            if process?.isRunning == true { process?.terminate() }
        }
    }
}

/// Collects what a pipe delivers, on FileHandle's own queue — up to `limit`
/// bytes, if given; then `onLimit` runs once and the rest is ignored.
/// `onData` is handed each piece as it comes, outside the lock.
package final class PipeReader: @unchecked Sendable {
    private let handle: FileHandle
    private let lock = NSLock()
    private var buffer = Data()
    private let closed = DispatchSemaphore(value: 0)
    private let limit: Int?
    private var onLimit: (() -> Void)?
    private var hitLimit = false
    package var reachedLimit: Bool { lock.withLock { hitLimit } }

    package init(_ pipe: Pipe, limit: Int? = nil, onLimit: (() -> Void)? = nil, onData: (@Sendable (Data) -> Void)? = nil) {
        handle = pipe.fileHandleForReading
        self.limit = limit
        self.onLimit = onLimit
        handle.readabilityHandler = { [weak self] handle in
            let chunk = handle.availableData
            guard let self else { return }
            if chunk.isEmpty {
                handle.readabilityHandler = nil
                closed.signal()
                return
            }
            let hit: (() -> Void)? = lock.withLock {
                guard !self.hitLimit else { return nil }
                self.buffer.append(chunk)
                guard let limit = self.limit, self.buffer.count >= limit else { return nil }
                self.hitLimit = true
                defer { self.onLimit = nil }
                return self.onLimit
            }
            hit?()
            onData?(chunk)
        }
    }

    /// Waits for end of file until `deadline`, then stops reading.
    package func finish(waitingUntil deadline: DispatchTime) {
        if closed.wait(timeout: deadline) == .timedOut { handle.readabilityHandler = nil }
    }

    package var data: Data { lock.withLock { buffer } }
}
