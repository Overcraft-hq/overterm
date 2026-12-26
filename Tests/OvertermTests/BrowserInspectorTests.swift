import AppKit
import XCTest

@testable import Overterm

/// Browser Stage 1: the Web Inspector's place, its state per page, its keys.
final class BrowserInspectorTests: XCTestCase {
    typealias Place = BrowserInspectorPlace

    /// Under 500 pt WebKit opens its own window: the person's press widens
    /// the column first; a page shown again waits; wide, it is shown anyway.
    func testANarrowPlaceWidensBeforeShowing() {
        XCTAssertEqual(Place.before(width: 420, isWide: false, mayWiden: true), .widenFirst)
        XCTAssertEqual(Place.before(width: 499, isWide: false, mayWiden: false), .wait)
        XCTAssertEqual(Place.before(width: 420, isWide: true, mayWiden: true), .show, "wide is as wide as it gets")
        XCTAssertEqual(Place.before(width: 500, isWide: false, mayWiden: true), .show)
        XCTAssertEqual(Place.before(width: 571, isWide: false, mayWiden: false), .show)
    }

    /// What WebKit did, read off the container's frame.
    func testWhatWebKitDidIsReadFromTheContainer() {
        let place = CGSize(width: 571, height: 716)
        XCTAssertEqual(Place.docked(place: place, page: CGSize(width: 571, height: 216)), .below(page: CGSize(width: 571, height: 216)))
        XCTAssertEqual(Place.docked(place: place, page: CGSize(width: 71, height: 716)), .side(page: CGSize(width: 71, height: 716)))
        XCTAssertEqual(Place.docked(place: place, page: place), .window)
        XCTAssertNil(Place.Docked.window.page)
    }

    /// The page left under 320 × 160: wide, where there is room; not
    /// widened, closed again; wide already, kept.
    func testAPageLeftTooSmallWidensTheColumn() {
        let short = Place.Docked.below(page: CGSize(width: 571, height: 139))
        let narrow = Place.Docked.side(page: CGSize(width: 200, height: 716))
        let roomy = Place.Docked.below(page: CGSize(width: 571, height: 300))
        XCTAssertEqual(Place.after(short, isWide: false, mayWiden: true), .widen)
        XCTAssertEqual(Place.after(narrow, isWide: false, mayWiden: true), .widen)
        XCTAssertEqual(Place.after(narrow, isWide: false, mayWiden: false), .close)
        XCTAssertEqual(Place.after(narrow, isWide: true, mayWiden: true), .keep)
        XCTAssertEqual(Place.after(roomy, isWide: false, mayWiden: true), .keep)
        XCTAssertEqual(Place.after(.window, isWide: false, mayWiden: true), .keep, "WebKit's window takes nothing of the page")
    }

    /// Shown again in a low window, WebKit's own height leaving the page
    /// 136 pt: smaller, where both fit; else, and docked to a side, no.
    func testAnInspectorTooTallForALowWindowComesBackSmaller() {
        let low = CGSize(width: 651, height: 546)
        XCTAssertEqual(Place.fitting(.below(page: CGSize(width: 651, height: 136)), place: low, own: nil), .init(axis: .height, depth: 386))
        XCTAssertNil(Place.fitting(.below(page: CGSize(width: 651, height: 100)), place: CGSize(width: 651, height: 400), own: nil))
        XCTAssertNil(Place.fitting(.below(page: CGSize(width: 651, height: 200)), place: low, own: nil), "it fits as it is")
        XCTAssertNil(Place.fitting(.side(page: CGSize(width: 200, height: 546)), place: low, own: nil))
        XCTAssertNil(Place.fitting(.window, place: low, own: nil))
        // The page's own size, where it fits.
        func own(_ size: BrowserInspectorSize) -> BrowserInspectorSize? {
            Place.fitting(.below(page: CGSize(width: 651, height: 136)), place: low, own: size)
        }
        XCTAssertEqual(own(.init(axis: .height, depth: 250)), .init(axis: .height, depth: 250))
        XCTAssertEqual(own(.init(axis: .height, depth: 400)), .init(axis: .height, depth: 386), "too tall here")
        XCTAssertEqual(own(.init(axis: .width, depth: 300)), .init(axis: .height, depth: 386), "a side's")
    }

