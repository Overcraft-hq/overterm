import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermShell

/// A repository's own snippets (EDIT-N6): `.overterm/snippets.json` read
/// in its order, its errors said at a line and column, and a snippet added
/// with every other byte of the file kept — and nothing else ever written.
final class RepoSnippetsTests: XCTestCase {
    private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("repo-snippets-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    private func contents(_ text: String) -> RepoSnippetFile.Contents? {
        guard case .success(let contents) = RepoSnippetFile.parse(Data(text.utf8)) else { return nil }
        return contents
    }

    private func problem(_ text: String) -> RepoSnippetFile.Problem? {
        guard case .failure(let problem) = RepoSnippetFile.parse(Data(text.utf8)) else { return nil }
        return problem
    }

    // MARK: Reading

    func testTheFileIsReadInItsOrderWithItsOptionalFields() {
        let text = """
            {
              "snippets": [
                { "name": "Test one", "command": "swift test --filter {{test}}", "description": "A single case", "group": "Tests" },
                { "name": "Lint", "command": "make lint" },
                { "name": "All tests", "command": "make test", "group": "Tests", "unknown": 1 }
              ]
            }
            """
        let read = contents(text)
        XCTAssertEqual(read?.snippets.map(\.name), ["Test one", "Lint", "All tests"])
        XCTAssertEqual(read?.snippets.first?.description, "A single case")
        XCTAssertEqual(read?.snippets.first?.group, "Tests")
        XCTAssertNil(read?.snippets[1].group)
        XCTAssertEqual(read?.skipped, [])
    }

