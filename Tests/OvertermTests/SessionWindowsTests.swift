import XCTest

@testable import Overterm
@testable import OvertermShell

/// TERM-G3: the session file keeps several windows, the first where every
/// older file kept its one — so an older file loads as one window and an
/// older Overterm reads the first window of a newer one.
final class SessionWindowsTests: XCTestCase {
    private var url: URL!

    override func setUp() {
        url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-windows-\(UUID().uuidString)/session.json")
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
    }

    private func window(_ directory: String, selected: Int? = 0) -> SessionState {
        SessionState(tabs: [.init(workingDirectory: directory, isPinned: false)], selectedIndex: selected)
    }

    func testSeveralWindowsRoundTrip() throws {
        let state = SessionState.combining([window("/a"), window("/b"), window("/c")])
        XCTAssertEqual(state.tabs.first?.workingDirectory, "/a", "the first window stays at the top level")
        XCTAssertEqual(state.otherWindows?.count, 2)
        try state.save(to: url)
        let loaded = try XCTUnwrap(SessionState.load(from: url))
        XCTAssertEqual(loaded.windows.map { $0.tabs.first?.workingDirectory }, ["/a", "/b", "/c"])
        XCTAssertTrue(loaded.windows.allSatisfy { $0.otherWindows == nil })
    }

    func testOneWindowWritesNoWindowsKey() throws {
        let data = try SessionState.combining([window("/a")]).encoded()
        XCTAssertFalse(String(decoding: data, as: UTF8.self).contains("otherWindows"))
        XCTAssertEqual(SessionState.combining([]), .empty)
    }

    /// A file from before windows is one window.
    func testAnOlderFileIsOneWindow() throws {
        try SessionState.write(Data(#"{"tabs":[{"workingDirectory":"/old","isPinned":false}],"selectedIndex":0}"#.utf8), to: url)
        let loaded = try XCTUnwrap(SessionState.load(from: url))
        XCTAssertEqual(loaded.windows.count, 1)
        XCTAssertEqual(loaded.windows.first?.tabs.first?.workingDirectory, "/old")
    }

    /// What an older Overterm reads of a newer file: its decoder knows only
    /// the top level's keys, which are the first window's — the file loads,
    /// the other windows are left out.
    func testAnOlderReaderGetsTheFirstWindow() throws {
        struct OlderSession: Decodable {
            struct Tab: Decodable { var workingDirectory: String? }
            var tabs: [Tab]
            var selectedIndex: Int?
        }
        let data = try SessionState.combining([window("/first"), window("/second")]).encoded()
        let older = try JSONDecoder().decode(OlderSession.self, from: data)
        XCTAssertEqual(older.tabs.map(\.workingDirectory), ["/first"])
        XCTAssertEqual(older.selectedIndex, 0)
    }

    /// A window whose every tab sits in an island not reopened brings none back.
    func testAWindowWithNothingToRestoreIsSkipped() {
        let group = SessionState.GroupState(
            name: "kept away", color: "blue", isCollapsed: false, isStashed: false, boundFolder: nil, restoresOnLaunch: false, takesNewTabs: nil)
        var none = SessionState(tabs: [.init(workingDirectory: "/x", isPinned: false, group: 0)], groups: [group])
        XCTAssertFalse(none.restoresAnyTab)
        none.tabs.append(.init(workingDirectory: "/y", isPinned: false))
        XCTAssertTrue(none.restoresAnyTab)
        XCTAssertFalse(SessionState.empty.restoresAnyTab)
    }

    func testScrollbackFilesOfEveryWindow() {
        var first = window("/a")
        first.tabs[0].scrollback = "one.txt"
        var second = window("/b")
        second.tabs[0].panes = .split(
            axis: "horizontal", ratio: 0.5, first: .pane(directory: "/b", scrollback: "two.txt"), second: .pane(directory: "/b"))
        XCTAssertEqual(SessionState.combining([first, second]).scrollbackFiles, ["one.txt", "two.txt"])
    }

    func testSlotsAndTheirNames() {
        XCTAssertEqual(WindowList.freeSlot(used: []), 1)
        XCTAssertEqual(WindowList.freeSlot(used: [1, 2, 4]), 3)
        XCTAssertEqual(WindowList.frameAutosaveName(slot: 1), "OvertermMainWindow", "the one window's frame is kept")
        XCTAssertEqual(WindowList.columnsAutosaveName(slot: 1), "OvertermColumns.v5", "and its columns")
        XCTAssertNotEqual(WindowList.columnsAutosaveName(slot: 2), WindowList.columnsAutosaveName(slot: 1))
        XCTAssertNotEqual(WindowList.frameAutosaveName(slot: 2), WindowList.frameAutosaveName(slot: 3))
    }

    func testCascade() {
        let area = NSRect(x: 0, y: 0, width: 1000, height: 800)
        let frame = NSRect(x: 100, y: 200, width: 600, height: 500)
        XCTAssertEqual(TerminalWindowController.cascaded(frame, within: area), NSRect(x: 124, y: 176, width: 600, height: 500))
        let atEdge = NSRect(x: 390, y: 10, width: 600, height: 500)
        XCTAssertEqual(TerminalWindowController.cascaded(atEdge, within: area), NSRect(x: 0, y: 300, width: 600, height: 500))
    }

    /// A window that fills the screen (CI's small one): the next is a step
    /// smaller and a step in, never exactly on top of it — and the one
    /// after that isn't on either.
    func testCascadeFromAWindowFillingTheArea() {
        let area = NSRect(x: 0, y: 0, width: 1024, height: 742)
        let first = area
        let second = TerminalWindowController.cascaded(first, within: area)
        XCTAssertEqual(second, NSRect(x: 24, y: 0, width: 1000, height: 718))
        XCTAssertTrue(area.contains(second))
        let third = TerminalWindowController.cascaded(second, within: area)
        XCTAssertNotEqual(third, first)
        XCTAssertNotEqual(third, second)
        XCTAssertTrue(area.contains(third))
        // Wider than the area: still inside it.
        let wide = NSRect(x: 0, y: 0, width: 1400, height: 900)
        XCTAssertTrue(area.contains(TerminalWindowController.cascaded(wide, within: area)))
    }
}