    /// A docked inspector's size, read off the container: its height docked
    /// below, its width to a side, nothing for WebKit's window.
    func testADockedInspectorsSizeIsReadFromTheContainer() {
        let place = CGSize(width: 571, height: 716)
        XCTAssertEqual(BrowserInspectorSize(.below(page: CGSize(width: 571, height: 416)), place: place), .init(axis: .height, depth: 300))
        XCTAssertEqual(BrowserInspectorSize(.side(page: CGSize(width: 321, height: 716)), place: place), .init(axis: .width, depth: 250))
        XCTAssertNil(BrowserInspectorSize(.window, place: place))
    }

    /// The page's own size given back: both frames as WebKit lays them out,
    /// the page keeping 320 × 160 at least; nothing when docked the other
    /// way or already that size.
    func testAPagesSizeIsGivenBackAsWebKitLaysItOut() {
        let place = CGRect(x: 0, y: 0, width: 571, height: 716)
        // Below, unflipped: the inspector from the bottom, 250 tall.
        let page = CGRect(x: 0, y: 250, width: 571, height: 466)
        let inspector = CGRect(x: 0, y: 0, width: 571, height: 250)
        let taller = BrowserInspectorSize(axis: .height, depth: 400).frames(place: place, page: page, inspector: inspector)
        XCTAssertEqual(taller?.inspector, CGRect(x: 0, y: 0, width: 571, height: 400))
        XCTAssertEqual(taller?.page, CGRect(x: 0, y: 400, width: 571, height: 316))
        let tooTall = BrowserInspectorSize(axis: .height, depth: 700).frames(place: place, page: page, inspector: inspector)
        XCTAssertEqual(tooTall?.page.height, Place.pageHeight, "the page keeps its least")
        XCTAssertNil(BrowserInspectorSize(axis: .height, depth: 250).frames(place: place, page: page, inspector: inspector), "already so")
        XCTAssertNil(BrowserInspectorSize(axis: .width, depth: 300).frames(place: place, page: page, inspector: inspector), "docked the other way")
        // To the right side.
        let left = CGRect(x: 0, y: 0, width: 321, height: 716)
        let right = CGRect(x: 321, y: 0, width: 250, height: 716)
        let wider = BrowserInspectorSize(axis: .width, depth: 200).frames(place: place, page: left, inspector: right)
        XCTAssertEqual(wider?.inspector, CGRect(x: 371, y: 0, width: 200, height: 716))
        XCTAssertEqual(wider?.page, CGRect(x: 0, y: 0, width: 371, height: 716))
        // And to the left.
        let onLeft = BrowserInspectorSize(axis: .width, depth: 200).frames(
            place: place, page: CGRect(x: 250, y: 0, width: 321, height: 716), inspector: CGRect(x: 0, y: 0, width: 250, height: 716))
        XCTAssertEqual(onLeft?.inspector, CGRect(x: 0, y: 0, width: 200, height: 716))
        XCTAssertEqual(onLeft?.page, CGRect(x: 200, y: 0, width: 371, height: 716))
        XCTAssertNil(BrowserInspectorSize(axis: .width, depth: 200).frames(place: place, page: place, inspector: .zero), "not docked")
    }

    /// Open or shut is remembered per page, from the inspector itself: open
    /// when parked comes back; shut by its own × doesn't; shut by Overterm
    /// (no room, parked before) is still wanted.
    func testOpenOrShutIsRememberedPerPage() {
        XCTAssertTrue(BrowserInspectorMemory.leaving(isOpen: true, held: false) == (true, true))
        XCTAssertTrue(BrowserInspectorMemory.leaving(isOpen: false, held: false) == (false, false))
        XCTAssertTrue(BrowserInspectorMemory.leaving(isOpen: false, held: true) == (true, false))
        XCTAssertTrue(BrowserInspectorMemory.returning(wanted: true, isOpen: false))
        XCTAssertFalse(BrowserInspectorMemory.returning(wanted: true, isOpen: true))
        XCTAssertFalse(BrowserInspectorMemory.returning(wanted: false, isOpen: false))
        XCTAssertTrue(BrowserInspectorMemory.toggled(isOpen: false))
        XCTAssertFalse(BrowserInspectorMemory.toggled(isOpen: true))
    }

