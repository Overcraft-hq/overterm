import XCTest

@testable import Overterm
@testable import OvertermCore

/// Quit When Agents Finish (docs/design/keepalive/design.md, 3).
@MainActor
final class QuitWhenDoneTests: XCTestCase {
    private let api = QuitWhenDone.Agent(id: UUID(), name: "Claude", tab: "api")
    private let web = QuitWhenDone.Agent(id: UUID(), name: "Codex", tab: "web")
    private let docs = QuitWhenDone.Agent(id: UUID(), name: "opencode", tab: "docs")

    func testATurnIsWaitedForAndAQuestionHolds() {
        XCTAssertEqual(QuitWhenDone.state(.init(turns: [api, web]), quietSince: nil, now: 10), .waiting([api, web]))
        XCTAssertEqual(QuitWhenDone.state(.init(turns: [web], asking: [api]), quietSince: nil, now: 10), .waiting([web]))
        XCTAssertEqual(QuitWhenDone.state(.init(asking: [api]), quietSince: nil, now: 10), .held(by: api))
    }

    func testItSettlesThenGoes() {
        XCTAssertEqual(QuitWhenDone.state(.init(), quietSince: 10, now: 10), .settling(until: 15))
        XCTAssertEqual(QuitWhenDone.state(.init(), quietSince: 10, now: 14.9), .settling(until: 15))
        XCTAssertEqual(QuitWhenDone.state(.init(silent: [docs]), quietSince: 10, now: 15), .go, "one that says nothing isn't waited for")
    }

    func testTheChipsWords() {
        XCTAssertEqual(QuitWhenDone.chip(.waiting([api, web]), purpose: .quit, now: 0), "Quits when 2 agents finish")
        XCTAssertEqual(QuitWhenDone.chip(.waiting([api]), purpose: .relaunch, now: 0), "Relaunches when 1 agent finishes")
        XCTAssertEqual(QuitWhenDone.chip(.held(by: api), purpose: .quit, now: 0), "Waiting: Claude in “api” needs you")
        XCTAssertEqual(QuitWhenDone.chip(.settling(until: 15), purpose: .quit, now: 10.4), "Quitting in 5 s")
        XCTAssertEqual(QuitWhenDone.chip(.settling(until: 15), purpose: .quit, now: 14.99), "Quitting in 1 s")
    }

    func testTheQuestionOnlyWhileATurnRuns() {
        XCTAssertNil(QuitWhenDone.question(.init(asking: [api], silent: [docs]), queued: 3))
        let said = QuitWhenDone.question(.init(turns: [api, web], silent: [docs]), queued: 2) ?? ""
        XCTAssertTrue(said.contains("Claude in “api” and Codex in “web” are in the middle of a turn"), said)
        XCTAssertTrue(said.contains("opencode in “docs” doesn't say when it works, so it isn't waited for."), said)
        XCTAssertTrue(said.contains("The 2 queued prompts aren't sent"), said)
        XCTAssertEqual(QuitWhenDone.listed([api, web, docs, api, web]), "Claude in “api”, Codex in “web”, opencode in “docs” and 2 more")
    }

    func testOnlyWhatIsNewAsksAgain() {
        let answered = QuitWhenDone.Answered(unsaved: ["a.txt": 3, "b.txt": 1])
        XCTAssertEqual(answered.newlyUnsaved(["a.txt": 3]), [])
        XCTAssertEqual(answered.newlyUnsaved(["a.txt": 4, "b.txt": 1, "c.txt": 1]), ["a.txt", "c.txt"])
    }

    func testALogOutIsNeverHeld() {
        for code in ["logo", "rlgo", "rrst", "rest", "rsdn", "shut"] { XCTAssertTrue(QuitWhenDone.isLogOut(reason: QuitWhenDone.code(code)), code) }
        XCTAssertFalse(QuitWhenDone.isLogOut(reason: nil))
        XCTAssertFalse(QuitWhenDone.isLogOut(reason: QuitWhenDone.code("quia")))
    }

    // MARK: The wait

    private var now: TimeInterval = 100
    private var facts = QuitWhenDone.Facts()
    private var ended: [QuitWhenDone.Purpose] = []

    private func made() -> QuitWait {
        let wait = QuitWait()
        wait.clock = { [unowned self] in self.now }
        wait.read = { [unowned self] in self.facts }
        wait.finish = { [unowned self, unowned wait] purpose in
            XCTAssertTrue(wait.isEnding)
            self.ended.append(purpose)
        }
        return wait
    }

    func testTheWaitEndsOnceFiveSecondsAreQuiet() {
        facts = .init(turns: [api])
        let wait = made()
        wait.arm(.relaunch)
        XCTAssertEqual(wait.state, .waiting([api]))
        now += 3600
        wait.tick()
        XCTAssertEqual(wait.state, .waiting([api]), "no time limit")
        facts = .init()
        wait.tick()
        now += 4
        wait.tick()
        XCTAssertTrue(ended.isEmpty)
        // A turn begun meanwhile is waited for, and the count starts over.
        facts = .init(turns: [web])
        wait.tick()
        facts = .init()
        now += 2
        wait.tick()
        now += 4
        wait.tick()
        XCTAssertTrue(ended.isEmpty)
        now += 1
        wait.tick()
        XCTAssertEqual(ended, [.relaunch])
        XCTAssertFalse(wait.isArmed, "a quit the person stopped puts the wait away")
    }

    func testCancelAndAnOpenQuestionStopTheEnd() {
        let wait = made()
        var changes = 0
        wait.onChange = { changes += 1 }
        wait.arm(.quit)
        now += 10
        wait.isBlocked = { true }
        wait.tick()
        XCTAssertTrue(ended.isEmpty)
        wait.cancel()
        wait.isBlocked = { false }
        wait.tick()
        XCTAssertTrue(ended.isEmpty)
        XCTAssertEqual(changes, 2)
        XCTAssertNil(wait.state)
    }

    // MARK: Relaunching

    /// The helper opens the app only once the process it was given is gone.
    func testTheRelauncherWaitsForTheProcess() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("relaunch-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let opener = folder.appendingPathComponent("open")
        let opened = folder.appendingPathComponent("opened")
        try "#!/bin/sh\necho \"$1\" > \"\(opened.path)\"\n".write(to: opener, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: opener.path)
        let old = Process()
        old.executableURL = URL(fileURLWithPath: "/bin/sleep")
        old.arguments = ["30"]
        try old.run()
        let helper = Process()
        helper.executableURL = URL(fileURLWithPath: "/bin/sh")
        helper.arguments = Relauncher.arguments(pid: old.processIdentifier, app: "/Some App.app", opener: opener.path)
        try helper.run()
        Thread.sleep(forTimeInterval: 0.8)
        XCTAssertFalse(FileManager.default.fileExists(atPath: opened.path), "the old one still runs")
        old.terminate()
        old.waitUntilExit()
        helper.waitUntilExit()
        XCTAssertEqual(try String(contentsOf: opened, encoding: .utf8), "/Some App.app\n")
    }
}
