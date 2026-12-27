import Foundation

/// The GitHub CLI, run like git (a GCD thread, no prompts). Everything
/// GitHub goes through `gh`, so it uses the user's own login.
package enum GitHub {
    package enum Failure: LocalizedError, Equatable {
        case notInstalled
        case failed(String)

        package var errorDescription: String? {
            switch self {
            case .notInstalled: "The GitHub CLI (gh) isn't installed — brew install gh, then gh auth login."
            case .failed(let message): message
            }
        }
    }

    /// Set by the E2E runner and the unit tests: a stand-in gh that answers from fixtures.
    @MainActor package static var executableOverride: URL?

    /// A GUI app's PATH has no Homebrew: look where gh is installed. A unit
    /// test has only the one it names: gh is the person's own login.
    @MainActor package static var executable: URL? {
        if let executableOverride { return executableOverride }
        guard !AppEnvironment.guardsGit else { return nil }
        return ["/opt/homebrew/bin/gh", "/usr/local/bin/gh", "/usr/bin/gh"]
            .first { FileManager.default.isExecutableFile(atPath: $0) }
            .map(URL.init(fileURLWithPath:))
    }

    @MainActor
    package static func run(_ arguments: [String], in directory: URL, timeout: TimeInterval? = Git.defaultTimeout) async throws -> Data {
        guard let executable else { throw Failure.notInstalled }
        do {
            return Data(try await Git.run(executable, arguments, in: directory, timeout: timeout).utf8)
        } catch let error as GitError {
            throw Failure.failed(message(for: error.stderr))
        }
    }

    /// gh's stderr, said plainly for the cases people hit.
    package static func message(for stderr: String) -> String {
        let text = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.contains("gh auth login") || text.contains("not logged") { return "Not logged in to GitHub — run gh auth login." }
        if text.contains("no git remotes") || text.contains("none of the git remotes") { return "This repository has no GitHub remote." }
        if text.contains("no pull requests found") { return "No pull request for this branch." }
        return text.isEmpty ? "gh failed." : text
    }
}
