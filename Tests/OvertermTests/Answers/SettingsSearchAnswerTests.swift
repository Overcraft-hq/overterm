import XCTest

@testable import Overterm

/// Settings' search (`SettingsSearchIndex`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): over every setting, every
/// command and the mouse's gestures, and pages' keys given here — the pages'
/// own lists are their features' — what the page shows for each query.
@MainActor
final class SettingsSearchAnswerTests: XCTestCase {
    static let pages: [KeySheet.PageKeys] = [
        KeySheet.PageKeys(page: "Docker") {
            [
                KeySheetGroup(
                    title: "Keys in the list", rows: [KeySheetRow(key: "↩", title: "Open the detail"), KeySheetRow(key: "x", title: "Stop")]),
                KeySheetGroup(title: "Anywhere in the window", rows: [KeySheetRow(key: "⌘F", title: "Filter the list")]),
            ]
        },
        KeySheet.PageKeys(page: "Kubernetes") {
            [KeySheetGroup(title: "Logs", rows: [KeySheetRow(key: "f", title: "Follow"), KeySheetRow(key: "no key", title: "Wrap lines")])]
        },
    ]

    static let queries = [
        "", "   ", "font", "FONT", " Font ", "theme", "themes", "about", "version", "upd", "release", "keyboard", "shortcuts", "tab", "tabs",
        "docker", "docker page", "filter", "follow", "logs", "no key", "click", "⌘-click", "three fingers", "agent", "api", "api client",
        "terminal", "cursor", "general.", "sidebar", "toggle sidebar", "zoom editor", "kubernetes", "production", "zzz", "é", "%@", "·",
        "page · keys", "editor", "git", "window", "notifications", "clipboard", "disk", "a", "\tfont", "font\n",
    ]

    func testWhatTheSearchShows() {
        let index = SettingsSearchIndex(
            specs: SettingsSchema.all, commands: KeyCommands.all, commandGroups: KeyCommands.groups, mouse: Shortcuts.mouse, pages: Self.pages)
        let cases = Self.queries.map { query in
            let results = index.results(for: query)
            var rows: [String: Any] = [:]
            var groups: [String: Any] = [:]
            var counts: [String: Any] = [:]
            for section in SettingsSection.allCases {
                let own = results.rows[section] ?? []
                if !own.isEmpty { rows[section.rawValue] = own.map(\.key) }
                let grouped = results.groups(in: section)
                if !grouped.isEmpty { groups[section.rawValue] = grouped.map { [$0.title, $0.specs.count] as [Any] } }
                if results.count(section) > 0 { counts[section.rawValue] = results.count(section) }
            }
            let answer: [String: Any] = [
                "query": results.query, "searching": results.searching, "sections": results.sections.map(\.rawValue), "rows": rows,
                "groups": groups, "counts": counts, "about-page-only": results.aboutPageOnly, "commands": results.commands.map(\.id),
                "command-groups": results.commandGroups.map { [$0.title, $0.commands.map(\.id)] as [Any] },
                "mouse": results.mouse.map(\.title), "page-keys": results.pageKeys.map { [$0.heading, $0.rows.map { [$0.keys, $0.title] }] as [Any] },
            ]
            return SharedAnswers.Case(["query": query], answer)
        }
        SharedAnswers.check("settings", "search", cases)
    }
}
