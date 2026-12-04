import XCTest

@testable import Overterm
@testable import OvertermAgents
@testable import OvertermCore

/// FLOW-G7: two Claude tabs in one folder each read their own transcript.
final class ClaudeTranscriptPairingTests: XCTestCase {
    private let folder = "/work/app"
    private let a = UUID()
    private let b = UUID()
    private let older = "11111111-1111-1111-1111-111111111111"
    private let newer = "22222222-2222-2222-2222-222222222222"

    private func file(_ id: String) -> URL { URL(fileURLWithPath: "/projects/-work-app/\(id).jsonl") }

    private func pair(_ claudes: [ClaudeTranscriptPairing.Claude], written: [String]? = nil) -> [UUID: URL] {
        let written = written ?? [newer, older]
        return ClaudeTranscriptPairing.pair(
            claudes, transcripts: { _ in written.map(self.file) },
            transcript: { session, _ in written.contains(session) ? self.file(session) : nil })
    }

    func testEachKnownConversationReadsItsOwnTranscript() {
        let paired = pair([.init(tab: a, folder: folder, session: older), .init(tab: b, folder: folder, session: newer)])
        XCTAssertEqual(paired[a], file(older), "the older conversation is still a's, though b's is the folder's newest")
        XCTAssertEqual(paired[b], file(newer))
    }

    func testTheFoldersOneClaudeReadsTheNewest() {
        XCTAssertEqual(pair([.init(tab: a, folder: folder, session: nil)])[a], file(newer))
    }

    func testAnUnknownOneBesideAKnownOneGetsTheNewestUnclaimed() {
        let paired = pair([.init(tab: a, folder: folder, session: newer), .init(tab: b, folder: folder + "/", session: nil)])
        XCTAssertEqual(paired[a], file(newer))
        XCTAssertEqual(paired[b], file(older), "never the conversation another tab's Claude is writing")
    }

    func testTwoUnknownOnesInAFolderGetNone() {
        let paired = pair([.init(tab: a, folder: folder, session: nil), .init(tab: b, folder: folder, session: nil)])
        XCTAssertTrue(paired.isEmpty, "neither can be told from the other: no card carries the other's work")
    }

    func testAKnownConversationNotWrittenYetIsNotSwappedForTheNewest() {
        let fresh = "33333333-3333-3333-3333-333333333333"
        XCTAssertNil(pair([.init(tab: a, folder: folder, session: fresh)])[a])
    }

    func testDifferentFoldersArePairedApart() {
        let paired = pair([.init(tab: a, folder: folder, session: nil), .init(tab: b, folder: "/work/other", session: nil)])
        XCTAssertEqual(paired[a], file(newer))
        XCTAssertEqual(paired[b], file(newer))
    }

    func testTheOverviewTakesAPanesConversation() {
        let snapshot = AgentOverviewModel.Snapshot(
            id: a, title: "claude", color: nil, agent: .claude, activity: TabActivity(), directory: folder, tags: ["p1", "p2"], panes: 2,
            sessions: ["p2": older])
        XCTAssertEqual(AgentOverviewModel.claude(of: snapshot, agent: nil)?.session, older, "a Claude tab whose Claude isn't running: its pane's")
        XCTAssertNil(
            AgentOverviewModel.claude(
                of: .init(id: a, title: "", color: nil, agent: .codex, activity: TabActivity(), directory: folder, tags: [], panes: 1), agent: nil))
    }

    func testTheReaderFindsAConversationsTranscript() throws {
        let saved = ClaudeUsageReader.projectsDirectory
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-pairing-\(UUID().uuidString)")
        defer {
            ClaudeUsageReader.projectsDirectory = saved
            try? FileManager.default.removeItem(at: root)
        }
        ClaudeUsageReader.projectsDirectory = root
        let dir = root.appendingPathComponent(ClaudeUsageReader.projectFolder(for: folder))
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let first = dir.appendingPathComponent("\(older).jsonl")
        let second = dir.appendingPathComponent("\(newer).jsonl")
        try Data("{}\n".utf8).write(to: first)
        try Data("{}\n".utf8).write(to: second)
        try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSinceNow: -60)], ofItemAtPath: first.path)
        XCTAssertEqual(ClaudeUsageReader.sessions(for: folder).map(\.lastPathComponent), [second.lastPathComponent, first.lastPathComponent])
        XCTAssertEqual(ClaudeUsageReader.transcript(session: older, in: folder)?.lastPathComponent, first.lastPathComponent)
        XCTAssertNil(ClaudeUsageReader.transcript(session: "../x", in: folder), "only a session id names a file")
        XCTAssertNil(ClaudeUsageReader.transcript(session: "abcdef", in: folder))
    }
}