    func testPlaceholdersAreTheGlobalSnippetsOwn() {
        let read = contents(#"{"snippets": [{"name": "Deploy", "command": "deploy {{service}} --env {{ env }} {{service}}"}]}"#)!
        let snippet = RepoSnippets.snippets(read.snippets, root: root)[0]
        XCTAssertEqual(snippet.placeholders, ["service", "env"])
        XCTAssertEqual(snippet.filled(with: ["service": "api"]), "deploy api --env {{ env }} api")
        let file = contents(#"{"snippets": [{"name": "Cat", "command": "cat {{file}}"}]}"#)!
        XCTAssertTrue(FileSnippets.isAboutAFile(RepoSnippets.snippets(file.snippets, root: root)[0].command))
    }

    func testGroupsComeWhereTheyFirstAppearUngroupedFirst() {
        let read = contents(
            """
            {"snippets": [
              {"name": "a", "command": "a", "group": "Build"},
              {"name": "b", "command": "b"},
              {"name": "c", "command": "c", "group": "Tests"},
              {"name": "d", "command": "d", "group": "Build"},
              {"name": "e", "command": "e"}
            ]}
            """)!
        let groups = RepoSnippetFile.grouped(read.snippets)
        XCTAssertEqual(groups.map(\.group), [nil, "Build", "Tests"])
        XCTAssertEqual(groups.map { $0.snippets.map(\.name) }, [["b", "e"], ["a", "d"], ["c"]])
    }

    func testIdsAreStableForTheSameEntryAndDifferForAnotherCheckout() {
        let entries = [RepoSnippet(name: "a", command: "x"), RepoSnippet(name: "a", command: "x")]
        let once = RepoSnippets.snippets(entries, root: root).map(\.id)
        XCTAssertEqual(once, RepoSnippets.snippets(entries, root: root).map(\.id))
        XCTAssertNotEqual(once[0], once[1])
        XCTAssertNotEqual(once, RepoSnippets.snippets(entries, root: root.appendingPathComponent("other")).map(\.id))
    }

    func testABrokenFileIsSaidAtItsLineAndColumn() {
        let text = "{\n  \"snippets\": [\n    { \"name\": \"a\" \"command\": \"b\" }\n  ]\n}"
        let problem = problem(text)
        XCTAssertEqual(problem?.line, 3)
        XCTAssertEqual(problem?.column, 19)
        XCTAssertEqual(problem?.text.hasPrefix("Line 3, column 19: "), true, problem?.text ?? "")
        XCTAssertFalse(problem?.message.contains("around line") ?? true)
    }

    func testTheWrongShapesAreSaidAndBadEntriesLeftOut() {
        XCTAssertNotNil(problem("[1, 2]"))
        XCTAssertNotNil(problem(#"{"snippets": "make"}"#))
        XCTAssertEqual(contents("")?.snippets, [])
        XCTAssertEqual(contents("{}")?.snippets, [])
        let read = contents(#"{"snippets": [1, {"command": "x"}, {"name": "n"}, {"name": "ok", "command": "y"}]}"#)
        XCTAssertEqual(read?.snippets.map(\.name), ["ok"])
        XCTAssertEqual(read?.skipped.count, 3)
        XCTAssertEqual(read?.skipped[2], "Snippet 3 (“n”) has no command: left out.")
    }

    func testReadingSaysMissingBrokenAndRefusesALink() throws {
        XCTAssertEqual(RepoSnippetFile.read(in: root), .missing)
        let folder = root.appendingPathComponent(".overterm")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try "{ nope".write(to: folder.appendingPathComponent("snippets.json"), atomically: true, encoding: .utf8)
        guard case .broken = RepoSnippetFile.read(in: root) else { return XCTFail("a broken file") }
        try FileManager.default.removeItem(at: folder.appendingPathComponent("snippets.json"))
        let elsewhere = root.appendingPathComponent("elsewhere.json")
        try #"{"snippets": [{"name": "x", "command": "y"}]}"#.write(to: elsewhere, atomically: true, encoding: .utf8)
        try FileManager.default.createSymbolicLink(at: folder.appendingPathComponent("snippets.json"), withDestinationURL: elsewhere)
        guard case .refused = RepoSnippetFile.read(in: root) else { return XCTFail("a link isn't read") }
    }

    // MARK: Writing in place

    func testAddingKeepsEveryOtherByteOfTheFile() throws {
        let text = """
            {
            \t"version": 1,
            \t"snippets": [
            \t\t{"command": "make lint",   "name": "Lint"},
            \t\t{
            \t\t\t"name": "Build",
            \t\t\t"command": "make"
            \t\t}
            \t],
            \t"other": {"keep": [1, 2, "]"]}
            }

            """
        let added = try XCTUnwrap(RepoSnippetFile.adding(RepoSnippet(name: "Deploy \"it\"", command: "deploy {{service}}", group: "Ops"), to: text))
        // The new entry alone, after the last, indented as the file is: take it out and the file is as it was.
        let entry = ",\n\t\t{\n\t\t\t\"name\": \"Deploy \\\"it\\\"\",\n\t\t\t\"command\": \"deploy {{service}}\",\n\t\t\t\"group\": \"Ops\"\n\t\t}"
        XCTAssertTrue(added.contains(entry), added)
        XCTAssertEqual(added.replacingOccurrences(of: entry, with: ""), text)
        XCTAssertEqual(contents(added)?.snippets.map(\.name), ["Lint", "Build", "Deploy \"it\""])
        XCTAssertEqual(contents(added)?.snippets.last?.group, "Ops")
        // Nothing removed: every line of the old text is still there.
        for line in text.split(separator: "\n") { XCTAssertTrue(added.contains(line), String(line)) }
    }

    func testAddingToAnEmptyListAnObjectWithoutOneAndNothing() throws {
        let empty = try XCTUnwrap(RepoSnippetFile.adding(RepoSnippet(name: "a", command: "b"), to: "{\n  \"snippets\": []\n}\n"))
        XCTAssertEqual(empty, "{\n  \"snippets\": [\n    {\n      \"name\": \"a\",\n      \"command\": \"b\"\n    }\n  ]\n}\n")
        let none = try XCTUnwrap(RepoSnippetFile.adding(RepoSnippet(name: "a", command: "b"), to: "{\n  \"owner\": \"team\"\n}\n"))
        XCTAssertTrue(none.hasPrefix("{\n  \"owner\": \"team\",\n  \"snippets\": ["), none)
        XCTAssertEqual(contents(none)?.snippets.map(\.name), ["a"])
        XCTAssertEqual(try XCTUnwrap(RepoSnippetFile.adding(RepoSnippet(name: "a", command: "b"), to: "{}")).filter { $0 == "{" }.count, 2)
        let fresh = try XCTUnwrap(RepoSnippetFile.adding(RepoSnippet(name: "a", command: "b", description: "d"), to: ""))
        XCTAssertEqual(fresh, RepoSnippetFile.newFile([RepoSnippet(name: "a", command: "b", description: "d")]))
        XCTAssertTrue(fresh.contains("\"name\": \"a\",\n      \"command\": \"b\",\n      \"description\": \"d\""), fresh)
        XCTAssertNil(RepoSnippetFile.adding(RepoSnippet(name: "a", command: "b"), to: "{ broken"))
    }

    func testAddWritesOnlyTheOneFileAndMakesItsFolder() throws {
        try "keep\n".write(to: root.appendingPathComponent("README"), atomically: true, encoding: .utf8)
        guard case .success = RepoSnippetFile.add(RepoSnippet(name: "a", command: "echo a"), in: root) else { return XCTFail("a") }
        guard case .success = RepoSnippetFile.add(RepoSnippet(name: "b", command: "echo b"), in: root) else { return XCTFail("b") }
        guard case .failure(.alreadyThere) = RepoSnippetFile.add(RepoSnippet(name: "b", command: "echo b"), in: root) else { return XCTFail("twice") }
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root.path).sorted(), [".overterm", "README"])
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root.appendingPathComponent(".overterm").path), ["snippets.json"])
        guard case .contents(let read) = RepoSnippetFile.read(in: root) else { return XCTFail("read back") }
        XCTAssertEqual(read.snippets.map(\.name), ["a", "b"])
    }

    func testAddRefusesABrokenFileAndLinksOutOfTheCheckout() throws {
        let folder = root.appendingPathComponent(".overterm")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent("snippets.json")
        try "{ broken".write(to: file, atomically: true, encoding: .utf8)
        guard case .failure(.broken) = RepoSnippetFile.add(RepoSnippet(name: "a", command: "b"), in: root) else { return XCTFail("broken") }
        XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), "{ broken")

