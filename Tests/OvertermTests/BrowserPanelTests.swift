import WebKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// Browser Stage 4: the rail's Browser panel — its sections from what the
/// window holds, the address book it suggests from and keeps, and that it
/// builds nothing while it is not on screen.
@MainActor
final class BrowserPanelTests: XCTestCase {
    private func url(_ text: String) -> URL { URL(string: text)! }

    // MARK: The address book

    func testPinningKeepsOneEntryWithoutCredentialsAndUnpinRemovesIt() {
        var book = BrowserAddressBook()
        XCTAssertTrue(book.pin(url("https://user:secret@docs.example/guide"), title: "Guide"))
        XCTAssertTrue(book.pin(url("https://docs.example/guide"), title: "Guide again"))
        XCTAssertEqual(book.pinned.map(\.url), ["https://docs.example/guide"], "no user or password, pinned once")
        XCTAssertEqual(book.pinned.first?.title, "Guide again")
        XCTAssertTrue(book.isPinned(url("https://docs.example/guide")))
        XCTAssertFalse(book.pin(url("about:blank"), title: ""), "nothing but the web's and files' addresses")
        book.unpin(url("https://docs.example/guide"))
        XCTAssertTrue(book.pinned.isEmpty)
    }

    func testVisitsGoToTheFrontOnceAndAreCapped() {
        var book = BrowserAddressBook()
        book.visited(url("http://localhost:3000/"), title: "App")
        book.visited(url("https://docs.example/"), title: "Docs")
        book.visited(url("http://localhost:3000/"), title: "")
        XCTAssertEqual(book.recent.map(\.url), ["http://localhost:3000/", "https://docs.example/"])
        XCTAssertEqual(book.recent.first?.title, "App", "an empty title keeps the one it had")
        book.visited(url("file:///tmp/page.html"), title: "File")
        XCTAssertEqual(book.recent.count, 2, "a file opened by hand isn't a visit")
        for index in 0..<(BrowserAddressBook.recentLimit + 20) { book.visited(url("https://site\(index).example/"), title: "") }
        XCTAssertEqual(book.recent.count, BrowserAddressBook.recentLimit)
    }

    func testClosedPagesAreNewestFirstOncePerPlaceAndCapped() {
        var book = BrowserAddressBook()
        book.closed(url("https://a.example/"), title: "A", place: .tab)
        book.closed(url("https://b.example/"), title: "B", place: .browserPage)
        book.closed(url("https://a.example/"), title: "A", place: .tab)
        XCTAssertEqual(book.closed.map(\.url), ["https://a.example/", "https://b.example/"])
        book.reopened(book.closed[0])
        XCTAssertEqual(book.closed.map(\.url), ["https://b.example/"])
        for index in 0..<40 { book.closed(url("https://c\(index).example/"), title: "", place: .tab) }
        XCTAssertEqual(book.closed.count, BrowserAddressBook.closedLimit)
    }

    func testSuggestionsArePinnedFirstThenRecentAndAStartBeforeAMatchInside() {
        var book = BrowserAddressBook()
        book.pin(url("https://grafana.internal/d/api"), title: "API dashboard")
        book.visited(url("http://localhost:3000/api"), title: "Local API")
        book.visited(url("https://www.api.example/"), title: "Public")
        let found = book.suggestions(for: "api").map(\.url)
        XCTAssertEqual(found.first, "https://www.api.example/", "an address that starts with what was typed first (no scheme, no www.)")
        XCTAssertEqual(Set(found), ["https://grafana.internal/d/api", "http://localhost:3000/api", "https://www.api.example/"])
        XCTAssertEqual(book.suggestions(for: "dashboard").map(\.url), ["https://grafana.internal/d/api"], "titles too")
        XCTAssertTrue(book.suggestions(for: "  ").isEmpty)
        book.visited(url("https://grafana.internal/d/api"), title: "Dashboard")
        XCTAssertEqual(book.suggestions(for: "grafana").count, 1, "pinned and visited: offered once")
    }

    func testTheStoreWritesItsFileOwnerOnlyAndAnotherStoreReadsItBack() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("browser-book-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("browser-addresses.json")
        let store = BrowserAddressStore(file: file)
        store.pin(url("https://docs.example/"), title: "Docs")
        store.closed(url("http://localhost:8080/"), title: "Local", place: .browserPage)
        store.visited(url("https://seen.example/"), title: "Seen")
        store.saveNow()
        let attributes = try FileManager.default.attributesOfItem(atPath: file.path)
        XCTAssertEqual((attributes[.posixPermissions] as? NSNumber)?.intValue, 0o600)
        let again = BrowserAddressStore(file: file)
        XCTAssertEqual(again.book.pinned.map(\.url), ["https://docs.example/"], "the next launch's store reads the same book")
        XCTAssertEqual(again.book.recent.map(\.title), ["Seen"])
        XCTAssertEqual(again.book.closed.first?.place, .browserPage)
    }

