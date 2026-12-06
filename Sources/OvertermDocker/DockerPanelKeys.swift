import Foundation

/// The rail's Docker panel's keys while the sidebar has the keyboard
/// (DOCK-U4) — never the terminal's: ↑↓ (k j) walk the rows, ← (h) folds a
/// project and → unfolds it, ↩ opens the row on the right (a container, a
/// project; a test run on the page), `l` `y` `f` a container's Logs,
/// Inspect and Files there, `m` (⇧F10) the row's menu, `?` these keys —
/// and the page's own letters for the row's verbs (`DockerKey`: `s`
/// start/stop, `r` restart, `e` a shell, `u` up, `D` down…), each the
/// row's menu item, greyed ones saying why. Esc is the sidebar's: back to
/// the terminal. Pure.
package enum DockerPanelKey: Equatable {
    case up, down, fold, unfold, open, logs, inspect, files, menu, help
    /// A verb of the row's, by the key its menu item names (`ResourceVerb.key`).
    case verb(String)

    /// The page's keys that are a row's verb here too: what its menu does.
    package static let verbKeys: [DockerKey] = [
        .startStop, .restart, .pause, .followLogs, .shell, .debugShell, .client, .askAgent, .open, .database, .settings, .remove,
        .composeUp, .composeUpFreePorts, .composeDown, .checkUpdates, .rebuild, .watch,
    ]

    /// The key a press is, from its key code and characters as typed
    /// (shift kept: `E` is the debug shell, `e` the shell). Nil for any
    /// other — Esc among them.
    package init?(keyCode: UInt16, characters: String?) {
        switch keyCode {
        case 126: self = .up
        case 125: self = .down
        case 123: self = .fold
        case 124: self = .unfold
        case 36, 76: self = .open
        // ⇧F10, as m: the row's menu (docs/vocabulary.md, rule 16).
        case 109: self = .menu
        // ⌫: Remove…, asked as its menu item asks.
        case 51: self = .verb(DockerKey.remove.key)
        default:
            switch characters {
            case "k": self = .up
            case "j": self = .down
            case "h": self = .fold
            case "l": self = .logs
            case "y", "i": self = .inspect
            case "f": self = .files
            case "m": self = .menu
            case "?": self = .help
            case let typed?:
                guard let key = Self.verbKeys.first(where: { $0.key == typed }) else { return nil }
                self = .verb(key.key)
            case nil: return nil
            }
        }
    }

    /// The `?` sheet's rows: these keys, then the verbs'.
    package static var sheet: [(key: String, title: String)] {
        [
            ("↑ k", "Previous row"), ("↓ j", "Next row"), ("← h", "Fold the project"), ("→", "Unfold the project"),
            ("↩", "Open the row on the right — a container's or a project's logs; a test run on the page"),
            ("l", "A container's Logs, on the right"), ("y", "Its Inspect, on the right (i too)"), ("f", "Its Files, on the right"),
            ("m", "The row's menu — its right click's"), ("?", "These keys"),
        ] + verbKeys.map { ($0.key, $0.title) }
    }

    /// Where the keyboard goes from `current` by `step` over `rows`: the
    /// first (or last) row when it stands on none. Pure.
    package static func move(from current: String?, by step: Int, in rows: [String]) -> String? {
        guard !rows.isEmpty else { return nil }
        guard let current, let at = rows.firstIndex(of: current) else { return step < 0 ? rows.last : rows.first }
        return rows[min(max(at + step, 0), rows.count - 1)]
    }
}

/// A row of the panel as the keyboard stands on it.
package enum DockerPanelRow {
    case project(ComposeProject)
    case container(ContainerSummary)
    /// Testcontainers' runs, summed up in one row.
    case testRuns

    /// The row of the test runs, among the others' ids.
    package static let testRunsID = "testcontainers"
}
