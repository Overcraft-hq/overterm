import Foundation

/// The welcome sheet a fresh install opens with, once (onboarding, asked
/// for by the owner while trying 1.6.9): which panels the person uses and
/// which theme, picked before anything else. Every choice is the setting
/// itself, written as it is ticked — Continue only closes the sheet — so
/// there is nothing to save, and Settings changes each one later. The
/// sidebar's Start card stays as it is; the sheet comes first, and only
/// on a fresh install's first launch (`Start.welcomeKey`). Pure: the
/// words and the theme rules; `Start` writes, `WelcomeView` draws.
package enum Welcome {
    /// The panels offered, the tools first: every optional panel, each its own switch.
    package static let panels: [SidebarPanel] = [.docker, .kubernetes, .terraform, .database, .api, .notes, .browser, .sessions, .snippets, .tabs]

    package static let title = "Welcome to Overterm"
    package static let panelsTitle = "What do you use?"
    package static let panelsLine = "Pick the panels for your sidebar. Settings changes them any time."
    package static let looking = "Looking for your tools on this Mac…"
    package static let notFound = "Not found on this Mac"
    package static let themeTitle = "How should it look?"
    package static let moreThemes = "More Themes…"
    package static let checkSetup = "Check Setup…"
    package static let done = "Continue"

    /// One line under a panel's name: what it is for.
    package static func line(of panel: SidebarPanel) -> String {
        switch panel {
        case .docker: "Containers, images and Compose stacks"
        case .kubernetes: "Clusters, pods, logs and port-forwards"
        case .terraform: "Plans and applies, production guarded"
        case .database: "Postgres, MySQL, Redis, MongoDB, Kafka and more"
        case .api: "Requests in Bruno's files, gRPC and GraphQL"
        case .notes: "Your Obsidian vault beside the terminal"
        case .sessions: "Your agents' conversations, to pick back up"
        case .snippets: "Commands you keep, typed in with a key"
        case .tabs: "Every tab down a column, with its branch, pull request and ports"
        case .browser: "Every page this window can show, its servers and pinned addresses"
        case .files, .git: panel.title
        }
    }

    /// The three looks offered: the bundled Catppuccin pair, following
    /// macOS or held to one side. Settings ▸ Themes has every other theme.
    package enum ThemeChoice: String, CaseIterable, Sendable {
        case system, dark, light

        package var title: String {
            switch self {
            case .system: "Match macOS"
            case .dark: "Dark"
            case .light: "Light"
            }
        }

        /// The themes its preview draws: one, or the dark and the light half.
        package var themes: [String] {
            switch self {
            case .system: [FreshInstall.darkTheme, FreshInstall.lightTheme]
            case .dark: [FreshInstall.darkTheme]
            case .light: [FreshInstall.lightTheme]
            }
        }

        /// The settings it writes, as Settings ▸ Themes writes them: a
        /// theme, and following macOS on or off (off is the default, nil).
        /// The light side is left as it is unless macOS is followed.
        package var settings: [(key: String, value: SettingValue?)] {
            switch self {
            case .system:
                [
                    ("appearance.theme", .string(FreshInstall.darkTheme)), ("appearance.themeLight", .string(FreshInstall.lightTheme)),
                    ("appearance.followSystemAppearance", .bool(true)),
                ]
            case .dark: [("appearance.theme", .string(FreshInstall.darkTheme)), ("appearance.followSystemAppearance", nil)]
            case .light: [("appearance.theme", .string(FreshInstall.lightTheme)), ("appearance.followSystemAppearance", nil)]
            }
        }

        /// The choice the settings amount to, if one of the three: nil for
        /// any other theme, or none set (the Ghostty config's then).
        package static func current(dark: String, light: String, follows: Bool) -> ThemeChoice? {
            if follows { return dark == FreshInstall.darkTheme && light == FreshInstall.lightTheme ? .system : nil }
            switch dark {
            case FreshInstall.darkTheme: return .dark
            case FreshInstall.lightTheme: return .light
            default: return nil
            }
        }
    }

    /// Under the three when none of them is in force: what is, and that
    /// picking one here overrides it. Nil when one of the three is.
    package static func themeNote(_ theme: StartText.Theme) -> String? {
        guard ThemeChoice.current(dark: theme.dark, light: theme.light, follows: theme.follows) == nil else { return nil }
        if theme.dark.isEmpty, theme.ghosttyConfig { return "Your Ghostty config sets the theme now; one picked here is used instead." }
        if theme.dark.isEmpty { return nil }
        return "Now: \(theme.follows && !theme.light.isEmpty ? "\(theme.dark) / \(theme.light)" : theme.dark)."
    }
}
