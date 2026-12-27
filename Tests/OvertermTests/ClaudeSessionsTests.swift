import SQLite3
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

final class ClaudeSessionsTests: XCTestCase {
    func testResumeCommandOnlyForARealSessionID() {
        XCTAssertEqual(Agent.claudeResume(session: "8f2c1e0a-1b2c-4d3e-9f00-aa11bb22cc33"), "claude --resume 8f2c1e0a-1b2c-4d3e-9f00-aa11bb22cc33")
        XCTAssertNil(Agent.claudeResume(session: "x; rm -rf ~"), "typed into a shell: nothing but a UUID")
        XCTAssertNil(Agent.claudeResume(session: ""))
    }

    private func session(_ id: String, _ directory: String) -> AgentSession {
        AgentSession(ClaudeSession(id: id, file: URL(fileURLWithPath: "/tmp/\(id).jsonl"), directory: directory, updated: Date(), activity: ClaudeActivity()))
    }

    func testARunningClaudeIsItsResumedSessionElseTheNewestThere() {
        let tabA = UUID(), tabB = UUID()
        let sessions = [session("aa", "/r"), session("bb", "/r"), session("cc", "/wt")]  // newest first
        let running = SessionsModel.running(
            sessions,
            [
                .init(tab: tabA, directory: "/r", resumes: "bb"),
                .init(tab: tabB, directory: "/wt", resumes: nil),
            ])
        XCTAssertEqual(running, ["bb": tabA, "cc": tabB])
        let unknown = SessionsModel.running(sessions, [.init(tab: tabA, directory: "/r", resumes: nil)])
        XCTAssertEqual(unknown, ["aa": tabA], "without --resume: the newest in its directory")
    }
}

/// Claude Code's conversations listed from their transcripts.
final class ClaudeSessionsListTests: XCTestCase {
    private var projects: URL!

