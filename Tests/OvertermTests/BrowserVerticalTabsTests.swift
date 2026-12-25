import XCTest

@testable import Overterm
@testable import OvertermCore

/// Daily driver: the full size's pages as the rail's vertical tabs —
/// `browser.tabLayout`, the order a drag keeps, the panel's Tabs section.
@MainActor
final class BrowserVerticalTabsTests: XCTestCase {
    // MARK: The setting

    func testTheLayoutSettingIsInTheSchemaWithTheRowAsDefault() {
        let spec = SettingsSchema.all.first { $0.key == "browser.tabLayout" }
        XCTAssertEqual(spec?.defaultValue, .string("row"))
        guard case .choice(let choices)? = spec?.kind else { return XCTFail("a choice") }
        XCTAssertEqual(choices.map(\.value), ["row", "sidebar", "both"])
        XCTAssertEqual(choices.map(\.label), ["Tabs in the row", "Tabs in the sidebar", "Both"])
    }

    func testVerticalTabsOnlyAtFullSizeAndNeverForTheRowLayout() {
        XCTAssertFalse(BrowserTabLayout.row.verticalTabs(fullSize: true))
        XCTAssertTrue(BrowserTabLayout.sidebar.verticalTabs(fullSize: true))
        XCTAssertTrue(BrowserTabLayout.both.verticalTabs(fullSize: true))
        for layout in BrowserTabLayout.allCases { XCTAssertFalse(layout.verticalTabs(fullSize: false), "beside, the row has them") }
    }

    func testTheRowLeavesThePagesToTheSidebarOnlyWhileThePanelShows() {
        XCTAssertEqual(BrowserTabLayout.sidebar.rowPages(fullSize: true, panelOnScreen: true), .none)
        XCTAssertEqual(BrowserTabLayout.sidebar.rowPages(fullSize: true, panelOnScreen: false), .folded, "never unreachable")
        XCTAssertEqual(BrowserTabLayout.sidebar.rowPages(fullSize: false, panelOnScreen: true), .asSet)
        XCTAssertEqual(BrowserTabLayout.both.rowPages(fullSize: true, panelOnScreen: true), .asSet)
        XCTAssertEqual(BrowserTabLayout.row.rowPages(fullSize: true, panelOnScreen: true), .asSet)
        XCTAssertEqual(BrowserTabRow.layout(.inline, pages: .none), .addressOnly)
        XCTAssertEqual(BrowserTabRow.layout(.inline, pages: .folded), .folded)
        XCTAssertEqual(BrowserTabRow.layout(.separate, pages: .asSet), .separate)
    }

    func testTheMainBrowserPresetPutsTheTabsInTheSidebar() {
        XCTAssertEqual(BrowserPreset.main.values["browser.tabLayout"], .string("sidebar"))
        XCTAssertEqual(BrowserPreset.dev.values["browser.tabLayout"], .string("row"))
    }

    // MARK: The order

    func testADraggedPageStaysInItsRun() {
        let pins = [true, true, false, false, false]
        XCTAssertEqual(BrowserPageOrder.moved(from: 4, to: 2, pins: pins), 2)
        XCTAssertEqual(BrowserPageOrder.moved(from: 4, to: 0, pins: pins), 2, "an unpinned page never goes among the pinned")
        XCTAssertEqual(BrowserPageOrder.moved(from: 0, to: 4, pins: pins), 1, "a pinned one stays last of the pinned at most")
        XCTAssertNil(BrowserPageOrder.moved(from: 3, to: 3, pins: pins), "no move")
        XCTAssertNil(BrowserPageOrder.moved(from: 9, to: 0, pins: pins))
        let kept = [true, false, false, false, false]
        XCTAssertEqual(BrowserPageOrder.moved(from: 1, to: 0, pins: pins, kept: kept), nil, "a pinned page never goes before a kept one")
    }

    func testTheWorkspaceMovesAPageAndKeepsTheOneShowing() {
        let workspace = BrowserWorkspace()
        for index in 0..<4 { _ = workspace.newPage(URL(string: "about:blank#\(index)")) }
        let pages = workspace.pages
        workspace.select(1)
        workspace.setPinned(3, true)
        XCTAssertTrue(workspace.pages[0] === pages[3], "pinned first")
        XCTAssertTrue(workspace.move(from: 3, to: 1))
        XCTAssertTrue(workspace.active === pages[1], "the one showing keeps showing")
        XCTAssertTrue(workspace.move(from: 2, to: 0))
        XCTAssertTrue(workspace.pages[0].isPinned, "the rest never go before a pinned page")
        XCTAssertTrue(workspace.pages[1] === pages[0], "first of the rest")
        workspace.closeAll()
    }

    // MARK: The panel's section

    func testThisTabsPagesAreTheTabsSectionFirstWithTheirMarks() {
        let tab = UUID()
        var inputs = BrowserPanel.Inputs()
        inputs.thisTab = .init(
            id: tab, title: "feat/x",
            pages: [
                .init(title: "Mail", url: URL(string: "https://mail.example/"), isLocked: true, profile: "work", isTabPinned: true),
                .init(title: "Docs", url: URL(string: "https://docs.example/"), isSuspended: true),
            ], active: 1)
        inputs.servers = [BrowserPanel.Server(url: URL(string: "http://localhost:3000/")!, endpoint: "localhost:3000", detail: "node", kind: .process)]
        inputs.profileFilter = "personal"
        XCTAssertNil(BrowserPanel.sections(inputs).first { $0.id == .tabs }, "only while the full size asks for them")

        inputs.verticalTabs = true
        let sections = BrowserPanel.sections(inputs)
        XCTAssertEqual(sections.first?.id, .tabs, "the tabs first")
        XCTAssertNil(sections.first { $0.id == .thisTab }, "not twice")
        let rows = sections[0].rows
        XCTAssertEqual(rows.map(\.title), ["Mail", "Docs"], "every profile's, the filter notwithstanding")
        XCTAssertEqual(rows.map(\.isTabPinned), [true, false])
        XCTAssertEqual(rows.map(\.isLocked), [true, false])
        XCTAssertEqual(rows.map(\.isShowing), [false, true])
        XCTAssertEqual(rows[1].isSuspended, true)
        XCTAssertEqual(rows[0].host, "mail.example")
        XCTAssertEqual(rows[0].profile, "work")
        XCTAssertEqual(rows[1].target, .tabPage(tab: tab, index: 1))
        XCTAssertTrue(rows[0].spoken.contains("pinned"))
    }

    func testPinnedPagesAreListedFirstEvenFromAnUnsettledList() {
        let tab = BrowserPanel.TabPages(
            id: UUID(), title: "",
            pages: [.init(title: "A", url: nil), .init(title: "B", url: nil, isTabPinned: true), .init(title: "C", url: nil)], active: 0)
        let rows = BrowserPanel.verticalTabs(tab) { page, id, target, showing in
            BrowserPanel.Row(id: id, title: page.title, subtitle: "", symbol: "globe", target: target, isShowing: showing, isTabPinned: page.isTabPinned)
        }
        XCTAssertEqual(rows.map(\.title), ["B", "A", "C"])
        XCTAssertEqual(rows.map(\.id), ["vtab.1", "vtab.0", "vtab.2"], "each row its page's index")
    }
}
