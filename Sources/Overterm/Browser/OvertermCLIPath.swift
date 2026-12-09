import Foundation

/// Where a pane finds the `overterm` command (MCP-U5): the bundle's
/// `Contents/Helpers`, put in front of the pane's PATH — Overterm's panes
/// only, as libghostty finds its own `ghostty` there by `GHOSTTY_BIN_DIR`.
/// Nothing is installed anywhere else; a shell outside Overterm has no
/// `overterm`. The folder holds that command alone: whatever is put there
/// is on every pane's PATH.
package enum OvertermCLIPath {
    package static let command = "overterm"

    /// The app's folder for it; nil when the app runs unbundled (a test,
    /// `swift run`) or the command isn't there.
    package static let folder: String? = folder(bundle: Bundle.main.bundleURL)

    package static func folder(bundle: URL, isExecutable: (String) -> Bool = FileManager.default.isExecutableFile) -> String? {
        guard bundle.pathExtension == "app" else { return nil }
        let folder = bundle.appendingPathComponent("Contents/Helpers", isDirectory: true).path
        return isExecutable(folder + "/" + command) ? folder : nil
    }

    /// A pane's PATH: `folder` first, once, then `base` as it was (pure).
    package static func path(prepending folder: String, to base: String?) -> String {
        let rest = (base ?? "").split(separator: ":", omittingEmptySubsequences: true).map(String.init).filter { $0 != folder }
        return ([folder] + rest).joined(separator: ":")
    }

    /// `environment` with the folder on its PATH — its own PATH, else the
    /// app's — when the app has the command.
    package static func adding(to environment: [String: String], folder: String? = folder, appPath: String? = ProcessInfo.processInfo.environment["PATH"]) -> [String: String] {
        guard let folder else { return environment }
        var environment = environment
        environment["PATH"] = path(prepending: folder, to: environment["PATH"] ?? appPath)
        return environment
    }
}
