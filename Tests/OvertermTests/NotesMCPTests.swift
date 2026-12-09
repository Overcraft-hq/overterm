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

/// What an agent can do with the notes: find them, read them — nothing else.
@MainActor
final class NotesMCPTests: XCTestCase {
    nonisolated(unsafe) private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("mcp-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("Projects"), withIntermediateDirectories: true)
        try "---\ntags: [work]\n---\n# Plan\nShip the notes.\n## Risks\nNone [[Ideas]]".write(
            to: dir.appendingPathComponent("Projects/Plan.md"), atomically: true, encoding: .utf8)
        try "See [[Plan]].".write(to: dir.appendingPathComponent("Ideas.md"), atomically: true, encoding: .utf8)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent(".obsidian"), withIntermediateDirectories: true)
        try "{}".write(to: dir.appendingPathComponent(".obsidian/app.json"), atomically: true, encoding: .utf8)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    private func text(_ result: [String: Any]) -> String {
        ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
    }

    func testSearchFindsNamesTagsAndLines() async throws {
        let notes = NotesModel(vault: NotesVault(root: dir))
        let byName = text(try await NotesMCP.call("notes_search", ["query": "plan"], notes: notes))
        XCTAssertTrue(byName.contains("- Projects/Plan.md"), byName)
        let byLine = text(try await NotesMCP.call("notes_search", ["query": "ship notes"], notes: notes))
        XCTAssertTrue(byLine.contains("Projects/Plan.md:5: Ship the notes."), byLine)
        let byTag = text(try await NotesMCP.call("notes_search", ["query": "#work"], notes: notes))
        XCTAssertTrue(byTag.contains("Projects/Plan.md"), byTag)
    }

    func testReadGivesTheNoteItsLinksAndBacklinks() async throws {
        let notes = NotesModel(vault: NotesVault(root: dir))
        let plan = text(try await NotesMCP.call("notes_read", ["note": "Plan"], notes: notes))
        XCTAssertTrue(plan.hasPrefix("# Projects/Plan.md\n\n---\ntags: [work]"), plan)
        XCTAssertTrue(plan.contains("Links to: Ideas.md"), plan)
        XCTAssertTrue(plan.contains("Linked from: Ideas.md"), plan)
        let section = text(try await NotesMCP.call("notes_read", ["note": "Plan#Risks"], notes: notes))
        XCTAssertTrue(section.contains("## Risks\nNone") && !section.contains("Ship"), section)
    }

    /// A base's view as rows; the base itself never written.
    func testBaseQueryReadsAViewsRows() async throws {
        let base = "filters: 'file.inFolder(\"Projects\")'\nviews:\n  - type: table\n    name: Work\n    order: [file.name, tags]\n"
        try base.write(to: dir.appendingPathComponent("Work.base"), atomically: true, encoding: .utf8)
        let notes = NotesModel(vault: NotesVault(root: dir))
        let rows = text(try await NotesMCP.call("notes_base_query", ["base": "Work"], notes: notes))
        XCTAssertTrue(rows.contains("- Projects/Plan.md | file.name: Plan.md | tags: work"), rows)
        XCTAssertFalse(rows.contains("Ideas.md"), rows)
        let named = text(try await NotesMCP.call("notes_base_query", ["base": "Work.base#Work"], notes: notes))
        XCTAssertTrue(named.contains("Projects/Plan.md"), named)
        for (target, view) in [("Work", "Missing"), ("Plan", ""), ("../Work", "")] {
            do {
                _ = try await NotesMCP.call("notes_base_query", ["base": target, "view": view].filter { !$0.value.isEmpty }, notes: notes)
                XCTFail("ran \(target) \(view)")
            } catch {}
        }
        XCTAssertEqual(try String(contentsOf: dir.appendingPathComponent("Work.base"), encoding: .utf8), base)
        XCTAssertTrue(NotesMCP.readTools.contains { $0["name"] as? String == "notes_base_query" })
    }

    func testNothingOutsideTheVaultIsRead() async {
        let notes = NotesModel(vault: NotesVault(root: dir))
        for target in ["../../etc/passwd", ".obsidian/app.json", "/etc/hosts", "Missing"] {
            do {
                _ = try await NotesMCP.call("notes_read", ["note": target], notes: notes)
                XCTFail("read \(target)")
            } catch {}
        }
    }

    /// Codex: a negative max_chars once trapped the whole app.
    func testAnyMaxCharsIsSafe() async throws {
        let notes = NotesModel(vault: NotesVault(root: dir))
        for limit in [-1, 0, Int.max] {
            let result = text(try await NotesMCP.call("notes_read", ["note": "Plan", "max_chars": limit], notes: notes))
            XCTAssertTrue(result.hasPrefix("# Projects/Plan.md"), "\(limit)")
        }
    }

    /// NOTE-G5: a note's text lands in the agent's transcript — what looks
    /// like a credential in it is masked, in a read, a search's lines and
    /// a branch note's tasks alike; the rest of the note as written.
    func testWhatLooksSecretIsMaskedOnTheWayToAnAgent() async throws {
        try "# Deploy\naws key AKIAIOSFODNN7EXAMPLE here\npassword: hunter2\n- [ ] rotate token=abcdef123456\nplain words".write(
            to: dir.appendingPathComponent("Deploy.md"), atomically: true, encoding: .utf8)
        let notes = NotesModel(vault: NotesVault(root: dir))
        let read = text(try await NotesMCP.call("notes_read", ["note": "Deploy"], notes: notes))
        XCTAssertFalse(read.contains("AKIAIOSFODNN7EXAMPLE"), read)
        XCTAssertFalse(read.contains("hunter2"), read)
        XCTAssertFalse(read.contains("abcdef123456"), read)
        XCTAssertTrue(read.contains(Secrets.credentialMask) && read.contains("plain words"), read)
        let found = text(try await NotesMCP.call("notes_search", ["query": "aws key"], notes: notes))
        XCTAssertTrue(found.contains("Deploy.md:2:"), found)
        XCTAssertFalse(found.contains("AKIAIOSFODNN7EXAMPLE"), found)
        let index = notes.index
        let branch = NotesMCP.branchText(path: "Deploy.md", branch: "main", text: "", index: index)
        XCTAssertFalse(branch.contains("abcdef123456"), branch)
    }
}
