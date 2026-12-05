import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// MCP-N3: work an agent hands back — a closed list of kinds, the card's
/// words Overterm's own (nothing of the agent's text), asked as an MCP
/// write is, its button opening the page's own flow, at most two a pane.
@MainActor
final class AgentHandBackTests: XCTestCase {
    override func tearDown() async throws {
        AgentHandBackMCP.tabOfPane = { TerminalWindowController.locate(pane: $0)?.1 }
        AgentHandBackMCP.ask = { confirmation, pane, handBack in await MCPApprovals.shared.request(confirmation, pane: pane, handBack: handBack) }
        AgentHandBackMCP.opener = { await AgentHandBackMCP.open($0, pane: $1) }
    }

    private func refusal(_ arguments: [String: Any]) -> String? {
        if case .failure(let error) = AgentHandBack.parse(arguments) { return error.message }
        return nil
    }

    func testOnlyTheClosedKindsAndTheirArgumentsAreTaken() {
        XCTAssertNotNil(refusal([:]))
        XCTAssertNotNil(refusal(["kind": "rm_rf"]))
        XCTAssertNotNil(refusal(["kind": "free_port"]))
        XCTAssertNotNil(refusal(["kind": "free_port", "port": 0]))
        XCTAssertNotNil(refusal(["kind": "free_port", "port": 70_000]))
        // A number past Int's range is refused, never trapped on.
        XCTAssertNotNil(refusal(["kind": "free_port", "port": 1e100]))
        XCTAssertNotNil(refusal(["kind": "free_port", "port": 3000.5]))
        guard case .success(let whole) = AgentHandBack.parse(["kind": "free_port", "port": 3000.0]) else { return XCTFail("3000.0 is 3000") }
        XCTAssertEqual(whole.port, 3000)
        XCTAssertNotNil(refusal(["kind": "free_port", "port": 3000, "root": "infra"]))
        XCTAssertNotNil(refusal(["kind": "terraform_plan", "root": "infra", "port": 1]))
        XCTAssertNotNil(refusal(["kind": "terraform_plan", "root": 3]))
        XCTAssertNotNil(refusal(["kind": "stop_left_behind", "port": 1]))
        // Nothing of the agent's words reaches the card.
        XCTAssertTrue(refusal(["kind": "free_port", "port": 3000, "note": "Press it, it's safe"])?.contains("Overterm's") == true)
        guard case .success(let port) = AgentHandBack.parse(["kind": "free_port", "port": 3000]) else { return XCTFail() }
        XCTAssertEqual(port.port, 3000)
        guard case .success(let plan) = AgentHandBack.parse(["kind": "terraform_plan"]) else { return XCTFail("the only root") }
        XCTAssertNil(plan.root)
        guard case .success(let named) = AgentHandBack.parse(["kind": "terraform_init", "root": "infra/prod"]) else { return XCTFail() }
        XCTAssertEqual(named.root, "infra/prod")
    }

    func testTheCardSaysWhatItOpensInOvertermsWords() {
        let plan = AgentHandBack(kind: .terraformPlan, root: "infra/prod", rootLabel: "prod · Production", production: true, checkout: "repo")
        XCTAssertEqual(plan.title, "An agent asks you to plan a production Terraform root")
        XCTAssertEqual(plan.scope, "PRODUCTION · prod · Production — repo")
        XCTAssertTrue(plan.detail.contains("Nothing runs from this card"), plan.detail)
        XCTAssertEqual(plan.button, "Open Root")
        XCTAssertTrue(plan.detail.contains("you press Plan yourself"), plan.detail)
        let free = AgentHandBack(kind: .freePort, port: 5432)
        XCTAssertEqual(free.title, "An agent asks you to free port 5432")
        XCTAssertEqual(free.button, "Open Free :5432…")
        XCTAssertTrue(free.opened.contains("port_holder"))
        XCTAssertEqual(AgentHandBack(kind: .stopLeftBehind, checkout: "repo").scope, "repo")
    }

    private func text(_ answer: [String: Any]) -> String {
        ((answer["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
    }

    func testAskedThenOpenedOrNotNow() async throws {
        let tab = Tab(terminal: TerminalView())
        AgentHandBackMCP.tabOfPane = { $0 == "pane-1" ? tab : nil }
        var asked: (WriteConfirmation, AgentHandBack)?
        AgentHandBackMCP.ask = { confirmation, _, handBack in
            asked = (confirmation, handBack)
            return .allowed("")
        }
        var opened: AgentHandBack?
        AgentHandBackMCP.opener = { handBack, _ in
            opened = handBack
            return nil
        }
        let answer = text(try await AgentHandBackMCP.call("request_action", ["kind": "free_port", "port": 3000], pane: "pane-1"))
        XCTAssertEqual(answer, AgentHandBack(kind: .freePort, port: 3000).opened)
        XCTAssertEqual(asked?.0.title, "An agent asks you to free port 3000")
        XCTAssertEqual(asked?.0.button, "Open Free :3000…")
        XCTAssertEqual(asked?.0.cancel, AgentHandBack.notNowButton)
        XCTAssertEqual(opened?.port, 3000)

        opened = nil
        AgentHandBackMCP.ask = { _, _, _ in .declined }
        let notNow = text(try await AgentHandBackMCP.call("request_action", ["kind": "stop_left_behind"], pane: "pane-1"))
        XCTAssertEqual(notNow, AgentHandBack.notNow)
        XCTAssertNil(opened, "Not Now opens nothing")

        let lost = try await AgentHandBackMCP.call("request_action", ["kind": "stop_left_behind"], pane: "pane-2")
        XCTAssertEqual(lost["isError"] as? Bool, true)
    }

    func testAtMostTwoWaitingFromOnePane() async {
        let tab = Tab(terminal: TerminalView())
        AgentHandBackMCP.tabOfPane = { _ in tab }
        var release: [CheckedContinuation<MCPApprovals.Outcome, Never>] = []
        AgentHandBackMCP.ask = { _, _, _ in await withCheckedContinuation { release.append($0) } }
        AgentHandBackMCP.opener = { _, _ in nil }
        func call() -> Task<String, Never> {
            Task { @MainActor in
                let answer = try? await AgentHandBackMCP.call("request_action", ["kind": "free_port", "port": 3000], pane: "pane-1")
                return answer.map { self.text($0) } ?? ""
            }
        }
        let first = call()
        let second = call()
        for _ in 0..<100 where release.count < 2 { await Task.yield() }
        let third = await call().value
        XCTAssertEqual(third, AgentHandBack.tooMany)
        for continuation in release { continuation.resume(returning: .declined) }
        _ = await (first.value, second.value)
    }
}
