import Foundation

/// This run's answers about agents reading an origin's stored values
/// (`browser_storage` with values, a `browser_evaluate` that names
/// cookies or storage), and every storage write's question — through
/// `MCPApprovals`, the sheet on the asking pane's window or the Inbox's
/// card, naming its tab and agent. A read allowed holds for the origin
/// until Overterm quits, declined refuses without asking again; on a tab
/// pinned to production it is asked every time. A write is asked every
/// time (analysis 6.3).
@MainActor
package final class BrowserStorageGate {
    package static let shared = BrowserStorageGate()

    /// Each origin's answer this run.
    package private(set) var answers: [String: Bool] = [:]
    /// How a question is asked: `MCPApprovals` (nil: declined), a test's stand-in.
    package var ask: @MainActor (WriteConfirmation) async throws -> String? = { try await MCPApprovals.shared.ask($0) }

    package init() {}

    /// Forgets this run's answers (a scenario's start, a test's).
    package func reset() { answers = [:] }

    /// Whether `origin`'s values may be read now without asking.
    package func mayRead(_ origin: String, production: Bool) -> Bool { !production && answers[origin] == true }

    /// Asks before reading `origin`'s values when it must; throws a tool
    /// result the agent reads when the person says no (or said so earlier).
    package func checkRead(_ origin: String, doing: String, production: Bool) async throws {
        if !production, let answer = answers[origin] {
            if answer { return }
            throw BrowserMCP.ToolError.result(message: BrowserAgentTools.storageDeclined(origin))
        }
        let allowed = try await ask(BrowserAgentTools.readQuestion(origin: origin, doing: doing, production: production)) != nil
        if !production { answers[origin] = allowed }
        if !allowed { throw BrowserMCP.ToolError.result(message: BrowserAgentTools.storageDeclined(origin)) }
    }

    /// Asks before a write, every time.
    package func checkWrite(_ origin: String, kind: BrowserAgentTools.StorageKind, key: String, value: String?, production: Bool) async throws {
        let question = BrowserAgentTools.writeQuestion(origin: origin, kind: kind, key: key, value: value, production: production)
        guard try await ask(question) != nil else {
            throw BrowserMCP.ToolError.result(message: "The person didn't allow changing “\(key)” in \(kind.name) on \(origin): nothing was changed.")
        }
    }
}
