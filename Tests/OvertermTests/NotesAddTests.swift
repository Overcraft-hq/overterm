import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermNotes

/// `notes_add` (NOTE-N2, D-14 (b)): an agent adds a new note — asked first,
/// only into folders open to agents, never over a file, headed with who.
@MainActor
final class NotesAddTests: XCTestCase {
    nonisolated(unsafe) private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("notes-add-\(UUID().uuidString)", isDirectory: true)
        for folder in ["Work", "Private"] {
            try FileManager.default.createDirectory(at: dir.appendingPathComponent(folder), withIntermediateDirectories: true)
        }
        try "# Plan\n".write(to: dir.appendingPathComponent("Work/Plan.md"), atomically: true, encoding: .utf8)
        try "# Diary\n".write(to: dir.appendingPathComponent("Private/Diary.md"), atomically: true, encoding: .utf8)
    }

    override func tearDownWithError() throws {
        NotesMCP.askOverride = nil
        try? FileManager.default.removeItem(at: dir)
    }

    private let author = NoteAddition.Author(agent: "Claude Code", checkout: "shop-api", branch: "feat/x")

    // MARK: Pure

    func testTheNameIsNeverAPath() {
        XCTAssertEqual(NoteAddition.name("../../etc/passwd"), "-..-etc-passwd")
        XCTAssertEqual(NoteAddition.name("a/b:c"), "a-b-c")
        XCTAssertEqual(NoteAddition.name(".hidden"), "hidden")
        XCTAssertEqual(NoteAddition.name("Summary.md"), "Summary")
        XCTAssertEqual(NoteAddition.name("two\nlines"), "two lines")
        XCTAssertEqual(NoteAddition.name("  "), "Note")
    }

    func testTheHeaderSaysWhoAndSecretsAreMasked() {
        let addition = NoteAddition(
            title: "Done", body: "Shipped.\napi_key=sk-abcdef123456\nDB postgres://me:hunter2@db/x\n", author: author)
        let text = addition.text(added: Date(timeIntervalSince1970: 0))
        XCTAssertTrue(text.hasPrefix("---\nadded-by: \"Claude Code\"\ncheckout: \"shop-api\"\nbranch: \"feat/x\"\nadded: 1970-01-01T00:00:00Z\n---\n"), text)
        XCTAssertFalse(text.contains("sk-abcdef123456"), text)
        XCTAssertFalse(text.contains("hunter2"), text)
        XCTAssertTrue(text.contains("Shipped."))
        // A quote or newline in a value can't break out of its property.
        XCTAssertEqual(NoteAddition.quoted("a\"b\\c\nd"), #""a\"b\\c d""#)
    }

    func testTheQuestionShowsTitleFolderAndFirstLines() {
        let body = (1...12).map { "line \($0)" }.joined(separator: "\n")
        let question = NoteAddition(title: "Summary", body: body, author: author).question(folder: "Work")
        XCTAssertTrue(question.contains("“Summary” in Work/"))
        XCTAssertTrue(question.contains("Claude Code · shop-api · feat/x"))
        XCTAssertTrue(question.contains("line 8"))
        XCTAssertFalse(question.contains("line 9"))
        XCTAssertTrue(question.contains("4 more lines"))
    }

    // MARK: The tool

    func testAddsANewNoteOnlyOnceAsked() async throws {
        let notes = NotesModel(vault: NotesVault(root: dir))
        var asked: WriteConfirmation?
        NotesMCP.askOverride = {
            asked = $0
            return true
        }
        let url = try await NotesMCP.add(
            title: "Plan", body: "Summary of the work.", folder: nil, author: author, notes: notes, scope: NotesAgentScope(["Work"]))
        XCTAssertEqual(url.lastPathComponent, "Plan 1.md", "never over the note that is there")
        XCTAssertEqual(try String(contentsOf: dir.appendingPathComponent("Work/Plan.md"), encoding: .utf8), "# Plan\n")
        let written = try String(contentsOf: url, encoding: .utf8)
        XCTAssertTrue(written.contains("added-by: \"Claude Code\""))
        XCTAssertTrue(written.hasSuffix("Summary of the work.\n"))
        XCTAssertEqual(asked?.button, "Add Note")
        XCTAssertTrue(asked?.detail.contains("“Plan” in Work/") ?? false, asked?.detail ?? "")
    }

    func testNoMeansNothingWritten() async throws {
        let notes = NotesModel(vault: NotesVault(root: dir))
        NotesMCP.askOverride = { _ in false }
        do {
            _ = try await NotesMCP.add(title: "Idea", body: "x", folder: "Work", author: author, notes: notes, scope: NotesAgentScope(["Work"]))
            XCTFail("added without a yes")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertTrue(error.message.contains("said no"), error.message)
        }
        XCTAssertFalse(FileManager.default.fileExists(atPath: dir.appendingPathComponent("Work/Idea.md").path))
    }

    func testOnlyIntoFoldersOpenToAgents() async throws {
        let notes = NotesModel(vault: NotesVault(root: dir))
        var asked = false
        NotesMCP.askOverride = { _ in
            asked = true
            return true
        }
        for folder in ["Private", "../outside", "Work/../Private"] {
            do {
                _ = try await NotesMCP.add(title: "Leak", body: "x", folder: folder, author: author, notes: notes, scope: NotesAgentScope(["Work"]))
                XCTFail("added into \(folder)")
            } catch is BrowserMCP.ToolError {}
        }
        do {
            _ = try await NotesMCP.add(title: "Leak", body: "x", folder: nil, author: author, notes: notes, scope: NotesAgentScope([]))
            XCTFail("added with no folder open")
        } catch is BrowserMCP.ToolError {}
        XCTAssertFalse(asked, "a refused folder is never asked about")
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: dir.appendingPathComponent("Private").path), ["Diary.md"])
    }

    func testAFileThatIsThereIsNeverWrittenOver() throws {
        let url = dir.appendingPathComponent("Work/Plan.md")
        XCTAssertThrowsError(try NoteFiles.add("new", to: url))
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), "# Plan\n")
    }

    // MARK: The setting

    func testTheSettingIsOffByDefaultAndHeld() throws {
        let spec = try XCTUnwrap(SettingsSchema.byKey["notes.agentWrites"])
        XCTAssertEqual(spec.defaultValue, .bool(false))
        XCTAssertTrue(spec.heldWhenEditedOutside)
        XCTAssertTrue(SettingsSchema.heldKeys.contains("notes.agentWrites"))
        let on: [String: SettingValue] = ["notes.agentAccess": .bool(true), "notes.agentWrites": .bool(true)]
        XCTAssertEqual(AgentToolsSummary.rows { on[$0] }.first { $0.feature == "Notes" }?.state, "reads; asks to add notes, each asked")
        let off: [String: SettingValue] = ["notes.agentAccess": .bool(true)]
        XCTAssertEqual(AgentToolsSummary.rows { off[$0] }.first { $0.feature == "Notes" }?.state, "on")
    }
}
