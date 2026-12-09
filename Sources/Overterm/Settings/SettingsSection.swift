import AppKit
import Combine
import SwiftUI
import UniformTypeIdentifiers

/// Settings' sections, as in the list on the page's left.
package enum SettingsSection: String, CaseIterable, Identifiable, Sendable {
    case general, appearance, themes, accessibility, terminal, agents, editor, browser, api, notes, database, docker, kubernetes, terraform, activity, disk, clipboard, notifications, shortcuts, about

    package var id: String { rawValue }

    package var title: String {
        switch self {
        case .general: "General"
        case .appearance: "Appearance"
        case .themes: "Themes"
        case .accessibility: "Accessibility"
        case .terminal: "Terminal"
        case .agents: "Agents"
        case .editor: "Editor"
        case .browser: "Browser"
        case .api: "API Client"
        case .notes: "Notes"
        case .database: "Database"
        case .docker: "Docker"
        case .kubernetes: "Kubernetes"
        case .terraform: "Terraform"
        case .activity: "Activity"
        case .disk: "Disk"
        case .clipboard: "Clipboard"
        case .notifications: "Notifications"
        case .shortcuts: "Keyboard Shortcuts"
        case .about: "About"
        }
    }

    package var symbol: String {
        switch self {
        case .general: "gearshape"
        case .appearance: "paintbrush"
        case .themes: "paintpalette"
        case .accessibility: "accessibility"
        case .terminal: "terminal"
        case .agents: "sparkle"
        case .editor: "doc.text"
        case .browser: "globe"
        case .api: "arrow.left.arrow.right"
        case .notes: "note.text"
        case .database: "cylinder.split.1x2"
        case .docker: "shippingbox"
        case .kubernetes: "steeringwheel"
        case .terraform: "square.stack.3d.up"
        case .activity: "cpu"
        case .disk: "internaldrive"
        case .clipboard: "doc.on.clipboard"
        case .notifications: "bell"
        case .shortcuts: "keyboard"
        case .about: "info.circle"
        }
    }

    /// The JSON file its settings live in.
    package var file: String { self == .shortcuts ? "keybindings.json" : "settings.json" }

    /// Whether a search finds something here: the title, a setting, a shortcut.
    @MainActor package func matches(_ query: String) -> Bool {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return true }
        if title.lowercased().contains(query.lowercased()) { return true }
        if self == .shortcuts {
            let rows = Self.shortcutRows(query)
            return !rows.commands.isEmpty || !rows.mouse.isEmpty || !Self.pageKeyRows(query).isEmpty
        }
        if self == .about, Self.aboutWordsMatch(query) { return true }
        return SettingsSchema.specs(in: self).contains { $0.matches(query) }
    }

    /// About's own words — its version, updates and changelog — found by a search.
    package static func aboutWordsMatch(_ query: String) -> Bool {
        let query = query.trimmingCharacters(in: .whitespaces).lowercased()
        return !query.isEmpty && ["version", "update", "changelog", "release"].contains { $0.contains(query) }
    }

    /// About found by its words alone, no setting row of its own matching:
    /// the search's list shows one line for its page, and counts it.
    @MainActor package func aboutPageOnly(_ query: String) -> Bool {
        guard self == .about, matches(query) else { return false }
        let query = query.trimmingCharacters(in: .whitespaces)
        let titled = title.lowercased().contains(query.lowercased())
        return !titled && !SettingsSchema.specs(in: self).contains { $0.matches(query) }
    }

    /// Keyboard Shortcuts' rows a search shows — the commands and the
    /// mouse's gestures, every one when the section's title matches —, the
    /// query trimmed: one list for the rows and their count.
    @MainActor package static func shortcutRows(_ query: String) -> (commands: [KeyCommand], mouse: [Shortcut]) {
        let query = query.trimmingCharacters(in: .whitespaces)
        let titled = !query.isEmpty && SettingsSection.shortcuts.title.lowercased().contains(query.lowercased())
        return (KeyCommands.all.filter { titled || $0.matches(query) }, Shortcuts.mouse.filter { titled || $0.matches(query) })
    }

    /// The pages' own keys Keyboard Shortcuts lists, read only (SET-G4): a
    /// heading for each page's group of keys ("Docker page · Keys in the
    /// list"), the rows a search finds — every one of a group whose
    /// heading matches, or when the section's own title does.
    @MainActor package static func pageKeyRows(_ query: String, pages: [KeySheet.PageKeys] = KeySheet.pageKeys) -> [PageKeyGroup] {
        let query = query.trimmingCharacters(in: .whitespaces)
        let titled = !query.isEmpty && SettingsSection.shortcuts.title.lowercased().contains(query.lowercased())
        return pages.flatMap { page in
            page.groups().compactMap { group in
                let heading = "\(page.page) page · \(group.title)"
                let all = titled || query.isEmpty || heading.lowercased().contains(query.lowercased())
                let rows = group.rows.map { Shortcut(title: $0.title, keys: $0.key) }.filter { all || $0.matches(query) }
                return rows.isEmpty ? nil : PageKeyGroup(heading: heading, rows: rows)
            }
        }
    }

    /// How many rows a search shows here (SET-U5): its settings — every one
    /// when the section's own title matches —, Keyboard Shortcuts' commands
    /// and gestures, and About's page as one when only its words match. 0
    /// with no search.
    @MainActor package func matchCount(_ query: String) -> Int {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty, matches(query) else { return 0 }
        let titled = title.lowercased().contains(query.lowercased())
        if self == .shortcuts {
            let rows = Self.shortcutRows(query)
            return rows.commands.count + rows.mouse.count + Self.pageKeyRows(query).reduce(0) { $0 + $1.rows.count }
        }
        let rows = SettingsSchema.specs(in: self).filter { titled || $0.matches(query) }.count
        return rows + (aboutPageOnly(query) ? 1 : 0)
    }
}

/// One page's group of keys as Keyboard Shortcuts lists them, read only (SET-G4).
package struct PageKeyGroup: Identifiable, Equatable {
    package let heading: String
    package let rows: [Shortcut]
    package var id: String { heading }
}
