import XCTest

@testable import Overterm
@testable import OvertermCore

/// The browser UX overhaul's pure parts: servers named and the agents' own
/// left out, the status line's words.
final class BrowserChromeTests: XCTestCase {
    // MARK: Servers

    func testAnAgentsListenerIsKnownByItsNameOrItsVersionTitle() {
        XCTAssertTrue(BrowserServers.isAgentListener(process: "2.1.358"), "Claude Code's title is its version")
        XCTAssertTrue(BrowserServers.isAgentListener(process: "claude"))
        XCTAssertTrue(BrowserServers.isAgentListener(process: "codex"))
        XCTAssertTrue(BrowserServers.isAgentListener(process: "chrome-devtools-mcp"))
        XCTAssertFalse(BrowserServers.isAgentListener(process: "node"))
        XCTAssertFalse(BrowserServers.isAgentListener(process: "vite"))
        XCTAssertFalse(BrowserServers.isAgentListener(process: "python3.12"), "a name with a version isn't a version")
        XCTAssertFalse(BrowserServers.looksLikeVersion("1."))
        XCTAssertFalse(BrowserServers.looksLikeVersion("12"))
    }

    func testAServerIsNamedByItsCommandAndItsPortOnThisMac() {
        let local = BrowserServers.name(process: "vite", endpoint: "localhost:5173", port: 5173, container: nil, isForward: false)
        XCTAssertEqual(local, .init(name: "vite", place: ":5173", via: ""))
        let wide = BrowserServers.name(process: "rails", endpoint: "192.168.1.4:3000", port: 3000, container: nil, isForward: false)
        XCTAssertEqual(wide.place, "192.168.1.4:3000")
        let docker = BrowserServers.name(process: "web", endpoint: "127.0.0.1:8081", port: 8081, container: "app-web-1", isForward: false)
        XCTAssertEqual(docker, .init(name: "web", place: ":8081", via: "docker"))
        let forward = BrowserServers.name(process: "grafana", endpoint: "localhost:3000", port: 3000, container: nil, isForward: true)
        XCTAssertEqual(forward.via, "port-forward")
        XCTAssertEqual(BrowserServers.name(process: "", endpoint: "localhost:1", port: 1, container: "db", isForward: false).name, "db")
    }

    // MARK: The status line

    func testTheRequestsAreSaidInWords() {
        XCTAssertEqual(BrowserStatusLine.requests(total: 127, failed: 3), "127 requests, 3 failed")
        XCTAssertEqual(BrowserStatusLine.requests(total: 1, failed: 0), "1 request")
        XCTAssertEqual(BrowserStatusLine.requests(total: 0, failed: 0), "0 requests")
        XCTAssertEqual(BrowserStatusLine.requests(total: 4, failed: 0, available: false), "requests unavailable")
        XCTAssertEqual(BrowserStatusLine.actions(6, refused: 1, failed: 0), "✦ 6 actions · 1 refused")
        XCTAssertEqual(BrowserStatusLine.console(errors: 9, warnings: 2, logged: 40), "✕ 9  ⚠ 2")
        XCTAssertEqual(BrowserStatusLine.console(errors: 0, warnings: 0, logged: 1), "1 logged")
    }

    func testTheLineSaysOnlyWhatHasNewsAndHidesOnACleanPage() {
        var facts = BrowserStatusLine.Facts()
        XCTAssertTrue(BrowserStatusLine.parts(facts).isEmpty)
        XCTAssertFalse(BrowserStatusLine.shows(.auto, facts: facts, drawerOpen: false), "a clean page: no line")
        XCTAssertTrue(BrowserStatusLine.shows(.auto, facts: facts, drawerOpen: true))
        XCTAssertTrue(BrowserStatusLine.shows(.always, facts: facts, drawerOpen: false))
        facts.errors = 9
        facts.warnings = 2
        facts.requests = 127
        facts.failed = 3
        facts.actions = 4
        XCTAssertEqual(BrowserStatusLine.text(facts), "✕ 9  ⚠ 2  ·  127 requests, 3 failed  ·  ✦ 4 actions")
        XCTAssertEqual(BrowserStatusLine.parts(facts).map(\.tab), [.console, .network, .agent])
        XCTAssertFalse(BrowserStatusLine.shows(.never, facts: facts, drawerOpen: false))
        XCTAssertTrue(BrowserStatusLine.shows(.never, facts: facts, drawerOpen: true), "open, the drawer's controls show")
        facts.agentsReach = false
        XCTAssertEqual(BrowserStatusLine.parts(facts).map(\.tab), [.console, .network], "no agent part where no agent reaches")
        XCTAssertEqual(BrowserStatusLine.tabs(agentsReach: false), [.console, .network, .storage])
        XCTAssertEqual(BrowserStatusLine.tabs(agentsReach: true).last, .agent)
    }

