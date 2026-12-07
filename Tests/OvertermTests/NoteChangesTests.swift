import XCTest

@testable import OvertermNotes

/// NOTE-N8: what Overterm wrote into closed notes, kept to put back.
final class NoteChangesTests: XCTestCase {
    private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("noteChanges-\(UUID().uuidString)", isDirectory: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private let vault = URL(fileURLWithPath: "/vault")

    func testANoteIsPutBackOnlyWhileItSaysWhatOvertermWrote() {
        let change = NoteChange(label: "Ticked a task in “Plan”", vault: vault, files: [.init(path: "/vault/Plan.md", before: "- [ ] a", after: "- [x] a")])
        XCTAssertNil(change.refusal(read: { _ in "- [x] a" }, exists: { _ in true }))
        XCTAssertEqual(
            change.refusal(read: { _ in "- [x] a\nmore" }, exists: { _ in true }),
            "“Plan” changed after Overterm wrote it — putting it back would lose that.")
        XCTAssertEqual(change.refusal(read: { _ in nil }, exists: { _ in true }), "“Plan” isn't there any more.")
    }

    func testAMoveIsUndoneOnlyWhileItsOldPlaceIsFree() {
        let move = NoteChange.Move(from: "/vault/Plan.md", to: "/vault/Work/Plan.md")
        let change = NoteChange(label: "Moved", vault: vault, files: [], move: move)
        XCTAssertNil(change.refusal(read: { _ in nil }, exists: { $0 == "/vault/Work/Plan.md" }))
        XCTAssertNotNil(change.refusal(read: { _ in nil }, exists: { _ in true }), "something took the old place")
        XCTAssertNotNil(change.refusal(read: { _ in nil }, exists: { _ in false }), "the note moved on again")
    }

    func testAMovedFoldersNotesGoBackUnderItsOldPlace() {
        let move = NoteChange.Move(from: "/vault/Old", to: "/vault/New")
        let files: [NoteChange.File] = [
            .init(path: "/vault/New/a.md", before: "", after: "x"), .init(path: "/vault/Other.md", before: "", after: "y"),
            .init(path: "/vault/Newer.md", before: "", after: "z"),
        ]
        let change = NoteChange(label: "Moved", vault: vault, files: files, move: move)
        XCTAssertEqual(change.files.map(change.restoredPath(of:)), ["/vault/Old/a.md", "/vault/Other.md", "/vault/Newer.md"])
    }

    func testTheQuestionSaysWhatAndWhen() {
        let now = Date()
        let change = NoteChange(
            label: "Added to “2026-12-07”", vault: vault, files: [.init(path: "/vault/2026-12-07.md", before: "", after: "x")],
            date: now.addingTimeInterval(-300))
        XCTAssertEqual(change.question(now: now), "Added to “2026-12-07”, 5 min ago.\nIts note goes back to what it said before: 2026-12-07.")
        XCTAssertEqual(NoteChange.age(of: now, now: now), "just now")
        XCTAssertEqual(NoteChange.age(of: now.addingTimeInterval(-7200), now: now), "2 h ago")
    }

    func testTheStoreKeepsTheNewestAndForgets() throws {
        let store = NoteChanges(folder: dir)
        XCTAssertNil(store.last())
        let now = Date()
        for offset in 0..<(NoteChanges.keep + 3) {
            store.record(
                NoteChange(
                    label: "\(offset)", vault: vault, files: [.init(path: "/vault/a.md", before: "b", after: "a")],
                    date: now.addingTimeInterval(Double(offset))))
        }
        XCTAssertEqual(store.last()?.label, "\(NoteChanges.keep + 2)")
        let kept = try FileManager.default.contentsOfDirectory(atPath: dir.path)
        XCTAssertEqual(kept.count, NoteChanges.keep, "the oldest swept")
        let attributes = try FileManager.default.attributesOfItem(atPath: dir.appendingPathComponent(kept[0]).path)
        XCTAssertEqual((attributes[.posixPermissions] as? NSNumber)?.intValue, 0o600, "a note's text, readable by its owner alone")
        store.forget(try XCTUnwrap(store.last()))
        XCTAssertEqual(store.last()?.label, "\(NoteChanges.keep + 1)")
        // A week old: gone.
        store.record(NoteChange(label: "old", vault: vault, files: [.init(path: "/a", before: "", after: "")], date: now.addingTimeInterval(-8 * 86_400)))
        XCTAssertFalse(try FileManager.default.contentsOfDirectory(atPath: dir.path).contains { $0.hasPrefix(String(format: "%013.0f", (now.timeIntervalSince1970 - 8 * 86_400) * 1000)) })
        store.forgetAll()
        XCTAssertNil(store.last())
        XCTAssertFalse(FileManager.default.fileExists(atPath: dir.path))
    }

    func testNothingChangedIsNotKept() {
        let store = NoteChanges(folder: dir)
        store.record(NoteChange(label: "none", vault: vault, files: []))
        XCTAssertNil(store.last())
    }
}
