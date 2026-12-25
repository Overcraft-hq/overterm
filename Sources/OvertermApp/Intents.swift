import AppIntents
import OvertermShell

// What Shortcuts, Spotlight and Siri may ask of Overterm. In the executable
// itself, not a library module: its metadata
// (Scripts/app-intents-metadata.sh) names these types by module, and one
// module is one extraction. Each opens something for the person to go on
// from; none starts, types or changes anything (ShortcutActions).

struct NewTaskIntent: AppIntent {
    static let title: LocalizedStringResource = "New Task"
    static let description = IntentDescription("Opens Overterm's New Task sheet. Nothing starts until you press Start there.")
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        try await ShortcutActions.newTask()
        return .result()
    }
}

struct OpenCheckoutIntent: AppIntent {
    static let title: LocalizedStringResource = "Open Checkout"
    static let description = IntentDescription("Opens a folder in a new Overterm tab, once you have confirmed it.")
    static let openAppWhenRun = true

    @Parameter(title: "Folder", description: "The folder's path, like ~/src/app")
    var path: String

    static var parameterSummary: some ParameterSummary { Summary("Open \(\.$path) in Overterm") }

    @MainActor func perform() async throws -> some IntentResult {
        try await ShortcutActions.openCheckout(path)
        return .result()
    }
}

struct GoToWaitingTabIntent: AppIntent {
    static let title: LocalizedStringResource = "Go to the Tab That Needs You"
    static let description = IntentDescription("Shows the Overterm tab that needs you most.")
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        try await ShortcutActions.goToWaitingTab()
        return .result()
    }
}
