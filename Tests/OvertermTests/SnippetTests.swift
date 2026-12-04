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

final class SnippetTests: XCTestCase {
    func testPlaceholdersInOrderWithoutRepeats() {
        let s = Snippet(name: "x", command: "deploy {{service}} to {{ env }} then {{service}} again, {{bad name}} {{}}")
        XCTAssertEqual(s.placeholders, ["service", "env"])
    }

    func testFilled() {
        let s = Snippet(name: "x", command: "deploy.sh release {{service}} {{sha}}")
        XCTAssertEqual(s.filled(with: ["service": "llm-service"]), "deploy.sh release llm-service {{sha}}")
    }

    @MainActor
    func testFirstRunIsEmptyAndChangesPersist() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }

        let store = SnippetStore(url: url)
        XCTAssertTrue(store.snippets.isEmpty)
        // Nothing written before there is something to write.
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
        store.upsert(Snippet(name: "New", command: "echo hi"))

        let reopened = SnippetStore(url: url)
        XCTAssertEqual(reopened.snippets.map(\.name), ["New"])
    }

    /// The five commands a first run used to be planted with went on showing
    /// up in everyone's list; they are dropped from the file now, and only
    /// the ones nobody touched.
    @MainActor
    func testThePlantedSnippetsAreDroppedButEditedOnesStay() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let saved = [
            Snippet(name: "Validate everything", command: "mise run validate"),
            Snippet(name: "Worktrees", command: "git worktree list"),
            // The same name, a command of the user's own.
            Snippet(name: "Rollout status", command: "kubectl rollout status deploy/api"),
            Snippet(name: "Mine", command: "make test"),
        ]
        try JSONEncoder().encode(saved).write(to: url)

        let store = SnippetStore(url: url)
        XCTAssertEqual(store.snippets.map(\.name), ["Rollout status", "Mine"])
        // Written back, so they don't come again.
        XCTAssertEqual(SnippetStore(url: url).snippets.map(\.name), ["Rollout status", "Mine"])
    }

    @MainActor
    func testAnUnreadableFileIsNotOverwritten() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("[{broken".utf8).write(to: url)

        let store = SnippetStore(url: url)
        XCTAssertTrue(store.snippets.isEmpty)
        // The next save used to write over it: every snippet lost to a typo.
        store.upsert(Snippet(name: "new", command: "ls"))
        let aside = try FileManager.default.contentsOfDirectory(at: url.deletingLastPathComponent(), includingPropertiesForKeys: nil)
            .filter { $0.lastPathComponent.hasPrefix("snippets.unreadable-") && $0.pathExtension == "json" }
        XCTAssertEqual(aside.count, 1)
        XCTAssertEqual(try aside.first.map { try String(contentsOf: $0, encoding: .utf8) }, "[{broken")
        XCTAssertEqual(SnippetStore(url: url).snippets.map(\.name), ["new"])
    }

    /// EDIT-U12: the file edited outside the panel is read again, and a save
    /// from the panel never writes over an edit it hasn't read yet.
    @MainActor
    func testAnOutsideEditIsReadAndNeverWrittenOver() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = SnippetStore(url: url, watch: false)
        let mine = Snippet(name: "mine", command: "make test")
        store.upsert(mine)

        let byHand = Snippet(name: "by hand", command: "ls -la")
        try JSONEncoder().encode([mine, byHand]).write(to: url, options: .atomic)
        store.reload()
        XCTAssertEqual(store.snippets.map(\.name), ["mine", "by hand"])

        // Edited again, and saved from the panel before anything read it.
        let unseen = Snippet(name: "unseen", command: "git status")
        try JSONEncoder().encode([mine, byHand, unseen]).write(to: url, options: .atomic)
        store.upsert(Snippet(name: "added", command: "echo added"))
        XCTAssertEqual(SnippetStore(url: url, watch: false).snippets.map(\.name), ["mine", "by hand", "unseen", "added"])

        // Deleting too: the outside edit stays.
        try JSONEncoder().encode([mine, byHand, unseen, Snippet(name: "late", command: "true")]).write(to: url, options: .atomic)
        store.delete(mine)
        XCTAssertEqual(SnippetStore(url: url, watch: false).snippets.map(\.name), ["by hand", "unseen", "late"])
    }

    /// An edit half made doesn't empty the list, and the next save keeps
    /// what the file held beside it rather than writing over it.
    @MainActor
    func testAnUnreadableOutsideEditIsKeptAside() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = SnippetStore(url: url, watch: false)
        store.upsert(Snippet(name: "mine", command: "make test"))
        try Data("[{\"half".utf8).write(to: url, options: .atomic)
        store.reload()
        XCTAssertEqual(store.snippets.map(\.name), ["mine"])

        store.upsert(Snippet(name: "next", command: "ls"))
        let aside = try FileManager.default.contentsOfDirectory(at: url.deletingLastPathComponent(), includingPropertiesForKeys: nil)
            .filter { $0.lastPathComponent.hasPrefix("snippets.unreadable-") }
        XCTAssertEqual(aside.count, 1)
        XCTAssertEqual(SnippetStore(url: url, watch: false).snippets.map(\.name), ["mine", "next"])
    }

    /// A file that is there but can't be read (its permissions) is not a
    /// deleted one: the list stays, and nothing is changed or written over
    /// it until it reads again. A deleted file still empties the list.
    @MainActor
    func testAFileThatCantBeReadIsNeitherEmptiedNorWrittenOver() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer {
            try? FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: url.path)
            try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
        }
        let store = SnippetStore(url: url, watch: false)
        let mine = Snippet(name: "mine", command: "make test")
        store.upsert(mine)
        let written = try Data(contentsOf: url)

        try FileManager.default.setAttributes([.posixPermissions: 0o000], ofItemAtPath: url.path)
        // Root reads any file: nothing to check then.
        guard (try? Data(contentsOf: url)) == nil else { throw XCTSkip("the file stays readable as this user") }
        store.reload()
        XCTAssertTrue(store.readFailed)
        XCTAssertEqual(store.snippets.map(\.name), ["mine"], "not emptied")
        XCTAssertFalse(store.upsert(Snippet(name: "new", command: "ls")), "said not saved: the editor's sheet stays")
        store.move(mine.id, onto: mine.id)
        XCTAssertFalse(store.delete(mine))
        XCTAssertEqual(store.snippets.map(\.name), ["mine"], "nothing changed while it can't be read")
        XCTAssertTrue(SnippetStore(url: url, watch: false).readFailed)

        try FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: url.path)
        XCTAssertEqual(try Data(contentsOf: url), written, "never written over")
        store.reload()
        XCTAssertFalse(store.readFailed)
        store.upsert(Snippet(name: "new", command: "ls"))
        XCTAssertEqual(SnippetStore(url: url, watch: false).snippets.map(\.name), ["mine", "new"])

        try FileManager.default.removeItem(at: url)
        store.reload()
        XCTAssertTrue(store.snippets.isEmpty, "a deleted file still empties the list")
    }

    func testOnlyNoSuchFileIsMissing() {
        XCTAssertTrue(SnippetStore.isMissing(CocoaError(.fileReadNoSuchFile)))
        XCTAssertTrue(SnippetStore.isMissing(POSIXError(.ENOENT)))
        XCTAssertFalse(SnippetStore.isMissing(CocoaError(.fileReadNoPermission)))
        XCTAssertFalse(SnippetStore.isMissing(POSIXError(.EACCES)))
    }

    /// An unreadable file that can't be set aside is not written over:
    /// the change waits, and goes once it can be moved.
    @MainActor
    func testAnUnreadableFileThatCantBeSetAsideIsNotWrittenOver() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = SnippetStore(url: url, watch: false)
        store.upsert(Snippet(name: "mine", command: "make test"))
        try Data("[{\"half".utf8).write(to: url, options: .atomic)
        store.setAside = { _ in nil }
        XCTAssertFalse(store.upsert(Snippet(name: "next", command: "ls")))
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), "[{\"half", "kept as it was")
        XCTAssertEqual(store.snippets.map(\.name), ["mine"], "nothing changed")

        store.setAside = { UnreadableFile.setAside($0) }
        XCTAssertTrue(store.upsert(Snippet(name: "next", command: "ls")))
        XCTAssertEqual(SnippetStore(url: url, watch: false).snippets.map(\.name), ["mine", "next"])
    }

    /// Two set aside in the same second both keep what they held.
    func testTwoSetAsideInOneSecondAreBothKept() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-aside-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appendingPathComponent("snippets.json")
        let now = Date()
        try Data("first".utf8).write(to: url)
        let first = try XCTUnwrap(UnreadableFile.setAside(url, now: now))
        try Data("second".utf8).write(to: url)
        let second = try XCTUnwrap(UnreadableFile.setAside(url, now: now))
        XCTAssertNotEqual(first, second)
        XCTAssertEqual(second.pathExtension, "json")
        XCTAssertEqual(try String(contentsOf: first, encoding: .utf8), "first")
        XCTAssertEqual(try String(contentsOf: second, encoding: .utf8), "second")
    }

    /// EDIT-U11: a row's drag carries its snippet's id, and a drop reads
    /// the id from the drag itself — never from one that ended elsewhere.
    func testASnippetsDragCarriesItsID() async throws {
        let snippet = Snippet(name: "mine", command: "make test")
        let provider = SnippetDrag.provider(for: snippet)
        XCTAssertTrue(provider.hasItemConformingToTypeIdentifier(SnippetDrag.mark))
        let expected = snippet.id
        let delivered = expectation(description: "the id read from the drop")
        SnippetDrag.loadID(from: provider) { id in
            XCTAssertEqual(id, expected)
            delivered.fulfill()
        }
        await fulfillment(of: [delivered], timeout: 5)
        XCTAssertNil(SnippetDrag.id(from: Data("not an id".utf8)))
        XCTAssertFalse(NSItemProvider(object: "ls" as NSString).hasItemConformingToTypeIdentifier(SnippetDrag.mark), "text from elsewhere")
    }

    /// EDIT-U10: Delete… asks, naming the snippet, and nothing is deleted —
    /// in the list or the file — until the answer is yes.
    @MainActor
    func testDeletingAsksAndNothingGoesUntilConfirmed() async throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = SnippetStore(url: url, watch: false)
        let deploy = Snippet(name: "Deploy api", command: "deploy.sh api")
        store.upsert(deploy)

        var asked: WriteConfirmation?
        var whileAsking: [String] = []
        let refused = await store.delete(deploy) { question in
            asked = question
            whileAsking = SnippetStore(url: url, watch: false).snippets.map(\.name) + store.snippets.map(\.name)
            return false
        }
        XCTAssertFalse(refused)
        XCTAssertEqual(whileAsking, ["Deploy api", "Deploy api"], "nothing deleted while the question is up")
        XCTAssertEqual(store.snippets.map(\.name), ["Deploy api"])
        XCTAssertEqual(SnippetStore(url: url, watch: false).snippets.map(\.name), ["Deploy api"])
        XCTAssertEqual(asked?.title, "Delete the snippet “Deploy api”?")
        XCTAssertEqual(asked?.button, "Delete")
        XCTAssertEqual(asked?.destroys, true)
        XCTAssertTrue(asked?.detail.contains("deploy.sh api") == true)

        let deleted = await store.delete(deploy) { _ in true }
        XCTAssertTrue(deleted)
        XCTAssertTrue(store.snippets.isEmpty)
        XCTAssertTrue(SnippetStore(url: url, watch: false).snippets.isEmpty)
    }

    /// EDIT-U11: the filter's words in the name or the command, the order kept.
    func testTheFilterMatchesNameAndCommand() {
        let snippets = [
            Snippet(name: "Deploy API", command: "deploy.sh api"),
            Snippet(name: "Tests", command: "make test"),
            Snippet(name: "Logs", command: "kubectl logs -f deploy/api"),
        ]
        XCTAssertEqual(SnippetStore.matching(snippets, filter: "").map(\.name), ["Deploy API", "Tests", "Logs"])
        XCTAssertEqual(SnippetStore.matching(snippets, filter: "  ").map(\.name), ["Deploy API", "Tests", "Logs"])
        XCTAssertEqual(SnippetStore.matching(snippets, filter: "deploy").map(\.name), ["Deploy API", "Logs"])
        XCTAssertEqual(SnippetStore.matching(snippets, filter: "MAKE").map(\.name), ["Tests"])
        XCTAssertEqual(SnippetStore.matching(snippets, filter: "logs api").map(\.name), ["Logs"])
        XCTAssertTrue(SnippetStore.matching(snippets, filter: "terraform").isEmpty)
    }

    /// EDIT-U11: a row dropped on another takes its place, from either side.
    func testMovingOntoARowTakesItsPlace() {
        let a = Snippet(name: "a", command: "a")
        let b = Snippet(name: "b", command: "b")
        let c = Snippet(name: "c", command: "c")
        let list = [a, b, c]
        XCTAssertEqual(SnippetStore.moving(a.id, onto: c.id, in: list).map(\.name), ["b", "c", "a"])
        XCTAssertEqual(SnippetStore.moving(c.id, onto: a.id, in: list).map(\.name), ["c", "a", "b"])
        XCTAssertEqual(SnippetStore.moving(a.id, onto: b.id, in: list).map(\.name), ["b", "a", "c"])
        XCTAssertEqual(SnippetStore.moving(b.id, onto: b.id, in: list).map(\.name), ["a", "b", "c"])
        XCTAssertEqual(SnippetStore.moving(UUID(), onto: b.id, in: list).map(\.name), ["a", "b", "c"])
    }

    /// The order moved is the saved order.
    @MainActor
    func testAMoveIsSaved() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = SnippetStore(url: url, watch: false)
        let first = Snippet(name: "first", command: "1")
        let last = Snippet(name: "last", command: "3")
        store.upsert(first)
        store.upsert(Snippet(name: "middle", command: "2"))
        store.upsert(last)
        store.move(last.id, onto: first.id)
        XCTAssertEqual(store.snippets.map(\.name), ["last", "first", "middle"])
        XCTAssertEqual(SnippetStore(url: url, watch: false).snippets.map(\.name), ["last", "first", "middle"])
        store.filter = "i"
        XCTAssertEqual(store.shown.map(\.name), ["first", "middle"])
    }

    /// Open Snippets File on a first run: an empty list made for the editor.
    @MainActor
    func testTheFileForEditingIsMadeWhenThereIsNone() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snip-\(UUID().uuidString)/snippets.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = SnippetStore(url: url, watch: false)
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
        XCTAssertEqual(store.fileForEditing(), url)
        let data = try Data(contentsOf: url)
        XCTAssertEqual(try JSONDecoder().decode([Snippet].self, from: data), [])
    }
}

final class FuzzyMatchTests: XCTestCase {
    func testSubsequenceMatches() {
        XCTAssertNotNil(FuzzyMatch.score("ncl", in: "New Claude Tab"))
        XCTAssertNil(FuzzyMatch.score("xyz", in: "New Claude Tab"))
        XCTAssertEqual(FuzzyMatch.score("", in: "anything"), 0)
    }

    func testWordStartsAndRunsRankHigher() {
        let wordStarts = FuzzyMatch.score("nct", in: "New Claude Tab")!
        let scattered = FuzzyMatch.score("nct", in: "announce it")!
        XCTAssertGreaterThan(wordStarts, scattered)
        XCTAssertGreaterThan(FuzzyMatch.score("dep", in: "Deploy a service")!, FuzzyMatch.score("dep", in: "Toggle dxexp") ?? Int.min)
    }
}
