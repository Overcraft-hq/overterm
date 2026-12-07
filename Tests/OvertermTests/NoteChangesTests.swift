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

    func testARenameOfCaseOnlyIsNotItsOwnOldPlaceTaken() {
        let move = NoteChange.Move(from: "/vault/plan.md", to: "/vault/Plan.md")
        let change = NoteChange(label: "Moved", vault: vault, files: [], move: move)
        // A disk that ignores case: both names are there, and one file.
        XCTAssertNil(change.refusal(read: { _ in nil }, exists: { _ in true }, sameFile: { _, _ in true }))
        XCTAssertNotNil(change.refusal(read: { _ in nil }, exists: { _ in true }, sameFile: { _, _ in false }), "another file took it")
    }

    func testAPutBackStoppedPartwayKeepsOnlyWhatIsLeftWhereItIsNow() throws {
        let move = NoteChange.Move(from: "/vault/Old", to: "/vault/New")
        let a = NoteChange.File(path: "/vault/New/a.md", before: "a0", after: "a1")
        let b = NoteChange.File(path: "/vault/Other.md", before: "b0", after: "b1")
        let change = NoteChange(label: "Moved", vault: vault, files: [a, b], move: move)
        let left = try XCTUnwrap(change.remainder(restored: [a], moveUndone: true))
        XCTAssertNil(left.move, "the move is undone already")
        XCTAssertEqual(left.files.map(\.path), ["/vault/Other.md"])
        XCTAssertEqual(left.label, change.label)
        XCTAssertNotEqual(left.id, change.id)
        let notMoved = try XCTUnwrap(change.remainder(restored: [], moveUndone: false))
        XCTAssertEqual(notMoved.move, move)
        XCTAssertEqual(change.remainder(restored: [a], moveUndone: true)?.files.first?.path, "/vault/Other.md")
        XCTAssertEqual(
            NoteChange(label: "x", vault: vault, files: [a], move: move).remainder(restored: [], moveUndone: true)?.files.map(\.path), ["/vault/Old/a.md"],
            "a file under the moved folder is where the undone move put it")
        XCTAssertNil(NoteChange(label: "x", vault: vault, files: [a]).remainder(restored: [a], moveUndone: false), "nothing left")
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

    func testTheExpiredGoWithoutAChange() throws {
        let store = NoteChanges(folder: dir)
        let now = Date()
        store.record(NoteChange(label: "new", vault: vault, files: [.init(path: "/a", before: "", after: "")], date: now))
        // A week and a day old, as a copy left from an earlier run is.
        let old = String(format: "%013.0f", (now.timeIntervalSince1970 - 8 * 86_400) * 1000) + "-old.json"
        XCTAssertTrue(FileManager.default.createFile(atPath: dir.appendingPathComponent(old).path, contents: Data("{}".utf8)))
        store.sweep(now: now)
        let kept = try FileManager.default.contentsOfDirectory(atPath: dir.path)
        XCTAssertFalse(kept.contains(old), "swept without a record or a read")
        XCTAssertEqual(kept.count, 1)
    }

    func testStartingWithoutKeepingForgetsEveryCopy() {
        let store = NoteChanges(folder: dir)
        store.record(NoteChange(label: "kept", vault: vault, files: [.init(path: "/a", before: "", after: "")]))
        store.startSweeping(keeping: false)
        let path = dir.path
        let gone = expectation(
            for: NSPredicate { _, _ in ((try? FileManager.default.contentsOfDirectory(atPath: path)) ?? []).isEmpty }, evaluatedWith: nil)
        wait(for: [gone], timeout: 5)
    }

    func testForgettingAtLaunchKeepsWhatCameAfter() throws {
        let store = NoteChanges(folder: dir)
        let launch = Date()
        store.record(NoteChange(label: "before", vault: vault, files: [.init(path: "/a", before: "", after: "")], date: launch.addingTimeInterval(-60)))
        store.record(NoteChange(label: "after", vault: vault, files: [.init(path: "/a", before: "", after: "")], date: launch.addingTimeInterval(1)))
        store.forget(before: launch)
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: dir.path).count, 1)
        XCTAssertEqual(store.last()?.label, "after", "a copy recorded after launch, the setting turned on, stays")
    }

    func testNothingChangedIsNotKept() {
        let store = NoteChanges(folder: dir)
        store.record(NoteChange(label: "none", vault: vault, files: []))
        XCTAssertNil(store.last())
    }
}
