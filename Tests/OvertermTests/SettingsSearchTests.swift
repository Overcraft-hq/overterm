import XCTest

@testable import Overterm
@testable import OvertermCore

/// Settings' search worked out once a query (SET-U5): the same sections,
/// rows, counts and shortcut rows as `SettingsSection`'s rules say, from
/// text lowercased once.
@MainActor
final class SettingsSearchTests: XCTestCase {
    private let queries = [
        "", "   ", "theme", "Theme", "  split ", "kubeconfig", "kubectl", "reduce motion", "voiceover", "changelog", "updates", "version",
        "docker page", "cordon", "keyboard", "about", "open files zoomed", "zoom editor", "drag", "zzzz-nothing", "t", "e", ".",
    ]

    /// Every query answers what the section-by-section rules answer.
    func testTheIndexAnswersAsTheRulesDo() {
        let index = SettingsSearchIndex.make()
        for query in queries {
            let results = index.results(for: query)
            XCTAssertEqual(results.query, query.trimmingCharacters(in: .whitespaces), query)
            XCTAssertEqual(results.sections, SettingsSection.allCases.filter { $0.matches(query) }, query)
            for section in SettingsSection.allCases {
                XCTAssertEqual(results.count(section), section.matchCount(query), "\(query) \(section)")
                guard section != .shortcuts else { continue }
                let trimmed = query.trimmingCharacters(in: .whitespaces).lowercased()
                let titled = !trimmed.isEmpty && section.title.lowercased().contains(trimmed)
                let expected = SettingsSchema.specs(in: section).filter { titled || $0.matches(query) }
                XCTAssertEqual(results.rows[section]?.map(\.key) ?? [], expected.map(\.key), "\(query) \(section)")
                // A group's settings may stand apart in the schema: together on the page, where its first one comes.
                var titles: [String] = []
                for spec in expected where !titles.contains(spec.group) { titles.append(spec.group) }
                let grouped = titles.flatMap { title in expected.filter { $0.group == title }.map(\.key) }
                XCTAssertEqual(results.groups(in: section).flatMap { $0.specs.map(\.key) }, grouped, "\(query) \(section): grouped, in order")
            }
            XCTAssertEqual(results.aboutPageOnly, SettingsSection.about.aboutPageOnly(query), query)
            let shortcuts = SettingsSection.shortcutRows(query)
            XCTAssertEqual(results.commands.map(\.id), shortcuts.commands.map(\.id), query)
            XCTAssertEqual(results.mouse, shortcuts.mouse, query)
            XCTAssertEqual(results.pageKeys, SettingsSection.pageKeyRows(query), query)
            let grouped = KeyCommands.groups.flatMap { group in shortcuts.commands.filter { $0.group == group }.map(\.id) }
            XCTAssertEqual(results.commandGroups.flatMap { $0.commands.map(\.id) }, grouped, "\(query): commands by group")
        }
    }

    func testNoQueryShowsEverythingAndCountsNothing() {
        let results = SettingsSearchIndex.make().results(for: "")
        XCTAssertFalse(results.searching)
        XCTAssertEqual(results.sections, SettingsSection.allCases)
        XCTAssertTrue(SettingsSection.allCases.allSatisfy { results.count($0) == 0 })
        XCTAssertEqual(results.rows[.general]?.count, SettingsSchema.specs(in: .general).count)
        XCTAssertEqual(results.commands.count, KeyCommands.all.count)
        XCTAssertEqual(results.mouse, Shortcuts.mouse)
    }

    /// The rules on a made-up schema: title, help, key, group and section
    /// matched in any case; a section's title brings every row; groups in
    /// the order their first setting comes.
    func testItsOwnInputs() {
        let specs = [
            SettingSpec(key: "a.one", section: .general, group: "First", title: "Alpha Thing", kind: .toggle, defaultValue: .bool(true)),
            SettingSpec(key: "a.two", section: .general, group: "Second", title: "Beta", help: "Says GAMMA.", kind: .toggle, defaultValue: .bool(true)),
            SettingSpec(key: "a.three", section: .general, group: "First", title: "Delta", kind: .toggle, defaultValue: .bool(true)),
            SettingSpec(key: "t.one", section: .terminal, group: "Shell", title: "Epsilon", kind: .toggle, defaultValue: .bool(true)),
        ]
        let commands = [KeyCommand("x.split", "Split Right", group: "Panes"), KeyCommand("x.new", "New Tab", group: "Tabs")]
        let mouse = [Shortcut(title: "Rename a tab", keys: "Double-click")]
        let index = SettingsSearchIndex(specs: specs, commands: commands, commandGroups: ["Tabs", "Panes"], mouse: mouse, pages: [])

        let gamma = index.results(for: " gamma ")
        XCTAssertEqual(gamma.sections, [.general])
        XCTAssertEqual(gamma.rows[.general]?.map(\.key), ["a.two"])
        XCTAssertEqual(gamma.count(.general), 1)

        let first = index.results(for: "FIRST")
        XCTAssertEqual(first.groups(in: .general).map(\.title), ["First"])
        XCTAssertEqual(first.groups(in: .general).first?.specs.map(\.key), ["a.one", "a.three"])

        let terminal = index.results(for: "termin")
        XCTAssertEqual(terminal.rows[.terminal]?.map(\.key), ["t.one"], "the section's title: every row")
        XCTAssertEqual(terminal.count(.terminal), 1)

        let tab = index.results(for: "tab")
        XCTAssertEqual(tab.commands.map(\.id), ["x.new"])
        XCTAssertEqual(tab.mouse, mouse)
        XCTAssertEqual(tab.count(.shortcuts), 2)
        XCTAssertTrue(tab.sections.contains(.shortcuts))

        let all = index.results(for: "keyboard")
        XCTAssertEqual(all.commandGroups.map(\.title), ["Tabs", "Panes"], "Keyboard Shortcuts' title: every command, by group")
        XCTAssertEqual(all.count(.shortcuts), 3)
    }
}
