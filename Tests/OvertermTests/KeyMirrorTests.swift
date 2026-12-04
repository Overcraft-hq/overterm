import XCTest

@testable import Overterm
@testable import OvertermShell

/// TERM-N8: keys typed in one pane mirrored live to the others of a tab or
/// an island, every pane held by broadcast's guard left out and said.
@MainActor
final class KeyMirrorTests: XCTestCase {
    private final class P {}

    func testHeldPanesAreLeftOutInOrder() {
        let a = P(), b = P(), c = P()
        let (going, held) = KeyMirrorModel.settle([(a, "api", nil), (b, "prod", .production(context: "shop-prod")), (c, "web", nil)])
        XCTAssertTrue(going.count == 2 && going[0] === a && going[1] === c)
        XCTAssertEqual(held.map(\.title), ["prod"])
        XCTAssertEqual(held.map(\.reason), [.production(context: "shop-prod")])
    }

    func testAKeyGoesToEveryTargetButItsOwnPane() {
        let a = P(), b = P(), c = P(), outside = P()
        let receivers = KeyMirrorModel.receivers(of: b, targets: [a, b, c])
        XCTAssertTrue(receivers.count == 2 && receivers[0] === a && receivers[1] === c)
        XCTAssertTrue(KeyMirrorModel.receivers(of: outside, targets: [a, b, c]).isEmpty, "a held or outside pane typed into mirrors nothing")
    }

    /// A split tab of three panes, one of them locked.
    private func splitTab() -> (tab: Tab, panes: [TerminalView]) {
        let first = TerminalView(), second = TerminalView(), third = TerminalView()
        let tab = Tab(terminal: first)
        tab.setSplits(tab.splits.inserting(second, at: first, .right).inserting(third, at: second, .down))
        return (tab, [first, second, third])
    }

    private func model(for tab: Tab) -> KeyMirrorModel {
        let mirror = KeyMirrorModel()
        mirror.members = { _ in tab.terminals.enumerated().map { KeyMirrorModel.Member(pane: $1, tab: tab, title: "pane \($0 + 1)") } }
        mirror.hold = { pane, tab in TerminalWindowController.mirrorHold(pane, in: tab) }
        return mirror
    }

    func testMirroringFramesTheTargetsAndSaysWhatIsHeld() {
        let (tab, panes) = splitTab()
        panes[2].inputLocked = true
        let mirror = model(for: tab)
        var changed: [TerminalView] = []
        mirror.onChange = { changed += $0 }
        XCTAssertTrue(mirror.begin(.tab(tab.id), name: "api"))
        XCTAssertEqual(mirror.targets.count, 2)
        XCTAssertTrue(panes[0].isMirrored && panes[1].isMirrored && !panes[2].isMirrored)
        XCTAssertNotNil(panes[0].onKeySent)
        XCTAssertNil(panes[2].onKeySent, "a held pane sends nothing to the others")
        XCTAssertEqual(changed.count, 2)
        XCTAssertEqual(mirror.summary, "Mirroring keys to 2 panes of api — not to “pane 3” (input locked)")

        // Read again: a pane suspended since is left out and unframed.
        panes[1].suspended = []
        mirror.refresh()
        XCTAssertEqual(mirror.targets.count, 1)
        XCTAssertFalse(panes[1].isMirrored)
        XCTAssertNil(panes[1].onKeySent)
        XCTAssertTrue(mirror.summary.hasSuffix("“pane 2” (suspended), “pane 3” (input locked)"), mirror.summary)

        mirror.stop()
        XCTAssertFalse(mirror.isOn)
        XCTAssertTrue(panes.allSatisfy { !$0.isMirrored && $0.onKeySent == nil })
    }

    func testOnePaneIsNothingToMirrorBetween() {
        let tab = Tab(terminal: TerminalView())
        let mirror = model(for: tab)
        XCTAssertFalse(mirror.begin(.tab(tab.id), name: "solo"))
        XCTAssertFalse(mirror.isOn)
    }

    func testTheScopeGoneStopsIt() {
        let (tab, _) = splitTab()
        let mirror = model(for: tab)
        mirror.begin(.tab(tab.id), name: "api")
        mirror.members = { _ in nil }
        mirror.refresh()
        XCTAssertFalse(mirror.isOn)
    }

    func testBroadcastsGuardHoldsEachPane() {
        let pane = TerminalView()
        let tab = Tab(terminal: pane)
        XCTAssertNil(TerminalWindowController.mirrorHold(pane, in: tab))
        _ = tab.activity.agentAsked("Do you want to run this command?", visible: false)
        XCTAssertEqual(TerminalWindowController.mirrorHold(pane, in: tab), .asking, "its agent asks: a key would answer")
        let prod = TerminalView(
            kubePin: KubeTerminalPin(
                context: "shop-prod", cluster: "c", user: "u", namespace: nil, displayName: "shop-prod", isProduction: true))
        XCTAssertEqual(TerminalWindowController.mirrorHold(prod, in: Tab(terminal: prod)), .production(context: "shop-prod"))
    }

    func testASurfacelessPaneTakesNoMirroredKey() {
        let pane = TerminalView()
        XCTAssertFalse(pane.receiveMirroredText("y"))
    }
}
