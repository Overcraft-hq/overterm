import Foundation
import XCTest

@testable import Overterm

/// Codex rollout lines in its own format (codex-rs: `RolloutLine` is
/// `{"timestamp","type","payload"}`, `ResponseItem` and `EventMsg` tagged by
/// `type`, apply_patch a freeform `custom_tool_call`), written into a
/// scratch sessions folder — never ~/.codex.
struct CodexRolloutFixture {
    var id = "019a0000-1111-2222-3333-444455556666"
    var cwd = "/tmp/repo"
    var base = Date(timeIntervalSince1970: 1_800_000_000)

    func stamp(_ second: Int) -> String {
        let format = Date.ISO8601FormatStyle(includingFractionalSeconds: true)
        return base.addingTimeInterval(TimeInterval(second)).formatted(format)
    }

    private func line(_ type: String, _ payload: [String: Any], at second: Int) -> String {
        let object: [String: Any] = ["timestamp": stamp(second), "type": type, "payload": payload]
        let data = try! JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes])
        return String(decoding: data, as: UTF8.self)
    }

    func meta(at second: Int = 0) -> String {
        line("session_meta", ["id": id, "timestamp": stamp(second), "cwd": cwd, "originator": "codex_cli_rs", "cli_version": "0.63.0"], at: second)
    }

    func turnContext(cwd: String? = nil, at second: Int) -> String {
        line("turn_context", ["cwd": cwd ?? self.cwd, "approval_policy": "on-request", "model": "gpt-5-codex"], at: second)
    }

    func user(_ text: String, at second: Int) -> String {
        line("response_item", ["type": "message", "role": "user", "content": [["type": "input_text", "text": text]]], at: second)
    }

    func userEvent(_ text: String, at second: Int) -> String {
        line("event_msg", ["type": "user_message", "message": text, "images": [String]()], at: second)
    }

    func assistant(_ text: String, at second: Int) -> String {
        line("response_item", ["type": "message", "role": "assistant", "content": [["type": "output_text", "text": text]]], at: second)
    }

    func reasoning(_ text: String, at second: Int) -> String {
        line("response_item", ["type": "reasoning", "summary": [["type": "summary_text", "text": text]], "encrypted_content": "x"], at: second)
    }

    func patch(_ call: String, _ patch: String, at second: Int) -> String {
        line("response_item", ["type": "custom_tool_call", "status": "completed", "call_id": call, "name": "apply_patch", "input": patch], at: second)
    }

    func output(_ call: String, _ text: String, at second: Int) -> String {
        line("response_item", ["type": "custom_tool_call_output", "call_id": call, "output": text], at: second)
    }

    func success(_ call: String, _ files: [String], at second: Int) -> String {
        output(call, "Success. Updated the following files:\n" + files.map { "M \($0)\n" }.joined(), at: second)
    }

    /// The older shell form: `["apply_patch", patch]` with a workdir, its
    /// output the shell's JSON.
    func shellPatch(_ call: String, _ patch: String, workdir: String, at second: Int) -> String {
        let arguments = try! JSONSerialization.data(withJSONObject: ["command": ["apply_patch", patch], "workdir": workdir])
        return line(
            "response_item", ["type": "function_call", "name": "shell", "call_id": call, "arguments": String(decoding: arguments, as: UTF8.self)],
            at: second)
    }

    func shellOutput(_ call: String, _ text: String, exit: Int, at second: Int) -> String {
        let output = try! JSONSerialization.data(withJSONObject: ["output": text, "metadata": ["exit_code": exit, "duration_seconds": 0.1]])
        return line("response_item", ["type": "function_call_output", "call_id": call, "output": String(decoding: output, as: UTF8.self)], at: second)
    }

    func patchEnd(_ call: String, success: Bool, changes: [String: String], at second: Int) -> String {
        line(
            "event_msg",
            [
                "type": "patch_apply_end", "call_id": call, "turn_id": "t1", "stdout": "", "stderr": "", "success": success,
                "status": success ? "completed" : "failed",
                "changes": changes.mapValues { ["type": "update", "unified_diff": $0, "move_path": NSNull()] },
            ], at: second)
    }

    func tokenCount(at second: Int) -> String {
        line("event_msg", ["type": "token_count", "info": NSNull(), "rate_limits": NSNull()], at: second)
    }

    static func update(_ path: String, _ minus: String = "old", _ plus: String = "new") -> String {
        "*** Begin Patch\n*** Update File: \(path)\n@@\n-\(minus)\n+\(plus)\n*** End Patch\n"
    }

    /// Writes the rollout as Codex does: sessions/YYYY/MM/DD/rollout-<time>-<id>.jsonl.
    @discardableResult
    func write(_ lines: [String], to sessions: URL) throws -> URL {
        let folder = sessions.appendingPathComponent("2026/12/03")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent("rollout-2026-12-03T10-00-00-\(id).jsonl")
        try (lines.joined(separator: "\n") + "\n").write(to: file, atomically: true, encoding: .utf8)
        return file
    }
}

