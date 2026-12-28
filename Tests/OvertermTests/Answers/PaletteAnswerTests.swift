import XCTest

@testable import Overterm
@testable import OvertermCore

/// ⌘K for the Rust side (`SharedAnswers`, docs/rust-answers.md): how rows are
/// ranked, what a command's row says of its key, what a setting's row says,
/// and the command history — what is kept, how it is ranked and browsed.
/// Every command and folder is made up.
@MainActor
final class PaletteAnswerTests: XCTestCase {
    func testWords() {
        let titles = ["New Tab", "  Settings…  ", "Open...", "ÇAĞRI", "Find…  ", "", "…"]
        SharedAnswers.check("palette", "normalized", titles.map { .init($0, PaletteCommands.normalized($0)) })
        let subtitles = [
            "Worktree + branch + agent  ⇧⌘N", "Plain", "Ends in F12", "Ends in ⌘F12", "  ⌥⌘G", "⌃⌥⇧⌘K", "Key in ⌘K the middle", "Two  ⌘K ⌘L", "",
            "F5", "Shift ⇧", "x ⌘",
        ]
        SharedAnswers.check("palette", "stripping-key", subtitles.map { .init($0, PaletteCommands.strippingKey($0)) })
        var subtitled: [SharedAnswers.Case] = []
        for subtitle in [nil, "", "What it does", "What it does  ⇧⌘N", "⌘K"] as [String?] {
            for key in [nil, "", "⌘T", "⌃⌘G"] as [String?] {
                subtitled.append(
                    .init(
                        ["subtitle": subtitle ?? NSNull(), "key": key ?? NSNull()] as [String: Any],
                        PaletteCommands.subtitle(subtitle, key: key) ?? NSNull()))
            }
        }
        SharedAnswers.check("palette", "subtitle", subtitled)
        let values: [(String, SettingValue?)] = [
            ("on", .bool(true)), ("off", .bool(false)), ("int", .int(14)), ("negative", .int(-3)), ("double", .double(1.5)),
            ("whole double", .double(12)), ("empty string", .string("")), ("string", .string("Dracula")),
            ("long string", .string(String(repeating: "abcdefghij", count: 5))), ("forty", .string(String(repeating: "x", count: 40))),
            ("empty list", .list([])), ("list", .list(["a", "b"])), ("long list", .list(["a", "b", "c", "d", "e"])),
            ("entries", .entries(["prod": ["class": .string("production")]])),
            ("two entries", .entries(["a": [:], "b": [:]])), ("records", .records([["title": "x"], ["title": "y"]])), ("none", nil),
        ]
        SharedAnswers.check("palette", "describe", values.map { .init($0.0, PaletteCommands.describe($0.1)) })
    }

    func testACommandsRowSaysItsKeyAsBoundNow() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("palette-keys-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = dir.appendingPathComponent("keybindings.json")
        let files = [
            "none": nil,
            "changed": """
            [
              { "key": "cmd+shift+y", "command": "tabs.new" },
              { "key": "cmd+j d", "command": "splits.down" },
              { "key": "cmd+j b", "command": "git.fetch" },
              { "key": "cmd+k", "command": "-palette.show" }
            ]
            """,
        ]
        var cases: [SharedAnswers.Case] = []
        for (name, text) in files.sorted(by: { $0.key < $1.key }) {
            try? FileManager.default.removeItem(at: url)
            if let text { try text.write(to: url, atomically: true, encoding: .utf8) }
            let keys = Keybindings(url: url, ghosttyDefault: { _ in nil }, watch: false)
            var shown: [String: Any] = [:]
            for command in KeyCommands.all { shown[command.id] = keys.display(for: command) ?? NSNull() }
            cases.append(.init(["file": name, "text": text ?? NSNull()] as [String: Any], shown))
        }
        SharedAnswers.check("palette", "command-keys", cases)
    }

    private struct Row {
        let id: String
        let group: PaletteItem.Group
        let title: String
        var subtitle: String? = nil
        var keywords: String? = nil
    }

