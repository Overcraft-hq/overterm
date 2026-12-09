import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell
@testable import OvertermSimulator

/// The browser's and the simulator's acting tools ask first
/// (`AgentToolGate`): Allow, Allow for This Session, Always Allow, Deny.
@MainActor
final class AgentToolGateTests: XCTestCase {
    private var folder: URL!
    private var settings: Settings!
    private var gate: AgentToolGate!
    private var asked: [WriteConfirmation] = []
    private var answer: String? = nil

    override func setUp() async throws {
        _ = BrowserMCP.features
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("agent-tool-gate-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        settings = Settings(url: folder.appendingPathComponent("settings.json"), watch: false)
        gate = AgentToolGate()
        asked = []
        answer = nil
        gate.ask = { [unowned self] question in
            self.asked.append(question)
            return self.answer
        }
    }

    override func tearDown() async throws {
        AgentToolGate.shared.ask = { try await MCPApprovals.shared.ask($0) }
        AgentToolGate.shared.reset()
        SimulatorMCP.sceneStandIn = nil
        try? FileManager.default.removeItem(at: folder)
    }

    private func check(_ tool: String, pane: String = "pane-a") async throws -> AgentToolGate.Pass? {
        try await gate.check(tool, arguments: ["ref": "e3"], pane: pane, settings: settings)
    }

    /// The 17 that used to run unasked, and `disk_trash` (stage 6), are
    /// exactly the gate's, and each asks.
    func testEachOfTheEighteenAsks() async throws {
        XCTAssertEqual(AgentToolGate.tools.count, 18)
        XCTAssertEqual(Set(AgentToolGate.tools).count, 18)
        for tool in AgentToolGate.tools {
            XCTAssertTrue(MCPToolAnnotations.hints(for: tool).destructive, "\(tool) is one of the destructive tools")
        }
        answer = ""
        for tool in AgentToolGate.tools {
            let pass = try await check(tool)
            XCTAssertEqual(pass, .asked(.once), tool)
        }
        XCTAssertEqual(asked.count, 18)
        XCTAssertTrue(asked.allSatisfy { $0.button == "Allow" && $0.choices == ["Allow for This Session", "Always Allow"] && $0.cancel == "Deny" })
        XCTAssertTrue(asked.allSatisfy { $0.title.hasPrefix("Let the agent ") })
        // Not asked: a read, or a call that isn't an agent's (no pane).
        let read = try await gate.check("browser_snapshot", arguments: [:], pane: "pane-a", settings: settings)
        let noPane = try await gate.check("browser_click", arguments: [:], pane: nil, settings: settings)
        XCTAssertNil(read)
        XCTAssertNil(noPane)
        XCTAssertEqual(asked.count, 18)
    }

    /// Each of the 17 asks through the bridge's own path, before it runs;
    /// `disk_trash` asks itself once its checks say what about (`DiskAgentTrashTests`).
    func testEachAsksThroughTheBridge() async {
        let shared = AgentToolGate.shared
        shared.reset()
        let titles = TitleBox()
        shared.ask = { question in
            titles.items.append(question.title)
            return nil
        }
        let browser = GateFakeBrowser()
        SimulatorMCP.sceneStandIn = { _ in SimulatorAgentScene() }
        for tool in AgentToolGate.tools where !AgentToolGate.asksItself.contains(tool) {
            let reply = await BrowserMCP.handle(
                ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": tool, "arguments": ["ref": "e3", "url": "http://localhost:3000/", "index": 0]]],
                browser: { browser }, pane: "pane-bridge", settings: settings)
            let result = reply?["result"] as? [String: Any]
            let text = (result?["content"] as? [[String: Any]])?.first?["text"] as? String ?? ""
            XCTAssertEqual(result?["isError"] as? Bool, true, tool)
            XCTAssertTrue(text.contains("declined \(tool)"), "\(tool): \(text)")
        }
        XCTAssertEqual(titles.items.count, 17)
        XCTAssertEqual(browser.acted, [], "nothing ran once denied")
        XCTAssertEqual(browser.rows.map(\.permission), Array(repeating: "denied", count: 13), "each browser row says denied")
    }

    func testAllowLetsOneCallThrough() async throws {
        answer = ""
        let first = try await check("browser_click")
        let second = try await check("browser_click")
        XCTAssertEqual(first, .asked(.once))
        XCTAssertEqual(second, .asked(.once))
        XCTAssertEqual(asked.count, 2, "Allow is that call's alone")
        XCTAssertNil(gate.sessionGrants["pane-a"])
    }

    func testTheSessionGrantCoversThatToolInThatPaneOnly() async throws {
        answer = AgentToolGate.allowSession
        let granted = try await check("browser_click")
        XCTAssertEqual(granted, .asked(.session))
        answer = nil
        let later = try await check("browser_click")
        XCTAssertEqual(later, .granted(.session))
        XCTAssertEqual(asked.count, 1, "the second click asks nothing")
        do {
            _ = try await check("browser_type")
            XCTFail("another tool isn't granted")
        } catch {}
        do {
            _ = try await check("browser_click", pane: "pane-b")
            XCTFail("another pane isn't granted")
        } catch {}
        XCTAssertEqual(asked.count, 3)
        gate.forget(pane: "pane-a")
        do {
            _ = try await check("browser_click")
            XCTFail("a closed pane's grants go with it")
        } catch {}
        XCTAssertTrue(settings.agentAlwaysAllowedTools.isEmpty, "a session grant is never written")
    }

    func testAlwaysIsWrittenAndHonouredAfterAFreshLoad() async throws {
        answer = AgentToolGate.alwaysAllow
        let first = try await check("sim_tap")
        XCTAssertEqual(first, .asked(.always))
        XCTAssertEqual(settings.agentAlwaysAllowedTools, ["sim_tap"])
        let event = settings.history.read().events.first { $0.key == AgentToolGate.settingKey }
        XCTAssertEqual(event?.via, SettingsWriter.toolQuestion.name, "kept in the security settings' history")
        let fresh = Settings(url: settings.url, watch: false)
        let other = AgentToolGate()
        other.ask = { _ in
            XCTFail("always allowed: not asked")
            return nil
        }
        let pass = try await other.check("sim_tap", arguments: [:], pane: "pane-z", settings: fresh)
        XCTAssertEqual(pass, .granted(.always))
    }

    func testAnUnknownNameInTheSettingIsIgnoredAndSaid() throws {
        // A support folder of its own, first launch: the file taken as it is (no record to hold it against).
        let own = folder.appendingPathComponent("first", isDirectory: true)
        try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
        let url = own.appendingPathComponent("settings.json")
        try #"{ "agents.alwaysAllowedTools": ["browser_click", "docker_action", "rm -rf"] }"#.write(to: url, atomically: true, encoding: .utf8)
        let fresh = Settings(url: url, watch: false)
        XCTAssertEqual(fresh.agentAlwaysAllowedTools, ["browser_click"])
        XCTAssertEqual(AgentToolGate.alwaysAllowed(in: fresh), ["browser_click"])
        XCTAssertTrue(fresh.problems.contains { $0.contains("docker_action") }, "\(fresh.problems)")
        XCTAssertTrue(fresh.problems.contains { $0.contains("rm -rf") }, "\(fresh.problems)")
    }

    func testAHeldOutsideEditIsNotHonouredUntilKeep() async throws {
        XCTAssertTrue(SettingsSchema.heldKeys.contains(AgentToolGate.settingKey))
        try #"{ "agents.alwaysAllowedTools": ["browser_click"] }"#.write(to: settings.url, atomically: true, encoding: .utf8)
        settings.reload()
        XCTAssertNotNil(settings.held[AgentToolGate.settingKey], "an outside edit is held")
        answer = nil
        do {
            _ = try await check("browser_click")
            XCTFail("held: still asked")
        } catch {}
        XCTAssertEqual(asked.count, 1)
        settings.keep(settings.held)
        let pass = try await check("browser_click")
        XCTAssertEqual(pass, .granted(.always))
        XCTAssertEqual(asked.count, 1)
    }

    func testDenyAnswersTheAgentPlainly() async throws {
        answer = nil
        do {
            _ = try await check("browser_evaluate")
            XCTFail("denied")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertEqual(error.kind, .result, "a result the agent reads, not a protocol error to retry")
            XCTAssertTrue(error.message.contains("The person declined browser_evaluate"), error.message)
            XCTAssertTrue(error.message.contains("nothing was done"), error.message)
        }
        XCTAssertNil(gate.sessionGrants["pane-a"], "nothing remembered")
    }

    /// A second call of the same tool while its question is open waits on it.
    func testASecondCallWhileAskedStacksNoSecondQuestion() async throws {
        var resume: CheckedContinuation<String?, Never>?
        gate.ask = { [unowned self] question in
            self.asked.append(question)
            return await withCheckedContinuation { resume = $0 }
        }
        let gate = self.gate!
        let settings = self.settings!
        let first = Task { @MainActor in try await gate.check("browser_click", arguments: [:], pane: "pane-a", settings: settings) }
        let second = Task { @MainActor in try await gate.check("browser_click", arguments: [:], pane: "pane-a", settings: settings) }
        for _ in 0..<50 where resume == nil { await Task.yield() }
        for _ in 0..<20 { await Task.yield() }
        XCTAssertEqual(asked.count, 1, "one question for both")
        resume?.resume(returning: AgentToolGate.allowSession)
        let one = try await first.value
        let two = try await second.value
        XCTAssertEqual([one, two].compactMap { $0 }.sorted { "\($0)" < "\($1)" }.count, 2)
        XCTAssertTrue([one, two].contains(.asked(.session)))
        XCTAssertTrue([one, two].contains(.granted(.session)))
        XCTAssertEqual(asked.count, 1)
        XCTAssertEqual(gate.questionsAsked, 1)
    }

    /// Denied while one waited: both end, one question.
    func testDenyEndsTheCallThatWaited() async {
        var resume: CheckedContinuation<String?, Never>?
        gate.ask = { [unowned self] question in
            self.asked.append(question)
            return await withCheckedContinuation { resume = $0 }
        }
        let gate = self.gate!
        let settings = self.settings!
        let first = Task { @MainActor in try await gate.check("sim_type", arguments: ["text": "hi"], pane: "pane-a", settings: settings) }
        let second = Task { @MainActor in try await gate.check("sim_type", arguments: ["text": "hi"], pane: "pane-a", settings: settings) }
        for _ in 0..<50 where resume == nil { await Task.yield() }
        for _ in 0..<20 { await Task.yield() }
        resume?.resume(returning: nil)
        for task in [first, second] {
            do {
                _ = try await task.value
                XCTFail("denied")
            } catch {}
        }
        XCTAssertEqual(asked.count, 1)
    }

    /// The test that kept these unasked now requires them to ask.
    func testNoDestructiveToolIsLeftUnasked() {
        XCTAssertTrue(MCPToolAnnotations.unasked.isEmpty)
        for tool in AgentToolGate.tools { XCTAssertNil(MCPToolAnnotations.unasked[tool], tool) }
    }

    /// The four answers come back from the sheet and the card as titles.
    func testChoicesReadBack() {
        XCTAssertEqual(AgentToolGate.choice(""), .once)
        XCTAssertEqual(AgentToolGate.choice("Allow for This Session"), .session)
        XCTAssertEqual(AgentToolGate.choice("Always Allow"), .always)
        let question = AgentToolGate.question(tool: "browser_type", arguments: ["ref": "e5", "text": "ghp_" + String(repeating: "a", count: 36)], place: "http://localhost:3000/")
        XCTAssertFalse(question.detail.contains("ghp_aaaa"), "a token-shaped text is scrubbed: \(question.detail)")
        XCTAssertTrue(question.detail.contains("localhost:3000"))
    }
}

@MainActor private final class TitleBox { var items: [String] = [] }

/// A page that records whether anything ran, and its rows.
private final class GateFakeBrowser: AgentBrowser, BrowserAgentActionLog {
    var acted: [String] = []
    var rows: [(action: String, permission: String?)] = []
    var agentActionLog: BrowserAgentActionLog? { self }
    func recordAgentAction(tool: String, action: String, asker: String, outcome: BrowserAgentActions.Outcome, permission: String?) {
        rows.append((action, permission))
    }
    var currentURL: URL? { URL(string: "http://localhost:3000/") }
    func navigate(_ url: URL, timeout: TimeInterval) async throws { acted.append("navigate") }
    func snapshot() async throws -> String { "Page: Demo" }
    func click(ref: String) async throws { acted.append("click") }
    func type(ref: String, text: String, submit: Bool) async throws { acted.append("type") }
    func evaluate(_ script: String) async throws -> String {
        acted.append("evaluate")
        return ""
    }
    func screenshot(masked: Bool) async throws -> PageScreenshot { PageScreenshot(png: Data()) }
    var isProductionPinned: Bool { false }
    func consoleText(onlyErrors: Bool, limit: Int) -> String { "" }
    func goBack() { acted.append("back") }
    func reload() { acted.append("reload") }
    func waitForLoad(timeout: TimeInterval) async throws {}
    func tabsDescription(showing: (URL) -> String) -> String { "" }
    func url(ofTab index: Int) -> URL? { nil }
    func openTab(_ url: URL?, timeout: TimeInterval) async throws { acted.append("tab") }
    func selectTab(_ index: Int) throws {}
    func closeTab(_ index: Int) throws { acted.append("close") }
    func holdAgentGuard(_ allows: @escaping (URL) -> Bool) {}
    func releaseAgentGuard(after seconds: TimeInterval) {}
    func takeBlockedNavigation() -> BlockedNavigation? { nil }
    func follow(_ blocked: BlockedNavigation, timeout: TimeInterval) async throws {}
}
