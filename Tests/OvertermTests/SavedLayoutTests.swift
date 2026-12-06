import XCTest

@testable import Overterm
@testable import OvertermCore

final class SavedLayoutTests: XCTestCase {
    func testFoldersAreKeptRelativeToTheCheckout() {
        XCTAssertEqual(SavedLayout.folder("/w/shop/web", relativeTo: "/w/shop"), "web")
        XCTAssertEqual(SavedLayout.folder("/w/shop/web/src/", relativeTo: "/w/shop/"), "web/src")
        XCTAssertEqual(SavedLayout.folder("/w/shop", relativeTo: "/w/shop"), "")
        XCTAssertEqual(SavedLayout.folder(nil, relativeTo: "/w/shop"), "")
        // A sibling whose name starts the same is outside it.
        XCTAssertEqual(SavedLayout.folder("/w/shop-two/web", relativeTo: "/w/shop"), "/w/shop-two/web")
        XCTAssertEqual(SavedLayout.folder("/var/log", relativeTo: "/w/shop"), "/var/log")
    }

    func testFoldersResolveInsideTheCheckoutElseItsRoot() {
        let present: Set<String> = ["/w/two", "/w/two/web", "/var/log"]
        let exists = { present.contains($0) }
        XCTAssertEqual(SavedLayout.resolve("web", in: "/w/two", exists: exists), "/w/two/web")
        XCTAssertEqual(SavedLayout.resolve("api", in: "/w/two", exists: exists), "/w/two", "a folder this checkout hasn't: its root")
        XCTAssertEqual(SavedLayout.resolve("", in: "/w/two", exists: exists), "/w/two")
        XCTAssertEqual(SavedLayout.resolve("/var/log", in: "/w/two", exists: exists), "/var/log")
        XCTAssertEqual(SavedLayout.resolve("../../etc", in: "/w/two", exists: { _ in true }), "/w/two", "never above the checkout")
    }

    func testStartInput() {
        XCTAssertEqual(SavedLayout.startInput(agentCommand: "claude", command: "npm run dev", holdReturn: false), "claude\n", "an agent's pane starts the agent")
        XCTAssertEqual(SavedLayout.startInput(agentCommand: nil, command: "npm run dev", holdReturn: false), "npm run dev\n")
        XCTAssertEqual(SavedLayout.startInput(agentCommand: nil, command: "kubectl get pods", holdReturn: true), "kubectl get pods", "production: Return is the person's")
        XCTAssertEqual(SavedLayout.startInput(agentCommand: nil, command: "a\nrm -rf x", holdReturn: true), "a rm -rf x", "a second line never runs on its own")
        XCTAssertNil(SavedLayout.startInput(agentCommand: nil, command: "  ", holdReturn: false))
        XCTAssertNil(SavedLayout.startInput(agentCommand: nil, command: nil, holdReturn: false))
    }

    private var sample: SavedLayout {
        SavedLayout(
            name: "dev", color: "green",
            tabs: [
                .init(
                    title: "work",
                    panes: .split(
                        axis: "vertical", ratio: 0.3, first: .pane(.init(folder: "web", command: "npm run dev")),
                        second: .pane(.init(folder: "api", agent: .claude))), focusedPane: 1),
                .init(panes: .pane(.init(command: "kubectl get pods", kubeContext: "prod", kubeNamespace: "shop"))),
            ])
    }

    func testLeavesInReadingOrderAndMapped() {
        let panes = sample.tabs[0].panes
        XCTAssertEqual(panes.leaves.map(\.folder), ["web", "api"])
        let changed = panes.mapLeaves { i, leaf in SavedLayout.Leaf(folder: "\(i)-" + leaf.folder) }
        XCTAssertEqual(changed.leaves.map(\.folder), ["0-web", "1-api"])
        guard case .split(let axis, let ratio, _, _) = changed else { return XCTFail("still a split") }
        XCTAssertEqual(axis, "vertical")
        XCTAssertEqual(ratio, 0.3)
    }

    func testSummary() {
        XCTAssertEqual(sample.summary, "2 tabs, 3 panes · 1 agent")
        XCTAssertEqual(SavedLayout(name: "a", tabs: [.init(panes: .pane(.init()))]).summary, "1 tab")
    }

    func testAnEmptyCommandIsNone() {
        XCTAssertNil(SavedLayout.Leaf(command: "   ").command)
        XCTAssertNil(SavedLayout.cleanName("  "))
        XCTAssertEqual(SavedLayout.cleanName(" dev "), "dev")
    }

    func testKeptByNameReplacedAndRemoved() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-layouts-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("layouts.json")
        XCTAssertEqual(SavedLayouts.load(from: file), [])
        try SavedLayouts.save(sample, to: file)
        try SavedLayouts.save(SavedLayout(name: "alpha", tabs: [.init(panes: .pane(.init()))]), to: file)
        XCTAssertEqual(SavedLayouts.load(from: file).map(\.name), ["alpha", "dev"])
        XCTAssertEqual(SavedLayouts.load(from: file).last, sample, "round-trips")
        var replaced = sample
        replaced.color = "red"
        try SavedLayouts.save(replaced, to: file)
        XCTAssertEqual(SavedLayouts.load(from: file).filter { $0.name == "dev" }, [replaced], "one of that name, replaced")
        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        XCTAssertEqual(mode, 0o600)
        try SavedLayouts.remove(named: "dev", from: file)
        XCTAssertEqual(SavedLayouts.load(from: file).map(\.name), ["alpha"])
    }

    func testAFileThatCantBeReadIsSetAside() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-layouts-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent("layouts.json")
        try Data("not json".utf8).write(to: file)
        XCTAssertEqual(SavedLayouts.load(from: file), [])
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path), "set aside, not written over")
    }

    /// Stage 2 of the sandbox: an agent pane saved sandboxed opens sandboxed;
    /// a layout saved before it, or a shell pane, carries none.
    func testAnAgentPaneKeepsItsIsolation() throws {
        let leaf = SavedLayout.Leaf(folder: "web", agent: .claude, isolation: .sandbox)
        let layout = SavedLayout(name: "boxed", tabs: [.init(panes: .pane(leaf))])
        let again = try JSONDecoder().decode(SavedLayout.self, from: JSONEncoder().encode(layout))
        XCTAssertEqual(again.tabs.first?.panes.leaves.first?.isolation, .sandbox)
        XCTAssertNil(SavedLayout.Leaf(folder: "", command: "npm run dev", isolation: .sandbox).isolation, "a shell pane has no agent to sandbox")
        let old = try JSONDecoder().decode(SavedLayout.Leaf.self, from: Data(#"{"folder":"","agent":"claude"}"#.utf8))
        XCTAssertNil(old.isolation)
    }
}