    func testTheAppsFileIsInTheSupportFolder() {
        XCTAssertEqual(AppEnvironment.browserAddressesFile.deletingLastPathComponent().standardizedFileURL, AppEnvironment.supportDirectory.standardizedFileURL)
        XCTAssertTrue(AppEnvironment.isIsolated, "a unit test's support folder is its own")
    }

    // MARK: A workspace tells of visits and closes, never a private page's

    func testAWorkspaceTellsOfClosedPagesButNotPrivateOnesNorTheTabGoing() {
        let workspace = BrowserWorkspace()
        var closed: [String] = []
        workspace.onPageClosed = { url, _, _ in closed.append(url.absoluteString) }
        workspace.newPage(url("about:blank#one"))
        let page = workspace.newPage(url("http://127.0.0.1:9/kept"))
        let secret = workspace.newPrivatePage(url("http://127.0.0.1:9/secret"))
        workspace.close(workspace.pages.firstIndex { $0 === secret }!)
        workspace.close(workspace.pages.firstIndex { $0 === page }!)
        XCTAssertEqual(closed, ["http://127.0.0.1:9/kept"], "a private page is never told of")
        workspace.newPage(url("http://127.0.0.1:9/left"))
        workspace.closeAll()
        XCTAssertEqual(closed, ["http://127.0.0.1:9/kept"], "the tab or window going isn't a page closed")
    }

    // MARK: The sections

    private func inputs() -> BrowserPanel.Inputs {
        var inputs = BrowserPanel.Inputs()
        inputs.windowPages = [.init(title: "Docs", url: url("https://docs.example/")), .init(title: "", url: url("https://x.example/"), isPrivate: true)]
        inputs.windowActive = 1
        let tab = UUID()
        inputs.thisTab = .init(id: tab, title: "api", pages: [.init(title: "App", url: url("http://localhost:3000/"))], active: 0)
        inputs.otherTabs = [
            .init(id: UUID(), title: "worker", pages: [.init(title: "Queue", url: url("http://localhost:4000/"))], active: 0),
            .init(id: tab, title: "api", pages: [.init(title: "App", url: url("http://localhost:3000/"))], active: 0),
        ]
        inputs.servers = [
            .init(url: url("http://localhost:3000/"), endpoint: "localhost:3000", process: "node", port: 3000, kind: .process),
            .init(url: url("http://localhost:3000/"), endpoint: "localhost:3000", process: "node", port: 3000, kind: .process),
            .init(url: url("http://localhost:5432/"), endpoint: "localhost:8081", process: "web", port: 8081, kind: .container, container: "app-web-1"),
            .init(url: url("http://localhost:9090/"), endpoint: "localhost:9090", process: "prometheus", port: 9090, kind: .forward),
            .init(url: url("http://localhost:50060/"), endpoint: "127.0.0.1:50060", process: "2.1.358", port: 50060, kind: .process),
        ]
        inputs.checkout = "feat-settings"
        inputs.simulator = .init(device: "iPhone 17", booted: true)
        inputs.book.pin(url("http://localhost:3000/"), title: "App")
        inputs.book.closed(url("https://gone.example/"), title: "Gone", place: .browserPage)
        return inputs
    }

