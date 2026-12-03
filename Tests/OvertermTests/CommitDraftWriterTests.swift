import XCTest

@testable import Overterm
@testable import OvertermCore

/// The composer's Draft (GIT-N4): the message from the files' reasons and
/// the repository's recent subjects — pure — then filled in for a real
/// repository's changes.
final class CommitDraftWriterTests: XCTestCase {
    private func edit(_ reason: String, at second: TimeInterval = 0, path: String = "/r/a.txt") -> ClaudeEdit {
        ClaudeEdit(
            path: path, tool: "Edit", time: Date(timeIntervalSince1970: 1_000 + second), session: "s", hunks: [], created: false,
            reason: .init(text: reason, source: .said))
    }

    private let areaLog = [
        CommitDraftWriter.RecentCommit(subject: "diff: cards fold past eight files", files: ["Sources/Overterm/Diff/DiffModel.swift"]),
        CommitDraftWriter.RecentCommit(subject: "tabs: a new tab joins no island", files: ["Sources/Overterm/Tabs/TabStore.swift"]),
        CommitDraftWriter.RecentCommit(subject: "diff: the badge counts renames once", files: ["Sources/Overterm/Diff/DiffPanelView.swift"]),
        CommitDraftWriter.RecentCommit(subject: "docs: the changes pane", files: ["docs/architecture.md"]),
    ]

    func testLogIsParsedIntoSubjectsAndFiles() {
        // As `git log -z` writes it: a name with a quote or a non-ASCII byte unquoted.
        let text = "\u{1E}diff: one\u{0}\nSources/a.swift\u{0}Sources/b \"ç\".swift\u{0}\u{0}\u{1E}Second subject\u{0}\nREADME.md\u{0}"
        XCTAssertEqual(
            CommitDraftWriter.parseLog(text),
            [.init(subject: "diff: one", files: ["Sources/a.swift", "Sources/b \"ç\".swift"]), .init(subject: "Second subject", files: ["README.md"])])
        XCTAssertEqual(CommitDraftWriter.parseLog(""), [])
    }

    func testAreaOfASubject() {
        XCTAssertEqual(CommitDraftWriter.area(of: "diff: cards fold"), "diff")
        XCTAssertEqual(CommitDraftWriter.area(of: "build/ci: pin it"), "build/ci")
        XCTAssertNil(CommitDraftWriter.area(of: "Fix the thing"))
        XCTAssertNil(CommitDraftWriter.area(of: "Note to self: this is a sentence"))
        XCTAssertNil(CommitDraftWriter.area(of: "diff: "))
    }

    func testStyleFollowsMostSubjects() {
        XCTAssertEqual(CommitDraftWriter.style(of: areaLog.map(\.subject)), .init(areaPrefixed: true, lowercase: true, period: false))
        XCTAssertEqual(
            CommitDraftWriter.style(of: ["Add the thing.", "Fix the other.", "Remove a third."]), .init(areaPrefixed: false, lowercase: false, period: true))
        // Too few commits to call it a habit.
        XCTAssertEqual(CommitDraftWriter.style(of: ["diff: one"]), .init())
    }

    func testAreaComesFromTheCommitsThatTouchedTheseFolders() {
        XCTAssertEqual(CommitDraftWriter.area(for: ["Sources/Overterm/Diff/DiffModel.swift"], recent: areaLog), "diff")
        XCTAssertEqual(CommitDraftWriter.area(for: ["Sources/Overterm/Tabs/Tab.swift"], recent: areaLog), "tabs")
        // Nothing like them committed before: their common folder.
        XCTAssertEqual(CommitDraftWriter.area(for: ["Tools/Lint/a.sh", "Tools/Lint/b.sh"], recent: []), "lint")
        XCTAssertNil(CommitDraftWriter.area(for: ["a.txt"], recent: []))
    }

