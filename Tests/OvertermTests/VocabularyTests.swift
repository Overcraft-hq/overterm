import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermKubernetes

/// docs/vocabulary.md (CON-N1, Overcraft-hq/issue-tracker#59): the usage
/// language the list pages share, as tables. A row says what a key or a
/// word means on every page; a page that has no such thing leaves the key
/// free. What differs on purpose is listed as an exception, with why —
/// anything else that differs fails here, before a person finds it.
final class VocabularyTests: XCTestCase {
    /// The three list pages, each key's meaning by name.
    private enum Page: String, CaseIterable {
        case docker, kubernetes, activity

        /// The meaning a typed key has on this page, by the case's name.
        func meaning(of typed: String) -> String? {
            switch self {
            case .docker: DockerKey.of(typed)?.rawValue
            case .kubernetes: KubernetesKey.of(typed).map { "\($0)" }
            case .activity: ActivityKey.of(typed)?.rawValue
            }
        }
    }

    /// What a key is, per page (nil: the page has none, and the key is free there).
    private struct KeyRow {
        var key: String
        var meaning: String
        var cases: [Page: String?]
    }

    // MARK: Keys

    /// The structural keys: the same on every list that has them.
    /// D-2 (#44) is open — this table is what the pages share today, not
    /// that decision; a change it makes is made here and in the doc.
    private let structural: [KeyRow] = [
        KeyRow(key: "↩", meaning: "the detail", cases: [.docker: "details", .kubernetes: "open", .activity: "showDetail"]),
        KeyRow(key: "Space", meaning: "show or hide the detail", cases: [.docker: "toggleDetail", .kubernetes: "quickLook", .activity: "detail"]),
        KeyRow(key: "Esc", meaning: "close the detail", cases: [.docker: "closeDetail", .kubernetes: "close", .activity: "closeDetail"]),
        KeyRow(key: "⌫", meaning: "the page's destructive verb, asked", cases: [.docker: "remove", .kubernetes: "delete", .activity: "stop"]),
        KeyRow(key: "/", meaning: "the filter", cases: [.docker: "filter", .kubernetes: "filter", .activity: "filter"]),
        KeyRow(key: "?", meaning: "the keys", cases: [.docker: "help", .kubernetes: "help", .activity: "help"]),
        KeyRow(key: ":", meaning: "the command bar", cases: [.docker: "command", .kubernetes: "command", .activity: "command"]),
        KeyRow(key: "G", meaning: "the next grouping", cases: [.docker: nil, .kubernetes: "groupBy", .activity: "group"]),
    ]

    /// Docker's and Kubernetes' pair: the same verbs on the same letters.
    private let pair: [KeyRow] = [
        KeyRow(key: "l", meaning: "logs", cases: [.docker: "logs", .kubernetes: "logs"]),
        KeyRow(key: "t", meaning: "follow the logs in a tab", cases: [.docker: "followLogs", .kubernetes: "followInTab"]),
        KeyRow(key: "e", meaning: "a shell in a tab", cases: [.docker: "shell", .kubernetes: "shell"]),
        KeyRow(key: "E", meaning: "a debug shell", cases: [.docker: "debugShell", .kubernetes: "debug"]),
        KeyRow(key: "a", meaning: "ask an agent", cases: [.docker: "askAgent", .kubernetes: "askWhy"]),
        KeyRow(key: "y", meaning: "the raw view (Inspect, YAML)", cases: [.docker: "inspect", .kubernetes: "edit"]),
    ]

    /// Activity's letters are htop's: the one documented exception to the
    /// pair's letters (the doc says why).
    static let activityHtopLetters: Set<String> = ["k", "t", "l", "s", "F", "Z", "u", "P", "M", "T", "N", "I"]

    private func assertRows(_ rows: [KeyRow], file: StaticString = #filePath, line: UInt = #line) {
        for row in rows {
            for (page, expected) in row.cases {
                let typed = DockerKey.typed(of: row.key)
                XCTAssertEqual(page.meaning(of: typed), expected, "\(row.key) on \(page): \(row.meaning)", file: file, line: line)
            }
        }
    }

    func testTheStructuralKeysAreTheSameOnEveryList() {
        assertRows(structural)
    }

    func testDockerAndKubernetesShareTheirVerbsLetters() {
        assertRows(pair)
    }

    /// Where Activity's letter means something else than the pair's, it is
    /// htop's — nowhere else.
    func testActivitysLettersDifferOnlyWhereTheyAreHtops() {
        // The same verb under Activity's own name.
        let sameVerb = ["e": "terminal", "a": "ask"]
        for row in pair {
            guard let activity = Page.activity.meaning(of: row.key), activity != sameVerb[row.key] else { continue }
            XCTAssertTrue(Self.activityHtopLetters.contains(row.key), "Activity's \(row.key) is \(activity), not \(row.meaning), and not one of htop's")
        }
        // The exception's own letters are Activity's, as htop has them.
        XCTAssertEqual(Page.activity.meaning(of: "k"), "stop")
        XCTAssertEqual(Page.activity.meaning(of: "t"), "tree")
        XCTAssertEqual(Page.activity.meaning(of: "F"), "follow")
        XCTAssertEqual(Page.activity.meaning(of: "P"), "sortCPU")
    }

    // MARK: Filter words

    /// Each page's filter names, alias → the key's own name (the help's first).
    private static func meanings<Key: ResourceFilterKey>(_: Key.Type) -> [String: String] {
        var primary: [Key: String] = [:]
        for word in Key.help { if let first = word.names.first, let key = Key.names[first] { primary[key] = first } }
        return Key.names.reduce(into: [:]) { out, entry in out[entry.key] = primary[entry.value] ?? entry.key }
    }