final class CodexEditsTests: XCTestCase {
    private let f = CodexRolloutFixture()

    private func parse(_ lines: [String]) -> [AgentEdit] {
        var parser = CodexEdits.Parser(session: "file")
        for line in lines { parser.consume(Data(line.utf8)) }
        return parser.result()
    }

    func testAnAppliedPatchIsAnEditWithWhatCodexSaidBeforeIt() {
        let edits = parse([
            f.meta(), f.turnContext(at: 1),
            f.user("<environment_context>\n  <cwd>/tmp/repo</cwd>\n</environment_context>", at: 1),
            f.user("Make b count", at: 2), f.userEvent("Make b count", at: 2),
            f.reasoning("Thinking about b", at: 3),
            f.assistant("b.txt needs a second line.", at: 4),
            f.patch("call_1", CodexRolloutFixture.update("b.txt"), at: 5),
            f.success("call_1", ["b.txt"], at: 6),
        ])
        XCTAssertEqual(edits.count, 1)
        XCTAssertEqual(edits.first?.path, "/tmp/repo/b.txt", "relative to the turn's folder")
        XCTAssertEqual(edits.first?.tool, "apply_patch")
        XCTAssertEqual(edits.first?.session, f.id)
        XCTAssertEqual(edits.first?.reason, AgentEdit.Reason(text: "b.txt needs a second line.", source: .said, agent: .codex))
        XCTAssertEqual(edits.first?.time, f.base.addingTimeInterval(6))
        XCTAssertEqual(edits.first?.hunks, [], "a patch carries no line numbers")
    }

    func testSaidNothingThePromptIsTheReasonAndNeverWhatCodexInjects() {
        let edits = parse([
            f.meta(), f.user("# AGENTS.md instructions for /tmp/repo\n\nbe terse", at: 1),
            f.user("Rename the helper", at: 2), f.userEvent("Rename the helper", at: 2),
            f.patch("c1", CodexRolloutFixture.update("/tmp/repo/a.swift"), at: 3), f.success("c1", ["/tmp/repo/a.swift"], at: 4),
        ])
        XCTAssertEqual(edits.map(\.reason), [AgentEdit.Reason(text: "Rename the helper", source: .asked, agent: .codex)])
    }

    func testAFailedOrUnansweredPatchChangedNothing() {
        let edits = parse([
            f.meta(), f.user("go", at: 1), f.assistant("Trying.", at: 2),
            f.patch("c1", CodexRolloutFixture.update("a.txt"), at: 3),
            f.output("c1", "apply_patch verification failed: Failed to find expected lines in a.txt", at: 4),
            f.patch("c2", CodexRolloutFixture.update("b.txt"), at: 5),
        ])
        XCTAssertEqual(edits, [])
    }

    func testOnePatchManyFilesAddedMovedAndDeleted() {
        let patch = """
            *** Begin Patch
            *** Add File: new.txt
            +hello
            *** Update File: old/name.txt
            *** Move to: new/name.txt
            @@
            -a
            +b
            *** Delete File: gone.txt
            *** End Patch
            """
        let edits = parse([f.meta(), f.user("tidy", at: 1), f.patch("c1", patch, at: 2), f.success("c1", ["new.txt"], at: 3)])
        XCTAssertEqual(edits.map(\.path), ["/tmp/repo/new.txt", "/tmp/repo/old/name.txt", "/tmp/repo/new/name.txt", "/tmp/repo/gone.txt"])
        XCTAssertEqual(edits.map(\.created), [true, false, true, false])
    }

    func testANewPromptStartsANewTurn() {
        let edits = parse([
            f.meta(), f.user("one", at: 1), f.assistant("First.", at: 2),
            f.patch("c1", CodexRolloutFixture.update("a.txt"), at: 3), f.success("c1", ["a.txt"], at: 4),
            f.user("two", at: 5), f.userEvent("two", at: 5),
            f.patch("c2", CodexRolloutFixture.update("a.txt"), at: 6), f.success("c2", ["a.txt"], at: 7),
        ])
        XCTAssertEqual(edits.map(\.reason?.text), ["First.", "two"])
    }

