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
        XCTAssertFalse(BrowserStatusLine.shows(.never, facts: facts, drawerOpen: true))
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
}
