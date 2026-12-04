import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermTerraform

/// AGT-N7: Settings ▸ Agents' table is made from the launch code — the
/// line `AgentLaunch` types, what the bridge and the files add, the
/// Terraform guard's own decision — so it says what a launch does.
final class AgentCapabilitiesTests: XCTestCase {
    private func facts(_ agent: Agent, arguments: String = "", serving: Bool = true) -> AgentLaunch.Facts {
        var facts = AgentLaunch.Facts(arguments: arguments, serving: serving)
        if agent == .gemini { facts.geminiDefaults = ("/s/gemini-defaults-mcp.json", "/s/gemini-defaults.json") }
        if agent == .pi { facts.piNotify = "/s/pi-notify.ts" }
        return facts
    }

    private func row(_ agent: Agent, arguments: String = "", serving: Bool = true) -> AgentCapabilities {
        AgentCapabilities.make(agent, facts: facts(agent, arguments: arguments, serving: serving), terraform: TerraformAgentGuard.support(for: agent))
    }

    func testTheLaunchLineIsTheOneTypedWithTheUsersArguments() {
        for agent in Agent.allCases {
            let facts = facts(agent, arguments: agent.argumentsPlaceholder)
            let row = AgentCapabilities.make(agent, facts: facts, terraform: nil)
            XCTAssertEqual(row.launchLine, AgentLaunch.make(agent, facts).line(agent.command))
            XCTAssertTrue(row.launchLine.contains(agent.argumentsPlaceholder), row.launchLine)
        }
    }

    func testTheBridgeIsWhatTheLaunchAdds() {
        XCTAssertTrue(row(.claude).bridge)
        XCTAssertTrue(row(.claude).bridgeHow.contains("--mcp-config"), row(.claude).bridgeHow)
        XCTAssertTrue(row(.codex).bridgeHow.contains("-c"), row(.codex).bridgeHow)
        XCTAssertTrue(row(.opencode).bridgeHow.contains("OPENCODE_CONFIG_CONTENT"), row(.opencode).bridgeHow)
        XCTAssertTrue(row(.gemini).bridgeHow.contains("GEMINI_CLI_SYSTEM_DEFAULTS_PATH"), row(.gemini).bridgeHow)
        XCTAssertFalse(row(.pi).bridge)
        // Not serving now: still what a launch would take, said as not now.
        XCTAssertTrue(row(.claude, serving: false).bridge)
        XCTAssertTrue(row(.claude, serving: false).bridgeHow.contains("isn't serving"), row(.claude, serving: false).bridgeHow)
        // A real Gemini system defaults file is never replaced: no bridge.
        var gemini = facts(.gemini)
        gemini.geminiSystemDefaultsInUse = true
        let held = AgentCapabilities.make(.gemini, facts: gemini, terraform: nil)
        XCTAssertFalse(held.bridge)
        XCTAssertTrue(held.bridgeHow.contains("system defaults"), held.bridgeHow)
    }

    func testWaitingIsTheSwitchTheLaunchTurnsOnElseItsOwn() {
        XCTAssertTrue(row(.pi).waiting.contains("-e"), row(.pi).waiting)
        XCTAssertTrue(row(.gemini).waiting.contains("GEMINI_CLI_SYSTEM_DEFAULTS_PATH"), row(.gemini).waiting)
        XCTAssertTrue(row(.claude).waiting.contains("OSC 777"))
        XCTAssertTrue(row(.codex).waiting.contains("OSC 9"))
        XCTAssertTrue(row(.opencode).waiting.contains("screen"), row(.opencode).waiting)
    }

    func testTheInboxButtonsAreTheAgentsWhosePromptsAreRead() {
        XCTAssertEqual(Set(Agent.allCases.filter { row($0).inboxChoices }), [.claude, .codex, .gemini])
        // Each one said to have buttons is one `AgentPrompt` reads.
        let screens: [Agent: String] = [
            .claude: "Do you want to make this edit?\n❯ 1. Yes\n  2. No",
            .codex: "Allow command?\n› 1. Yes, proceed\n  2. No",
            .gemini: "│ Allow execution?            │\n│ ● 1. Allow once             │\n│   2. No                     │",
        ]
        for (agent, screen) in screens {
            XCTAssertNotNil(AgentPrompt.parse(screen), "\(agent)")
        }
        XCTAssertTrue(row(.opencode).inbox.contains("reply"))
    }

    func testTheTerraformGuardIsTheGuardsOwnDecision() {
        XCTAssertEqual(row(.claude).terraform, .unverified)
        XCTAssertEqual(row(.opencode).terraform, .guarded)
        XCTAssertEqual(row(.gemini).terraform, .guarded)
        XCTAssertEqual(row(.codex).terraform, .notPossible)
        XCTAssertEqual(row(.pi).terraform, .notPossible)
        XCTAssertEqual(row(.codex).terraformNote, TerraformAgentGuard.codexNote)
        XCTAssertEqual(TerraformAgentGuard.support(for: .gemini, geminiAdminPolicies: true).0, .notPossible)
    }
}
