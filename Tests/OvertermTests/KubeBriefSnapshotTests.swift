import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes
@testable import OvertermNotes

/// Save Snapshot… (K8S-N8): the brief as a note's text — scrubbed again,
/// fenced past any backtick run, named as a note can be — and the vault's
/// new note, never over one.
final class KubeBriefSnapshotTests: XCTestCase {
    private func brief(_ log: String = "FATAL: cannot reach ledger") -> KubeAgentBrief {
        KubeAgentBrief(
            message: "Why does pod shop/billing-7f keep crashing (CrashLoopBackOff)?", subject: "pod/billing-7f CrashLoopBackOff",
            text: "Kubernetes pod shop/billing-7f, in context fake-dev\nRestarts: 7",
            parts: [
                AskAgentModel.Part(title: "previous log of app", text: log),
                AskAgentModel.Part(title: "left out", text: "not shown", on: false),
            ],
            production: false, context: "fake-dev", namespace: "shop")
    }

    private let at = Date(timeIntervalSince1970: 1_796_220_000)  // 2026-12-02 14:00 UTC

    func testNameIsANoteName() {
        let snapshot = KubeBriefSnapshot(brief: brief(), at: at, timeZone: TimeZone(identifier: "UTC")!)
        XCTAssertEqual(snapshot.name, "pod-billing-7f CrashLoopBackOff 2026-12-02 1400")
        XCTAssertEqual(KubeBriefSnapshot.noteName(".a:b|c#d\ne"), "a-b-c-d-e")
        XCTAssertEqual(KubeBriefSnapshot.noteName("  "), "Snapshot")
        XCTAssertEqual(KubeBriefSnapshot.noteName(String(repeating: "x", count: 300)).count, KubeBriefSnapshot.maxName)
    }

    func testTextSaysWhereWhenAndEveryPartShown() {
        let text = KubeBriefSnapshot(brief: brief(), at: at, timeZone: TimeZone(identifier: "UTC")!).text
        XCTAssertTrue(text.hasPrefix("# pod/billing-7f CrashLoopBackOff\n"), text)
        XCTAssertTrue(text.contains("Context fake-dev, namespace shop · 2026-12-02 14:00 UTC+00:00"), text)
        XCTAssertTrue(text.contains("> Why does pod shop/billing-7f keep crashing"), text)
        XCTAssertTrue(text.contains("## previous log of app\n\n```text\nFATAL: cannot reach ledger\n```"), text)
        XCTAssertFalse(text.contains("left out"), "a part switched off isn't kept")
    }

    func testProductionSaid() {
        var production = brief()
        production.production = true
        XCTAssertTrue(KubeBriefSnapshot(brief: production, at: at).text.contains("PRODUCTION context fake-dev"))
    }

    func testCredentialsScrubbedAgain() {
        let text = KubeBriefSnapshot(brief: brief("Authorization: Bearer abcDEF123456789xyzTOKEN\nhttps://user:hunter2@example.com/x"), at: at).text
        XCTAssertFalse(text.contains("abcDEF123456789xyzTOKEN"), text)
        XCTAssertFalse(text.contains("hunter2"), text)
    }

    func testFenceOutrunsBackticks() {
        XCTAssertEqual(KubeBriefSnapshot.fenced("a ```` b"), "`````text\na ```` b\n`````")
        XCTAssertEqual(KubeBriefSnapshot.fenced("plain\n"), "```text\nplain\n```")
    }

    @MainActor func testNewNoteNeverOverOne() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("snapshot-vault-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try "kept".write(to: root.appendingPathComponent("Snap.md"), atomically: true, encoding: .utf8)
        let url = NotesVault.freeName("Snap", extension: "md", in: root)
        XCTAssertEqual(url.lastPathComponent, "Snap 1.md")
        try NoteFiles.create(url)
        try NoteFiles.write("new", to: url)
        XCTAssertEqual(try String(contentsOf: root.appendingPathComponent("Snap.md"), encoding: .utf8), "kept")
        XCTAssertThrowsError(try NoteFiles.create(url))
    }
}