    /// Two pages, one inspected: each keeps its own state through a park.
    @MainActor
    func testEachPageKeepsItsOwnState() {
        let workspace = BrowserWorkspace()
        let one = workspace.newPage()
        let two = workspace.newPage()
        one.inspectorWanted = true
        XCTAssertTrue(one.inspectorWanted)
        XCTAssertFalse(two.inspectorWanted, "a new page starts shut")
        workspace.closeAll()
    }

    /// Without WebKit's selectors nothing is called and nothing breaks: the
    /// inspector says it isn't there, and every call answers false.
    @MainActor
    func testAMissingSelectorIsNoCrash() {
        let saved = (BrowserInspector.inspectorSelector, BrowserInspector.attachmentSelector)
        defer { (BrowserInspector.inspectorSelector, BrowserInspector.attachmentSelector) = saved }
        BrowserInspector.inspectorSelector = "_noSuchInspector"
        BrowserInspector.attachmentSelector = "_noSuchAttachment:"
        let page = BrowserSession()
        defer { page.close() }
        let inspector = BrowserInspector(page.webView)
        XCTAssertFalse(inspector.isAvailable)
        XCTAssertFalse(inspector.isOpen)
        XCTAssertFalse(inspector.show())
        XCTAssertFalse(inspector.close())
        XCTAssertFalse(inspector.attach(to: NSView()))
    }

    /// ⌥⌘I, ⌥⌘C, ⇧⌘C: Safari's, only while the browser has the keyboard —
    /// their menu items carry no key, and Ghostty keeps ⌥⌘I in the terminal.
    @MainActor
    func testTheInspectorsKeysAreTheBrowsers() throws {
        let keys = [
            "browser.inspector": "alt+cmd+i", "browser.console": "alt+cmd+c", "browser.selectElement": "shift+cmd+c", "browser.pageSource": "alt+cmd+u",
            "browser.timeline": "shift+alt+cmd+t",
        ]
        for (id, key) in keys {
            let command = try XCTUnwrap(KeyCommands.byID[id])
            XCTAssertEqual(command.defaultKey, key)
            XCTAssertTrue(command.browser)
            XCTAssertTrue(command.menu, "\(id) has a menu item")
            XCTAssertNil(command.menuKey(KeyCombo(key)), "\(id)'s item carries no key")
        }
        // Elsewhere the keys stay where they were.
        XCTAssertEqual(KeyCommands.byID["tabs.newClaude"]?.defaultKey, "alt+cmd+c")
        XCTAssertEqual(KeyCommands.byID["terminal.copyOutput"]?.defaultKey, "shift+cmd+c")
        XCTAssertEqual(KeyCommands.byID["usage.show"]?.defaultKey, "alt+cmd+u")
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let bindings = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        XCTAssertFalse(bindings.ghosttyLines.contains { $0.hasPrefix("keybind = alt+super+i=") }, "⌥⌘I stays Ghostty's inspector")
        let inspector = try XCTUnwrap(KeyCommands.byID["browser.inspector"])
        XCTAssertEqual(bindings.holders(of: try XCTUnwrap(KeyCombo("alt+cmd+c")), besides: inspector).map(\.id), ["browser.console"], "scoped apart from New Claude Tab")
    }

    /// Without `_inspector`, the timeline's calls answer nothing.
    @MainActor
    func testTimelineWithoutAnInspectorIsOff() {
        let saved = BrowserInspector.inspectorSelector
        BrowserInspector.inspectorSelector = "_overtermNoSuchInspector"
        defer { BrowserInspector.inspectorSelector = saved }
        let page = BrowserSession()
        defer { page.close() }
        let inspector = BrowserInspector(page.webView)
        XCTAssertFalse(inspector.togglePageProfiling())
        XCTAssertFalse(inspector.isProfilingPage)
    }
}
