import XCTest

@testable import Overterm

/// A folder that isn't there was deleted only when its disk is there.
final class GoneFolderTests: XCTestCase {
    private let root = FileManager.default.temporaryDirectory.resolvingSymlinksInPath()
        .appendingPathComponent("ot-gone-\(UUID().uuidString)", isDirectory: true)

    override func tearDown() {
        try? FileManager.default.removeItem(at: root)
    }

    func testOnlyWhatWasDeletedIsGone() throws {
        let files = FileManager.default
        let volumes = root.appendingPathComponent("Volumes").path
        try files.createDirectory(atPath: volumes + "/Work/r/shop", withIntermediateDirectories: true)
        try files.createDirectory(atPath: root.path + "/home/r", withIntermediateDirectories: true)
        try files.createSymbolicLink(atPath: root.path + "/home/work", withDestinationPath: volumes + "/Work/r")
        try files.createSymbolicLink(atPath: root.path + "/home/away", withDestinationPath: volumes + "/Away/r")
        try Data().write(to: root.appendingPathComponent("home/file"))
        func isGone(_ path: String) -> Bool { GoneFolder.isGone(root.path + path, volumes: volumes) }

        for there in ["/Volumes/Work/r/shop", "/home/r", "/home/work/shop", "/home/file"] { XCTAssertFalse(isGone(there), there) }
        for deleted in ["/Volumes/Work/r/shop-wt", "/Volumes/Work/q/x", "/home/r/shop", "/home/q/deep/er", "/home/work/shop-wt"] {
            XCTAssertTrue(isGone(deleted), deleted)
        }
        for away in ["/Volumes/Away", "/Volumes/Away/r/shop", "/home/away", "/home/away/shop"] { XCTAssertFalse(isGone(away), away) }
        XCTAssertFalse(isGone("/home/file/shop"), "nobody knows what the file stands for")
        XCTAssertFalse(GoneFolder.isGone("/Volumes/ot-\(UUID().uuidString)/r"), "macOS's own")
        XCTAssertFalse(GoneFolder.isGone(""), "no path")
        // A stick by the name of the one the checkout was on: nobody knows whether it is that one.
        let stick = { (folder: String) in !folder.hasPrefix(volumes + "/Work") }
        func isGoneBesideAStick(_ path: String) -> Bool { GoneFolder.isGone(root.path + path, volumes: volumes, isOwn: stick) }
        XCTAssertFalse(isGoneBesideAStick("/Volumes/Work/r/shop-wt"))
        XCTAssertFalse(isGoneBesideAStick("/Volumes/Work/q/x"))
        XCTAssertTrue(isGoneBesideAStick("/home/r/shop"))
    }

    func testOnlyTheMacsOwnDisksStay() {
        XCTAssertTrue(GoneFolder.isOnOwnDisk("/"))
        XCTAssertTrue(GoneFolder.isOnOwnDisk("/Users"), "the data volume")
        XCTAssertTrue(GoneFolder.isOnOwnDisk("/Volumes"), "the folder, not what is in it")
        XCTAssertFalse(GoneFolder.isOnOwnDisk("/dev"), "no disk")
        XCTAssertFalse(GoneFolder.isOnOwnDisk("/ot-\(UUID().uuidString)"))
    }

    @MainActor
    func testATaskOnADiskThatIsAwayStays() {
        let file = root.appendingPathComponent("tasks.json")
        let records = TaskRecords(file: file)
        let away = "/Volumes/ot-\(UUID().uuidString)/shop-wt"
        records.started(TaskRecord(worktree: away, repo: "/r", branch: "away"))
        records.started(TaskRecord(worktree: root.path + "/deleted", repo: "/r", branch: "deleted"))
        records.pruneGone()
        XCTAssertEqual(records.records.map(\.branch), ["away"])
    }
}
