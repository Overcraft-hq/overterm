import Foundation

/// Settings' search worked out once a query (SET-U5): what the page shows
/// for it — the sections, their rows by group, each section's count,
/// Keyboard Shortcuts' commands, gestures and pages' keys. The rules are
/// `SettingsSection`'s (`matches`, `matchCount`, `shortcutRows`,
/// `pageKeyRows`), read once over text lowercased once: the page asked
/// those for every section on every redraw, every keystroke, lowercasing
/// every field of every setting and command each time.
package struct SettingsSearchIndex {
    private struct Entry<Item> {
        let item: Item
        /// Its searchable fields, lowercased.
        let fields: [String]
        func matches(_ query: String) -> Bool { query.isEmpty || fields.contains { $0.contains(query) } }
    }

    private struct PageGroup {
        let heading: String
        let lowered: String
        let rows: [Entry<Shortcut>]
    }

    private let specs: [SettingsSection: [Entry<SettingSpec>]]
    private let commands: [Entry<KeyCommand>]
    private let commandGroups: [String]
    private let mouse: [Entry<Shortcut>]
    private let pages: [PageGroup]

    /// Every searchable text read once. None of it is a key as bound now
    /// (`SettingSpec.searchFields`): a rebinding leaves it as it was.
    @MainActor
    package static func make() -> SettingsSearchIndex {
        SettingsSearchIndex(
            specs: SettingsSchema.all, commands: KeyCommands.all, commandGroups: KeyCommands.groups, mouse: Shortcuts.mouse, pages: KeySheet.pageKeys)
    }

    package init(specs: [SettingSpec], commands: [KeyCommand], commandGroups: [String], mouse: [Shortcut], pages: [KeySheet.PageKeys]) {
        var bySection: [SettingsSection: [Entry<SettingSpec>]] = [:]
        for spec in specs { bySection[spec.section, default: []].append(Entry(item: spec, fields: spec.searchFields)) }
        self.specs = bySection
        self.commands = commands.map { Entry(item: $0, fields: $0.searchFields) }
        self.commandGroups = commandGroups
        self.mouse = mouse.map { Entry(item: $0, fields: $0.searchFields) }
        self.pages = pages.flatMap { page in
            page.groups().map { group in
                let heading = "\(page.page) page · \(group.title)"
                let rows = group.rows.map { Shortcut(title: $0.title, keys: $0.key) }.map { Entry(item: $0, fields: $0.searchFields) }
                return PageGroup(heading: heading, lowered: heading.lowercased(), rows: rows)
            }
        }
    }

    /// What the page shows for `query`, trimmed as every rule trims it.
    package func results(for query: String) -> SettingsSearchResults {
        let trimmed = query.trimmingCharacters(in: .whitespaces)
        let lowered = trimmed.lowercased()
        let searching = !lowered.isEmpty
        func titled(_ section: SettingsSection) -> Bool { searching && section.title.lowercased().contains(lowered) }

        // Keyboard Shortcuts' rows: every one when its title matches.
        let shortcutsTitled = titled(.shortcuts)
        let matchedCommands = commands.filter { shortcutsTitled || $0.matches(lowered) }.map(\.item)
        let matchedMouse = mouse.filter { shortcutsTitled || $0.matches(lowered) }.map(\.item)
        let pageKeys: [PageKeyGroup] = pages.compactMap { group in
            let all = shortcutsTitled || !searching || group.lowered.contains(lowered)
            let rows = group.rows.filter { all || $0.matches(lowered) }.map(\.item)
            return rows.isEmpty ? nil : PageKeyGroup(heading: group.heading, rows: rows)
        }
        let byGroup = Dictionary(grouping: matchedCommands, by: \.group)
        let commandGroups = self.commandGroups.compactMap { group in byGroup[group].map { SettingsSearchResults.CommandGroup(title: group, commands: $0) } }

        var sections: [SettingsSection] = []
        var rows: [SettingsSection: [SettingSpec]] = [:]
        var groups: [SettingsSection: [SettingsSearchResults.SpecGroup]] = [:]
        var counts: [SettingsSection: Int] = [:]
        var aboutPageOnly = false
        for section in SettingsSection.allCases {
            let isTitled = titled(section)
            let own = (specs[section] ?? []).filter { isTitled || $0.matches(lowered) }.map(\.item)
            rows[section] = own
            groups[section] = SettingsSearchResults.SpecGroup.grouped(own)
            let matches: Bool
            if !searching || isTitled {
                matches = true
            } else if section == .shortcuts {
                matches = !matchedCommands.isEmpty || !matchedMouse.isEmpty || !pageKeys.isEmpty
            } else if section == .about, SettingsSection.aboutWordsMatch(trimmed) {
                matches = true
            } else {
                matches = !own.isEmpty
            }
            if matches { sections.append(section) }
            guard searching, matches else { continue }
            if section == .shortcuts {
                counts[section] = matchedCommands.count + matchedMouse.count + pageKeys.reduce(0) { $0 + $1.rows.count }
            } else {
                // About found by its words alone: its page, one row.
                let pageOnly = section == .about && !isTitled && own.isEmpty
                if pageOnly { aboutPageOnly = true }
                counts[section] = own.count + (pageOnly ? 1 : 0)
            }
        }
        return SettingsSearchResults(
            query: trimmed, sections: sections, rows: rows, groups: groups, counts: counts, aboutPageOnly: aboutPageOnly, commands: matchedCommands,
            commandGroups: commandGroups, mouse: matchedMouse, pageKeys: pageKeys)
    }
}

/// One query's answer: what the Settings page draws, read without
/// working anything out again (`SettingsSearchIndex.results`).
package struct SettingsSearchResults {
    /// A section's settings under one of its groups, in the schema's order.
    package struct SpecGroup: Identifiable {
        package let title: String
        package let specs: [SettingSpec]
        package var id: String { title }

        /// Groups in the order their first setting comes.
        static func grouped(_ specs: [SettingSpec]) -> [SpecGroup] {
            var order: [String] = []
            var members: [String: [SettingSpec]] = [:]
            for spec in specs {
                if members[spec.group] == nil { order.append(spec.group) }
                members[spec.group, default: []].append(spec)
            }
            return order.map { SpecGroup(title: $0, specs: members[$0] ?? []) }
        }
    }

    /// Keyboard Shortcuts' commands of one group, in `KeyCommands.groups`' order.
    package struct CommandGroup: Identifiable {
        package let title: String
        package let commands: [KeyCommand]
        package var id: String { title }
    }

    /// The query, trimmed.
    package let query: String
    /// The sections with something for it; every one with no query.
    package let sections: [SettingsSection]
    /// Each section's settings it shows: every one with no query, or when the section's title matches.
    package let rows: [SettingsSection: [SettingSpec]]
    package let groups: [SettingsSection: [SpecGroup]]
    let counts: [SettingsSection: Int]
    /// About found by its words alone: the list's one line for its page.
    package let aboutPageOnly: Bool
    package let commands: [KeyCommand]
    package let commandGroups: [CommandGroup]
    package let mouse: [Shortcut]
    package let pageKeys: [PageKeyGroup]

    package var searching: Bool { !query.isEmpty }

    /// How many rows it shows in `section` (`SettingsSection.matchCount`); 0 with no query.
    package func count(_ section: SettingsSection) -> Int { counts[section] ?? 0 }

    package func groups(in section: SettingsSection) -> [SpecGroup] { groups[section] ?? [] }
}
