import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// The process runner itself: a hung tool, a chatty one, a burst, and a
/// child left holding the pipes.
final class GitRunTests: XCTestCase {
    private let sh = URL(fileURLWithPath: "/bin/sh")
    private let tmp = FileManager.default.temporaryDirectory

    func testAHungToolIsKilledAtItsTimeout() async throws {
        let start = Date()
        do {
            _ = try await Git.run(sh, ["-c", "sleep 30"], in: tmp, timeout: 0.5)
            XCTFail("a 30 s sleep returned inside a 0.5 s timeout")
        } catch let error as GitError {
            XCTAssertTrue(error.stderr.contains("timed out"), error.stderr)
        }
        XCTAssertLessThan(Date().timeIntervalSince(start), 5)
    }

    func testMuchStderrDoesNotBlockTheTool() async throws {
        // 1 MB on stderr, far past a pipe's 64 KB buffer, then stdout.
        let output = try await Git.run(sh, ["-c", "head -c 1048576 /dev/zero | tr '\\0' x >&2; echo done"], in: tmp, timeout: 20)
        XCTAssertEqual(output, "done\n")
    }

    /// A long tool's progress: stderr handed over as it comes, stdout
    /// kept whole.
    func testStderrIsHandedOverAsItComes() async throws {
        final class Collected: @unchecked Sendable {
            private let lock = NSLock()
            private var data = Data()
            private var pieces = 0
            func add(_ chunk: Data) {
                lock.withLock {
                    data.append(chunk); pieces += 1
                }
            }
            var text: String { lock.withLock { String(decoding: data, as: UTF8.self) } }
            var count: Int { lock.withLock { pieces } }
        }
        let collected = Collected()
        let output = try await Git.run(
            sh, ["-c", "echo one >&2; sleep 0.2; echo two >&2; echo out"], in: tmp, timeout: 20, stderr: { collected.add($0) })
        XCTAssertEqual(output, "out\n")
        XCTAssertEqual(collected.text, "one\ntwo\n")
        XCTAssertGreaterThanOrEqual(collected.count, 2, "as it came, not at the end")
    }

    func testFailureCarriesStderr() async throws {
        do {
            _ = try await Git.run(sh, ["-c", "echo nope >&2; exit 3"], in: tmp)
            XCTFail("exit 3 succeeded")
        } catch let error as GitError {
            XCTAssertEqual(error.status, 3)
            XCTAssertEqual(error.stderr, "nope\n")
        }
    }

    func testABurstBeyondTheCapFinishes() async throws {
        let count = Git.maxConcurrent * 4
        let sh = sh
        let tmp = tmp
        let outputs = try await withThrowingTaskGroup(of: String.self) { group in
            for index in 0..<count {
                group.addTask { try await Git.run(sh, ["-c", "sleep 0.05; echo \(index)"], in: tmp, timeout: 20) }
            }
            return try await group.reduce(into: [String]()) { $0.append($1) }
        }
        XCTAssertEqual(Set(outputs), Set((0..<count).map { "\($0)\n" }))
    }

    func testAChildHoldingThePipeDoesNotHangTheCall() async throws {
        // The shell exits at once; the backgrounded sleep keeps stdout open,
        // as ssh does under a killed fetch.
        let start = Date()
        let output = try await Git.run(sh, ["-c", "echo early; sleep 30 &"], in: tmp, timeout: 20)
        XCTAssertEqual(output, "early\n")
        XCTAssertLessThan(Date().timeIntervalSince(start), 10)
    }

    func testOutputLimitStopsTheToolAndKeepsWhatCame() async throws {
        // `yes` never ends on its own: only the limit stops it.
        let start = Date()
        let output = try await Git.run(sh, ["-c", "yes line"], in: tmp, timeout: 20, outputLimit: 64 * 1024)
        XCTAssertGreaterThanOrEqual(output.utf8.count, 64 * 1024)
        XCTAssertTrue(output.hasPrefix("line\nline\n"))
        XCTAssertLessThan(Date().timeIntervalSince(start), 5)
    }

    func testCancellingTheTaskStopsTheTool() async throws {
        let sh = sh
        let tmp = tmp
        let start = Date()
        let task = Task { try await Git.run(sh, ["-c", "sleep 30"], in: tmp, timeout: 60) }
        try await Task.sleep(nanoseconds: 300_000_000)
        task.cancel()
        do {
            _ = try await task.value
            XCTFail("a cancelled 30 s sleep returned")
        } catch is CancellationError {}
        XCTAssertLessThan(Date().timeIntervalSince(start), 5)
    }
}

extension GitRunTests {
    /// The person's own configuration and login are theirs: a test that
    /// passes with them may not without.
    @MainActor func testAUnitTestHasNoneOfThePersonsGitOrGitHub() async throws {
        let read = try await Git.run(["config", "--list", "--show-scope"], in: tmp)
        XCTAssertFalse(read.contains("global\t") || read.contains("system\t"), "only the repository's")
        XCTAssertNil(GitHub.executable, "no gh but the one that a test names")
    }

    /// Started from a git hook or `git bisect run`, the app inherits the
    /// parent's repository: every call names its folder, so none of it
    /// reaches git — a scenario's `git init` once set core.bare in
    /// Overterm's own .git that way.
    func testGitNeverInheritsARepositoryFromTheEnvironment() async throws {
        let inherited = [
            "GIT_DIR": "/elsewhere/.git", "GIT_WORK_TREE": "/elsewhere", "GIT_INDEX_FILE": "/elsewhere/.git/index", "GIT_LITERAL_PATHSPECS": "1", "PATH": "/usr/bin", "GIT_CONFIG_GLOBAL": "/dev/null",
        ]
        let environment = Git.environment(from: inherited)
        XCTAssertNil(environment["GIT_DIR"])
        XCTAssertNil(environment["GIT_WORK_TREE"])
        XCTAssertNil(environment["GIT_LITERAL_PATHSPECS"], "a path given to git means what it says")
        XCTAssertNil(environment["GIT_INDEX_FILE"])
        XCTAssertEqual(environment["PATH"], "/usr/bin")
        XCTAssertEqual(environment["GIT_CONFIG_GLOBAL"], "/dev/null", "not a repository's: kept")
        XCTAssertEqual(environment["GIT_TERMINAL_PROMPT"], "0")
        // git's own list of what is local to a repository, all of it —
        // whichever git this is: older ones name one more.
        let local = try await Git.run(["rev-parse", "--local-env-vars"], in: tmp)
        let named = Set(local.split(separator: "\n").map(String.init))
        XCTAssertTrue(named.isSubset(of: Git.repositoryVariables), "not dropped: \(named.subtracting(Git.repositoryVariables).sorted())")
    }
}