    /// Names that mean two things on two pages, kept when CON-U5 unified
    /// the filters (no old word removed): `s:` is Docker's service and
    /// Kubernetes' status; `is:` is Docker's status beside the others'
    /// flags; on GitOps `status:`, `state:` and `is:` are one word — its
    /// states (failed, drift, paused…) are both. A new one fails here.
    static let filterNamesKeptTwoWays: Set<String> = ["s", "is", "status", "state"]

    func testNoFilterNameMeansTwoThingsAcrossPages() {
        let pages: [(String, [String: String])] = [
            ("Docker", Self.meanings(DockerFilterKey.self)),
            ("Kubernetes", Self.meanings(KubeFilterKey.self)),
            ("GitOps", Self.meanings(KubeGitOpsFilter.Key.self)),
            ("Activity", Self.meanings(ActivityFilterKey.self)),
        ]
        var byName: [String: Set<String>] = [:]
        for (_, names) in pages { for (name, meaning) in names { byName[name, default: []].insert(meaning) } }
        let twoWays = Set(byName.filter { $0.value.count > 1 }.keys)
        XCTAssertEqual(twoWays.subtracting(Self.filterNamesKeptTwoWays), [], "\(byName.filter { twoWays.contains($0.key) })")
        XCTAssertEqual(Self.filterNamesKeptTwoWays.subtracting(twoWays), [], "an exception no longer needed: take it out of the doc and here")
    }

    // MARK: Agent settings

    /// `<feature>.agentAccess` for reads, `<feature>.agentWrites` for
    /// writes asked; the rest are named here, each held when edited outside.
    static let agentSettingsOtherwiseNamed: Set<String> = [
        "browser.agentControl", "api.agentControl",  // stored keys are never renamed (CON-U10)
        "browser.agentHosts", "notes.agentDrawings", "terraform.agentWriteGuard",  // narrower switches beside an access
    ]

    func testAgentSettingsAreNamedAndHeld() {
        let agent = SettingsSchema.all.filter { $0.key.split(separator: ".").last?.hasPrefix("agent") == true }
        XCTAssertFalse(agent.isEmpty)
        for spec in agent {
            let name = spec.key.split(separator: ".").last.map(String.init) ?? ""
            XCTAssertTrue(
                ["agentAccess", "agentWrites"].contains(name) || Self.agentSettingsOtherwiseNamed.contains(spec.key), "\(spec.key): agentAccess or agentWrites")
            XCTAssertTrue(spec.heldWhenEditedOutside, "\(spec.key) is held when settings.json is edited outside")
        }
    }

    // MARK: Words

    /// Rule 11: a command typed into a tab is titled the one way —
    /// "Follow Logs in a Tab", "Shell in a Tab" (CON-U8). The other ways
    /// it was said, as titles in the app's sources; a help's longer
    /// sentence ("Follow its logs in a terminal tab — …") is not a title.
    static let tabTitlesNoLongerSaid = [
        #""Logs? in a Tab"#, #""[^"]*Follow Its Logs in a Tab"#, #""[^"]*Follow in a Terminal Tab"#,
        #""[^"]*Open a Shell in a Tab"#, #""[^"]*Open a Shell on It in a Tab"#, #""[^"]*Log in a Tab"#,
    ]

    func testATabsCommandIsTitledOneWay() throws {
        for (file, said) in try Self.sources(saying: Self.tabTitlesNoLongerSaid) {
            XCTFail("\(file): \(said) — say \"Follow Logs in a Tab\" or \"Shell in a Tab\"")
        }
    }

    /// Rule 10: asking an agent is "Ask Why" for a failure's summary and
    /// "Ask an Agent About <This X>…" otherwise, under one symbol,
    /// `sparkles` (CON-U4). The other ways it was said, and the other two
    /// symbols, anywhere in the app's sources.
    static let askingNoLongerSaid = [
        #""[^"]*Ask an Agent Why"#, #""Ask an Agent…""#, #""Ask an Agent About It"#, #""Ask Agent\b"#, #"label: "Ask""#,
        #""questionmark\.bubble"#, #""bubble\.left\.and\.text\.bubble\.right""#,
    ]

    func testAskingAnAgentIsSaidTwoWays() throws {
        for (file, said) in try Self.sources(saying: Self.askingNoLongerSaid) {
            XCTFail("\(file): \(said) — say \"Ask Why\" or \"Ask an Agent About <This X>…\", under sparkles")
        }
    }

    /// Where the app's sources (not the E2E runner's) say what the
    /// patterns match: the file and the words.
    private static func sources(saying patterns: [String], file: StaticString = #filePath) throws -> [(String, String)] {
        let sources = URL(fileURLWithPath: "\(file)").deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Sources")
        let files = try XCTUnwrap(FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil))
        let expressions = try patterns.map { try NSRegularExpression(pattern: $0) }
        var found: [(String, String)] = []
        var read = 0
        for case let url as URL in files where url.pathExtension == "swift" && !url.path.contains("/OvertermE2E/") {
            let text = try String(contentsOf: url, encoding: .utf8)
            read += 1
            for expression in expressions {
                for match in expression.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
                    found.append((url.lastPathComponent, (text as NSString).substring(with: match.range)))
                }
            }
        }
        XCTAssertGreaterThan(read, 100, "the sources were read")
        return found
    }
}