    override func setUpWithError() throws {
        projects = FileManager.default.temporaryDirectory.appendingPathComponent("ot-claude-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: projects, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: projects) }

    private func line(_ object: [String: Any]) throws -> Data {
        try JSONSerialization.data(withJSONObject: object, options: .withoutEscapingSlashes) + [0x0A]
    }

    private func transcript(_ id: String, startedIn folder: String, _ lines: [[String: Any]]) throws {
        let project = projects.appendingPathComponent(ClaudeUsageReader.projectFolder(for: folder), isDirectory: true)
        try FileManager.default.createDirectory(at: project, withIntermediateDirectories: true)
        try lines.reduce(into: Data()) { $0 += try line($1) }.write(to: project.appendingPathComponent("\(id).jsonl"))
    }

    private func asked(_ text: String, in folder: String) -> [String: Any] {
        ["type": "user", "cwd": folder, "message": ["role": "user", "content": text]]
    }

    /// `--resume` finds a conversation only from the folder it began in.
    func testAConversationIsOfTheFolderItBeganInWhereverTheAgentWent() throws {
        try transcript("aa", startedIn: "/work/acme", [asked("fix the api", in: "/work/acme"), asked("and its test", in: "/work/acme/api/tests")])
        try transcript("bb", startedIn: "/work/acme/api", [asked("another", in: "/work/acme/api"), asked("went up", in: "/work/acme")])
        let listed = ClaudeSessions.list(in: ["/work/acme"], projects: projects)
        XCTAssertEqual(Dictionary(uniqueKeysWithValues: listed.map { ($0.id, $0.directory) }), ["aa": "/work/acme", "bb": "/work/acme/api"])
        XCTAssertEqual(listed.first { $0.id == "aa" }?.activity.lastPrompt, "and its test")
        XCTAssertEqual(ClaudeSessions.list(in: ["/work/acme/api"], projects: projects).map(\.id), ["bb"], "aa only went there")
    }

    /// A tool's answer longer than what is read of a transcript's end.
    func testAConversationWhoseEndIsOneLongAnswerIsListed() throws {
        let answer: [String: Any] = [
            "type": "user", "cwd": "/work/acme",
            "message": ["role": "user", "content": [["type": "tool_result", "content": String(repeating: "x", count: ClaudeSessions.tail * 3)]]],
        ]
        try transcript("cc", startedIn: "/work/acme", [asked("read the log", in: "/work/acme"), answer])
        let listed = ClaudeSessions.list(in: ["/work/acme"], projects: projects)
        XCTAssertEqual(listed.map(\.id), ["cc"])
        XCTAssertEqual(listed.first?.activity.lastPrompt, "read the log")
        XCTAssertEqual(listed.first?.directory, "/work/acme")
    }

    /// A first line longer than the first look at the beginning: an image in the prompt.
    func testWhereItBeganIsFoundBehindALongFirstLine() throws {
        var first = asked("look", in: "/work/acme")
        first["image"] = String(repeating: "x", count: ClaudeSessions.heads[0] * 2)
        try transcript("dd", startedIn: "/work/acme", [first, asked("on", in: "/work/acme/web")])
        XCTAssertEqual(ClaudeSessions.list(in: ["/work/acme"], projects: projects).map(\.directory), ["/work/acme"])
    }
}

/// opencode's sessions in the Sessions panel: read from its own database,
/// read-only, picked back up with `opencode --session <id>`.
final class OpencodeSessionsTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-opencode-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: folder) }

    /// A database with opencode 1.x's tables, as far as the list reads them.
    private func database(_ statements: [String]) throws -> URL {
        let file = folder.appendingPathComponent("opencode.db")
        var db: OpaquePointer?
        XCTAssertEqual(sqlite3_open(file.path, &db), SQLITE_OK)
        defer { sqlite3_close(db) }
        let schema = [
            "CREATE TABLE session (id text PRIMARY KEY, project_id text NOT NULL, parent_id text, slug text NOT NULL, directory text NOT NULL, title text NOT NULL, version text NOT NULL, time_created integer NOT NULL, time_updated integer NOT NULL, time_archived integer)",
            "CREATE TABLE message (id text PRIMARY KEY, session_id text NOT NULL, time_created integer NOT NULL, time_updated integer NOT NULL, data text NOT NULL)",
            "CREATE TABLE part (id text PRIMARY KEY, message_id text NOT NULL, session_id text NOT NULL, time_created integer NOT NULL, time_updated integer NOT NULL, data text NOT NULL)",
        ]
        for sql in schema + statements { XCTAssertEqual(sqlite3_exec(db, sql, nil, nil, nil), SQLITE_OK, sql) }
        return file
    }

    private func session(_ id: String, _ directory: String, _ title: String, updated: Int, parent: String? = nil, archived: Bool = false) -> String {
        "INSERT INTO session VALUES ('\(id)', 'p', \(parent.map { "'\($0)'" } ?? "NULL"), 's', '\(directory)', '\(title)', '1', 0, \(updated), \(archived ? "1" : "NULL"))"
    }

    private func typed(_ session: String, _ text: String, at time: Int) -> [String] {
        [
            "INSERT INTO message VALUES ('m\(time)', '\(session)', \(time), \(time), '{\"role\":\"user\"}')",
            "INSERT INTO part VALUES ('p\(time)', 'm\(time)', '\(session)', \(time), \(time), '{\"type\":\"text\",\"text\":\"\(text)\"}')",
        ]
    }

    func testItsSessionsInTheCheckoutNewestFirst() throws {
        let db = try database(
            [
                session("ses_aaa1", "/work/acme", "Fix the login", updated: 3_000),
                session("ses_bbb2", "/work/acme/api", "New session - 2026-11-27T10:00:00.000Z", updated: 5_000),
                session("ses_ccc3", "/work/other", "Elsewhere", updated: 9_000),
                session("ses_ddd4", "/work/acme", "A subagent", updated: 8_000, parent: "ses_aaa1"),
                session("ses_eee5", "/work/acme", "Archived", updated: 7_000, archived: true),
                session("ses_fff6", "/work/acme-other", "A look-alike", updated: 6_000),
            ] + typed("ses_bbb2", "first", at: 4_100) + typed("ses_bbb2", "add the test", at: 4_900))
        let listed = OpencodeSessions.list(in: ["/work/acme"], database: db)
        XCTAssertEqual(listed.map(\.id), ["ses_bbb2", "ses_aaa1"], "below the checkout, top-level, not archived, newest first")
        XCTAssertEqual(listed.first?.agent, .opencode)
        XCTAssertNil(listed.first?.title, "opencode's placeholder isn't a title")
        XCTAssertEqual(listed.first?.lastPrompt, "add the test", "the newest thing typed")
        XCTAssertEqual(listed.first?.updated, Date(timeIntervalSince1970: 5))
        XCTAssertEqual(listed.last?.title, "Fix the login")
        XCTAssertNil(listed.first?.file)
    }

    /// opencode 2 keeps them in tables of its own, beside the first one's as they were when it took them over.
    func testOpencode2sSessions() throws {
        let schema = [
            "CREATE TABLE session_v2 (id text PRIMARY KEY, parent_id text, directory text NOT NULL, title text NOT NULL, time_updated integer NOT NULL, time_archived integer)",
            "CREATE TABLE session_message (id text PRIMARY KEY, session_id text NOT NULL, type text NOT NULL, seq integer NOT NULL, data text NOT NULL)",
        ]
        let db = try database(
            [session("ses_old1", "/work/acme", "As it was", updated: 1_000)] + schema + [
                "INSERT INTO session_v2 VALUES ('ses_old1', NULL, '/work/acme', 'Taken over', 2000, NULL)",
                "INSERT INTO session_v2 VALUES ('ses_new2', NULL, '/work/acme/api', '', 5000, NULL)",
                "INSERT INTO session_v2 VALUES ('ses_sub3', 'ses_new2', '/work/acme', 'A subagent', 6000, NULL)",
                "INSERT INTO session_v2 VALUES ('ses_gone', NULL, '/work/acme', 'Archived', 7000, 1)",
                "INSERT INTO session_message VALUES ('m1', 'ses_new2', 'user', 1, '{\"text\":\"first\"}')",
                "INSERT INTO session_message VALUES ('m2', 'ses_new2', 'user', 2, '{\"text\":\"add the test\"}')",
                "INSERT INTO session_message VALUES ('m3', 'ses_new2', 'assistant', 3, '{\"text\":\"done\"}')",
            ])
        let listed = OpencodeSessions.list(in: ["/work/acme"], database: db)
        XCTAssertEqual(listed.map(\.id), ["ses_new2", "ses_old1"])
        XCTAssertEqual(listed.map(\.lastPrompt), ["add the test", nil])
        XCTAssertEqual(listed.map(\.title), [nil, "Taken over"])
    }

    func testWhatWasTypedNotWhatOpencodeAddedAndNoEmptyOnes() throws {
        let db = try database(
            [
                session("ses_typed", "/w", "New session - x", updated: 2_000),
                session("ses_empty", "/w", "New session - y", updated: 3_000),
                "INSERT INTO message VALUES ('m1', 'ses_typed', 1000, 1000, '{\"role\":\"user\"}')",
                "INSERT INTO part VALUES ('p1', 'm1', 'ses_typed', 1000, 1000, '{\"type\":\"text\",\"text\":\"read @main.go\"}')",
                "INSERT INTO part VALUES ('p2', 'm1', 'ses_typed', 1001, 1001, '{\"type\":\"text\",\"synthetic\":true,\"text\":\"Called the Read tool\"}')",
            ])
        let listed = OpencodeSessions.list(in: ["/w"], database: db)
        XCTAssertEqual(listed.map(\.id), ["ses_typed"], "nothing typed and no title: not a conversation to go back to")
        XCTAssertEqual(listed.first?.lastPrompt, "read @main.go", "opencode's synthetic part isn't what was typed")
    }

    func testARunningOpencodesSessionIsReadOffItsArgv() {
        XCTAssertEqual(ProcessArguments.opencodeSession(in: ["opencode", "--session", "ses_abc123"]), "ses_abc123")
        XCTAssertEqual(ProcessArguments.opencodeSession(in: ["/bin/opencode", "-m", "x", "-s", "ses_abc123"]), "ses_abc123")
        XCTAssertEqual(ProcessArguments.opencodeSession(in: ["opencode", "--session=ses_abc123"]), "ses_abc123")
        XCTAssertNil(ProcessArguments.opencodeSession(in: ["opencode", "--session", "x; rm"]))
        XCTAssertNil(ProcessArguments.opencodeSession(in: ["opencode", "--continue"]))
    }

    func testAnUnreadableDatabaseListsNothing() throws {
        let file = folder.appendingPathComponent("opencode.db")
        try Data("not a database".utf8).write(to: file)
        XCTAssertTrue(OpencodeSessions.list(in: ["/work"], database: file).isEmpty)
        XCTAssertTrue(OpencodeSessions.list(in: ["/work"], database: folder.appendingPathComponent("missing.db")).isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.appendingPathComponent("missing.db").path), "read-only: never created")
    }

    func testResumedWithItsOwnFlagAndOnlyARealID() {
        let launch = AgentLaunch(arguments: "-m anthropic/claude-sonnet-4-5")
        let session = AgentSession(agent: .opencode, id: "ses_f47979f00ffexnNN51IyzFMSTG", directory: "/w", updated: Date(), title: nil, lastPrompt: nil, file: nil)
        XCTAssertEqual(session.resumeCommand(launch), "opencode --session ses_f47979f00ffexnNN51IyzFMSTG -m anthropic/claude-sonnet-4-5")
        let bad = AgentSession(agent: .opencode, id: "ses_x; rm -rf ~", directory: "/w", updated: Date(), title: nil, lastPrompt: nil, file: nil)
        XCTAssertNil(bad.resumeCommand(launch), "typed into a shell: ses_ and letters and digits only")
    }

    func testARunningOpencodeIsItsNewestSessionThere() {
        let tab = UUID()
        let sessions = [
            AgentSession(agent: .opencode, id: "ses_new1", directory: "/r", updated: Date(), title: nil, lastPrompt: nil, file: nil),
            AgentSession(agent: .claude, id: "aa", directory: "/r", updated: Date(), title: nil, lastPrompt: nil, file: nil),
        ]
        let running = SessionsModel.running(sessions, [.init(tab: tab, directory: "/r", resumes: nil, agent: .opencode)])
        XCTAssertEqual(running, ["ses_new1": tab], "its own agent's, not the Claude session beside it")
    }
}