    func testDraftInTheRepositorysStyle() {
        let reasons = ["Sources/Overterm/Diff/DiffModel.swift": [edit("Now let me make the draft button fill the message. Then test.")]]
        XCTAssertEqual(
            CommitDraftWriter.draft(files: ["Sources/Overterm/Diff/DiffModel.swift"], reasons: reasons, recent: areaLog),
            "diff: make the draft button fill the message")
        // A name stays as it is.
        XCTAssertEqual(CommitDraftWriter.cased("README gets a line", lowercase: true), "README gets a line")
        XCTAssertEqual(CommitDraftWriter.cased("Add it", lowercase: true), "add it")
    }

    func testTheReasonCoveringMostFilesLeadsAndTheRestFollow() {
        let reasons = [
            "a.txt": [edit("Count to three.", at: 1)],
            "b.txt": [edit("Count to three.", at: 2)],
            "c.txt": [edit("Say hello.", at: 3)],
        ]
        let recent = ["Add one.", "Fix two.", "Drop three."].map { CommitDraftWriter.RecentCommit(subject: $0, files: []) }
        XCTAssertEqual(
            CommitDraftWriter.draft(files: ["a.txt", "b.txt", "c.txt", "d.txt"], reasons: reasons, recent: recent),
            "Count to three.\n\n- Say hello (c.txt)")
    }

    func testNoReasonNamesTheFiles() {
        XCTAssertEqual(CommitDraftWriter.draft(files: ["x/a.txt"], reasons: [:], recent: []), "Update a.txt")
        XCTAssertEqual(CommitDraftWriter.draft(files: ["a", "b", "c"], reasons: [:], recent: []), "Update 3 files")
        XCTAssertEqual(CommitDraftWriter.draft(files: [], reasons: [:], recent: []), "")
    }

    func testALongSubjectIsCutAtAWordWithTheArea() {
        let long = String(repeating: "word ", count: 30)
        let draft = CommitDraftWriter.draft(
            files: ["Sources/Overterm/Diff/DiffModel.swift"], reasons: ["Sources/Overterm/Diff/DiffModel.swift": [edit(long)]], recent: areaLog)
        XCTAssertTrue(draft.hasPrefix("diff: word"), draft)
        XCTAssertLessThanOrEqual(draft.count, ReasonGroups.subjectLength)
        XCTAssertFalse(draft.hasSuffix(" "))
    }

    // MARK: In a repository

    @MainActor
    func testDraftFillsAnEmptyMessageAndNeverATypedOne() async throws {
        let repo = FileManager.default.temporaryDirectory.appendingPathComponent("commit-draft-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: repo.appendingPathComponent("lib"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: repo) }
        func git(_ arguments: [String]) async throws { _ = try await Git.run(arguments, in: repo) }
        try await git(["init", "-q", "-b", "main"])
        try await git(["config", "user.email", "t@example.com"])
        try await git(["config", "user.name", "T"])
        for (index, subject) in ["lib: start", "lib: grow", "docs: say so"].enumerated() {
            try "\(index)\n".write(to: repo.appendingPathComponent(subject.hasPrefix("lib") ? "lib/a.txt" : "README"), atomically: true, encoding: .utf8)
            try await git(["add", "."])
            try await git(["commit", "-q", "-m", subject])
        }
        try "changed\n".write(to: repo.appendingPathComponent("lib/a.txt"), atomically: true, encoding: .utf8)

        let model = DiffModel()
        model.setRoot(repo)
        for _ in 0..<100 where model.files.isEmpty { try await Task.sleep(nanoseconds: 50_000_000) }
        XCTAssertEqual(model.files.map(\.path), ["lib/a.txt"])
        XCTAssertTrue(model.canDraftMessage)
        let drafted = await model.draftCommitMessage()
        XCTAssertTrue(drafted)
        XCTAssertEqual(model.commitDraft, "lib: update a.txt")
        // Its own draft may be drafted again; a typed one is kept.
        XCTAssertTrue(model.canDraftMessage)
        model.commitDraft = "my own words"
        XCTAssertFalse(model.canDraftMessage)
        let again = await model.draftCommitMessage()
        XCTAssertFalse(again)
        XCTAssertEqual(model.commitDraft, "my own words")
    }
}