        // The file a link elsewhere: refused, the target untouched.
        let outside = FileManager.default.temporaryDirectory.appendingPathComponent("repo-snippets-outside-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: outside, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: outside) }
        let target = outside.appendingPathComponent("snippets.json")
        try "{}".write(to: target, atomically: true, encoding: .utf8)
        try FileManager.default.removeItem(at: file)
        try FileManager.default.createSymbolicLink(at: file, withDestinationURL: target)
        guard case .failure(.refused) = RepoSnippetFile.add(RepoSnippet(name: "a", command: "b"), in: root) else { return XCTFail("link") }
        XCTAssertEqual(try String(contentsOf: target, encoding: .utf8), "{}")

        // The folder a link elsewhere: refused, nothing made there.
        try FileManager.default.removeItem(at: folder)
        try FileManager.default.createSymbolicLink(at: folder, withDestinationURL: outside)
        try FileManager.default.removeItem(at: target)
        guard case .failure(.refused) = RepoSnippetFile.add(RepoSnippet(name: "a", command: "b"), in: root) else { return XCTFail("folder link") }
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: outside.path), [])
    }

    // MARK: Asked

    @MainActor
    func testTheQuestionNamesTheFileAndNothingIsWrittenOnNo() async throws {
        let model = RepoSnippets()
        model.follow(root: root, label: "acme")
        let question = RepoSnippets.question(for: RepoSnippet(name: "Deploy", command: "deploy"), repository: "acme", fileExists: false, moving: true)
        XCTAssertEqual(question.title, "Move “Deploy” to acme’s snippets?")
        XCTAssertTrue(question.detail.contains(".overterm/snippets.json is made"), question.detail)
        XCTAssertTrue(question.detail.contains("leaves your own snippets"), question.detail)
        XCTAssertTrue(question.title.hasSuffix("?"))

        var asked: WriteConfirmation?
        let refused = await model.add(RepoSnippet(name: "a", command: "b")) { question in
            asked = question
            return false
        }
        XCTAssertFalse(refused.asked)
        XCTAssertNotNil(asked)
        XCTAssertFalse(FileManager.default.fileExists(atPath: root.appendingPathComponent(".overterm").path), "never made unasked")

        let written = await model.add(RepoSnippet(name: "a", command: "b")) { _ in true }
        XCTAssertTrue(written.asked)
        XCTAssertNil(written.failure)
        model.reload()
        XCTAssertEqual(model.current().map(\.name), ["a"])
    }

    @MainActor
    func testATabInNoCheckoutHasNone() {
        let model = RepoSnippets()
        model.follow(root: nil)
        XCTAssertEqual(model.current(), [])
        XCTAssertNil(model.label)
    }

    @MainActor
    func testAGlobalSnippetsMenuOffersTheRepositoryOnlyInOne() {
        let actions = SnippetActions(use: { _, _ in }, edit: { _ in })
        let snippet = Snippet(name: "x", command: "y")
        XCTAssertFalse(RowMenuEntry.titles(SidebarRowMenus.snippet(snippet, actions: actions)).contains("Save to This Repository…"))
        let titles = RowMenuEntry.titles(SidebarRowMenus.snippet(snippet, actions: actions, repository: "acme"))
        XCTAssertTrue(titles.contains("Save to This Repository…") && titles.contains("Move to This Repository…"), "\(titles)")
        XCTAssertFalse(RowMenuEntry.titles(SidebarRowMenus.repoSnippet(snippet, actions: actions)).contains("Delete…"))
    }
}