    private static let rows: [Row] = [
        Row(id: "a.newClaude", group: .action, title: "New Claude Tab", subtitle: "An agent  ⌥⌘C"),
        Row(id: "a.previousColumn", group: .action, title: "Previous Column"),
        Row(id: "a.changes", group: .action, title: "Changes", subtitle: "The changes pane"),
        Row(id: "s.vim", group: .setting, title: "Vim mode", subtitle: "Editor ▸ Keys — Off", keywords: "editor.vimMode"),
        Row(id: "s.gutter", group: .setting, title: "Changes", subtitle: "Editor ▸ Gutter — On", keywords: "editor.gutterChanges"),
        Row(id: "s.font", group: .setting, title: "Font size", subtitle: "Appearance ▸ Font — 13", keywords: "terminal.fontSize font-size"),
        Row(id: "h.1", group: .history, title: "npm run build -- --no-cache --log-level=verbose"),
        Row(id: "h.2", group: .history, title: "git status"),
        Row(id: "w.1", group: .webHistory, title: "Vim cheat sheet", subtitle: "vim.rtorr.com"),
        Row(id: "t.1", group: .theme, title: "Vimbones", subtitle: "Theme — Light"),
        Row(id: "tab.1", group: .tab, title: "server", subtitle: "~/code/app"),
        Row(id: "sel.1", group: .selection, title: "Stop", subtitle: "the container"),
        Row(id: "c.1", group: .container, title: "postgres", subtitle: "Docker — running"),
        Row(id: "n.1", group: .note, title: "Changes to make", subtitle: "Note"),
    ]

    func testRowsAreRanked() {
        let model = PaletteModel()
        model.reset(
            with: Self.rows.map { row in
                var item = PaletteItem(id: row.id, group: row.group, title: row.title, subtitle: row.subtitle, symbol: "x") { _, _ in }
                item.keywords = row.keywords
                return item
            })
        let queries = ["", "vim", "VIM", " vim ", "changes", "ncl", "st", "font-size", "editor", "zzz", "git", "c", "post", "the"]
        let scopes: [PaletteItem.Group?] = [nil, .action, .setting, .history, .container]
        var cases: [SharedAnswers.Case] = []
        for scope in scopes {
            for query in queries {
                model.scope = scope
                model.query = query
                let counts = ([nil] + PaletteItem.Group.allCases).map { group -> [Any] in [group?.rawValue ?? NSNull(), model.count(of: group)] }
                cases.append(
                    .init(
                        ["scope": scope?.rawValue ?? NSNull(), "query": query] as [String: Any],
                        ["ids": model.results.map(\.id), "counts": counts] as [String: Any]))
            }
        }
        SharedAnswers.check("palette", "rank", cases)
        SharedAnswers.check(
            "palette", "rows",
            [.init("rows", Self.rows.map { ["id": $0.id, "group": $0.group.rawValue, "title": $0.title, "subtitle": $0.subtitle ?? NSNull(), "keywords": $0.keywords ?? NSNull()] as [String: Any] })])
    }

    // MARK: History

    static let now = Date(timeIntervalSince1970: 1_800_000_000)

    private static func entry(_ command: String, folder: String?, exit: Int?, seconds: Double?, hoursAgo: Double, runs: Int) -> HistoryEntry {
        HistoryEntry(command: command, folder: folder, exit: exit, seconds: seconds, lastRun: now.addingTimeInterval(-hoursAgo * 3600), runs: runs)
    }

    private static let entries: [HistoryEntry] = [
        entry("git status", folder: "/code/app", exit: 0, seconds: 0.2, hoursAgo: 0.1, runs: 40),
        entry("npm run build", folder: "/code/app", exit: 1, seconds: 48, hoursAgo: 2, runs: 3),
        entry("npm run build", folder: "/code/other", exit: 0, seconds: 61, hoursAgo: 30, runs: 1),
        entry("make test", folder: "/code/app/sub", exit: 2, seconds: 3700, hoursAgo: 200, runs: 25),
        entry("cargo test", folder: "/code", exit: nil, seconds: nil, hoursAgo: 0, runs: 1),
        entry("ls -la", folder: nil, exit: nil, seconds: nil, hoursAgo: 0, runs: 1),
        entry("docker compose up", folder: "/code/app-2", exit: 0, seconds: 9.96, hoursAgo: 0, runs: 1),
        entry("git stash", folder: "/code/app", exit: 0, seconds: 0.04, hoursAgo: 0, runs: 1),
    ]

    private static func json(_ entry: HistoryEntry) -> [String: Any] {
        [
            "command": entry.command, "folder": entry.folder ?? NSNull(), "exit": entry.exit ?? NSNull(), "seconds": entry.seconds ?? NSNull(),
            "hoursAgo": now.timeIntervalSince(entry.lastRun) / 3600, "runs": entry.runs,
        ]
    }