    func testTheShellFormWithItsWorkdirAndExitCode() {
        let edits = parse([
            f.meta(), f.user("fix", at: 1), f.assistant("Fixing the parser.", at: 2),
            f.shellPatch("s1", CodexRolloutFixture.update("p.swift"), workdir: "/tmp/repo/Sources", at: 3),
            f.shellOutput("s1", "Success. Updated the following files:\nM p.swift\n", exit: 0, at: 4),
            f.shellPatch("s2", CodexRolloutFixture.update("q.swift"), workdir: "/tmp/repo/Sources", at: 5),
            f.shellOutput("s2", "error: no such file", exit: 1, at: 6),
        ])
        XCTAssertEqual(edits.map(\.path), ["/tmp/repo/Sources/p.swift"])
        XCTAssertEqual(edits.first?.reason?.text, "Fixing the parser.")
    }

    func testPatchApplyEndSettlesItWithTheUnifiedDiffsHunks() {
        let edits = parse([
            f.meta(), f.user("go", at: 1), f.assistant("Edit a.", at: 2),
            f.patch("c1", CodexRolloutFixture.update("a.txt"), at: 3),
            f.patchEnd("c1", success: true, changes: ["/tmp/repo/a.txt": "@@ -3,2 +3,3 @@\n-x\n+y\n+z\n"], at: 4),
            f.success("c1", ["a.txt"], at: 5),
            f.patch("c2", CodexRolloutFixture.update("b.txt"), at: 6),
            f.patchEnd("c2", success: false, changes: [:], at: 7),
        ])
        XCTAssertEqual(edits.count, 1, "settled once; a failed one dropped")
        XCTAssertEqual(edits.first?.hunks, [AgentEdit.Hunk(oldStart: 3, oldLines: 2, newStart: 3, newLines: 3)])
    }

