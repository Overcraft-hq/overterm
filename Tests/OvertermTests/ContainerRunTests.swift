import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// Run in It (DOCK-N6): a short look inside a running container, the
/// line through `sh -c`, what wants a terminal sent to a tab.
final class ContainerRunTests: XCTestCase {
    func testALineRunsThroughSh() {
        XCTAssertEqual(ContainerRunLine.command("  env | grep PORT "), ["sh", "-c", "env | grep PORT"])
        XCTAssertNil(ContainerRunLine.command("   "))
    }

    func testWhatWantsATerminal() {
        for line in [
            "vim /app/config.yml", "top", "less /var/log/x", "bash", "sh -i", "psql -U app", "redis-cli", "python3", "tail -f /var/log/app.log",
            "FOO=1 htop", "/usr/bin/vi x",
        ] {
            XCTAssertNotNil(ContainerRunLine.needsTerminal(line), line)
        }
        for line in [
            "ls /app", "env | grep X", "bash -c 'echo hi'", "bash script.sh", "psql -U app -c 'select 1'", "python3 -c 'print(1)'",
            "tail -n 50 /var/log/app.log", "python3 manage.py check", "redis-cli GET k", "cat /etc/os-release", "mysql --execute=show\\ tables",
        ] {
            XCTAssertNil(ContainerRunLine.needsTerminal(line), line)
        }
    }

    func testTheHistoryIsNewestFirstOnceAndCapped() {
        var history: [String] = []
        history = ContainerRunLine.remembered("ls", in: history)
        history = ContainerRunLine.remembered("env", in: history)
        history = ContainerRunLine.remembered(" ls ", in: history)
        XCTAssertEqual(history, ["ls", "env"])
        for number in 0..<50 { history = ContainerRunLine.remembered("echo \(number)", in: history) }
        XCTAssertEqual(history.count, ContainerRunLine.historyLimit)
        XCTAssertEqual(history.first, "echo 49")
    }

    func testWhatTheFieldShows() {
        var result = DockerEngine.ExecResult(stdout: "a\nb", stderr: "warn", exitCode: 2)
        XCTAssertEqual(ContainerRunLine.shown(result).status, "exit 2")
        XCTAssertEqual(ContainerRunLine.shown(result).output, "a\nb\nwarn")
        result = DockerEngine.ExecResult(stdout: "", stderr: "", exitCode: 0, cut: "past 256 KB")
        XCTAssertEqual(ContainerRunLine.shown(result).status, "done — past 256 KB")
        XCTAssertEqual(ContainerRunLine.shown(result).output, "(no output)")
    }

    func testATabRunsTheLineInTheContainer() {
        let container = ContainerSummary(Id: "id", Names: ["/web-1"], Image: "x", Created: 1, Labels: [:], State: "running", Status: "Up")
        XCTAssertEqual(DockerCommands.exec("ls /app", in: container), "docker exec -it web-1 sh -c 'ls /app'")
    }

    /// A line asked about on one engine is run only on that one.
    func testALineRunsOnlyOnTheEngineItWasAskedAbout() {
        let a = DockerEndpoint(address: .unix("/a.sock"), source: "default")
        let b = DockerEndpoint(address: .unix("/b.sock"), context: "prod", source: "context prod")
        let local = DockerEngineGuard(engineClass: .local, name: "a", scope: "a")
        XCTAssertNil(ContainerRunLine.engineChanged(asked: a, local, now: a, local))
        XCTAssertNotNil(ContainerRunLine.engineChanged(asked: a, local, now: b, local))
        XCTAssertNotNil(ContainerRunLine.engineChanged(asked: a, local, now: nil, nil))
        var production = local
        production.engineClass = .production
        XCTAssertNotNil(ContainerRunLine.engineChanged(asked: a, local, now: a, production), "its settings changed")
    }
}
