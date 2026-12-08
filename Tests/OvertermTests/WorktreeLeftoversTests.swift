import Foundation
import XCTest

@testable import Overterm
@testable import OvertermDocker

/// FLOW-G8: what a worktree's removal says of its stack, its ports of its
/// own and its Kubernetes binding, the boxes it offers, why Clean Up keeps
/// it, and the removal's order — the stack down first, the records last.
final class WorktreeLeftoversTests: XCTestCase {
    func testNothingSaysNothing() {
        let none = WorktreeLeftovers(stacks: [.init(name: "empty", containers: 0, running: 0)])
        XCTAssertTrue(none.isEmpty, "a project without containers is no stack")
        XCTAssertEqual(none.paragraph, "")
        XCTAssertTrue(none.boxes.isEmpty)
        XCTAssertNil(none.keptReason)
    }

    func testTheQuestionListsEachAndOffersEach() {
        let leftovers = WorktreeLeftovers(
            stacks: [.init(name: "shop-wt", containers: 3, running: 2)], portFolders: ["/w/shop-wt"], binding: "kind-dev · shop")
        XCTAssertEqual(
            leftovers.lines,
            [
                "• Compose project “shop-wt” — 2 of 3 containers running", "• Ports of its own (Up on Free Ports), kept in Overterm’s folder",
                "• Kubernetes binding — kind-dev · shop",
            ])
        XCTAssertTrue(leftovers.paragraph.hasPrefix("It also has:\n"))
        XCTAssertEqual(leftovers.boxes.map(\.box), [.stack, .volumes, .ports, .binding])
        XCTAssertEqual(leftovers.boxes.map(\.ticked), [true, false, true, true], "volumes only when ticked")
        XCTAssertEqual(
            leftovers.choice(ticked: [.stack, .ports, .binding]),
            .init(takeDown: ["shop-wt"], volumes: false, forgetPorts: ["/w/shop-wt"], unbind: true))
        XCTAssertEqual(leftovers.choice(ticked: [.stack, .volumes]).downVerb, ["down", "--volumes"])
        XCTAssertEqual(leftovers.choice(ticked: [.volumes]), .none, "volumes alone take nothing down")
        XCTAssertEqual(WorktreeLeftovers.said(.init(name: "a", containers: 1, running: 0)), "Compose project “a” — 1 container, stopped")
        XCTAssertEqual(WorktreeLeftovers.said(.init(name: "a", containers: 2, running: 2)), "Compose project “a” — 2 containers, running")
    }

    func testCleanUpKeepsAWorktreeUnderItsStack() {
        XCTAssertEqual(WorktreeLeftovers(stacks: [.init(name: "shop", containers: 2, running: 1)]).keptReason, "its stack “shop” is up")
        XCTAssertEqual(
            WorktreeLeftovers(stacks: [.init(name: "shop", containers: 2, running: 0)]).keptReason, "its stack “shop” has stopped containers")
        XCTAssertEqual(
            WorktreeLeftovers(stacks: [.init(name: "a", containers: 1, running: 1), .init(name: "b", containers: 1, running: 0)]).keptReason,
            "its 2 compose projects are up")
        XCTAssertNil(WorktreeLeftovers(portFolders: ["/w/x"], binding: "c · n").keptReason, "records alone keep nothing")
    }

    func testFoldersInsideTheCheckoutOnly() {
        XCTAssertEqual(WorktreeLeftovers.within("/w/shop", ["/w/shop", "/w/shop/api", "/w/shop-2", "/w/other"]), ["/w/shop", "/w/shop/api"])
    }

    @MainActor
    func testTheStackGoesFirstTheRecordsLast() async throws {
        var steps: [String] = []
        let choice = WorktreeLeftovers.Choice(takeDown: ["a", "b"], volumes: true, forgetPorts: ["/w/x"], unbind: true)
        try await WorktreeRemoval.run(
            choice, down: { steps.append("down \($0) \($1.joined(separator: " "))") }, remove: { steps.append("remove") },
            forget: { steps.append("forget \($0)") }, unbind: { steps.append("unbind") })
        XCTAssertEqual(steps, ["down a down --volumes", "down b down --volumes", "remove", "forget /w/x", "unbind"])
    }

    @MainActor
    func testAStackThatWontGoDownRemovesNothing() async {
        struct Refused: Error {}
        var steps: [String] = []
        do {
            try await WorktreeRemoval.run(
                .init(takeDown: ["a"], forgetPorts: ["/w/x"], unbind: true), down: { _, _ in throw Refused() }, remove: { steps.append("remove") },
                forget: { _ in steps.append("forget") }, unbind: { steps.append("unbind") })
            XCTFail("it throws")
        } catch {
            if case .stack(let name, _) = error { XCTAssertEqual(name, "a") } else { XCTFail("\(error)") }
        }
        XCTAssertEqual(steps, [], "nothing removed, nothing forgotten")
    }

