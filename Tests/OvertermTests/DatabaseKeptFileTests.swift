import XCTest

@testable import OvertermCore
@testable import OvertermDatabase

/// The panel's own files: an entry not read hides no other and is kept, a
/// file not read is never written over.
final class DatabaseKeptFileTests: XCTestCase {
    private var folder: URL!
    private var file: URL { folder.appendingPathComponent("bindings.json") }

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-kept-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() { try? FileManager.default.removeItem(at: folder) }

    private func kept(setAside: @escaping (URL) -> URL? = { UnreadableFile.setAside($0) }) -> DatabaseKeptFile {
        DatabaseKeptFile(file, one: "binding", many: "bindings", setAside: setAside)
    }

    func testAnEntryNotReadHidesNoOtherAndIsWrittenBack() throws {
        let id = UUID()
        try Data(#"{"\#(id.uuidString)": ["/work/shop"], "\#(UUID().uuidString)": {"later": 1}, "no id": ["/work/a"]}"#.utf8).write(to: file)
        var kept = kept()
        var map = kept.map(of: [String].self)
        XCTAssertEqual(map, [id: ["/work/shop"]])
        XCTAssertEqual(kept.note, "2 bindings aren't shown: this version of Overterm can't read them. Kept in the file as they are.")
        map[UUID()] = ["/work/new"]
        kept.write(map)
        let written = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        XCTAssertEqual(written.count, 4)
        XCTAssertEqual(written["no id"] as? [String], ["/work/a"])
        XCTAssertTrue(written.values.contains { ($0 as? [String: Int]) == ["later": 1] })
        XCTAssertEqual(kept.map(of: [String].self), map)
    }

    func testAListKeepsWhatItCantRead() throws {
        try Data(#"[1, "two", {"three": 3}, 4]"#.utf8).write(to: file)
        var kept = kept()
        XCTAssertEqual(kept.list(of: Int.self), [1, 4])
        XCTAssertEqual(kept.unreadCount, 2)
        kept.write([1, 4, 5])
        let written = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [Any])
        XCTAssertEqual(written as NSArray, [1, 4, 5, "two", ["three": 3]] as NSArray)
    }

    func testAFileThatIsNoListIsSetAside() throws {
        try Data("{ \"half".utf8).write(to: file)
        var kept = kept()
        XCTAssertTrue(kept.map(of: [String].self).isEmpty)
        let aside = try XCTUnwrap(kept.aside)
        XCTAssertEqual(kept.note, "The bindings couldn't be read: bindings.json is kept as \(aside.lastPathComponent), and a new one is begun.")
        kept.write([UUID(): ["/work/shop"]])
        XCTAssertEqual(try String(contentsOf: aside, encoding: .utf8), "{ \"half")
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path))
    }

    func testAFileNotReadNorMovedIsNeverWrittenOver() throws {
        try Data("{ \"half".utf8).write(to: file)
        var kept = kept(setAside: { _ in nil })
        XCTAssertTrue(kept.map(of: [String].self).isEmpty)
        kept.write([UUID(): ["/work/shop"]])
        XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), "{ \"half")
        XCTAssertTrue(kept.note?.contains("left as it is") == true, kept.note ?? "nil")
    }

    func testNoFileIsNothingToSay() {
        var kept = kept()
        XCTAssertTrue(kept.map(of: [String].self).isEmpty)
        XCTAssertNil(kept.note)
    }
}
