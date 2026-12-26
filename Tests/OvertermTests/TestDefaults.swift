import Foundation
import XCTest

extension XCTestCase {
    /// The name of a UserDefaults suite of this test's own: a plist in a
    /// temporary folder. Never a plain name: cfprefsd writes an empty plist
    /// after a domain is removed, once the test is over, and in
    /// ~/Library/Preferences they stay (30,690 on one Mac). Here the system
    /// clears what it writes late. As for `AppEnvironment.defaults`.
    func throwawaySuite() -> String {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-defaults-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        return folder.appendingPathComponent("defaults").path
    }
}

final class TestDefaultsTests: XCTestCase {
    /// No test names a suite itself, which would leave a plist behind.
    func testEverySuiteIsAThrowaway() throws {
        let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for file in try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        where file.pathExtension == "swift" && file.lastPathComponent != "TestDefaults.swift" {
            let text = try String(contentsOf: file, encoding: .utf8)
            let suites = text.components(separatedBy: "UserDefaults(suiteName:").count - 1
            let throwaways = text.components(separatedBy: "throwawaySuite()").count - 1
            XCTAssertEqual(suites, throwaways, "\(file.lastPathComponent): a suite's name is throwawaySuite()")
        }
    }

    func testAThrowawaySuiteKeepsItsValuesInItsOwnFile() throws {
        let suite = throwawaySuite()
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defaults.set("kept", forKey: "key")
        XCTAssertEqual(UserDefaults(suiteName: suite)?.string(forKey: "key"), "kept")
        XCTAssertNil(UserDefaults.standard.string(forKey: "key"))
    }
}
