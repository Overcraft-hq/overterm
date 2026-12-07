import XCTest

@testable import OvertermNotes

/// NOTE-N7: a pull request's review note, and what a post of it sends.
final class PullRequestNoteTests: XCTestCase {
    private let json = """
        {"number": 42, "title": "Retry the upload", "url": "https://github.com/acme/app/pull/42",
         "author": {"login": "dana"}, "baseRefName": "main", "headRefName": "fix/retry",
         "files": [{"path": "Sources/Upload.swift", "additions": 3}, {"path": "README.md"}]}
        """

    func testGhsAnswerIsRead() throws {
        let facts = try XCTUnwrap(PullRequestNote.facts(fromJSON: Data(json.utf8)))
        XCTAssertEqual(facts.number, 42)
        XCTAssertEqual(facts.author, "dana")
        XCTAssertEqual(facts.head, "fix/retry")
        XCTAssertEqual(facts.files, ["Sources/Upload.swift", "README.md"])
        XCTAssertNil(PullRequestNote.facts(fromJSON: Data("[]".utf8)))
        XCTAssertNil(PullRequestNote.facts(fromJSON: Data(#"{"number": 1}"#.utf8)))
    }

    func testTheNoteIsAPullRequestsAndItsFilesAChecklist() throws {
        let facts = try XCTUnwrap(PullRequestNote.facts(fromJSON: Data(json.utf8)))
        let text = PullRequestNote.text(facts, repo: "app", checkout: "/srv/app", date: Date(timeIntervalSince1970: 0))
        XCTAssertTrue(text.hasPrefix("---\npr: 42\nurl: https://github.com/acme/app/pull/42\n"))
        XCTAssertTrue(text.contains("# PR #42: Retry the upload"))
        XCTAssertTrue(text.contains("- [ ] `Sources/Upload.swift`\n- [ ] `README.md`"))
        XCTAssertTrue(text.contains("by @dana into `main`"))
        let pr = try XCTUnwrap(PullRequestNote.pullRequest(of: text))
        XCTAssertEqual(pr.number, 42)
        XCTAssertEqual(pr.url, "https://github.com/acme/app/pull/42")
        XCTAssertEqual(PullRequestNote.path(repo: "acme/app", number: 42), "Reviews/acme-app/PR 42.md")
    }

    func testAPostIsTheNoteWithoutItsProperties() {
        XCTAssertEqual(PullRequestNote.comment(from: "---\npr: 4\n---\n\n# Review\nLooks good.\n\n"), "# Review\nLooks good.")
        XCTAssertNil(PullRequestNote.comment(from: "---\npr: 4\n---\n\n  \n"))
        let long = String(repeating: "x", count: PullRequestNote.commentLimit + 10)
        let cut = PullRequestNote.comment(from: long)
        XCTAssertEqual(cut?.count, PullRequestNote.commentLimit)
        XCTAssertTrue(cut?.hasSuffix("longer than a comment can be)") == true)
    }

    func testANoteWithoutAPullRequestIsNone() {
        XCTAssertNil(PullRequestNote.pullRequest(of: "# Just a note"))
        XCTAssertNil(PullRequestNote.pullRequest(of: "---\npr: soon\n---\n"))
    }

    func testLinksAreComparedLoosely() {
        XCTAssertTrue(PullRequestNote.sameLink("https://github.com/Acme/app/pull/42/", "https://github.com/acme/app/pull/42"))
        XCTAssertFalse(PullRequestNote.sameLink("https://github.com/acme/app/pull/42", "https://github.com/acme/other/pull/42"))
        XCTAssertFalse(PullRequestNote.sameLink(nil, "x"))
    }

    func testAPostNamesTheRepositoryAndNumberItsLinkSays() {
        XCTAssertEqual(PullRequestNote.reference("https://github.com/acme/app/pull/42"), "acme/app#42")
        XCTAssertEqual(PullRequestNote.reference(" https://github.example.com/acme/app/pull/7/files "), "acme/app#7")
        XCTAssertNil(PullRequestNote.reference("https://github.com/acme/app/issues/42"))
        XCTAssertNil(PullRequestNote.reference("42"))
        XCTAssertNil(PullRequestNote.reference("http://github.com/acme/app/pull/42"), "https only")
    }
}
