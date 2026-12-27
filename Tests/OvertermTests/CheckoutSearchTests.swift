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

final class CheckoutSearchTests: XCTestCase {
    private var repo: URL!

    override func setUp() async throws {
        repo = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-search-\(UUID().uuidString)")
        for dir in ["src", "node_modules/pkg"] {
            try FileManager.default.createDirectory(at: repo.appendingPathComponent(dir), withIntermediateDirectories: true)
        }
        try "let a = 1\n\nlet NeedleWord = 3\n".write(to: repo.appendingPathComponent("src/main.swift"), atomically: true, encoding: .utf8)
        try "needleword in notes\n".write(to: repo.appendingPathComponent("notes.md"), atomically: true, encoding: .utf8)
        try "needleword hidden\n".write(to: repo.appendingPathComponent("node_modules/pkg/index.js"), atomically: true, encoding: .utf8)
        try "node_modules/\n".write(to: repo.appendingPathComponent(".gitignore"), atomically: true, encoding: .utf8)
        _ = try await Git.run(["init", "-q", "-b", "main"], in: repo)
        _ = try await Git.run(["add", "src/main.swift", ".gitignore"], in: repo)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: repo)
    }

    func testFilesIncludeUntrackedButNotIgnored() async {
        let files = await CheckoutSearch.files(in: repo)
        XCTAssertEqual(files, [".gitignore", "notes.md", "src/main.swift"])
    }

    func testGrepFindsLinesCaseInsensitivelyRespectingIgnores() async {
        let matches = await CheckoutSearch.grep("needleword", in: repo)
        XCTAssertEqual(Set(matches.map(\.path)), ["notes.md", "src/main.swift"], "untracked included, node_modules not")
        let swift = matches.first { $0.path == "src/main.swift" }
        XCTAssertEqual(swift?.line, 3)
        XCTAssertEqual(swift?.text, "let NeedleWord = 3")
    }

    /// EDIT-U6: a folder git can't list is told apart from a checkout
    /// with nothing in it, and from a git that failed in a checkout.
    func testListingTellsAFolderOutsideACheckout() async throws {
        let listed = await CheckoutSearch.listing(in: repo)
        XCTAssertEqual(listed, .files([".gitignore", "notes.md", "src/main.swift"]))
        // The temporary folder is never inside a checkout.
        let plain = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-plain-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: plain, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: plain) }
        let none = await CheckoutSearch.listing(in: plain)
        XCTAssertEqual(none, .notACheckout)
        let files = await CheckoutSearch.files(in: plain)
        XCTAssertEqual(files, [], "files' answer stays empty, as the editor's Go to File reads it")
        let empty = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-empty-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: empty, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: empty) }
        _ = try await Git.run(["init", "-q", "-b", "main"], in: empty)
        let nothing = await CheckoutSearch.listing(in: empty)
        XCTAssertEqual(nothing, .files([]), "a checkout with no files is listed, empty")
    }

    /// A grep that finds nothing is no failure (git exits 1); one git
    /// refuses is, and says so rather than "nothing matches".
    func testASearchThatFailsIsToldFromOneThatFoundNothing() async throws {
        let nothing = await CheckoutSearch.search("zzqqnomatch", in: repo, limits: .all)
        XCTAssertEqual(nothing, CheckoutSearch.Found([], cut: false))
        let plain = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-plain-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: plain, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: plain) }
        let failed = await CheckoutSearch.search("needleword", in: plain, limits: .all)
        XCTAssertTrue(failed.failed)
        XCTAssertTrue(failed.items.isEmpty)
    }

    func testShortQueriesDontGrep() async {
        let none = await CheckoutSearch.grep("n", in: repo)
        XCTAssertTrue(none.isEmpty)
    }

    func testRankPrefersFileNames() {
        let files = ["notes/readme.md", "src/notes.swift", "docs/other.md"]
        XCTAssertEqual(CheckoutSearch.rank(files, query: "notes").first, "src/notes.swift")
        XCTAssertTrue(CheckoutSearch.rank(files, query: "").isEmpty)
    }

    func testParseGrep() {
        let output = "a b/c.swift\u{0}12\u{0}  let x = 1\nd.md\u{0}3\u{0}hi\n"
        XCTAssertEqual(
            CheckoutSearch.parse(grep: output),
            [ContentMatch(path: "a b/c.swift", line: 12, text: "let x = 1"), ContentMatch(path: "d.md", line: 3, text: "hi")])
    }

    /// A file with Windows' line endings: each match its own row, its \r left out.
    func testParseGrepOfAFileWithWindowsLineEndings() {
        let output = "w.txt\u{0}1\u{0}one\r\nw.txt\u{0}2\u{0}two\r\n"
        XCTAssertEqual(
            CheckoutSearch.parse(grep: output),
            [ContentMatch(path: "w.txt", line: 1, text: "one"), ContentMatch(path: "w.txt", line: 2, text: "two")])
    }

    // MARK: EDIT-G5 — Match Case, Whole Word, Regular Expression

    func testGrepArgumentsFollowTheSwitches() {
        let tail = ["--no-color", "--untracked", "--max-count=4", "-e", "-x"]
        XCTAssertEqual(CheckoutSearch.grepArguments("-x", perFile: 3), ["grep", "-z", "-n", "-I", "-F", "-i"] + tail, "literal, any case")
        XCTAssertEqual(CheckoutSearch.grepArguments("-x", options: .init(matchCase: true), perFile: 3), ["grep", "-z", "-n", "-I", "-F"] + tail)
        XCTAssertEqual(CheckoutSearch.grepArguments("-x", options: .init(wholeWord: true), perFile: 3), ["grep", "-z", "-n", "-I", "-F", "-i", "-w"] + tail)
        XCTAssertEqual(
            CheckoutSearch.grepArguments("-x", options: .init(matchCase: true, wholeWord: true, regex: true), perFile: 3),
            ["grep", "-z", "-n", "-I", "-E", "-w"] + tail)
    }

    func testARegexGitRefusesIsSaidInItsWords() {
        XCTAssertEqual(
            CheckoutSearch.regexRefusal(stderr: "fatal: command line, 'a(': Unmatched ( or \\(\n"),
            "Not a regular expression git can read: Unmatched ( or \\(")
        XCTAssertEqual(
            CheckoutSearch.regexRefusal(stderr: "fatal: -e option, 'needle(word': parentheses not balanced\n"),
            "Not a regular expression git can read: parentheses not balanced", "a pattern passed with -e, as git grep is run")
        XCTAssertEqual(CheckoutSearch.regexRefusal(stderr: "fatal: command line, oops"), "Not a regular expression git can read")
        XCTAssertNil(CheckoutSearch.regexRefusal(stderr: "fatal: not a git repository (or any of the parent directories): .git"))
    }

    func testTheSwitchesReachGit() async throws {
        let anyCase = await CheckoutSearch.search("NEEDLEWORD", in: repo, limits: .all)
        XCTAssertEqual(Set(anyCase.items.map(\.path)), ["notes.md", "src/main.swift"])
        let exact = await CheckoutSearch.search("NeedleWord", in: repo, limits: .all, options: .init(matchCase: true))
        XCTAssertEqual(exact.items.map(\.path), ["src/main.swift"])
        let word = await CheckoutSearch.search("needle", in: repo, limits: .all, options: .init(wholeWord: true))
        XCTAssertEqual(word, CheckoutSearch.Found([], cut: false), "needleword is no word needle")
        let regex = await CheckoutSearch.search("let needle.ord =", in: repo, limits: .all, options: .init(regex: true))
        XCTAssertEqual(regex.items.map(\.line), [3])
        let literal = await CheckoutSearch.search("let needle.ord =", in: repo, limits: .all)
        XCTAssertTrue(literal.items.isEmpty, "a dot is a dot without the switch")
        let refused = await CheckoutSearch.search("needle(word", in: repo, limits: .all, options: .init(regex: true))
        XCTAssertTrue(refused.failed)
        XCTAssertEqual(refused.refused?.hasPrefix("Not a regular expression git can read"), true, refused.refused ?? "nil")
    }

    func testOnlyARefusedPatternIsSaidAsOne() async throws {
        let plain = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-plain-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: plain, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: plain) }
        let failed = await CheckoutSearch.search("needle.ord", in: plain, limits: .all, options: .init(regex: true))
        XCTAssertTrue(failed.failed)
        XCTAssertNil(failed.refused, "outside a checkout git fails for another reason")
    }

    func testARefusedPatternIsSaidOnAllAndFilesEvenWithNames() {
        let refusal = "Not a regular expression git can read: Unmatched ( or \\("
        XCTAssertEqual(
            SpotlightModel.status(scope: .all, query: "a(", rows: [.file("a.swift")], searching: false, unavailable: false, refused: refusal), refusal)
        XCTAssertEqual(SpotlightModel.status(scope: .files, query: "a(", rows: [], searching: false, unavailable: false, refused: refusal), refusal)
        XCTAssertNil(SpotlightModel.status(scope: .notes, query: "a(", rows: [.note(ContentMatch(path: "n.md", line: 0, text: ""))], searching: false, unavailable: false, refused: refusal))
    }
}
