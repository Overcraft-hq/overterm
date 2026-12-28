import XCTest

@testable import Overterm
@testable import OvertermCore

/// Taking a setting out of settings.json however the file is laid out: a
/// Revert, a set to the default and a section's Reset leave none of it
/// behind, and never call trusted what still holds the value refused.
@MainActor
final class SettingsTakeBackTests: XCTestCase {
    private let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-back-\(UUID().uuidString)")
    private var url: URL { dir.appendingPathComponent("settings.json") }

    override func tearDown() { try? FileManager.default.removeItem(at: dir) }

    private func write(_ text: String) throws {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func text() -> String { (try? String(contentsOf: url, encoding: .utf8)) ?? "" }

    private func object() throws -> [String: Any] { try SettingsJSON.object(from: text()) }

    /// `outside` written over `before`, then Revert.
    private func reverted(_ before: String, _ outside: String) throws -> Settings {
        try write(before)
        let settings = Settings(url: url, watch: false)
        try write(outside)
        settings.reload()
        XCTAssertFalse(settings.held.isEmpty, outside)
        settings.revert(settings.held)
        return settings
    }

    func testRevertInAFileOfOneLine() throws {
        let settings = try reverted(#"{ "editor.tabSize": 3 }"#, #"{ "editor.tabSize": 3, "agents.killGuard": false } // mine"#)
        XCTAssertTrue(settings.held.isEmpty)
        XCTAssertTrue(settings.agentKillGuard)
        XCTAssertNil(try object()["agents.killGuard"], text())
        XCTAssertEqual(try object()["editor.tabSize"] as? Int, 3, text())
        XCTAssertTrue(text().contains("// mine"), text())
        // The next launch reads the same.
        let next = Settings(url: url, watch: false)
        XCTAssertTrue(next.held.isEmpty)
        XCTAssertTrue(next.agentKillGuard)
    }

    func testRevertOfAKeyWrittenTwice() throws {
        let before = "{\n  // mine\n  \"editor.tabSize\": 3\n}\n"
        for (first, second) in [("false", "false"), ("true", "false"), ("false", "true")] {
            let outside = "{\n  // mine\n  \"agents.killGuard\": \(first),\n  \"editor.tabSize\": 3,\n  \"agents.killGuard\": \(second)\n}\n"
            let settings = try reverted(before, outside)
            XCTAssertTrue(settings.held.isEmpty)
            XCTAssertTrue(settings.agentKillGuard)
            XCTAssertFalse(text().contains("killGuard"), text())
            XCTAssertTrue(text().contains("// mine"), text())
            XCTAssertEqual(try object()["editor.tabSize"] as? Int, 3, text())
            try? FileManager.default.removeItem(at: dir)
        }
    }

    func testRevertOfAKeyBehindAnotherOnItsLine() throws {
        let before = "{\n  // mine\n  \"editor.tabSize\": 3, // three\n  \"acme.unknown\": [1, null]\n}\n"
        let outside = "{\n  // mine\n  \"editor.tabSize\": 3, \"agents.killGuard\": false, // three\n  \"acme.unknown\": [1, null]\n}\n"
        let settings = try reverted(before, outside)
        XCTAssertTrue(settings.held.isEmpty)
        XCTAssertTrue(settings.agentKillGuard)
        XCTAssertEqual(Set(try object().keys), ["editor.tabSize", "acme.unknown"], text())
        XCTAssertTrue(text().contains("// mine") && text().contains("// three"), text())
    }

    /// The first on a line that holds others: they stay.
    func testRevertOfAKeyBeforeAnotherOnItsLine() throws {
        let settings = try reverted(
            "{\n  \"editor.tabSize\": 3\n}\n", "{\n  \"agents.killGuard\": false, \"editor.tabSize\": 3\n}\n")
        XCTAssertTrue(settings.held.isEmpty)
        XCTAssertEqual(settings.number("editor.tabSize"), 3)
        XCTAssertEqual(Set(try object().keys), ["editor.tabSize"], text())
    }

    func testRevertPutsBackAValueInAFileOfOneLine() throws {
        let before = #"{ "kubernetes.contexts": { "acme-prod": { "class": "production" } }, "editor.tabSize": 3 }"#
        let settings = try reverted(before, #"{ "editor.tabSize": 3, "acme.unknown": null }"#)
        XCTAssertTrue(settings.held.isEmpty)
        XCTAssertEqual(settings.kubernetesContextsClass("acme-prod"), "production")
        XCTAssertTrue(text().contains("acme.unknown"), text())
    }

    func testSetToTheDefaultAndResetInAFileOfOneLine() throws {
        let file = #"{ /* mine */ "acme.unknown": 1, "agents.killGuard": false, "editor.tabSize": 3 }"#
        try write(file)
        let settings = Settings(url: url, watch: false)
        XCTAssertTrue(settings.set("agents.killGuard", nil))
        XCTAssertTrue(settings.agentKillGuard)
        XCTAssertEqual(Set(try object().keys), ["acme.unknown", "editor.tabSize"], text())
        XCTAssertTrue(text().contains("/* mine */"), text())
        XCTAssertTrue(settings.reset(["editor.tabSize"]))
        XCTAssertNil(settings.fileText.range(of: "tabSize"), text())
        XCTAssertEqual(Set(try object().keys), ["acme.unknown"], text())
        XCTAssertTrue(text().contains("/* mine */"), text())
        // And one set where there was none.
        XCTAssertTrue(settings.set("editor.tabSize", .int(3)))
        XCTAssertEqual(settings.number("editor.tabSize"), 3)
        XCTAssertTrue(text().contains("/* mine */") && text().contains("acme.unknown"), text())
    }

    func testSettingAKeyWrittenTwice() throws {
        try write("{\n  \"editor.tabSize\": 3,\n  \"editor.tabSize\": 5\n}\n")
        let settings = Settings(url: url, watch: false)
        settings.set("editor.tabSize", .int(8))
        XCTAssertEqual(settings.number("editor.tabSize"), 8)
        XCTAssertEqual(text().components(separatedBy: "tabSize").count, 2, text())
        let next = Settings(url: url, watch: false)
        XCTAssertEqual(next.number("editor.tabSize"), 8)
    }

    func testAFileOfOnlyCommentsKeepsThem() throws {
        try write("// mine\n")
        let settings = Settings(url: url, watch: false)
        XCTAssertTrue(settings.set("editor.tabSize", .int(3)))
        XCTAssertTrue(text().hasPrefix("// mine"), text())
        XCTAssertEqual(Settings(url: url, watch: false).number("editor.tabSize"), 3)
    }

    /// A key of the same name inside another setting's value isn't it.
    func testANameInsideAnotherValueIsNotTheKey() throws {
        try write("{\n  \"acme.unknown\": {\n    \"agents.killGuard\": false\n  },\n  \"agents.killGuard\": false\n}\n")
        let settings = Settings(url: url, watch: false)
        settings.set("agents.killGuard", nil)
        XCTAssertEqual(Set(try object().keys), ["acme.unknown"], text())
        XCTAssertNotNil((try object()["acme.unknown"] as? [String: Any])?["agents.killGuard"], text())
    }

    func testSettingWithoutAValueSaysWhenItCannot() {
        XCTAssertNil(SettingsJSON.setting(#"{ "a": 1, "b": 2 }"#, key: "b", json: nil))
        XCTAssertEqual(SettingsJSON.setting(#"{ "a": 1 }"#, key: "b", json: nil), #"{ "a": 1 }"#)
    }

    /// JSON5's Infinity has no word in JSON: a setting Overterm doesn't
    /// know was left out of the file by the edit of another.
    func testAnEditKeepsWhatJSONHasNoWordFor() throws {
        for text in [
            "{\n  \"acme.unknown\": Infinity,\n  \"editor.tabSize\": 3\n}\n", #"{ "editor.tabSize": 3, "acme.unknown": [-Infinity, {"a/b": NaN}] }"#,
            "{\n  // why\n  \"editor.tabSize\": 3, \"acme.unknown\": {\"b\": +Infinity, \"a\": 1}\n}\n",
        ] {
            let edited = try XCTUnwrap(SettingsJSON.edited(text, key: "editor.tabSize", json: "8"))
            XCTAssertEqual(edited, text.replacingOccurrences(of: ": 3", with: ": 8"), "in place")
            let (was, now) = (try SettingsJSON.object(from: text), try SettingsJSON.object(from: edited))
            XCTAssertEqual(SettingsJSON.canonical(was["acme.unknown"]!), SettingsJSON.canonical(now["acme.unknown"]!))
        }
        XCTAssertEqual(SettingsJSON.canonical([Double.infinity, ["b": -Double.infinity, "a": 1.5] as [String: Any], "x"] as [Any]), #"[Infinity,{"a":1.5,"b":-Infinity},"x"]"#)
    }
}

extension Settings {
    fileprivate func kubernetesContextsClass(_ name: String) -> String? { value("kubernetes.contexts")?.entries?[name]?["class"]?.string }
}
