import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// A page's list keys (`ResourceKey`): a typed character read by a page's
/// table — the named keys, case, digits to sections, `?` and `/` — and an
/// open sheet of keys closing on any key. Docker's table is one; a second
/// page's is another.
final class ResourceKeyTests: XCTestCase {
    /// A page's table that is not Docker's.
    private enum Fruit: String, ResourceKey {
        case open, quickLook, remove, delete, deleteAll, first, second, help, filter

        enum Section: Equatable { case apples, pears }

        var key: String {
            switch self {
            case .open: "↩"
            case .quickLook: "Space"
            case .remove: "⌫"
            case .delete: "d"
            case .deleteAll: "D"
            case .first: "1"
            case .second: "2"
            case .help: "?"
            case .filter: "/"
            }
        }

        var title: String { rawValue }

        var section: Section? {
            switch self {
            case .first: .apples
            case .second: .pears
            default: nil
            }
        }
    }

    private func pressed(_ characters: String, sheet: Bool = false) -> String? {
        guard let press = Fruit.press(characters, sheetShowing: sheet) else { return nil }
        switch press {
        case .closeSheet: return "close"
        case .section(let section): return "section \(section)"
        case .help: return "help"
        case .filter: return "filter"
        case .key(let key): return key.rawValue
        }
    }

    func testTypedCharactersAreTheTablesKeys() {
        XCTAssertEqual(Fruit.of("\r"), .open)
        XCTAssertEqual(Fruit.of(" "), .quickLook)
        XCTAssertEqual(Fruit.of("\u{7F}"), .remove, "delete")
        XCTAssertEqual(Fruit.of("\u{08}"), .remove, "backspace")
        XCTAssertEqual(Fruit.of("d"), .delete)
        XCTAssertEqual(Fruit.of("D"), .deleteAll, "case matters")
        XCTAssertNil(Fruit.of("x"))
        XCTAssertNil(Fruit.of("Space"), "a key's name is not what is typed")
        XCTAssertNil(Fruit.of(""))
    }

    func testDigitsAreSectionsAndQuestionMarkAndSlashEveryPages() {
        XCTAssertEqual(pressed("1"), "section apples")
        XCTAssertEqual(pressed("2"), "section pears")
        XCTAssertEqual(pressed("?"), "help")
        XCTAssertEqual(pressed("/"), "filter")
        XCTAssertEqual(pressed("d"), "delete")
        XCTAssertEqual(pressed("\r"), "open")
        XCTAssertNil(pressed("3"), "a digit with no section goes on to the list")
        XCTAssertNil(pressed("x"))
    }

    func testAnOpenSheetTakesAnyKeyToClose() {
        for typed in ["d", "1", "?", "x", "\r"] {
            XCTAssertEqual(pressed(typed, sheet: true), "close", typed)
        }
    }

    func testTablesAreWellFormed() {
        XCTAssertTrue(Fruit.isWellFormed)
        XCTAssertTrue(DockerKey.isWellFormed, "no Docker key twice, each reachable by typing")
    }

    func testDockersTableReadAsBefore() {
        XCTAssertEqual(DockerKey.of("\u{08}"), .remove)
        XCTAssertEqual(DockerKey.of("n"), .run)
        for (digit, section) in [("1", DockerPageModel.Section.containers), ("2", .images), ("3", .volumes), ("4", .networks), ("5", .builds), ("6", .models), ("7", .apple)] {
            guard case .section(let went) = DockerKey.press(digit, sheetShowing: false) else { return XCTFail(digit) }
            XCTAssertEqual(went, section, digit)
        }
        XCTAssertNil(DockerKey.press("8", sheetShowing: false))
        guard case .help = DockerKey.press("?", sheetShowing: false) else { return XCTFail("?") }
        guard case .filter = DockerKey.press("/", sheetShowing: false) else { return XCTFail("/") }
        guard case .key(.cleanUp) = DockerKey.press("c", sheetShowing: false) else { return XCTFail("c") }
    }

    /// An alias does what its key does, is listed on its line, and is no
    /// other key's: Docker's `i` beside `y`, Activity's ⌫ beside `k`.
    func testAnAliasIsItsKeysAndListedBesideIt() {
        XCTAssertEqual(DockerKey.of("y"), .inspect)
        XCTAssertEqual(DockerKey.of("i"), .inspect, "Inspect's key before y")
        XCTAssertEqual(DockerKey.inspect.sheetKey, "y i")
        XCTAssertEqual(ActivityKey.stop.sheetKey, "k ⌫")
        XCTAssertEqual(DockerKey.remove.sheetKey, "⌫", "no alias: the key alone")
        let rows = KeySheet.groups(of: DockerKey.self).flatMap(\.rows)
        XCTAssertTrue(rows.contains { $0.key == "y i" && $0.title == DockerKey.inspect.title })
        XCTAssertFalse(rows.contains { $0.key == "i" }, "listed once, on its key's line")
        XCTAssertTrue(ActivityKey.isWellFormed)
        XCTAssertTrue(KubernetesKey.isWellFormed)
    }

    /// The structural keys mean the same on every page's list (CON-U1):
    /// ↩ the detail, Space shows or hides something over or beside the
    /// list, Esc closes the detail, ⌫ the page's destructive verb, `y` the
    /// raw view (Activity has none). Letters stay each page's own.
    func testTheStructuralKeysAreTheSameOnEveryPage() {
        XCTAssertEqual(DockerKey.of("\r"), .details)
        XCTAssertEqual(KubernetesKey.of("\r"), .open)
        XCTAssertEqual(ActivityKey.of("\r"), .showDetail)
        XCTAssertEqual(DockerKey.of(" "), .toggleDetail)
        XCTAssertEqual(KubernetesKey.of(" "), .quickLook)
        XCTAssertEqual(ActivityKey.of(" "), .detail)
        XCTAssertEqual(DockerKey.of("\u{1B}"), .closeDetail)
        XCTAssertEqual(KubernetesKey.of("\u{1B}"), .close)
        XCTAssertEqual(ActivityKey.of("\u{1B}"), .closeDetail)
        XCTAssertEqual(DockerKey.of("\u{7F}"), .remove)
        XCTAssertEqual(KubernetesKey.of("\u{7F}"), .delete)
        XCTAssertEqual(ActivityKey.of("\u{7F}"), .stop)
        XCTAssertEqual(DockerKey.of("y"), .inspect)
        XCTAssertEqual(KubernetesKey.of("y"), .edit)
        XCTAssertNil(ActivityKey.of("y"), "Activity has no raw view: y is free there")
        // Every title on those lines says the same thing for the same key.
        for title in [DockerKey.closeDetail.title, KubernetesKey.close.title, ActivityKey.closeDetail.title] {
            XCTAssertEqual(title, "Close the detail")
        }
        XCTAssertEqual(DockerKey.toggleDetail.title, ActivityKey.detail.title)
        XCTAssertEqual(ActivityKey.of("r"), .reveal, "htop's and Activity's letters kept")
        XCTAssertEqual(ActivityKey.of("k"), .stop)
    }
}