    func testAnOutputOfAnotherCommandIsSkippedUnparsed() {
        var parser = CodexEdits.Parser(session: "s")
        parser.consume(Data(f.meta().utf8))
        // Not valid JSON past the needle: were it parsed, nothing would change either, but it is not wanted at all.
        parser.consume(Data(f.tokenCount(at: 1).utf8))
        parser.consume(Data(#"{"timestamp":"x","type":"response_item","payload":{"type":"function_call_output","call_id":"other","output":"#.utf8))
        XCTAssertEqual(parser.result(), [])
        XCTAssertEqual(parser.cwd, "/tmp/repo")
    }

    func testPieces() {
        XCTAssertEqual(CodexEdits.files(inPatch: CodexRolloutFixture.update("a b.txt")).map(\.path), ["a b.txt"])
        XCTAssertEqual(CodexEdits.absolute("../x", in: "/r/s"), "/r/x")
        XCTAssertEqual(CodexEdits.absolute("/abs/y", in: "/r"), "/abs/y")
        XCTAssertNil(CodexEdits.typed("<environment_context>…"))
        XCTAssertEqual(CodexEdits.typed("  hi  "), "hi")
        XCTAssertEqual(CodexEdits.outputText([["type": "input_text", "text": "Success. Updated the following files:"]]), "Success. Updated the following files:")
        XCTAssertNotNil(CodexEdits.patchCall(name: "shell", input: #"{"command":["bash","-lc","apply_patch <<'EOF'\n*** Begin Patch\n*** Update File: a\n*** End Patch\nEOF"]}"#))
        XCTAssertNil(CodexEdits.patchCall(name: "shell", input: #"{"command":["cat","notes.md"]}"#))
    }

    // MARK: The reader

    func testTheReaderTakesOnlySessionsStartedInTheCheckoutAndReadsWhatIsAppended() throws {
        let sessions = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-codex-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: sessions) }
        let root = sessions.appendingPathComponent("repo").path
        var here = CodexRolloutFixture()
        here.cwd = root
        here.base = Date()
        let file = try here.write(
            [
                here.meta(), here.user("go", at: 1), here.assistant("Edit a.", at: 2), here.patch("c1", CodexRolloutFixture.update("a.txt"), at: 3),
                here.success("c1", ["a.txt"], at: 4),
            ], to: sessions)
        var elsewhere = CodexRolloutFixture()
        elsewhere.id = "019a0000-9999-2222-3333-444455556666"
        elsewhere.cwd = "/somewhere/else"
        elsewhere.base = Date()
        try elsewhere.write(
            [
                elsewhere.meta(), elsewhere.user("x", at: 1), elsewhere.patch("c1", CodexRolloutFixture.update(root + "/z.txt"), at: 2),
                elsewhere.success("c1", ["z.txt"], at: 3),
            ], to: sessions)

        let reader = CodexEditsReader(sessions: { sessions })
        let since = Date().addingTimeInterval(-60)
        XCTAssertEqual(reader.edits(in: [root], since: since).map(\.path), [root + "/a.txt"], "a session started elsewhere isn't this checkout's")

        let handle = try FileHandle(forWritingTo: file)
        try handle.seekToEnd()
        let more = [here.user("more", at: 5), here.patch("c2", CodexRolloutFixture.update("b.txt"), at: 6), here.success("c2", ["b.txt"], at: 7)]
        try handle.write(contentsOf: Data(more.map { $0 + "\n" }.joined().utf8))
        try handle.close()
        let edits = reader.edits(in: [root], since: since)
        XCTAssertEqual(edits.map(\.path), [root + "/a.txt", root + "/b.txt"])
        XCTAssertEqual(edits.map(\.reason?.text), ["Edit a.", "more"])
        XCTAssertEqual(reader.edits(in: [root], since: Date().addingTimeInterval(3600)), [], "nothing written since then")
    }

    func testACdBeforeTheShellsApplyPatchMovesItsFolder() {
        XCTAssertEqual(CodexEdits.moved("/repo", by: "cd src && apply_patch <<'EOF'"), "/repo/src")
        XCTAssertEqual(CodexEdits.moved("/repo", by: "cd \"/abs dir\" && apply_patch <<'EOF'"), "/abs dir")
        XCTAssertEqual(CodexEdits.moved("/repo", by: "apply_patch <<'EOF'"), "/repo")
        let call = CodexEdits.patchCall(
            name: "shell", input: #"{"command":["bash","-lc","cd src && apply_patch <<'EOF'\n*** Begin Patch\n*** Update File: a\n*** End Patch\nEOF"],"workdir":"/repo"}"#)
        XCTAssertEqual(call?.workdir, "/repo/src")
    }

    func testTheLimitCountsOnlyThisCheckoutsSessions() throws {
        let sessions = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-codex-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: sessions) }
        var mine = CodexRolloutFixture()
        mine.cwd = "/r/mine"
        mine.base = Date()
        try mine.write([mine.meta(), mine.user("go", at: 1), mine.patch("c1", CodexRolloutFixture.update("a"), at: 2), mine.success("c1", ["a"], at: 3)], to: sessions)
        var other = CodexRolloutFixture()
        other.id = "019a0000-7777-2222-3333-444455556666"
        other.cwd = "/r/other"
        other.base = Date()
        let newer = try other.write([other.meta(), other.user("x", at: 1)], to: sessions)
        try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(10)], ofItemAtPath: newer.path)
        let edits = CodexEditsReader(sessions: { sessions }).edits(in: ["/r/mine"], since: Date().addingTimeInterval(-60), limit: 1)
        XCTAssertEqual(edits.map(\.path), ["/r/mine/a"], "a newer session elsewhere doesn't take this one's place")
    }

    func testALineTooLongIsSkippedNotHeld() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-lines-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("a.jsonl")
        var data = Data("first\n".utf8)
        data.append(Data(repeating: 0x61, count: AppendedLines.maxLine + AppendedLines.chunkSize))
        data.append(Data("\nlast\n".utf8))
        try data.write(to: file)
        var lines: [String] = []
        let offset = AppendedLines.read(file, from: 0) { lines.append(String(decoding: $0, as: UTF8.self)) }
        XCTAssertEqual(lines, ["first", "last"])
        XCTAssertEqual(offset, UInt64(data.count))
    }

    func testTwoAgentsSayingTheSameAreTwoReasons() {
        func edit(_ agent: Agent, at second: TimeInterval) -> AgentEdit {
            AgentEdit(
                path: "/r/a.txt", tool: "t", time: Date(timeIntervalSince1970: second), session: "s", hunks: [], created: false,
                reason: .init(text: "Update the tests.", source: .said, agent: agent))
        }
        let byFile = ClaudeEdits.byFile([edit(.claude, at: 1), edit(.codex, at: 2)], root: URL(fileURLWithPath: "/r"))
        XCTAssertEqual(byFile["a.txt"]?.compactMap(\.reason?.agent), [.codex, .claude])
        let groups = ReasonGroups.groups(
            [.init(path: "a.txt", untracked: true), .init(path: "b.txt", untracked: true)],
            edits: ["a.txt": [edit(.claude, at: 1)], "b.txt": [edit(.codex, at: 2)]])
        XCTAssertEqual(groups.map { $0.reason?.agent }, [.codex, .claude])
    }
}
