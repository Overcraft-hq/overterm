import AppKit

/// What Shortcuts' actions do (Sources/OvertermApp/Intents.swift): each
/// opens something for the person to go on from — a sheet, a question, a tab.
@MainActor
package enum ShortcutActions {
    package enum Problem: Error, Equatable, CustomLocalizedStringResourceConvertible {
        case noWindow, busy, nothingWaits, badFolder

        package var localizedStringResource: LocalizedStringResource {
            switch self {
            case .noWindow: "Overterm has no window to do it in."
            case .busy: "Overterm is asking something: answer it first."
            case .nothingWaits: "No tab needs you."
            case .badFolder: "Give the whole path of a folder on this Mac."
            }
        }
    }

    /// New Task's sheet, opened and left for the person.
    package static func newTask() async throws { try await freeWindow().newTask(nil) }

    package static func openCheckout(_ path: String) async throws {
        let whole = (path.trimmingCharacters(in: .whitespacesAndNewlines) as NSString).expandingTildeInPath
        guard let folder = OvertermLink.folder(whole) else { throw Problem.badFolder }
        // As a link's: the folder named, asked about, then opened.
        try await freeWindow().askToOpenFolder(folder, asker: "A shortcut")
    }

    package static func goToWaitingTab() async throws {
        let front = try await window()
        guard let first = DockMenu.entries(WindowList.tabs(first: front)).first else { throw Problem.nothingWaits }
        WindowList.owner(ofTab: first.id)?.reveal(tabID: first.id)
    }

    /// The window with no question of its own up: a second sheet would wait
    /// behind it, and come up later out of nowhere.
    private static func freeWindow() async throws -> TerminalWindowController {
        let controller = try await window()
        guard controller.window?.attachedSheet == nil else { throw Problem.busy }
        return controller
    }

    /// The window, once there is one: an action can be what started the app.
    private static func window() async throws -> TerminalWindowController {
        for _ in 0..<100 {
            if let controller = WindowList.front, controller.window?.isVisible == true { return controller }
            try await Task.sleep(for: .milliseconds(100))
        }
        throw Problem.noWindow
    }
}
