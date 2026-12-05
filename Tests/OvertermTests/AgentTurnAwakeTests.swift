import IOKit.pwr_mgt
import XCTest

@testable import Overterm
@testable import OvertermCore

/// The Mac kept awake while an agent's turn runs (ERA-N7):
/// Overcraft-hq/issue-tracker#72. The assertion's calls are stand-ins here.
@MainActor
final class AgentTurnAwakeTests: XCTestCase {
    private var taken = 0
    private var given: [IOPMAssertionID] = []
    private var on = true

    private func keeper() -> AgentTurnAwake {
        let awake = AgentTurnAwake()
        awake.enabled = { [unowned self] in self.on }
        awake.take = { [unowned self] in
            self.taken += 1
            return IOPMAssertionID(self.taken)
        }
        awake.give = { [unowned self] in self.given.append($0) }
        return awake
    }

    private func agentTab(working: Bool) -> Tab {
        let tab = Tab(terminal: TerminalView(), agent: .claude)
        if working { tab.activity.handle(.progress(active: true, failed: false), visible: true) }
        return tab
    }

    func testOnlyAnAgentsWorkCountsAndNotWhileItWaits() {
        XCTAssertTrue(AgentTurnAwake.isTurn(isWorking: true, mark: .none, hasAgent: true))
        XCTAssertTrue(AgentTurnAwake.isTurn(isWorking: true, mark: .done, hasAgent: true))
        XCTAssertFalse(AgentTurnAwake.isTurn(isWorking: true, mark: .waiting, hasAgent: true), "waiting on you is no turn")
        XCTAssertFalse(AgentTurnAwake.isTurn(isWorking: false, mark: .none, hasAgent: true))
        XCTAssertFalse(AgentTurnAwake.isTurn(isWorking: true, mark: .none, hasAgent: false), "a plain shell's progress bar isn't an agent's turn")
    }

    func testCountsTabsWhoseAgentWorks() {
        let plain = Tab(terminal: TerminalView())
        plain.activity.handle(.progress(active: true, failed: false), visible: true)
        XCTAssertEqual(AgentTurnAwake.turns(in: [agentTab(working: true), agentTab(working: false), plain]), 1)
    }

    func testHeldWhileATurnRunsGivenBackWhenItEnds() {
        let awake = keeper()
        let window = ObjectIdentifier(self)
        let tab = agentTab(working: true)
        awake.report(window, tabs: [tab])
        XCTAssertTrue(awake.isHolding)
        awake.report(window, tabs: [tab, agentTab(working: true)])
        XCTAssertEqual(taken, 1, "one assertion, however many turns")
        tab.activity.handle(.progress(active: false, failed: false), visible: true)
        awake.report(window, tabs: [tab])
        XCTAssertFalse(awake.isHolding)
        XCTAssertEqual(given, [1])
    }

    func testATabClosingOrItsWindowGivesItBack() {
        let awake = keeper()
        let first = NSObject()
        let second = NSObject()
        awake.report(ObjectIdentifier(first), tabs: [agentTab(working: true)])
        awake.report(ObjectIdentifier(second), tabs: [agentTab(working: true)])
        awake.report(ObjectIdentifier(first), tabs: [])
        XCTAssertTrue(awake.isHolding, "the other window's turn still runs")
        awake.forget(ObjectIdentifier(second))
        XCTAssertFalse(awake.isHolding)
        XCTAssertEqual(given, [1])
    }

    func testTheSwitchOffGivesItBackAndOnTakesItAgain() {
        let awake = keeper()
        awake.report(ObjectIdentifier(self), tabs: [agentTab(working: true)])
        on = false
        awake.apply()
        XCTAssertFalse(awake.isHolding)
        on = true
        awake.apply()
        XCTAssertTrue(awake.isHolding)
        XCTAssertEqual(taken, 2)
        awake.releaseAll()
        XCTAssertFalse(awake.isHolding)
        XCTAssertEqual(given, [1, 2])
    }

    func testOffNothingIsTaken() {
        on = false
        let awake = keeper()
        awake.report(ObjectIdentifier(self), tabs: [agentTab(working: true)])
        XCTAssertFalse(awake.isHolding)
        XCTAssertEqual(taken, 0)
    }

    func testTheSettingIsOnByDefault() {
        let spec = SettingsSchema.all.first { $0.key == "agents.keepAwake" }
        XCTAssertEqual(spec?.defaultValue, .bool(true))
    }
}
