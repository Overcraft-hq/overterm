import XCTest

@testable import Overterm
@testable import OvertermShell

/// The Files panel's moves, copies and duplicates (EDIT-G7): the names a
/// copy takes and the drops refused. The window's moving is the `files`
/// scenario's (`fileTreeTransferChecks`).
final class FileTreeTransferTests: XCTestCase {
    private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-transfer-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: dir)
    }

    func testADuplicateIsNamedAsFindersIs() {
        let none: (String) -> Bool = { _ in false }
        XCTAssertEqual(FileTreeTransfer.duplicateName("main.swift", isDirectory: false, taken: none), "main copy.swift")
        XCTAssertEqual(FileTreeTransfer.duplicateName("Makefile", isDirectory: false, taken: none), "Makefile copy")
        XCTAssertEqual(FileTreeTransfer.duplicateName(".env", isDirectory: false, taken: none), ".env copy", "a dot file is all name")
        XCTAssertEqual(FileTreeTransfer.duplicateName("a.tar.gz", isDirectory: false, taken: none), "a.tar copy.gz")
        XCTAssertEqual(FileTreeTransfer.duplicateName("v1.2", isDirectory: true, taken: none), "v1.2 copy", "a folder's name has no extension")
    }

    func testADuplicateTakesTheFirstFreeNumber() {
        let taken: Set = ["main copy.swift", "main copy 2.swift"]
        XCTAssertEqual(FileTreeTransfer.duplicateName("main.swift", isDirectory: false) { taken.contains($0) }, "main copy 3.swift")
        // A copy's duplicate isn't "copy copy".
        let copies: Set = ["a copy.txt"]
        XCTAssertEqual(FileTreeTransfer.duplicateName("a copy.txt", isDirectory: false) { copies.contains($0) }, "a copy 2.txt")
        XCTAssertEqual(FileTreeTransfer.duplicateName("a copy 2.txt", isDirectory: false) { copies.contains($0) || $0 == "a copy 2.txt" }, "a copy 3.txt")
        XCTAssertEqual(FileTreeTransfer.duplicateName(" copy", isDirectory: false) { _ in false }, " copy copy", "a name that is only the word keeps it")
    }

    func testADropIsRefusedOutsideTheCheckoutAndIntoItself() {
        let root = dir.appendingPathComponent("repo")
        let src = root.appendingPathComponent("Sources")
        let file = src.appendingPathComponent("main.swift")
        let docs = root.appendingPathComponent("docs")
        func refusal(_ source: URL, _ folder: URL, root: URL? = root, copy: Bool = false) -> FileTreeTransfer.Refusal? {
            FileTreeTransfer.refusal(moving: source, into: folder, root: root, copy: copy)
        }
        XCTAssertNil(refusal(file, docs))
        XCTAssertNil(refusal(file, root), "up to the checkout's top")
        XCTAssertNil(refusal(src, docs))
        XCTAssertEqual(refusal(file, docs, root: nil), .outsideCheckout, "no checkout, no move")
        XCTAssertEqual(refusal(dir.appendingPathComponent("elsewhere.txt"), docs), .outsideCheckout, "a file from outside")
        XCTAssertEqual(refusal(file, dir), .outsideCheckout, "into a folder above the checkout")
        XCTAssertEqual(refusal(root, docs), .outsideCheckout, "the checkout itself never moves")
        XCTAssertEqual(refusal(dir.appendingPathComponent("repo-other/a"), root), .outsideCheckout, "a sibling sharing the prefix is outside")
        XCTAssertEqual(refusal(src, src), .intoItself)
        XCTAssertEqual(refusal(src, src.appendingPathComponent("App")), .intoItself, "nor into a folder under it")
        XCTAssertEqual(refusal(src, src.appendingPathComponent("App"), copy: true), .intoItself, "a copy neither")
        XCTAssertEqual(refusal(file, src), .alreadyThere)
        XCTAssertNil(refusal(file, src, copy: true), "a copy into its own folder is a duplicate, asked about")
        XCTAssertNil(FileTreeTransfer.Refusal.alreadyThere.message, "nothing to say for a drop where it was")
        XCTAssertNotNil(FileTreeTransfer.Refusal.intoItself.message)
    }

    func testTheTargetKeepsItsName() {
        XCTAssertEqual(
            FileTreeTransfer.target(for: URL(fileURLWithPath: "/r/a/b.txt"), in: URL(fileURLWithPath: "/r/c")).path, "/r/c/b.txt")
    }

    /// What the window asks before it moves: something there, even a link
    /// to nothing — never a move over it.
    func testSomethingThereIsSeenEvenABrokenLink() throws {
        let file = dir.appendingPathComponent("a.txt")
        XCTAssertFalse(TerminalWindowController.itemExists(file))
        try "a".write(to: file, atomically: true, encoding: .utf8)
        XCTAssertTrue(TerminalWindowController.itemExists(file))
        let link = dir.appendingPathComponent("gone")
        try FileManager.default.createSymbolicLink(atPath: link.path, withDestinationPath: "nowhere")
        XCTAssertTrue(TerminalWindowController.itemExists(link))
    }

    /// A move and a copy as the window does them, the tree reading the
    /// result: the name is free, so neither replaces anything.
    @MainActor func testAMoveAndACopyShowInTheTree() throws {
        let src = dir.appendingPathComponent("src")
        let docs = dir.appendingPathComponent("docs")
        try FileManager.default.createDirectory(at: src, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: docs, withIntermediateDirectories: true)
        let file = src.appendingPathComponent("a.txt")
        try "a".write(to: file, atomically: true, encoding: .utf8)
        let tree = FileTreeModel()
        tree.setRoot(dir)
        XCTAssertNil(FileTreeTransfer.refusal(moving: file, into: docs, root: tree.root, copy: false))
        let moved = FileTreeTransfer.target(for: file, in: docs)
        XCTAssertFalse(TerminalWindowController.itemExists(moved))
        try FileManager.default.moveItem(at: file, to: moved)
        let copyName = FileTreeTransfer.duplicateName("a.txt", isDirectory: false) { TerminalWindowController.itemExists(docs.appendingPathComponent($0)) }
        XCTAssertEqual(copyName, "a copy.txt")
        try FileManager.default.copyItem(at: moved, to: docs.appendingPathComponent(copyName))
        tree.reload()
        let docsRow = try XCTUnwrap(tree.rows.first { $0.entry.name == "docs" })
        tree.toggle(docsRow)
        XCTAssertEqual(tree.rows.filter { $0.depth == 1 }.map(\.entry.name).sorted(), ["a copy.txt", "a.txt"], "\(tree.rows.map(\.entry.name))")
    }
}