    // MARK: The toolbar

    func testTheButtonsShowInThePersonsOrderAndTheRestWaitInTheirMenu() {
        let all = BrowserToolbar.Action.allCases.map(\.rawValue)
        XCTAssertEqual(BrowserToolbar.visible(order: all) { $0.shownByDefault }, [.extensions], "by default the address keeps its room")
        XCTAssertEqual(
            BrowserToolbar.visible(order: ["inspector", "nonsense", "askAgent", "inspector"]) { $0 == .inspector || $0 == .askAgent }, [.inspector, .askAgent],
            "the person's order, unknown names passed over, each once")
        XCTAssertEqual(BrowserToolbar.visible(order: []) { $0 == .siteData }, [.siteData], "left out of the list: still offered, at the end")
        XCTAssertEqual(BrowserToolbar.menuOnly(order: all) { $0 == .extensions }.count, BrowserToolbar.Action.allCases.count - 1)
        XCTAssertEqual(BrowserToolbar.actions(in: .agent), [.askAgent, .pickElement])
        XCTAssertTrue(BrowserToolbar.actions(in: .develop).contains(.inspector))
        XCTAssertEqual(BrowserToolbar.Action.deviceMode.toggleKey, "browser.toolbarDeviceMode")
    }

    @MainActor
    func testEveryToolbarSwitchIsASettingAndTheDefaultIsMenusOnly() {
        for action in BrowserToolbar.Action.allCases {
            XCTAssertEqual(SettingsSchema.byKey[action.toggleKey]?.defaultValue, .bool(action.shownByDefault), action.toggleKey)
        }
        XCTAssertNotNil(SettingsSchema.byKey["browser.toolbarOrder"])
        XCTAssertEqual(Settings.shared.browserToolbarVisible, [.extensions])
    }

    // MARK: The agent driving

    func testTheBandNamesTheAgentAndWhatItDidLast() {
        let state = BrowserDriving.State(asker: "claude in the tab “feat/x”", lastAction: "clicked “Save”", running: true)
        XCTAssertEqual(BrowserDriving.words(state, takenOver: false), "Claude in the tab “feat/x” is using this page — clicked “Save”.")
        XCTAssertEqual(BrowserDriving.words(.init(asker: "an agent", running: true), takenOver: false), "An agent is using this page.")
        XCTAssertTrue(BrowserDriving.words(state, takenOver: true).hasPrefix("You have taken over this page"))
        XCTAssertFalse(BrowserDriving.shows(nil, takenOver: false))
        XCTAssertTrue(BrowserDriving.shows(nil, takenOver: true), "held: the band stays, with Give Back")
        XCTAssertTrue(BrowserDriving.allowsWhileTakenOver("browser_tabs"))
        XCTAssertFalse(BrowserDriving.allowsWhileTakenOver("browser_click"))
        XCTAssertEqual(BrowserDriving.summary(actions: 6, refused: 1, failed: 0), "✦ 6 actions · 1 refused")
    }

