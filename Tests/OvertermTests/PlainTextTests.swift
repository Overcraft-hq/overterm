import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore

/// `PlainText` answers as Foundation does (10.4): its native last path
/// component, its byte search and replacement against `NSString`'s own, on
/// fixed cases and on random text of slashes, combining marks, carriage
/// returns, non-ASCII and NULs. Then what the census reads through it: a
/// role listening, an agent's argv, a secret's name.
final class PlainTextTests: XCTestCase {
    private static let pieces = [
        "a", "B", "/", ".", "~", " ", "-", "_", "é", "e\u{301}", "\u{301}", "\u{2215}", "\u{FEFF}", "\0", "\\", ":", "\r", "\n", "\r\n", "K",
        "\u{212A}", "mcp", "MCP", "pass", "PASS", "node", "claude", "--", "=", "ß", "İ",
    ]

    private func random(_ count: ClosedRange<Int>, _ generator: inout some RandomNumberGenerator) -> String {
        (0..<Int.random(in: count, using: &generator)).map { _ in Self.pieces.randomElement(using: &generator)! }.joined()
    }

    func testLastPathComponentIsNSStrings() {
        let fixed = [
            "", "/", "//", "///", "a", "a/", "a//", "/a", "/a/", "a/b", "a//b", "/tmp/scratch.tiff", "/tmp/lock/", "~", "~/a", ".", "..", "a/.",
            "/usr/bin/node", "node", "/\u{301}", "a/\u{301}b", "é/", "/opt/homebrew/bin/codex",
        ]
        for path in fixed { XCTAssertEqual(PlainText.lastPathComponent(path), (path as NSString).lastPathComponent, path.debugDescription) }
        var generator = SystemRandomNumberGenerator()
        for _ in 0..<20_000 {
            let path = random(0...10, &generator)
            XCTAssertEqual(PlainText.lastPathComponent(path), (path as NSString).lastPathComponent, path.debugDescription)
        }
    }

    func testContainsIsFoundations() {
        let needles = ["mcp", "Virtualization", "PASS", "passphrase", "@modelcontextprotocol/", "a", "e", "/", "K", "\n", "é", ""]
        let fixed = ["", "mcp", "xmcpx", "mc", "mcp\u{301}", "Virtualizatioń", "Virtualization", "PASSWORD", "\r\na", "\u{212A}", "e\u{301}"]
        for text in fixed {
            for needle in needles { XCTAssertEqual(PlainText.contains(text, needle), text.contains(needle), "\(text.debugDescription) \(needle.debugDescription)") }
        }
        var generator = SystemRandomNumberGenerator()
        for _ in 0..<20_000 {
            let text = random(0...8, &generator)
            let needle = random(0...2, &generator)
            XCTAssertEqual(PlainText.contains(text, needle), text.contains(needle), "\(text.debugDescription) \(needle.debugDescription)")
        }
    }

    func testReplacingIsFoundations() {
        var generator = SystemRandomNumberGenerator()
        for _ in 0..<10_000 {
            let text = random(0...8, &generator)
            XCTAssertEqual(PlainText.replacing("-", with: "_", in: text), text.replacingOccurrences(of: "-", with: "_"), text.debugDescription)
        }
        XCTAssertEqual(PlainText.replacing("-", with: "_", in: "--db-password"), "__db_password")
        XCTAssertEqual(PlainText.replacing("-", with: "_", in: "-\u{301}x-"), "-\u{301}x-".replacingOccurrences(of: "-", with: "_"))
    }

    /// The role listening on TCP is read from the one not listening.
    func testListeningRoleIsTheOneReadListening() {
        let names = ["node", "zsh", "bash", "cargo", "npm", "python3", "acme-mcp-server", "swift-build", "go", "fake-cc", "Mcp"]
        let commands: [String?] = [
            nil, "", "node server.js", "zsh -c ls", "bash -lc 'make'", "npm test", "npm run test", "npx @playwright/mcp", "go test ./...",
            "python3 -m pytest", "swift build", "cargo build", "node /x/@modelcontextprotocol/server-fs", "fake-cc -c a.c", "sh -ic x",
        ]
        for name in names {
            for command in commands {
                XCTAssertEqual(
                    ProcessRole.of(name: name, command: command, listensTCP: false).listening, ProcessRole.of(name: name, command: command, listensTCP: true),
                    "\(name) \(command ?? "nil")")
            }
        }
    }

    /// An argv's agent as the words split whole would say it.
    func testAgentOfArgumentsSplitsAsFarAsItReads() {
        func whole(_ arguments: [String]) -> Agent? {
            let words = arguments.flatMap { $0.split(separator: " ").map(String.init) }
            guard let first = words.first else { return nil }
            let base = (first as NSString).lastPathComponent
            if let agent = Agent(rawValue: base) { return agent }
            guard Agent.interpreters.contains(base) || base.hasPrefix("node") else { return nil }
            guard let script = words.dropFirst().first(where: { !$0.hasPrefix("-") }) else { return nil }
            return Agent.of(script: script)
        }
        let cases: [[String]] = [
            [], [""], ["  "], ["claude"], ["/opt/homebrew/bin/codex", "--x"], ["node /opt/homebrew/bin/gemini"], ["node", "--max-old-space-size=1", "  ", "x/@google/gemini-cli/bundle/gemini.js"],
            ["  node   -a  -b   /x/claude.js"], ["node", "-a"], ["bun", "", " ", "/y/@openai/codex/bin.js"], ["nodejs", "pi"], ["fake-cc -c a.c"], ["deno -A"],
            ["node\u{301} claude"], [" \u{301}node claude"], ["node", "-x \u{301}y"],
        ]
        for arguments in cases { XCTAssertEqual(Agent.of(arguments: arguments), whole(arguments), "\(arguments)") }
        var generator = SystemRandomNumberGenerator()
        for _ in 0..<5_000 {
            let arguments = (0..<Int.random(in: 0...3, using: &generator)).map { _ in random(0...5, &generator) }
            XCTAssertEqual(Agent.of(arguments: arguments), whole(arguments), "\(arguments)")
        }
    }

    /// A name's secrecy, a flag's, as the Foundation reads said them.
    func testSecretNamesReadAsBefore() {
        XCTAssertTrue(Secrets.isSecret("GITHUB_TOKEN"))
        XCTAssertTrue(Secrets.isSecret("db-password"))
        XCTAssertFalse(Secrets.isSecret("PWD"))
        XCTAssertFalse(Secrets.isSecret("BYPASS_CACHE"))
        XCTAssertTrue(Secrets.isSecretFlag("db-password"))
        XCTAssertTrue(Secrets.isSecretFlag("requirepass"))
        XCTAssertTrue(Secrets.isSecretFlag("key-passphrase"))
        XCTAssertFalse(Secrets.isSecretFlag("c"))
        XCTAssertFalse(Secrets.isSecretFlag("output"))
        XCTAssertEqual(Secrets.maskArguments(["/usr/bin/mysql", "-phunter2", "db"]).first, "/usr/bin/mysql")
        XCTAssertNotEqual(Secrets.maskArguments(["/usr/bin/mysql", "-phunter2", "db"])[1], "-phunter2")
        XCTAssertNotEqual(Secrets.maskArguments(["mongosh", "-p", "hunter2"])[2], "hunter2")
        XCTAssertEqual(Secrets.maskArguments(["fake-cc", "-c", "a.c", "-o", "a.o"]), ["fake-cc", "-c", "a.c", "-o", "a.o"])
    }
}