    @MainActor
    func testAFailedRemovalForgetsNothing() async {
        struct Dirty: Error {}
        var steps: [String] = []
        do {
            try await WorktreeRemoval.run(
                .init(forgetPorts: ["/w/x"], unbind: true), down: { _, _ in }, remove: { throw Dirty() }, forget: { _ in steps.append("forget") },
                unbind: { steps.append("unbind") })
            XCTFail("it throws")
        } catch {
            guard case .worktree = error else { return XCTFail("\(error)") }
        }
        XCTAssertEqual(steps, [])
    }

    /// The down Overterm runs itself is the command a tab would type.
    @MainActor
    func testTheDownIsTheSharedComposeCommand() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("ot-leftovers-\(UUID().uuidString.prefix(8))", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let store = ComposePortStore(folder: root.appendingPathComponent("Ports", isDirectory: true))
        let project = ComposeProject(name: "shop wt", workingDir: "/w/shop", configFiles: ["/w/shop/compose.yaml"], services: [])
        let arguments = store.arguments(project, ["down", "--volumes"])
        XCTAssertEqual(arguments, ["compose", "-p", "shop wt", "down", "--volumes"], "found by name, no files")
        XCTAssertEqual(
            "docker " + arguments.map(DockerCommands.quote).joined(separator: " "), store.command(project, "down --volumes", endpoint: nil))
        XCTAssertEqual(
            store.arguments(project, ["up", "-d"]), ["compose", "-p", "shop wt", "-f", "/w/shop/compose.yaml", "up", "-d"], "a verb that reads files passes them")
    }

    /// DOCK-N9: a container of no stack mounting the checkout's folder is
    /// listed, offered for removal, removed before the folder goes, and
    /// keeps the worktree in Clean Up.
    @MainActor
    func testContainersMountingItsFoldersAreOfferedAndRemovedFirst() async throws {
        let leftovers = WorktreeLeftovers(containers: [.init(id: "c1", name: "scratch-api", running: true)])
        XCTAssertFalse(leftovers.isEmpty)
        XCTAssertEqual(leftovers.boxes.map(\.box), [.containers])
        XCTAssertTrue(leftovers.lines.first?.contains("scratch-api") == true)
        XCTAssertEqual(leftovers.keptReason, "its container “scratch-api” mounts a folder in it")
        XCTAssertEqual(leftovers.choice(ticked: [.containers]).removeContainers.map(\.id), ["c1"])
        XCTAssertTrue(leftovers.choice(ticked: []).isEmpty)

        var steps: [String] = []
        try await WorktreeRemoval.run(
            .init(takeDown: ["a"], removeContainers: [.init(id: "c1", name: "scratch-api", running: true)]),
            down: { name, _ in steps.append("down \(name)") }, remove: { steps.append("remove") }, forget: { _ in }, unbind: {},
            removeContainer: { steps.append("rm \($0.id)") })
        XCTAssertEqual(steps, ["down a", "rm c1", "remove"])
    }

    /// A container's failure is said as a container's, not a stack's.
    @MainActor
    func testAContainersFailureIsAContainers() async {
        do {
            try await WorktreeRemoval.run(
                .init(removeContainers: [.init(id: "c1", name: "scratch-api", running: true)]), down: { _, _ in }, remove: {},
                forget: { _ in }, unbind: {}, removeContainer: { _ in throw CocoaError(.fileNoSuchFile) })
            XCTFail("removed")
        } catch {
            if case .container(let name, _) = error { XCTAssertEqual(name, "scratch-api") } else { XCTFail("\(error)") }
        }
    }

    /// Its containers are removed only on the engine they were listed on,
    /// while it still asks nothing more.
    func testContainersRemovedOnlyOnTheEngineTheyWereListedOn() {
        let leftovers = WorktreeLeftovers(containers: [.init(id: "c1", name: "scratch-api", running: true)], engine: "unix:///a.sock#")
        let choice = leftovers.choice(ticked: [.containers])
        XCTAssertEqual(choice.engine, "unix:///a.sock#")
        XCTAssertNil(choice.containerRefusal(engineNow: "unix:///a.sock#", asksNothing: true))
        XCTAssertNotNil(choice.containerRefusal(engineNow: "unix:///b.sock#", asksNothing: true))
        XCTAssertNotNil(choice.containerRefusal(engineNow: nil, asksNothing: true))
        XCTAssertNotNil(choice.containerRefusal(engineNow: "unix:///a.sock#", asksNothing: false))
        XCTAssertNil(leftovers.choice(ticked: []).containerRefusal(engineNow: nil, asksNothing: false), "no containers, nothing refused")
    }

    func testABindMountInsideTheCheckout() {
        let paths = ["/Users/me/w/shop", "/private/w/shop"]
        XCTAssertTrue(WorktreeLeftovers.mounts("/Users/me/w/shop/api", in: paths))
        XCTAssertTrue(WorktreeLeftovers.mounts("/host_mnt/Users/me/w/shop", in: paths))
        XCTAssertFalse(WorktreeLeftovers.mounts("/Users/me/w/shop-2", in: paths))
        XCTAssertFalse(WorktreeLeftovers.mounts("/var/run/docker.sock", in: paths))
    }
}
