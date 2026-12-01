import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

final class LineBlameTests: XCTestCase {
    private let porcelain = """
        3f2a9c1e0b7d4a6f8e2c1b0a9d8e7f6a5b4c3d2e 12 12 1
        author Ada Byte
        author-mail <ada@example.test>
        author-time 1764000000
        author-tz +0000
        committer Ada Byte
        committer-mail <ada@example.test>
        committer-time 1764000000
        committer-tz +0000
        summary Fix the login redirect
        filename src/auth.swift
        \tlet redirect = url

        """

    func testTheFirstEntryIsRead() throws {
        let blame = try XCTUnwrap(LineBlame.parse(porcelain))
        XCTAssertEqual(blame.sha, "3f2a9c1e0b7d4a6f8e2c1b0a9d8e7f6a5b4c3d2e")
        XCTAssertEqual(blame.author, "Ada Byte")
        XCTAssertEqual(blame.summary, "Fix the login redirect")
        XCTAssertEqual(blame.date, Date(timeIntervalSince1970: 1_764_000_000))
        XCTAssertFalse(blame.isUncommitted)
        XCTAssertNil(LineBlame.parse("fatal: no such path 'x' in HEAD\n"))
        XCTAssertNil(LineBlame.parse(""))
    }

    func testWhatTheBarSays() throws {
        let blame = try XCTUnwrap(LineBlame.parse(porcelain))
        let now = Date(timeIntervalSince1970: 1_764_000_000 + 3 * 86_400 + 60)
        XCTAssertEqual(blame.said(now: now), "Ada Byte · 3 days ago · Fix the login redirect")
        XCTAssertEqual(blame.said(now: now, limit: 20).count, 20, "cut, with an ellipsis")
        let uncommitted = LineBlame(sha: String(repeating: "0", count: 40), author: "Not Committed Yet", date: nil, summary: "")
        XCTAssertEqual(uncommitted.said(), "Not committed yet")
        XCTAssertEqual(LineBlame.ago(from: now, to: now), "just now")
        XCTAssertEqual(LineBlame.ago(from: now, to: now.addingTimeInterval(3_600)), "1 hour ago")
        XCTAssertEqual(LineBlame.ago(from: now, to: now.addingTimeInterval(400 * 86_400)), "1 year ago")
    }

    func testOneLineAFileNamedLikeAnOptionIsAFile() {
        XCTAssertEqual(LineBlame.arguments(file: "-rf", line: 12), ["blame", "--porcelain", "-L", "12,12", "--", "-rf"])
        XCTAssertEqual(LineBlame.arguments(file: "a.swift", line: 0), ["blame", "--porcelain", "-L", "1,1", "--", "a.swift"])
    }

    func testFileHistorysSearchAndPath() {
        XCTAssertEqual(LineBlame.historyQuery("src/auth.swift"), "path:src/auth.swift")
        XCTAssertEqual(LineBlame.historyQuery("docs/My Notes.md"), "path:\"docs/My Notes.md\"")
        XCTAssertEqual(CommitSearch(LineBlame.historyQuery("docs/My Notes.md")).path, "docs/My Notes.md", "the search reads it back whole")
        let root = URL(fileURLWithPath: "/tmp/repo")
        XCTAssertEqual(TerminalWindowController.pathInRepository(URL(fileURLWithPath: "/tmp/repo/src/a.swift"), root: root), "src/a.swift")
        XCTAssertNil(TerminalWindowController.pathInRepository(URL(fileURLWithPath: "/tmp/other/a.swift"), root: root))
        XCTAssertNil(TerminalWindowController.pathInRepository(URL(fileURLWithPath: "/tmp/repo-x/a.swift"), root: root), "a sibling with the same prefix is outside")
    }

    func testARealLinesBlame() async throws {
        let repo = FileManager.default.temporaryDirectory.appendingPathComponent("blame-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: repo) }
        try FileManager.default.createDirectory(at: repo.appendingPathComponent("src"), withIntermediateDirectories: true)
        func git(_ arguments: [String]) async throws { _ = try await Git.run(arguments, in: repo) }
        try await git(["init", "-q", "-b", "main"])
        try "one\ntwo\n".write(to: repo.appendingPathComponent("src/a.swift"), atomically: true, encoding: .utf8)
        try await git(["add", "-A"])
        try await git(["-c", "user.email=a@example.test", "-c", "user.name=Ada", "commit", "-q", "-m", "First lines"])
        try "one\ntwo\nthree\n".write(to: repo.appendingPathComponent("src/a.swift"), atomically: true, encoding: .utf8)
        let folder = repo.appendingPathComponent("src")
        let second = LineBlame.parse(try await Git.run(LineBlame.arguments(file: "a.swift", line: 2), in: folder))
        XCTAssertEqual(second?.author, "Ada")
        XCTAssertEqual(second?.summary, "First lines")
        let third = LineBlame.parse(try await Git.run(LineBlame.arguments(file: "a.swift", line: 3), in: folder))
        XCTAssertEqual(third?.isUncommitted, true, "a line not committed yet")
    }
}
