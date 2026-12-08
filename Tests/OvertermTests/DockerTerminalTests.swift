import Foundation
import XCTest

@testable import Overterm
@testable import OvertermDocker

/// A container's shell in its detail's Terminal tab (`DockerTerminals`):
/// the command typed, which tabs the detail draws, what a close asks, what
/// a window's close adds, which ended shells go — and the page's way in,
/// asked as a shell in a tab is. No surface is made here (no libghostty in
/// unit tests): the window's `makeTerminal` is a recorder.
@MainActor
final class DockerTerminalTests: XCTestCase {
    private func container(_ name: String, state: String = "running") -> ContainerSummary {
        ContainerSummary(Id: name + "-id", Names: ["/" + name], Image: "nginx", Created: 1, State: state, Status: state == "running" ? "Up 1 minute" : "Exited (0)")
    }

    /// `exec` replaces the pane's shell, so the pane ends with the
    /// container's; the engine's variables through `env`.
    func testTheEmbeddedShellReplacesThePanesShell() {
        let shell = "sh -c 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'"
        XCTAssertEqual(DockerCommands.embeddedShell(in: container("api")), "exec docker exec -it api " + shell)
        let fake = DockerEndpoint(address: .unix("/tmp/fake.sock"), context: nil, source: "OVERTERM_DOCKER_HOST")
        XCTAssertEqual(DockerCommands.embeddedShell(in: container("my api"), endpoint: fake), "exec env DOCKER_HOST=unix:///tmp/fake.sock docker exec -it 'my api' " + shell)
        XCTAssertTrue(DockerCommands.embeddedShell(in: container("api")).hasSuffix(DockerCommands.shell(in: container("api"))), "the same shell as in a tab")
        // Moved to a tab, it is still a container's.
        XCTAssertEqual(TabKind.of(agent: nil, title: DockerCommands.embeddedShell(in: container("api"), endpoint: fake), hasPort: false), .container)
        XCTAssertEqual(TabKind.of(agent: nil, title: "exec zsh", hasPort: false), .shell)
    }

    /// Terminal only on the page; the right-hand pane's detail has none.
    func testTheTerminalTabIsThePagesAlone() {
        XCTAssertTrue(DockerTerminals.tabs(withTerminal: true).contains(.terminal))
        XCTAssertFalse(DockerTerminals.tabs(withTerminal: false).contains(.terminal))
        XCTAssertEqual(DockerTerminals.tabs(withTerminal: false).count, ContainerTab.allCases.count - 1)
        XCTAssertEqual(ContainerTab.terminal.title, "Terminal")
    }

    /// Its × asks as a tab's close does: always by default; under "only
    /// when something is running", a live shell still asks, an ended one
    /// closes at once.
    func testTheCloseAsksAsATabsDoes() {
        XCTAssertNotNil(DockerTerminals.closeQuestion(name: "api", ended: false, confirm: .always))
        XCTAssertNotNil(DockerTerminals.closeQuestion(name: "api", ended: true, confirm: .always))
        let live = DockerTerminals.closeQuestion(name: "api", ended: false, confirm: .whenRunning)
        XCTAssertEqual(live?.title, "Close the shell in “api”?")
        XCTAssertTrue(live?.detail.contains("Closing ends it") == true, live?.detail ?? "")
        XCTAssertNil(DockerTerminals.closeQuestion(name: "api", ended: true, confirm: .whenRunning))
    }

    /// What a window's or the app's close adds for the live shells.
    func testAWindowsCloseCountsTheLiveShells() {
        XCTAssertNil(DockerTerminals.closeSentence(0))
        XCTAssertEqual(DockerTerminals.closeSentence(1), "A container's shell on the Docker page ends too.")
        XCTAssertEqual(DockerTerminals.closeSentence(3), "3 container shells on the Docker page end too.")
    }

    /// Only an ended shell whose container is gone is closed by the list:
    /// a live one stays through a reconnect's empty list.
    func testOnlyEndedShellsOfGoneContainersArePruned() {
        let open = ["a": true, "b": false, "c": true]
        XCTAssertEqual(DockerTerminals.prunable(open, listed: ["c"]), ["a"])
        XCTAssertEqual(DockerTerminals.prunable(open, listed: []), ["a", "c"])
        XCTAssertEqual(DockerTerminals.prunable([:], listed: []), [])
    }

    private func page() -> (DockerPageModel, Recorder) {
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        let recorder = Recorder()
        var actions = DockerActions(run: { line, _ in recorder.ran.append(line) }, confirm: { title, _, _, _ in recorder.asked.append(title) }, open: { _ in }, copy: { _ in }, settings: {})
        actions.alert = { title, detail in recorder.alerts.append(title + ": " + detail) }
        actions.makeTerminal = { command in
            recorder.made.append(command)
            return nil
        }
        actions.openPage = { recorder.pageOpened += 1 }
        page.actions = actions
        return (page, recorder)
    }

    private final class Recorder {
        var ran: [String] = []
        var made: [String] = []
        var asked: [String] = []
        var alerts: [String] = []
        var pageOpened = 0
    }

    /// Shell (`e`) makes the window's terminal with the embedded command —
    /// none made, it says so and holds nothing; Shell in a Tab stays
    /// beside it, typing the shell into a tab.
    func testShellOpensTheTerminalHereAndShellInATabStays() throws {
        let (page, recorder) = page()
        let running = container("api")
        let verbs = page.verbs(for: running)
        let here = try XCTUnwrap(verbs.first { $0.title == "Shell" })
        XCTAssertEqual(here.key, "e")
        XCTAssertEqual(here.place, .button)
        XCTAssertNil(here.unavailable)
        here.perform()
        XCTAssertEqual(recorder.made, [DockerCommands.embeddedShell(in: running)])
        XCTAssertTrue(recorder.ran.isEmpty, "no tab typed")
        XCTAssertEqual(recorder.alerts, ["Shell: " + DockerPageModel.noTerminal])
        XCTAssertTrue(page.terminals.shells.isEmpty)
        XCTAssertEqual(recorder.pageOpened, 0, "nothing to show")

        let tab = try XCTUnwrap(verbs.first { $0.title == "Shell in a Tab" })
        XCTAssertNil(tab.key, "e is the Terminal tab's")
        tab.perform()
        XCTAssertEqual(recorder.ran, [DockerCommands.shell(in: running)])
    }

    /// A stopped container's Shell is greyed with why, and `e` says it.
    func testAStoppedContainerHasNoShell() throws {
        let (page, recorder) = page()
        let stopped = container("old", state: "exited")
        let here = try XCTUnwrap(page.verbs(for: stopped).first { $0.title == "Shell" })
        XCTAssertEqual(here.unavailable, "It isn't running.")
        page.openShellHere(stopped)
        XCTAssertTrue(recorder.made.isEmpty)
        XCTAssertEqual(recorder.alerts, ["Shell: It isn't running."])
    }

    /// Closing or moving a container with no shell open does nothing.
    func testNoShellNothingToCloseOrMove() {
        let (page, recorder) = page()
        page.closeShell("nobody")
        page.moveShellToTab("nobody")
        XCTAssertTrue(recorder.asked.isEmpty)
        XCTAssertTrue(page.terminals.shells.isEmpty)
    }
}
