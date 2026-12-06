import AppKit
import XCTest

@testable import Overterm

final class PaneScreenshotTests: XCTestCase {
    private let date = Date(timeIntervalSince1970: 1_796_000_000)
    private let utc = TimeZone(identifier: "UTC")!

    func testFileNameIsThePaneAndTheTime() {
        XCTAssertEqual(PaneScreenshot.fileName("localhost", at: date, timeZone: utc), "localhost 2026-11-30 at 00.53.20.png")
        XCTAssertEqual(PaneScreenshot.fileName("iPhone 17 Pro", at: date, timeZone: utc), "iPhone 17 Pro 2026-11-30 at 00.53.20.png")
    }

    func testFileNameNeverMakesAFolder() {
        let name = PaneScreenshot.fileName("a/b:c", at: date, timeZone: utc)
        XCTAssertFalse(name.contains("/"))
        XCTAssertFalse(name.contains(":"))
        XCTAssertTrue(PaneScreenshot.fileName("  ", at: date, timeZone: utc).hasPrefix("Screenshot "))
    }

    func testSaveNumbersTwoInOneSecond() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("pane-shots-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let png = Data([0x89, 0x50, 0x4E, 0x47])
        let first = try PaneScreenshot.save(png, source: "Browser", at: date, in: folder)
        let second = try PaneScreenshot.save(png, source: "Browser", at: date, in: folder)
        XCTAssertNotEqual(first, second)
        XCTAssertTrue(second.lastPathComponent.hasSuffix(" 2.png"), second.lastPathComponent)
        XCTAssertEqual(try Data(contentsOf: second), png)
    }

    func testCopyPutsTheImageAndTheFileOnTheClipboard() throws {
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("overterm-test-\(UUID().uuidString)"))
        defer { pasteboard.releaseGlobally() }
        let png = Data([0x89, 0x50, 0x4E, 0x47, 1, 2, 3])
        let file = URL(fileURLWithPath: "/tmp/shot.png")
        PaneScreenshot.copy(png, file: file, to: pasteboard)
        XCTAssertEqual(pasteboard.data(forType: .png), png)
        XCTAssertEqual(pasteboard.string(forType: .fileURL), file.absoluteString)
    }
}