    @MainActor
    func testACallDrivesThePageAndTakeOverHoldsIt() throws {
        let workspace = BrowserWorkspace()
        let page = workspace.newPage(URL(string: "about:blank#drive")!)
        defer { workspace.closeAll() }
        XCTAssertNil(page.driving)
        page.agentCallBegan(asker: "an agent")
        XCTAssertEqual(page.driving?.running, true)
        page.agentCallBegan(asker: "an agent")
        page.agentCallEnded(action: "typed into “Name”")
        XCTAssertEqual(page.driving?.running, true, "one call still runs")
        page.agentCallEnded(action: "clicked “Save”")
        XCTAssertEqual(page.driving?.running, false, "the band lingers after the last")
        XCTAssertEqual(page.driving?.lastAction, "clicked “Save”")
        page.takeOver()
        XCTAssertTrue(page.isTakenOver)
        page.giveBack()
        XCTAssertFalse(page.isTakenOver)
        XCTAssertNil(page.driving, "given back with nothing running: no band")
        page.agentCallBegan(asker: "an agent")
        page.stopAgent()
        XCTAssertNil(page.driving)
        XCTAssertEqual(BrowserError.stoppedByPerson.localizedDescription, BrowserDriving.stoppedByPerson)
    }

    // MARK: Tabs in the row, the new page, the address

    func testThePagesFoldWhenNarrowAndSitInTheRowOtherwise() {
        XCTAssertEqual(BrowserTabRow.layout(.compact, fold: .auto, width: 420), .folded)
        XCTAssertEqual(BrowserTabRow.layout(.compact, fold: .auto, width: 900), .inline)
        XCTAssertEqual(BrowserTabRow.layout(.compact, fold: .auto, width: 600, pages: 2), .folded, "two pages don't fit beside the address at 600 pt")
        XCTAssertEqual(BrowserTabRow.layout(.compact, fold: .auto, width: 1400, pages: 4), .inline)
        XCTAssertEqual(BrowserTabRow.layout(.compact, fold: .never, width: 1200), .inline)
        XCTAssertEqual(BrowserTabRow.layout(.compact, fold: .never, width: 300), .separate, "never folded: a row of their own where they don't fit")
        XCTAssertEqual(BrowserTabRow.layout(.compact, fold: .always, width: 2000), .folded)
        XCTAssertEqual(BrowserTabRow.layout(.separate, fold: .auto, width: 300), .separate, "a row of their own never folds by width")
        XCTAssertEqual(BrowserTabRow.layout(.separate, fold: .always, width: 900), .folded)
        XCTAssertEqual(BrowserTabRow.foldTitle(pages: 3), "3 ▾")
    }

    private func server(_ process: String, _ port: Int) -> BrowserPanel.Server {
        .init(url: URL(string: "http://localhost:\(port)/")!, endpoint: "localhost:\(port)", process: process, port: port, kind: .process)
    }

    func testTheNewPageOffersItsSectionsInThePersonsOrder() {
        var inputs = BrowserStartView.Inputs()
        inputs.servers = [server("vite", 5173), server("2.1.358", 50060), server("vite", 5173)]
        inputs.book.pin(URL(string: "https://staging.example/")!, title: "Staging")
        inputs.book.closed(URL(string: "https://gone.example/")!, title: "Gone", place: .tab)
        var sections = BrowserStartView.sections(inputs)
        XCTAssertEqual(sections.map(\.id), [.servers, .saved, .recent])
        XCTAssertEqual(sections[0].items.map(\.title), ["vite :5173"], "once, the agent's own left out")
        XCTAssertEqual(sections[0].items.first?.port, 5173)
        inputs.order = ["recent", "servers"]
        inputs.enabled = [.servers, .recent]
        sections = BrowserStartView.sections(inputs)
        XCTAssertEqual(sections.map(\.id), [.recent, .servers], "the person's order, Saved switched off")
        XCTAssertTrue(BrowserStartView.sections(BrowserStartView.Inputs()).isEmpty, "nothing to offer: no section")
    }

