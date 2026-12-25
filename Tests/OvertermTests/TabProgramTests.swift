import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// The program a tab's tile shows (`TabProgram`, `TabTile`).
final class TabProgramTests: XCTestCase {
    private func name(_ command: String) -> String? { TabProgram.of(command: command)?.name }

    func testCommonPrograms() {
        for (command, expected) in [
            ("nvim src/main.swift", "Vim"), ("pnpm dev", "Node"), ("python3.12 app.py", "Python"), ("go run .", "Go"), ("cargo build", "Rust"),
            ("make app", "Build"), ("psql -h db shop", "Database"), ("ssh box", "Remote"), ("htop", "Monitor"), ("/usr/bin/vim x", "Vim"),
        ] {
            XCTAssertEqual(name(command), expected, command)
        }
        for command in ["ls -la", "~/src/app", "Making tests pass", "", "claude --continue"] { XCTAssertNil(name(command), command) }
    }

    func testBehindWrappersAndInChains() {
        XCTAssertEqual(name("sudo htop"), "Monitor")
        XCTAssertEqual(name("NODE_ENV=production node server.js"), "Node")
        XCTAssertEqual(name("cd web && pnpm dev"), "Node")
    }

    func testTestRuns() {
        for command in ["pytest -x", "npm test", "npm run test:unit", "cargo test", "go test ./...", "make test", "python -m pytest", "npx vitest"] {
            XCTAssertEqual(name(command), "Tests", command)
        }
        XCTAssertEqual(name("go build ./test"), "Go")
        XCTAssertEqual(name("node test.js"), "Node")
    }

    func testEverySymbolExists() {
        for program in TabProgram.all {
            switch program.glyph {
            case .symbol(let symbol): XCTAssertNotNil(NSImage(systemSymbolName: symbol, accessibilityDescription: nil), symbol)
            case .letters(let letters): XCTAssertEqual(letters.count, 2, program.name)
            }
        }
    }

    func testWhatAPaneIsComesFirst() {
        let vim = TabProgram.of(command: "vim")
        XCTAssertEqual(TabTile.of(agent: .claude, program: vim, kind: .shell)?.name, "Claude")
        XCTAssertEqual(TabTile.of(agent: nil, program: vim, kind: .container)?.name, "Container")
        XCTAssertEqual(TabTile.of(agent: nil, program: TabProgram.of(command: "pnpm dev"), kind: .server)?.name, "Node")
        XCTAssertEqual(TabTile.of(agent: nil, program: nil, kind: .server)?.name, "Server")
        XCTAssertNil(TabTile.of(agent: nil, program: nil, kind: .shell))
    }

    func testTheStack() {
        let vim = TabProgram.of(command: "vim").map { TabTile($0) }
        let node = TabProgram.of(command: "node").map { TabTile($0) }
        XCTAssertEqual(TabTile.stack([nil, nil]).map(\.name), ["Shell"])
        XCTAssertEqual(TabTile.stack([nil, vim]).map(\.name), ["Vim"], "an idle shell says nothing beside a program")
        XCTAssertEqual(TabTile.stack([vim, vim, node]).map(\.name), ["Vim", "Node"], "each once")
        XCTAssertEqual(TabTile.stack([vim, node, TabTile(.server)]).count, 2)
    }

    @MainActor func testACommandReachesTheTileOnlyOnceItLasts() async throws {
        let pane = TerminalView()
        let tab = Tab(terminal: pane)
        tab.noteCommand("git status", in: pane)
        tab.noteCommand(nil, in: pane)
        tab.noteCommand("vim x", in: pane)
        XCTAssertNil(tab.program(of: pane))
        try await Task.sleep(nanoseconds: UInt64((Tab.programDelay + 0.3) * 1_000_000_000))
        XCTAssertEqual(tab.program(of: pane)?.name, "Vim")
        tab.noteCommand(nil, in: pane)
        XCTAssertNil(tab.program(of: pane))
        XCTAssertEqual(tab.tiles.map(\.name), ["Shell"])
    }
}