    func testEverySectionHasItsRowsAndWhereEachOpens() {
        let sections = BrowserPanel.sections(inputs())
        XCTAssertEqual(sections.map(\.id), BrowserPanel.SectionID.allCases.filter { $0 != .tabs }, "the vertical tabs only at full size")
        func rows(_ id: BrowserPanel.SectionID) -> [BrowserPanel.Row] { sections.first { $0.id == id }?.rows ?? [] }
        XCTAssertEqual(rows(.browserPage).map(\.target), [.windowPage(index: 0), .windowPage(index: 1)])
        XCTAssertEqual(rows(.browserPage).map(\.isShowing), [false, true])
        XCTAssertTrue(rows(.browserPage)[1].isPrivate)
        XCTAssertFalse(rows(.browserPage)[1].isPinned, "a private page is never marked pinned")
        XCTAssertEqual(rows(.thisTab).map(\.title), ["App"])
        XCTAssertTrue(rows(.thisTab)[0].isPinned)
        XCTAssertEqual(rows(.otherTabs).map(\.title), ["Queue"], "the selected tab isn't another tab")
        XCTAssertTrue(rows(.otherTabs)[0].subtitle.hasPrefix("worker"))
        XCTAssertEqual(rows(.servers).map(\.title), ["node", "web", "prometheus", "Simulator"], "an address once, named by what runs it; the agent's own left out")
        XCTAssertEqual(rows(.servers).map(\.subtitle).prefix(3), [":3000", ":8081  ·  docker", ":9090  ·  port-forward"])
        XCTAssertEqual(sections.first?.title, "Servers · feat-settings", "the checkout in Servers' header")
        XCTAssertEqual(rows(.servers).map(\.symbol), ["network", "shippingbox", "helm", "iphone"])
        XCTAssertEqual(rows(.servers).last?.target, .simulator)
        XCTAssertEqual(rows(.servers).last?.subtitle, "iPhone 17")
        XCTAssertEqual(rows(.pinned).map(\.target), [.address(url("http://localhost:3000/"))])
        XCTAssertEqual(rows(.recentlyClosed).first?.title, "Gone")
        XCTAssertTrue(rows(.recentlyClosed).first?.subtitle.hasSuffix("full size") == true)
        XCTAssertEqual(rows(.browserPage)[1].symbol, BrowserPanel.privateSymbol, "a mask, never a hand")
        XCTAssertEqual(rows(.pinned).first?.symbol, BrowserPanel.savedSymbol)
        XCTAssertEqual(BrowserPanel.SectionID.pinned.title, "Saved", "pinned means a page tab's pin only")
    }

    func testEmptySectionsAreLeftOut() {
        XCTAssertTrue(BrowserPanel.sections(BrowserPanel.Inputs()).isEmpty, "empty means silent: the view says one line")
        XCTAssertFalse(BrowserPanel.emptyLine.isEmpty)
        var inputs = BrowserPanel.Inputs()
        inputs.book.closed(url("https://gone.example/"), title: "Gone", place: .tab)
        let sections = BrowserPanel.sections(inputs)
        XCTAssertEqual(sections.map(\.id), [.recentlyClosed])
        XCTAssertTrue(sections[0].id.startsFolded)
        XCTAssertEqual(sections[0].foldedTitle, "Recently Closed (1)")
    }

    func testTheAgentsOwnListenersShowOnlyWhenAsked() {
        var inputs = BrowserPanel.Inputs()
        inputs.servers = [
            .init(url: url("http://localhost:50060/"), endpoint: "127.0.0.1:50060", process: "2.1.358", port: 50060, kind: .process),
            .init(url: url("http://localhost:7000/"), endpoint: "localhost:7000", process: "claude", port: 7000, kind: .process),
            .init(url: url("http://localhost:7001/"), endpoint: "localhost:7001", process: "playwright-mcp", port: 7001, kind: .process),
        ]
        XCTAssertTrue(BrowserPanel.sections(inputs).isEmpty)
        inputs.showAgentServers = true
        XCTAssertEqual(BrowserPanel.sections(inputs).first?.rows.count, 3)
    }

    func testTheSettingDefaultsToFullSize() {
        XCTAssertEqual(SettingsSchema.byKey["browser.opensIn"]?.defaultValue, .string("page"))
        XCTAssertEqual(Settings.shared.browserOpensIn, .page)
        XCTAssertNotNil(KeyCommands.all.first { $0.id == "browser.panel" && $0.defaultKey == nil }, "a command with no key of its own")
        XCTAssertEqual(SidebarPanel.browser.commandID, "browser.panel")
        XCTAssertEqual(SidebarPanel.browser.toggleKey, "browser.enabled")
    }

    // MARK: Built only on screen

    func testThePanelBuildsNothingWhileHidden() async {
        let model = BrowserPanelModel()
        var asked = 0
        model.gather = {
            asked += 1
            return self.inputs()
        }
        model.setNeedsRebuild()
        model.rebuild()
        await Task.yield()
        XCTAssertEqual(asked, 0)
        XCTAssertEqual(model.builds, 0)
        XCTAssertTrue(model.sections.isEmpty)
        model.panelVisible = true
        XCTAssertEqual(asked, 1, "shown: built at once")
        XCTAssertEqual(model.rows(.servers).count, 4)
        model.setNeedsRebuild()
        model.setNeedsRebuild()
        let built = expectation(description: "the next turn")
        DispatchQueue.main.async { built.fulfill() }
        await fulfillment(of: [built], timeout: 2)
        XCTAssertEqual(asked, 2, "changes on one turn: one build")
        model.panelVisible = false
        model.setNeedsRebuild()
        XCTAssertEqual(asked, 2)
    }
}