    func testABarePortOpensTheTabsServerOnIt() {
        XCTAssertEqual(BrowserStartView.server(forTyped: ":5173", ports: [5173, 8080]), 5173)
        XCTAssertEqual(BrowserStartView.server(forTyped: ":51", ports: [5173, 8080]), 5173, "the only one it starts")
        XCTAssertNil(BrowserStartView.server(forTyped: ":5", ports: [5173, 5432]), "two: none guessed")
        XCTAssertNil(BrowserStartView.server(forTyped: "5173", ports: [5173]), "a port needs its colon")
        XCTAssertNil(BrowserStartView.server(forTyped: ":abc", ports: [5173]))
        XCTAssertTrue(BrowserStartView.isBarePort(" :3000"))
        XCTAssertFalse(BrowserStartView.isBarePort(":"))
        XCTAssertEqual(BrowserLinks.url(fromTyped: ":3000")?.absoluteString, "http://localhost:3000", "no server on it: localhost's")
    }

    func testOnlyAPlainAddressBecomesKCommandsFirstRow() {
        for typed in [":5173", "localhost:3000", "localhost", "https://example.com", "www.example.com", "127.0.0.1:8080", "192.168.1.4"] {
            XCTAssertTrue(BrowserStartView.looksLikeAddress(typed), typed)
        }
        for typed in ["main.swift", "new tab", "vim", "https://", "1.2.3", "300.1.1.1", ""] {
            XCTAssertFalse(BrowserStartView.looksLikeAddress(typed), typed)
        }
    }

    func testTheSearchEngineIsThePersons() {
        XCTAssertEqual(BrowserLinks.url(fromTyped: "swift actors", engine: .google)?.absoluteString, "https://www.google.com/search?q=swift%20actors")
        XCTAssertEqual(BrowserLinks.url(fromTyped: "a&b", engine: .kagi)?.absoluteString, "https://kagi.com/search?q=a%26b")
        XCTAssertEqual(BrowserLinks.url(fromTyped: "how to swift")?.host, "duckduckgo.com", "DuckDuckGo unless set")
        XCTAssertEqual(BrowserLinks.url(fromTyped: "localhost:3000", engine: .bing)?.host, "localhost", "an address is never searched")
    }

    // MARK: One browser, a lock on each page

    func testWhatANewPageStartsAsIsTheSettings() {
        XCTAssertEqual(BrowserAccess.start(.tab, origin: .tab), .open, "today's rule: a tab's page is its agents'")
        XCTAssertEqual(BrowserAccess.start(.tab, origin: .full), .locked, "…one opened full size, as the Browser Page's were, locked")
        XCTAssertEqual(BrowserAccess.start(.locked, origin: .tab), .locked)
        XCTAssertEqual(BrowserAccess.start(.open, origin: .full), .open)
        XCTAssertEqual(BrowserAccess.start(.ask, origin: .tab), .askFirst)
        for setting in BrowserAccess.NewPage.allCases {
            XCTAssertEqual(BrowserAccess.start(setting, origin: .agent), .open, "an agent's own page is always its tab's: \(setting)")
        }
        XCTAssertEqual(BrowserAccess.toggleTitle(locked: false, tabHasAgent: true), "Lock — agents in this tab will no longer see it")
        XCTAssertEqual(BrowserAccess.toggleTitle(locked: true, tabHasAgent: false), "Unlock — agents in this tab will be able to see it")
    }

    @MainActor
    func testTheAccessSettingIsHeldAndDefaultsToTodaysRule() {
        let spec = SettingsSchema.byKey["browser.newPageAccess"]
        XCTAssertEqual(spec?.defaultValue, .string("tab"))
        XCTAssertEqual(spec?.heldWhenEditedOutside, true, "a security setting: held when settings.json is edited outside")
        XCTAssertEqual(Settings.shared.browserNewPageAccess, .tab)
        XCTAssertTrue(Settings.shared.browserRestorePages)
        XCTAssertEqual(Settings.shared.browserLinksOpenIn, .same)
    }

