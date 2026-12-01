import XCTest

@testable import Overterm
@testable import OvertermCore

/// GIT-G12: New Task says how far From is behind its upstream as git last
/// fetched it, and fetches only when asked.
final class NewTaskBehindTests: XCTestCase {
    func testTheLineSaysHowFarAndNeverAboutNothing() {
        XCTAssertNil(TaskFields.behindNote(nil))
        XCTAssertNil(TaskFields.behindNote(.init(upstream: "origin/main", remote: "origin", count: 0)))
        XCTAssertEqual(TaskFields.behindNote(.init(upstream: "origin/main", remote: "origin", count: 1)), "1 commit behind origin/main, as of the last fetch.")
        XCTAssertEqual(TaskFields.behindNote(.init(upstream: "up/dev", remote: "up", count: 12)), "12 commits behind up/dev, as of the last fetch.")
    }

    func testTheUpstreamsLineIsReadStrictly() {
        XCTAssertEqual(TaskFields.upstream("origin/main\0origin\n").map { [$0.upstream, $0.remote] }, ["origin/main", "origin"])
        XCTAssertNil(TaskFields.upstream("\0\n"), "no upstream")
        XCTAssertNil(TaskFields.upstream(""), "not a local branch")
        XCTAssertNil(TaskFields.upstream("x/y\0-oops\n"), "never a remote read as an option")
    }

    func testFetchFetchesTheUpstreamsRemoteAlone() {
        XCTAssertEqual(TaskFields.fetchArguments(.init(upstream: "origin/main", remote: "origin", count: 3)), ["fetch", "--quiet", "--", "origin"])
    }

    func testARealBranchBehindItsUpstream() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("behind-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let origin = root.appendingPathComponent("origin.git")
        let here = root.appendingPathComponent("here")
        let other = root.appendingPathComponent("other")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        func git(_ arguments: [String], in dir: URL) async throws { _ = try await Git.run(arguments, in: dir) }
        try await git(["init", "-q", "--bare", "-b", "main", origin.path], in: root)
        try await git(["clone", "-q", origin.path, here.path], in: root)
        for (dir, name) in [(here, "here")] {
            try await git(["-c", "user.email=a@example.test", "-c", "user.name=A", "commit", "-q", "--allow-empty", "-m", name], in: dir)
            try await git(["push", "-q", "origin", "main"], in: dir)
        }
        try await git(["clone", "-q", origin.path, other.path], in: root)
        for n in 1...2 {
            try await git(["-c", "user.email=b@example.test", "-c", "user.name=B", "commit", "-q", "--allow-empty", "-m", "other \(n)"], in: other)
        }
        try await git(["push", "-q", "origin", "main"], in: other)

        let before = await TaskFields.behind("main", in: here)
        XCTAssertEqual(before?.count, 0, "nothing fetched yet: as of the last fetch, not behind")
        XCTAssertEqual(before?.upstream, "origin/main")
        try await git(TaskFields.fetchArguments(try XCTUnwrap(before)), in: here)
        let after = await TaskFields.behind("main", in: here)
        XCTAssertEqual(after?.count, 2)
        let remote = await TaskFields.behind("origin/main", in: here)
        XCTAssertNil(remote, "a remote branch has no upstream of its own")
        let option = await TaskFields.behind("-x", in: here)
        XCTAssertNil(option)
    }
}
