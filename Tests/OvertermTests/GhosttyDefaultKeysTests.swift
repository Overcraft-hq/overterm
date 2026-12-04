import XCTest

@testable import Overterm

/// TERM-U9: every Ghostty v1.4.0 macOS default the app is asked to carry
/// out has an answer — handled, unbound for a menu command, or said to be
/// unavailable — so none takes its key and does nothing.
@MainActor
final class GhosttyDefaultKeysTests: XCTestCase {
    /// The list is Ghostty's pin's: bumping Ghostty means reading its
    /// `Config.zig` again and updating `GhosttyDefaultKeys.macOS`.
    func testTheListIsThePinnedGhosttys() throws {
        let script = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Scripts/build-ghosttykit.sh")
        let text = try String(contentsOf: script, encoding: .utf8)
        XCTAssertTrue(
            text.contains("GHOSTTY_REF=\"v\(GhosttyDefaultKeys.ghosttyVersion)\""),
            "Ghostty was bumped: check its macOS default keybinds and update GhosttyDefaultKeys")
    }

    /// ⌘N (new_window) and ⌥⌘I (inspector) aren't Overterm's: each says so.
    func testUnavailableDefaultsSaySo() {
        let unavailable = GhosttyDefaultKeys.macOS.filter { $0.answer == .unavailable }
        XCTAssertEqual(Set(unavailable.map(\.action)), ["new_window", "inspector"])
        XCTAssertEqual(unavailable.first { $0.action == "new_window" }?.key, "super+n")
        for binding in unavailable {
            let words = GhosttyDefaultKeys.unavailable(binding.action)
            XCTAssertNotNil(words, binding.action)
            XCTAssertFalse(words?.isEmpty ?? true)
        }
        XCTAssertTrue(GhosttyDefaultKeys.unavailable("new_window")?.contains("one window") ?? false)
        XCTAssertNil(GhosttyDefaultKeys.unavailable("new_tab"))
    }

    /// The actions `GhosttyRuntime.perform` carries out for a default key.
    func testHandledDefaultsAreTheOnesPerformAnswers() {
        let performed: Set<String> = [
            "reload_config", "open_config", "previous_tab", "next_tab", "goto_tab", "last_tab", "toggle_fullscreen",
            "toggle_split_zoom", "toggle_command_palette", "quit", "close_surface", "close_tab", "close_window",
            "close_all_windows", "new_tab", "new_split", "goto_split", "resize_split", "equalize_splits",
        ]
        let handled = Set(GhosttyDefaultKeys.macOS.filter { $0.answer == .handled }.map(\.action))
        XCTAssertEqual(handled, performed)
    }

    /// A default unbound for a menu command really is: the menu command is
    /// on that key, has no Ghostty action, and `ghosttyLines` writes the
    /// unbind (⌃⌘F, Focus on This Group, over Ghostty's full screen).
    func testUnboundDefaultsAreUnboundForTheirMenuCommand() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let keys = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        var unbound = 0
        for binding in GhosttyDefaultKeys.macOS {
            guard case .unbound(let id) = binding.answer else { continue }
            unbound += 1
            let command = try XCTUnwrap(KeyCommands.byID[id], id)
            XCTAssertTrue(command.menu, id)
            XCTAssertNil(command.ghostty, id)
            let key = try XCTUnwrap(keys.key(for: command), id)
            XCTAssertEqual(key.ghostty, binding.key, id)
            XCTAssertTrue(keys.ghosttyLines.contains("keybind = \(binding.key)=unbind"), "\(id): \(keys.ghosttyLines)")
        }
        XCTAssertEqual(unbound, 1)
    }

    /// Each key is listed once.
    func testEachKeyOnce() {
        let keys = GhosttyDefaultKeys.macOS.map(\.key)
        XCTAssertEqual(keys.count, Set(keys).count)
    }
}