    func testASessionsBrowserPageComesBackLockedBesideTheKeptPages() {
        let kept = BrowserPageSession(pages: ["https://kept.example/"], active: 0, open: false, marks: [BrowserPageMark(title: "Kept")])
        let page = BrowserPageSession(pages: ["https://docs.example/", "https://notes.example/"], active: 1, open: true)
        let merged = BrowserAccess.migrate(browserPage: page, kept: kept)
        XCTAssertTrue(merged.fullSize, "it was in the strip: the full size is")
        XCTAssertEqual(merged.locked?.pages, ["https://kept.example/", "https://docs.example/", "https://notes.example/"], "nothing lost, the kept ones first")
        XCTAssertEqual(merged.locked?.active, 2, "the Browser Page's page that showed shows")
        XCTAssertEqual(merged.locked?.open, true)
        XCTAssertEqual(merged.locked?.marks?.first?.title, "Kept", "a page's name kept")

        let closed = BrowserAccess.migrate(browserPage: BrowserPageSession(pages: ["https://docs.example/"], active: 0, open: false), kept: kept)
        XCTAssertFalse(closed.fullSize)
        XCTAssertEqual(closed.locked?.active, 0, "it wasn't open: the kept page that showed")
        XCTAssertEqual(BrowserAccess.migrate(browserPage: nil, kept: kept).locked, kept, "no Browser Page: the kept pages as they were")
        let onlyPage = BrowserAccess.migrate(browserPage: page, kept: nil)
        XCTAssertEqual(onlyPage.locked?.pages.count, 2)
        XCTAssertEqual(onlyPage.locked?.active, 1)
        let empty = BrowserAccess.migrate(browserPage: BrowserPageSession(pages: [], active: 0, open: true), kept: nil)
        XCTAssertNil(empty.locked)
        XCTAssertTrue(empty.fullSize)
    }

    // MARK: Every tool's own page is checked

    @MainActor
    func testAnIndexedToolIsCheckedOnItsOwnPageNeverALockedOne() {
        let workspace = BrowserWorkspace()
        defer { workspace.closeAll() }
        let first = workspace.newPage(URL(string: "about:blank#a")!)
        let second = workspace.newPage(URL(string: "about:blank#b")!)
        workspace.select(0)
        XCTAssertTrue(workspace.agentTarget(of: "browser_click", arguments: [:]) === first, "the page showing")
        XCTAssertTrue(workspace.agentTarget(of: "browser_tab_select", arguments: ["index": 1]) === second, "the page it selects")
        XCTAssertTrue(workspace.agentTarget(of: "browser_network", arguments: ["tab": 1]) === second, "the page whose log it reads")
        XCTAssertNil(workspace.agentTarget(of: "browser_tab_new", arguments: [:]))
        workspace.setKept(second, true)
        XCTAssertNil(workspace.agentTarget(of: "browser_tab_close", arguments: ["index": 1]), "a locked page is no index of an agent's")
    }

    @MainActor
    func testAPersonsNewPageKeepsItsOriginWhileAnAgentHoldsAnother() {
        let workspace = BrowserWorkspace()
        defer { workspace.closeAll() }
        var origins: [BrowserAccess.Origin] = []
        workspace.onNewPage = { _, origin in origins.append(origin) }
        workspace.newPage(URL(string: "about:blank#a")!)
        workspace.holdAgentGuard { _ in true }
        workspace.newPage(nil, origin: .full)
        workspace.releaseAgentGuard(after: 0)
        XCTAssertEqual(origins, [.tab, .full], "⌘T during an agent's call is still the person's")
    }

    @MainActor
    func testStopEndsTheWholeCallNotOnlyWhatItWaitsOn() async {
        let workspace = BrowserWorkspace()
        defer { workspace.closeAll() }
        let page = workspace.newPage(URL(string: "about:blank#stop")!)
        let call = BrowserDrivingCall(asker: "an agent")
        call.drive(page)
        XCTAssertEqual(page.drivingCalls, 1)
        let running = Task { @MainActor () throws -> Void in
            _ = try await call.run {
                try await Task.sleep(nanoseconds: 30_000_000_000)
                return [:]
            }
        }
        try? await Task.sleep(nanoseconds: 50_000_000)
        page.stopAgent()
        do {
            try await running.value
            XCTFail("a stopped call ends")
        } catch {
            XCTAssertEqual(error.localizedDescription, BrowserDriving.stoppedByPerson)
        }
        call.end(action: nil)
        XCTAssertEqual(page.drivingCalls, 0)
    }
}