    func testHistoryIsRankedAndBrowsed() {
        var ranks: [SharedAnswers.Case] = []
        for query in ["", "git", "build", "npm", "t", "zzz", "dcu"] {
            for folder in [nil, "/code/app", "/code", "/elsewhere"] as [String?] {
                for limit in [3, 12] {
                    let found = CommandHistory.rank(Self.entries, query: query, folder: folder, now: Self.now, limit: limit)
                    ranks.append(
                        .init(
                            ["query": query, "folder": folder ?? NSNull(), "limit": limit] as [String: Any],
                            found.map { [$0.command, $0.folder ?? NSNull()] as [Any] }))
                }
            }
        }
        SharedAnswers.check("palette", "history-rank", ranks)
        var browsed: [SharedAnswers.Case] = []
        for text in ["", "npm", "RUN BUILD", "git st", "zzz"] {
            for failedOnly in [false, true] {
                for thisCheckout in [false, true] {
                    for checkout in [nil, "/code/app", "/code/app/", "/"] as [String?] {
                        let filter = HistoryFilter(text: text, failedOnly: failedOnly, thisCheckout: thisCheckout)
                        let found = CommandHistory.browse(Self.entries, filter: filter, checkout: checkout)
                        browsed.append(
                            .init(
                                ["text": text, "failedOnly": failedOnly, "thisCheckout": thisCheckout, "checkout": checkout ?? NSNull()] as [String: Any],
                                found.map { [$0.command, $0.folder ?? NSNull()] as [Any] }))
                    }
                }
            }
        }
        SharedAnswers.check("palette", "history-browse", browsed)
        SharedAnswers.check("palette", "history-entries", [.init("entries", Self.entries.map(Self.json))])
        SharedAnswers.check(
            "palette", "history-words",
            Self.entries.enumerated().map { index, entry in
                .init(index, ["outcome": entry.outcome, "duration": entry.duration ?? NSNull(), "failed": entry.failed, "ago": entry.ago(Self.now)] as [String: Any])
            })
        var inside: [SharedAnswers.Case] = []
        for folder in [nil, "/a/app", "/a/app/sub", "/a/app-2", "/a", "/", "/b"] as [String?] {
            for checkout in ["/a/app", "/a/app/", "/", "/a"] {
                inside.append(.init(["folder": folder ?? NSNull(), "checkout": checkout] as [String: Any], CommandHistory.isInside(folder, checkout)))
            }
        }
        SharedAnswers.check("palette", "is-inside", inside)
        let lines = [": 1699999999:0;git status", "git status", "  : 1:0;  ls  ", ":no semicolon", ";", ": 1:0;", "  plain  "]
        SharedAnswers.check("palette", "unextended", lines.map { .init($0, CommandHistory.unextended($0)) })
        let commands = [
            "git status", "mysql -pgizli", "export TOKEN=abc123", "psql --password x", "curl https://user:pw@example.com",
            "curl -H 'Authorization: Bearer abc'", "curl -H \"x-api-key: 1\"", "echo cookie: x", "ls -la", "gh auth status",
            "AWS_SECRET_ACCESS_KEY=abc aws s3 ls", "docker login -u me -p secret",
        ]
        SharedAnswers.check("palette", "carries-secret", commands.map { .init($0, CommandHistory.carriesSecret($0)) })
    }

    func testTheShellsHistoryIsReadOnce() throws {
        let files = [
            "git status\nls\ngit status\nmake\n", ": 1699999999:0;git log\n: 1700000000:0;ls -la\n: 1700000001:0;git log\n", "", "\n\n",
            "export TOKEN=abc\ncargo build\n" + String(repeating: "x", count: 400) + "\n", "a\r\nb\r\n",
        ]
        var cases: [SharedAnswers.Case] = []
        for text in files {
            for limit in [1, 2000] {
                let dir = FileManager.default.temporaryDirectory.appendingPathComponent("palette-history-\(UUID().uuidString)")
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                defer { try? FileManager.default.removeItem(at: dir) }
                let url = dir.appendingPathComponent(".zsh_history")
                try text.write(to: url, atomically: true, encoding: .utf8)
                let read = CommandHistory.fromShellHistory(file: url, now: Self.now, limit: limit)
                cases.append(.init(["text": text, "limit": limit] as [String: Any], read.map(\.command)))
            }
        }
        SharedAnswers.check("palette", "shell-history", cases)
    }

    // MARK: Settings

    func testEverySettingIsARow() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("palette-settings-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let items = PaletteSettings.items(settings: settings) { _ in }
        SharedAnswers.check(
            "palette", "setting-rows",
            zip(SettingsSchema.all, items).map { spec, item in
                .init(
                    spec.key,
                    [
                        "id": item.id, "title": item.title, "subtitle": item.subtitle ?? NSNull(), "keywords": item.keywords ?? NSNull(),
                        "guarded": PaletteSettings.isGuarded(spec), "verb": item.verb ?? NSNull(), "alternate": item.alternate ?? NSNull(),
                    ] as [String: Any])
            })
    }
}
